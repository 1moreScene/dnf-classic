//! 7113B7 机器人设置动作、70979E 受击时的追击者、708C36 充能通知。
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
        skill_use::SkillUseOptions,
    },
    jobs::player::{FollowingEffect, PlayerCharacter, PlayerEffects},
    passive_object::EffectClip,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SkillEffectPacket;
use dnf_pvf::Archive;
use std::cell::Cell;

/// 722D1B 从 DDACBC 依次查询。男枪的最后一项指向 60018。
pub(crate) const SET_SKILLS: [i32; 4] = [27, 28, 29, 63];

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
                crate::particle_scene::GraphicSource::load(
                    pvf,
                    "common/commoneffect/particle/powerspeedhpup.ptl",
                )?,
                crate::particle_scene::GraphicSource::load(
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
        let duration = r.resources.motions.current()?.1.scaled_duration_ms();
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
        if !matches!(self.setup, Some((28, ..))) {
            return SkillHold::default();
        }
        let limit = r.skills.skills[&28].static_data(0, Some(m));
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
        let s = r
            .skills
            .skills
            .get(&id)
            .filter(|s| s.level > 0)
            .context("unlearned robot")?;
        let mut fixed = 0;
        let (model, lifetime, scale, bonus) = match id {
            27 => {
                let percent = s.attack_percent(1, Some(m));
                fixed = s
                    .fixed_damage(3, Some(m))
                    .wrapping_mul(100)
                    .checked_div(percent)
                    .context("invalid RX78 attack")?;
                (
                    Model::Runner,
                    s.level_data(2, s.level, Some(m)),
                    s.static_data(1, Some(m)),
                    percent - 100,
                )
            }
            28 => {
                let limit = s.static_data(0, Some(m));
                ensure!((0..=limit).contains(&charge), "invalid Ez-8 charge");
                let (delay, _) = ChargeTime::fixed(limit)?.resolve(
                    charge,
                    s.level_data(4, s.level, Some(m)),
                    s.level_data(5, s.level, Some(m)),
                )?;
                (
                    Model::Countdown { delayed: delay > 0 },
                    s.level_data(2, s.level, Some(m)).wrapping_add(delay),
                    s.level_data(3, s.level, Some(m)),
                    s.attack_percent(1, Some(m)) - 100,
                )
            }
            29 => {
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
                    bullet: adjust(s.attack_percent(1, Some(m))),
                    interval: s.static_data(0, Some(m)),
                    burst: s.static_data(1, Some(m)),
                    rest: s.static_data(2, Some(m)),
                    angles: [s.static_data(3, Some(m)), s.static_data(4, Some(m))],
                };
                (
                    v,
                    s.level_data(3, s.level, Some(m)),
                    100,
                    adjust(s.attack_percent(2, Some(m))),
                )
            }
            63 => (Model::Tempester(air::tempester(r, m)?), 0, 0, 0),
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
            right: r.resources.facing == Direction::Right,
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
        let s = r
            .skills
            .skills
            .get(&id)
            .filter(|s| s.level > 0)
            .context("unlearned robot")?;
        let level = s
            .level_data(0, s.level, Some(&mut env.modifier))
            .try_into()?;
        Self::begin(r, env, entry, id, 34)?;
        let female = env.job == 5;
        let (set, voice) = match id {
            27 => (
                Some("ROBOT_SET_01"),
                if female {
                    "R_FG_LRUNNER"
                } else {
                    "GN_LADNRUNNER"
                },
            ),
            28 => (
                Some("ROBOT_SET_02"),
                if female {
                    "R_FG_CDOWN"
                } else {
                    "R_GN_COUNTDOWN"
                },
            ),
            29 => (
                Some("ROBOT_SET_03"),
                if female { "FG_VIPER" } else { "GN_VIPER" },
            ),
            63 => (None, if female { "FG_GFORCE" } else { "GN_TRMPESTER" }),
            _ => unreachable!(),
        };
        if let Some(tag) = set {
            r.resources.play(tag);
        }
        r.resources.play(voice);
        self.pending.set(None);
        self.mechanic.setup = Some((id, [x, y], level));
        if !r.controlling && id != 28 {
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
        if id == 27
            && let Some(s) = r.skills.skills.get(&42).filter(|s| s.level > 0)
        {
            let rate = s.level_data(1, s.level, Some(m));
            robot.double = if r.controlling {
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
        if matches!(self.mechanic.setup, Some((28, ..))) {
            let limit = r.skills.skills[&28].static_data(0, Some(m));
            ensure!(limit > 0, "invalid Ez-8 charge time");
            charge = Control::elapsed(r)
                .context("missing robot motion")?
                .min(limit);
            if down {
                if !self.mechanic.shown && charge >= limit {
                    // 723073…7230E5 经 449870 反向，世界坐标的 Y 前移一像素、Z 向上二十七。
                    let right = r.resources.facing == Direction::Right;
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
                    skill: 28,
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
        let Some(o) = &mut self.ordnance else {
            return Ok(false);
        };
        let r = &mut self.runtime;
        if r.controlling
            || Some(p.identity) != r.network_identity
            || p.skill != 28
            || r.action.state.job::<GunnerState>() != Some(GunnerState::Robot)
            || !matches!(o.mechanic.setup, Some((28, ..)))
        {
            return Ok(false);
        }
        let charge = i32::from(u16::from_le_bytes(p.data));
        let m = &mut self.skill_environment.modifier;
        if charge > r.skills.skills[&28].static_data(0, Some(m)) {
            return Ok(false);
        }
        o.prepare_robot(r, m, charge)?;
        Ok(true)
    }

    /// 70979E…709963。被击使用 42 自己的冷却，27 只提供召唤等级与攻击资料。
    pub(in crate::jobs) fn crisis_hit(&mut self, attack: &crate::attack::AttackInfo) -> Result<()> {
        let Some(o) = &mut self.ordnance else {
            return Ok(());
        };
        let r = &mut self.runtime;
        if !r.controlling || !attack.has_damage() || o.mechanic.crisis.get().is_some() {
            return Ok(());
        }
        let Some(s) = r.skills.skills.get(&42).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let Some(rx) = r.skills.skills.get(&27).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let rate = s.level_data(0, s.level, Some(&mut self.skill_environment.modifier));
        if (r.damage.random_value() % 100) as i32 >= rate
            || !self.usage.try_use_skill(
                42,
                Some(s),
                SkillUseOptions {
                    show_alerts: false,
                    ..SkillUseOptions::STANDARD
                },
                &mut self.skill_environment,
            )?
        {
            return Ok(());
        }
        let [x, y, z] = r.position();
        let m = &mut self.skill_environment.modifier;
        let level = rx.level_data(0, rx.level, Some(m)).try_into()?;
        let mut robot = Robot::snapshot(r, m, 27, level, [x, y], 0)?;
        let data = launch_data(|| r.damage.random_value());
        robot.launch = Some((z as i16, data));
        o.mechanic.crisis.set(Some(robot));
        Ok(())
    }

    /// 观察端收到 42 的 19h 后登记一次动作一召唤。随机方向与初速由发起席提供。
    pub(in crate::jobs) fn crisis_used(&mut self) -> Result<()> {
        let Some(o) = &mut self.ordnance else {
            return Ok(());
        };
        let r = &self.runtime;
        if r.controlling {
            return Ok(());
        }
        let Some(rx) = r.skills.skills.get(&27).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let Some(s) = r.skills.skills.get(&42).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let m = &mut self.skill_environment.modifier;
        if s.level_data(0, s.level, Some(m)) <= 0 {
            return Ok(());
        }
        let [x, y, z] = r.position();
        let level = rx.level_data(0, rx.level, Some(m)).try_into()?;
        let mut robot = Robot::snapshot(r, m, 27, level, [x, y], 0)?;
        robot.launch = Some((z as i16, [0; 8]));
        o.mechanic.crisis.set(Some(robot));
        Ok(())
    }
}
