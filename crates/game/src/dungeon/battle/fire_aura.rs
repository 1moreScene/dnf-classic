//! CNAuraMasterFireResistance 与 CNDecreaseFireResistanceFromAura 的独立范围、延迟和粒子。
use dnf_pvf::equipment::change_status as stat;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    character::equipment_effects::{object_in_range, scan_due},
    particle::Emitter,
    particle_scene::GraphicSource,
    passive_object::{NativeTargetAction, NativeTargetCommand},
};

pub(super) struct Definition {
    radius: i32,
    interval: i32,
    graphic: Arc<GraphicSource>,
}
impl Definition {
    /// 86F000 的原构造参数为300/3000/25/1；25只保存于子附加+80，本链实际抗性量由5E6C40给出。
    pub(super) fn load(pvf: &Archive) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            radius: 300,
            interval: 3000,
            graphic: crate::global::particle::CreateParticleCreater(pvf, "monster/cosmofiend/particle/fireaura.ptl")?,
        }))
    }
}

#[derive(Default)]
pub(super) struct CNAuraMasterFireResistance {
    last: Option<i32>,
    members: Vec<Key>,
}
impl CNAuraMasterFireResistance {
    /// 5E6750→4FB700使用原敌对关系，578320每500毫秒复查，来源注销立即通知旧成员。
    fn advance(
        &mut self,
        now: i32,
        owner: Candidate,
        actors: &[Candidate],
        radius: i32,
    ) -> Vec<(Key, bool)> {
        let previous = self.members.clone();
        if !owner.alive {
            self.members.clear();
        } else if scan_due(&mut self.last, now, 500) {
            self.members = actors
                .iter()
                .filter(|c| {
                    c.alive
                        && object_in_range(owner.position, c.position, radius)
                        && owner.team.zip(c.team).is_some_and(|(team, other)| {
                            crate::combat::relation::EnemyRelationContext::dungeon(
                                team,
                                other,
                                owner.confused,
                                owner.key == c.key,
                                if matches!(c.kind, Kind::Character(_) | Kind::Apc) {
                                    0x111
                                } else {
                                    0x211
                                },
                            )
                        })
                })
                .map(|c| c.key)
                .collect();
        } else {
            self.members
                .retain(|key| actors.iter().any(|c| c.key == *key));
        }
        let mut events = self
            .members
            .iter()
            .filter(|key| !previous.contains(key))
            .map(|key| (*key, true))
            .collect::<Vec<_>>();
        events.extend(
            previous
                .into_iter()
                .filter(|key| !self.members.contains(key))
                .map(|key| (key, false)),
        );
        events
    }
}

