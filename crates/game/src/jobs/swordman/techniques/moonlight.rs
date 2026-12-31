//! 79040E..790684 的连续输入与 79A609..79AA8C 的月光斩入口。
use crate::global::object::GetDirection;
use super::*;

/// 实际转职和武器配置下验证 77 的两段及 80 的满月斩入口，检查方向修正和等级列。
#[test]
fn swordman_moonlight() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let state = Action::for_job(State::MoonlightSlash);
    for (growth, weapon) in [
        (0, ShortSword),
        (1, LightSword),
        (2, Katana),
        (3, GreatSword),
        (4, Blunt),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], weapon.index(), 0, 60, growth)?;
        let mut skills = vec![[77, 1]];
        if growth == 2 {
            skills.push([80, 1]);
        }
        p.install_skills(&a, &skills)?;
        let facing = p.runtime.resources.facing;
        let request = |phase| StateRequest {
            state,
            arguments: vec![phase],
            priority: 1,
            sent: true,
        };
        for (i, (dir, speed, accel)) in [
            (Direction::Stopped, 200, -500),
            (facing, 300, -550),
            (facing.opposite(), 0, 0),
        ]
        .into_iter()
        .enumerate()
        {
            p.runtime.resources.input_directions[0] = dir;
            if i == 2 && growth != 2 {
                assert!(p.receive_state(&request(2)).is_err());
                continue;
            }
            p.receive_state(&request(i as i32))?;
            let r = &p.runtime;
            let axis = &r.movement.axes[0].parameters;
            assert_eq!((axis.straight_speed, axis.acceleration), (speed, accel));
            assert_eq!(
                r.resources.current_motion().unwrap().0.index,
                [61, 62, 65][i]
            );
            assert_eq!(r.movement.rate_sources, [4; 2]);
            let atk = crate::global::attack::GetCurrentAttackInfo(&r.resources.motions);
            let s = &r.skills.skills[&77];
            let percent = crate::global::skill::GetLevelData(s, i as i32, s.level, None);
            assert_eq!(atk.damage_bonus, percent - 100);
            assert_eq!(
                atk.damage as i32,
                crate::global::skill::GetLevelData(s, i as i32 + 3, s.level, None) * 100 / percent
            );
        }
        p.receive_state(&StateRequest {
            state: Action::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(p.effects.animations.iter().all(|e| !e.attached));
    }
    Ok(())
}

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
            .SetStaticSpeedInfo([4; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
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
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        self.attached = phase != 0;
        if self.attached {
            self.attach(&r.resources, fx, LAYERS[i], 1, [0; 2])?;
        }
        Ok(())
    }
}
