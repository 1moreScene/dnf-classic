//! AF82E6、AF0E87 和 AF1169。动作声明装载公共资源，实际受体保留跨动作时钟。
use crate::global::animation::{IsEnd, ProcAnimation};
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus};
mod curse;
use super::*;
use crate::{
    action::{Candidate, Command, Identity, Key, Program},
    character::{
        active_status::{ActiveStatus, ActiveStatusSource},
        equipment_effects::{buff, object_in_range},
    },
    particle::Emitter,
    particle_scene::GraphicSource,
    passive_object::EffectClip,
};
use dnf_protocol::peer::StatusObjectPacket;

#[derive(Clone, Default)]
pub(super) struct Resources {
    curse: Option<Arc<curse::Graphics>>,
    ice: Option<Arc<IceResources>>,
    cloak: Option<Arc<[EffectClip; 2]>>,
}
struct IceResources {
    master: EffectClip,
    particles: [Arc<GraphicSource>; 2],
}
impl Resources {
    /// 5EA150 的两个调用者使用完全相同的主光环和受体 PTL。
    pub(super) fn load_curse(&mut self, pvf: &Archive) -> Result<()> {
        if self.curse.is_none() {
            self.curse = Some(curse::Graphics::load(pvf)?);
        }
        Ok(())
    }

    /// 5E7850、5E9AF0 和 4C2F00 的路径来自附加对象，模板间不依赖打包清单。
    pub(super) fn load(&mut self, pvf: &Archive, program: &Program) -> Result<()> {
        for command in program.declarations() {
            match command {
                Command::CurseAura(_) => self.load_curse(pvf)?,
                Command::IceAura(_) if self.ice.is_none() => {
                    self.ice = Some(Arc::new(IceResources {
                        master: EffectClip::load(
                            pvf,
                            "common/etc/animation/aura/iceauramaster.ani",
                        )?,
                        particles: [
                            crate::global::particle::CreateParticleCreater(
                                pvf,
                                "common/etc/particle/aura/iceauraminionsnowflake.ptl",
                            )?,
                            crate::global::particle::CreateParticleCreater(
                                pvf,
                                "common/etc/particle/aura/iceauraminionsteam.ptl",
                            )?,
                        ],
                    }))
                }
                Command::Camouflage(..) if self.cloak.is_none() => {
                    self.cloak = Some(Arc::new([
                        EffectClip::load(pvf, buff::CAMOUFLAGE)?,
                        EffectClip::load(pvf, buff::DECAMOUFLAGE)?,
                    ]))
                }
                _ => (),
            }
        }
        Ok(())
    }
}

/// 5E76A0 的主光环按 500 毫秒扫描，各接触者独立保留 5E7270 的时间和粒子。
pub(super) struct Flame {
    pub definition: Arc<crate::character::flame_aura::Definition>,
    pub aura: BTreeMap<[u16; 2], crate::character::flame_aura::CNFlameDamageFromFlameAura>,
    pub aura_scan: i32,
    pub emitter: Option<crate::particle::Emitter>,
}
impl Flame {
    /// 创建当帧允许首次接触，重新进圈时创建新的半间隔计时。
    pub(super) fn new(definition: Arc<crate::character::flame_aura::Definition>, now: i32) -> Box<Self> {
        Box::new(Self { definition, aura: BTreeMap::new(), aura_scan: now, emitter: None })
    }
}

