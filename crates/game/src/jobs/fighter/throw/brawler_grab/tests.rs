//! 由实际技能快捷键、受体通知和对象创建回放擒月炎、伏虎霸王拳及狂 · 霸王拳。
use super::*;
use crate::input::BindingInputContext;

const OWNER: [u16; 2] = [0x111, 10001];
const TARGET: [u16; 2] = [0x111, 10002];
const KEY: u32 = ((TARGET[0] as u32) << 16) | TARGET[1] as u32;

/// 测试读入当前工作区的原始 PVF。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 以街霸学习栏和本机控制标志初始化，两端共享技能等级，接收端无背包。
fn fighter(a: &Archive, id: i32, controls: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [400., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(OWNER);
    p.install_skills(a, &[[2, 1], [3, 1], [14, 5], [74, 1]])?;
    shortcut(&mut p, id)?;
    p.update(0, &Default::default(), None)?;
    p.runtime.controlling = controls;
    p.runtime.physics.locally_controlled = controls;
    Ok(p)
}

/// 移动已经注册的技能到首个快捷栏，保留其余键位和指令记录。
fn shortcut(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries
        .iter()
        .position(|v| *v == Some(id))
        .context("抓取技能未登记指令表")?;
    entries.swap(0, slot);
    Ok(())
}

/// 按真实 SKL 指令和绑定键推进，核对快捷栏与指令公共入口。
#[test]
fn fighter_brawler_grab_commands() -> Result<()> {
    use crate::character::input::LogicalKey::{Down, Left, Right, Skill};
    let a = archive()?;
    for (id, state, keys) in [
        (GRIP, GrabExplosion, vec![Left, Down, Right, Skill]),
        (RIDE, MountTry, vec![Right, Down, Skill]),
    ] {
        let mut p = fighter(&a, id, true)?;
        let mp = p.usage.mp.value;
        for (i, key) in keys.into_iter().enumerate() {
            let code = p.skill_environment.bindings.keys[&(key as i32)].key;
            for phase in 0..=1 {
                let mut input = BindingInputContext::default();
                input.primary.set_key(code, phase == 0);
                let keys = p
                    .skill_environment
                    .bindings
                    .sample(&mut input, &mut p.runtime, true);
                p.update(10 + i as i32 * 20 + phase * 10, &keys, None)?;
                p.apply_local_notifications()?;
            }
        }
        assert_eq!(p.runtime.action.state.job::<FighterState>(), Some(state));
        assert!(p.usage.mp.value < mp);
        assert!(p.runtime.skills.skills[&id].isInCoolTime(100));
    }
    Ok(())
}

/// 以公共动作通知验证疾风追击中 48 的强制门，未经强制不得扣费。
#[test]
fn fighter_brawler_grab_cancel() -> Result<()> {
    let a = archive()?;
    for learned in [false, true] {
        let mut p = fighter(&a, GRIP, true)?;
        p.install_skills(&a, &[[84, 1], [3, 5], [48, u8::from(learned)]])?;
        shortcut(&mut p, GRIP)?;
        let dash = CharacterState::for_job(FighterState::DashAfterDash);
        for (state, arguments) in [(CharacterState::DashAttack, vec![]), (dash, vec![0])] {
            p.receive_state(&StateRequest {
                state,
                arguments,
                priority: 1,
                sent: false,
            })?;
        }
        assert_eq!(p.runtime.skills.skills[&GRIP].enabled_for_state, learned);
        let mp = p.usage.mp.value;
        frame(&mut p, 10, true)?;
        assert_eq!(
            p.runtime.action.state,
            if learned {
                CharacterState::for_job(GrabExplosion)
            } else {
                dash
            }
        );
        assert_eq!(p.usage.mp.value < mp, learned);
    }
    Ok(())
}

/// 4D9B00 按场景重载百分比与固定攻击的不同列，决斗场通过公共修正链取实际伤害。
#[test]
fn fighter_brawler_grab_pvp() -> Result<()> {
    use crate::combat::defense_response::DefenseResponse;
    let a = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = fighter(&a, GRIP, true)?;
    p.install_pvp_skills(&a, &table, &[])?;
    let req = |state, arguments| StateRequest {
        state,
        arguments,
        priority: 1,
        sent: false,
    };
    p.receive_state(&req(CharacterState::for_job(GrabExplosion), vec![0]))?;
    let s = &p.runtime.skills.skills[&GRIP];
    assert_eq!(
        [s.level_data(0, 1, None), s.level_data(1, 1, None)],
        [75, 150]
    );
    assert_eq!(
        p.runtime.resources.motions.attack.damage_bonus,
        s.attack_percent(0, None) - 100
    );
    let defense = DefenseResponse {
        damage_percent: 100,
        kind: 0,
    };
    assert!(p.grab_check().accepts(defense, false));
    assert!(!p.grab_check().accepts(defense, true));
    assert!(
        !p.grab_check()
            .accepts(DefenseResponse { kind: 1, ..defense }, false)
    );
    p.receive_state(&req(CharacterState::Standing, vec![]))?;
    p.receive_state(&req(CharacterState::for_job(MountTry), vec![]))?;
    assert!(p.grab_check().accepts(defense, true));
    assert!(!p.grab_check().accepts(
        DefenseResponse {
            damage_percent: 0,
            ..defense
        },
        false
    ));
    contact(&mut p, true, 0)?;
    p.apply_local_notifications()?;
    let s = &p.runtime.skills.skills[&RIDE];
    assert_eq!(
        [s.level_data(0, 1, None), s.level_data(1, 1, None)],
        [45, 151]
    );
    assert_eq!(
        p.runtime.resources.motions.attack.damage_bonus,
        s.attack_percent(0, None) - 100
    );
    Ok(())
}

/// 同一格斗家替换五种实物武器、损坏件与空手。直接装入测试件不改变拳套的实际穿戴权限。
#[test]
fn fighter_brawler_grab_weapons() -> Result<()> {
    use crate::character::{equipment::EquipmentRules, movement_control::animation_speed_percent};
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    #[derive(serde::Deserialize)]
    struct Evidence {
        weapons: Vec<(u32, u16, i32, i32, i32)>,
    }
    let samples: Evidence = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/fighter-suplex.json"
    )))?;
    let a = archive()?;
    let mut p = fighter(&a, GRIP, true)?;
    let base = p.runtime.attributes.clone();
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = Document::for_job(&a, 1)?;
    assert_eq!(samples.weapons.len(), 12);
    for (id, durability, normal, raised, _) in samples.weapons {
        let worn = (id != 0).then_some(EquippedItem {
            slot: 9,
            id,
            durability,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let eq = rules.collect(&a, &catalog, 1, worn.as_slice())?;
        let req = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 1,
            sent: false,
        };
        p.receive_state(&req(CharacterState::Standing, vec![]))?;
        p.change_weapon(&a, &doc, eq.weapon_index()?)?;
        eq.install_attacks(&mut p.runtime.resources);
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        p.runtime.attributes = base.clone();
        eq.apply(&mut p.runtime.attributes)?;
        p.refresh_attributes()?;
        p.receive_state(&req(CharacterState::for_job(GrabExplosion), vec![0]))?;
        let res = &mut p.runtime.resources;
        res.motions.advance(res.now_ms)?;
        assert_eq!(res.motions.getCurrentAnimation().unwrap().0.index, 16);
        assert_eq!(
            res.motions.getCurrentAnimation().unwrap().1.speed_percent,
            animation_speed_percent(normal)
        );
        assert_eq!(p.runtime.movement.rate_sources, [1, 2]);
        assert_eq!(res.motions.attack.damage_bonus, 50);
        contact(&mut p, false, 0)?;
        p.apply_local_notifications()?;
        let now = p.runtime.resources.now_ms;
        p.runtime.resources.motions.seek_frame(8, now)?;
        frame(&mut p, now, false)?;
        let res = &p.runtime.resources;
        assert_eq!(
            res.motions.getCurrentAnimation().unwrap().1.speed_percent,
            animation_speed_percent(raised)
        );
        assert_eq!(p.runtime.movement.rate_sources, [1, 3]);
        p.receive_state(&req(CharacterState::Standing, vec![]))?;
        assert_eq!(p.grab_target(), None);
        p.receive_state(&req(CharacterState::for_job(MountTry), vec![]))?;
        assert_eq!(p.runtime.resources.motions.getCurrentAnimation().unwrap().0.index, 7);
        assert_eq!(p.runtime.movement.rate_sources, [0, 0]);
        contact(&mut p, true, 0)?;
        p.apply_local_notifications()?;
        let res = &p.runtime.resources;
        assert_eq!(res.motions.getCurrentAnimation().unwrap().0.index, 8);
        assert_eq!(p.runtime.movement.rate_sources, [2, 2]);
        assert_eq!(res.motions.attack.hit_wav, res.weapon_sound(3));
        assert_eq!(
            res.motions.getCurrentAnimation().unwrap().1.speed_percent,
            animation_speed_percent(normal)
        );
    }
    Ok(())
}

