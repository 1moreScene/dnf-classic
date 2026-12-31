//! 银弹的施放与命中，空射与滑铲的动作附层。
use super::*;
use crate::{character::StateRequest, input::BindingInputContext};
#[path = "tests/arrow_test.rs"]
mod arrow;
#[path = "tests/spitfire_test.rs"]
mod spitfire;
#[path = "tests/at_spitfire_test.rs"]
mod at_spitfire;

/// 读取真实角色、技能槽和施放环境。
fn player(a: &Archive) -> Result<PlayerCharacter> {
    player_for(a, 2)
}

/// 从各自的职业表安装三项增益，双方按各自角色恢复通知。
fn player_for(a: &Archive, job: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.install_skills(a, &[[30, 1], [33, 1], [37, 1]])?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 女枪手装填第一级银弹。核对手动中断、换房剩余发数和两种增益的实际附层。
#[test]
fn at_gunner_ammo_casts_and_room() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 0, 0, 60, 0)?;
    p.install_skills(&a, &[[SILVER as u8, 1], [AIR as u8, 1], [SLIDE as u8, 1]])?;
    p.update(0, &Default::default(), None)?;
    let args = arguments(
        &p.runtime.skills.skills[&SILVER],
        &mut p.skill_environment,
        false,
    );
    enter(&mut p, CharacterState::Casting, &args)?;
    assert!(p.casting_bullets());
    enter(&mut p, CharacterState::Standing, &[])?;
    assert!(!p.runtime.common_skills.active(SILVER));
    let [jump, slide] = p.effects.gunner_layers.context("gunner layers missing")?;
    assert!(
        p.effects.animations[jump]
            .path
            .ends_with("/stayonjumpshootat.ani")
    );
    assert_eq!(p.effects.animations[slide].offset, [-7, -5]);
    // 用新角色清除中断后重新计算的冷却，不调整技能时钟。
    let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 0, 0, 60, 0)?;
    p.install_skills(&a, &[[30, 1], [33, 1], [37, 1]])?;
    p.update(0, &Default::default(), None)?;
    for (i, id) in [SILVER, AIR, SLIDE].into_iter().enumerate() {
        p.runtime.skill_input.entries[0] = Some(id);
        let start = i as i32 * 1500 + 1;
        frame(&mut p, start, true)?;
        assert!(!p.runtime.common_skills.active(id));
        for t in (start + 10..=start + 1490).step_by(10) {
            frame(&mut p, t, false)?;
        }
        assert!(p.runtime.common_skills.active(id));
    }
    assert_eq!(
        p.runtime.common_skills.consume(SILVER, 4500),
        Some([-64, 9])
    );
    p.leave_room_objects(4500)?;
    assert!(p.runtime.common_skills.active(AIR) && p.runtime.common_skills.active(SLIDE));
    for n in 1..21 {
        assert_eq!(
            p.runtime.common_skills.consume(SILVER, 4500 + n),
            Some([-64, 9])
        );
    }
    assert_eq!(p.runtime.common_skills.consume(SILVER, 4521), None);
    assert_eq!(variation(&p.runtime), 4);
    Ok(())
}

/// 公共快捷按键走实际角色消息循环。
fn frame(p: &mut PlayerCharacter, t: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    keys.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 受控角色和观察端共用动作入口。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 三个增益依次施放，等待状态完成并验证换房未清空附加。
#[test]
fn gunner_ammo_casts_and_room() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    for (i, id) in [SILVER, AIR, SLIDE].into_iter().enumerate() {
        let start = i as i32 * 1500 + 1;
        p.runtime.skill_input.entries[0] = Some(id);
        let mp = p.usage.mp.value;
        frame(&mut p, start, true)?;
        assert!(p.usage.mp.value < mp, "{id}");
        assert_eq!(
            p.runtime.action.state,
            if id == SILVER {
                CharacterState::Casting
            } else {
                CharacterState::Buff
            }
        );
        assert!(!p.runtime.common_skills.active(id));
        for t in (start + 10..=start + 1490).step_by(10) {
            frame(&mut p, t, false)?;
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.runtime.common_skills.active(id));
    }
    assert_eq!(p.runtime.common_skills.parameters(SILVER), Some([-64, 9]));
    p.leave_room_objects(4500)?;
    for id in [SILVER, AIR, SLIDE] {
        assert!(p.runtime.common_skills.active(id));
    }
    Ok(())
}

