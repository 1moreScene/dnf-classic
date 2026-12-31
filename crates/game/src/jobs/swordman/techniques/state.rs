//! 根据职业状态和阶段参数选择主体及攻击信息。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::swordman as skill_id;
use super::*;

impl Techniques {
    /// 793E45 的职业分派，状态八及七仍由公共入口处理。
    pub(crate) fn handles(state: Action) -> bool {
        matches!(
            state.job::<State>(),
            Some(
                State::Guard
                    | State::Wave
                    | State::ShockWaveArea | State::WaveSpinAreaBomb
                    | State::WaveEye | State::WaveEyeClaw | State::WaveEyeWing | State::WaveEyeSpear
                    | State::GhostStepSlash | State::Kalla | State::Blache
                    | State::GrandWave | State::ReflectGuard
                    | State::BloodLust
                    | State::HopSmash
                    | State::VaneSlash
                    | State::GoreCross
                    | State::HitBack
                    | State::BloodyRave
                    | State::StandAloneWave
                    | State::OutRageBreak
                    | State::HellbenterFinish
                    | State::HundredSwordReady | State::HundredSwordMove | State::HundredSwordFinish
                    | State::IllusionSlash
                    | State::MoonlightSlash
                    | State::AshenFork
                    | State::RapidMoveSlash
                    | State::TripleSlash
                    | State::MomentarySlash
                    | State::DashAttackMultiHit
                    | State::UpperSlashAfter
                    | State::ChargeCrash
            )
        )
    }

