//! 柔道家实际快捷键和 05、15 双端回归。
use super::*;
#[path = "grappler_tests/spike_clock_test.rs"]
mod spike_clock_test;
#[path = "grappler_tests/storm_party_test.rs"]
mod storm_party_test;
#[path = "grappler_tests/throw_target_test.rs"]
mod throw_target_test;

/// 以柔道家的成长列载入实际技能，消耗从物品栏扣除。
fn grappler(a: &Archive, id: u8, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [400., 300., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some(OWNER);
    p.install_skills(
        a,
        &[
            [9, 1],
            [10, 1],
            [18, 1],
            [22, 1],
            [49, 1],
            [50, 1],
            [51, 1],
            [54, 1],
            [55, 1],
            [62, 1],
            [63, 1],
            [66, 1],
            [81, 1],
            [87, 1],
            [88, 1],
            [89, 1],
        ],
    )?;
    p.runtime.skill_input.entries.fill(None);
    p.runtime.skill_input.entries[0] = Some(id.into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 50,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    Ok(p)
}

/// 用同一组碰撞参数测试方向、受击状态和重复通知。
fn touch(p: &mut PlayerCharacter, damage: bool) -> Result<()> {
    let point = CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]);
    p.grab_contact_with_state(
        TARGET,
        point,
        damage,
        0,
        [410, 300, 0],
        p.runtime.resources.facing,
        None,
    )
}

/// 6DFE8B 的背击位必须与实际朝向一致，强化波只允许发送一次。
#[test]
fn fighter_grappler_back_peer() -> Result<()> {
    let a = archive()?;
    let mut p = grappler(&a, 9, true)?;
    let mut peer = grappler(&a, 9, false)?;
    frame(&mut p, 1, true)?;
    touch(&mut p, true)?;
    let args = vec![KEY as i32, 1];
    assert_eq!(p.runtime.pending_request().unwrap().arguments, args);
    p.apply_local_notifications()?;
    let atk = &p.runtime.resources.motions.attack;
    assert_eq!((atk.damage_bonus, atk.damage as i32), (75, 157));
    peer.receive_state(&request(
        CharacterState::for_job(FighterState::TryGrab),
        vec![9],
    ))?;
    assert!(peer.bind_peer_grab(TARGET, 23));
    peer.receive_state(&request(
        CharacterState::for_job(FighterState::Suplex),
        args,
    ))?;
    let mut out = vec![];
    let mut hits = 0;
    for now in (11..2011).step_by(10) {
        frame(&mut p, now, false)?;
        hits += usize::from(p.direct_contact(TARGET, 299).is_some());
        p.objects.publish_creations(0, &mut out)?;
        if !out.is_empty() {
            break;
        }
    }
    assert_eq!((hits, out.len()), (1, 1));
    let packet = StationaryObjectPacket::<8>::decode_body(&out[0].body)?;
    assert_eq!(packet.parameter, 314);
    assert_eq!(packet.data.as_slice(), wave_data(Some(KEY), Some(105)));
    assert!(peer.receive_skill_object(packet.clone(), 0, 1)?);
    assert!(!peer.receive_skill_object(packet, 0, 1)?);
    for p in [&mut p, &mut peer] {
        assert_eq!(p.objects.instances.len(), 1);
        let o = &p.objects.instances[0];
        assert!((o.body_scale() - 1.05).abs() < 0.001 && o.excludes_target(TARGET));
        let now = p.runtime.resources.now_ms;
        let pos = p.runtime.position();
        p.objects.advance(now + 1, pos, true)?;
        assert_eq!(p.objects.effects.len(), 3);
        p.objects.advance(now + 5000, pos, true)?;
        assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
    }
    Ok(())
}

/// 实际快捷键发动各地面技能，试探未接触时不得创建攻击物件。
#[test]
fn fighter_grappler_ground_shortcuts() -> Result<()> {
    let a = archive()?;
    for (id, state) in [(18, 22), (49, 22), (54, 33), (81, 52), (87, 57), (89, 22)] {
        let mut p = grappler(&a, id, true)?;
        frame(&mut p, 1, true)?;
        assert_eq!(
            p.runtime.action.state,
            CharacterState::from_native(state),
            "skill {id}"
        );
        for now in (11..3011).step_by(10) {
            frame(&mut p, now, now < 300)?;
        }
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "skill {id}"
        );
        assert!(p.grab_target().is_none() && p.objects.instances.is_empty());
        assert_eq!(p.runtime.skill_effects.grab_evasion, 0);
    }
    Ok(())
}

/// 同一份装备规则连续装卸，按 CHR 和真实 EQU 核对 81 的技能消耗。拳套仅检查资源子类，不授予装备资格。
#[test]
fn fighter_grappler_weapons() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = Document::for_job(&a, 1)?;
    let mut p = grappler(&a, 81, true)?;
    let mut rows = vec![];
    for (id, kind, mp_rate, cd_rate) in [
        (0, 0, 0.95_f32, 0.90_f32),
        (29018, 0, 0.95, 0.90),
        (29320, 1, 1.20, 1.10),
        (29640, 2, 1., 1.),
        (29938, 5, 0.95, 1.),
        (30212, 3, 1.05, 0.90),
        (0, 0, 0.95, 0.90),
    ] {
        let worn = (id != 0).then_some(EquippedItem {
            slot: 9,
            id,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let mut eq = rules.collect(&a, &catalog, 1, worn.as_slice())?;
        p.receive_state(&request(CharacterState::from_native(52), vec![]))?;
        let start = p.runtime.resources.now_ms;
        for dt in [10, 20] {
            frame(&mut p, start + dt, false)?;
        }
        let began = p.runtime.resources.state_started_ms;
        let mp = p.usage.mp.value;
        let clock = p.runtime.resources.current_motion().unwrap().1;
        let at = clock.frame_start_ms + clock.frame_elapsed_ms();
        let before = &p.runtime.resources.motions.attack;
        let snapshot = (before.hit_integer, before.hit_wav.clone(), before.hit_scale);
        p.change_weapon(&a, &doc, eq.weapon_index()?)?;
        assert_eq!(p.getWeaponSubType(), kind);
        p.runtime.attributes = p.runtime.growth_attributes(&a, 60, 4)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &[[81, 1], [57, 1], [54, 1]], &eq.common.skills)?;
        eq.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_attacks(&mut p.runtime.resources);
        eq.apply(&mut p.runtime.attributes)?;
        p.on_attributes_changed(true, false)?;
        assert_eq!(p.runtime.resources.state_started_ms, began);
        assert_eq!(p.usage.mp.value, mp);
        let (body, clock) = p.runtime.resources.current_motion().unwrap();
        assert_eq!(body.index, 55);
        assert_eq!(at, clock.frame_start_ms + clock.frame_elapsed_ms());
        assert!(clock.clip.frames.iter().any(|f| !f.attack_boxes.is_empty()));
        let attack = &p.runtime.resources.motions.attack;
        assert_eq!(attack.damage_bonus + 100, 300);
        assert_eq!(
            (attack.hit_integer, attack.hit_wav.clone(), attack.hit_scale),
            snapshot
        );
        // 4ED0 系当前 ATK 是动作入口副本。换装后再发动一次，验证下一次取新装的停顿和武器音效。
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        p.receive_state(&request(CharacterState::from_native(52), vec![]))?;
        let attack = &p.runtime.resources.motions.attack;
        assert_eq!(attack.damage_bonus + 100, 300);
        let skill = &p.runtime.skills.skills[&81];
        let c = skill.mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
        let cd = skill.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
        assert_eq!(c, (20. * f64::from(mp_rate)) as i32, "武器 {id}");
        assert_eq!(cd, (7000. * f64::from(cd_rate)) as i32, "武器 {id}");
        rows.push((
            p.runtime.resources.attributes.attack_speed,
            c,
            cd,
            attack.hit_integer,
            attack.hit_wav.clone(),
            attack.hit_scale,
        ));
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
    }
    assert_eq!(rows.first(), rows.last());
    assert!(rows[1].0 > rows[2].0);
    eprintln!("折颈换装 {rows:?}");
    Ok(())
}