/// 82 开启时先走目标选择，目标以施放者的技能和扩充弹匣计数，重装替换当前余量。
#[test]
fn gunner_ammo_party_and_interrupt() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    let mut other = player(&a)?;
    other.runtime.network_identity = Some([0x111, 10001]);
    p.install_skills(&a, &[[30, 1], [49, 1], [82, 1]])?;
    p.runtime.set_party_targets([
        ([0x111, 10000], p.runtime.position()),
        ([0x111, 10001], [340, 300, 0]),
    ]);
    let args = arguments(
        &p.runtime.skills.skills[&SILVER],
        &mut p.skill_environment,
        true,
    );
    assert_eq!(args, [0, 0, 30, 300, 0, 1, 4, 4, 1000, 1000, 450]);
    enter(&mut p, CharacterState::Casting, &args)?;
    enter(&mut p, CharacterState::Standing, &[])?;
    assert!(!p.runtime.common_skills.active(SILVER));
    enter(&mut p, CharacterState::Casting, &args)?;
    enter(&mut p, CharacterState::Casting, &[2])?;
    assert_eq!(
        p.runtime
            .personal_cast()
            .context("missing recipient")?
            .range,
        450
    );
    enter(&mut p, CharacterState::Casting, &[1, 10001])?;
    assert!(!p.runtime.common_skills.active(SILVER));
    let gift = p.runtime.take_party_effect().context("missing gift")?;
    assert!(other.runtime.apply_party_effect(gift, 0));
    assert!(!other.runtime.common_skills.has_dispellable());
    other.runtime.common_skills.disenchant();
    assert!(other.runtime.common_skills.active(SILVER));
    for t in 0..22 {
        assert_eq!(
            other.runtime.common_skills.consume(SILVER, t),
            Some([-64, 9])
        );
    }
    assert_eq!(other.runtime.common_skills.consume(SILVER, 22), None);
    assert_eq!(variation(&other.runtime), 4);
    frame(&mut other, 1222, false)?;
    assert!(!other.runtime.common_skills.active(SILVER));
    Ok(())
}

/// 目标不存在或重复进入选人时保留原方向、距离和席位，随后仍可交付给同一队员。
#[test]
fn casting_ammo_rejected_target_keeps_selection() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    p.install_skills(&a, &[[SILVER as u8, 1], [82, 1]])?;
    let recipient = [0x111, 10001];
    p.runtime.set_party_targets([
        (p.runtime.network_identity.unwrap(), p.runtime.position()),
        (recipient, [340, 300, 0]),
    ]);
    let args = arguments(
        &p.runtime.skills.skills[&SILVER],
        &mut p.skill_environment,
        true,
    );
    enter(&mut p, CharacterState::Casting, &args)?;
    enter(&mut p, CharacterState::Casting, &[2])?;
    let initial = p.runtime.personal_cast().context("missing selector")?;
    for invalid in [&[1, 10002][..], &[2]] {
        assert!(enter(&mut p, CharacterState::Casting, invalid).is_err());
        let saved = p.runtime.personal_cast().context("lost selector")?;
        assert_eq!(saved.targets, initial.targets);
        assert_eq!(saved.range, initial.range);
        assert!(p.runtime.take_party_effect().is_none());
    }
    enter(&mut p, CharacterState::Casting, &[1, recipient[1].into()])?;
    assert_eq!(p.runtime.take_party_effect().context("lost gift")?.target, recipient);
    Ok(())
}

