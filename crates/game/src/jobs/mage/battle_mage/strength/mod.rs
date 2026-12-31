//! 747D98、73BF00、7422E2。强袭流星打沿用状态 25 和发动键组，攻击结束另有回身动作。
use crate::jobs::constants::mage as skill_id;
use crate::global::animation::{CurrentAnimationProc, GetCurrentFrameIndex, IsEnd};
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttacknUpForce, SetCustomDamageType};
use crate::global::motion::{GetUniformVelocity, IsMovablePosCollisionObject};
use crate::global::object::{GetDirection, GetState, GetXPos};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    numeric::truncate_i32,
    random::interpolate_curve,
};

struct Resources {
    attack: u32,
    layers: [usize; 7],
    fade: [EffectClip; 4],
}
#[derive(Clone, Copy)]
enum Stage {
    Start,
    Charging(i32, bool),
    Attack,
    Return(i32),
}

#[derive(Default)]
pub(super) struct Strength {
    pub(super) keys: ChargeInput,
    res: Option<Resources>,
    stage: Option<Stage>,
    origin: [i32; 3],
    correction: Option<([i32; 3], [i32; 3])>,
    limit: i32,
    ended: bool,
}

impl Strength {
    /// 原始技能主体十五、十六的装备层交由公共装载器扩展。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !learned(r, skill_id::STRENGTH_HAND_STRIKE) || self.res.is_some() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        for i in [15, 16] {
            r.resources.motions.load_extra(a, i, now)?;
        }
        let mut layers = [0; 7];
        for (dst, (name, order)) in layers.iter_mut().zip([
            ("start_back", -1),
            ("start_front", 1),
            ("loop_back", -1),
            ("loop_front", 1),
            ("attack_short", 1),
            ("fullcharge_back", -2),
            ("fullcharge_front", 2),
        ]) {
            *dst = layer(
                a,
                fx,
                now,
                &format!("strengthhandstrike/{name}"),
                order,
                false,
            )?;
        }
        self.res = Some(Resources {
            attack: load_attack(a, r, 14)?,
            layers,
            fade: [
                EffectClip::load(
                    a,
                    "character/mage/effect/animation/strengthhandstrike/start_body_fade.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/mage/effect/animation/strengthhandstrike/attack_long.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/mage/effect/animation/strengthhandstrike/damage.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/mage/effect/animation/strengthhandstrike/end_body_fade.ani",
                )?,
            ],
        });
        Ok(())
    }
    /// 判断状态二十五当前由哪个技能持有。
    pub(super) fn active(&self) -> bool {
        self.stage.is_some()
    }
    /// 736D16 只有突进阶段的有效接触触发声音和震动。
    pub(super) fn attacking(&self) -> bool {
        matches!(self.stage, Some(Stage::Attack))
    }
    /// 以命中停顿扣时后的状态时钟计算进度。
    pub(super) fn hold(&self, r: &CharacterRuntime) -> SkillHold {
        match self.stage {
            Some(Stage::Start) => SkillHold::active(0, self.limit),
            Some(Stage::Charging(t, _)) => SkillHold::active(
                ChargeTime::elapsed(&r.resources).wrapping_sub(t),
                self.limit,
            ),
            _ => SkillHold::default(),
        }
    }
    /// 74231B 在第七帧等待原发动键全部保持，松键请求携带实际经过时间。
    pub(super) fn process(
        &self,
        input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
    ) -> Result<bool> {
        if let Some(Stage::Charging(start, _)) = self.stage
            && !self.keys.held(input, held, res)
        {
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::for_job(MageState::HandStrike),
                vec![hand_strike::RELEASE, ChargeTime::elapsed(res).wrapping_sub(start).max(0)],
                0,
                true,
            ));
        }
        Ok(false)
    }
    /// 748126 和 748367 在起点创建独立图形，短攻击图形跟随角色，返程开始才撤除。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let data = self
            .res
            .as_ref()
            .context("missing StrengthHandStrike resources")?;
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        ensure!(learned(r, skill_id::STRENGTH_HAND_STRIKE), "StrengthHandStrike not learned");
        match e.arguments.as_slice() {
            [hand_strike::PREPARE, skill_id::STRENGTH_HAND_STRIKE] => {
                ensure!(self.stage.is_none(), "repeated StrengthHandStrike start");
                self.origin = r.position();
                self.correction = None;
                self.limit = GetIntData(&r.skills.skills[&skill_id::STRENGTH_HAND_STRIKE], 2, Some(m));
                ensure!(self.limit > 0, "invalid StrengthHandStrike charge");
                basic::begin_extra(r, 15, None)?;
                super::super::melee::Melee::stop(r, 2, 1.)?;
                basic::finish_motion(r, e)?;
                for &i in &data.layers[..2] {
                    show(r, fx, i)?;
                }
                use crate::character::runtime_resources::ActionOutput::StatusLoop;
                r.resources
                    .outputs
                    .push(StatusLoop("RAIDP_CHARGE_LOOP".into(), 21));
                r.resources.play("RAIDP_CHARGE");
                r.resources
                    .outputs
                    .push(StatusLoop("WZ_RAIDP_01".into(), 22));
                self.stage = Some(Stage::Start);
            }
            [hand_strike::RELEASE, ms]
                if *ms >= 0 && matches!(self.stage, Some(Stage::Start | Stage::Charging(..))) =>
            {
                let elapsed = *ms;
                let full = elapsed >= self.limit;
                let interp = |lo: i32, hi: i32| {
                    GetUniformVelocity(lo as f32, hi as f32, elapsed, self.limit)
                };
                basic::begin_motion(r, 15, data.attack)?;
                let s = &r.skills.skills[&skill_id::STRENGTH_HAND_STRIKE];
                let speed =
                    GetIntData(s, 0, Some(m)) + if full { GetIntData(s, 3, Some(m)) } else { 0 };
                let decel = GetIntData(s, 1, Some(m));
                let add = interp(
                    GetAttackBonusRate(s, 0, Some(m)) - 100,
                    GetAttackBonusRate(s, 1, Some(m)) - 100,
                );
                let a = &mut r.resources.motions.attack;
                a.damage_bonus = GetCurrentAttackBonusRate(a).wrapping_add(add);
                SetCurrentAttacknUpForce(
                    a,
                    interp(
                        GetLevelData(s, 2, s.level, Some(m)),
                        GetLevelData(s, 3, s.level, Some(m)),
                    ),
                );
                basic::decelerate(r, 0, speed, decel)?;
                basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
                if full {
                    SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
                }
                e.reset_body_motion = false;
                basic::finish_motion(r, e)?;
                r.resources.motions.set_paused(false, now)?;
                r.resources.motions.seek_frame(8, now)?;
                CurrentAnimationProc(&mut r.resources.motions, now)?;
                for &i in &data.layers[..4] {
                    fx.animations[i].attached = false;
                }
                show(r, fx, data.layers[4])?;
                world
                    .effects
                    .push(data.fade[0].CreateDrawOnlyObject(now, r.position(), right)?);
                world
                    .effects
                    .push(data.fade[1].AddDrawOnlyAniFromParent(now, r.position(), [0; 3], right)?);
                r.resources.stop_sound_group(21);
                r.resources.stop_sound_group(22);
                r.resources.play("WZ_RAIDP_02");
                r.resources.play("RAIDP_ATK");
                self.ended = false;
                self.stage = Some(Stage::Attack);
            }
            [hand_strike::RETURN] if self.attacking() => {
                self.finish_attack(r, world)?;
                let data = self
                    .res
                    .as_ref()
                    .context("missing StrengthHandStrike return")?;
                let x = GetXPos(r);
                world
                    .effects
                    .push(data.fade[3].CreateDrawOnlyObject(now, r.position(), right)?);
                fx.animations[data.layers[4]].attached = false;
                basic::begin_extra(r, 16, None)?;
                super::super::melee::Melee::stop(r, 2, 1.)?;
                basic::finish_motion(r, e)?;
                self.stage = Some(Stage::Return(x));
            }
            _ => anyhow::bail!("invalid StrengthHandStrike transition"),
        }
        Ok(())
    }
    /// 73C0F0 在攻击主体完成时创建一次落点图形并通过 5609F0 震动；提前收到返程通知时同样结清。
    fn finish_attack(&mut self, r: &CharacterRuntime, world: &mut ObjectWorld) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let data = self
            .res
            .as_ref()
            .context("missing StrengthHandStrike end")?;
        world
            .effects
            .push(data.fade[2].CreateDrawOnlyObject(r.resources.now_ms, r.position(), right)?);
        if let Some(shake) = r.skills.skills[&skill_id::STRENGTH_HAND_STRIKE].shake_screen(-1) {
            world
                .outputs
                .push((0, r.position(), right, crate::action::Command::Shake(shake)));
        }
        self.ended = true;
        Ok(())
    }
    /// 73C1FE 到返程第二帧插值横坐标，两段 4D9B30 以 35 为顶点。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(stage) = self.stage else {
            return Ok(());
        };
        let Some(snap) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let data = self
            .res
            .as_ref()
            .context("missing StrengthHandStrike animation")?;
        let now = r.resources.now_ms;
        let t = ChargeTime::elapsed(&r.resources);
        match stage {
            Stage::Start if GetCurrentFrameIndex(&snap) >= 7 => {
                r.resources.motions.set_paused(true, now)?;
                r.resources.motions.seek_frame(7, now)?;
                for &i in &data.layers[..2] {
                    fx.animations[i].attached = false;
                }
                for &i in &data.layers[2..4] {
                    show(r, fx, i)?;
                }
                self.stage = Some(Stage::Charging(t, false));
            }
            Stage::Charging(start, false) if t.wrapping_sub(start) >= self.limit => {
                for &i in &data.layers[5..] {
                    show(r, fx, i)?;
                }
                r.resources.play("RAIDP_FULL");
                self.stage = Some(Stage::Charging(start, true));
            }
            Stage::Attack if snap.finished => {
                self.finish_attack(r, world)?;
                phase(r, GetState(&r.action), vec![hand_strike::RETURN]);
                return Ok(());
            }
            Stage::Return(x) => {
                let duration = r
                    .resources
                    .motions
                    .body_frame_time(ActionMotion::Extra, 16, 2)?;
                let mid = duration / 2;
                let z = if t < mid {
                    interpolate_curve(0., 35., t, mid, true)
                } else {
                    interpolate_curve(35., 0., t - mid, mid, false)
                };
                r.physics.axes[0].position =
                    GetUniformVelocity(x as f32, self.origin[0] as f32, t, duration) as f32;
                r.physics.axes[2].position = truncate_i32(z) as f32;
                if snap.finished {
                    phase(r, CharacterState::Standing, vec![]);
                }
            }
            _ => {}
        }
        if IsEnd(&fx.animations[data.layers[5]].animation) {
            for &i in &data.layers[5..] {
                fx.animations[i].attached = false;
            }
        }
        Ok(())
    }
    /// 7437FF…743840 以当前脚点和准备位置调用 +C0。只有站位不合法时才搜索邻近落点。
    pub(super) fn check_exit(&mut self, r: &CharacterRuntime, map: &crate::world::CNRDMap) {
        if !self.active() {
            return;
        }
        let foot = r.collision_footprint();
        if self.correction.is_some_and(|(p, _)| p == foot.position) {
            return;
        }
        self.correction = if IsMovablePosCollisionObject(map, &foot, r.floating_height, &[]) {
            None
        } else {
            Some((
                foot.position,
                crate::global::motion::MoveToNearMovablePos(map, foot, r.floating_height, self.origin, 200),
            ))
        };
    }
    /// 7437DA 清理声音组、附层和满蓄霸体。中断不能把旧动作的暂停带到下一状态。
    pub(super) fn clear(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        let Some(old) = self.stage.take() else {
            return Ok(());
        };
        if let Some((at, pos)) = self.correction.take()
            && r.position() == at
        {
            for (axis, x) in r.physics.axes.iter_mut().zip(pos) {
                axis.position = x as f32;
            }
        }
        if let Some(data) = &self.res {
            for i in data.layers {
                fx.animations[i].attached = false;
            }
        }
        r.resources.stop_sound_group(21);
        r.resources.stop_sound_group(22);
        if matches!(old, Stage::Attack | Stage::Return(_)) {
            SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        }
        Ok(())
    }
}
