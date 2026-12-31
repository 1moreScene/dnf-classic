//! 811330、83BD40、7F4620。召唤模板只保存原字段，个人计时与成员保留在各自的附加对象中。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{GetAnimationFrameIndex, ProcAnimation};
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;
use crate::character::{
    equipment_effects::{AuraActor, Restore, scan_members},
    native_aura::CNAuraChangeStatusMaster,
};
use crate::passive_object::native_rtti;
use dnf_pvf::equipment::ChangeStatus;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI32, Ordering};

pub(super) struct Parameters {
    pub(super) ints: Vec<i32>,
    graphic: Option<provocation_doll::Graphic>,
}
impl Parameters {
    /// M 是原 MOB 的零起点 [int data]。E69CF8 的相对路径由怪物根目录拼接。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        let (count, path) = match id {
            901 => (
                19,
                Some("character/fighter/effect/animation/provocationed.ani"),
            ),
            902 => (7, None),
            904 => (21, Some("monster/spikeking/animation_spikeking/aura.ani")),
            _ => return Ok(None),
        };
        let data = mob.field("[int data]")?;
        let ints = (0..count)
            .map(|i| data.integer(i))
            .collect::<Result<Vec<_>>>()?;
        let graphic = path
            .map(|p| provocation_doll::Graphic::load(pvf, p))
            .transpose()?;
        Ok(Some(Box::new(Self { ints, graphic })))
    }
}

struct Deal {
    start: i32,
    duration: i32,
    radius: i32,
    percent: i32,
    last: Option<i32>,
    members: BTreeSet<[u16; 2]>,
    amount: Arc<AtomicI32>,
}
struct Aura {
    start: i32,
    duration: i32,
    module: CNAuraChangeStatusMaster,
}
#[derive(Default)]
pub(super) struct Instance {
    armed: bool,
    deal: Option<Deal>,
    aura: Option<Aura>,
    layers: AttachedLayers,
}

/// 4770B0 和 5E5770 都写入原有的能力种类、百分比标志及浮点值。
fn change(kind: i32, percent: bool, value: i32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, percent, value as f32)
}

impl Monster {
    /// 813350 和 83C2E0 每次换招先撤销未触发的动作，已有附加不随换招提前结束。
    pub(super) fn enter_contract_support(
        &mut self,
        state: State,
        now: i32,
        received: bool,
    ) -> Result<()> {
        if let Some(s) = &mut self.contract_support {
            s.armed = false;
        }
        let State::Attack(i) = state else {
            return Ok(());
        };
        let Some(p) = self
            .data
            .summon_skill
            .as_ref()
            .and_then(|s| s.support.as_deref())
        else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        let id = self.info.monster_index;
        match (id, slot) {
            (901, 5) => self.start_contract_provocation(now, p.ints[4], p.ints[5]),
            (901, 2..=4 | 6) | (902, 4 | 5) => {
                self.contract_support
                    .get_or_insert_with(Default::default)
                    .armed = true;
            }
            (904, 3) if !received => {
                let s = self.contract_support.get_or_insert_with(Default::default);
                let values = [stat::STRENGTH, stat::VITALITY, stat::ATTACK_SPEED, stat::MOVE_SPEED]
                    .into_iter()
                    .enumerate()
                    .map(|(i, k)| change(k, true, p.ints[4 + i]))
                    .collect();
                s.aura = Some(Aura {
                    start: now,
                    duration: p.ints[8],
                    module: CNAuraChangeStatusMaster::new(300, values),
                });
                s.layers.clear();
                if let Some(g) = &p.graphic {
                    s.layers.push(g.start(now, 1., [0; 2], false)?);
                }
                self.native.sounds.push("ECHEVERRA_INTENSE_AURA");
            }
            _ => {}
        }
        Ok(())
    }

