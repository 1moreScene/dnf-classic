//! 两个枪手输入端通过相同 05/15 通知驱动同一组真实 SKL、枪械和发射器。
use super::*;
use crate::{
    character::{StateRequest, movement::MovementDirection},
    input::BindingInputContext,
    jobs::{basic::BasicJob, gunner::Gunner, player::PlayerCharacter},
    skill::learning,
};

/// 读取本机实际运行的脚本。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 主动、被动、偷学和觉醒均通过实际导师/学习消费者检查。
#[test]
fn gunner_ranger_learning() -> Result<()> {
    let a = archive()?;
    let mut actor = dnf_protocol::Character {
        slot: 0,
        name: String::new(),
        job: 2,
        growth: 1,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let scope: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/gunner-ranger.json"
    ))?;
    for row in scope["skills"].as_array().unwrap() {
        let id = row["id"].as_u64().unwrap() as u8;
        let d = learning::load(&a, 2, id)?;
        let limit = row["maximum"][1].as_i64().unwrap() as i32;
        actor.growth = 1;
        // 生活职业和公会技能也有非零上限，普通 SP 入口不接受。公会另取角色转职及 GSP。
        if matches!(id, 191..=194 | 200..=201) {
            assert_eq!(learning::maximum(&d, id, &actor), Err(1250), "skill {id}");
            if id >= 200 {
                assert!(learning::guild_price(&d, &actor, 0).is_some(), "skill {id}");
                assert_eq!(learning::guild_price(&d, &actor, limit as u8), None);
            }
            continue;
        }
        assert_eq!(learning::maximum(&d, id, &actor), Ok(limit), "skill {id}");
        if matches!(id, 2 | 40 | 42) {
            assert_eq!(learning::steal_limit(&d, 1), Some(limit), "{id}");
            assert!(learning::steal_offered(&a, 2, id)?, "{id}");
        } else if matches!(id, 64 | 66) {
            assert_eq!(learning::teacher_limit(&d, 1), None);
            actor.growth = 0x11;
            let awakened = row["second"][2].as_i64().unwrap() as i32;
            assert_eq!(learning::teacher_limit(&d, actor.growth), Some(awakened));
            assert_eq!(learning::maximum(&d, id, &actor), Ok(awakened));
        } else if row["fitness"].as_array().unwrap().iter().any(|v| v == 1) {
            assert_eq!(learning::teacher_limit(&d, 1), Some(limit), "{id}");
        }
    }
    for growth in [2, 3, 4] {
        assert_eq!(
            learning::steal_limit(&learning::load(&a, 2, 11)?, growth),
            Some(5)
        );
    }
    assert!(learning::steal_offered(&a, 2, 11)?);
    Ok(())
}

/// 以实际角色初始化命令及装备，避免只校验公式而没有模拟客户端动作。
fn player(a: &Archive, job: u8, kind: usize, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [320., 300., 0.], kind, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 同一组设备输入经过正式命令检查和本地通知，保留状态通知供观察席回放。
fn sample(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    now: i32,
    skill: bool,
    attack: bool,
) -> Result<Option<StateRequest>> {
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], skill);
    keys.primary.set_key(b.keys[&5].key, attack);
    let held = b.sample(keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    let request = p.runtime.pending_request().cloned();
    p.apply_local_notifications()?;
    Ok(request)
}