/// 从第一个快捷栏取样，逐帧执行本机动作通知。
fn frame(p: &mut PlayerCharacter, now: i32, pressed: bool) -> Result<()> {
    let mut input = BindingInputContext::default();
    input
        .primary
        .set_key(p.skill_environment.bindings.shortcuts[0], pressed);
    let keys = p
        .skill_environment
        .bindings
        .sample(&mut input, &mut p.runtime, true);
    p.update(now, &keys, None)?;
    p.apply_local_notifications()
}

/// 受体已经过公共防御门，传入本帧的异常数、位置和朝向。
fn contact(p: &mut PlayerCharacter, damage: bool, count: i32) -> Result<()> {
    p.grab_contact_with_state(
        TARGET,
        CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]),
        damage,
        count,
        [440, 300, 0],
        MovementDirection::Left,
        Some(81),
    )
}

/// 逐项对照原始 EXE 生成的偏移、状态映射、直击伤害与冲击波参数。
#[test]
fn fighter_brawler_grab_native() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    #[derive(serde::Deserialize)]
    struct Evidence {
        positions: Vec<[i32; 6]>,
        grip: Vec<[i32; 4]>,
        punches: Vec<[i32; 7]>,
        counted: [i32; 18],
    }
    let samples: Evidence = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/fighter-brawler-grab.json"
    )))?;
    assert_eq!(samples.positions.len(), 84);
    assert_eq!(samples.punches.len(), 24);
    assert_eq!(samples.grip.len(), 16);
    for (kind, active) in ActiveStatus::ALL.into_iter().zip(samples.counted) {
        assert_eq!(
            i32::from(kind.resistance_tag().is_some()),
            active,
            "{kind:?}"
        );
    }
    for [h, f, frame, x, y, z] in samples.positions {
        let [dx, dy, dz] = grip_offset(frame, h);
        assert_eq!([if f != 0 { dx } else { -dx }, dy, dz], [x, y, z]);
    }
    let a = archive()?;
    let mut p = fighter(&a, RIDE, true)?;
    let skill = &p.runtime.skills.skills[&GRIP];
    for [level, kinds, initial, explosion] in samples.grip {
        let per = skill.level_data(3, level, None);
        for (column, bonus) in [(0, initial), (1, explosion)] {
            assert_eq!(
                enhanced(skill.level_data(column, level, None), per, kinds) - 100,
                bonus
            );
        }
    }
    for [ride, crazy, kinds, last, direct, parameter, scale] in samples.punches {
        p.install_skills(&a, &[[14, ride as u8], [74, crazy as u8]])?;
        let b = &mut p.fighter.as_mut().unwrap().suplex.brawler;
        b.run.count = kinds;
        b.run.selected = Some(KEY);
        b.run.stage = if last == 1 {
            Stage::CrazyFinish
        } else {
            Stage::CrazyPunch
        };
        b.run.limit = 8;
        b.run.punches = if last == 1 { 7 } else { 1 };
        b.crazy_hit(
            &mut p.runtime,
            &mut p.skill_environment.modifier,
            &mut p.objects,
        )?;
        let atk = &p.runtime.resources.motions.attack;
        assert_eq!(
            if last == 1 {
                atk.damage as i32
            } else {
                atk.damage_bonus
            },
            direct
        );
        let obj = p.objects.instances.last().unwrap();
        assert_eq!(obj.level, parameter);
        assert!((obj.body_scale() - scale as f32 * 0.01).abs() < f32::EPSILON);
    }
    Ok(())
}

