use super::*;
use crate::character::StateRequest;

/// 747919、747A29 两个入口使用固定的武器动作槽。各武器与两种粉末均核对原 CPU 计算。
#[test]
fn mage_melee_weapons() -> Result<()> {
    let a = crate::test_archive()?;
    let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/mage-melee.json"
    )))?;
    let request = |state, arguments| StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    };
    let standing = || request(CharacterState::Standing, vec![]);
    let hand = CharacterState::for_job(MageState::HandStrike);
    let swing = CharacterState::for_job(MageState::Swing);
    for weapon in 0..5 {
        for (level, powder) in [(1, None), (5, Some(89)), (20, Some(90))] {
            let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], weapon, 0, 60, 1)?;
            p.install_skills(&a, &[[14, level], [20, level], [89, 1], [90, 1]])?;
            if level == 1 {
                for row in evidence["weapon_costs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| r["weapon"] == weapon)
                {
                    let id = row["skill"].as_i64().unwrap() as i32;
                    let s = &p.runtime.skills.skills[&id];
                    let mut owner = p.skill_environment.owner();
                    assert_eq!(row["mp"], s.mp_cost(-1, Some(&mut owner))?);
                    assert_eq!(row["cool_time"], s.cool_time(-1, Some(&mut owner))?);
                }
            }
            p.runtime.resources.attributes.attack_speed = 800 + weapon as i32 * 100;
            p.runtime.resources.attributes.jump_attack_speed = 1250;
            p.runtime.resources.attributes.cast_speed = 1500;
            if let Some(skill) = powder {
                super::super::powder::finish_buff(
                    &mut p.runtime,
                    skill,
                    &mut p.skill_environment.modifier,
                )?;
            }
            assert_eq!(
                super::super::powder::kind(&p.runtime, p.weapon()),
                powder.filter(|_| weapon == 4)
            );
            let attached = |p: &PlayerCharacter| {
                p.effects
                    .animations
                    .iter()
                    .filter(|a| a.attached)
                    .map(|a| a.path.clone())
                    .collect::<Vec<_>>()
            };
            for row in evidence["palm"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["level"] == level)
            {
                p.receive_state(&request(hand, vec![0, 14]))?;
                assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 4);
                if level == 1 {
                    assert_eq!(p.runtime.movement.animation_rate, 800 + weapon as i32 * 100);
                }
                assert_eq!(
                    attached(&p),
                    ["character/mage/effect/animation/handstrike.ani"]
                );
                let held = row["ms"].as_i64().unwrap() as i32;
                p.receive_state(&request(hand, vec![1, held]))?;
                let a = &p.runtime.resources.motions.attack;
                assert!(a.weapon_damage_apply);
                assert_eq!(a.attack_type, 0);
                assert_eq!(row["bonus"], a.damage_bonus);
                assert_eq!(row["damage"].as_f64().unwrap() as f32, a.damage);
                assert_eq!(row["push"], a.push_aside);
                assert_eq!(row["lift"], a.lift_up);
                let data = p
                    .palm_hit()
                    .unwrap()
                    .data
                    .iter()
                    .map(|v| format!("{v:02x}"))
                    .collect::<String>();
                assert_eq!(row["data"], data);
                assert_eq!(
                    attached(&p),
                    ["character/mage/effect/animation/handstrike.ani"]
                );
                p.receive_state(&standing())?;
            }
            let row = evidence["whip"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["level"] == level)
                .unwrap();
            p.receive_state(&request(swing, vec![20]))?;
            assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 5);
            assert_eq!(p.runtime.movement.animation_rate, 1250);
            assert_eq!(
                attached(&p),
                ["character/mage/effect/animation/whiptomonsterswing.ani"]
            );
            let a = &p.runtime.resources.motions.attack;
            assert!(a.weapon_damage_apply);
            assert_eq!(a.attack_type, 1);
            assert_eq!(row["bonus"], a.damage_bonus);
            assert_eq!(row["damage"].as_f64().unwrap() as f32, a.damage);
            assert_eq!(row["hit"], a.hit_integer);
            assert_eq!(p.whip_friend_attack(true).unwrap().damage, 1.);
            assert_eq!(p.whip_friend_attack(false).unwrap().damage, 0.);
            assert!(!p.whip_friend_attack(true).unwrap().weapon_damage_apply);
            assert!(!p.whip_friend_attack(false).unwrap().weapon_damage_apply);
            p.receive_state(&standing())?;
            assert!(attached(&p).is_empty());
        }
    }
    Ok(())
}

/// 实际快捷键和右、右、技能指令分别测试起手松键、满蓄仍保持，以及命中停顿扣时。
#[test]
fn mage_melee_charge_inputs() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = crate::test_archive()?;
    let hand = CharacterState::for_job(MageState::HandStrike);
    for command in [false, true] {
        for early in [false, true] {
            let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
            p.runtime.network_identity = Some([0x111, 7]);
            p.install_skills(&a, &[[14, 1]])?;
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries
                .iter()
                .position(|e| *e == Some(14))
                .context("missing HandStrike binding")?;
            entries.swap(0, slot);
            let b = &p.skill_environment.bindings;
            let key = if command {
                b.keys[&(LogicalKey::Skill as i32)].key
            } else {
                b.shortcuts[0]
            };
            let right = b.keys[&(LogicalKey::Right as i32)].key;
            let mut dev = crate::input::BindingInputContext::default();
            let mut start = None;
            let mut released = false;
            for now in (10..=2000).step_by(10) {
                dev.primary
                    .set_key(right, command && matches!(now, 10 | 30));
                let release = if early {
                    60
                } else {
                    start.map_or(2000, |t| t + 650)
                };
                dev.primary.set_key(key, now >= 50 && now < release);
                let keys = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                p.update(now, &keys, None)?;
                if let Some(q) = p.runtime.pending_request()
                    && q.state == hand
                    && q.arguments[0] == 1
                {
                    if early {
                        assert!(q.arguments[1] < 500);
                    } else {
                        assert_eq!(q.arguments[1], 600);
                    }
                    released = true;
                }
                p.apply_local_notifications()?;
                if now == 50 {
                    assert_eq!(p.runtime.action.state, hand, "command={command}");
                }
                if released {
                    assert_eq!(
                        p.palm_hit().unwrap().data.len(),
                        if early { 25 } else { 27 }
                    );
                    break;
                }
                if !early
                    && start.is_none()
                    && matches!(
                        p.profession.mage().unwrap().melee.hand,
                        Some(Hand::Charging { .. })
                    )
                {
                    start = Some(now);
                    p.runtime.pause_for_hit(50)?;
                }
                if start.is_some_and(|t| now - t == 600) {
                    assert_eq!(p.skill_hold(14).unwrap().progress, 1.);
                }
            }
            assert!(released, "command={command} early={early}");
        }
    }
    Ok(())
}