struct CNDecreaseFireResistanceFromAura {
    target: Key,
    definition: Arc<Definition>,
    started: i32,
    last_callback: i32,
    interval: i32,
    first: bool,
    visual: i32,
    emitter: Emitter,
    registered: bool,
}
impl CNDecreaseFireResistanceFromAura {
    /// 5E6860保存半个间隔，5E6CF0从300毫秒开始采样独立PTL，目标自身为附加来源。
    fn new(
        target: Key,
        definition: Arc<Definition>,
        particles: &mut crate::particle_scene::ParticleScene,
        now: i32,
        registered: bool,
    ) -> Self {
        Self {
            target,
            interval: crate::numeric::truncate_i32(f64::from(definition.interval) * 0.5),
            definition,
            started: now,
            last_callback: 0,
            first: true,
            visual: now.wrapping_add(300),
            emitter: particles.emitter(now),
            registered,
        }
    }
    /// 578EA0严格大于才触发；456910是重启发射器，不能误作停止。抗性只在第一次且受体控制端安装。
    fn advance(
        &mut self,
        position: [i32; 3],
        controlled: bool,
        particles: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<bool> {
        let elapsed = now.wrapping_sub(self.started);
        let due = self.registered
            && (self.last_callback.wrapping_add(self.interval) as u32) < elapsed as u32;
        let mut apply = false;
        if due {
            self.last_callback = elapsed;
            self.emitter.restart(now);
            if std::mem::replace(&mut self.first, false) && controlled {
                self.interval = self.definition.interval;
                apply = true;
            }
        }
        if now.wrapping_sub(self.visual) >= 0 {
            particles.emit_following(
                &self.definition.graphic,
                &mut self.emitter,
                position,
                now,
                None,
            )?;
            self.visual = now.wrapping_add(250);
        }
        Ok(apply)
    }
}

#[derive(Default)]
pub(super) struct Contacts {
    entries: Vec<CNDecreaseFireResistanceFromAura>,
    sources: Vec<(Candidate, Key, Arc<Definition>)>,
}

impl Battle {
    /// 旧世界析构先撤销子附加，再迁移角色/APC；仅清理实际持有本类的目标，不抹掉其它抗性来源。
    pub fn release_fire_resistance_auras<'a>(
        &'a mut self,
        players: impl Iterator<Item = &'a mut PlayerCharacter>,
    ) -> Result<()> {
        let targets = self
            .fire_resistance_auras
            .entries
            .drain(..)
            .map(|e| e.target)
            .collect::<Vec<_>>();
        self.fire_resistance_auras.sources.clear();
        let local = self.local_actor();
        for p in players.chain(self.apcs.iter_mut().map(|a| &mut a.player)) {
            if p.runtime
                .network_identity
                .is_some_and(|id| targets.contains(&Key::Character(id)))
            {
                p.runtime.change_element_tolerance(None, None)?;
            }
        }
        for m in &mut self.monsters {
            if m.master() == Some(local) && targets.contains(&Key::Monster(m.identity())) {
                m.change_element_tolerance(None, None);
            }
            if let Some(instance) = &mut m.native_appendages
                && let Some(master) = &mut instance.fire
            {
                *master = Default::default();
            }
        }
        Ok(())
    }