/// 20 的方向只翻转一次，5 正向。对照修改等级列后的真实接收方弹体、暴击、贯穿和冷却。
#[test]
fn gunner_ranger_turning_shot() -> Result<()> {
    let a = archive()?;
    for (job, id, kind) in [(2, 5, 0), (2, 20, 0), (2, 20, 1), (5, 20, 0)] {
        for (right, value) in [(true, 111), (false, 137)] {
            let mut p = player(&a, job, kind, &[[5, 3], [20, 1], [22, 2]])?;
            let mut remote = player(&a, job, kind, &[[5, 3], [20, 1], [22, 2]])?;
            let facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            for q in [&mut p, &mut remote] {
                q.runtime.resources.facing = facing;
                for (skill, col, number) in [
                    (20, 0, value),
                    (5, 0, 713),
                    (5, 2, 221),
                    (5, 3, 32),
                    (22, 1, 19),
                ] {
                    let s = q.runtime.skills.skills.get_mut(&skill).unwrap();
                    s.data.level_info[col][s.level as usize - 1] = number;
                }
            }
            remote.runtime.controlling = false;
            p.runtime.skill_input.entries[0] = Some(id);
            let mana = p.usage.mp.value;
            let mut keys = BindingInputContext::default();
            let req = sample(&mut p, &mut keys, 1, true, false)?.context("shot request")?;
            assert_eq!(req.arguments, [1, id]);
            assert!(p.usage.mp.value < mana);
            remote.receive_state(&req)?;
            let dir = if id == 20 { facing.opposite() } else { facing };
            for q in [&p, &remote] {
                assert_eq!(q.runtime.resources.facing, dir);
                assert_eq!(
                    q.effects
                        .animations
                        .iter()
                        .filter(|x| x.attached && x.path.contains("turningshoot"))
                        .count(),
                    if id == 20 { 2 } else { 0 }
                );
            }
            assert!(p.runtime.skills.skills[&5].is_in_cool_time(1));
            assert!(p.runtime.skills.skills[&20].is_in_cool_time(1));
            let mut shots = 0;
            for now in (11..2001).step_by(10) {
                let req = sample(&mut p, &mut keys, now, false, false)?;
                remote.update(now, &Default::default(), None)?;
                if let Some(req) = req {
                    remote.receive_state(&req)?;
                }
                for o in &mut p.objects.instances {
                    let Some(packet) = o.take_creation(0x111) else {
                        continue;
                    };
                    shots += 1;
                    remote.receive_passive(packet)?;
                    let other = remote.objects.instances.last().unwrap();
                    assert_eq!(other.piercing_power, o.piercing_power);
                    let attack = o.attack.as_ref().unwrap();
                    let base = if id == 20 { 713 * value / 100 } else { 713 };
                    assert_eq!(attack.damage_bonus, base - 100);
                    assert!((attack.critical_hit - 22.1).abs() < 0.001);
                    assert_eq!(
                        o.piercing_power,
                        Some(p.gunner.as_ref().unwrap().columns()[8] + 32 + if kind == 0 { 19 } else { 0 })
                    );
                    assert_eq!(
                        serde_json::to_value(attack)?,
                        serde_json::to_value(other.attack.as_ref().unwrap())?
                    );
                    assert_eq!(remote.runtime.resources.facing, dir);
                }
            }
            assert_eq!(shots, 1);
            for q in [&p, &remote] {
                assert_eq!(q.runtime.action.state, CharacterState::Standing);
                assert!(
                    !q.effects
                        .animations
                        .iter()
                        .any(|x| x.attached && x.path.contains("turningshoot"))
                );
            }
        }
    }
    Ok(())
}

/// 11 保留普通射击连段，首次拔枪速度读第零列，后续直至末发不再扣费。
#[test]
fn gunner_ranger_fast_shoot() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for value in [139, 621] {
            let mut p = player(&a, job, 0, &[[11, 2], [5, 3], [20, 1], [24, 1]])?;
            let s = p.runtime.skills.skills.get_mut(&11).unwrap();
            s.data.level_info[0][s.level as usize - 1] = value;
            p.runtime.resources.attributes.attack_speed = 1000;
            let gun = Gunner::load(
                &a,
                if job == 2 {
                    BasicJob::Gunner
                } else {
                    BasicJob::AtGunner
                },
                GunnerWeapon::Revolver,
            )?;
            let speed = gun.draw_rate(&p.runtime);
            let mut keys = BindingInputContext::default();
            p.runtime.skill_input.entries[0] = Some(11);
            let req =
                sample(&mut p, &mut keys, 1, true, false)?.context("FastShoot input missing")?;
            assert_eq!(req.arguments, [0, 11]);
            assert_eq!(p.runtime.movement.animation_rate, speed + value);
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|x| x.attached && x.path.ends_with("normalstart.ani"))
            );
            let mut count = 0;
            let mut end = false;
            let mut allowed = false;
            for now in (11..3601).step_by(10) {
                sample(&mut p, &mut keys, now, false, !end && now % 60 < 31)?;
                allowed |= p.runtime.skills.skills[&20].enabled_for_state;
                for o in &mut p.objects.instances {
                    if o.take_creation(0x111).is_some() {
                        count += 1;
                        end |= p.runtime.action.attack_index == 1;
                    }
                }
                if end && p.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert!(allowed);
            assert!(end);
            assert_eq!(count, gun.columns()[0]);
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|x| x.attached && x.path.contains("/fastshoot/"))
            );
        }
    }
    Ok(())
}