/// 6DF030 在抓到首名目标后仍给后来接触的异常受体单独取值，不能污染下一名或覆盖原身份。
#[test]
fn fighter_brawler_grab_contact_levels() -> Result<()> {
    use crate::character::{active_status::ActiveStatus, character_entry::SkillLevelAdjustment};
    use crate::combat::character_hit::HitCharacter;
    let a = archive()?;
    let mut p = fighter(&a, GRIP, true)?;
    let mut other = fighter(&a, GRIP, false)?;
    other
        .runtime
        .set_active_status(ActiveStatus::Bleeding, 1, 5000, &[1], Default::default())?;
    frame(&mut p, 1, true)?;
    let mut attack = p.runtime.resources.motions.attack.clone();
    p.adjust_contact_attack(&mut attack, Some(&other.runtime.resources.statuses));
    assert_eq!(attack.damage_bonus, 65);
    contact(&mut p, false, 0)?;
    p.apply_local_notifications()?;
    p.runtime.skills.apply_level_adjustments(
        1,
        &p.skill_environment.skill_maximum_levels,
        &[SkillLevelAdjustment {
            job: 1,
            skill: GRIP,
            amount: 1,
        }],
    );
    let mut attack = p.runtime.resources.motions.attack.clone();
    p.adjust_contact_attack(&mut attack, Some(&other.runtime.resources.statuses));
    assert_eq!(attack.damage_bonus, 66);
    assert_eq!(p.runtime.resources.motions.attack.damage_bonus, 50);
    assert_eq!(p.grab_target(), Some(KEY));
    Ok(())
}