/// 在同一装备安装入口逐一核对地面、空中与觉醒技能，记录武器与角色层、框、武器音效及实际扣费。
#[test]
fn fighter_grappler_weapon_matrix() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = Document::for_job(&a, 1)?;
    let mut samples = vec![];
    for (id, kind) in [
        (0, 0),
        (29018, 0),
        (29320, 1),
        (29640, 2),
        (29938, 5),
        (30212, 3),
    ] {
        let worn = (id != 0).then_some(EquippedItem {
            slot: 9,
            id,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let mut eq = rules.collect(&a, &catalog, 1, worn.as_slice())?;
        for (skill, state, motion) in [
            (9, 22, 4),
            (18, 22, 12),
            (49, 22, 44),
            (54, 33, 17),
            (62, 36, 20),
            (63, 22, 23),
            (81, 52, 55),
            (87, 57, 67),
            (88, 58, 70),
            (89, 22, 74),
        ] {
            let mut p = grappler(&a, skill, true)?;
            p.change_weapon(&a, &doc, eq.weapon_index()?)?;
            assert_eq!(p.getWeaponSubType(), kind);
            p.runtime.attributes = p.runtime.growth_attributes(&a, 60, 4)?;
            eq.install_modifiers(&mut p.skill_environment.modifier);
            p.install_skills_with_equipment(
                &a,
                &[[skill, 1], [57, 1], [22, 1], [51, 1], [66, 1]],
                &eq.common.skills,
            )?;
            eq.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
            eq.refresh_mastery(&mut p)?;
            eq.install_attacks(&mut p.runtime.resources);
            eq.apply(&mut p.runtime.attributes)?;
            p.on_attributes_changed(true, false)?;
            if matches!(skill, 62 | 88) {
                p.runtime.physics.axes[2].position = 160.;
                p.receive_state(&request(CharacterState::Jump, vec![1, 0, 0]))?;
            }
            let s = &p.runtime.skills.skills[&i32::from(skill)];
            let mp = s.mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
            let cd = s.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
            let before = p.usage.mp.value;
            frame(&mut p, 1, true)?;
            assert_eq!(
                p.runtime.action.state,
                CharacterState::from_native(state),
                "武器 {id} 技能 {skill}"
            );
            assert_eq!(before - p.usage.mp.value, mp, "武器 {id} 技能 {skill}");
            let r = &p.runtime.resources;
            let (body, clock) = r.current_motion().unwrap();
            assert_eq!(body.index, motion);
            let frames = &clock.clip.frames;
            let boxes = frames.iter().map(|f| f.attack_boxes.len()).sum::<usize>();
            let attack = &r.motions.attack;
            let current = &p.runtime.skills.skills[&i32::from(skill)];
            if skill != 49 {
                assert_eq!(current.cool_time_duration_ms, cd, "武器 {id} 技能 {skill}");
            }
            samples.push(serde_json::json!({"equipment":id,"sub_type":kind,"skill":skill,"level":current.level,
                "mp":mp,"cooldown":cd,"motion":motion,"animation":r.motions.current_path(),
                "frames":frames.len(),"attack_boxes":boxes,"speed":clock.speed_percent,
                "attack_speed":r.attributes.attack_speed,"hit_sound":attack.hit_sound(false),
                "pause":attack.hit_integer,"hit_scale":attack.hit_scale,"damage":attack.damage,
                "damage_bonus":attack.damage_bonus}));
            p.leave_room_objects(20)?;
            assert!(p.grab_target().is_none());
        }
    }
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/fighter-grappler");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("weapons.json"),
        serde_json::to_vec_pretty(&samples)?,
    )?;
    Ok(())
}

/// 4 模式重读 SKL 和角色等级均衡表，确认暴力抓取和折颈使用当前模式的列。
#[test]
fn fighter_grappler_pvp() -> Result<()> {
    let a = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = grappler(&a, 81, true)?;
    assert_eq!(
        p.runtime.skills.skills[&50].static_data(0, Some(&mut p.skill_environment.modifier)),
        -1000
    );
    p.install_pvp_skills(&a, &table, &[])?;
    assert_eq!(
        p.runtime.skills.skills[&50].static_data(0, Some(&mut p.skill_environment.modifier)),
        -20
    );
    p.receive_state(&request(CharacterState::from_native(52), vec![]))?;
    let raw = p.runtime.skills.skills[&81].level_data(2, 1, None);
    assert_eq!(raw, 170);
    // 562980 的末次舍入发生在 ETC 决斗场技能倍率之后。
    assert_eq!(p.runtime.resources.motions.attack.damage_bonus + 100, 141);
    assert_eq!(p.runtime.skills.skills[&81].attack_percent(2, None), 141);
    Ok(())
}

