//! 578F40 的个人保护附加，受体按同类上限替换，技能参数只由施放者释放时读取。
use dnf_pvf::equipment::change_status as stat;
use crate::character::damage::FallKind;
use crate::character::runtime::skill_on::buff_category;
use crate::global::attack::GetAttackType;
use crate::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
mod lightning;
mod peer;
#[cfg(test)]
#[path = "protection_test.rs"]
mod tests;
mod visual;

use crate::{
    attack::AttackInfo,
    character::{
        hp::DeferredDeath,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        runtime_resources::ActionOutput,
        state::{CharacterState, DamagePhase},
    },
    combat::defense_response::DefenseResponse,
    jobs::{
        common::{CommonSkills, ICON_SOUND, Visual},
        priest::blessing::{rate, scale},
    },
    numeric::truncate_i32,
    particle_scene::ParticleScene,
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, bail};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use lightning::Revenge;
use std::sync::Arc;
use visual::{Layers, Resources};

type Id = [u16; 2];
use crate::jobs::constants::priest::EMBLEM;
use crate::jobs::constants::priest::FOUNTAIN;
use crate::jobs::constants::priest::LIGHT;
use crate::jobs::constants::priest::REVENGE;
use crate::jobs::constants::priest::HEAL_WIND as WIND;

/// DE46C4、DE53EC、DE4804、DE4764 的创建数据，含受体实际绘制所需的原版资源。
#[derive(Clone)]
pub(crate) struct Protection {
    source: Option<Id>,
    resources: Option<Arc<Resources>>,
    duration: i32,
    effect: Kind,
    receiver: Option<Box<Receiver>>,
}

/// 5D5BF0 的等级参数属于实际受益者，只在决斗场且需要登记换算时保留施法资料。
#[derive(Clone)]
struct Receiver {
    skill: crate::skill::CNRDSkill,
    modifier: SkillModifierChain,
    level: i32,
    rates: [f32; 2],
}

#[derive(Clone)]
enum Kind {
    Emblem([i32; 4], Emblem),
    Fountain(i32, Fountain),
    Shield(Shield),
    Revenge([i32; 2], Revenge),
}

#[derive(Clone, Copy)]
struct Emblem {
    rate: f32,
    remaining: i32,
    source_hp: i32,
    source_defense: [i32; 2],
}

#[derive(Clone, Copy)]
struct Fountain {
    // 5DE4CC 仅存放 S2，5DEAC0 和 5DEAD6 的退出时钟另由两处 7D0h 指定。
    _static_time: i32,
    restore: i32,
    radius: i32,
    values: [i32; 3],
    lock: DeferredDeath,
    stage: LifeStage,
}

#[derive(Clone, Copy, PartialEq)]
enum LifeStage {
    Active,
    Falling,
    Recovering(i32),
    WaitingForAngel,
}

// 5DEAC0、5DEAD6 和 5DEAF6 共用同一立即数。S2 写入 +8C，并不设置这三个时钟。
const LIFE_RECOVERY_MS: i32 = 0x7d0;

#[derive(Clone, Copy)]
struct Shield {
    capacity: i32,
    wind: bool,
}

struct Attached<T> {
    order: u64,
    source: Option<Id>,
    effect: T,
}

/// 仅挂接或拥有这些技能的对象保留运行时资料，其他职业无需预载圣职者资源。
#[derive(Default)]
pub(crate) struct ProtectionState {
    resources: Option<Arc<Resources>>,
    current: Option<Box<Current>>,
}

#[derive(Default)]
struct Current {
    emblem: Option<Attached<Emblem>>,
    fountain: Option<Attached<Fountain>>,
    shield: Option<Attached<Shield>>,
    revenge: Option<Attached<Revenge>>,
    layers: Layers,
    peer: peer::Notifications,
    replay_shield: bool,
}

/// 只在施放者加载一次。同一份 ANI、PTL 与 24012 的只读声明随附加交付。
pub(crate) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
    let protection = &mut r.common_skills.priest_protection;
    if protection.resources.is_none() {
        protection.resources = Some(Arc::new(Resources::load(a)?));
    }
    Ok(())
}

impl ProtectionState {
    /// 新副本释放所有生效实例，保留已解析的原始声明。
    pub(in crate::jobs) fn reset(&mut self) {
        self.current = None;
    }
}

