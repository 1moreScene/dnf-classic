//! 79040E..790684 的连续输入与 79A609..79AA8C 的月光斩入口。
use crate::character::movement_control::RateSource;
use crate::global::object::GetDirection;
use super::*;

pub(super) const LAYERS: [&str; 3] = ["moonlightslash1", "moonlightslash2", "moonlightslashfull"];

impl Techniques {
    /// 79A609 每段重新取方向、技能等级和修正。满月斩由技能 80 开启，攻击数据仍取自 77。
    pub(super) fn enter_moonlight(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
    ) -> Result<()> {
        let &[phase @ 0..=2] = request.arguments.as_slice() else {
            anyhow::bail!("invalid moonlight slash phase");
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&77) && v.rank(77) > 0,
            "unlearned moonlight slash"
        );
        ensure!(phase != 2 || v.rank(80) > 0, "unlearned full moon slash");
        let facing = GetDirection(&r.resources);
        let mut speed = v.fixed(77, 0);
        let mut acceleration = v.fixed(77, 1);
        match r.resources.input_directions[0] {
            Direction::Stopped => {}
            d if d == facing => {
                speed += v.fixed(77, 2);
                acceleration += v.fixed(77, 3);
            }
            _ => {
                speed = 0;
                acceleration = 0;
            }
        }
        let percent = v.percent(77, phase);
        let fixed = v.damage(77, phase + 3);
        let i = phase as usize;
        let handle = *self
            .attacks
            .get(&(54 + i))
            .context("missing moonlight attack")?;
        basic::begin_motion(r, [61, 62, 65][i], handle)?;
        self.phase = phase;
        r.action.current_attack_skill = 77;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::decelerate(r, 0, speed, acceleration)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Cast as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [facing, Direction::Stopped])?;
        basic::set_skill_damage(&mut r.resources.motions.attack, percent, fixed)?;
        match phase {
            0 => {
                r.resources.play("MOON_ATK_01");
                r.resources.play("SM_MOON_ATK");
            }
            1 => r.resources.play("MOON_ATK_02"),
            _ => {
                r.resources.play("SM_FULLMOON_ATK");
                r.resources.play("MOON_ATK_02");
            }
        }
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        self.attached = phase != 0;
        if self.attached {
            self.attach(&r.resources, fx, LAYERS[i], 1, [0; 2])?;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("moonlight_test.rs");