/// 建立两个对等端一致的场景快照，身份、可受击和可抓取按普通怪物分开登记。
fn targets(p: &mut PlayerCharacter, ids: &[[u16; 2]]) {
    use crate::{
        action::{Candidate, Key, Kind},
        passive_object::HoldTarget,
    };
    let me = Candidate {
        key: Key::Character(OWNER),
        network: Some(OWNER),
        kind: Kind::Character(1),
        team: Some(0),
        position: p.runtime.position(),
        right: true,
        level: 60,
        hp: Some(1000),
        max: Some(1000),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let mut actors = vec![me];
    for (i, &id) in ids.iter().enumerate() {
        actors.push(Candidate {
            key: Key::Monster(id),
            network: Some(id),
            kind: Kind::Monster(1),
            team: Some(100),
            position: [440 + i as i32 * 10, 300, 0],
            ..me
        });
    }
    p.objects.hold_targets = actors
        .iter()
        .map(|c| HoldTarget {
            key: c.key,
            height: 100,
            hittable: true,
            grabbable: true,
            grabbable_without_flag: true,
        })
        .collect();
    p.objects
        .install_scene(OWNER, !p.runtime.controlling, actors.into());
}

/// 只检查角色的起跳、旋转和落地序列，保留顺序以及重复的停止事件。
fn spire_sounds(p: &PlayerCharacter) -> Vec<(i32, &str)> {
    use crate::character::runtime_resources::ActionOutput;
    p.runtime
        .resources
        .outputs
        .iter()
        .filter_map(|event| match event {
            ActionOutput::StatusLoop(tag, group @ (18 | 19)) => Some((*group, tag.as_str())),
            ActionOutput::StopSoundGroup(group @ (18 | 19)) => Some((*group, "")),
            ActionOutput::SoundResource(tag) if tag == "SPIRE_CRASH" => Some((-1, tag.as_str())),
            _ => None,
        })
        .collect()
}

/// 附层顺序和比例必须随本次动作重算。
fn spire_layers(p: &PlayerCharacter) -> Vec<(i32, f32)> {
    p.effects
        .animations
        .iter()
        .filter(|a| a.attached && a.path.contains("/jumpsuplex/roll"))
        .map(|a| (a.layer, a.scale))
        .collect()
}

/// 四个独立受体触发超过旧定长分发的排除表。按 1A 确认，同一次试探的重放无效。
#[test]
fn fighter_grappler_spire() -> Result<()> {
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let ids = [[0x211, 1], [0x211, 2], [0x211, 3], [0x211, 4]];
    let mut heights = vec![];
    for hold in [false, true] {
        let mut p = grappler(&a, 18, true)?;
        let mut peer = grappler(&a, 18, false)?;
        for actor in [&mut p, &mut peer] {
            targets(actor, &ids);
            // 6DFC14 的螺旋彗星落不查 +1F58，观察席重放 1A 也接受相同的四名受体。
            for target in std::sync::Arc::make_mut(&mut actor.objects.hold_targets) {
                target.grabbable = false;
                if target.key == crate::action::Key::Monster(ids[2]) && hold {
                    target.height = 250;
                }
            }
        }
        frame(&mut p, 1, true)?;
        peer.receive_state(&request(CharacterState::from_native(22), vec![18]))?;
        for id in ids {
            let point = CollisionBox::from_bounds([440, 300, 0, 20, 10, 80]);
            p.grab_contact_with_state(
                id,
                point,
                false,
                0,
                [440, 300, 0],
                MovementDirection::Left,
                None,
            )?;
            assert!(p.body_hold(id).is_some());
        }
        assert_eq!(
            p.objects
                .effects
                .iter()
                .filter(
                    |fx| fx.path.ends_with("/jumpsuplex/hit.ani") && fx.position == [450, 300, 40]
                )
                .count(),
            4
        );
        let packets = p.objects.take_messages();
        assert_eq!(packets.len(), 4);
        for message in packets {
            let packet = SkillEffectPacket::<5>::decode_body(&message.body)?;
            assert!(peer.receive_fighter_grab(packet.clone()));
            assert!(!peer.receive_fighter_grab(packet));
        }
        let mut messages = vec![];
        let mut hits = [0; 4];
        let mut height = 0;
        assert!(peer.objects.effects.is_empty());
        let mut jumped = false;
        let mut rolling = false;
        for now in (11..5011).step_by(10) {
            frame(&mut p, now, hold && now <= 721)?;
            if !jumped && p.runtime.action.state == CharacterState::from_native(24) {
                jumped = true;
                peer.receive_state(&request(
                    CharacterState::from_native(24),
                    vec![if hold { -1 } else { 10 }],
                ))?;
            }
            if !spire_layers(&p).is_empty() {
                let scale = if hold { 2.5 } else { 1.5 };
                assert_eq!(spire_layers(&p), [(-1, scale), (1, scale)]);
                assert_eq!(spire_sounds(&p).last(), Some(&(19, "SPIRE_SPIN_LOOP")));
                rolling = true;
            }
            height = height.max(p.runtime.position()[2]);
            for (n, id) in ids.iter().enumerate() {
                hits[n] += i32::from(p.direct_contact(*id, 300).is_some());
            }
            p.objects.publish_creations(0, &mut messages)?;
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(rolling && spire_layers(&p).is_empty());
        assert_eq!(
            spire_sounds(&p),
            [
                (18, "SPIRE_UP"),
                (18, ""),
                (19, "SPIRE_SPIN_LOOP"),
                (19, ""),
                (-1, "SPIRE_CRASH")
            ]
        );
        assert_eq!(hits, [1; 4]);
        assert_eq!(messages.len(), 1);
        let (packet, extra) =
            StationaryObjectPacket::<0>::decode_stationary_data(&messages[0].body)?;
        assert_eq!((packet.index, extra.len()), (21008, 20));
        assert!(!peer.receive_spire(&packet, &extra[..18], 0)?);
        assert!(peer.receive_spire(&packet, extra, 0)?);
        assert!(!peer.receive_spire(&packet, extra, 0)?);
        assert!(
            ids.iter()
                .all(|id| peer.objects.instances[0].excludes_target(*id))
        );
        assert!(ids.iter().all(|id| p.body_hold(*id).is_none()));
        heights.push(height);
    }
    assert!(heights[1] > heights[0], "{heights:?}");
    Ok(())
}

/// 6ED1D3 在旋转期间受打断或换房，落地声不能再补播。
#[test]
fn fighter_grappler_spire_interrupt() -> Result<()> {
    let a = archive()?;
    for room in [false, true] {
        let mut p = grappler(&a, 18, true)?;
        targets(&mut p, &[TARGET]);
        frame(&mut p, 1, true)?;
        touch(&mut p, true)?;
        for now in (11..5011).step_by(10) {
            frame(&mut p, now, false)?;
            if !spire_layers(&p).is_empty() {
                if room {
                    p.leave_room_objects(now)?;
                } else {
                    p.receive_state(&request(CharacterState::Standing, vec![]))?;
                }
                break;
            }
        }
        assert!(spire_layers(&p).is_empty());
        assert_eq!(
            spire_sounds(&p),
            [
                (18, "SPIRE_UP"),
                (18, ""),
                (19, "SPIRE_SPIN_LOOP"),
                (18, ""),
                (19, "")
            ]
        );
    }
    Ok(())
}

/// 首个目标与二次卷入的控制权都归同一个 21017。接收端仅用 1A 确认后者。
#[test]
fn fighter_grappler_storm_group() -> Result<()> {
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let second = [0x211, 2];
    let mut p = grappler(&a, 63, true)?;
    let mut peer = grappler(&a, 63, false)?;
    for actor in [&mut p, &mut peer] {
        targets(actor, &[TARGET, second]);
        // 657C6C 对追加受体传零，+1F58 关闭也能进入绕转。
        for target in std::sync::Arc::make_mut(&mut actor.objects.hold_targets) {
            target.grabbable = false;
        }
    }
    frame(&mut p, 1, true)?;
    touch(&mut p, true)?;
    let req = p.runtime.pending_request().unwrap().clone();
    p.apply_local_notifications()?;
    peer.receive_state(&request(CharacterState::from_native(22), vec![63]))?;
    assert!(peer.bind_peer_grab(TARGET, 38));
    peer.receive_state(&req)?;
    frame(&mut p, 11, false)?;
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    let create = StationaryObjectPacket::<21>::decode_body(&out[0].body)?;
    assert!(peer.receive_skill_object(create, 0, 11)?);
    assert!(!p.objects.instances[0].collecting_typhoon(second, true));
    assert!(p.body_hold(second).is_none());
    assert!(p.objects.instances[0].collecting_typhoon(second, false));
    p.objects.instances[0].typhoon_hit(second, false, false);
    assert!(!p.objects.instances[0].collecting_typhoon(second, false));
    let messages = p.objects.take_messages();
    assert_eq!(messages.len(), 1);
    let packet = SkillEffectPacket::<5>::decode_body(&messages[0].body)?;
    assert_eq!(packet.data[4], 4);
    assert!(peer.objects.instances[0].receive_typhoon(packet.clone()));
    assert!(!peer.objects.instances[0].receive_typhoon(packet));
    let old = p.body_hold(second).flatten().unwrap().position;
    for actor in [&mut p, &mut peer] {
        assert!(actor.body_hold(TARGET).is_some());
        frame(actor, 111, false)?;
        assert_ne!(actor.body_hold(second).flatten().unwrap().position, old);
        targets(actor, &[TARGET]);
        frame(actor, 121, false)?;
        assert!(actor.body_hold(second).is_none());
        actor.leave_room_objects(131)?;
        assert!(actor.body_hold(TARGET).is_none());
        actor.place_in_scene(0, 132, [400, 300])?;
        assert!(actor.objects.instances.is_empty());
        assert!(actor.body_hold(TARGET).is_none());
    }
    Ok(())
}

/// 6E15A2 的力值用 float 打包，接收方只消费同一目标、状态和时长，结束时失去转身和物理暴击修正。
#[test]
fn fighter_grappler_snap() -> Result<()> {
    use crate::combat::target_kind::TargetKind;
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let mut p = grappler(&a, 81, true)?;
    let mut peer = grappler(&a, 81, false)?;
    let mut target = fighter(&a, true)?;
    let mut other = fighter(&a, false)?;
    frame(&mut p, 1, true)?;
    peer.receive_state(&request(CharacterState::from_native(52), vec![]))?;
    for (actor, victim) in [(&mut p, &mut target), (&mut peer, &mut other)] {
        actor.neck_contact(
            TARGET,
            [445, 300, 0],
            100,
            TargetKind::Boss,
            false,
            false,
            MovementDirection::Left,
            &mut victim.runtime.damage,
        )?;
    }
    let packet = SkillEffectPacket::<10>::decode_body(&p.objects.contact_messages[0].body)?;
    assert_eq!(
        u16::from_le_bytes(packet.data[8..10].try_into().unwrap()),
        250
    );
    assert!(peer.body_hold(TARGET).is_none());
    let mut bad = packet.clone();
    bad.data[7] ^= 1;
    assert!(!peer.receive_neck(bad));
    assert!(peer.receive_neck(packet.clone()));
    assert!(!peer.receive_neck(packet));
    for (actor, victim) in [(&mut p, &mut target), (&mut peer, &mut other)] {
        assert_eq!(
            actor.body_hold(TARGET).flatten().unwrap().facing,
            actor.runtime.resources.facing
        );
        assert_eq!(victim.runtime.damage.physical_vulnerability(0), 5.);
        assert_eq!(victim.runtime.damage.physical_vulnerability(1), 0.);
        frame(actor, 260, false)?;
        assert!(actor.body_hold(TARGET).is_none());
        assert_eq!(victim.runtime.damage.physical_vulnerability(0), 0.);
    }
    Ok(())
}

/// 实际指令登记、消费 MP 和冷却。反复按同键时保留释放沿。
#[test]
fn fighter_grappler_commands() -> Result<()> {
    use crate::character::input::LogicalKey::{Down, Left, Right, Skill, Up};
    let a = archive()?;
    for (id, state, keys) in [
        (18, 22, vec![Right, Down, Right, Skill]),
        (49, 22, vec![Up, Right, Skill]),
        (54, 33, vec![Left, Down, Right, Skill]),
        (63, 22, vec![Up, Up, Down, Down, Skill]),
        (81, 52, vec![Right, Right, Skill]),
        (87, 57, vec![Right, Down, Skill]),
        (89, 22, vec![Left, Right, Right, Skill]),
    ] {
        let mut p = grappler(&a, id, true)?;
        // 6..216 为已学但未放入快捷栏的技能记录，公共匹配器也要从这里找到指令的拥有者。
        p.runtime.skill_input.entries.swap(0, 6);
        p.runtime.resources.facing = MovementDirection::Right;
        let mp = p.usage.mp.value;
        let mut log = vec![];
        let mut input = BindingInputContext::default();
        for (i, k) in keys.into_iter().enumerate() {
            let key = p.skill_environment.bindings.keys[&(k as i32)].key;
            for value in [true, false] {
                input.primary.set_key(key, value);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut p.runtime, true);
                p.update(i as i32 * 40 + if value { 20 } else { 40 }, &held, None)?;
                let skill = &p.runtime.skills.skills[&i32::from(id)];
                log.push(format!(
                    "{k:?}/{value} {:?} {:?} {:?} {:?} {}",
                    p.runtime.resources.facing,
                    p.runtime.action.state,
                    p.runtime.pending_request(),
                    skill.command_bindings,
                    skill.enabled_for_state
                ));
                p.apply_local_notifications()?;
            }
        }
        assert_eq!(
            p.runtime.action.state,
            CharacterState::from_native(state),
            "skill {id} {log:#?}"
        );
        if id == 49 {
            assert!(!p.runtime.skills.skills[&49].isInCoolTime(200));
            for now in (210..1500).step_by(10) {
                frame(&mut p, now, false)?;
            }
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(p.runtime.skills.skills[&49].isInCoolTime(1500));
        } else {
            assert!(
                p.runtime.skills.skills[&i32::from(id)].isInCoolTime(200),
                "skill {id}"
            );
        }
        assert!(p.usage.mp.value < mp, "skill {id}");
    }
    Ok(())
}

/// 6E51DC 按静态列二重复，6E5432 检查落地，不能等一万毫秒的末帧。
#[test]
fn fighter_grappler_cyclone() -> Result<()> {
    let a = archive()?;
    let mut p = grappler(&a, 89, true)?;
    frame(&mut p, 1, true)?;
    touch(&mut p, true)?;
    p.observe_grab_body(TARGET, [450, 300, 0], 100);
    p.apply_local_notifications()?;
    let mut out = vec![];
    let mut hits = 0;
    let mut height = 0;
    for now in (11..5811).step_by(10) {
        frame(&mut p, now, false)?;
        height = height.max(p.runtime.position()[2]);
        hits += usize::from(p.direct_contact(TARGET, 300).is_some());
        assert!(p.direct_contact(TARGET, 300).is_none());
        p.objects.publish_creations(0, &mut out)?;
    }
    let indexes = out
        .iter()
        .map(|q| StationaryObjectPacket::<10>::decode_body(&q.body).map(|v| v.index))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(indexes, [21039, 21039, 21039, 21039, 21039, 21040]);
    assert_eq!(hits, 6);
    assert!(height > 80, "未反冲 {height}");
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert_eq!(p.runtime.position()[2], 0);
    assert!(p.grab_target().is_none() && p.objects.instances.is_empty());
    Ok(())
}

/// 暴力抓取生效前后检查临时装备、技能命中率和抓取奥义，离开试探立即恢复。
#[test]
fn fighter_grappler_definite() -> Result<()> {
    let a = archive()?;
    let mut p = grappler(&a, 50, true)?;
    frame(&mut p, 1, true)?;
    for now in (11..=2011).step_by(10) {
        frame(&mut p, now, false)?;
    }
    assert!(p.runtime.common_skills.active(50));
    p.runtime.skill_input.entries[0] = Some(9);
    frame(&mut p, 2021, true)?;
    assert!(p.runtime.resources.motions.attack.stuck <= -1000.);
    assert!(p.runtime.skill_effects.grab_evasion > 0);
    touch(&mut p, true)?;
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.skill_effects.grab_evasion, 0);
    assert!(p.runtime.resources.motions.attack.damage_bonus > 75);
    Ok(())
}

