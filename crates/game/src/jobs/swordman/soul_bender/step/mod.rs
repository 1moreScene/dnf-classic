//! 5C44A0 的两次绘制分开处理。鬼神在角色身后，Ghost3 和 GhostEnd 在外观重绘之后。
use crate::jobs::constants::swordman as skill_id;
use crate::jobs::constants::swordman::GHOST_STEP_SLASH;

use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState};
use super::*;
use crate::{numeric::truncate_i32, random::interpolate_range};

pub(super) const FRONT: [&str; 2] = ["ghoststep/ghost3", "ghoststep/ghostend"];

// 现有 effect_layers 中的索引。Disappear 是 5C4C40 单独启动的结束动画。
const APPEAR: usize = 0;
const STAY: usize = 1;
const GHOST: usize = 2;
const SLASH_READY: usize = 3;
const SLASH_MOVE: usize = 4;

#[derive(Default)]
pub(super) struct GhostStep {
    pub(super) front: [usize; 2],
    disappear: Vec<EffectClip>,
    pub(super) run: Option<i32>,
    start: i32,
    delay: i32,
    window: i32,
    resolving: bool,
}

impl GhostStep {
    /// 5C4C40 的两个结束片段单独加载，时钟不占用附加状态的槽位。
    pub(super) fn load_disappear(&mut self, a: &Archive) -> Result<()> {
        for path in [
            "character/swordman/effect/animation/ghoststep/disappear1.ani",
            "character/swordman/effect/animation/ghoststep/disappear2.ani",
        ] {
            self.disappear.push(EffectClip::load(a, path)?);
        }
        Ok(())
    }

    /// 5C4A60、79FE80 将施法起点和奔跑起点分开，重复施法也要撤销旧前景。
    pub(super) fn start(&mut self, fx: &mut PlayerEffects, now: i32, delay: i32, window: i32) {
        self.stop_front(fx);
        self.start = now;
        self.delay = delay;
        self.window = window;
        self.run = None;
    }

    /// 5C4994、5C4856 重新起跑及改接鬼影闪时解除 +8C 的退出表现。
    fn stop_front(&mut self, fx: &mut PlayerEffects) {
        self.resolving = false;
        for i in self.front {
            fx.animations[i].attached = false;
        }
        if fx
            .body_pass
            .is_some_and(|(slot, _)| self.front.contains(&slot))
        {
            fx.body_pass = None;
        }
    }

    /// 5C4950 使用初次跑动时刻，持续按住方向不能重复进入无敌窗口。
    fn ready(&mut self, fx: &mut PlayerEffects, now: i32, running: bool) -> bool {
        if !running {
            self.run = None;
            return false;
        }
        if self.run.is_none() {
            self.stop_front(fx);
        }
        let elapsed = now.wrapping_sub(*self.run.get_or_insert(now));
        (self.delay..self.delay + self.window).contains(&elapsed)
    }

    /// 5C4822、5C47A8 只在换段时重启前景，切到鬼影闪不会触发普通退出。
    fn transition(
        &mut self,
        fx: &mut PlayerEffects,
        res: &mut CharacterResources,
        old: usize,
        next: usize,
    ) -> Result<()> {
        self.stop_front(fx);
        let slot = if next == GHOST {
            res.play("SM_GHOSTSTEP");
            res.play("KEIGA_IN");
            self.front[0]
        } else if next == STAY && old == GHOST {
            self.resolving = true;
            res.play("KEIGA_OUT");
            self.front[1]
        } else {
            return Ok(());
        };
        let layer = &mut fx.animations[slot];
        Rewind(&mut layer.animation, res.now_ms)?;
        ProcAnimation(&mut layer.animation, res.now_ms)?;
        layer.attached = !IsEnd(&layer.animation);
        Ok(())
    }

    /// 5C460A..5C4711 的两层常态透明度分别为 100、0，AD79D0 只替换透明度。
    fn draw_back(&self, fx: &mut PlayerEffects, slots: &[usize], stage: usize, elapsed: i32) {
        for (i, &slot) in slots.iter().enumerate() {
            let idle = if i == 0 { 100. } else { 0. };
            let alpha = match stage {
                GHOST => interpolate_range(idle, 255., elapsed, 300),
                STAY => interpolate_range(255., idle, elapsed, 300),
                _ => return,
            };
            fx.animations[slot].alpha = Some(truncate_i32(alpha) as u8);
        }
    }