/// 快捷键起手、确认保留原主体、引爆后指定直击只消费一次。15 观察者核对完整数据。
#[test]
fn fighter_brawler_grab_explosion() -> Result<()> {
    let a = archive()?;
    let mut p = fighter(&a, GRIP, true)?;
    let mut peer = fighter(&a, GRIP, false)?;
    let mp = p.usage.mp.value;
    frame(&mut p, 1, true)?;
    assert!(p.usage.mp.value < mp);
    assert_eq!(
        p.runtime.action.state.job::<FighterState>(),
        Some(GrabExplosion)
    );
    peer.receive_state(&StateRequest {
        state: CharacterState::for_job(GrabExplosion),
        arguments: vec![0],
        priority: 1,
        sent: false,
    })?;
    for player in [&mut p, &mut peer] {
        contact(player, false, 2)?;
    }
    let req = p.runtime.pending_request().unwrap().clone();
    assert_eq!(req.arguments, [1, 0x111, 10002]);
    p.apply_local_notifications()?;
    peer.receive_state(&req)?;
    let mut packets = vec![];
    for now in (11..3001).step_by(10) {
        frame(&mut p, now, false)?;
        p.objects.publish_creations(0, &mut packets)?;
        if !packets.is_empty() {
            break;
        }
    }
    assert_eq!(packets.len(), 1);
    assert_eq!(p.grab_target(), None);
    let packet = StationaryObjectPacket::<37>::decode_body(&packets[0].body)?;
    assert_eq!(packet.index, 21014);
    let mut forged = packet.clone();
    forged.data[18] ^= 1;
    assert!(!peer.receive_skill_object(forged, 0, 1)?);
    assert!(peer.receive_skill_object(packet.clone(), 0, 1)?);
    assert!(!peer.receive_skill_object(packet, 0, 1)?);
    let obj = &mut p.objects.instances[0];
    assert_eq!(obj.attack.as_ref().unwrap().damage_bonus, 260);
    assert!(obj.suppress_blast_reaction(TARGET));
    assert!(!obj.suppress_blast_reaction(OWNER));
    let key = crate::action::Key::Character(TARGET);
    assert_eq!(obj.take_native_contact_for(key).unwrap().1, [1, 0]);
    assert!(obj.take_native_contact_for(key).is_none());
    assert!(!peer.objects.instances[0].pending_single_contact(TARGET));
    for player in [&mut p, &mut peer] {
        player.leave_room_objects(3001)?;
        assert_eq!(player.grab_target(), None);
        // DungeonScene::change_room 经 party::place 在新场景统一清除物件与粒子。
        player.place_in_scene(0, 3001, [400, 300])?;
        assert!(player.objects.instances.is_empty());
        assert!(player.objects.effects.is_empty());
        assert!(player.particles.particles.is_empty());
    }
    Ok(())
}