    /// 811330 帧四和 83BD40 帧三的控制端一次门。保护与回血的 HP 均走 0C。
    pub(super) fn advance_contract_support(
        &mut self,
        now: i32,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
    ) {
        let State::Attack(i) = self.state else { return };
        let id = self.info.monster_index;
        if self.hp <= 0
            || GetAnimationFrameIndex(&self.animation).unwrap_or_default()
                < if id == 901 { 4 } else { 3 }
        {
            return;
        }
        let source = self.source();
        let Some(s) = self.contract_support.as_mut().filter(|s| s.armed) else {
            return;
        };
        let Some(skill) = &self.data.summon_skill else {
            return;
        };
        let Some(p) = &skill.support else { return };
        let m = &p.ints;
        s.armed = false;
        match (id, self.data.skills[i].index) {
            (901, 2) => {
                let amount = crate::numeric::truncate_i32(f64::from(
                    self.max_hp() as f32 * (m[11] as f32 * 0.01),
                ));
                self.sync
                    .delayed
                    .push((Restore::new(true, false, amount, 0, 500, now), None));
            }
            (901, 3) => {
                // 81147A 和 8114B2 的 +37C 返回召唤人。按此时的 +670 和技能修正读取 L11。
                let Some(master) = std::iter::once(player)
                    .chain(others.iter().copied())
                    .find(|p| source.is_some() && p.runtime.network_identity == source)
                else {
                    s.armed = true;
                    return;
                };
                let Some(sandor) = GetSkill(&master.runtime.skills, crate::jobs::constants::mage::SUMMON_SANDOR) else {
                    return;
                };
                let percent = GetLevelData(
                    sandor,
                    11,
                    sandor.level,
                    Some(&mut master.skill_environment.modifier.clone()),
                );
                s.deal = Some(Deal {
                    start: now,
                    duration: m[18],
                    radius: m[17],
                    percent,
                    last: None,
                    members: Default::default(),
                    amount: Arc::default(),
                });
            }
            (901, 4) => self.attach_stat(&change(stat::ALL_ACTIVE_STATUS_RESISTANCE, true, m[2]), m[3], now, true),
            (_, slot) => {
                let (radius, duration, c) = match (id, slot) {
                    (901, 6) => (m[7], m[8], change(stat::PHYSICAL_DEFENSE, true, m[6])),
                    (902, 4) => (m[1], m[2], change(stat::INTELLIGENCE, false, m[3])),
                    (902, 5) => (m[4], m[5], change(stat::MP_REGEN, false, m[6])),
                    _ => return,
                };
                s.aura = Some(Aura {
                    start: now,
                    duration,
                    module: CNAuraChangeStatusMaster::new(radius, vec![c]),
                });
            }
        }
    }
    /// 550997 交接保留原计时，清除上一张地图的编号。旧受体持有的弱引用随之失效。
    pub(super) fn transfer_contract_support(&mut self) {
        let Some(s) = &mut self.contract_support else {
            return;
        };
        if let Some(a) = &mut s.aura {
            a.module.reset_members();
        }
        if let Some(d) = &mut s.deal {
            d.members.clear();
            d.last = None;
            d.amount = Arc::default();
        }
    }
    /// 5D8A30 所需挑衅图形与精灵王附加共用模板内预加载的图形。
    pub(super) fn contract_graphic(&self) -> Option<&provocation_doll::Graphic> {
        self.data
            .summon_skill
            .as_ref()?
            .support
            .as_ref()?
            .graphic
            .as_ref()
    }
    /// 577D70 动画由附加对象持有，切换攻击或身体动作均不回拨。
    pub(super) fn advance_contract_layers(&mut self, now: i32) -> Result<()> {
        if let Some(s) = &mut self.contract_support {
            if self.hp <= 0
                || self.acknowledged
                || s.aura
                    .as_ref()
                    .is_some_and(|a| now.wrapping_sub(a.start) >= a.duration)
            {
                s.aura = None;
                s.layers.clear();
            }
            // E69BFC +18 → 5BF5B0 → 577B40 在前景直接推进并绘制 +8C，直到附加注销。
            for (sub, _) in &mut s.layers {
                ProcAnimation(&mut sub.clock, now)?;
            }
        }
        Ok(())
    }
    /// 绘制时不为没有附加的实例建立空图层。
    pub(super) fn contract_layers(
        &self,
    ) -> impl Iterator<Item = &(crate::passive_object::AttachedAnimation, [i32; 2])> {
        self.contract_support.iter().flat_map(|s| &s.layers)
    }

