//! 使用真实角色、枪械对象、快捷键和 05、15、1A 的收发入口逐帧验证枪神。
use super::*;
use crate::{
    character::input::LogicalKey, input::BindingInputContext, passive_object::ObjectDefinition,
};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 通过技能装载入口安装两个觉醒技能，并向同一背包提供脚本所需材料。
fn actor(a: &Archive, level: u8, remote: bool, right: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 2, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.runtime.controlling = !remote;
    p.objects.install_scene([0x111, 10000], remote, [].into());
    p.install_skills(a, &[[64, level], [66, level]])?;
    p.runtime.skill_input.entries[0] = Some(64);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 本机通过输入与通知触发状态。接收端只在收到 15 时创建一枚范围弹，技能键连按不重复结算。
#[test]
fn gunner_ranger_awakening_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (level, right, repeat) in [(1, true, false), (5, false, true)] {
        let (mut p, mut q) = (
            actor(&a, level, false, right)?,
            actor(&a, level, true, right)?,
        );
        let mut input = BindingInputContext::default();
        let mut states = Vec::new();
        let mut bullets = [0; 3];
        let mut rates = 0;
        let mut spent = 0;
        let mut height = 0;
        let mut powers = [0; 2];
        for now in (10..=30000).step_by(10) {
            let stage = p.gunner_actions.desperado.as_ref().unwrap().stage;
            let b = &mut p.skill_environment.bindings;
            let press = repeat && p.gunner_actions.desperado.as_ref().unwrap().can_repeat() && now % 50 == 0;
            input
                .primary
                .set_key(b.shortcuts[0], now == 10 || press && stage == Stage::Aerial);
            input.primary.set_key(
                b.keys[&(LogicalKey::Attack as i32)].key,
                press && stage != Stage::Aerial,
            );
            let held = b.sample(&mut input, &mut p.runtime, true);
            p.update(now, &held, None)?;
            q.update(now, &Default::default(), None)?;
            let mut messages = Vec::new();
            p.apply_notifications(Some(&mut messages))?;
            p.objects.publish_creations(0, &mut messages)?;
            height = height.max(p.runtime.position()[2]);
            for msg in messages {
                match msg.opcode {
                    CHANGE_SKILL_EFFECT if msg.body.get(4) == Some(&64) => {
                        let rate = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        // 第一组四发即带上本段按键，不允许延迟到第二组才累计。
                        if rates == 0 {
                            let frequency = f32::from_le_bytes(rate.data);
                            assert_eq!(frequency > 0., repeat);
                            assert_eq!(p.gunner_actions.desperado.as_ref().unwrap().timer.count(), 4);
                            eprintln!("first Desperado rate at {now}ms: {frequency}");
                        }
                        assert!(q.receive_desperado_speed(rate)?);
                        rates += 1;
                    }
                    SET_STATE => {
                        let v = SetStatePacket::decode_body(&msg.body)?;
                        let state = CharacterState::from_native(v.state.into());
                        states.push((v.state as i32, v.arguments.clone()));
                        q.receive_state(&StateRequest {
                            state,
                            arguments: v.arguments,
                            priority: 0,
                            sent: true,
                        })?;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let packet = PassiveObjectPacket::decode_body(&msg.body)?;
                        let id = packet.identity;
                        q.receive_passive(packet)?;
                        let n = match q.gunner_actions.desperado.as_ref().unwrap().stage {
                            Stage::Walk(n) => n,
                            Stage::Aerial => 2,
                            s => panic!("unexpected 15 in {s:?}"),
                        };
                        bullets[n] += 1;
                        let mut bonus = None;
                        for owner in [&p, &q] {
                            let o = owner
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.local_identity() == id)
                                .context("missing 15")?;
                            assert!(o.desperado && o.collision.is_none());
                            assert_eq!(o.piercing_power, Some(1000));
                            assert!(o.sudden_death.is_some());
                            assert_eq!(
                                o.animation_path().ends_with("/desperadoaerial.ani"),
                                n == 2
                            );
                            let damage = o.attack.as_ref().unwrap().damage_bonus;
                            if let Some(value) = bonus {
                                assert_eq!(damage, value);
                            }
                            bonus = Some(damage);
                            powers[usize::from(n == 2)] = damage;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(items) = p.skill_environment.inventory.take_request() {
                for row in items {
                    assert_eq!(row.id, 3037);
                    spent += row.amount;
                }
            }
            let (local, peer) = (p.gunner_actions.desperado.as_ref().unwrap(), q.gunner_actions.desperado.as_ref().unwrap());
            assert_eq!(local.stage, peer.stage);
            assert_eq!(local.speed, peer.speed);
            for owner in [&p, &q] {
                assert_eq!(
                    owner.runtime.skill_effects.check_attached_effect(2, 64),
                    local.stage != Stage::Idle
                );
                assert!(!owner.runtime.skill_effects.check_attached_effect(2, 15));
            }
            if local.stage == Stage::Idle && !states.is_empty() {
                break;
            }
            assert!(q.take_desperado_speed().is_none());
        }
        assert_eq!(
            states,
            vec![
                (33, vec![0]),
                (27, vec![64]),
                (33, vec![1]),
                (27, vec![64]),
                (33, vec![2]),
                (33, vec![3]),
                (33, vec![4]),
                (0, vec![])
            ]
        );
        let d = &p.runtime.skills.skills[&64];
        let ground = d.level_data(if repeat { 3 } else { 2 }, d.level, None);
        let air = d.level_data(if repeat { 7 } else { 6 }, d.level, None);
        assert_eq!(bullets, [ground, ground, air]);
        assert_eq!(rates, 2 * (ground / 4) + air / 4);
        assert_eq!(height, 200);
        assert_eq!(spent, 5);
        assert_eq!(p.runtime.position()[0], if right { 400 } else { 200 });
        assert_eq!(p.runtime.position()[2], 0);
        assert!(q.skill_environment.inventory.take_request().is_none());
        eprintln!(
            "64 Lv{level} right={right} bullets={bullets:?} power={powers:?} speed_packets={rates}"
        );
    }
    Ok(())
}

/// 用改变后的技能表逐列查快照、换装隔离、免疫、阈值、致死 ANI。只改测试角色的内存副本。
#[test]
fn gunner_ranger_awakening_columns() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = actor(&a, 1, false, true)?;
    let d = &mut p.runtime.skills.skills.get_mut(&66).unwrap().data;
    for (i, col) in d.level_info.iter_mut().enumerate() {
        col[0] = if i == 0 { 54321 } else { 100 + i as i32 };
    }
    p.objects.create(
        Arc::new(ObjectDefinition::load(&a, 22001)?),
        [300., 300., 80.],
        true,
        0,
    )?;
    let gun = p.gunner.as_ref().unwrap();
    let o = &mut p.objects.instances[0];
    for (skill, col) in [
        (None, 1),
        (Some(47), 2),
        (Some(6), 3),
        (Some(5), 5),
        (Some(9), 6),
        (Some(64), 7),
        (Some(72), 8),
    ] {
        install_sudden_death(
            o,
            &p.runtime,
            &mut p.skill_environment.modifier,
            skill,
            skill.is_none(),
            GunnerWeapon::Revolver,
            &gun.sudden_death,
        )?;
        let snapshot = o.sudden_death.take().unwrap();
        assert_eq!(snapshot.base_hp, 54321);
        assert_eq!(snapshot.probability, (100 + col) as f32 * 0.001);
        assert!(!snapshot.triggered(0, false, 1));
        assert!(!snapshot.triggered(1, true, 1));
        assert!(snapshot.triggered(1, false, 1));
        install_sudden_death(
            o,
            &p.runtime,
            &mut p.skill_environment.modifier,
            skill,
            true,
            GunnerWeapon::HandCannon,
            &gun.sudden_death,
        )?;
        assert!(o.sudden_death.is_none());
    }
    let skill = &mut p.runtime.skills.skills.get_mut(&64).unwrap().data;
    skill.static_data[0] = 200;
    skill.static_data[1] = 300;
    skill.static_data[5] = 678;
    skill.level_info[0][0] = 653;
    let attack = o.attack.as_mut().unwrap();
    attack.hit_integer = 41;
    attack.hit_scale = 1.25;
    let before = attack.damage_bonus;
    gun.install_shot(
        o,
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        0,
        Some(64),
        false,
    )?;
    let a = o.attack.as_ref().unwrap();
    assert_eq!(
        (a.hit_integer, a.hit_scale, a.human_damage_rate),
        (82, 3.75, 678.)
    );
    assert_eq!(
        a.damage_bonus,
        before + p.runtime.skills.skills[&64].attack_percent(0, None) - 100
    );
    p.runtime
        .skills
        .skills
        .get_mut(&66)
        .unwrap()
        .data
        .level_info[7][0] = 0;
    let contact = CollisionBox::from_bounds([1, 2, 3, 4, 5, 6]);
    let count = p.objects.effects.len();
    assert!(p.sudden_death_contact(Some(0), [2, 3], [200, 100, 0], 1, false, 42, contact)?);
    assert_eq!(p.objects.effects.len(), count + 1);
    assert!(!p.sudden_death_contact(Some(0), [2, 3], [200, 100, 0], 1, true, 42, contact)?);
    Ok(())
}

/// 非法阶段、手炮、被击、死亡和换房不重复登记发射，恢复原角色受击框和附层。
#[test]
fn gunner_ranger_awakening_interruption() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let request = |state, args| StateRequest {
        state: CharacterState::for_job(state),
        arguments: vec![args],
        priority: 0,
        sent: true,
    };
    for room in [false, true] {
        let mut p = actor(&a, 1, false, false)?;
        assert!(
            p.receive_state(&request(GunnerState::Desperado, 3))
                .is_err()
        );
        p.receive_state(&request(GunnerState::Desperado, 0))?;
        p.runtime.pause_for_hit(120)?;
        assert!(!p.runtime.hit_pause_enabled && p.runtime.hit_pause.is_none());
        p.receive_state(&request(GunnerState::WalkShoot, 64))?;
        assert!(p.runtime.hit_pause_enabled);
        p.update(10, &Default::default(), None)?;
        p.gunner_actions.desperado
            .as_mut()
            .unwrap()
            .victims
            .record([2, 3], [50, 50, 20], 100);
        if room {
            p.leave_room_objects(10)?;
        } else {
            p.receive_state(&StateRequest {
                state: CharacterState::Damage,
                arguments: vec![4, 2, 0, 0, 0],
                priority: 0,
                sent: true,
            })?;
        }
        let s = p.gunner_actions.desperado.as_ref().unwrap();
        assert_eq!(s.stage, Stage::Idle);
        assert!(!p.runtime.skill_effects.check_attached_effect(2, 64) && !p.runtime.skill_effects.check_attached_effect(2, 15));
        assert!(s.victims.is_empty() && s.pending.is_none());
        assert!(
            !p.effects.animations[s.first..s.first + 4]
                .iter()
                .any(|a| a.attached)
        );
        assert!(!p.receive_desperado_speed(SkillEffectPacket {
            identity: [0x111, 10000],
            skill: 64,
            data: 1f32.to_le_bytes()
        })?);
    }
    let mut p = actor(&a, 1, false, true)?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 2)?;
    p.change_weapon(&a, &chr, 3)?;
    assert!(
        p.receive_state(&request(GunnerState::Desperado, 0))
            .is_err()
    );
    Ok(())
}