    /// 795000 的分段、795428 的拔刀斩、79ADDC 的追加上挑和 799ECD 的破军共用角色入口。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let state = request
            .state
            .job::<State>()
            .context("missing swordman state")?;
        if matches!(state,State::HardAttack|State::GhostStepSlash|State::Kalla|State::Blache) {
            return self.enter_ghost_action(r,fx,modifier,request,state);
        }
        if matches!(state, State::ShockWaveArea | State::WaveSpinAreaBomb) {
            return self.enter_wave_area(r,fx,modifier,request,state);
        }
        if state==State::BloodyRave {return self.enter_rave(r,fx,modifier,request);}
        if state == State::StandAloneWave {
            return self.enter_stand_alone(r, fx, modifier, kind, request);
        }
        if state==State::OutRageBreak {
            return self.enter_outrage(r,fx,modifier,request);
        }
        if state==State::HellbenterFinish {
            return self.enter_hell(r,fx,modifier,request);
        }
        if state == State::AshenFork {
            return self.enter_ashen(r, modifier, kind, request);
        }
        if state == State::RapidMoveSlash {
            return self.enter_rapid(r, fx, modifier, kind, request);
        }
        if state == State::Guard {
            return self.enter_guard(r, fx, modifier, kind, request);
        }
        if state == State::BloodLust {
            return self.enter_blood(r, fx, modifier, request);
        }
        if state == State::ReflectGuard {
            return self.enter_bead(r,fx,modifier,request);
        }
        if state == State::GrandWave {
            return self.enter_grand_wave(r, fx, modifier, request);
        }
        if wave_eye::handles(state) {
            return self.enter_eye(r, fx, modifier, request, state);
        }
        if state==State::Wave {
            return self.enter_wave(r,modifier,kind,request);
        }
        if state==State::HopSmash {
            return self.enter_hop(r,fx,modifier,kind,request);
        }
        if state==State::VaneSlash {
            return self.enter_vane(r,fx,modifier,kind,request);
        }
        if state==State::GoreCross {
            return self.enter_gore(r,fx,modifier,request);
        }
        if hundred::handles(state) {
            return self.enter_hundred(r, fx, modifier, request, state);
        }
        if state == State::IllusionSlash {
            return self.enter_illusion(r, modifier, kind, request);
        }
        if state == State::MoonlightSlash {
            return self.enter_moonlight(r, fx, modifier, request);
        }
        let args = &request.arguments[..];
        let phase = args.first().copied().unwrap_or(0);
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let (id, motion, attack) = match state {
            State::HitBack => {
                ensure!(matches!(args, [0 | 1]), "invalid hit back direction");
                (HIT_BACK, 2, 1)
            }
            State::TripleSlash => {
                ensure!(matches!(args, [0..=4, 0..=4]), "invalid triple slash");
                self.limit = if v.unlocked(kind, &[(LightSword, 1), (Katana, 0)]) {
                    5
                } else {
                    3
                };
                ensure!(phase < self.limit, "locked triple slash");
                let attack = if self.limit == 3 && phase == TRIPLE_THIRD {
                    7
                } else {
                    phase + 2
                };
                (skill_id::TRIPLE_SLASH, phase as usize + 3, attack as usize)
            }
            State::MomentarySlash => {
                ensure!(
                    args.is_empty() || args == [MOMENTARY_FOLLOW_UP] && v.unlocked(kind, &[(Katana, 2), (LightSword, 3)]),
                    "invalid momentary slash"
                );
                (skill_id::MOMENTARY_SLASH, 8, 8)
            }
            State::DashAttackMultiHit => {
                ensure!(args.is_empty(), "invalid dash attack");
                (skill_id::DASH_ATTACK_MULTI_HIT, 11, 14)
            }
            State::UpperSlashAfter => {
                ensure!(
                    args.is_empty() && v.unlocked(kind, FOLLOW_UP),
                    "invalid upper slash followup"
                );
                (UPPER_SLASH, 16, 19)
            }
            State::ChargeCrash => {
                ensure!(
                    matches!(args, [charge_crash::DASH | charge_crash::UPPER, 0] | [charge_crash::CHARGE] | [charge_crash::DOWN, 0..=i32::MAX]),
                    "invalid charge crash"
                );
                if phase >= charge_crash::CHARGE {
                    ensure!(v.unlocked(kind, &[(GreatSword, 2), (Blunt, 1)]), "locked charge crash");
                }
                (skill_id::CHARGE_CRASH, 43 + phase.min(charge_crash::CHARGE) as usize, 42 + phase.min(charge_crash::CHARGE) as usize)
            }
            _ => anyhow::bail!("unsupported swordman action"),
        };
        ensure!(
            v.rank(id) > 0 && self.loaded.contains(&id),
            "unlearned swordman action"
        );
        let handle = *self
            .attacks
            .get(&attack)
            .context("missing swordman attack handle")?;
        self.phase = phase;
        basic::begin_motion(r, motion, handle)?;
        r.action.current_attack_skill = id;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let info = &mut r.resources.motions.attack;
        let mut dash = None;
        let mut speed = 2;
        let mut sounds = vec![];
        match state {
            // 794E05..794F4A 反击只取一个朝向参数，命中音沿用当前武器。
            State::HitBack => {
                crate::global::motion::SetCurrentDirection(if phase == Direction::Left as i32 { Direction::Left } else { Direction::Right }, &r.movement, &mut r.resources.facing);
                SetCurrentAttackBonusRate(info, v.percent(HIT_BACK, 1) - 100);
                r.resources.play("SM_HITBACK");
                r.resources.weapon_attack(0, 2);
            }
            State::TripleSlash => {
                match args[1] {
                    v if v == Direction::Left as i32 => crate::global::motion::SetCurrentDirection(Direction::Left, &r.movement, &mut r.resources.facing),
                    v if v == Direction::Right as i32 => crate::global::motion::SetCurrentDirection(Direction::Right, &r.movement, &mut r.resources.facing),
                    _ => {}
                }
                let column = if self.limit == 3 {
                    [0, 0, 1][phase as usize]
                } else {
                    [0, 0, 0, 1, 2][phase as usize]
                };
                basic::set_skill_damage(info, v.percent(skill_id::TRIPLE_SLASH, column), v.damage(skill_id::TRIPLE_SLASH, column + 3))?;
                if phase == TRIPLE_FIFTH {
                    SetCurrentAttacknUpForce(
                        info,
                        if kind == LightSword {
                            v.level(skill_id::LIGHT_SWORD_MASTERY, 3)
                        } else {
                            v.level(skill_id::BLADE_MASTERY, 2)
                        },
                    );
                }
                dash = Some([v.fixed(skill_id::TRIPLE_SLASH, 0), v.fixed(skill_id::TRIPLE_SLASH, 1)]);
                sounds.push(if phase + 1 == self.limit {
                    "SM_TRIPLE3"
                } else if phase % 2 == 0 {
                    "SM_TRIPLE1"
                } else {
                    "SM_TRIPLE2"
                });
                sounds.push("R_TSLASH");
            }
            State::MomentarySlash => {
                speed = 0;
                sounds.push("SM_BAL_READY");
                SetCurrentAttackBonusRate(info, v.percent(skill_id::MOMENTARY_SLASH, 0) - 100);
                if phase == MOMENTARY_FOLLOW_UP {
                    let (skill, first, status) = if kind == Katana {
                        (skill_id::BLADE_MASTERY, 4, ActiveStatus::Bleeding)
                    } else {
                        (skill_id::LIGHT_SWORD_MASTERY, 8, ActiveStatus::Lightning)
                    };
                    SetCurrentAttackBonusRate(info, v.percent(skill, first) - 100);
                    SetCurrentAttackeDamageAct(info, 2);
                    info.active_status[0] = crate::attack::AttackActiveStatus {
                        status: status as i32,
                        probability: v.level(skill, first + 1) as f32 * 0.1,
                        level: v.level(skill, first + 2),
                        duration: v.level(skill, first + 3),
                        parameters: vec![v.level(skill, first + 4)],
                    };
                }
            }
            State::DashAttackMultiHit => {
                basic::set_skill_damage(info, v.percent(skill_id::DASH_ATTACK_MULTI_HIT, 0), v.damage(skill_id::DASH_ATTACK_MULTI_HIT, 2))?;
                info.stuck -= v.level(skill_id::DASH_ATTACK_MULTI_HIT, 1) as f32 * 0.1;
                dash = match r.resources.input_directions[0] {
                    Direction::Stopped => Some([v.fixed(skill_id::DASH_ATTACK_MULTI_HIT, 0), v.fixed(skill_id::DASH_ATTACK_MULTI_HIT, 1)]),
                    d if d == GetDirection(&r.resources) => Some([v.fixed(skill_id::DASH_ATTACK_MULTI_HIT, 2), v.fixed(skill_id::DASH_ATTACK_MULTI_HIT, 3)]),
                    _ => None,
                };
                r.resources.weapon_attack(1, 3);
                self.pending = Some(20020);
            }
            State::UpperSlashAfter => {
                sounds.extend(["UPPER_SLASH_02", "SM_UPPERSLASH_ADD"]);
                SetCurrentAttackBonusRate(info, v.percent(skill_id::SHORT_SWORD_MASTERY, 2) - 100);
                SetCurrentAttacknUpForce(info, v.level(skill_id::SHORT_SWORD_MASTERY, 3));
                // 79AE28..79AF09 仅控制端读取横向输入，按上挑静态表决定前移和减速。
                dash = Some(if !IsMyControlObject(r) {
                    [0, 0]
                } else {
                    match r.resources.input_directions[0] {
                        Direction::Stopped => [v.fixed(UPPER_SLASH, 0), v.fixed(UPPER_SLASH, 1)],
                        dir if dir == GetDirection(&r.resources) => [
                            v.fixed(UPPER_SLASH, 0).wrapping_add(v.fixed(UPPER_SLASH, 2)),
                            v.fixed(UPPER_SLASH, 1).wrapping_add(v.fixed(UPPER_SLASH, 3)),
                        ],
                        _ => [0, 0],
                    }
                });
            }
            State::ChargeCrash => match phase {
                charge_crash::DASH => {
                    sounds.extend(["SM_CHARGE_CRASH", "CCRASH_MOVING"]);
                    SetCurrentAttackBonusRate(info, v.percent(skill_id::CHARGE_CRASH, 0) - 100);
                    dash = Some([v.fixed(skill_id::CHARGE_CRASH, 0), v.fixed(skill_id::CHARGE_CRASH, 1)]);
                }
                charge_crash::UPPER => {
                    sounds.push("SM_CHARGE_CRASH_UP");
                    SetCurrentAttackBonusRate(info, v.percent(skill_id::CHARGE_CRASH, 1) - 100);
                }
                charge_crash::CHARGE => {
                    sounds.push("CCRASH_GET");
                    let rate = r.resources.attributes.attack_speed;
                    self.charge_time = ChargeTime::by_attack_speed(v.fixed(skill_id::CHARGE_CRASH, 3), rate)?;
                    SetCurrentAttackInfo(&mut r.resources, None);
                }
                _ => {
                    sounds.extend(["SM_CHARGE_CRASH_DOWN", "JAKYEOL_SWING"]);
                    let (skill, col) = if kind == GreatSword { (skill_id::HEAVY_SWORD_MASTERY, 8) } else { (skill_id::BLUNT_MASTERY, 5) };
                    let lo = v.percent(skill, col);
                    let hi = v.percent(skill, col + 1);
                    let (damage, full) = self.charge_time.resolve(args[1], lo, hi)?;
                    self.full_charge = full;
                    SetCurrentAttackBonusRate(info, damage - 100);
                }
            },
            _ => unreachable!(),
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if let Some([speed, acceleration]) = dash {
            basic::decelerate(r, 0, speed, acceleration)?;
        }
        r.movement.SetStaticSpeedInfo(
            [if speed == 0 || state == State::HitBack { 0 } else { 2 }, speed],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        let facing = GetDirection(&r.resources);
        basic::directions(
            r,
            [
                if dash.is_some() {
                    facing
                } else {
                    Direction::Stopped
                },
                Direction::Stopped,
            ],
        )?;
        SetZVelocity(&mut r.physics, 0.)?;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        for sound in sounds {
            r.resources.play(sound);
        }
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: args.to_vec(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let res = &mut r.resources;
        match state {
            State::TripleSlash => {
                self.attach(
                    res,
                    fx,
                    &format!("tripleslash/slash{}", phase + 1),
                    2,
                    [0; 2],
                )?;
                self.attach(
                    res,
                    fx,
                    &format!("tripleslash/move{}", phase % 2 + 1),
                    1,
                    [0; 2],
                )?;
            }
            State::MomentarySlash => {
                if phase == MOMENTARY_FOLLOW_UP {
                    res.motions.seek_frame(1, res.now_ms)?;
                }
                res.sound_at_frame(2, "SM_BAL_SHOT");
                res.sound_at_frame(2, res.weapon_sound(1));
            }
            State::ChargeCrash => match phase {
                charge_crash::DASH => {
                    self.attach(res, fx, "chargecrash/dash", 1, [0; 2])?;
                    self.attach(res, fx, "chargecrash/dustdash", 2, [0; 2])?;
                }
                charge_crash::CHARGE => {
                    res.motions.seek_frame(0, res.now_ms)?;
                    res.motions.set_paused(true, res.now_ms)?;
                    self.attach(res, fx, "chargecrash/charge", 1, [-55, -130])?;
                    let effect = &mut fx.animations[self.layers["chargecrash/charge"]];
                    self.charge_time.prepare_effect(&mut effect.animation, res.now_ms)?;
                }
                charge_crash::DOWN => {
                    // 79A491 先定位下劈帧，79A49E 再解除暂停。
                    res.motions.seek_frame(3, res.now_ms)?;
                    res.motions.set_paused(false, res.now_ms)?;
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}