/// 未受击且缺少道具不派生，普通与派生分别消费七次和八次直击，冲击波始终排除本人。
#[test]
fn fighter_brawler_grab_mount() -> Result<()> {
    let a = archive()?;
    for crazy in [false, true] {
        let mut p = fighter(&a, RIDE, true)?;
        let mut peer = fighter(&a, RIDE, false)?;
        frame(&mut p, 1, true)?;
        peer.receive_state(&StateRequest {
            state: CharacterState::for_job(MountTry),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        assert_eq!(p.runtime.action.state.job::<FighterState>(), Some(MountTry));
        contact(&mut p, false, 1)?;
        assert!(p.runtime.pending_request().is_none());
        if crazy {
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 1,
                    ..Default::default()
                });
        }
        contact(&mut p, !crazy, 1)?;
        contact(&mut peer, !crazy, 1)?;
        assert_eq!(
            p.runtime.pending_request().unwrap().arguments,
            [0, KEY as i32, i32::from(crazy)]
        );
        assert_eq!(
            p.skill_environment.inventory.take_request().is_some(),
            crazy
        );
        peer.receive_state(p.runtime.pending_request().unwrap())?;
        assert!(peer.skill_environment.inventory.take_request().is_none());
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.position(), [359, 301, 0]);
        assert_eq!(p.runtime.position(), peer.runtime.position());
        let mut count = 0;
        let mut packets = vec![];
        for now in (11..5001).step_by(10) {
            let mut input = BindingInputContext::default();
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            peer.update(now, &Default::default(), None)?;
            if let Some(req) = p.runtime.pending_request() {
                peer.receive_state(req)?;
            }
            p.apply_local_notifications()?;
            if p.direct_contact(TARGET, 300).is_some() {
                count += 1;
                assert!(!peer.receive_direct(OWNER));
                assert!(peer.receive_direct(TARGET));
                assert!(p.direct_contact(TARGET, 300).is_none());
            }
            let begin = packets.len();
            p.objects.publish_creations(0, &mut packets)?;
            for sent in &packets[begin..] {
                let packet = StationaryObjectPacket::<6>::decode_body(&sent.body)?;
                let mut bad = packet.clone();
                bad.data[4] ^= 1;
                assert!(!peer.receive_skill_object(bad, 0, now)?);
                assert!(peer.receive_skill_object(packet.clone(), 0, now)?);
                assert!(!peer.receive_skill_object(packet, 0, now)?);
            }
            for obj in p.objects.instances.iter().chain(&peer.objects.instances) {
                assert!(obj.excludes_target(TARGET));
            }
            if p.grab_target().is_none() {
                break;
            }
        }
        assert_eq!(count, if crazy { 8 } else { 7 });
        let indices = packets
            .iter()
            .map(|msg| {
                StationaryObjectPacket::<6>::decode_body(&msg.body)
                    .unwrap()
                    .index
            })
            .collect::<Vec<_>>();
        assert_eq!(
            indices,
            if crazy {
                vec![21026, 21026, 21027, 21026, 21027, 21026, 21027, 21025]
            } else {
                vec![21024]
            }
        );
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.direct_contact(TARGET, 300).is_none());
        assert_eq!(peer.runtime.action.state, CharacterState::Standing);
        assert!(!peer.receive_direct(TARGET));
        let mut echo = vec![];
        peer.objects.publish_creations(0, &mut echo)?;
        assert!(echo.is_empty());
    }
    Ok(())
}

/// 受体在抬手前消失须放弃引爆，抬手后的爆炸不再携带旧身份。失去骑乘目标也要中止追击。
#[test]
fn fighter_brawler_grab_lost() -> Result<()> {
    let a = archive()?;
    for (id, raised) in [(GRIP, false), (GRIP, true), (RIDE, false)] {
        let mut p = fighter(&a, id, true)?;
        frame(&mut p, 1, true)?;
        contact(&mut p, true, 2)?;
        p.apply_local_notifications()?;
        if raised {
            p.runtime.resources.motions.seek_frame(8, 1)?;
            frame(&mut p, 2, false)?;
            assert_eq!(p.runtime.movement.rate_sources, [1, 3]);
        }
        p.check_grab_target(&[]);
        assert_eq!(p.grab_target(), None);
        let mut packets = vec![];
        for now in (11..=3001).step_by(10) {
            frame(&mut p, now, false)?;
            let previous = packets.len();
            p.objects.publish_creations(0, &mut packets)?;
            if packets.len() > previous {
                let blast = p
                    .objects
                    .instances
                    .first()
                    .context("擒月炎发包帧缺少爆炸物件")?;
                assert_eq!(blast.attack.as_ref().unwrap().damage_bonus, 200);
            }
            assert!(p.direct_contact(TARGET, 300).is_none());
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert_eq!(packets.len(), usize::from(raised));
        if raised {
            let packet = StationaryObjectPacket::<18>::decode_body(&packets[0].body)?;
            assert_eq!(packet.index, 21014);
            assert_eq!(packet.data[17], 0);
            assert_eq!(i16::from_le_bytes(packet.data[2..4].try_into()?), 200);
        }
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}
