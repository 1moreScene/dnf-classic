//! 78ED0B 和 798304 的猛龙断空斩，准备和移动两段共享一次攻击计数。
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetState};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;

impl Techniques {
    /// 798394 的准备段先决定武器和次数，只有重新按下才进入下一次准备。
    pub(super) fn enter_rapid(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let [phase, dir] = request.arguments[..] else {
            anyhow::bail!("invalid rapid move slash")
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&72)
                && v.rank(72) > 0
                && matches!(phase, 0 | 1)
                && (0..=4).contains(&dir),
            "invalid rapid move"
        );
        let light = v.unlocked(kind, &[(LightSword, 2)]);
        let start = GetState(&r.action) != request.state;
        if phase == 0 {
            self.limit = v.fixed(72, 0) + i32::from(v.unlocked(kind, &[(ShortSword, 0)]));
            self.rapid_index = if start { 0 } else { self.rapid_index + 1 };
        }
        ensure!(
            self.rapid_index < self.limit && (start && phase == 0 || !start && self.phase != phase),
            "invalid rapid sequence"
        );
        self.phase = phase;
        let last = self.rapid_index + 1 == self.limit;
        let n = usize::from(last);
        let mut axes = [Direction::Stopped; 2];
        if phase == 0 {
            basic::begin_extra(r, 47 + n, None)?;
            r.resources.play(if self.rapid_index == 0 {
                "SM_MENGRYONG_START"
            } else if last {
                "SM_MENGRYONG_FIN"
            } else {
                "R_SM_MENGRYONG"
            });
            match dir {
                0 => crate::global::motion::SetCurrentDirection(Direction::Left, &r.movement, &mut r.resources.facing),
                1 => crate::global::motion::SetCurrentDirection(Direction::Right, &r.movement, &mut r.resources.facing),
                _ => {}
            }
        } else {
            basic::begin_motion(r, 49 + n, self.attacks[&(45 + n)])?;
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            let attack = &mut r.resources.motions.attack;
            SetCurrentAttackBonusRate(attack, v.percent(72, n as i32) - 100);
            self.rapid_hits = v.fixed(72, 1);
            if light && let Some(slot) = attack.active_status.iter_mut().find(|a| a.status == 18) {
                *slot = crate::attack::AttackActiveStatus {
                    status: 6,
                    probability: v.level(4, 4) as f32 * 0.1,
                    level: v.level(4, 5),
                    duration: v.level(4, 6),
                    parameters: vec![v.level(4, 7)],
                };
            }
            r.resources.weapon_attack(0, 2);
            r.resources.play("MENGRYOUNG_ATK");
            axes[0] = GetDirection(&r.resources);
            axes[1] = match dir {
                2 => Direction::Up,
                3 => Direction::Down,
                _ => Direction::Stopped,
            };
        }
        r.action.current_attack_skill = 72;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if phase == 1 {
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            let rates = [2, 4].map(|col| (v.fixed(72, col), v.fixed(72, col + 1)));
            for (i, (speed, time)) in rates.into_iter().enumerate() {
                basic::decelerate(r, i, speed, time)?;
            }
        }
        r.movement
            .SetStaticSpeedInfo([2; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, axes)?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let res = &r.resources;
        if phase == 1 {
            self.attach(res, fx, "rapidmoveslash/move1", 4, [0; 2])?;
            self.attach(res, fx, "rapidmoveslash/move2", 6, [0; 2])?;
            let name = format!("rapidmoveslash/slash{}", n + 1);
            fx.animations[self.layers[&name]].scale = match kind {
                GreatSword => 1.,
                ShortSword => [0.85, 0.77][n],
                _ => [0.9, 0.83][n],
            };
            self.attach(res, fx, &name, 5, [0; 2])?;
            self.attach(res, fx, "rapidmoveslash/dust", 1, [0; 2])?;
        }
        if light {
            let stem = if phase == 0 {
                "lightready"
            } else {
                "lightmove"
            };
            for i in 1..=6 {
                self.attach(
                    res,
                    fx,
                    &format!("rapidmoveslash/{stem}{}-{i}", n + 1),
                    if i <= 3 { i - 4 } else { i - 3 },
                    [0; 2],
                )?;
            }
        }
        Ok(())
    }

    /// 78EDDC 至 78EF89。后续每次消耗 MP，物品只在第一段扣除。
    pub(super) fn rapid(
        &self,
        c: &CommonActionControl,
        finished: bool,
        res: &CharacterResources,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<()> {
        if self.phase == 0 {
            if finished {
                AddSetStatePacketActiveObject(
                    queue,
                    c.state,
                    vec![1, res.input_directions[1] as i32],
                    0,
                    true,
                );
            }
        } else if let Some(dir) = input.match_skill(72)?
            && input.use_skill(72, SkillUseOptions::MP_ONLY)?
        {
            AddSetStatePacketActiveObject(queue, c.state, vec![0, dir as i32], 1, true);
        } else if finished {
            AddSetStatePacketActiveObject(queue, Action::Standing, vec![], 0, true);
        }
        Ok(())
    }
}