impl Protection {
    /// 7759C1、776C7F、777256、777FC2 用技能当前等级和装备修正，禁止调用时再读受益者技能。
    pub(crate) fn from_skill(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        id: i32,
    ) -> Result<Self> {
        let skill = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("未学习个人保护技能")?;
        let duration = GetLevelData(skill, 0, skill.level, Some(m));
        let level = |col, category, modifier: &mut SkillModifierChain| {
            skill.scaled_level_data(col, i32::from(r.level), category, Some(modifier))
        };
        let effect = match id {
            EMBLEM => {
                let (vit, spr) = if r.resources.statuses.mode == 4 {
                    (13, 13)
                } else {
                    (4, 6)
                };
                let stats = [
                    scale(r, level(1, 1, m), 2, GetIntData(skill, 3, Some(m)))?,
                    scale(r, level(2, 1, m), 3, GetIntData(skill, 4, Some(m)))?,
                    level(3, vit, m),
                    level(4, spr, m),
                ];
                Kind::Emblem(
                    stats,
                    Emblem {
                        rate: (f64::from(GetIntData(skill, 2, Some(m))) * f64::from(0.01_f32))
                            as f32,
                        remaining: level(5, 13, m),
                        source_hp: r.hp.value,
                        source_defense: r.shared_defense(),
                    },
                )
            }
            FOUNTAIN => Kind::Fountain(
                scale(r, level(1, 13, m), 2, GetIntData(skill, 3, Some(m)))?,
                Fountain {
                    _static_time: GetIntData(skill, 2, Some(m)),
                    restore: scale(r, level(2, 13, m), 2, GetIntData(skill, 4, Some(m)))?,
                    radius: GetIntData(skill, 5, Some(m)) / 2,
                    values: [level(3, 13, m), level(4, 13, m), level(5, 13, m)],
                    lock: Default::default(),
                    stage: LifeStage::Active,
                },
            ),
            LIGHT => Kind::Shield(Shield {
                capacity: truncate_i32(f64::from(level(1, 13, m) as f32) * r.attributes.scaling(2)),
                wind: false,
            }),
            REVENGE => Kind::Revenge(
                [
                    level(1, 1, m),
                    level(
                        2,
                        if r.resources.statuses.mode == 4 {
                            13
                        } else {
                            6
                        },
                        m,
                    ),
                ],
                Revenge::read(skill, m),
            ),
            _ => bail!("无此个人保护技能 {id}"),
        };
        let receiver = if skill.registered_rate(0).is_some() && matches!(id, EMBLEM | REVENGE) {
            let rates = if id == EMBLEM {
                [
                    rate(r, 2, GetIntData(skill, 3, Some(m)))?,
                    rate(r, 3, GetIntData(skill, 4, Some(m)))?,
                ]
            } else {
                [1., 1.]
            };
            Some(Box::new(Receiver {
                skill: skill.clone(),
                modifier: m.clone(),
                level: r.level.into(),
                rates,
            }))
        } else {
            None
        };
        Ok(Self {
            source: r.network_identity,
            duration,
            effect,
            receiver,
            resources: r.common_skills.priest_protection.resources.clone(),
        })
    }

    /// 760766 模式一与圣光守护共用类别，容量由圣愈之风的名单处理端算出。
    pub(crate) fn heal_wind(r: &CharacterRuntime, duration: i32, capacity: i32) -> Self {
        Self {
            source: r.network_identity,
            duration,
            receiver: None,
            effect: Kind::Shield(Shield {
                capacity,
                wind: true,
            }),
            resources: r.common_skills.priest_protection.resources.clone(),
        }
    }