/// 手炮也附加光属性，其他四类各自有独立的子弹附层和跟随发射点。未消费的余量跨动作保留。
#[test]
fn gunner_ammo_trails_and_weapon_columns() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    let ammo = BulletBuff::read(&p.runtime, &mut p.skill_environment);
    ammo.apply(&mut p.runtime, 0)?;
    p.particles.quality = 2;
    enter(&mut p, CharacterState::Buff, &[AIR])?;
    for t in (10..=800).step_by(10) {
        frame(&mut p, t, false)?;
    }
    assert_eq!(p.runtime.common_skills.parameters(AIR), Some([5, 0]));
    let template = Arc::new(ObjectDefinition::load(&a, 22001)?);
    for (kind, extra) in [
        (GunnerWeapon::Revolver, 4),
        (GunnerWeapon::AutomaticPistol, 6),
        (GunnerWeapon::Rifle, 3),
        (GunnerWeapon::HandCannon, 2),
        (GunnerWeapon::Bowgun, 7),
    ] {
        let res = AmmoResources::load(&a, kind)?;
        assert_eq!(
            jump_limit(&p.runtime, kind, 9, &mut p.skill_environment.modifier),
            9 + extra
        );
        for mode in 0..3 {
            p.objects
                .create(template.clone(), [350., 300., 100.], true, 800)?;
            let o = p.objects.instances.last_mut().unwrap();
            o.attack.as_mut().unwrap().elemental_properties.insert(4);
            res.install(o, &mut p.runtime, None, mode, &mut p.skill_environment.modifier)?;
            let attack = o.attack.as_ref().unwrap();
            assert!(
                attack.elemental_properties.contains(&3)
                    && !attack.elemental_properties.contains(&4)
            );
            assert_eq!(attack.damage_bonus, if mode == 2 { 5 } else { 0 });
            assert!(o.silver_bullet());
            if kind == GunnerWeapon::HandCannon {
                assert!(o.motion_emitters.is_empty());
                continue;
            }
            assert!(
                o.attached
                    .iter()
                    .any(|layer| layer.path.contains("/silver"))
            );
            o.gunner_bullet = true;
            o.motion.position[0] += 30.;
            p.particles.advance_motion_emitters(o, 850)?;
            assert_eq!(o.motion_emitters[0].point, o.position());
        }
    }
    assert!(!p.particles.particles.is_empty());
    assert_eq!(variation(&p.runtime), 3);
    for o in &mut p.objects.instances {
        o.destroy()?;
    }
    p.objects.advance(860, p.runtime.position(), true)?;
    p.particles.advance(&a, &mut p.objects, 1500)?;
    assert!(p.particles.particles.is_empty());
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 装备实际 EQU 后在同一对角色上连续换装。每种方向从原 PTL 发射，再按 15 还原独立子弹。
#[test]
fn gunner_ammo_five_equipped_weapons() -> Result<()> {
    equipped_weapons(2)
}

/// 女枪手同样要覆盖换装期间旧弹未退场、两种手弩参数切换及观察席的枪口。
#[test]
fn at_gunner_ammo_five_equipped_weapons() -> Result<()> {
    equipped_weapons(5)
}