/// 6DFF98 两个来源都要走十四项施法向量，实际放出 21012 后不能再命中主体第二次。
#[test]
fn fighter_grappler_cannon() -> Result<()> {
    let a = archive()?;
    for skill in [9, 49] {
        let mut p = grappler(&a, skill, true)?;
        frame(&mut p, 1, true)?;
        p.grab_resisted(
            TARGET,
            [450, 300, 0],
            MovementDirection::Left,
            true,
            CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]),
        )?;
        let args = p
            .runtime
            .pending_request()
            .context("missing cannon request")?
            .arguments
            .clone();
        assert_eq!(
            args,
            [
                0,
                0,
                55,
                400,
                700,
                1,
                3,
                3,
                1000,
                1000,
                -1,
                KEY as i32,
                i32::from(skill),
                0
            ]
        );
        p.apply_local_notifications()?;
        let mut hits = 0;
        let mut out = vec![];
        for now in (11..2511).step_by(10) {
            frame(&mut p, now, false)?;
            hits += usize::from(p.direct_contact(TARGET, 300).is_some());
            p.objects.publish_creations(0, &mut out)?;
        }
        assert_eq!((hits, out.len()), (1, 1));
        let q = StationaryObjectPacket::<6>::decode_body(&out[0].body)?;
        assert_eq!(q.index, 21012);
        assert_eq!(q.position, [478, 301, 54]);
        assert_eq!(&q.data[2..], &excluded(KEY)[2..]);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 6E9BAF 用实际二次输入切换平抛，段间不得提前松手。
