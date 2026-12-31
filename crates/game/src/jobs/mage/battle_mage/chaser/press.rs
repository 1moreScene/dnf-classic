//! 74923A 状态 28。发动后按第六帧、独立施放时间和第九帧推进，不查询持续按键。
use crate::jobs::constants::mage::{self as skill_id, CHASERS_EXPLOSION_SKILL};

use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAnimationFrameIndex, GetFrameStartTime, IsEnd};
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData};
use super::*;

crate::character::state::numeric_substate!(PressPhase, Rising, {
    Rising = 0,
    Gathering = 1,
    Smash = 2,
});

pub(super) struct Press {
    stage: Option<PressPhase>,
    center: [i32; 2],
    start_angle: i32,
    radius: i32,
    term: i32,
    heights: [i32; 2],
    rate: f32,
    charge: usize,
    smash: usize,
    size_up: EffectClip,
    damage: i32,
    size: f32,
    deadline: i32,
    spawned: bool,
    expected: Vec<[u8; 10]>,
}

impl Press {
    /// 7492CC 从原 CHR 和 mage.sd 装入三个图形、中心与运动参数，图形不重复产生伤害。
    pub(super) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(a, 8, now)?;
        let data = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
        let sd = &data.integers;
        Ok(Self {
            stage: None,
            center: [sd["ce x center"], sd["ce z center"]],
            start_angle: sd["ce start angle"],
            radius: sd["ce ready distance"],
            term: sd["ce goto term"],
            heights: [sd["ce jump height"], sd["ce smash height"]],
            rate: data.floats["ce charge effect rate"],
            charge: layer(a, fx, now, "chasersexplosion/charge", 1, false)?,
            smash: layer(a, fx, now, "chasersexplosion/smash", 1, true)?,
            size_up: EffectClip::load(
                a,
                "character/mage/effect/animation/chasersexplosion/sizeup.ani",
            )?,
            damage: 0,
            size: 0.,
            deadline: 0,
            spawned: false,
            expected: Vec::new(),
        })
    }
    /// 中断、返回空中或角色重置时卸除附层，未汇入的炫纹由原物件退回。
    pub(super) fn clear(&mut self, fx: &mut PlayerEffects) {
        if self.stage.take().is_some() {
            fx.animations[self.charge].attached = false;
            fx.animations[self.smash].attached = false;
            self.expected.clear();
        }
    }
    /// 23030 接收端只接受来自当前施放的汇总数值和唯一主体。
    pub(super) fn accept(&mut self, damage: i32, data: &[u8]) -> bool {
        if self.stage != Some(PressPhase::Smash)
            || self.spawned
            || self.damage != damage
            || self.size.to_le_bytes() != data
        {
            return false;
        }
        self.spawned = true;
        true
    }
    /// 734CC0、734EF0 按原序号分配圆周坐标、汇入开始时刻与是否播放 SizeUp。
    fn args(&self, stage: PressPhase, n: i32, i: i32, duration: i32, speed: i32) -> Vec<i32> {
        if stage == PressPhase::Rising {
            let (s, c) = CNChaser::angle(self.start_angle + i * (360 / n));
            vec![
                duration,
                truncate_i32(f64::from(self.center[0]) + c * f64::from(self.radius)),
                1,
                truncate_i32(f64::from(self.center[1]) + s * f64::from(self.radius)),
            ]
        } else {
            let term = self.term * 1000 / speed;
            vec![
                i * ((duration - 140 - term) / n),
                term,
                i32::from(n <= 4 || i % 2 == 0),
            ]
        }
    }
}
impl Chasers {
    /// 741817 炫纹强压至少需要一枚待机炫纹。
    pub(in crate::jobs) fn can_press(&self) -> bool {
        self.press.is_some() && self.count() > 0
    }