/// 对应职业加载角色、实装武器及技能，逐发比对控制端与接收端。
fn equipped_weapons(job: u8) -> Result<()> {
    use crate::character::{attributes::CharacterAttributes, equipment::EquipmentRules};
    use dnf_protocol::{
        peer::{PassiveObjectPacket, DestroyObjectPacket, DESTROY_OBJECT},
        player::EquippedItem,
    };
    use dnf_pvf::{character::Document, equipment::Catalog};

    let a = crate::test_archive()?;
    let (_, chr) = Document::for_job(&a, job)?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let (mut p, mut peer) = (player_for(&a, job)?, player_for(&a, job)?);
    for (actor, remote) in [(&mut p, false), (&mut peer, true)] {
        actor
            .objects
            .install_scene([0x111, 10000], remote, Arc::from([]));
        for (i, id) in [AIR, SLIDE].into_iter().enumerate() {
            enter(actor, CharacterState::Buff, &[id])?;
            for t in (10..=800).step_by(10) {
                frame(actor, t + i as i32 * 800, false)?;
            }
        }
        actor.runtime.controlling = !remote;
        let args = arguments(
            &actor.runtime.skills.skills[&SILVER],
            &mut actor.skill_environment,
            false,
        );
        enter(actor, CharacterState::Casting, &args)?;
        enter(actor, CharacterState::Casting, &[1])?;
        enter(actor, CharacterState::Standing, &[])?;
    }
    let mut now = 1600;
    for (kind, id, shots, jump, extra, power, suffix) in [
        (0, 31090, 5, 4, 4, 25, "pistol"),
        (1, 31337, 8, 6, 6, 25, "pistol"),
        (2, 31951, 4, 2, 3, 50, "musket"),
        (3, 32257, 1, 1, 2, 1000, "handcannon"),
        (4, 31709, 8, 9, 7, 15, "bowgun"),
        (4, 31708, 7, 7, 7, 65, "bowgun"),
    ] {
        let file = &catalog.get(id)?.path;
        let worn = [EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: id,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        }];
        for actor in [&mut p, &mut peer] {
            let mut bonuses = rules.collect(&a, &catalog, job, &worn)?;
            bonuses.install_modifiers(&mut actor.skill_environment.modifier);
            actor.install_skills_with_equipment(
                &a,
                &[[30, 1], [33, 1], [37, 1]],
                &bonuses.common.skills,
            )?;
            bonuses.refresh_mastery(actor)?;
            actor.runtime.attributes = CharacterAttributes::from_level(&chr, 60, 1)?;
            bonuses.apply(&mut actor.runtime.attributes)?;
            actor.change_weapon(&a, &chr, bonuses.weapon_index()?)?;
            EquipmentRules::install_worn_weapon_data(&catalog, &worn, actor)?;
            bonuses.install_motion_layers(&a, &catalog, &mut actor.runtime.resources)?;
            bonuses.install_attacks(&mut actor.runtime.resources);
            actor.refresh_attributes()?;
            if id == 31708 {
                assert_eq!(
                    actor.objects.instances.last().unwrap().piercing_power,
                    Some(15)
                );
            }
            assert_eq!(actor.getWeaponSubType(), kind);
            let v = actor.gun_parameters().unwrap();
            assert_eq!([v[0], v[1], v[8]], [shots, jump, power], "{file}");
            enter(actor, CharacterState::Running, &[])?;
            enter(actor, CharacterState::DashAttack, &[])?;
            assert_eq!(actor.runtime.resources.motions.attack.lift_up, 350);
            enter(actor, CharacterState::Standing, &[])?;
        }
        for (mode, direction) in ["up", "down", "jump"].into_iter().enumerate() {
            let (state, args) = if mode == 2 {
                (CharacterState::JumpAttack, vec![])
            } else {
                (CharacterState::NormalAttack, vec![0, mode as i32])
            };
            for actor in [&mut p, &mut peer] {
                actor.runtime.physics.axes[2].position = if mode == 2 { 160. } else { 0. };
                enter(actor, state, &args)?;
                enter(actor, state, &args)?;
                if mode == 2 {
                    assert_eq!(
                        actor.runtime.action.jump_attack_limit,
                        jump + extra,
                        "{file}"
                    );
                }
            }
            now += 180;
            frame(&mut p, now, false)?;
            frame(&mut peer, now, false)?;
            let flash = format!("/{direction}{suffix}.ani");
            assert!(
                p.effects
                    .following
                    .iter()
                    .any(|f| f.variation == [0, 3] && f.path.ends_with(&flash)),
                "{file} {direction}"
            );
            let muzzle = |actor: &PlayerCharacter| {
                actor
                    .effects
                    .following
                    .iter()
                    .rev()
                    .find(|v| v.path.ends_with(&flash))
                    .map(|v| (v.variation, v.offset))
            };
            assert_eq!(muzzle(&p), muzzle(&peer), "{file} {direction}");
            let mut out = Vec::new();
            p.objects.publish_creations(0, &mut out)?;
            assert_eq!(out.len(), 1);
            let packet = PassiveObjectPacket::decode_body(&out[0].body)?;
            assert_eq!(
                packet.index,
                22001 + 3 * kind as u16 + mode as u16,
                "{file}"
            );
            assert_eq!(packet.motion.straight_x, kind != 3, "{file}");
            assert_eq!(
                packet.motion.life,
                [500, 400, 550, [300, 300, 350][mode], 450][kind as usize]
            );
            let before = peer.objects.instances.len();
            peer.receive_passive(packet)?;
            assert_eq!(peer.objects.instances.len(), before + 1);
            for actor in [&mut p, &mut peer] {
                let o = actor.objects.instances.last().unwrap();
                assert_eq!(o.piercing_power, Some(power), "{file}");
                assert!(o.silver_bullet());
                assert!(o.attack.as_ref().unwrap().elemental_properties.contains(&3));
                assert_eq!(o.motion_emitters.len(), usize::from(kind != 3));
                let silver = format!("/silver{suffix}.ani");
                assert_eq!(
                    o.attached.iter().any(|layer| layer.path.ends_with(&silver)),
                    kind != 3
                );
                actor.runtime.physics.axes[2].position = 0.;
                enter(actor, CharacterState::Standing, &[])?;
            }
            let [first, second] = [&p, &peer].map(|a| {
                a.objects
                    .instances
                    .last()
                    .unwrap()
                    .attack
                    .as_ref()
                    .unwrap()
                    .damage_bonus
            });
            assert_eq!(first, second);
        }
    }
    for actor in [&mut p, &mut peer] {
        assert_eq!(
            actor.objects.instances.last().unwrap().piercing_power,
            Some(65)
        );
        EquipmentRules::install_worn_weapon_data(&catalog, &[], actor)?;
        assert_eq!(actor.gun_parameters().unwrap()[8], 15);
        frame(actor, now + 600, false)?;
    }
    // 观察席跨过各把武器的寿命后停止碰撞。只有发射席发出的 17h 可以注销相应身份。
    assert!(p.objects.instances.is_empty());
    assert_eq!(peer.objects.instances.len(), 18);
    assert!(peer.objects.instances.iter().all(|o| o.attack_boxes().is_empty()));
    let mut removals = vec![];
    p.objects.publish_removals(&mut removals)?;
    assert_eq!(removals.len(), 18);
    for msg in removals {
        assert_eq!(msg.opcode, DESTROY_OBJECT);
        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
        assert!(peer.objects.receive_registered_removal(id)?);
        assert!(!peer.objects.receive_registered_removal(id)?);
    }
    frame(&mut peer, now + 601, false)?;
    assert!(peer.objects.instances.is_empty());
    Ok(())
}