/// 左轮精通和快速填装读独立的等级列；武器切换后验证非左轮无修正。
#[test]
fn gunner_ranger_revolver_clocks() -> Result<()> {
    let a = archive()?;
    for kind in [GunnerWeapon::Revolver, GunnerWeapon::AutomaticPistol] {
        let mut p = player(&a, 2, kind.index(), &[[22, 1], [23, 1]])?;
        let gun = Gunner::load(&a, BasicJob::Gunner, kind)?;
        for (speed, bonus, reload) in [(1000, 11, 7), (1270, 24, 31)] {
            p.runtime.resources.attributes.attack_speed = speed;
            p.runtime
                .skills
                .skills
                .get_mut(&22)
                .unwrap()
                .data
                .level_info[0][0] = bonus;
            p.runtime
                .skills
                .skills
                .get_mut(&23)
                .unwrap()
                .data
                .level_info[0][0] = reload;
            let m = &mut p.skill_environment.modifier;
            let applies = i32::from(kind == GunnerWeapon::Revolver);
            let first = (1000. / f64::from(speed)) as f32;
            let second =
                (f64::from(first) - f64::from(applies * bonus) * f64::from(0.01_f32)) as f32;
            assert_eq!(
                gun.delay(&p.runtime, m, 0),
                (f64::from(gun.columns()[3]) * f64::from(first)) as i32
            );
            assert_eq!(
                gun.delay(&p.runtime, m, 1),
                (f64::from(gun.columns()[4]) * f64::from(second)) as i32
            );
            let rate =
                f64::from(speed as f32 * 0.001) + f64::from(applies * reload) * f64::from(0.01_f32);
            assert_eq!(
                gun.reload_rate(&p.runtime, m),
                (f64::from(gun.columns()[5]) * rate) as i32
            );
        }
    }
    Ok(())
}

/// 60 的效果仅施放完成后存在；角色换房保留增益，旧弹在命中点重新读取当前枪种。
#[test]
fn gunner_ranger_death_by_revolver() -> Result<()> {
    let a = archive()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 2)?;
    for (duration, bonus) in [(3500, 17), (5000, 39)] {
        let mut p = player(&a, 2, 0, &[[60, 1], [5, 3]])?;
        let s = p.runtime.skills.skills.get_mut(&60).unwrap();
        s.data.level_info[0][0] = duration;
        s.data.level_info[1][0] = bonus;
        p.runtime.skill_input.entries[0] = Some(60);
        let mut keys = BindingInputContext::default();
        let req = sample(&mut p, &mut keys, 1, true, false)?.context("Death by Revolver")?;
        assert_eq!(req.state, CharacterState::Buff);
        assert!(!p.runtime.common_skills.active(60));
        for now in (11..1491).step_by(10) {
            sample(&mut p, &mut keys, now, false, false)?;
        }
        assert!(p.runtime.common_skills.active(60));
        assert_eq!(critical_rate(&p.runtime, None), 1.);
        p.leave_room_objects(1500)?;
        assert!(p.runtime.common_skills.active(60));
        p.runtime.skill_input.entries[0] = Some(5);
        sample(&mut p, &mut keys, 1501, true, false)?;
        for now in (1511..2801).step_by(10) {
            sample(&mut p, &mut keys, now, false, false)?;
            if !p.objects.instances.is_empty() {
                break;
            }
        }
        let rate = |p: &PlayerCharacter| -> Result<f32> {
            Ok(
                crate::combat::damage::AttackerDamageProperties::from_attack_source(
                    &p.runtime,
                    Some(&p.objects.instances[0]),
                )?
                .critical_damage_multiplier,
            )
        };
        assert_eq!(
            rate(&p)?,
            (1. + f64::from(bonus) * f64::from(0.01_f32)) as f32
        );
        p.change_weapon(&a, &chr, 1)?;
        assert_eq!(rate(&p)?, 1.);
        p.change_weapon(&a, &chr, 0)?;
        assert!(rate(&p)? > 1.);
        for now in (2801..duration + 1801).step_by(20) {
            sample(&mut p, &mut keys, now, false, false)?;
        }
        assert!(!p.runtime.common_skills.active(60));
    }
    Ok(())
}

