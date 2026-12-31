//! 7113B7 机器人设置动作、70979E 受击时的追击者、708C36 充能通知。
use crate::jobs::constants::job;
use crate::jobs::constants::gunner as skill_id;
use crate::global::animation::{GetCurrentAnimation, GetDelaySum};
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getJob};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use super::{
    super::{
        GunnerState,
        ordnance::{Ordnance, Robot},
    },
    air,
};
use crate::{
    character::{
        action_entry::ActionEntryRequest,
        charge::{ChargeInput, ChargeTime, SkillHold},
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_use::{SkillUseOptions, SkillUseState},
    },
    jobs::player::{FollowingEffect, PlayerCharacter, PlayerEffects},
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;
use std::cell::Cell;

/// 7113B7 设置动作与 70979E 受击设置共用追击者的 SKL 号。
pub(in crate::jobs::gunner) use crate::jobs::constants::gunner::RX78;

/// 722D1B 从 DDACBC 依次查询。男枪的最后一项指向 60018。
pub(in crate::jobs) use crate::jobs::constants::gunner::EZ8;
/// 按 DDACBC 的查询顺序排列四种机器人设置技能。
pub(crate) const SET_SKILLS: [i32; 4] = [RX78, EZ8, skill_id::ROBOT_EXS, skill_id::ROBOT_TEMPESTER];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Model {
    Runner,
    Countdown {
        delayed: bool,
    },
    Viper {
        bullet: i32,
        interval: i32,
        burst: i32,
        rest: i32,
        angles: [i32; 2],
    },
    Tempester(air::Tempester),
}

impl Model {
    /// 7113DC…7114E0，表中的技能号不能直接当作怪物模板号。
    pub(crate) fn template(self) -> u16 {
        match self {
            Self::Runner => 60002,
            Self::Countdown { .. } => 60003,
            Self::Viper { .. } => 60004,
            Self::Tempester(skill) => skill.template,
        }
    }
}

/// 攻击中断和同帧反击召唤不能覆盖彼此；各自的 16h 在落地后才核销。
pub(crate) struct Control {
    pub(in crate::jobs) keys: ChargeInput,
    pub(in crate::jobs) commands: super::commands::Commands,
    setup: Option<(i32, [i32; 2], u8)>,
    charge_fx: [EffectClip; 2],
    pub(crate) power: [std::sync::Arc<crate::particle_scene::GraphicSource>; 2],
    shown: bool,
    pub(crate) release: Option<SkillEffectPacket<2>>,
    pub(crate) crisis: Cell<Option<Robot>>,
}

impl Control {
    /// 722FBE 预取两个独立的满蓄动画，只有到达上限才创建实例。
    pub(in crate::jobs::gunner) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self {
            keys: Default::default(),
            commands: super::commands::Commands::load(pvf)?,
            setup: None,
            shown: false,
            release: None,
            crisis: Cell::new(None),
            power: [
                crate::global::particle::CreateParticleCreater(
                    pvf,
                    "common/commoneffect/particle/powerspeedhpup.ptl",
                )?,
                crate::global::particle::CreateParticleCreater(
                    pvf,
                    "character/gunner/effect/particle/robotics.ptl",
                )?,
            ],
            charge_fx: [
                EffectClip::load(
                    pvf,
                    "character/gunner/effect/animation/robotez8fullcharge2.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/gunner/effect/animation/robotez8fullcharge1.ani",
                )?,
            ],
        })
    }
    /// 70C31E 和 7012D0 在离开房间时撤销未交付的按键、通知和召唤。
    pub(in crate::jobs::gunner) fn reset(&mut self, _leaving: bool) {
        self.setup = None;
        self.shown = false;
        self.release = None;
        self.crisis.set(None);
        self.commands.reset();
    }
    /// 70C33E 将两份满蓄附层从角色上卸下，保留已发出的 1A。
    pub(in crate::jobs::gunner) fn leave(&mut self, fx: &mut PlayerEffects) {
        self.setup = None;
        self.shown = false;
        fx.following
            .retain(|e| !self.charge_fx.iter().any(|c| c.path == e.path));
    }
    /// AD8720 按主体当前速度扣除整个起手，余下部分以状态计时器计算。
    fn elapsed(r: &CharacterRuntime) -> Option<i32> {
        let duration = GetDelaySum(GetCurrentAnimation(&r.resources.motions)?.1);
        Some(
            ChargeTime::elapsed(&r.resources)
                .saturating_sub(duration)
                .max(0),
        )
    }
    /// 在准备和蓄力时使用同一组按键，进度显示不触发松键或冷却。
    pub(in crate::jobs) fn hold(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> SkillHold {
        if !matches!(self.setup, Some((EZ8, ..))) {
            return SkillHold::default();
        }
        let limit = GetIntData(&r.skills.skills[&EZ8], 0, Some(m));
        SkillHold::active(Self::elapsed(r).unwrap_or_default(), limit)
    }
}