    /// 578F40 以受体上同类的顺序号绑定实际消费者，外来附加不覆盖本职业同号技能。
    pub(crate) fn apply(mut self, target: &mut CharacterRuntime, now: i32) -> Result<()> {
        if target.hp.dead {
            return Ok(());
        }
        if let Some(mut recv) = self.receiver.take() {
            recv.skill.set_receiver_level(target.level.into());
            let defense = |i: i32, m: &mut SkillModifierChain| {
                recv.skill.scaled_level_data(i, recv.level, 1, Some(m))
            };
            match &mut self.effect {
                Kind::Emblem(stats, _) => {
                    for i in 0..2 {
                        let value = defense(1 + i as i32, &mut recv.modifier);
                        stats[i] = truncate_i32(f64::from(value as f32) * f64::from(recv.rates[i]));
                    }
                }
                Kind::Revenge(stats, lightning) => {
                    stats[0] = defense(1, &mut recv.modifier);
                    *lightning = Revenge::read(&recv.skill, &mut recv.modifier);
                }
                _ => {}
            }
        }
        let (id, category, icon, changes) = match &self.effect {
            Kind::Emblem(v, _) => (
                EMBLEM,
                buff_category::EMBLEM,
                Some(42),
                stats(
                    [stat::PHYSICAL_DEFENSE, stat::MAGICAL_DEFENSE, stat::VITALITY, stat::SPIRIT],
                    *v,
                ),
            ),
            Kind::Fountain(regen, _) => (FOUNTAIN, buff_category::FOUNTAIN, Some(40), stats([stat::HP_REGEN], [*regen])),
            Kind::Shield(Shield { wind: false, .. }) => (LIGHT, 0x48, Some(44), Vec::new()),
            Kind::Shield(_) => (WIND, 0x48, None, Vec::new()),
            Kind::Revenge(v, _) => (REVENGE, buff_category::REVENGE, Some(39), stats([stat::MAGICAL_DEFENSE, stat::SPIRIT], *v)),
        };
        let clock_origin = target.resources.now_ms.wrapping_sub(GetObjectTime(target));
        let c = &mut target.common_skills;
        let effect = c.replace_foreign(category, id, now, self.duration, changes);
        effect.clear_on_death = id == FOUNTAIN;
        let order = effect.order;
        if let Some(icon) = icon {
            c.show_timed_icon(id, icon, now, target.height)?;
            target.resources.play(ICON_SOUND);
        }
        let state = &mut c.priest_protection;
        if self.resources.is_some() {
            state.resources = self.resources;
        }
        let current = state.current.get_or_insert_with(Default::default);
        let source = self.source;
        match self.effect {
            Kind::Emblem(_, effect) => {
                current.emblem = Some(Attached {
                    order,
                    source,
                    effect,
                })
            }
            Kind::Fountain(_, effect) => {
                current.peer.awaiting_restore = None;
                current.fountain = Some(Attached {
                    order,
                    source,
                    effect,
                })
            }
            Kind::Shield(effect) => {
                if current.shield.is_some() {
                    target
                        .resources
                        .outputs
                        .push(ActionOutput::StopSoundGroup(9));
                }
                current.replay_shield = false;
                current.shield = Some(Attached {
                    order,
                    source,
                    effect,
                })
            }
            Kind::Revenge(_, effect) => {
                current.revenge = Some(Attached {
                    order,
                    source,
                    effect,
                })
            }
        }
        if let Some(res) = state.resources.as_deref() {
            current.layers.begin(
                res,
                id,
                now,
                target.height,
                self.duration,
                source == target.network_identity,
                clock_origin,
            )?;
        }
        match id {
            EMBLEM => target.resources.play("EOS_TAKE"),
            REVENGE => target.resources.play("ROL_OUT"),
            LIGHT | WIND => target
                .resources
                .outputs
                .push(ActionOutput::StatusLoop("DL_MOVE_LOOP".into(), 9)),
            _ => {}
        }
        Ok(())
    }
}

/// 专用 +0C 的固定追加只参与属性重算，不产生 CNChangeStatus 的下栏记录。
fn stats<const N: usize>(kinds: [i32; N], values: [i32; N]) -> Vec<ChangeStatus> {
    kinds
        .into_iter()
        .zip(values)
        .map(|(kind, value)| crate::global::status::CreateChangeStatus(kind, false, value as f32))
        .collect()
}

impl CommonSkills {
    /// 4BE267 视觉与受击查询共用当前复活阶段。
    pub(in crate::jobs) fn recovering_fountain(&self) -> bool {
        self.protection(|p| p.fountain.as_ref())
            .is_some_and(|a| matches!(a.effect.stage, LifeStage::Recovering(_)))
    }

    /// 5DE99F 和 5DEA9D 分两次读取倒地与落地。仅等待该回调的有效附加需要保留恢复阶段。
    pub(crate) fn awaiting_damage_landing(&self) -> bool {
        self.protection(|p| p.fountain.as_ref()).is_some_and(|a| {
            a.effect.lock.pending
                && matches!(a.effect.stage, LifeStage::Active | LifeStage::Falling)
        })
    }

    /// 跨职业同号效果不能互相占用，消费前还要检查驱散、死亡和换房导致的解绑。
    fn protection<T>(
        &self,
        f: impl FnOnce(&Current) -> Option<&Attached<T>>,
    ) -> Option<&Attached<T>> {
        let v = f(self.priest_protection.current.as_deref()?)?;
        self.attached_order(v.order).then_some(v)
    }
}

impl CharacterRuntime {
    /// 5DE950 在持有者坐标推进光环，原始等级值按 5DEBF0 的行种类在范围入口换算。
    pub fn fountain_aura(&self) -> Option<(i32, [i32; 3])> {
        self.fountain_instance()
            .map(|(_, radius, values)| (radius, values))
    }