#[derive(Default)]
pub(super) struct Effects {
    pub(super) curse: Option<Box<curse::Aura>>,
    pub(super) ice: Option<Box<IceAura>>,
    pub(super) hidden: Option<(i32, i32)>,
    pub(super) flame: Option<Box<Flame>>,
    pub(super) contacts: Vec<StatusObjectPacket>,
    transition: Option<(Arc<[EffectClip; 2]>, usize, CNRDAnimation)>,
}
impl Effects {
    /// AEFEBA 的三项按攻击力、半径、间隔排列。重新施加只替换受体的同类附加。
    pub(super) fn apply(&mut self, cmd: Command, res: &Resources, now: i32) -> Result<()> {
        match cmd {
            Command::CurseAura(args) => {
                let res = res.curse.clone().context("missing curse aura resources")?;
                self.curse = Some(curse::Aura::new(res, args, now));
            }
            Command::IceAura([damage, radius, interval]) => {
                let res = res.ice.clone().context("missing ice aura resources")?;
                self.ice = Some(Box::new(IceAura {
                    clock: res.master.start(now)?,
                    res,
                    damage,
                    radius,
                    interval,
                    scan: None,
                    members: Default::default(),
                }));
            }
            Command::Camouflage(on, duration) => {
                let clips = res.cloak.clone().context("missing camouflage resources")?;
                if self.hidden.is_some() != on {
                    let slot = usize::from(!on);
                    let clock = clips[slot].start(now)?;
                    self.transition = Some((clips, slot, clock));
                }
                self.hidden = on.then_some((now, now.wrapping_add(duration)));
            }
            _ => (),
        }
        Ok(())
    }
    /// 伪装到期只播一次解除动画，原始受击框和对象登记不变。
    pub(super) fn advance(&mut self, now: i32) -> Result<()> {
        if let Some((clips, slot, clock)) = &mut self.transition {
            if self
                .hidden
                .is_some_and(|(_, end)| now.wrapping_sub(end) >= 0)
            {
                self.hidden = None;
                *slot = 1;
                *clock = clips[1].start(now)?;
            }
            ProcAnimation(clock, now)?;
            if self.hidden.is_none() && IsEnd(clock) {
                self.transition = None;
            }
        }
        Ok(())
    }
}
impl Monster {
    /// 由统一怪物绘制器按主体当前位置绘制，粒子在 ParticleScene 独立结束。
    pub fn act_layers(&self) -> impl Iterator<Item = (&str, &CNRDAnimation)> {
        self.act_effects
            .ice
            .iter()
            .map(|a| (a.res.master.path, &a.clock))
            .chain(
                self.act_effects
                    .transition
                    .iter()
                    .filter(|(_, _, c)| !IsEnd(c))
                    .map(|(clips, i, c)| (clips[*i].path, c)),
            )
            .chain(self.zealot_layers())
    }

    /// AF1246、AF1340、AF13B0、AF1451 共用 544CE0。锁定检查针对旧的有效目标，ME 可指向来源自身。
    pub(super) fn set_act_target(&mut self, target: Key, scene: &[Candidate]) {
        let previous_alive = match self.action_target() {
            Some(Key::Monster(id)) if id == self.identity() => self.hp > 0 && !self.acknowledged,
            Some(key) if !matches!(key, Key::Passive(..)) => {
                scene.iter().any(|c| c.key == key && c.alive)
            }
            _ => false,
        };
        self.set_script_target(Some(target), previous_alive);
    }

    /// AF1195 单人取实际席位，多人先用指定席。空席才允许从有效脚本目标的下一席环绕。
    pub(super) fn set_party_target(
        &mut self,
        [seat, fallback]: [i32; 2],
        members: &[Option<u16>],
        scene: &[Candidate],
    ) {
        let slots = &members[..4];
        let key = |id| Key::Character([0x111, id]);
        // AF121E、AF137F 只要求席位对应的角色对象仍在，+400 属于旧目标的锁定检查。
        let available = |i: usize| slots[i].map(key).filter(|k| scene.iter().any(|c| c.key == *k));
        let selected = if slots.iter().flatten().count() == 1 {
            (0..slots.len()).find_map(available)
        } else if let Some(Some(_)) = slots.get(seat as usize) {
            available(seat as usize)
        } else if fallback == 1 {
            // AF12C2 先取 +308 或 +2D0，AF12D7…AF12E4 仅比较双方的 +44 对象号。
            let current = match self.action_target() {
                Some(Key::Character(id) | Key::Monster(id) | Key::Passive(Some(id), _)) => Some(id[1]),
                _ => None,
            };
            let first = (0..slots.len())
                .find(|&i| slots[i] == current && available(i).is_some())
                .map_or(0, |i| i + 1);
            (0..slots.len()).find_map(|n| available((first + n) % slots.len()))
        } else {
            None
        };
        if let Some(target) = selected {
            self.set_act_target(target, scene);
        }
    }
}