#[test]
fn fighter_grappler_throw_directions() -> Result<()> {
    let a = archive()?;
    for (dir, v) in [(2, [0, 200, 500]), (3, [0, 100, 300]), (4, [0, 700, 200])] {
        let mut p = grappler(&a, 49, true)?;
        frame(&mut p, 1, true)?;
        touch(&mut p, true)?;
        p.apply_local_notifications()?;
        assert_eq!(p.grab_target(), Some(KEY));
        assert!(!p.runtime.skills.skills[&49].isInCoolTime(1));
        p.receive_state(&request(CharacterState::from_native(50), vec![1, 0, dir]))?;
        assert!(p.runtime.skills.skills[&49].isInCoolTime(1));
        let end = p.runtime.skills.skills[&49].cool_time_end_ms;
        assert_eq!(p.fighter_release(), Some(v));
        assert_eq!(p.grab_release_mode(), if dir == 3 { 3 } else { 1 });
        assert_eq!(p.runtime.resources.facing, MovementDirection::Left);
        let mut messages = vec![];
        for now in (11..3011).step_by(10) {
            frame(&mut p, now, false)?;
            p.objects.publish_creations(0, &mut messages)?;
            if p.grab_target().is_none()
                && p.runtime.action.state == CharacterState::from_native(50)
            {
                p.check_landing(TARGET, [350, 300, 0], true, now)?;
                p.check_landing(TARGET, [350, 300, 0], true, now)?;
            }
        }
        assert_eq!(end, p.runtime.skills.skills[&49].cool_time_end_ms);
        assert_eq!(messages.len(), if dir == 3 { 2 } else { 1 });
        let (msg, data) = StationaryObjectPacket::<0>::decode_stationary_data(&messages[0].body)?;
        assert_eq!((msg.index, msg.parameter), (48028, KEY as i32));
        assert_eq!(data.len(), if dir == 3 { 32 } else { 31 });
        let mut peer = grappler(&a, 49, false)?;
        targets(&mut peer, &[TARGET]);
        peer.receive_state(&request(CharacterState::from_native(22), vec![49]))?;
        assert!(peer.bind_peer_grab(TARGET, 50));
        peer.receive_state(&request(
            CharacterState::from_native(50),
            vec![0, KEY as i32],
        ))?;
        peer.receive_state(&request(CharacterState::from_native(50), vec![1, 0, dir]))?;
        if dir == 3 {
            let body = StationaryObjectPacket::<32>::decode_body(&messages[0].body)?;
            assert!(peer.receive_skill_object(body.clone(), 0, 1)?);
            assert!(!peer.receive_skill_object(body, 0, 1)?);
            // 655B5F 读取一组排除身份和摔技强化的范围 WORD。
            let wave = StationaryObjectPacket::<8>::decode_body(&messages[1].body)?;
            assert_eq!(wave.data.as_slice(), wave_data(Some(KEY), Some(105)));
            assert!(peer.receive_skill_object(wave.clone(), 0, 1)?);
            assert!(!peer.receive_skill_object(wave, 0, 1)?);
        } else {
            let mut body = StationaryObjectPacket::<31>::decode_body(&messages[0].body)?;
            assert!(peer.receive_skill_object(body.clone(), 0, 1)?);
            let o = &mut peer.objects.instances[0];
            let mut fx = vec![];
            let wall = dir == 4;
            o.follow_throw(
                TARGET,
                KEY,
                [350, 300, 60],
                false,
                100,
                100000,
                false,
                1,
                &mut fx,
            )?;
            assert!(fx.is_empty());
            o.follow_throw(
                TARGET,
                KEY,
                [350, 300, 0],
                false,
                100,
                100000,
                wall,
                2,
                &mut fx,
            )?;
            assert_eq!(fx.len(), 3);
            assert!(fx.iter().all(|e| e.scale == 0.625));
            o.follow_throw(
                TARGET,
                KEY,
                [350, 300, 0],
                false,
                100,
                100000,
                wall,
                3,
                &mut fx,
            )?;
            assert_eq!(fx.len(), 3);
            o.destroy()?;
            body.identity[1] += 1;
            assert!(!peer.receive_skill_object(body, 0, 1)?);
        }
        peer.check_grab_target(&[]);
        frame(&mut peer, 11, false)?;
        assert!(
            peer.objects
                .instances
                .iter()
                .all(|o| !o.thrown_by_skill() || o.dead)
        );
        let fixed = |i: usize| i32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        assert_eq!(fixed(18), 100000);
        assert_eq!(
            fixed(14),
            1104 * match dir {
                2 => 80,
                3 => 70,
                _ => 100,
            } / 100
        );
        if dir == 3 {
            assert_eq!((fixed(0), fixed(10), data[31]), (0, 0, 0));
            let (wave, _) = StationaryObjectPacket::<0>::decode_stationary_data(&messages[1].body)?;
            assert_eq!((wave.index, wave.position), (21003, [350, 300, 0]));
        }
        assert_eq!(p.grab_target(), None);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 从物件编号和声组一起核验，收尾声只能在 39 到达时发出。
fn storm_sounds(p: &PlayerCharacter) -> Vec<(u32, &str)> {
    use crate::action::Command;
    p.objects
        .outputs
        .iter()
        .filter_map(|(id, _, _, cmd)| match cmd {
            Command::MotionSound(10000, tag) => Some((*id, tag.as_deref().unwrap_or(""))),
            Command::Sound(tag) if tag.starts_with("GIGANTIC_TYPHOON_") => {
                Some((*id, tag.as_str()))
            }
            _ => None,
        })
        .collect()
}

/// 21017 首次旋转由 05 和 15 建立，两端共享同一身份，打断后不得留有控制。
#[test]
fn fighter_grappler_typhoon() -> Result<()> {
    let a = archive()?;
    for fixture in [false, true] {
        let mut p = grappler(&a, 63, true)?;
        let mut b = grappler(&a, 63, false)?;
        frame(&mut p, 1, true)?;
        if fixture {
            p.grab_resisted(
                TARGET,
                [420, 300, 0],
                MovementDirection::Left,
                true,
                CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]),
            )?;
        } else {
            touch(&mut p, true)?;
        }
        let q = p
            .runtime
            .pending_request()
            .context("missing Typhoon request")?
            .clone();
        p.apply_local_notifications()?;
        b.receive_state(&request(CharacterState::from_native(22), vec![63]))?;
        assert!(b.bind_peer_grab(TARGET, 38));
        b.receive_state(&q)?;
        frame(&mut p, 11, false)?;
        let mut messages = vec![];
        p.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let msg = StationaryObjectPacket::<21>::decode_body(&messages[0].body)?;
        assert_eq!(msg.index, 21017);
        assert_eq!(msg.parameter, 500);
        assert_eq!(msg.data[4], if fixture { 2 } else { 0 });
        assert_eq!(
            u16::from_le_bytes(msg.data[13..15].try_into().unwrap()),
            if fixture { 600 } else { 400 }
        );
        assert!(b.receive_skill_object(msg.clone(), 0, 11)?);
        assert!(!b.receive_skill_object(msg, 0, 11)?);
        for player in [&mut p, &mut b] {
            let id = player.objects.instances[0].id;
            assert_eq!(player.body_hold(TARGET).is_some(), !fixture);
            if fixture && !player.runtime.controlling {
                player.leave_room_objects(21)?;
                player.place_in_scene(1, 21, [400, 300])?;
                assert_eq!(storm_sounds(player), [(id, "")]);
                assert!(player.objects.instances.is_empty());
                continue;
            }
            player.receive_state(&request(CharacterState::Standing, vec![]))?;
            frame(player, 21, false)?;
            assert!(player.body_hold(TARGET).is_none());
            assert!(player.objects.instances.iter().all(|o| o.dead));
            assert_eq!(
                storm_sounds(player),
                [(id, "GIGANTIC_TYPHOON_LOOP"), (id, "")]
            );
        }
    }
    Ok(())
}