/// 98B55D 先查适用转职，再查第二转职。模式四覆盖攻击表并继承地下城静态列，沿实际 ATK 安装验证。
#[test]
fn gunner_ranger_awakening_learning_and_pvp() -> Result<()> {
    use crate::skill::learning::{load_for_mode, teacher_limit};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, cap) in [(64, 20), (66, 10)] {
        let data = load_for_mode(&a, 2, id, 0)?;
        assert_eq!(teacher_limit(&data, 1), None);
        assert_eq!(teacher_limit(&data, 0x11), Some(cap));
        assert_eq!(teacher_limit(&data, 0x12), Some(0));
        let duel = load_for_mode(&a, 2, id, 4)?;
        assert_eq!(duel.static_data, data.static_data);
        if id == 66 {
            assert_eq!(duel.level_info, data.level_info);
        } else {
            let mut bonuses = Vec::new();
            for table in [data, duel] {
                let mut p = actor(&a, 1, false, true)?;
                p.runtime.skills.skills.get_mut(&64).unwrap().data = table;
                p.objects.create(
                    Arc::new(ObjectDefinition::load(&a, 22001)?),
                    [300., 300., 80.],
                    true,
                    0,
                )?;
                let gun = p.gunner.as_ref().unwrap();
                let o = &mut p.objects.instances[0];
                let before = o.attack.as_ref().unwrap().damage_bonus;
                gun.install_shot(
                    o,
                    &mut p.runtime,
                    &mut p.skill_environment.modifier,
                    0,
                    Some(64),
                    false,
                )?;
                bonuses.push(o.attack.as_ref().unwrap().damage_bonus - before + 100);
            }
            assert_eq!(bonuses, [70, 16]);
        }
    }
    Ok(())
}