/// 5504B0 的同一个角色由旧世界迁入下一房。首次枪口之前退出，不能在新落点补发或残留附层。
#[test]
fn gunner_ranger_room_entry() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for id in [5, 11, 20, 47] {
            let mut p = player(&a, job, 0, &[[5, 3], [11, 1], [20, 1], [47, 1]])?;
            let mut input = BindingInputContext::default();
            p.runtime.skill_input.entries[0] = Some(id);
            let req = sample(&mut p, &mut input, 1, true, false)?.context("missing room shot")?;
            assert_eq!(req.arguments[1], id);
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
            let mut observer = player(&a, job, 0, &[[5, 3], [11, 1], [20, 1], [47, 1]])?;
            observer.runtime.controlling = false;
            observer.receive_state(&req)?;
            for v in [&mut p, &mut observer] {
                v.leave_room_objects(1)?;
                v.place_in_scene(19, 2, [450, 250])?;
                assert_eq!(v.runtime.action.state, CharacterState::Standing);
                assert!(v.runtime.pending_request().is_none());
                for now in (12..800).step_by(10) {
                    v.update(now, &Default::default(), None)?;
                    assert!(v.objects.instances.is_empty());
                }
                let first = v.effects.ranger_layers.unwrap();
                assert!(v.effects.animations[first..first + 7].iter().all(|fx| !fx.attached));
            }
        }
    }
    Ok(())
}

/// 漫游调用弹药和重火器的原消费者。第三项 42 在 launcher_cross 中共用双端受击召唤。
#[test]
fn gunner_ranger_stolen_skills() -> Result<()> {
    stolen_skills(2)
}

/// 女漫游也按实际快捷槽装填 2、回头一击消耗一发、再切 40 发射 22203。
#[test]
fn at_ranger_stolen_skills() -> Result<()> {
    stolen_skills(5)
}

/// 两职业共用输入及物件断言，角色装入各自的 SKL、CHR 和枪械。
fn stolen_skills(job: u8) -> Result<()> {
    let a = archive()?;
    for learned in [1, 2] {
        let mut p = player(
            &a,
            job,
            0,
            &[
                [2, learned],
                [40, learned],
                [5, 3],
                [20, 1],
            ],
        )?;
        let mut keys = BindingInputContext::default();
        for (slot, id) in [(0, 2), (1, 20), (2, 40)] {
            let entries = &mut p.runtime.skill_input.entries;
            let from = entries.iter().position(|v| *v == Some(id)).unwrap();
            entries.swap(0, from);
            let at = slot * 2000 + 1;
            let req =
                sample(&mut p, &mut keys, at, true, false)?.context("missing cross-job request")?;
            if id == 2 {
                assert_eq!(req.state, CharacterState::Casting);
            }
            if id == 40 {
                assert_eq!(req.state.job::<GunnerState>(), Some(GunnerState::SubWeapon));
            }
            let mut fired = false;
            for now in (at + 10..at + 2000).step_by(10) {
                sample(&mut p, &mut keys, now, false, false)?;
                fired |= p.objects.instances.iter().any(|o| match id {
                    20 => o.elemental_bullet(),
                    40 => o.definition.index == 22203,
                    _ => false,
                });
            }
            if id == 2 {
                assert!(p.runtime.common_skills.active(2));
            } else {
                assert!(fired,"{id}");
            }
        }
    }
    Ok(())
}

/// 11 的指令与其他三个转职偷学后的快捷键进入同一阶段。强制 24 在普通射击中同步开放两个技能。
#[test]
fn gunner_ranger_command_and_cancel() -> Result<()> {
    let a = archive()?;
    for growth in 1..=4 {
        let mut p = PlayerCharacter::load_job(&a, 2, [320., 300., 0.], 0, 0, 60, growth)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.install_skills(&a, &[[11, 1]])?;
        p.update(0, &Default::default(), None)?;
        p.apply_local_notifications()?;
        let mut keys = BindingInputContext::default();
        if growth == 1 {
            keys.primary
                .set_key(p.skill_environment.bindings.keys[&0].key, true);
            sample(&mut p, &mut keys, 10, false, false)?;
        } else {
            p.runtime.skill_input.entries[0] = Some(11);
        }
        let req = sample(&mut p, &mut keys, 20, growth != 1, growth == 1)?
            .context("missing fast shoot command")?;
        assert_eq!(req.arguments, [0, 11]);
    }
    for learned in [0, 1] {
        let mut p = player(&a, 2, 0, &[[11, 1], [5, 3], [20, 1], [24, learned]])?;
        let mut keys = BindingInputContext::default();
        p.runtime.skill_input.entries[0] = Some(11);
        sample(&mut p, &mut keys, 1, true, false)?;
        sample(&mut p, &mut keys, 11, false, false)?;
        for id in [5, 20] {
            assert_eq!(p.runtime.skills.skills[&id].enabled_for_state, learned > 0);
        }
        p.runtime.skill_input.entries[0] = Some(20);
        let req = sample(&mut p, &mut keys, 21, true, false)?;
        assert_eq!(req.is_some_and(|s| s.arguments == [1, 20]), learned > 0);
    }
    Ok(())
}
