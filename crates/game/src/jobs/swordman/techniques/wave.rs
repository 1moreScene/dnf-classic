//! 795A65、788610。波动剑在职业状态内先施法，再切到挥剑帧。
use super::*;
use crate::character::casting::Casting;

#[derive(Default)]
pub(super) struct Wave {
    begin: i32,
    end: i32,
    swung: bool,
    emitted: bool,
}

impl Techniques {
    /// 795B36 减去主体 1 至 3 帧的时长，795EC4 以当前攻速和静态列 0 计算结束时刻。
    pub(super) fn enter_wave(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            request.arguments == [20] && self.loaded.contains(&20) && v.rank(20) > 0,
            "invalid wave"
        );
        let ms = v.skills.skills[&20].casting_time(v.modifier);
        let after = v.fixed(20, 0);
        let speed = v.fixed(20, 1);
        let acceleration = v.fixed(20, 2);
        basic::begin_extra(r, 9, None)?;
        r.action.current_attack_skill = 20;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .set_rates([0, 4], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        let m = r.resources.current_motion().context("missing wave body")?.1;
        let tail: i32 = m.clip.frames[1..4].iter().map(|f| f.delay_ms).sum();
        let begin = (ms - tail) * 1000 / r.movement.animation_rate;
        basic::decelerate(r, 0, speed, acceleration)?;
        r.movement
            .set_rates([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [r.resources.facing, Direction::Stopped])?;
        self.wave = Wave {
            begin,
            end: ms * 1000 / r.movement.animation_rate + after,
            ..Default::default()
        };
        r.resources.play("HADOUKEN");
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        r.common_skills.gauge_ms = Some(ms);
        Ok(())
    }
    /// 4C9620 使用帧时间定位，控制端只在第三帧创建一次，远端等候 15。
    pub(super) fn wave_step(
        &mut self,
        c: &CommonActionControl,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        let elapsed = res.now_ms.wrapping_sub(res.state_started_ms);
        if !self.wave.swung && c.animation_frame == 0 && elapsed >= self.wave.begin {
            res.motions.seek_frame(1, res.now_ms)?;
            self.attach(res, fx, "normalwaveslash", 1, [0; 2])?;
            self.wave.swung = true;
        }
        if c.controlling && c.pause_kind != PauseKind::Full {
            if c.animation_frame >= 3 && !self.wave.emitted {
                self.pending = Some(20001);
                self.wave.emitted = true;
            }
            if elapsed >= self.wave.end {
                queue.request(Action::Standing, vec![], 0, true, false);
            }
        }
        Ok(true)
    }
    /// 5F2160 以对象等级读取原技能表，不把角色的额外攻击力再次加进固定部分。
    pub(super) fn install_wave(
        o: &mut crate::passive_object::PassiveObject,
        r: &CharacterRuntime,
        rank: i32,
    ) -> Result<()> {
        let s = &r.skills.skills[&20];
        let scale = s.level_data(1, rank, None) as f32 * 0.01;
        let percent = s.damage_data(2, rank, false, None);
        let fixed = s.damage_data(0, rank, true, None);
        basic::set_skill_damage(
            o.attack.as_mut().context("missing wave attack")?,
            percent,
            fixed,
        )?;
        o.scale_motion(scale)
    }
    /// 公共施法完成层按学习状态装入。
    pub(super) fn load_wave(a: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        Casting::load_gauge(a, r)
    }
}