/// 6E7590 控制端在帧七只发一次物件 05。接收者的动画先结束也必须等同一物件的有效确认。
#[test]
fn fighter_grappler_storm_finish() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SET_STATE, SetStatePacket};
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    let mut local = grappler(&a, 63, true)?;
    let mut peer = grappler(&a, 63, false)?;
    targets(&mut local, &[TARGET]);
    targets(&mut peer, &[TARGET]);
    frame(&mut local, 1, true)?;
    touch(&mut local, true)?;
    let req = local.runtime.pending_request().unwrap().clone();
    local.apply_local_notifications()?;
    peer.receive_state(&request(CharacterState::from_native(22), vec![63]))?;
    assert!(peer.bind_peer_grab(TARGET, 38));
    peer.receive_state(&req)?;
    frame(&mut local, 11, false)?;
    let mut out = vec![];
    local.objects.publish_creations(0, &mut out)?;
    let create = StationaryObjectPacket::<21>::decode_body(&out[0].body)?;
    let object = create.identity;
    assert!(peer.receive_skill_object(create, 0, 11)?);
    for p in [&mut local, &mut peer] {
        p.receive_state(&request(CharacterState::from_native(39), vec![]))?;
        let id = p.objects.instances[0].id;
        assert_eq!(
            storm_sounds(p),
            [
                (id, "GIGANTIC_TYPHOON_LOOP"),
                (id, ""),
                (id, "GIGANTIC_TYPHOON_UP")
            ]
        );
    }
    let mut finished = false;
    for now in (21..2000).step_by(10) {
        frame(&mut peer, now, false)?;
        frame(&mut local, now, false)?;
        for msg in local
            .objects
            .take_messages()
            .into_iter()
            .filter(|m| m.opcode == SET_STATE)
        {
            assert!(!finished);
            let state = SetStatePacket::decode_body(&msg.body)?;
            assert_eq!([state.network_id, state.object_id], object);
            assert_eq!(state.state, 4);
            assert_eq!(state.arguments.len(), 3);
            assert!(peer.body_hold(TARGET).is_some());
            // 空参状态四缺少全部终结参数。通用状态零只写入接收状态，不提前结束抓取。
            let mut empty = state.clone();
            empty.arguments.clear();
            let before = peer.objects.instances[0].getState();
            assert!(!peer.receive_object(ObjectMessage::State(empty.clone()), 0, &map, &mut None)?);
            assert_eq!(peer.objects.instances[0].getState(), before);
            empty.state = 0;
            assert!(peer.receive_object(ObjectMessage::State(empty), 0, &map, &mut None)?);
            assert_eq!(peer.objects.instances[0].getState(), Some(0));
            assert!(peer.body_hold(TARGET).is_some());
            let mut invalid = state.clone();
            invalid.arguments.pop();
            assert!(!peer.receive_object(ObjectMessage::State(invalid), 0, &map, &mut None)?);
            assert!(!peer.receive_object(
                ObjectMessage::State(state.clone()),
                1,
                &map,
                &mut None
            )?);
            assert!(peer.receive_object(
                ObjectMessage::State(state.clone()),
                0,
                &map,
                &mut None
            )?);
            assert!(!peer.receive_object(ObjectMessage::State(state), 0, &map, &mut None)?);
            assert!(peer.body_hold(TARGET).is_none());
            assert!(peer.objects.instances.iter().any(|o| o.typhoon_finished()));
            assert!(peer.objects.take_messages().is_empty());
            finished = true;
        }
    }
    assert!(finished);
    assert!(local.objects.instances.is_empty() && peer.objects.instances.is_empty());
    for p in [&local, &peer] {
        assert_eq!(storm_sounds(p).len(), 3);
    }
    Ok(())
}

/// 真实角色受击回调只对禁止抓取且仍可命中的目标走抓轰炮。霸体可抓，无敌不产生派生。
#[test]
fn fighter_grappler_character_immunity() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    let a = archive()?;
    for (armor, disabled) in [(0, true), (1, false), (2, true), (2, false)] {
        let mut p = grappler(&a, 49, true)?;
        let mut t = grappler(&a, 9, true)?;
        t.runtime.network_identity = Some(TARGET);
        t.runtime.skill_effects.ungrabbable = disabled;
        t.runtime
            .resources
            .motions
            .set_damage_type_override(Some(armor), 0)?;
        frame(&mut p, 1, true)?;
        let point = CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]);
        HitCharacter::contact(&mut p, &mut t, point)?;
        let q = p.runtime.pending_request();
        if armor == 2 {
            assert!(q.is_none());
        } else if disabled {
            assert!(q.is_some_and(
                |q| q.state == CharacterState::Casting && q.arguments.starts_with(&[0, 0, 55])
            ));
        } else {
            assert!(q.is_some_and(|q| q.state == CharacterState::from_native(50)));
        }
    }
    Ok(())
}

/// 6EB946 和 6EC122 要求空中使用，落地应结束并恢复重力。
#[test]
fn fighter_grappler_air() -> Result<()> {
    let a = archive()?;
    for (id, state) in [(62, 36), (88, 58)] {
        let mut p = grappler(&a, id, true)?;
        p.runtime.physics.axes[2].position = 160.;
        p.receive_state(&request(CharacterState::Jump, vec![1, 0, 0]))?;
        frame(&mut p, 1, true)?;
        assert_eq!(
            p.runtime.action.state,
            CharacterState::from_native(state),
            "skill {id}"
        );
        if id == 62 {
            touch(&mut p, true)?;
            p.apply_local_notifications()?;
            assert_eq!(p.grab_target(), Some(KEY));
            assert_eq!(p.grab_release(), [1, 0, 100]);
        }
        for now in (11..5011).step_by(10) {
            frame(&mut p, now, false)?;
        }
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "skill {id}"
        );
        assert!(p.grab_target().is_none());
        assert_eq!(p.runtime.skill_effects.grab_evasion, 0);
    }
    Ok(())
}