/// 709860…7098E9、6FDD2E 先抽 X、Y，再抽方向，最后抽高度，按协议顺序写入八字节。
pub(crate) fn launch_data(mut draw: impl FnMut() -> u32) -> [u8; 8] {
    let mut data = [0; 8];
    for n in [0, 2] {
        data[n..n + 2].copy_from_slice(&((draw() % 50 + 25) as u16).to_le_bytes());
    }
    data[6] = 1 - (draw() % 2) as u8;
    data[7] = 3 - (draw() % 2) as u8;
    data[4..6].copy_from_slice(&((draw() % 60 + 40) as u16).to_le_bytes());
    data
}

/// 9458F0 两个水平轴不能传入垂直方向，抛射参数只能由发送端在对应区间内选择。
pub(crate) fn valid_launch(data: &[u8]) -> bool {
    let &[a, b, c, d, e, f, x, y] = data else {
        return false;
    };
    (25..75).contains(&u16::from_le_bytes([a, b]))
        && (25..75).contains(&u16::from_le_bytes([c, d]))
        && (40..100).contains(&u16::from_le_bytes([e, f]))
        && x <= 1
        && (2..=3).contains(&y)
}

impl Robot {
    /// 7CC39F、7CB2C3、7C9E11 分别读取当前拥有者的技能。只在创建时固定攻击资料。
    fn snapshot(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        id: i32,
        level: u8,
        origin: [i32; 2],
        charge: i32,
    ) -> Result<Self> {
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned robot")?;
        let mut fixed = 0;
        let (model, lifetime, scale, bonus) = match id {
            RX78 => {
                let percent = GetAttackBonusRate(s, 1, Some(m));
                fixed = crate::jobs::basic::normalized_power(percent, GetPower(s, 3, Some(m)))
                    .context("invalid RX78 attack")?;
                (
                    Model::Runner,
                    GetLevelData(s, 2, s.level, Some(m)),
                    GetIntData(s, 1, Some(m)),
                    percent - 100,
                )
            }
            EZ8 => {
                let limit = GetIntData(s, 0, Some(m));
                ensure!((0..=limit).contains(&charge), "invalid Ez-8 charge");
                let (delay, _) = ChargeTime::fixed(limit)?.resolve(
                    charge,
                    GetLevelData(s, 4, s.level, Some(m)),
                    GetLevelData(s, 5, s.level, Some(m)),
                )?;
                (
                    Model::Countdown { delayed: delay > 0 },
                    GetLevelData(s, 2, s.level, Some(m)).wrapping_add(delay),
                    GetLevelData(s, 3, s.level, Some(m)),
                    GetAttackBonusRate(s, 1, Some(m)) - 100,
                )
            }
            skill_id::ROBOT_EXS => {
                // 7C9F9C 取实际武器槽。7C9FD1 对两种武器的爆炸和子弹分别折算百分比。
                let special = matches!(m.slots[9].item_index, Some(0x7df1 | 0x7e0b));
                let adjust = |percent: i32| {
                    if special {
                        crate::numeric::truncate_i32(f64::from(percent) * 1.25 - 100.)
                    } else {
                        percent - 100
                    }
                };
                let v = Model::Viper {
                    bullet: adjust(GetAttackBonusRate(s, 1, Some(m))),
                    interval: GetIntData(s, 0, Some(m)),
                    burst: GetIntData(s, 1, Some(m)),
                    rest: GetIntData(s, 2, Some(m)),
                    angles: [GetIntData(s, 3, Some(m)), GetIntData(s, 4, Some(m))],
                };
                (
                    v,
                    GetLevelData(s, 3, s.level, Some(m)),
                    100,
                    adjust(GetAttackBonusRate(s, 2, Some(m))),
                )
            }
            skill_id::ROBOT_TEMPESTER => (Model::Tempester(air::tempester(r, m)?), 0, 0, 0),
            _ => anyhow::bail!("unknown robot skill"),
        };
        let [a, b] = (scale as u16).to_le_bytes();
        let [c, d] = (bonus as i16).to_le_bytes();
        Ok(Self {
            level,
            model,
            lifetime,
            fixed,
            data: [a, b, c, d],
            origin,
            right: GetDirection(&r.resources) == Direction::Right,
            double: false,
            second: false,
            launch: None,
        })
    }
}