    /// 同一目标在1050/61425及多个主人之间共用一份本类附加；任何原退出通知结束它，不重新拼成并集场地。
    pub(super) fn advance_fire_resistance_auras(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        // 没有该光环的房间不重复构造全场候选。注销后的最后一次离场通知仍须处理。
        if self.fire_resistance_auras.entries.is_empty()
            && self.fire_resistance_auras.sources.is_empty()
            && !self.monsters.iter().any(|m| {
                m.native_appendages
                    .as_ref()
                    .is_some_and(|a| a.fire.is_some())
            })
        {
            return Ok(());
        }
        let mut actors = Vec::new();
        if let Some(c) = super::native_scene::character(
            player,
            Kind::Character(0),
            player.runtime.combat_team(),
        ) {
            actors.push(c.candidate);
        }
        actors.extend(
            others
                .iter()
                .filter_map(|p| {
                    super::native_scene::character(
                        p,
                        Kind::Character(0),
                        p.runtime.combat_team(),
                    )
                })
                .map(|t| t.candidate),
        );
        actors.extend(
            self.apcs
                .iter()
                .filter(|a| !a.acknowledged && !a.unsummoning())
                .filter_map(|a| a.candidate().ok()),
        );
        actors.extend(
            self.monsters
                .iter()
                .filter(|m| !m.acknowledged)
                .map(Monster::instance_candidate),
        );
        let mut events = Vec::new();
        for m in &mut self.monsters {
            let mut owner = m.instance_candidate();
            owner.alive &= !m.acknowledged;
            let Some(p) = &m.data.native_appendages else {
                continue;
            };
            let Some(definition) = p.fire.as_ref() else {
                continue;
            };
            let Some(instance) = &mut m.native_appendages else {
                continue;
            };
            let Some(master) = &mut instance.fire else {
                continue;
            };
            events.extend(
                master
                    .advance(now, owner, &actors, definition.radius)
                    .into_iter()
                    .map(|(target, enter)| (owner, target, enter, definition.clone())),
            );
        }
        // 578DA0 的世界注销可能先把整个主人移出 Battle，仍须交付它持有的每个离开通知。
        for (source, target, definition) in
            self.fire_resistance_auras
                .sources
                .extract_if(.., |(source, _, _)| {
                    !self
                        .monsters
                        .iter()
                        .any(|m| m.instance_candidate().key == source.key)
                })
        {
            events.push((source, target, false, definition));
        }
        let mut requests = Vec::new();
        for (source, target, enter, definition) in events {
            if enter {
                self.fire_resistance_auras
                    .sources
                    .push((source, target, definition.clone()));
                if !self
                    .fire_resistance_auras
                    .entries
                    .iter()
                    .any(|e| e.target == target)
                {
                    // 578DC0只在安装这一刻查询+130；不以召唤来源、寿命或冻结ANI猜测原暂停位。
                    let registered =
                        if player.runtime.network_identity.map(Key::Character) == Some(target) {
                            crate::global::state::GetPauseType(&player.runtime.movement)
                                == crate::character::state::PauseKind::None
                        } else if let Some(p) = others.iter().find(|p| {
                            p.runtime.network_identity.map(Key::Character) == Some(target)
                        }) {
                            crate::global::state::GetPauseType(&p.runtime.movement)
                                == crate::character::state::PauseKind::None
                        } else if let Some(a) = self
                            .apcs
                            .iter()
                            .find(|a| Key::Character(a.identity()) == target)
                        {
                            crate::global::state::GetPauseType(&a.player.runtime.movement)
                                == crate::character::state::PauseKind::None
                        } else {
                            self.monsters
                                .iter()
                                .find(|m| Key::Monster(m.identity()) == target)
                                .is_some_and(|m| !m.object_paused(now))
                        };
                    self.fire_resistance_auras
                        .entries
                        .push(CNDecreaseFireResistanceFromAura::new(
                            target,
                            definition,
                            &mut player.particles,
                            now,
                            registered,
                        ));
                }
            } else {
                self.fire_resistance_auras
                    .sources
                    .retain(|(old, key, _)| old.key != source.key || *key != target);
                if let Some(at) = self
                    .fire_resistance_auras
                    .entries
                    .iter()
                    .position(|e| e.target == target)
                {
                    self.fire_resistance_auras.entries.remove(at);
                    requests.push((
                        source,
                        NativeTargetCommand {
                            target,
                            action: NativeTargetAction::ElementTolerance {
                                change: None,
                                sound: None,
                            },
                        },
                    ));
                }
            }
        }
        let local = self.local_actor();
        let controlled = |target| {
            player.runtime.network_identity.map(Key::Character) == Some(target)
                && IsMyControlObject(&player.runtime)
                || self
                    .apcs
                    .iter()
                    .any(|a| Key::Character(a.identity()) == target && IsMyControlObject(&a.player.runtime))
                || self
                    .monsters
                    .iter()
                    .any(|m| Key::Monster(m.identity()) == target && m.master() == Some(local))
        };
        for entry in &mut self.fire_resistance_auras.entries {
            let Some(target) = actors.iter().find(|c| c.key == entry.target) else {
                continue;
            };
            if entry.advance(
                target.position,
                controlled(target.key),
                &mut player.particles,
                now,
            )? {
                requests.push((
                    *target,
                    NativeTargetCommand {
                        target: target.key,
                        action: NativeTargetAction::ElementTolerance {
                            change: Some(crate::global::status::CreateChangeStatus(stat::FIRE_RESISTANCE, false, -50.)),
                            sound: Some("CHARM_FIRE_USE"),
                        },
                    },
                ));
            }
        }
        self.summons.native_targets.extend(requests);
        self.apply_native_actor_commands(player, map)?;
        self.resolve_native_target_commands(player, map, now)?;
        Ok(())
    }
}
