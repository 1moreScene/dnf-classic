//! 噬灵鬼斩的起手、蓄力、松键和满蓄追击。未学习时由普通鬼斩处理。
use super::*;
use crate::jobs::constants::swordman::{HARD_ATTACK as SKILL, HARD_ATTACK_CHARGE as CHARGE};

impl Techniques {
    /// 78C38D 在匹配技能 5 之前检查技能 6，不提前消耗普通鬼斩的按键。
    pub(super) fn request_charged_hard_attack(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if self.loaded.contains(&CHARGE)
            && GetSkillLevel(input.skills, CHARGE) > 0
            && self.request_held_skill(input, queue, SKILL, State::HardAttack, &[HARD_CHARGE, 0])?
        {
            return Ok(true);
        }
        Ok(false)
    }

    /// 79447E 使用上一阶段的蓄力记录检查本次准备、释放或追击。
    pub(super) fn hard_attack_stage(
        &self, rank: i32, same: bool, args: &[i32], phase: i32,
    ) -> Result<(usize, Option<usize>, i32)> {
        let previous = self.ghost.phase;
        ensure!(
            rank > 0 && matches!(args, [HARD_CHARGE, 0] if !same)
                || (same
                    && self.ghost.charging
                    && (matches!((previous, args), (HARD_CHARGE, [HARD_RELEASE, 0..=i32::MAX]))
                        || previous == HARD_RELEASE && self.ghost.full && args == [HARD_FOLLOW_UP, 0])),
            "invalid hard attack stage"
        );
        Ok(match phase {
            HARD_CHARGE => (1, None, 2),
            HARD_RELEASE => (1, Some(0), 2),
            _ => (17, Some(20), 2),
        })
    }

    /// 初始鬼斩仍走已有的普通近战入口。蓄力段的结束由发动键决定。
    pub(crate) fn charged_attack(&self, state: Action) -> bool {
        state.job::<State>() == Some(State::HardAttack) && self.ghost.charging
    }
    /// 787EAE 扣除主体首帧的实际播放时间，用同一状态时钟判断满蓄及松键。
    pub(super) fn hard_time(&self, res: &CharacterResources) -> i32 {
        ChargeTime::elapsed(res) - self.ghost.delay
    }
    /// 鬼斩只在原有首段保持发动键，首帧等待时间不计入蓄气进度。
    pub(in crate::jobs::swordman::techniques) fn hard_hold(&self, r: &CharacterRuntime) -> SkillHold {
        if self.charged_attack(GetState(&r.action)) && self.ghost.phase == HARD_CHARGE {
            SkillHold::active(self.hard_time(&r.resources), self.ghost.charge_limit)
        } else {
            SkillHold::default()
        }
    }
    /// 787F00、787F50 先挂蓄力层，再撤下并在角色坐标创建满蓄层。
    pub(super) fn advance_hard(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if !self.charged_attack(GetState(&r.action)) {
            return Ok(());
        }
        // 788180..7881B5 只在蓄力释放段跨过第 3 帧时发声，普通鬼斩不经过这里。
        if self.ghost.phase != HARD_CHARGE {
            if self.ghost.phase == HARD_RELEASE
                && !self.ghost.shoot
                && r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| GetCurrentFrameIndex(&m) >= 3)
            {
                r.resources.play("GHOSTSLASH_CRY");
                self.ghost.shoot = true;
            }
            return Ok(());
        }
        let elapsed = self.hard_time(&r.resources);
        if elapsed < 0 {
            return Ok(());
        }
        let full = self.ghost.charge_limit;
        let layers = ["hardattackoncharge1", "hardattackoncharge2"];
        if !self.ghost.shoot {
            for (i, name) in layers.iter().enumerate() {
                self.attach(&r.resources, fx, name, i as i32 + 1, [0; 2])?;
            }
            self.ghost.shoot = true;
        }
        if elapsed >= full && !self.ghost.full {
            self.ghost.full = true;
            for name in layers {
                fx.animations[self.layers[name]].attached = false;
            }
            // 78802C、7880EA 先创建 FullCharge2，再创建 FullCharge1。
            for clip in self.ghost.charge_fx.iter().rev() {
                world.effects.push(clip.CreateDrawOnlyObject(
                    r.resources.now_ms,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                )?);
            }
            r.resources.play("GHOSTSLASH_CHARGE_END");
        }
        fx.motion_color = ChargeTime::full_color(elapsed - full)?;
        Ok(())
    }
}