/// 末发仍会留下银色弩箭，伤害列由扣数后的附加查询决定。先改变动作再回收仍保留弩箭方向。
#[test]
fn gunner_ammo_last_silver_arrow() -> Result<()> {
    use crate::collision::CollisionBox;
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    let res = AmmoResources::load(&a, GunnerWeapon::Bowgun)?;
    BulletBuff::Loaded {
        skill: SILVER,
        data: [0; 3],
        count: 1,
        bonus: [-64, 9],
    }
    .apply(&mut p.runtime, 0)?;
    let target = [0x111, 123];
    p.objects.create(
        Arc::new(ObjectDefinition::load(&a, 22001)?),
        [350., 300., 100.],
        false,
        0,
    )?;
    let o = &mut p.objects.instances[0];
    o.gunner_bullet = true;
    o.gunner_rotation = Some(0.5);
    res.install(o, &mut p.runtime, None, 0, &mut p.skill_environment.modifier)?;
    assert_eq!(variation(&p.runtime), 4);
    let contact = CollisionBox::from_bounds([350, 300, 100, 10, 10, 10]);
    o.bullet_contact(target, [360, 300, 10], contact, Some(&[7]), 0, || 0)?;
    o.destroy()?;
    let i = p
        .objects
        .shoot_bullet_impact(0, target, 0, &mut vec![])?
        .unwrap();
    let child = &mut p.objects.instances[i];
    assert_eq!(child.attack.as_ref().unwrap().damage_bonus, 0);
    child.finish_native_contact_attempt()?;
    p.objects.advance(1, p.runtime.position(), true)?;
    let arrow = p
        .objects
        .effects
        .iter()
        .find(|e| e.path.ends_with("/silverbowgun.ani"))
        .context("missing silver arrow")?;
    assert_eq!(arrow.follow_target, Some(target));
    assert_eq!(arrow.animation.rotation, 0.5);
    p.objects.advance(5000, p.runtime.position(), true)?;
    assert!(p.objects.effects.is_empty());
    Ok(())
}