impl Ordnance {
    /// 7113B7 从本次动作保存怪物等级。接收席等待 Ez-8 的实际蓄力通知。
    pub(in crate::jobs::gunner) fn begin_robot(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        entry: ActionEntryRequest,
    ) -> Result<()> {
        let &[id, x, y, -1] = entry.arguments.as_slice() else {
            anyhow::bail!("invalid robot request")
        };
        let [px, py, _] = r.position();
        // 7113B7 读取 05 的 X/Y。仅本地按施法者脚底计算偏移，观察端另由 16h 逐项核对，地图校验在安装时执行。
        ensure!(
            SET_SKILLS.contains(&id)
                && if r.controlling {
                    py == y && px.abs_diff(x) == 30
                } else {
                    i16::try_from(x).is_ok() && i16::try_from(y).is_ok()
                },
            "invalid robot placement"
        );
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned robot")?;
        let level = GetLevelData(s, 0, s.level, Some(&mut env.modifier)).try_into()?;
        Self::begin(r, env, entry, id, 34)?;
        let female = getJob(env) == job::AT_GUNNER;
        let (set, voice) = match id {
            RX78 => (
                Some("ROBOT_SET_01"),
                if female {
                    "R_FG_LRUNNER"
                } else {
                    "GN_LADNRUNNER"
                },
            ),
            EZ8 => (
                Some("ROBOT_SET_02"),
                if female {
                    "R_FG_CDOWN"
                } else {
                    "R_GN_COUNTDOWN"
                },
            ),
            skill_id::ROBOT_EXS => (
                Some("ROBOT_SET_03"),
                if female { "FG_VIPER" } else { "GN_VIPER" },
            ),
            skill_id::ROBOT_TEMPESTER => (None, if female { "FG_GFORCE" } else { "GN_TRMPESTER" }),
            _ => unreachable!(),
        };
        if let Some(tag) = set {
            r.resources.play(tag);
        }
        r.resources.play(voice);
        self.pending.set(None);
        self.mechanic.setup = Some((id, [x, y], level));
        if !IsMyControlObject(r) && id != EZ8 {
            self.prepare_robot(r, &mut env.modifier, 0)?;
        }
        Ok(())
    }

    /// 72312D 只对主动设置 27 使用 L1 千分比。受击分支不执行第二次抽签。
    fn prepare_robot(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        charge: i32,
    ) -> Result<()> {
        let Some((id, origin, level)) = self.mechanic.setup.take() else {
            return Ok(());
        };
        let mut robot = Robot::snapshot(r, m, id, level, origin, charge)?;
        if id == RX78
            && let Some(s) = GetSkill(&r.skills, skill_id::RX78_OF_CRISIS).filter(|s| s.level > 0)
        {
            let rate = GetLevelData(s, 1, s.level, Some(m));
            robot.double = if IsMyControlObject(r) {
                ((r.damage.random_value() % 1000) as i32) < rate
            } else {
                rate > 0
            };
        }
        self.pending.set(Some(robot));
        Ok(())
    }