/// 同一份 05h 参数送入控制席和接收席，接收席不得因本机没有发动键而自行释放。
#[test]
fn mage_melee_handstrike() -> Result<()> {
    let a = crate::test_archive()?;
    let state = CharacterState::for_job(MageState::HandStrike);
    let req = |arguments| StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    };
    for (held, percent, fixed) in [
        (0, 200, 52),
        (250, 250, 64),
        (500, 300, 77),
        (1100, 300, 77),
    ] {
        let mut player = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 1)?;
        player.install_skills(&a, &[[14, 1]])?;
        player.runtime.controlling = false;
        player.receive_state(&req(vec![0, 14]))?;
        for now in (10..=950).step_by(10) {
            player.update(now, &Default::default(), None)?;
        }
        assert_eq!(
            player
                .runtime
                .resources
                .motions
                .motion_snapshot()
                .unwrap()
                .frame,
            7
        );
        assert!(player.runtime.pending_request().is_none());
        assert_eq!(player.skill_hold(14).unwrap().progress, 1.);
        player.receive_state(&req(vec![1, held]))?;
        let attack = &player.runtime.resources.motions.attack;
        assert_eq!(attack.damage_bonus, percent - 100);
        assert_eq!(attack.damage, fixed as f32 * 100. / percent as f32);
        assert_eq!((attack.push_aside, attack.lift_up), (400, 200));
        assert_eq!(
            player
                .runtime
                .resources
                .motions
                .motion_snapshot()
                .unwrap()
                .frame,
            8
        );
        assert!(!player.skill_hold(14).unwrap().active);
        player.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(!player.effects.animations.iter().any(|fx| fx.attached));
    }
    Ok(())
}

/// 鞭挞按目标选择三份原 ATK，独立命中特效在主体退出后由对象世界回收。
#[test]
fn mage_melee_whip() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 1)?;
    p.install_skills(&a, &[[20, 1]])?;
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(MageState::Swing),
        arguments: vec![20],
        priority: 1,
        sent: true,
    })?;
    let attack = &p.runtime.resources.motions.attack;
    assert_eq!(
        (attack.damage, attack.damage_bonus, attack.attack_type),
        (20., 60, 1)
    );
    assert_eq!(p.whip_friend_attack(true).unwrap().damage, 1.);
    assert_eq!(p.whip_friend_attack(false).unwrap().damage, 0.);
    let hit = crate::collision::CollisionBox::from_bounds([330, 230, 50, 10, 10, 10]);
    p.mage_melee_contact(hit, [340, 230, 0], None)?;
    assert_eq!(p.objects.effects.len(), 1);
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 0,
        sent: true,
    })?;
    assert!(!p.effects.animations.iter().any(|fx| fx.attached));
    assert_eq!(p.objects.effects.len(), 1);
    for now in (10..=2000).step_by(10) {
        p.update(now, &Default::default(), None)?;
    }
    assert!(p.objects.effects.is_empty());
    Ok(())
}

/// 同队角色的两份加速与实际 PTL 共用存活期，解除后不再发射，场上余粒自行结束。
#[test]
fn mage_melee_whip_party_particles() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
    let mut target = PlayerCharacter::load_job(&a, 0, [380., 230., 0.], 1, 0, 60, 0)?;
    p.install_skills(&a, &[[20, 1]])?;
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(MageState::Swing),
        arguments: vec![20],
        priority: 1,
        sent: true,
    })?;
    let mut emitted = false;
    for now in (10..=4000).step_by(10) {
        target.update(now, &Default::default(), None)?;
        if matches!(now, 10 | 20 | 30) {
            p.friendly_contact(&mut target.runtime);
        }
        if now == 1000 {
            // DDC94C 的死亡回调不解除鞭挞，受体仍保持原来的两份独立期限。
            target.runtime.hp.dead = true;
            crate::jobs::common::advance(
        &mut target.runtime, &mut target.skill_environment, &mut target.usage, &mut target.effects,
        &mut target.objects, &mut target.particles, &Default::default(),
    )?;
            target.runtime.hp.dead = false;
            assert_eq!(target.runtime.status_changes(now).count(), 0);
            let common = &mut target.runtime.common_skills;
            assert_eq!(common.timed_statuses(now).filter(|t| t.0 == 20).count(), 2);
            assert!(!common.active(20));
            common.disenchant();
            assert!(common.timed_statuses(now).all(|t| t.0 != 20));
        }
        target.advance_particles(&a)?;
        emitted |= !target.particles.particles.is_empty();
    }
    assert!(emitted);
    assert!(target.particles.particles.is_empty());
    Ok(())
}