/// 两段跳射和滑铲只在实际发射准备、滑出时显示，改变动作必须撤掉旧附层。
#[test]
fn gunner_ammo_air_and_slide_motion() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    let [jump, slide] = p.effects.gunner_layers.unwrap();
    for (i, id) in [AIR, SLIDE].into_iter().enumerate() {
        enter(&mut p, CharacterState::Buff, &[id])?;
        for t in (10..=800).step_by(10) {
            frame(&mut p, t + i as i32 * 800, false)?;
        }
    }
    p.runtime.physics.axes[2].position = 160.;
    p.runtime.physics.set_velocity(2, 120.)?;
    enter(&mut p, CharacterState::JumpAttack, &[])?;
    assert_eq!(p.runtime.physics.axes[2].velocity, 0.);
    assert_eq!(
        p.runtime.action.jump_attack_limit,
        p.gun_parameters().unwrap()[1] + 4
    );
    assert!(!p.effects.animations[jump].attached);
    enter(&mut p, CharacterState::JumpAttack, &[])?;
    assert!(p.effects.animations[jump].attached);
    p.runtime.physics.axes[2].position = 0.;
    enter(&mut p, CharacterState::Standing, &[])?;
    assert!(!p.effects.animations[jump].attached);
    enter(&mut p, CharacterState::Running, &[])?;
    enter(&mut p, CharacterState::DashAttack, &[])?;
    assert_eq!(p.runtime.resources.motions.attack.lift_up, 350);
    assert!(!p.effects.animations[slide].attached);
    frame(&mut p, 1749, false)?;
    assert!(!p.effects.animations[slide].attached);
    frame(&mut p, 1750, false)?;
    assert!(p.effects.animations[slide].attached);
    enter(&mut p, CharacterState::Standing, &[])?;
    assert!(!p.effects.animations[slide].attached);
    frame(&mut p, 7000, false)?;
    assert!(!p.runtime.common_skills.active(SLIDE));
    assert!(p.runtime.common_skills.active(AIR));
    Ok(())
}