    /// 77C69D 的范围模块属于父附加，每次 578F40 重装得到新序号，持有者的网络身份可以不变。
    pub(super) fn fountain_instance(&self) -> Option<(u64, i32, [i32; 3])> {
        if self.hp.dead {
            return None;
        }
        let v = self.common_skills.protection(|p| p.fountain.as_ref())?;
        Some((v.order, v.effect.radius, v.effect.values))
    }

    /// 5DE020 属于赋值时的 +34。控制席已发原值，观察席收到同一非正请求也锁在一点，不重发。
    pub(crate) fn intercept_fountain(&mut self, value: i32) -> i32 {
        if self.hp.dead {
            return value;
        }
        let c = &mut self.common_skills;
        let Some(v) = c.protection(|p| p.fountain.as_ref()) else {
            return value;
        };
        if value > 0 && !v.effect.lock.pending {
            return value;
        }
        let order = v.order;
        c.clear_order_changes(order);
        let f = &mut c
            .priest_protection
            .current
            .as_mut()
            .unwrap()
            .fountain
            .as_mut()
            .unwrap()
            .effect;
        f.lock.intercept(value)
    }

    /// 5DCD20 查询只读，累计量只在 5DD060 的实际命中回调扣除。
    pub(crate) fn absorbs_hit(&self, attack: &AttackInfo) -> bool {
        self.common_skills
            .protection(|p| p.shield.as_ref())
            .is_some_and(|v| v.effect.capacity > 0 && (v.effect.wind || GetAttackType(attack) == 0))
    }

    /// 4BCF50 保护类别优先于附加的百分比回调。类别一保留霸体响应。
    pub(in crate::jobs) fn protection_defense(
        &self,
        attack: &AttackInfo,
        response: &mut DefenseResponse,
    ) {
        if response.kind != 3 && self.absorbs_hit(attack) {
            response.kind = response.kind.max(1);
            response.damage_percent = 0;
        }
    }

    /// 5DD060 在六回调结束后调用。一次完整防御可耗尽剩余容量，本击不溢出到 HP。
    pub(crate) fn consume_shield(
        &mut self,
        attack: &AttackInfo,
        damage: i32,
        direction: MovementDirection,
    ) -> Result<()> {
        if !self.absorbs_hit(attack) {
            return Ok(());
        }
        let now = self.resources.now_ms;
        let p = &mut self.common_skills.priest_protection;
        let current = p.current.as_mut().unwrap();
        let shield = current.shield.as_mut().unwrap();
        self.resources.play("DL_DEFENCE");
        if let Some(res) = p.resources.as_deref() {
            current.layers.shield_hit(
                res,
                shield.effect.wind,
                now,
                direction == MovementDirection::Left,
            )?;
        }
        if self.controlling && damage > 0 {
            shield.effect.capacity = shield.effect.capacity.saturating_sub(damage);
            if shield.effect.capacity <= 0 {
                current
                    .peer
                    .break_shield(shield.source, self.network_identity);
                self.break_shield(true)?;
            }
        }
        Ok(())
    }

    /// 5DD1E0 在破碎帧立即停止防御，单独保留消失动画和破碎粒子的生命周期。
    fn break_shield(&mut self, broken: bool) -> Result<()> {
        let c = &mut self.common_skills;
        let Some(v) = c
            .priest_protection
            .current
            .as_mut()
            .and_then(|p| p.shield.take())
        else {
            return Ok(());
        };
        c.detach_order(v.order);
        self.resources.outputs.push(ActionOutput::StopSoundGroup(9));
        let state = &mut c.priest_protection;
        if let Some(res) = state.resources.as_deref() {
            state.current.as_mut().unwrap().layers.end_shield(
                res,
                v.effect.wind,
                broken,
                self.resources.now_ms,
            )?;
        }
        Ok(())
    }

    /// 5DEAB1 的事件一是独立的 +211C 门，不撤销其他来源的无敌、受击框和霸体。
    pub(crate) fn fountain_protected(&self) -> bool {
        self.common_skills.recovering_fountain()
    }

    /// 472690、5AEEC6 的零时长 CNChangeHp，+80 启用时首次正恢复按 44AB70 的基准生命倍率换算。
    /// 75FD40 的转移量已由施法者防御修正，传入的 +80 是零。5AEF50 的 +40C 一律传零。
    fn instant_change_hp(&mut self, amount: i32, adjust: bool) -> Result<()> {
        use crate::character::equipment_effects::Restore;
        let now = self.resources.now_ms;
        let scaled = if adjust && amount > 0 {
            self.positive_hp_change(amount)
        } else {
            amount
        };
        let mut change = Restore::new(true, false, scaled, 0, 0, now);
        let delta = change.hit_change(now, IsMyControlObject(self));
        if delta != 0 {
            self.request_hp(self.hp.value.wrapping_add(delta), false)?;
        }
        Ok(())
    }

