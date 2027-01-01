//! 由真实人物状态和 OBJ 工厂走 05、15、17。验证武器替换、投掷阶段、创建参数与最终回收。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{peer::SetStatePacket, player::EquippedItem};
use dnf_pvf::{character::Document, equipment::Catalog};

const OWNER: [u16; 2] = [0x111, 7];

/// 以实际气功师成长类型载入三种主动技能，观察席不获得创建控制权。
fn actor(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 1, [400., 230., 0.], 0, 0, 60, 1)?;
    p.install_skills(pvf, &[[40, 1], [42, 1], [79, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(OWNER, remote, [].into());
    Ok(p)
}

/// 由项目正在使用的 PVF 解析动作及等级表。
fn pvf() -> Result<Archive> {
    crate::test_archive()
}

/// 正式状态接收路径包含公共动作逻辑、职业回调、当前动画及允许位。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: false,
    })?;
    Ok(())
}

/// 只在原施法 phase 1 手动投递出手，便于独立检验首个创建周期。
fn cast(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let ms = if id == SPIRAL { 500 } else { 700 };
    enter(
        p,
        CharacterState::Casting,
        &Casting::arguments(id, ms, ms, 2),
    )?;
    enter(p, CharacterState::Casting, &[1])
}

/// 从快捷键读入，通过公共技能消耗、请求队列和本地 05 回送进入。
fn press(p: &mut PlayerCharacter, id: i32, t: i32) -> Result<()> {
    let entries = &mut p.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|e| *e == Some(id))
        .context("missing Nen skill")?;
    entries.swap(i, 0);
    let mut keys = crate::input::BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], true);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 满额先于扣费，跨房清空对象、物防和待收资格；未出手不会留下旧房物件。
#[test]
fn fighter_nen_shortcuts_cap_and_room_cleanup() -> Result<()> {
    let pvf = pvf()?;
    for id in [SPIRAL, GUARD, WHITE_TIGER] {
        let mut p = actor(&pvf, false)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 2,
                ..Default::default()
            });
        p.update(0, &Default::default(), None)?;
        let before = p.usage.mp.value;
        press(&mut p, id, 10)?;
        assert_eq!(
            p.runtime.action.state,
            if id == WHITE_TIGER {
                CharacterState::Buff
            } else {
                CharacterState::Casting
            },
            "skill {id}"
        );
        assert!(p.usage.mp.value < before, "skill {id}");
        assert!(p.objects.instances.is_empty());
        for t in (20..=2400).step_by(20) {
            p.update(t, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        if id == WHITE_TIGER {
            assert!(p.runtime.common_skills.active(WHITE_TIGER));
        } else {
            assert_eq!(p.objects.instances.len(), 1, "skill {id}");
        }
        p.leave_room_objects(2401)?;
        p.objects.reset_for_room();
        assert!(p.runtime.common_skills.object_defense.is_none());
        assert_eq!(
            p.runtime.common_skills.active(WHITE_TIGER),
            id == WHITE_TIGER
        );
    }
    let mut p = actor(&pvf, false)?;
    for _ in 0..4 {
        cast(&mut p, SPIRAL)?;
        enter(&mut p, CharacterState::Standing, &[])?;
    }
    p.update(0, &Default::default(), None)?;
    let before = p.usage.mp.value;
    press(&mut p, SPIRAL, 10)?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert_eq!(p.usage.mp.value, before);
    assert_eq!(p.objects.instances.len(), 4);
    assert_eq!(p.ai_can_use_skill(SPIRAL, 10), Some(false));
    let mut peer = actor(&pvf, true)?;
    cast(&mut peer, SPIRAL)?;
    peer.leave_room_objects(20)?;
    let mut sent = vec![];
    p.objects.publish_creations(0, &mut sent)?;
    let late = PassiveObjectPacket::<ParticleMovement>::decode_particle(&sent[0].body)?;
    assert!(!peer.receive_fighter_moving(late, 0)?);
    assert_eq!(peer.runtime.action.state, CharacterState::Standing);
    Ok(())
}