    /// 5C44C3..5C456B 按 AD8760 的纯白色与独立透明度重绘主体和穿戴层。
    fn draw_front(
        &self,
        fx: &mut PlayerEffects,
        stage: usize,
        elapsed: i32,
        now: i32,
    ) -> Result<()> {
        let (slot, alpha) = if stage == GHOST {
            (
                self.front[0],
                GetUniformVelocity(255., 0., elapsed - 120, 120) as u8,
            )
        } else if self.resolving {
            let slot = self.front[1];
            let end = &mut fx.animations[slot].animation;
            ProcAnimation(end, now)?;
            (
                slot,
                if GetAnimationFrameIndex(end) == Some(0) && !IsEnd(end) {
                    255
                } else {
                    0
                },
            )
        } else {
            return Ok(());
        };
        fx.body_pass = (alpha > 0).then_some((slot, [255, 255, 255, alpha]));
        Ok(())
    }
}

impl Techniques {
    /// 79353C → 5C4760 在退出鬼影闪的同一帧恢复常态，不重放普通跑动结束声。
    pub(super) fn leave_slash_step(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        r.common_skills.held_effect = None;
        if self.ghost.attached.contains_key(&skill_id::GHOST_STEP) {
            self.set_ghost_stage(fx, skill_id::GHOST_STEP, STAY, r.resources.now_ms)?;
            self.ghost
                .step
                .draw_back(fx, &self.ghost.stages[&skill_id::GHOST_STEP][STAY], STAY, 300);
        }
        Ok(())
    }

    /// 5C4D2F、5C4D8A 在脚底后一个单位生成跟随对象。+84 为零时仅播放半透明的第一层。
    pub(super) fn finish_ghost_step(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        // 5C4C40 属于附加注销 +20，死亡仍可在原期限内恢复使用同一份鬼影步。
        if r.common_skills.active(skill_id::GHOST_STEP) {
            return Ok(());
        }
        if let Some((_, stage)) = self.ghost.attached.remove(&skill_id::GHOST_STEP) {
            self.ghost.step.stop_front(fx);
            for &i in &self.ghost.stages[&skill_id::GHOST_STEP][stage] {
                fx.animations[i].attached = false;
            }
            let idle = matches!(stage, APPEAR | STAY);
            for clip in self
                .ghost
                .step
                .disappear
                .iter()
                .take(if idle { 1 } else { 2 })
            {
                let mut layer = clip.AddDrawOnlyAniFromParent(
                    r.resources.now_ms,
                    r.position(),
                    [0, -1, -1],
                    GetDirection(&r.resources) == Direction::Right,
                )?;
                layer.alpha = idle.then_some(100);
                w.effects.push(layer);
            }
        }
        Ok(())
    }

    /// 5C4950、796916 和 796C3E 共用一次换段。远端同样按状态通知推进，只有本机开技能键。
    pub(super) fn advance_ghost_step(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let active = r.common_skills.active(skill_id::GHOST_STEP) && !r.hp.dead;
        let ready =
            self.ghost
                .step
                .ready(fx, now, active && GetState(&r.action) == Action::Running);
        r.common_skills.phased = ready;
        if let Some(s) = r.skills.skills.get_mut(&GHOST_STEP_SLASH) {
            s.setCommandEnable(ready && r.controlling, &mut r.checker)?;
        }
        let Some((mut since, stage)) = self.ghost.attached.get(&skill_id::GHOST_STEP).copied() else {
            return Ok(());
        };
        let layers = &self.ghost.stages[&skill_id::GHOST_STEP];
        let appear = &fx.animations[layers[APPEAR][0]].animation;
        let idle_elapsed = now
            .wrapping_sub(self.ghost.step.start)
            .wrapping_sub(appear.clip.duration_ms());
        let next = if GetState(&r.action).job::<State>() == Some(State::GhostStepSlash) {
            if self.ghost.phase == GHOST_PREPARE {
                SLASH_READY
            } else {
                SLASH_MOVE
            }
        } else if ready {
            GHOST
        } else if stage == APPEAR && !IsEnd(appear) {
            APPEAR
        } else {
            STAY
        };
        if next != stage {
            self.ghost
                .step
                .transition(fx, &mut r.resources, stage, next)?;
            self.set_ghost_stage(fx, skill_id::GHOST_STEP, next, now)?;
            since = now;
        }
        let elapsed = if next == STAY && !self.ghost.step.resolving {
            idle_elapsed
        } else {
            now.wrapping_sub(since)
        };
        self.ghost
            .step
            .draw_back(fx, &self.ghost.stages[&skill_id::GHOST_STEP][next], next, elapsed);
        self.ghost.step.draw_front(fx, next, elapsed, now)
    }
}