/// 不能绑定的目标仍接受 6E55A4 直击，6E5666 将同一个组合身份排除在末段冲击波之外。
#[test]
fn fighter_grappler_cyclone_fixture() -> Result<()> {
    let a = archive()?;
    for lost in [false, true] {
        let mut p = grappler(&a, 89, true)?;
        frame(&mut p, 1, true)?;
        let pos = [450, 300, 0];
        p.grab_resisted(
            TARGET,
            pos,
            p.runtime.resources.facing,
            true,
            CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]),
        )?;
        p.observe_grab_body(TARGET, pos, 100);
        p.apply_local_notifications()?;
        assert!(p.grab_target().is_none());
        if lost {
            p.check_grab_target(&[]);
        }
        let mut out = vec![];
        let mut count = 0;
        for now in (11..3011).step_by(10) {
            frame(&mut p, now, false)?;
            if p.fighter_direct_target(TARGET) {
                count += usize::from(p.direct_contact(TARGET, 300).is_some());
                assert!(p.direct_contact(TARGET, 300).is_none());
            }
            p.objects.publish_creations(0, &mut out)?;
        }
        assert_eq!(count, usize::from(!lost));
        assert_eq!(out.len(), usize::from(!lost));
        if !lost {
            let object = StationaryObjectPacket::<10>::decode_body(&out[0].body)?;
            assert_eq!(object.index, 21040);
            assert_eq!(&object.data[6..], &KEY.to_le_bytes());
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 6EE497 只在奔跑并学会滑行时采样，地形移动粒子方向和角色相反。中断后不再产生残影。
#[test]
fn fighter_grappler_slide() -> Result<()> {
    let a = archive()?;
    for (quality, dungeon, trail) in [
        (0, 0, "dustmove"),
        (1, 15, "waterbubblemove"),
        (2, 40, "snowmove"),
    ] {
        let mut p = grappler(&a, 18, true)?;
        p.runtime.resources.surface.dungeon_index = dungeon;
        p.particles.quality = quality;
        p.receive_state(&request(CharacterState::Running, vec![]))?;
        p.receive_state(&request(CharacterState::from_native(22), vec![18]))?;
        assert_eq!(p.effects.frame_afterimages.is_some(), quality > 1);
        let right = p.runtime.resources.facing == MovementDirection::Right;
        let mut dust = false;
        for now in (10..=400).step_by(10) {
            frame(&mut p, now, true)?;
            dust |= p.objects.outputs.iter().any(|(_, _, face, command)| {
                matches!(command,crate::action::Command::Particle(path,_)
                if *face!=right && path==&format!("common/commoneffect/particle/{trail}.ptl"))
            });
        }
        assert!(dust, "地形 {dungeon}，坐标 {:?}", p.runtime.position());
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        for now in (410..=1000).step_by(10) {
            frame(&mut p, now, false)?;
        }
        assert!(p.effects.frame_afterimages.is_none());
    }
    Ok(())
}

/// 6EBF28 发送扣除准备帧后的蓄力时间，接收端不按本地键组计算。满蓄等松键后才装霸体。
#[test]
fn fighter_grappler_tackle_charge() -> Result<()> {
    let a = archive()?;
    for full in [false, true] {
        let mut p = grappler(&a, 54, true)?;
        let mut peer = grappler(&a, 54, false)?;
        frame(&mut p, 1, true)?;
        peer.receive_state(&request(CharacterState::from_native(33), vec![0, 54]))?;
        let mp = p.usage.mp.value;
        let mut recovery = p.runtime.regeneration;
        let mut release = None;
        let mut partial = 0.;
        let mut full_start = None;
        for now in (11..1601).step_by(10) {
            let mut input = BindingInputContext::default();
            input.primary.set_key(
                p.skill_environment.bindings.shortcuts[0],
                full && now < 1200,
            );
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(now, &held, None)?;
            frame(&mut peer, now, false)?;
            if full && now == 301 {
                partial = p.skill_hold(54).unwrap().progress;
                assert!(partial > 0. && partial < 1.);
                p.runtime.pause_for_hit(100)?;
            }
            if full && now == 381 {
                assert_eq!(p.skill_hold(54).unwrap().progress, partial);
            }
            let charge_layers = p
                .effects
                .animations
                .iter()
                .filter(|e| e.attached && e.offset == [11, -39])
                .count();
            if full && p.effects.motion_color.is_some() && full_start.is_none() {
                full_start = Some(now);
                assert_eq!(p.skill_hold(54).unwrap().progress, 1.);
                assert_eq!(charge_layers, 2);
            }
            // MagicFullCharge41/42 各播放一次。出手前两层已结束，角色仍维持满蓄色。
            if full && now == 1101 {
                assert!(full_start.is_some());
                assert_eq!(p.skill_hold(54).unwrap().progress, 1.);
                assert!(p.effects.motion_color.is_some());
                assert_eq!(charge_layers, 0);
            }
            if let Some(req) = p.runtime.pending_request().cloned() {
                release = Some(req);
                p.apply_local_notifications()?;
                break;
            }
        }
        let req = release.context("野蛮冲撞未松键")?;
        assert!(matches!(req.arguments.as_slice(),&[1,t] if (t>=500)==full));
        peer.receive_state(&req)?;
        assert!(peer.receive_state(&req).is_err());
        // 起手到松键跨过自动回蓝时间，按起始余额和实际活动时钟独立验证只扣一次。
        let elapsed = p
            .runtime
            .regeneration
            .previous_ms
            .wrapping_sub(recovery.previous_ms);
        let rate = p.runtime.attributes.integer("[mp regen speed]")?;
        let restored = recovery
            .accumulate_mp(rate, elapsed as f32)
            .unwrap_or_default();
        assert_eq!(p.usage.mp.value, mp + restored);
        let percent = p.runtime.resources.motions.attack.damage_bonus + 100;
        assert_eq!(
            peer.runtime.resources.motions.attack.damage_bonus + 100,
            percent
        );
        if full {
            assert_eq!(percent, 450);
        } else {
            assert!((300..450).contains(&percent));
        }
        for actor in [&mut p, &mut peer] {
            assert_eq!(actor.runtime.resources.motions.damage_type() == 1, full);
            assert!(actor.effects.motion_color.is_none());
            assert!(
                !actor
                    .effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.offset == [11, -39])
            );
            actor.receive_state(&request(CharacterState::Standing, vec![]))?;
            assert_ne!(actor.runtime.resources.motions.damage_type(), 1);
            assert!(!actor.skill_hold(54).unwrap().active);
        }
    }
    Ok(())
}

/// 霹雳肘击必须命中状态四。成功确认后不能二次登记，打断即清场。
#[test]
fn fighter_grappler_interrupt() -> Result<()> {
    let a = archive()?;
    for id in [49, 87, 89] {
        let mut p = grappler(&a, id, true)?;
        frame(&mut p, 1, true)?;
        if id == 87 {
            touch(&mut p, false)?;
            assert!(p.runtime.pending_request().is_none());
        }
        touch(&mut p, true)?;
        p.apply_local_notifications()?;
        assert_eq!(p.grab_target(), Some(KEY), "skill {id}");
        if id == 87 {
            assert_eq!(p.grab_release(), [0, 600, 300]);
        }
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        assert!(p.grab_target().is_none() && p.direct_contact(TARGET, 300).is_none());
        assert_eq!(p.runtime.skill_effects.grab_evasion, 0);
    }
    Ok(())
}

/// 观察端由 05 进入落地小段，跨过多个距离间隔再后退，受打断时原图形就地破碎。
#[test]
fn fighter_grappler_spike_trail() -> Result<()> {
    let a = archive()?;
    for (face, sign) in [(MovementDirection::Left, -1), (MovementDirection::Right, 1)] {
        let mut p = grappler(&a, 88, false)?;
        p.runtime.resources.facing = face;
        for phase in [0, 1] {
            p.receive_state(&request(CharacterState::from_native(58), vec![phase]))?;
        }
        let [x, y, _] = p.runtime.position();
        assert_eq!(p.objects.effects.len(), 10);
        assert_eq!(p.objects.effects[0].position, [x - 54 * sign, y - 17, 0]);
        assert_eq!(p.objects.effects[8].position, [x + 48 * sign, y + 34, 0]);
        assert!(p.objects.effects[9].ground);
        for (now, delta, count) in [
            (1, 24, 10),
            (2, 25, 12),
            (3, 130, 21),
            (4, 100, 21),
            (5, 130, 21),
        ] {
            p.runtime.physics.axes[0].position = (x + delta * sign) as f32;
            frame(&mut p, now, false)?;
            assert_eq!(p.objects.effects.len(), count, "{face:?} delta {delta}");
        }
        let e = &p.objects.effects;
        assert_eq!(e[20].position, [x + 180 * sign, y, 0]);
        for (i, pair) in e[10..20].chunks_exact(2).enumerate() {
            for (stone, dy) in pair.iter().zip([-30, 30]) {
                assert_eq!(stone.position[0], x + (75 + i as i32 * 25) * sign);
                assert!((0..10).contains(&(stone.position[1] - y - dy)));
            }
        }
        let before: Vec<_> = e
            .iter()
            .map(|fx| (fx.registration, fx.position, fx.scale, fx.right))
            .collect();
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        frame(&mut p, 6, false)?;
        assert_eq!(p.objects.effects.len(), 21);
        for (fx, original) in p.objects.effects.iter().zip(before) {
            assert_eq!((fx.registration, fx.position, fx.scale, fx.right), original);
            if fx.ground {
                assert!(fx.path.ends_with("/floordisappear.ani"));
            } else {
                assert!(fx.path.contains("/stoneexp"));
                assert_eq!(fx.attached.len(), 1);
                assert_eq!(fx.attached[0].layer, 1);
            }
        }
        frame(&mut p, 1006, false)?;
        assert!(p.objects.effects.is_empty() && p.objects.instances.is_empty());
        assert!(p.objects.take_messages().is_empty());
    }
    Ok(())
}