/// 4AA360 的来源快照不会随换装更新；新球采用换装后的魔攻。能力列按施放时等级写入各自五字节。
#[test]
fn fighter_nen_spiral_weapon_switch_and_room() -> Result<()> {
    use crate::combat::damage::AttackerDamageProperties;
    let pvf = pvf()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut p = actor(&pvf, false)?;
    let base = p.runtime.attributes.clone();
    let mut captures = vec![];
    for id in [29001, 30200] {
        let weapon = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut eq = rules.collect(&pvf, &catalog, 1, std::slice::from_ref(&weapon))?;
        p.change_weapon(&pvf, &doc, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.install_motion_layers(&pvf, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_attacks(&mut p.runtime.resources);
        let mut stats = base.clone();
        eq.apply(&mut stats)?;
        p.apply_growth_attributes(stats)?;
        p.on_attributes_changed(true, false)?;
        captures
            .push(AttackerDamageProperties::from_attack_source(&p.runtime, None)?.weapon_attack);
        cast(&mut p, SPIRAL)?;
        enter(&mut p, CharacterState::Standing, &[])?;
        assert_eq!(p.objects.instances.len(), captures.len());
        for (o, expected) in p.objects.instances.iter().zip(&captures) {
            assert_eq!(
                AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?.weapon_attack,
                *expected
            );
            assert_eq!(o.spiral_defense(), Some(300));
            let atk = o.attack.as_ref().unwrap();
            assert!(atk.weapon_damage_apply);
            assert_eq!(atk.damage_bonus, -70);
        }
    }
    assert_ne!(captures[0][1], captures[1][1]);
    p.leave_room_objects(10)?;
    p.place_in_scene(1, 10, [600, 260])?;
    assert!(p.objects.instances.is_empty());
    assert!(p.runtime.common_skills.object_defense.is_none());
    assert_eq!(p.ai_can_use_skill(SPIRAL, 10), Some(true));
    for skill in [11, 16] {
        assert_eq!(
            spiral_bonus(
                &p.objects,
                &p.runtime,
                &mut p.skill_environment.modifier,
                skill,
                100
            ),
            100
        );
    }
    Ok(())
}

/// 654C10 相对坐标只记录一次；三档画质和首末槽透明度来自 654F96..655103。
#[test]
fn fighter_nen_spiral_tail_relative_motion() -> Result<()> {
    let pvf = pvf()?;
    for (quality, n) in [(0, 0), (1, 4), (2, 8)] {
        let mut p = actor(&pvf, false)?;
        p.particles.quality = quality;
        cast(&mut p, SPIRAL)?;
        let mut sample = Vec::new();
        for t in (0..=900).step_by(30) {
            let parent = [400 + t, 230 + t, 10];
            p.objects.advance(t, parent, true)?;
            let o = &p.objects.instances[0];
            let mut first = Vec::new();
            for _ in 0..2 {
                sample.clear();
                o.draw_spiral_tail(parent, quality, t, |i, f| {
                    sample.push((i, f.alpha.unwrap(), f.position, f.path));
                    Ok(())
                })?;
                if first.is_empty() {
                    first = sample.clone();
                } else {
                    assert_eq!(first, sample);
                }
            }
        }
        assert_eq!(sample.len(), n);
        if n > 0 {
            assert_eq!((sample[0].1, sample[n - 1].1), (50, 255));
            assert!(sample[0].3.ends_with("spiralnentail4.ani"));
            for (_, _, [x, y, _], _) in &sample {
                assert!((x - 1300).abs() <= 61 && (y - 1130).abs() <= 61);
            }
        }
        p.objects.advance(901, [1300, 1130, 10], false)?;
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 由两颗实际环绕物件分别进入 6E60D2 和 64EDD7，读回 21011 创建参数和 21006 的最终攻击资料。
#[test]
fn fighter_nen_spiral_thunder_and_field_damage() -> Result<()> {
    use crate::{collision::CollisionBox, jobs::fighter::FighterState};
    let pvf = pvf()?;
    for skill in [11, 16] {
        let mut p = actor(&pvf, false)?;
        p.install_skills(&pvf, &[[9, 1], [11, 1], [16, 1], [40, 1]])?;
        p.update(0, &Default::default(), None)?;
        for _ in 0..2 {
            cast(&mut p, SPIRAL)?;
            enter(&mut p, CharacterState::Standing, &[])?;
        }
        assert_eq!(p.objects.instances.len(), 2);
        if skill == 16 {
            let base = p.runtime.skills.skills[&16]
                .attack_percent(0, Some(&mut p.skill_environment.modifier));
            enter(
                &mut p,
                CharacterState::Casting,
                &[0, 0, 16, 700, 1500, 1, 4, 0],
            )?;
            enter(&mut p, CharacterState::Casting, &[1])?;
            let field = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 21006)
                .context("missing energy field")?;
            assert_eq!(
                field.attack.as_ref().unwrap().damage_bonus + 100,
                base * 104 / 100
            );
        } else {
            let fixed = p.runtime.skills.skills[&11]
                .fixed_damage(0, Some(&mut p.skill_environment.modifier));
            enter(&mut p, CharacterState::for_job(FighterState::TryGrab), &[9])?;
            p.grab_contact(
                [0x111, 8],
                CollisionBox::from_bounds([410, 230, 20, 1, 1, 1]),
            );
            p.apply_local_notifications()?;
            for t in (10..=2000).step_by(10) {
                p.update(t, &Default::default(), None)?;
                p.apply_local_notifications()?;
                if p.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 21011)
                {
                    break;
                }
            }
            let mut sent = vec![];
            p.objects.publish_creations(0, &mut sent)?;
            let packet = sent
                .iter()
                .filter_map(|msg| StationaryObjectPacket::<35>::decode_body(&msg.body).ok())
                .find(|p| p.index == 21011)
                .context("missing thunder bolt")?;
            assert_eq!(packet.parameter, fixed + fixed * 6 / 100);
        }
    }
    Ok(())
}

/// 21007 的完整 PTL 和 BYTE/WORD/WORD；变更来源或附加数据均拒绝，两个方向随同一角色坐标移动。
#[test]
fn fighter_nen_spiral_peer_orbit_and_recycling() -> Result<()> {
    let pvf = pvf()?;
    let (mut p, mut peer) = (actor(&pvf, false)?, actor(&pvf, true)?);
    for i in 0..2 {
        for subject in [&mut p, &mut peer] {
            enter(subject, CharacterState::Standing, &[])?;
            cast(subject, SPIRAL)?;
        }
        assert_eq!(peer.objects.instances.len(), i);
        let mut sent = vec![];
        p.objects.publish_creations(0, &mut sent)?;
        assert_eq!(sent.len(), 1);
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&sent[0].body)?;
        assert_eq!(
            (packet.index, packet.parameter, packet.secondary),
            (SPIRAL_NEN, -70, OWNER)
        );
        assert_eq!(packet.data, [20, 132, 3, 44, 1]);
        assert_eq!(packet.motion.position, [400, 230, 50]);
        assert_eq!(
            (packet.motion.axes, packet.motion.right, packet.motion.life),
            ([2, 3, 2], i == 1, 30000)
        );
        let mut bad = packet.clone();
        bad.secondary = [u16::MAX, 0];
        assert!(!peer.receive_fighter_moving(bad, 0)?);
        let mut bad = packet.clone();
        bad.data[0] += 1;
        assert!(!peer.receive_fighter_moving(bad, 0)?);
        assert!(!peer.receive_fighter_moving(packet.clone(), 1)?);
        assert!(peer.receive_fighter_moving(packet.clone(), 0)?);
        assert!(!peer.receive_fighter_moving(packet, 0)?);
    }
    for subject in [&mut p, &mut peer] {
        let mut stats = subject.runtime.attributes.clone();
        let prior = stats.equipment_defense[0].base;
        crate::character::equipment_effects::StatusProjection::default().sync(
            &mut stats,
            subject.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(stats.equipment_defense[0].base - prior, 600);
        assert_eq!(
            subject
                .runtime
                .common_skills
                .object_defense
                .as_ref()
                .unwrap()
                .value,
            600.
        );
        for (id, expected) in [(11, 106), (16, 104)] {
            assert_eq!(
                spiral_bonus(
                    &subject.objects,
                    &subject.runtime,
                    &mut subject.skill_environment.modifier,
                    id,
                    100
                ),
                expected
            );
        }
        subject.objects.advance(0, [400, 230, 0], true)?;
        let o = &mut subject.objects.instances[0];
        assert_eq!(o.attack.as_ref().unwrap().damage_bonus, -70);
        o.history.objects.insert(9);
        subject.objects.advance(225, [440, 260, 10], true)?;
        let left = subject.objects.instances[0].position();
        let right = subject.objects.instances[1].position();
        assert!(left[0] < 440 && right[0] > 440);
        assert_eq!(left[0] + right[0], 880);
        assert!(left[2] < 60);
        subject.objects.advance(899, [440, 260, 10], true)?;
        assert!(!subject.objects.instances[0].history.objects.is_empty());
        subject.objects.advance(900, [440, 260, 10], true)?;
        assert!(subject.objects.instances[0].history.objects.is_empty());
    }
    let ball = &mut p.objects.instances[0];
    for i in 1..=20 {
        ball.hit(900)?;
        assert_eq!(ball.dead, i == 20);
    }
    p.update(901, &Default::default(), None)?;
    assert_eq!(
        p.runtime
            .common_skills
            .object_defense
            .as_ref()
            .unwrap()
            .value,
        300.
    );
    p.update(30001, &Default::default(), None)?;
    assert!(p.objects.instances.is_empty());
    assert!(p.runtime.common_skills.object_defense.is_none());
    peer.objects.advance(901, [400, 230, 0], false)?;
    assert!(peer.objects.instances.is_empty());
    Ok(())
}

/// 6F9F85 的变身不可驱散。6E2A60 的 1A 范围效果可驱散，两端都不能留下移速子项。
#[test]
fn fighter_status_white_tiger_dispel() -> Result<()> {
    let pvf = pvf()?;
    let (mut caster, mut peer) = (actor(&pvf, false)?, actor(&pvf, true)?);
    for p in [&mut caster, &mut peer] {
        enter(p, CharacterState::Buff, &[WHITE_TIGER])?;
        enter(p, CharacterState::Standing, &[])?;
        assert!(white_tiger(&p.runtime));
    }
    let packet = caster.runtime.common_skills.area_packet.take().unwrap();
    assert!(!peer.runtime.common_skills.has_dispellable());
    assert!(peer.receive_skill_targets(packet)?);
    for p in [&mut caster, &mut peer] {
        assert!(p.runtime.common_skills.has_dispellable());
        assert_eq!(p.runtime.common_skills.adjust_damage(100), 90);
        assert_eq!(p.runtime.status_changes(0).count(), 0);
        p.disenchant()?;
        let c = &p.runtime.common_skills;
        assert!(!c.has_dispellable());
        assert_eq!(c.adjust_damage(100), 100);
        assert!(c.changes().all(|v| v.kind != 11));
        assert!(white_tiger(&p.runtime));
        assert_eq!(c.effect_clock(WHITE_TIGER, 0), Some((0, 30000)));
        p.update(30000, &Default::default(), None)?;
        assert!(!white_tiger(&p.runtime));
    }
    Ok(())
}

/// 从 X 的真实设备键逐次进入五段，检查 6DA280 的第四个开放帧最终进入第五段。
#[test]
fn fighter_nen_white_tiger_input_chain() -> Result<()> {
    use crate::character::input::LogicalKey;
    let pvf = pvf()?;
    let mut p = actor(&pvf, false)?;
    enter(&mut p, CharacterState::Buff, &[WHITE_TIGER])?;
    for t in (0..=2200).step_by(20) {
        p.update(t, &Default::default(), None)?;
        p.apply_local_notifications()?;
    }
    assert!(p.runtime.common_skills.active(WHITE_TIGER));
    let key = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
    let mut device = crate::input::BindingInputContext::default();
    let mut next = 0usize;
    let mut was_pressed = false;
    for now in (2210..=5200).step_by(10) {
        let ready =
            next == 0 || p.runtime.command_context(None).animation_frame >= [1, 1, 4, 3][next - 1];
        let fire = ready && !was_pressed;
        was_pressed = fire;
        device.primary.set_key(key, fire);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        if fire {
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
            assert_eq!(p.runtime.action.attack_index as usize, next);
            assert_eq!(
                p.runtime.resources.current_motion().unwrap().0.index,
                47 + next
            );
            next += 1;
            if next == 5 {
                break;
            }
        }
    }
    assert_eq!(next, 5);
    Ok(())
}

/// 945067 在念气罩读完等级参数后登记耐久，05 接收方按同一战场上限核对首击余量。
#[test]
fn war_room_nen_guard() -> Result<()> {
    let pvf = pvf()?;
    let table = dnf_pvf::town::dungeon::WarRoomEqualize::load(&pvf)?;
    let band = &table.levels[0];
    let (mut p, mut peer) = (actor(&pvf, false)?, actor(&pvf, true)?);
    for subject in [&mut p, &mut peer] {
        subject.update_level(band.basis as i8);
        subject.install_war_room_skills(&pvf, band, &[])?;
        cast(subject, GUARD)?;
    }
    let mut sent = vec![];
    p.objects.publish_creations(0, &mut sent)?;
    let packet = StationaryObjectPacket::<0>::decode_body(&sent[0].body)?;
    assert!(peer.receive_fighter_stationary(packet, 0)?);
    let hp = (700.0 * f64::from(band.rows[usize::from(band.basis - 1)][2])
        * f64::from(table.slave_hp_equalization)) as i32;
    for subject in [&mut p, &mut peer] {
        assert_eq!(subject.objects.instances[0].hp, Some(hp));
        subject.objects.advance(1000, [400, 230, 0], true)?;
    }
    p.objects.instances[0].damage(1, true, 1000)?;
    let messages = p.objects.take_messages();
    let state = SetStatePacket::decode_body(&messages[0].body)?;
    peer.objects.receive_object_state(&state, 1000)?;
    assert_eq!(peer.objects.instances[0].hp, Some(hp - 1));
    Ok(())
}

/// 21010 使用独立的最大、当前耐久，破损 05 在两端同步，解保护与删除相差 400 毫秒。
#[test]
fn fighter_nen_guard_peer_hp_and_tail() -> Result<()> {
    let pvf = pvf()?;
    let (mut p, mut peer) = (actor(&pvf, false)?, actor(&pvf, true)?);
    p.particles.quality = 2;
    peer.particles.quality = 0;
    cast(&mut p, GUARD)?;
    assert_eq!(p.objects.instances[0].attached.len(), 2);
    cast(&mut peer, GUARD)?;
    let mut sent = vec![];
    p.objects.publish_creations(0, &mut sent)?;
    let packet = StationaryObjectPacket::<0>::decode_body(&sent[0].body)?;
    assert_eq!((packet.index, packet.parameter), (NEN_GUARD, 1));
    let mut bad = packet.clone();
    bad.parameter = 2;
    assert!(!peer.receive_fighter_stationary(bad, 0)?);
    assert!(peer.receive_fighter_stationary(packet.clone(), 0)?);
    assert_eq!(peer.objects.instances[0].attached.len(), 1);
    assert!(!peer.receive_fighter_stationary(packet, 0)?);
    for subject in [&mut p, &mut peer] {
        for t in (0..=1000).step_by(20) {
            subject.objects.advance(t, [500, 260, 0], true)?;
        }
        let o = &subject.objects.instances[0];
        assert_eq!(o.nen_guard_area(), Some(([400, 230, 0], 110)));
        assert_eq!(o.hp, Some(700));
        assert!(!o.damage_boxes().is_empty());
        assert!((o.body_scale() - 220. / 240.).abs() < 0.0001);
        assert!(o.attached.iter().any(|a| a.ground));
    }
    p.objects.instances[0].damage(700, true, 1000)?;
    let messages = p.objects.take_messages();
    let state = SetStatePacket::decode_body(&messages[0].body)?;
    peer.objects.receive_object_state(&state, 1000)?;
    for subject in [&mut p, &mut peer] {
        for t in (1000..=1100).step_by(10) {
            subject.objects.advance(t, [400, 230, 0], true)?;
        }
        let o = &subject.objects.instances[0];
        assert_eq!(o.hp, Some(0));
        assert!(o.nen_guard_area().is_none());
        assert_eq!(o.nen_guard_break(), Some(([400, 230, 0], 110, 1000)));
        subject.objects.advance(1401, [400, 230, 0], true)?;
        assert!(subject.objects.instances.is_empty());
    }
    // 6523FB 在等于有效时间时仍维持。自然退场没有 652464 的一秒延时保护。
    let mut natural = actor(&pvf, false)?;
    cast(&mut natural, GUARD)?;
    for t in (0..=12000).step_by(20) {
        natural.objects.advance(t, [400, 230, 0], true)?;
    }
    assert!(natural.objects.instances[0].nen_guard_area().is_some());
    for t in (12020..=12100).step_by(20) {
        natural.objects.advance(t, [400, 230, 0], true)?;
    }
    let o = &natural.objects.instances[0];
    assert_eq!(o.hp, Some(700));
    assert!(o.nen_guard_area().is_none() && o.nen_guard_break().is_none());
    natural.objects.advance(12400, [400, 230, 0], true)?;
    assert!(natural.objects.instances.is_empty());
    Ok(())
}

/// 龙虎啸替换五段普攻、前冲及空中攻击。使用原武器表、装备装载和可见外观，不伪造武器种类。
#[test]
fn fighter_nen_white_tiger_equipped_moves() -> Result<()> {
    let pvf = pvf()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let samples: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-strikes.json"),
    )?)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    for (n, row) in samples["weapons"].as_array().unwrap().iter().enumerate() {
        let mut p = actor(&pvf, false)?;
        let id = row["id"].as_u64().unwrap() as u32;
        let weapon = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut eq = rules.collect(
            &pvf,
            &catalog,
            1,
            if n == 0 {
                &[]
            } else {
                std::slice::from_ref(&weapon)
            },
        )?;
        p.change_weapon(&pvf, &doc, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.install_motion_layers(&pvf, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_attacks(&mut p.runtime.resources);
        eq.apply(&mut p.runtime.attributes)?;
        p.on_attributes_changed(true, false)?;
        assert_eq!(normal_attack(&p.runtime).combo.0, &[1, 1, 4]);
        enter(&mut p, CharacterState::Buff, &[79])?;
        let mut now = 0;
        while p.runtime.action.state == CharacterState::Buff {
            now += 10;
            assert!(now < 5000);
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
        }
        assert!(p.runtime.common_skills.active(79));
        // 6F9F85 的 +50 未传入图标，4F5920 构造参数 34h 不得当作图标帧。
        assert!(p.runtime.common_skills.visuals().all(|v| v.icon.is_none()));
        assert_eq!(normal_attack(&p.runtime).combo.0, &[1, 1, 4, 3]);
        assert_eq!(p.white_tiger_overlay(), Some((2, [100, 140, 205, 150])));
        for (i, percent) in [80, 90, 100, 110, 140, 130, 120].into_iter().enumerate() {
            match i {
                5 => enter(&mut p, CharacterState::DashAttack, &[])?,
                6 => {
                    enter(&mut p, CharacterState::Jump, &[0, 0, 0])?;
                    enter(&mut p, CharacterState::Jump, &[1, 0, 470])?;
                    enter(&mut p, CharacterState::JumpAttack, &[])?;
                }
                _ => enter(&mut p, CharacterState::NormalAttack, &[i as i32])?,
            }
            let r = &p.runtime;
            let a = &r.resources.motions.attack;
            assert_eq!(
                r.resources.current_motion().unwrap().0.index,
                47 + i,
                "weapon {id} attack {i}"
            );
            assert_eq!(a.damage_bonus + 100, percent);
            assert!(a.weapon_damage_apply);
            if i >= 4 {
                let status = &a.active_status[0];
                assert_eq!(
                    (
                        status.status,
                        status.probability,
                        status.level,
                        status.duration
                    ),
                    (6, if i == 4 { 40. } else { 20. }, 41, 7000)
                );
                assert_eq!(status.parameters, [33]);
            }
            assert!(
                p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path == TIGER_LAYERS[i])
            );
            if i < 5 {
                assert_eq!(
                    r.movement.animation_rate,
                    r.resources.attributes.attack_speed
                );
            }
        }
        enter(&mut p, CharacterState::Standing, &[])?;
        p.update(now + 30001, &Default::default(), None)?;
        assert!(p.white_tiger_overlay().is_none());
        assert_eq!(normal_attack(&p.runtime).combo.0, &[1, 1, 4]);
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && TIGER_LAYERS.contains(&e.path.as_str()))
        );
    }
    Ok(())
}