    /// 722E98…723113 满蓄不自动松手，按键在起手前松开也必须等主体结束。
    pub(in crate::jobs::gunner) fn complete_robot(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        down: bool,
        fx: &mut PlayerEffects,
    ) -> Result<bool> {
        let mut charge = 0;
        if matches!(self.mechanic.setup, Some((EZ8, ..))) {
            let limit = GetIntData(&r.skills.skills[&EZ8], 0, Some(m));
            ensure!(limit > 0, "invalid Ez-8 charge time");
            charge = Control::elapsed(r)
                .context("missing robot motion")?
                .min(limit);
            if down {
                if !self.mechanic.shown && charge >= limit {
                    // 723073…7230E5 经 449870 反向，世界坐标的 Y 前移一像素、Z 向上二十七。
                    let right = GetDirection(&r.resources) == Direction::Right;
                    for clip in &self.mechanic.charge_fx {
                        fx.following.push(FollowingEffect {
                            variation: [0; 2],
                            path: clip.path.into(),
                            animation: clip.start(r.resources.now_ms)?,
                            mirrored: right,
                            offset: [if right { 20 } else { -20 }, 1, 27],
                        });
                    }
                    self.mechanic.shown = true;
                }
                return Ok(false);
            }
            if let Some(identity) = r.network_identity {
                self.mechanic.release = Some(SkillEffectPacket {
                    identity,
                    skill: EZ8 as u8,
                    data: u16::try_from(charge)?.to_le_bytes(),
                });
            }
        }
        self.prepare_robot(r, m, charge)?;
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 708C36 的 WORD 不由观察席按其本地延迟推算。无对应动作、超限和重放不消费。
    pub fn receive_ez8_charge(&mut self, p: SkillEffectPacket<2>) -> Result<bool> {
        let Some(o) = &mut self.gunner_actions.ordnance else {
            return Ok(false);
        };
        o.receive_ez8_charge(&mut self.runtime, &mut self.skill_environment.modifier, p)
    }

    /// 角色受击入口只借出本次召唤实际使用的资料。
    pub(in crate::jobs) fn crisis_hit(&mut self, attack: &crate::attack::AttackInfo) -> Result<()> {
        if let Some(o) = &mut self.gunner_actions.ordnance {
            o.crisis_hit(
                &mut self.runtime,
                &mut self.usage,
                &mut self.skill_environment,
                attack,
            )?;
        }
        Ok(())
    }
}

impl crate::jobs::gunner::Actions {
    /// 946D55 未学习反击或没有控制权时跳过受击附加。
    pub(in crate::jobs) fn has_hit_appendages(&self, r: &CharacterRuntime) -> bool {
        self.ordnance.is_some() && IsMyControlObject(r) && GetSkillLevel(&r.skills, skill_id::RX78_OF_CRISIS) > 0
    }
    /// 先登记觉醒被动的技能观察，再处理 19h 本次召唤。
    pub(in crate::jobs) fn observe_skill(
        &self,
        index: i32,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        if let Some(a) = &self.awakening {
            a.observe_skill(index, r, m)?;
        }
        if index == skill_id::RX78_OF_CRISIS
            && let Some(o) = &self.ordnance
        {
            o.crisis_used(r, m)?;
        }
        Ok(())
    }
}

impl Ordnance {
    /// 708C36 按当前设置资格、身份和本次静态列核验松手时间。
    fn receive_ez8_charge(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        p: SkillEffectPacket<2>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || Some(p.identity) != r.network_identity
            || i32::from(p.skill) != EZ8
            || GetState(&r.action).job::<GunnerState>() != Some(GunnerState::Robot)
            || !matches!(self.mechanic.setup, Some((EZ8, ..)))
        {
            return Ok(false);
        }
        let charge = i32::from(u16::from_le_bytes(p.data));
        if charge > GetIntData(&r.skills.skills[&EZ8], 0, Some(m)) {
            return Ok(false);
        }
        self.prepare_robot(r, m, charge)?;
        Ok(true)
    }

    /// 70979E…709963。被击使用 42 自己的冷却，27 只提供召唤等级与攻击资料。
    fn crisis_hit(
        &mut self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        attack: &crate::attack::AttackInfo,
    ) -> Result<()> {
        if !IsMyControlObject(r) || !attack.has_damage() || self.mechanic.crisis.get().is_some() {
            return Ok(());
        }
        let Some(s) = GetSkill(&r.skills, skill_id::RX78_OF_CRISIS).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let Some(rx) = GetSkill(&r.skills, RX78).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let rate = GetLevelData(s, 0, s.level, Some(&mut env.modifier));
        if (r.damage.random_value() % 100) as i32 >= rate
            || !usage.try_use_skill(
                skill_id::RX78_OF_CRISIS,
                Some(s),
                SkillUseOptions {
                    show_alerts: false,
                    ..SkillUseOptions::STANDARD
                },
                env,
            )?
        {
            return Ok(());
        }
        let [x, y, z] = r.position();
        let m = &mut env.modifier;
        let level = GetLevelData(rx, 0, rx.level, Some(m)).try_into()?;
        let mut robot = Robot::snapshot(r, m, RX78, level, [x, y], 0)?;
        let data = launch_data(|| r.damage.random_value());
        robot.launch = Some((z as i16, data));
        self.mechanic.crisis.set(Some(robot));
        Ok(())
    }

    /// 观察端收到 42 的 19h 后登记一次动作一召唤。随机方向与初速由发起席提供。
    fn crisis_used(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<()> {
        if IsMyControlObject(r) {
            return Ok(());
        }
        let Some(rx) = GetSkill(&r.skills, RX78).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let Some(s) = GetSkill(&r.skills, skill_id::RX78_OF_CRISIS).filter(|s| s.level > 0) else {
            return Ok(());
        };
        if GetLevelData(s, 0, s.level, Some(m)) <= 0 {
            return Ok(());
        }
        let [x, y, z] = r.position();
        let level = GetLevelData(rx, 0, rx.level, Some(m)).try_into()?;
        let mut robot = Robot::snapshot(r, m, RX78, level, [x, y], 0)?;
        robot.launch = Some((z as i16, [0; 8]));
        self.mechanic.crisis.set(Some(robot));
        Ok(())
    }
}