/// 对等端拒绝倒序、错误倍率、错误控制域和重复接收。接触、对象、销毁通知各一次。
#[test]
fn gunner_ammo_temporary_contact() -> Result<()> {
    use crate::{action::Key, collision::CollisionBox};
    use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
    let a = crate::test_archive()?;
    let mut p = player(&a)?;
    let mut peer = player(&a)?;
    let net = passive_network(1);
    let res = AmmoResources::load(&a, GunnerWeapon::Revolver)?;
    let target = [0x111, 123];
    let contact = CollisionBox::from_bounds([100, 200, 80, 20, 10, 4]);
    for (actor, remote) in [(&mut p, false), (&mut peer, true)] {
        actor
            .objects
            .install_scene([0x111, 10000], remote, Arc::from([]));
        actor.objects.create_stationary(
            Arc::new(ObjectDefinition::load(&a, 22001)?),
            [350, 300, 100],
            true,
            0,
            0,
            (net, Some(55)),
        )?;
        BulletBuff::read(&actor.runtime, &mut actor.skill_environment)
            .apply(&mut actor.runtime, 0)?;
        let o = &mut actor.objects.instances[0];
        res.install(o, &mut actor.runtime, None, 0, &mut actor.skill_environment.modifier)?;
        if !remote {
            let mut rng = [0, 59].into_iter();
            o.bullet_contact(target, [100, 202, 0], contact, Some(&[7, 8]), 1, || {
                rng.next().unwrap()
            })?;
        }
    }
    let mut out = Vec::new();
    let n = p
        .objects
        .shoot_bullet_impact(0, target, 1, &mut out)?
        .unwrap();
    let o = &mut p.objects.instances[n];
    assert_eq!(o.definition.index, 42006);
    let atk = o.attack.as_ref().context("missing magic attack")?;
    assert_eq!(atk.damage_bonus, -55);
    assert!(atk.weapon_damage_apply);
    assert!(atk.elemental_properties.contains(&3));
    assert_eq!(atk.damage_reaction, 0);
    assert!(
        o.take_native_contact_for(Key::Monster([0x111, 1]))
            .is_none()
    );
    let (point, flags) = o.take_native_contact_for(Key::Monster(target)).unwrap();
    assert_eq!(flags, [1, 1]);
    assert_eq!(point.origin, [139., 203., 52.]);
    assert!(o.take_native_contact_for(Key::Monster(target)).is_none());
    o.finish_native_contact_attempt()?;
    assert!(o.dead);
    assert_eq!(out.len(), 1);
    let mut packet = StationaryObjectPacket::<21>::decode_body(&out[0].body)?;
    assert_eq!(packet.owner, Some([0x111, 10000]));
    assert_eq!(packet.identity[0], net);
    assert_eq!(o.candidate().master, Some(Key::Character([0x111, 10000])));
    assert_eq!(peer.objects.receive_bullet_contact(&packet, net, 1)?, Some(false));
    // 观察席的受体已经移到 209，控制席在受体 Y=202 时发出 15。
    peer.objects.instances[0].bullet_contact(
        target,
        [100, 209, 0],
        contact,
        Some(&[7]),
        1,
        || 36,
    )?;
    let mut wrong = packet.clone();
    wrong.owner = Some([net, 55]);
    assert_eq!(peer.objects.receive_bullet_contact(&wrong, net, 1)?, Some(false));
    let mut wrong = packet.clone();
    wrong.position[1] += 1;
    assert_eq!(peer.objects.receive_bullet_contact(&wrong, net, 1)?, Some(false));
    for (axis, offset) in [(0, 1), (2, -1)] {
        let mut wrong = packet.clone();
        wrong.position[axis] += offset;
        let start = 4 + 2 * axis;
        wrong.data[start..start + 2].copy_from_slice(&wrong.position[axis].to_le_bytes());
        assert_eq!(peer.objects.receive_bullet_contact(&wrong, net, 1)?, Some(false));
    }
    packet.data[19] ^= 1;
    assert_eq!(peer.objects.receive_bullet_contact(&packet, net, 1)?, Some(false));
    packet.data[19] ^= 1;
    assert_eq!(
        peer.objects
            .receive_bullet_contact(&packet, passive_network(2), 1)?,
        Some(false)
    );
    assert_eq!(peer.objects.receive_bullet_contact(&packet, net, 1)?, Some(true));
    assert_eq!(
        peer.objects.instances[1]
            .attack
            .as_ref()
            .unwrap()
            .damage_bonus,
        -55
    );
    assert_eq!(peer.objects.receive_bullet_contact(&packet, net, 1)?, Some(false));
    out.clear();
    p.objects.publish_removals(&mut out)?;
    assert_eq!(out.len(), 1);
    assert!(p.objects.take_messages().is_empty());
    peer.objects.receive_destroy(packet.identity)?;
    peer.objects.advance(2, peer.runtime.position(), true)?;
    assert_eq!(peer.objects.instances.len(), 1);
    Ok(())
}

/// 719E01 与 728A35 的挂接参数相反。查实际施放、驱散、余量和公共 HUD，男女职业各走自己的表。
#[test]
fn status_audit_gunner_dispel() -> Result<()> {
    let archive = crate::test_archive()?;
    for job in [2, 5] {
        let mut p = player_for(&archive, job)?;
        for (slot, skill) in [SILVER, AIR, SLIDE].into_iter().enumerate() {
            let start = slot as i32 * 1500 + 1;
            p.runtime.skill_input.entries[0] = Some(skill);
            frame(&mut p, start, true)?;
            assert!(!p.runtime.common_skills.active(skill));
            for now in (start + 10..=start + 1490).step_by(10) {
                frame(&mut p, now, false)?;
            }
            assert!(p.runtime.common_skills.active(skill));
            assert_eq!(p.runtime.common_skills.has_dispellable(), skill != SILVER);
            assert_eq!(p.runtime.status_changes(start + 1490).count(), 0);
        }
        p.leave_room_objects(4500)?;
        let c = &mut p.runtime.common_skills;
        assert!(c.remove_one_dispellable(&mut vec![]));
        assert!(c.active(SILVER) && !c.active(AIR) && c.active(SLIDE));
        c.disenchant();
        assert!(!c.has_dispellable() && !c.active(SLIDE));
        assert_eq!(c.consume(SILVER, 4501), Some([-64, 9]));
        // 两张 SilverBullet.skl 的一级第零列分别为 20 和 21。
        assert_eq!(c.remaining_stock(SILVER, 4501), if job == 2 { 19 } else { 20 });
    }
    Ok(())
}