/// 空放仍由 21038 接管首批图形。正常到第十四帧和物件提前销毁都应只破碎一次。
#[test]
fn fighter_grappler_spike_finish() -> Result<()> {
    let a = archive()?;
    for interrupt in [false, true] {
        let mut p = grappler(&a, 88, true)?;
        p.runtime.physics.axes[2].position = 160.;
        p.receive_state(&request(CharacterState::Jump, vec![1, 0, 0]))?;
        frame(&mut p, 1, true)?;
        let mut due = None;
        let mut warned = false;
        let mut shattered = false;
        for now in (11..4501).step_by(10) {
            frame(&mut p, now, false)?;
            if let Some(o) = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 21038 && !o.dead)
                && due.is_none()
            {
                if interrupt {
                    o.destroy()?;
                    due = Some(now);
                } else if let Some(clock) = &o.animation
                    && clock.frame == Some(13)
                {
                    due = Some(
                        now + clock.GetFrameStartTime(14)
                            - clock.frame_start_ms
                            - clock.frame_elapsed_ms(),
                    );
                }
            }
            let Some(deadline) = due else { continue };
            let stone = &p
                .objects
                .effects
                .iter()
                .find(|fx| fx.path.contains("/wildcannonspike/stone"));
            if let Some(fx) = stone {
                if now < deadline {
                    assert!(!fx.path.contains("stoneexp"));
                    if deadline - now < 100 {
                        assert_eq!(fx.motion_overlay(), Some((2, [200, 100, 0, 150])));
                        warned = true;
                    }
                } else if now > deadline {
                    assert!(fx.path.contains("stoneexp") && fx.motion_overlay().is_none());
                    shattered = true;
                }
            }
        }
        assert!(shattered && (interrupt || warned));
        assert!(p.objects.effects.is_empty());
        assert_eq!(
            p.objects
                .outputs
                .iter()
                .filter(|(_, _, _, cmd)| matches!(cmd, crate::action::Command::Shake([2, 150])))
                .count(),
            9
        );
    }
    Ok(())
}

/// 6DF389 在 1A 记录之前按身份选 L3，已记录的受体重读 L2，第三次命中不能沿用第二次的攻击。
#[test]
fn fighter_grappler_spike_chronicle_contacts() -> Result<()> {
    use crate::combat::{character_hit::HitCharacter, hit_receive::HitCallback};
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let death = [
        420505, 410505, 400505, 300095, 360095, 180095, 240095, 120095, 570030,
    ];
    let field = [
        420506, 410506, 400506, 300096, 360096, 180096, 240096, 120096, 570031,
    ];
    let damage = crate::combat::damage::DamageRules::load(&a)?;
    let mut losses = vec![];
    for (items, direct, other) in [
        (&[][..], 570, 342),
        (&death[..], 740, 444),
        (&field[..], 513, 307),
    ] {
        let mut p = grappler(&a, 88, true)?;
        let mut peer = grappler(&a, 88, false)?;
        let ids = [TARGET, [0x111, 10003]];
        let gear = rules.test_gear(&a, &catalog, 1, items)?;
        for actor in [&mut p, &mut peer] {
            gear.install_modifiers(&mut actor.skill_environment.modifier);
            targets(actor, &ids);
            for phase in [0, 1] {
                actor.receive_state(&request(CharacterState::from_native(58), vec![phase]))?;
            }
        }
        let bounds = CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]);
        p.grab_resisted(
            TARGET,
            [410, 300, 0],
            MovementDirection::Right,
            false,
            bounds,
        )?;
        let packet = SkillEffectPacket::<5>::decode_body(&p.objects.contact_messages[0].body)?;
        assert!(peer.receive_fighter_grab(packet));
        for actor in [&mut p, &mut peer] {
            actor.receive_state(&request(CharacterState::from_native(58), vec![2]))?;
            let s = &actor.runtime.skills.skills[&22];
            let bonus = s.level_data(1, s.level, Some(&mut actor.skill_environment.modifier));
            let area = other * (100 + bonus) / 100;
            for (target, expected) in [(ids[1], area), (TARGET, direct), (ids[1], area)] {
                actor.body_hit_callback(
                    HitCallback::AttackerBefore,
                    target,
                    [410, 300, 0],
                    bounds,
                    false,
                    None,
                    false,
                )?;
                assert_eq!(
                    actor.runtime.resources.motions.attack.damage,
                    expected as f32
                );
            }
        }
        // 13 的 +268 可改变目标集合，+274 仍要结算登记前选定的攻击。
        let mut target = grappler(&a, 88, true)?;
        target.runtime.network_identity = Some(ids[1]);
        let packet = dnf_protocol::peer::HitPacket {
            attacker: OWNER,
            target: ids[1],
            contact_x_bits: 410f32.to_bits(),
            contact_remaining: [300, 20, 1, 1, 1],
            stuck: false,
            random_seed: 123,
        };
        let before = target.runtime.hp.value;
        let hit = crate::combat::character_hit::receive_initial_character_hit(
            &packet,
            &mut p,
            &mut target,
            &damage,
        )?;
        let loss = before - target.runtime.hp.value;
        assert!(hit.received && loss > 0);
        assert_eq!(hit.damage.unwrap().damage, loss);
        losses.push(loss);
        // 6E179C 在滑行时写 0，重复命中和爆炸也走周围列。
        p.grab_resisted(
            ids[1],
            [410, 300, 0],
            MovementDirection::Right,
            false,
            bounds,
        )?;
        let late =
            SkillEffectPacket::<5>::decode_body(&p.objects.contact_messages.last().unwrap().body)?;
        assert_eq!(late.data[4], 0);
        assert!(peer.receive_fighter_grab(late));
        for actor in [&mut p, &mut peer] {
            let s = &actor.runtime.skills.skills[&22];
            let bonus = s.level_data(1, s.level, Some(&mut actor.skill_environment.modifier));
            actor.body_hit_callback(
                HitCallback::AttackerBefore,
                ids[1],
                [410, 300, 0],
                bounds,
                false,
                None,
                false,
            )?;
            assert_eq!(
                actor.runtime.resources.motions.attack.damage,
                (other * (100 + bonus) / 100) as f32
            );
            actor.receive_state(&request(CharacterState::from_native(58), vec![3]))?;
        }
        p.update(10, &Default::default(), None)?;
        let wave = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 21038)
            .unwrap();
        let first = wave.shock_attack(TARGET).unwrap().damage;
        let late = wave.shock_attack(ids[1]).unwrap().damage;
        assert_eq!(late, wave.shock_attack([0x111, 10004]).unwrap().damage);
        assert_ne!(first, late);
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        let wave = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 21038)
            .unwrap();
        assert_eq!(wave.shock_attack(TARGET).unwrap().damage, late);
    }
    assert!(losses[1] > losses[0] && losses[0] > losses[2], "{losses:?}");
    Ok(())
}