    /// 5DE950 按倒地状态进入、落地恢复和天使动画三个阶段结算，恢复前先撤锁。
    fn advance_fountain(&mut self, now: i32) -> Result<()> {
        let c = &mut self.common_skills;
        let Some(v) = c.protection(|p| p.fountain.as_ref()) else {
            return Ok(());
        };
        if self.hp.dead || !v.effect.lock.pending {
            return Ok(());
        }
        let order = v.order;
        let p = c.priest_protection.current.as_mut().unwrap();
        let f = &mut p.fountain.as_mut().unwrap().effect;
        // 外部动作打断了落地，重新通过 5DE9B9 的待发动作和控制权门。观察席继续等待 05h。
        if f.stage == LifeStage::Falling && GetState(&self.action) != CharacterState::Damage {
            f.stage = LifeStage::Active;
        }
        match f.stage {
            LifeStage::Active if GetState(&self.action) == CharacterState::Damage => {
                f.stage = LifeStage::Falling;
            }
            LifeStage::Active
                if self.controlling
                    && self
                        .queue
                        .pending
                        .as_ref()
                        .is_none_or(|s| s.state != CharacterState::Damage) =>
            {
                AddSetStatePacketActiveObject(
                    &mut self.queue,
                    CharacterState::Damage,
                    FallKind::Power.impact(400, 400),
                    3,
                    true,
                );
            }
            LifeStage::Falling
                if GetState(&self.action) == CharacterState::Damage
                    && crate::global::state::GetDownState(&self.action) == DamagePhase::Recovery =>
            {
                f.stage = LifeStage::Recovering(now.wrapping_add(LIFE_RECOVERY_MS));
                // 5DEADC → 4A7960(1, 7D0h, 0) 仅暂停主体、物理与状态时钟。
                self.pause_for_hit(LIFE_RECOVERY_MS)?;
                return Ok(());
            }
            LifeStage::Recovering(end) if now.wrapping_sub(end) >= 0 => {
                // B48B70 的保护已到期。5DEB24 仍须等 +D8 为三，不能因角色在空中延长保护。
                f.stage = LifeStage::WaitingForAngel;
            }
            _ => {}
        }
        if f.stage == LifeStage::WaitingForAngel && p.layers.life_ready() {
            let amount = f.restore;
            if !self.controlling {
                p.peer.awaiting_restore = self.network_identity;
            }
            c.detach_order(order);
            self.instant_change_hp(amount, true)?;
            self.resources.play("FOL_OUT_02");
        }
        Ok(())
    }

    /// 角色的物件表、粒子场景与附加时钟同帧更新，受击不会重复登记。
    pub(in crate::jobs) fn advance_protection(
        &mut self,
        world: &mut ObjectWorld,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        if self.common_skills.priest_protection.current.is_none() {
            return Ok(());
        }
        let now = self.resources.now_ms;
        self.advance_fountain(now)?;
        let position = self.position();
        let right = GetDirection(&self.resources) == MovementDirection::Right;
        let c = &mut self.common_skills;
        let mut p = c.priest_protection.current.take().unwrap();
        p.emblem.take_if(|v| !c.attached_order(v.order));
        p.fountain.take_if(|v| !c.attached_order(v.order));
        if p.shield.take_if(|v| !c.attached_order(v.order)).is_some() {
            self.resources.outputs.push(ActionOutput::StopSoundGroup(9));
        } else if std::mem::take(&mut p.replay_shield) && p.shield.is_some() {
            // 5DCB10 重新进入地图后仅恢复仍持有的第九组循环声。
            self.resources
                .outputs
                .push(ActionOutput::StatusLoop("DL_MOVE_LOOP".into(), 9));
        }
        p.revenge.take_if(|v| !c.attached_order(v.order));
        if let Some(res) = c.priest_protection.resources.as_deref() {
            p.layers.advance(
                res,
                particles,
                now,
                position,
                right,
                p.fountain.as_ref().map(|f| f.effect.stage),
                p.emblem.is_some(),
                p.shield.is_some(),
                p.revenge.is_some(),
                || self.damage.random_value(),
            )?;
            p.peer.create_bolts(world, res, self.controlling)?;
        }
        c.priest_protection.current = Some(p);
        Ok(())
    }
}