pub(super) struct IceAura {
    res: Arc<IceResources>,
    clock: CNRDAnimation,
    damage: i32,
    radius: i32,
    interval: i32,
    scan: Option<i32>,
    members: BTreeMap<Identity, IceDamage>,
}
struct IceDamage {
    last: i32,
    period: i32,
    emitters: Option<[Emitter; 2]>,
}
impl IceAura {
    /// 5E88A0 为每个敌对受体单独建立附加。5E7F00 离开范围只删本来源的实例。
    pub(super) fn advance(
        &mut self,
        actors: &[(Identity, [i32; 3], i32, u16, u32)],
        origin: [i32; 3],
        owner: Identity,
        enemy: impl Fn(Identity, i32, u32) -> bool,
        player: &mut PlayerCharacter,
        now: i32,
        hits: &mut Vec<(StatusObjectPacket, ActiveStatusSource)>,
        source: ActiveStatusSource,
    ) -> Result<()> {
        ProcAnimation(&mut self.clock, now)?;
        if crate::character::equipment_effects::scan_due(&mut self.scan, now, 500) {
            let inside = |(id, pos, _, team, flags): &(_, _, _, u16, _)| {
                enemy(*id, (*team).into(), *flags) && object_in_range(origin, *pos, self.radius)
            };
            self.members
                .retain(|id, _| actors.iter().any(|a| a.0 == *id && inside(a)));
            for a in actors.iter().filter(|a| inside(a)) {
                self.members.entry(a.0).or_insert_with(|| {
                    player.runtime.resources.play("AURA_ICE_SET");
                    IceDamage {
                        last: now,
                        period: self.interval / 2,
                        emitters: None,
                    }
                });
            }
        }
        for (id, contact) in &mut self.members {
            let Some((_, pos, height, _, _)) = actors.iter().find(|a| a.0 == *id) else {
                continue;
            };
            // 578EA0 先检查严格大于，再由 5E8930 在离地超过 50 时重置计时和停止发射。
            if now.wrapping_sub(contact.last) > contact.period {
                contact.last = now;
                contact.period = self.interval;
                contact.emitters = None;
                hits.push((
                    StatusObjectPacket {
                        owner: Some(owner),
                        identity: [0; 2],
                        target: *id,
                        index: 42003,
                        parameter: self.damage,
                        keep_damage_reaction: true,
                        position: [0; 3],
                        contact: [
                            pos[0] as i16,
                            pos[1] as i16,
                            (pos[2] + height / 2) as i16,
                            0,
                            0,
                            0,
                        ],
                    },
                    source,
                ));
            }
            if pos[2] > 50 {
                contact.last = now;
                contact.emitters = None;
                continue;
            }
            let scene = &mut player.particles;
            let emitters = contact
                .emitters
                .get_or_insert_with(|| std::array::from_fn(|_| scene.emitter(now)));
            for (graphic, clock) in self.res.particles.iter().zip(emitters) {
                scene.emit_following(graphic, clock, *pos, now, None)?;
            }
        }
        Ok(())
    }
    /// 15h 只能引用同来源、同攻击力、当前仍在范围内的冰光环受体。
    pub(super) fn accepts(&self, p: &StatusObjectPacket) -> bool {
        p.index == 42003
            && p.keep_damage_reaction
            && p.parameter == self.damage
            && self.members.contains_key(&p.target)
    }
}
impl Battle {
    /// 4A8E70 比较受体的控制角色，不能按施术者的席位代投其他成员的伤害。
    pub(super) fn controls_aura_target(&self, sender: u16, id: Identity) -> bool {
        (id == [0x111, sender] && self.roster.members.contains(&Some(sender)))
            || self
                .apcs
                .iter()
                .any(|a| a.identity() == id && a.master == Some(sender) && !a.acknowledged)
            || self
                .monsters
                .iter()
                .any(|m| m.identity() == id && m.master() == Some(sender) && !m.acknowledged)
    }
    /// 5E7C3D…5E7CC0 以受体半高创建 42003，另走 +424 请求冰冻，持续时间查 938730。
    pub(super) fn apply_ice_contact(
        &mut self,
        player: &mut PlayerCharacter,
        p: StatusObjectPacket,
        source: ActiveStatusSource,
        now: i32,
    ) -> Result<()> {
        if !self.controls_aura_target(self.local_actor(), p.target) {
            return Ok(());
        }
        let Some(owner) = self
            .monsters
            .iter_mut()
            .find(|m| Some(m.identity()) == p.owner)
        else {
            return Ok(());
        };
        let id = owner.identity();
        let target = p.target;
        owner.act_effects.contacts.push(p);
        player.runtime.resources.play("AURA_ICE_DMG");
        let mut slot = ActiveStatus::Freeze.parameters(
            &player.runtime.resources.statuses.table,
            7,
            target[0].into(),
        );
        slot.level = 10;
        slot.probability = 25.;
        if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == target) {
            if !m
                .statuses
                .as_ref()
                .is_some_and(|s| s.has(ActiveStatus::Freeze))
            {
                m.install_hit_statuses(
                    &mut player.runtime,
                    &[slot],
                    id,
                    Some(source),
                    now,
                    None,
                    false,
                    false,
                )?;
            }
        } else if let Some(actor) = std::iter::once(player)
            .chain(self.apcs.iter_mut().map(|a| &mut a.player))
            .find(|a| a.runtime.network_identity == Some(target))
            && !IsValidActiveStatus(&actor.runtime, ActiveStatus::Freeze)
        {
            IsSetActiveStatus(&mut actor.runtime, &slot, source)?;
        }
        Ok(())
    }
}