    /// 741817 在扣除资源之前验证待机队列。
    pub(in crate::jobs) fn process(
        &self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !self.can_press() {
            return Ok(false);
        }
        basic::request_skill(
            input,
            queue,
            skill_id::CHASERS_EXPLOSION_SKILL,
            CharacterState::for_job(MageState::ChasersExplosion),
            &[PressPhase::Rising.native_code()],
        )
    }
    /// 74923A 通过原施放速度设置主体，三个阶段分别从动作头、帧六、帧七开始。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        // 74D2AE 保留连击首段第二个参数，特殊攻击不触发第三段无属性炫纹。
        if e.state == CharacterState::NormalAttack
            && GetState(&r.action) != CharacterState::NormalAttack
        {
            self.alternate_attack = e.arguments.get(1).copied().unwrap_or(-1) != -1;
        }
        if e.state.job::<MageState>() != Some(MageState::ChasersExplosion) {
            return Ok(false);
        }
        let p = self
            .press
            .as_mut()
            .context("missing ChasersExplosion resources")?;
        let [stage] = e.arguments[..] else {
            anyhow::bail!("invalid ChasersExplosion arguments")
        };
        let stage = PressPhase::from_native(stage);
        ensure!(
            matches!((p.stage, stage),
                (None, PressPhase::Rising)
                | (Some(PressPhase::Rising), PressPhase::Gathering)
                | (Some(PressPhase::Gathering), PressPhase::Smash)
            ),
            "invalid ChasersExplosion stage"
        );
        let now = r.resources.now_ms;
        basic::begin_extra(r, 8, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Cast as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        e.reset_body_motion = stage == PressPhase::Rising;
        basic::finish_motion(r, e)?;
        let rate = r.movement.animation_rate;
        ensure!(rate > 0, "invalid ChasersExplosion speed");
        let s = &r.skills.skills[&CHASERS_EXPLOSION_SKILL];
        let ms = match stage {
            PressPhase::Rising => {
                p.spawned = false;
                p.expected.clear();
                r.resources.play("WZ_CHASERP_01");
                GetFrameStartTime(
                    r.resources
                        .current_motion()
                        .context("missing ChasersExplosion body")?
                        .1,
                    6,
                )
            }
            PressPhase::Gathering => {
                r.resources.motions.seek_frame(6, now)?;
                r.resources.motions.set_paused(true, now)?;
                p.damage = 0;
                p.size = GetIntData(s, 0, Some(m)) as f32 * 0.01;
                show(r, fx, p.charge)?;
                let a = &mut fx.animations[p.charge];
                a.offset = [p.center[0], -p.center[1]];
                a.scale = p.size * p.rate;
                r.resources.play("CHASERP_PRESS");
                let ms = GetCastTime(s, m) * 1000 / rate;
                p.deadline = now.wrapping_add(ms);
                ms
            }
            _ => {
                r.resources.motions.set_paused(false, now)?;
                r.resources.motions.seek_frame(7, now)?;
                fx.animations[p.charge].attached = false;
                show(r, fx, p.smash)?;
                fx.animations[p.smash].inherit_speed(r)?;
                r.resources.play("CHASERP_SWING");
                r.resources.play("WZ_CHASERP_02");
                0
            }
        };
        p.stage = Some(stage);
        if stage != PressPhase::Smash {
            let queue = ordered(w, &[if stage == PressPhase::Rising { CNChaser::READY } else { CNChaser::PRESS_SPREAD }]);
            let n = queue.len() as i32;
            for (i, o) in queue.into_iter().enumerate() {
                let args = p.args(stage, n, i as i32, ms, rate);
                let o = &mut w.instances[o];
                if IsMyControlObject(r) {
                    o.request_chaser(if stage == PressPhase::Rising { CNChaser::PRESS_SPREAD } else { CNChaser::PRESS_GATHER }, &args, now)?;
                }
                if stage == PressPhase::Gathering {
                    let mut data = o.mage_chaser.as_ref().unwrap().press_data(
                        o.attack.as_ref().context("missing CNChaser ATK")?.damage as i32,
                    );
                    data[8] = args[2] as u8;
                    p.expected.push(data);
                }
            }
        }
        self.refresh(r, w);
        Ok(true)
    }
    /// 739C8A 每颗先整除再求和；校验消费的是本次汇入的某一真实物件，不从远端直接接受任意伤害。
    fn consume_press(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        data: [u8; 10],
    ) -> Result<bool> {
        let Some(p) = self.press.as_mut().filter(|p| p.stage == Some(PressPhase::Gathering)) else {
            return Ok(false);
        };
        let Some(i) = p.expected.iter().position(|v| v == &data) else {
            return Ok(false);
        };
        p.expected.remove(i);
        let size = f32::from_le_bytes(data[..4].try_into()?);
        let damage = i32::from_le_bytes(data[4..8].try_into()?);
        let s = &r.skills.skills[&CHASERS_EXPLOSION_SKILL];
        p.size += GetIntData(s, 1, Some(m)) as f32 * size * 0.01;
        p.damage = p
            .damage
            .wrapping_add(damage.wrapping_mul(GetLevelData(s, 0, s.level, Some(m))) / 100);
        fx.animations[p.charge].scale = p.size * p.rate;
        if data[8] != 0 {
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            let mut a = p.size_up.AddDrawOnlyAniFromParent(
                r.resources.now_ms,
                r.position(),
                [p.center[0], 1, p.center[1]],
                right,
            )?;
            a.scale = p.size;
            w.effects.push(a);
        }
        self.apply(r, m, usize::from(data[9]), false);
        Ok(true)
    }
    /// 73C960…73CAC5 主体实际时钟驱动升降和下砸，1A 到达不依赖渲染帧数。
    pub(super) fn advance_press(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let Some(p) = &self.press else { return Ok(()) };
        let Some((_, clock)) = r.resources.current_motion() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let elapsed = clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms());
        let frame = GetAnimationFrameIndex(clock).unwrap_or_default();
        let finished = IsEnd(clock);
        let [high, low] = p.heights;
        match p.stage {
            Some(PressPhase::Rising) => {
                let start = GetFrameStartTime(clock, 2);
                let end = GetFrameStartTime(clock, 6);
                r.physics.axes[2].position =
                    GetAccel(0., high as f32, elapsed - start, end - start, true) as f32;
                if frame >= 6 {
                    phase(r, GetState(&r.action), vec![PressPhase::Gathering.native_code()]);
                }
            }
            Some(PressPhase::Gathering) => {
                r.physics.axes[2].position = high as f32;
                let deadline = p.deadline;
                if IsMyControlObject(r) {
                    for i in ordered(w, &[CNChaser::PRESS_GATHER]) {
                        let Some(data) = w.instances[i].chaser_pressed(now) else {
                            continue;
                        };
                        if self.consume_press(r, m, fx, w, data)? {
                            if let Some(identity) = r.network_identity {
                                self.messages.push(SkillEffectPacket {
                                    identity,
                                    skill: PlayerCharacter::CHASER_EFFECT,
                                    data,
                                });
                            }
                            w.instances[i].mage_chaser.as_mut().unwrap().consumed = true;
                            w.instances[i].destroy()?;
                        }
                    }
                    if now.wrapping_sub(deadline) >= 0 {
                        phase(r, GetState(&r.action), vec![PressPhase::Smash.native_code()]);
                    }
                }
            }
            Some(PressPhase::Smash) => {
                let start = GetFrameStartTime(clock, 7);
                let end = GetFrameStartTime(clock, 9);
                r.physics.axes[2].position =
                    GetUniformVelocity(high as f32, low as f32, elapsed - start, end - start)
                        as f32;
                if frame >= 9 && !p.spawned && IsMyControlObject(r) {
                    let right = GetDirection(&r.resources) == MovementDirection::Right;
                    let [x, y, z] = r.position();
                    let pos = [x + if right { 77 } else { -77 }, y + 1, z];
                    Spells::stationary(
                        &self.templates[&CHASERS_EXPLOSION],
                        r,
                        w,
                        p.damage,
                        pos,
                        right.into(),
                        &p.size.to_le_bytes(),
                        m,
                        None,
                    )?;
                    if let Some(shake) = r.skills.skills[&CHASERS_EXPLOSION_SKILL].shake_screen(-1) {
                        w.outputs.push((
                            0,
                            r.position(),
                            right,
                            crate::action::Command::Shake(shake),
                        ));
                    }
                    self.press.as_mut().unwrap().spawned = true;
                }
                if finished {
                    phase(r, CharacterState::Jump, JumpPhase::Airborne.arguments(JumpMode::Normal, 0));
                }
            }
            _ => {}
        }
        Ok(())
    }
}
impl PlayerCharacter {
    /// 1A 十字节只供非控制席接收当前角色交付的强压汇聚结果。
    pub fn receive_chaser_effect(&mut self, p: SkillEffectPacket<10>) -> Result<bool> {
        if p.skill != PlayerCharacter::CHASER_EFFECT
            || IsMyControlObject(&self.runtime)
            || Some(p.identity) != self.runtime.network_identity
        {
            return Ok(false);
        }
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(false);
        };
        mage.chaser.consume_press(
            &mut self.runtime,
            &mut self.skill_environment.modifier,
            &mut self.effects,
            &mut self.objects,
            p.data,
        )
    }
}
