//! 先由快捷格施放增益，再使用实际攻击、跳跃和双击方向指令。不能把施放后第一次站立当作结束。
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::{
        input::LogicalKey,
        movement::MovementDirection,
        state::{CharacterState, JumpPhase},
    },
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    particle_scene::Visual,
};

/// 试验中的第二次操作与技能快捷键分开。跳射在跳起后触发，滑铲等到跑动时才按攻击。
pub(super) fn input(
    skill: i32,
    now: i32,
    p: &mut PlayerCharacter,
    input: &mut BindingInputContext,
) -> Result<()> {
    let r = &p.runtime;
    let keys = &p.skill_environment.bindings;
    let right = r.resources.facing == MovementDirection::Right;
    let forward = skill == 37
        && (now == 1201 || (1281..=1481).contains(&now))
        && r.action.state != CharacterState::DashAttack;
    let attack = match skill {
        30 => now == 1201,
        33 => {
            r.action.state == CharacterState::Jump
                && r.action.jump_phase == JumpPhase::Airborne
                && r.action.jump_attack_count == 0
                && r.position()[2] > 16
        }
        37 => forward && now >= 1341 && r.action.state == CharacterState::Running,
        _ => return Ok(()),
    };
    input.primary.set_key(keys.shortcuts[0], now == 1);
    for (key, down) in [
        (LogicalKey::Attack, attack),
        (LogicalKey::Jump, skill == 33 && now == 1201),
        (LogicalKey::Left, forward && !right),
        (LogicalKey::Right, forward && right),
    ] {
        let binding = keys.keys.get(&(key as i32)).context("missing basic key")?;
        input.primary.set_key(binding.key, down);
    }
    Ok(())
}

#[derive(Default, Debug)]
pub(super) struct Boost {
    cast: bool,
    action: bool,
    layer: bool,
    shot: bool,
    flash: bool,
    trail: bool,
    running: bool,
    landed: bool,
}

impl Boost {
    /// 用实际武器、SKL 等级列、枪口、弹体和尘土判断后续动作。只有确认动作发生后才允许外层检查清场。
    pub(super) fn observe(&mut self, skill: i32, now: i32, p: &PlayerCharacter) -> Result<bool> {
        if !matches!(skill, 30 | 33 | 37) {
            return Ok(true);
        }
        let r = &p.runtime;
        let female = p.skill_environment.job == 5;
        let state = r.action.state;
        let kind = p.getWeaponSubType();
        let gun = p.gun_parameters().context("missing gun parameters")?;
        let s = r.skills.skills.get(&skill).context("missing buff skill")?;
        self.cast |= state
            == if skill == 30 {
                CharacterState::Casting
            } else {
                CharacterState::Buff
            };
        let attached = |name: &str| {
            p.effects
                .animations
                .iter()
                .any(|a| a.attached && a.path.ends_with(name))
        };
        let ready = if skill == 37 {
            self.running |= state == CharacterState::Running;
            if state == CharacterState::DashAttack {
                self.action = true;
                ensure!(
                    r.resources.motions.attack.lift_up == s.level_data(1, s.level, None),
                    "wrong sliding launch weapon {kind} t={now}"
                );
                self.layer |= p.effects.animations.iter().any(|e| {
                    e.attached
                        && e.path.ends_with("/aerialdashattack.ani")
                        && e.offset == if female { [-7, -5] } else { [0, 0] }
                });
                self.flash |= p
                    .objects
                    .effects
                    .iter()
                    .any(|a| a.path.ends_with("/dashattackdust1.ani"));
                self.trail |= p
                    .effects
                    .following
                    .iter()
                    .any(|a| a.path.ends_with("/dashattackdust2.ani"));
            }
            if self.action && state == CharacterState::Standing {
                ensure!(!attached("/aerialdashattack.ani"), "sliding layer retained");
            }
            self.running && self.action && self.layer && self.flash && self.trail
        } else {
            let silver = skill == 30;
            self.action |= state
                == if silver {
                    CharacterState::NormalAttack
                } else {
                    CharacterState::JumpAttack
                };
            if !silver && state == CharacterState::JumpAttack {
                let expected = gun[1] + s.level_data(2 + kind, s.level, None);
                ensure!(
                    r.action.jump_attack_limit == expected,
                    "wrong jump count weapon {kind} t={now}"
                );
                self.layer |= attached(if female {
                    "/stayonjumpshootat.ani"
                } else {
                    "/stayonjumpshoot.ani"
                });
            }
            let variant = if silver { 3 } else { 4 };
            self.flash |= p
                .effects
                .following
                .iter()
                .any(|a| a.variation == [0, variant] && a.path.contains("/shooteffect/"));
            let index = (if silver { 22001 } else { 22003 }) + kind as u32 * 3;
            // 检查出膛帧。弹体附层独立计时，可能早于其所属物件退场。
            if !self.shot
                && let Some(o) = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index)
            {
                let atk = o.attack.as_ref().context("missing bullet attack")?;
                ensure!(
                    o.silver_bullet() == silver
                        && o.piercing_power == Some(gun[8])
                        && o.motion.right == (r.resources.facing == MovementDirection::Right),
                    "wrong shot weapon {kind} t={now}"
                );
                if silver {
                    ensure!(
                        atk.elemental_properties.contains(&3),
                        "missing silver element"
                    );
                    let visible = o.attached.iter().any(|a| a.path.contains("/bullet/silver"));
                    ensure!(visible == (kind != 3), "wrong silver layer weapon {kind}");
                } else {
                    // 五份 JumpBullet*.atk 的原始 damage_bonus 均为零，677B1D 乘算后等于 SKL 列一。
                    ensure!(
                        atk.damage_bonus == s.level_data(1, s.level, None),
                        "wrong jump damage weapon {kind} t={now}"
                    );
                }
                self.shot = true;
            }
            if silver {
                self.trail |= p.particles.particles.iter().any(|particle| {
                    matches!(&particle.visual, Visual::Animation(path, _) if path.ends_with("/silverbulletparticle.ani"))
                });
                ensure!(
                    kind != 3 || !self.trail,
                    "unexpected hand cannon silver particles"
                );
            } else if self.shot && state == CharacterState::Standing {
                ensure!(
                    r.position()[2] == 0
                        && !attached("/stayonjumpshoot.ani")
                        && !attached("/stayonjumpshootat.ani"),
                    "jump did not land cleanly"
                );
                self.landed = true;
            }
            self.action
                && self.flash
                && self.shot
                && if silver {
                    kind == 3 || self.trail
                } else {
                    self.layer && self.landed
                }
        };
        let done = self.cast && ready;
        ensure!(
            now < 8001 || done,
            "skill {skill} weapon {kind} incomplete at {state:?} {self:?}"
        );
        Ok(done)
    }
}