    /// 4BE060 再次核对来源控制席，无攻击者的生命请求不反弹也不产生额外受击。
    pub(super) fn settle_damage_deal(&mut self, controller: bool, now: i32) -> Result<()> {
        let Some(d) = self.contract_support.as_ref().and_then(|s| s.deal.as_ref()) else {
            return Ok(());
        };
        let amount = d.amount.swap(0, Ordering::Relaxed);
        if amount != 0 && controller && self.hp > 0 && !self.acknowledged {
            self.hp = self.requested_hp(self.hp.wrapping_sub(amount), now)?;
            if self.hp == 0 {
                self.record_lethal_hit(None);
                self.switch(State::Down, now)?;
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 5E4AF0 的队伍条件允许自身；5E4A00 另要求 CNSpirit 且排除原持有者。
    pub(super) fn collect_contract_auras(
        &mut self,
        now: i32,
        actors: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        let mut spirits = None;
        for i in 0..self.monsters.len() {
            let m = &self.monsters[i];
            if m.contract_support.as_ref().is_none_or(|s| s.aura.is_none()) {
                continue;
            }
            let spirit = m.info.monster_index == 904;
            if spirit && spirits.is_none() {
                spirits = Some(
                    self.monsters
                        .iter()
                        .filter(|t| native_rtti::spirit(t.info.monster_index))
                        .map(|t| t.identity())
                        .collect::<BTreeSet<_>>(),
                );
            }
            let m = &mut self.monsters[i];
            let (position, team, id) = (m.position(), m.team(), m.identity());
            let s = m.contract_support.as_mut().unwrap();
            let a = s.aura.as_mut().unwrap();
            if m.hp <= 0 || m.acknowledged || now.wrapping_sub(a.start) >= a.duration {
                s.aura = None;
                s.layers.clear();
                continue;
            }
            a.module.advance_selected(
                now,
                position,
                actors.iter().copied().filter(|t| {
                    t.team == team
                        && (!spirit
                            || t.identity != id
                                && spirits
                                    .as_ref()
                                    .is_some_and(|ids| ids.contains(&t.identity)))
                }),
                |_| {},
            );
            let first = out.len();
            a.module.collect(out);
            // 5E58E5 → 5E51F5 → 477160 将第四个参数传给受体的 CNChangeStatus，离开范围同步移除。
            if a.duration > 0 {
                for (target, change) in &out[first..] {
                    self.aura_changes.register(*target, change, Some(a.start.wrapping_add(a.duration)));
                }
            }
        }
    }
    /// 5E5EE0 按 4FB700 的非敌对关系选取活动对象。0x12 的位一排除本人，更新间隔 500 毫秒。
    pub(super) fn advance_damage_deals(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        use crate::action::Kind;
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            if m.contract_support.as_ref().is_none_or(|s| s.deal.is_none()) {
                continue;
            }
            let controller = m.master() == Some(self.roster.local);
            m.settle_damage_deal(controller, now)?;
            let point = AuraActor {
                identity: m.identity(),
                position: m.position(),
                team: m.team(),
                excluded: false,
            };
            let source = m.instance_candidate();
            let Some(s) = m.contract_support.as_mut() else {
                continue;
            };
            let Some(d) = s.deal.as_mut() else { continue };
            if m.acknowledged || m.hp <= 0 || now.wrapping_sub(d.start) >= d.duration {
                s.deal = None;
                continue;
            }
            if d.last.is_some_and(|t| now.wrapping_sub(t) < 500) {
                continue;
            }
            let actors = m
                .vapor
                .scene
                .iter()
                .filter(|c| matches!(c.kind, Kind::Character(_) | Kind::Apc | Kind::Monster(_)))
                .filter_map(|c| {
                    Some(AuraActor {
                        identity: c.network?,
                        position: c.position,
                        team: point.team,
                        excluded: !c.alive
                            || c.key == source.key
                            || crate::combat::relation::EnemyRelationContext::dungeon(
                                source.team?,
                                c.team?,
                                source.confused,
                                false,
                                if matches!(c.kind, Kind::Character(_) | Kind::Apc) {
                                    0x111
                                } else {
                                    0x211
                                },
                            ),
                    })
                })
                .collect::<Vec<_>>();
            let old = std::mem::take(&mut d.members);
            scan_members(
                &mut d.last,
                &mut d.members,
                now,
                500,
                d.radius,
                point,
                &actors,
                false,
            );
            let amount = d.amount.clone();
            let percent = d.percent;
            let deltas = old
                .symmetric_difference(&d.members)
                .map(|id| (*id, d.members.contains(id)))
                .collect::<Vec<_>>();
            for (id, enter) in deltas {
                if player.runtime.network_identity == Some(id) {
                    player.runtime.damage.damage_deal(&amount, percent, enter);
                } else if let Some(a) = self.apcs.iter_mut().find(|a| a.identity() == id) {
                    a.player.runtime.damage.damage_deal(&amount, percent, enter);
                } else if let Some(t) = self.monsters.iter_mut().find(|t| t.identity() == id) {
                    t.reaction.runtime.damage_deal(&amount, percent, enter);
                }
            }
        }
        Ok(())
    }
}