/// 用两组临时 SKL 改写静态列 6/7。核对第三段以前的浮空、本体部分暂停、走射霸体、收招保护和撤销。
#[test]
fn gunner_ranger_awakening_finish_and_defense() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (height, duration) in [(231, 317), (333, 759)] {
        let mut p = actor(&a, 1, true, true)?;
        let d = &mut p.runtime.skills.skills.get_mut(&64).unwrap().data;
        d.static_data[6] = height;
        d.static_data[7] = duration;
        for part in [0, 64, 1, 64, 2, 3, 4, 5] {
            let state = if part == 64 {
                GunnerState::WalkShoot
            } else {
                GunnerState::Desperado
            };
            p.receive_state(&StateRequest {
                state: CharacterState::for_job(state),
                arguments: vec![part],
                priority: 0,
                sent: true,
            })?;
            let skill = p.gunner_actions.desperado.as_ref().unwrap();
            assert_eq!(
                skill.crash_lift(&p.runtime, &mut p.skill_environment.modifier, 20),
                (part <= 2).then_some(height - 20)
            );
            assert_eq!(
                skill.crash_lift(&p.runtime, &mut p.skill_environment.modifier, height),
                (part <= 2).then_some(30)
            );
            assert_eq!(p.runtime.hit_pause_enabled, part == 64);
            if part == 64 {
                p.update(p.runtime.resources.now_ms + 10, &Default::default(), None)?;
                assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
            }
            if part == 4 {
                skill_record(&mut p);
            }
        }
        let origin = p.runtime.resources.now_ms;
        let age = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(4);
        p.update(origin + age, &Default::default(), None)?;
        assert!(p.gunner_actions.desperado.as_ref().unwrap().victims.is_empty());
        assert_eq!(
            p.objects
                .effects
                .iter()
                .filter(|e| e.path.ends_with("/burst.ani"))
                .count(),
            1
        );
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(p.runtime.hit_pause_enabled);
        assert!(!p.runtime.damage_box_enabled);
        p.update(origin + age + duration - 1, &Default::default(), None)?;
        assert!(!p.runtime.damage_box_enabled);
        p.update(origin + age + duration, &Default::default(), None)?;
        assert!(p.runtime.damage_box_enabled);
    }
    Ok(())
}

