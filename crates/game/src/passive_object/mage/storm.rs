//! 5FAF10、5FB170、5FB2A0、5FB6D0。真实攻击只保留在原主体，独立冰柱按各自 ANI 的最长延迟结束。

const ICE_START: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ICE_ACTIVE: u8 = 3;
const ICE_END: u8 = 4;

use dnf_pvf::equipment::change_status as stat;
use crate::character::active_status::ActiveStatus;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::skill::GetSkill;
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule, object_in_range},
    interval_timer::IntervalTimer,
};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};
use std::sync::Mutex;
mod wall;

pub(in crate::passive_object) struct StormDefinition {
    etc: Vec<AttachedClip>,
    wall: Option<Arc<ObjectDefinition>>,
    pillars: Vec<AttachedClip>,
    bodies: Vec<EffectClip>,
    dust: Vec<AttachedClip>,
    vanish: Vec<AttachedClip>,
}

pub(in crate::passive_object) enum StormObject {
    Lightning {
        shake: Option<[i32; 2]>,
    },
    Manager {
        inner: i32,
        outer: i32,
        height: i32,
        fire: i32,
        hp: i32,
        duration: i32,
        slow: [i32; 2],
        aura: CNRDAuraModule,
        created: u8,
        history: Arc<Mutex<HitHistory>>,
    },
    Piece {
        parent: u32,
        fade: Option<i32>,
    },
    Field {
        phase: u8,
        scale: f32,
        until: Option<i32>,
        timer: IntervalTimer,
        aura: CNRDAuraModule,
        height: i32,
    },
}

impl StormDefinition {
    /// 698790 的两个冰柱变体分别配同下标的加算层，两份尘雾、灯光和四份消失图共用。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        index: u32,
        owner: &str,
        names: &[String],
    ) -> Result<Arc<Self>> {
        let mut d = Self {
            etc: Vec::new(),
            wall: None,
            pillars: Vec::new(),
            bodies: Vec::new(),
            dust: Vec::new(),
            vanish: Vec::new(),
        };
        for (n, name) in names.iter().enumerate() {
            let layer = if index == 23022 && n == 2 {
                1
            } else if index == 23022 {
                -1
            } else {
                0
            };
            d.etc.push(AttachedClip::load(a, owner, name, 0, layer)?);
        }
        match index {
            23020 => ensure!(d.etc.len() == 1, "invalid thunder motions"),
            23021 => d.wall = Some(Arc::new(ObjectDefinition::load(a, 23022)?)),
            23022 => ensure!(d.etc.len() == 7, "invalid wall motions"),
            23027 => {
                ensure!(d.etc.len() == 2, "invalid ice field motions");
                let clip = |name: &str, layer| {
                    AttachedClip::load(a, owner, &format!("Animation/IceField{name}.ani"), 0, layer)
                };
                for i in 1..=2 {
                    d.pillars.push(clip(&format!("Normal{i}"), 0)?);
                    d.pillars.push(clip(&format!("Dodge{i}"), 1)?);
                }
                for (i, name) in ["Dust1", "Dust2", "Lighting"].into_iter().enumerate() {
                    d.dust.push(clip(name, i as i32 + 2)?);
                }
                for i in 1..=4 {
                    d.vanish.push(clip(&format!("Disappear{i}"), i - 1)?);
                }
                // 69885A..698AA8 逐层取 AD8720 最大时长。每个变体只在载入时计算一次。
                for pair in d.pillars.chunks_exact(2) {
                    let duration = pair
                        .iter()
                        .chain(&d.dust)
                        .chain(&d.vanish)
                        .map(|layer| layer.clip.duration_ms())
                        .max()
                        .context("empty ice pillar")?;
                    d.bodies.push(EffectClip::empty_body(duration));
                }
            }
            _ => anyhow::bail!("unknown mage field"),
        }
        Ok(Arc::new(d))
    }
}

/// 4770B0 的移速与攻速均是原始点数，负号由附加对象入口设置。
fn change(kind: i32, amount: i32) -> ChangeStatus {
    crate::global::status::CreateChangeStatus(kind, false, -amount as f32)
}
/// 5E41C0 的范围对象由施法者所有，扫描时另行传入高度、内圈和阵营判定。
fn aura(radius: i32, slow: i32) -> CNRDAuraModule {
    CNRDAuraModule::new(
        ItemAura {
            radius,
            change: change(stat::MOVE_SPEED, slow),
        },
        None,
        None,
    )
}