/// 703B47…703C21 原指令样本。改写读入的 SD，覆盖非零幅度、奇数范围和时间边界。
#[test]
fn gunner_ranger_awakening_offset() {
    let cast = Targets::new([40, 12]);
    assert_eq!(cast.offset(0), [2, 0]);
    assert_eq!(cast.offset(40), [4, 2]);
    assert_eq!(cast.offset(105), [2, 5]);
    let cast = Targets::new([23, 31]);
    assert_eq!(cast.offset(21), [5, 0]);
    assert_eq!(cast.offset(23), [12, 6]);
    assert_eq!(cast.offset(105), [-2, 2]);
    assert_eq!(cast.offset(800), [10, -7]);
}

/// 709B20 的同一目标重复登记不得生成两个爆裂特效。
fn skill_record(p: &mut PlayerCharacter) {
    let targets = &p.gunner_actions.desperado.as_ref().unwrap().victims;
    for _ in 0..2 {
        targets.record([0x211, 4], [200, 240, 0], 100);
    }
}

/// 70A584 只让目标控制席申请一次浮空动作。使用真实 13 和 DesperadoCrash.atk，普通反应列为 none。
#[test]
fn gunner_ranger_awakening_crash_character() -> Result<()> {
    use crate::combat::{character_hit::receive_initial_character_hit, damage::DamageRules};
    use dnf_protocol::peer::HitPacket;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = DamageRules::load(&a)?;
    for remote in [false, true] {
        let (mut p, mut t) = (actor(&a, 1, !remote, true)?, actor(&a, 1, remote, false)?);
        t.runtime.network_identity = Some([0x111, 10001]);
        p.runtime
            .skills
            .skills
            .get_mut(&64)
            .unwrap()
            .data
            .static_data[6] = 211;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(GunnerState::Desperado),
            arguments: vec![0],
            priority: 0,
            sent: true,
        })?;
        let mut hit = HitPacket {
            attacker: p.runtime.network_identity.unwrap(),
            target: t.runtime.network_identity.unwrap(),
            contact_x_bits: 300f32.to_bits(),
            contact_remaining: [300, 50, 20, 0, 10],
            stuck: true,
            random_seed: 123,
        };
        assert!(receive_initial_character_hit(&hit, &mut p, &mut t, &rules)?.received);
        assert!(t.runtime.pending_request().is_none());
        hit.stuck = false;
        let report = receive_initial_character_hit(&hit, &mut p, &mut t, &rules)?;
        assert!(report.received);
        if remote {
            assert!(t.runtime.pending_request().is_none());
        } else {
            let request = t
                .runtime
                .pending_request()
                .context("missing Desperado lift")?;
            assert_eq!(request.state, CharacterState::Damage);
            assert_eq!(request.arguments, [4, 0, 0, 0, 211]);
        }
        assert!(p.runtime.hit_pause.is_none());
    }
    Ok(())
}