impl PassiveObject {
    /// 5ECB80、5EC280 与 698320 构造动作。攻击加成由创建参数传入，不作为技能等级二次计算。
    pub(in crate::passive_object) fn start_storm(&mut self) -> Result<()> {
        let factory::Class::Storm(d) = &self.definition.class else {
            return Ok(());
        };
        let d = d.clone();
        let now = self.motion.spawn.at;
        if let Some(attack) = &mut self.attack {
            SetCurrentAttackBonusRate(attack, self.level);
        }
        match self.definition.index {
            23020 => {
                self.native_hit_pause = Some(false);
                let mut layer = d.etc[0].start(now, 0.)?;
                layer.ground = true;
                layer.clock.set_flip_type(3);
                self.attached.push(layer);
                self.mage_storm = Some(Box::new(StormObject::Lightning { shake: None }));
                self.pending_source_parameters = Some(Vec::new());
                self.class_sound("THUNDERC_LIGHTNING");
            }
            23021 => {
                self.native_hit_pause = Some(false);
                self.attack_enabled = false;
                self.class_sound("CHILLINGF_ICEWALL");
            }
            23022 => {
                self.native_hit_pause = Some(false);
                let (base, attached): (_, &[usize]) = match self.level {
                    0 => (0, &[1, 2]),
                    1 => (3, &[4]),
                    2 => (5, &[6]),
                    _ => anyhow::bail!("invalid wall piece"),
                };
                self.install_motion(
                    d.etc[base].path.clone(),
                    Some(d.etc[base].clip.clone()),
                    now,
                )?;
                for &i in attached {
                    self.attached.push(d.etc[i].start(now, 0.)?);
                }
            }
            23027 => {
                self.attack_enabled = false;
                self.class_sound("ARCTICF_MCIRCLE");
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 5FAFF0 的眩晕只覆写第一个异常槽。697E60 先改出现动作首帧延迟，再按直径缩放三套动作。
    pub(in crate::passive_object) fn install_storm(
        &mut self,
        source: &CharacterRuntime,
        data: &[u8],
    ) -> Result<()> {
        let mut bytes = dnf_protocol::Reader::new(data);
        match self.definition.index {
            23020 => {
                let shake = GetSkill(&source.skills, crate::jobs::constants::mage::THUNDER_STRIKE).and_then(|s| s.shake_screen(-1));
                self.mage_storm = Some(Box::new(StormObject::Lightning { shake }));
                if !data.is_empty() {
                    ensure!(data.len() == 10, "invalid thunder status");
                    self.attack
                        .as_mut()
                        .context("missing lightning attack")?
                        .active_status[0] = AttackActiveStatus {
                        status: ActiveStatus::Stun as i32,
                        probability: f32::from_le_bytes(data[..4].try_into()?),
                        level: u16::from_le_bytes(data[4..6].try_into()?) as i32,
                        duration: i32::from_le_bytes(data[6..10].try_into()?),
                        parameters: Vec::new(),
                    };
                }
                return Ok(());
            }
            23021 => self.install_wall(data)?,
            23027 => {
                let appear = i32::from(bytes.u16()?);
                let height = i32::from(bytes.u16()?);
                let size = i32::from(bytes.u16()?);
                let slow = i32::from(bytes.u16()?);
                bytes.finish()?;
                let radius = size / 2;
                ensure!(radius > 90, "invalid ice field radius");
                let scale = size as f32 * 0.002;
                let mut clip = self
                    .definition
                    .basic
                    .clip
                    .clone()
                    .context("missing ice field motion")?;
                crate::global::animation::SetFrameDelayTime(Arc::make_mut(&mut clip)
                    .frames
                    .first_mut()
                    .context("missing ice field frame")?, appear);
                self.install_motion(
                    self.definition.basic.path.clone(),
                    Some(clip),
                    self.motion.spawn.at,
                )?;
                self.scale_motion(scale)?;
                let interval = 40_000_000 / (4 * 29 * radius * radius / 100);
                ensure!(interval > 0, "invalid ice field timer");
                self.mage_storm = Some(Box::new(StormObject::Field {
                    phase: ICE_START,
                    scale,
                    until: None,
                    timer: IntervalTimer::new(interval, -1, false, true),
                    aura: aura(radius, slow),
                    height,
                }));
            }
            _ => anyhow::bail!("unknown storm parameters"),
        }
        Ok(())
    }

    /// 697CE0 重开 100ms 攻击窗并清命中历史，攻击框来自 ETC0 的四个原框。
    fn ice_strike(&mut self, now: i32) {
        if let Some(StormObject::Field {
            phase: ICE_START | ICE_ACTIVE,
            until,
            ..
        }) = self.mage_storm.as_deref_mut()
        {
            *until = Some(now.wrapping_add(100));
            self.attack_enabled = true;
            self.history.reset_for_attack();
        }
    }
    /// 698010 以状态 3 切换攻击法阵、状态 4 切换消失法阵，原两种状态都重开动画。
    fn ice_phase(&mut self, next: u8, now: i32) -> Result<()> {
        let Some(StormObject::Field { phase, scale, .. }) = self.mage_storm.as_deref_mut() else {
            return Ok(());
        };
        if *phase >= next {
            return Ok(());
        }
        *phase = next;
        let scale = *scale;
        let factory::Class::Storm(d) = &self.definition.class else {
            unreachable!()
        };
        let clip = &d.etc[(next - ICE_ACTIVE) as usize];
        self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
        self.scale_motion(scale)?;
        self.attack_enabled = false;
        if next == ICE_ACTIVE {
            self.ice_strike(now);
        }
        Ok(())
    }

    /// 698410 的横纵符号由触发次数轮转，随机偏移最多尝试十次，失败时这一轮不生成冰柱。
    fn ice_pillar_effect(
        &mut self,
        count: i32,
        radius: i32,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let factory::Class::Storm(d) = &self.definition.class else {
            unreachable!()
        };
        let center = self.position();
        let span = radius - 90;
        let mut random = || {
            crate::random::next_time_random(
                None,
                &mut self.random,
                &mut crate::character::damage::system_milliseconds,
            ) as i32
        };
        for _ in 0..10 {
            let dx = random() % span;
            let dy = random() % (span * 29 / 100);
            let p = [
                center[0] + if count & 1 == 0 { dx } else { -dx },
                center[1] + if count & 2 == 0 { dy } else { -dy },
                0,
            ];
            if !object_in_range(center, p, span) {
                continue;
            }
            let start = (random() & 1) as usize * 2;
            let right = random() & 1 == 0;
            // 6987D0 单独的空图形与九个原层同刻启动，层号相同的动画保留登记顺序。
            let mut effect = d.bodies[start / 2].CreateDrawOnlyObject(now, p, right)?;
            let layers = d.pillars[start..start + 2]
                .iter()
                .chain(&d.dust)
                .chain(&d.vanish);
            effect.attached.reserve(layers.size_hint().0);
            for clip in layers {
                effect.attached.push(clip.start(now, 0.)?);
            }
            effect.attached.sort_by_key(|layer| layer.layer);
            effect.delayed_sound = Some((1300, "ARCTICF_ICE_OUT"));
            effects.push(effect);
            self.outputs
                .push((self.id, p, right, Command::Sound("ARCTICF_ICE_IN".into())));
            break;
        }
        Ok(())
    }

    /// 5FAF70 的首个有效帧触发一次震动；698610 的物件攻击与冰柱发射各自计时，结束动作不再产生新柱。
    pub(in crate::passive_object) fn advance_storm(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        if !self.class_updates || self.dead {
            return Ok(());
        }
        match self.mage_storm.as_deref_mut() {
            Some(StormObject::Lightning { shake }) => {
                if self
                    .animation
                    .as_ref()
                    .is_some_and(|a| GetAnimationFrameIndex(a) >= Some(1))
                    && let Some(shake) = shake.take()
                {
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::Shake(shake),
                    ));
                }
            }
            Some(StormObject::Field {
                phase,
                until,
                timer,
                aura,
                ..
            }) => {
                match *phase {
                    ICE_START if self.animation.as_ref().is_some_and(|a| IsEnd(a)) => {
                        self.ice_phase(ICE_ACTIVE, now)?
                    }
                    ICE_ACTIVE => {
                        // 698740 写 -1 后，下一次 +194 才在 698711 关闭攻击。
                        if until.is_none() {
                            self.attack_enabled = false;
                        } else if until.is_some_and(|t| now.wrapping_sub(t) >= 0) {
                            *until = None;
                        }
                        let radius = aura.aura.radius;
                        let mut range = None;
                        while timer.isOnEvent(now) {
                            range = Some(range.map_or(timer.count(), |n| n));
                        }
                        if let Some(first) = range {
                            for n in first..=timer.count() {
                                self.ice_pillar_effect(n, radius, now, effects)?;
                            }
                        }
                    }
                    ICE_END if self.animation.as_ref().is_some_and(|a| IsEnd(a)) => self.destroy()?,
                    _ => {}
                }
            }
            Some(StormObject::Manager { duration, .. }) => {
                if self.hp.is_some_and(|hp| hp <= 0)
                    || now.wrapping_sub(self.motion.spawn.at) >= *duration
                {
                    self.destroy()?;
                }
            }
            Some(StormObject::Piece { fade: Some(at), .. }) if now.wrapping_sub(*at) >= 300 => {
                self.destroy()?
            }
            _ => {}
        }
        Ok(())
    }

    /// 69F7A0 的敌方减速只覆盖内外半径之间，697DA0 对冰场另有 Z 上限。共享 578320 的成员及同类覆盖规则。
    pub(in crate::passive_object) fn scan_storm(
        &mut self,
        now: i32,
        team: u16,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        let owner = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        match self.mage_storm.as_deref_mut() {
            Some(StormObject::Manager {
                inner,
                height,
                slow,
                aura,
                ..
            }) => {
                aura.scan_selected(
                    now,
                    owner.position,
                    actors.iter().copied().filter(|t| {
                        t.position[2] <= *height
                            && changes.enemy(owner, *t)
                            && !object_in_range(owner.position, t.position, *inner)
                    }),
                    30,
                    |_| {},
                );
                for &id in &aura.members {
                    changes.insert_pair(
                        id,
                        0x32,
                        [change(stat::MOVE_SPEED, slow[0]), change(stat::ATTACK_SPEED, slow[1])],
                        |old, new| old <= new,
                    );
                }
            }
            Some(StormObject::Field {
                phase: ICE_ACTIVE,
                height,
                aura,
                ..
            }) if aura.aura.change.value != 0. => {
                aura.scan_selected(
                    now,
                    owner.position,
                    actors
                        .iter()
                        .copied()
                        .filter(|t| t.position[2] <= *height && changes.enemy(owner, *t)),
                    250,
                    |_| {},
                );
                for &id in &aura.members {
                    changes
                        .insert_single(id, 0x33, aura.aura.change.clone(), |old, new| old <= new);
                }
            }
            _ => {}
        }
    }
}

impl ObjectWorld {
    /// 731280 取当前来源尚未进入消失的法阵，接收端可在角色出手后才收到物件标识。
    pub(crate) fn strike_ice_field(&mut self, id: Option<u32>, now: i32) -> Result<bool> {
        if let Some(o) = self.instances.iter_mut().rev().find(|o| {
            !o.dead
                && id.is_none_or(|id| id == o.id)
                && matches!(
                    o.mage_storm.as_deref(),
                    Some(StormObject::Field { phase: ICE_START | ICE_ACTIVE, .. })
                )
        }) {
            o.ice_strike(now);
            return Ok(true);
        }
        Ok(false)
    }
    /// 72B850 离开连续施法后切换状态四，消失动作结束再注销，其他场地对象不受影响。
    pub(crate) fn end_ice_field(&mut self, now: i32) -> Result<()> {
        for o in &mut self.instances {
            if !o.dead
                && matches!(
                    o.mage_storm.as_deref(),
                    Some(StormObject::Field { phase: ICE_START | ICE_ACTIVE, .. })
                )
            {
                o.ice_phase(ICE_END, now)?;
            }
        }
        Ok(())
    }
}
