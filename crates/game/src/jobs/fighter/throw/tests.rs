//! 真实格斗家状态队列、受体与冲击波两端回归。
use super::*;
use crate::input::BindingInputContext;
mod grappler_tests;

const OWNER: [u16; 2] = [0x111, 10001];
const TARGET: [u16; 2] = [0x111, 10002];
const KEY: u32 = (TARGET[0] as u32) << 16 | TARGET[1] as u32;

/// 从当前客户端读取脚本，保留全部 CHR、ATK、OBJ 和 ANI 消费路径。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 建立未转职的控制端和观察端。两端同时持有技能，只有前者允许主动创建。
fn fighter(a: &Archive, controls: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [400., 300., 0.], 0, 0, 60, 0)?;
    p.runtime.network_identity = Some(OWNER);
    p.install_skills(a, &[[9, 1]])?;
    p.runtime.skill_input.entries[0] = Some(9);
    p.update(0, &Default::default(), None)?;
    p.runtime.controlling = controls;
    p.runtime.physics.locally_controlled = controls;
    Ok(p)
}

/// 走实际绑键、发动扣费和 05 接收，不在测试里构造动作帧。
fn frame(p: &mut PlayerCharacter, now: i32, down: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    keys.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 生成测试用的普通状态请求，仍经生产代码校验。
fn request(state: CharacterState, arguments: Vec<i32>) -> StateRequest {
    StateRequest {
        state,
        arguments,
        priority: 1,
        sent: false,
    }
}

/// 试探后模拟经公共防御门筛选的两次有效接触，只有第一次可用。
fn confirm(p: &mut PlayerCharacter) -> Result<()> {
    let contact = CollisionBox::from_bounds([410, 300, 20, 1, 1, 1]);
    p.grab_contact(TARGET, contact);
    p.grab_contact([TARGET[0], TARGET[1] + 1], contact);
    assert_eq!(
        p.runtime.pending_request().unwrap().arguments,
        [KEY as i32, 0]
    );
    p.apply_local_notifications()?;
    assert_eq!(p.grab_target(), Some(KEY));
    Ok(())
}

/// 对照原伤害、坐标和两阶段落地路径，并检查 PTL 经过真实角色场景发射和回收。
#[test]
fn fighter_suplex_native() -> Result<()> {
    use crate::character::{runtime_resources::ActionOutput, state::DamagePhase};
    #[derive(serde::Deserialize)]
    struct Evidence {
        attack: Vec<[i32; 3]>,
        positions: Vec<[i32; 7]>,
        landing: Vec<(i32, bool, String)>,
    }
    let samples: Evidence = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/fighter-suplex.json"
    ))?)?;
    assert_eq!((samples.attack.len(), samples.positions.len()), (30, 60));
    let a = archive()?;
    let mut p = fighter(&a, true)?;
    for [level, bonus, damage] in samples.attack {
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        p.install_skills(&a, &[[9, level as u8]])?;
        p.receive_state(&request(
            CharacterState::for_job(FighterState::TryGrab),
            vec![ID],
        ))?;
        confirm(&mut p)?;
        let atk = &p.runtime.resources.motions.attack;
        assert_eq!(
            [atk.damage_bonus, atk.damage as i32],
            [bonus, damage],
            "level {level}"
        );
    }
    for [owner, height, facing, frame, x, y, z] in samples.positions {
        let [dx, dy, dz] = offset(frame, height, owner);
        assert_eq!([if facing == 1 { dx } else { -dx }, dy, dz], [x, y, z]);
    }
    let mut p = fighter(&a, true)?;
    p.particles.quality = 2;
    // PTL 的生成区围绕中心随机偏移，低于零的 [vanish] 会在首帧消失。抬高采样点以隔离发射验证。
    p.runtime.physics.axes[2].position = 100.;
    for (dungeon, large, path) in samples.landing {
        let res = &mut p.runtime.resources;
        res.surface.dungeon_index = dungeon;
        assert_eq!(res.surface.landing_particle(large), path);
        res.outputs.push(ActionOutput::DamageLanding(if large {
            DamagePhase::Motion
        } else {
            DamagePhase::Recovery
        }));
        p.advance_particles(&a)?;
        p.runtime.resources.now_ms += 10;
        p.advance_particles(&a)?;
        assert!(!p.particles.particles.is_empty(), "{path}");
        // WaterBubble 的 4000 ms 寿命还有 40% 随机浮动。
        p.runtime.resources.now_ms += 6000;
        p.advance_particles(&a)?;
        assert!(p.particles.particles.is_empty(), "{path}");
    }
    Ok(())
}

/// 同一角色从默认件依次换五类武器、损坏和卸下，验证真实动作层、声音和二、三号速度来源。
#[test]
fn fighter_suplex_weapons() -> Result<()> {
    use crate::character::{
        equipment::EquipmentRules, movement_control::animation_speed_percent,
        runtime_resources::ActionOutput,
    };
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    #[derive(serde::Deserialize)]
    struct Evidence {
        weapons: Vec<(u32, u16, i32, i32, i32)>,
    }
    let samples: Evidence = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/fighter-suplex.json"
    ))?)?;
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = Document::for_job(&a, 1)?;
    let mut p = fighter(&a, true)?;
    let base = p.runtime.attributes.clone();
    let mut weapon_powers = std::collections::BTreeSet::new();
    assert_eq!(samples.weapons.len(), 12);
    for (id, durability, normal, suplex, raised) in samples.weapons {
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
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
        p.change_weapon(&a, &doc, eq.weapon_index()?)?;
        eq.install_attacks(&mut p.runtime.resources);
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        p.runtime.attributes = base.clone();
        eq.apply(&mut p.runtime.attributes)?;
        p.refresh_attributes()?;
        let stats = &p.runtime.resources.attributes;
        assert_eq!(
            [stats.attack_speed, stats.jump_attack_speed],
            [normal, suplex],
            "{id} {durability}"
        );
        if durability != 0 {
            weapon_powers.insert(p.runtime.attributes.weapon_attack[0].integer());
        }
        p.runtime.resources.outputs.clear();
        p.receive_state(&request(
            CharacterState::for_job(FighterState::TryGrab),
            vec![ID],
        ))?;
        let res = &mut p.runtime.resources;
        res.motions.advance(res.now_ms)?;
        assert_eq!(p.runtime.movement.rate_sources, [1, 3]);
        assert_eq!(
            res.motions.getCurrentAnimation().unwrap().1.speed_percent,
            animation_speed_percent(suplex)
        );
        assert!(
            res.motions
                .current_path()
                .unwrap()
                .to_ascii_lowercase()
                .ends_with("trysuplex.ani")
        );
        assert!(!res.motions.current_attack_boxes().is_empty());
        assert!(!res.motions.attack.has_damage());
        let value = p.runtime.attributes.get("[attack speed]")?;
        p.runtime
            .attributes
            .set_multiplier("[attack speed]", value.multiplier + 0.125)?;
        p.refresh_attributes()?;
        confirm(&mut p)?;
        let res = &p.runtime.resources;
        assert_eq!(p.runtime.movement.rate_sources, [1, 3]);
        assert_eq!(
            res.motions.getCurrentAnimation().unwrap().1.speed_percent,
            animation_speed_percent(raised)
        );
        assert!(
            res.motions
                .current_path()
                .unwrap()
                .to_ascii_lowercase()
                .ends_with("/suplex.ani")
        );
        let atk = &res.motions.attack;
        assert!(atk.weapon_damage_apply);
        assert_eq!(atk.hit_sound(false), "SUPLEX_HIT");
        assert_eq!(atk.damage_bonus, 35);
        for sound in ["FT_HOLD", "FT_SUPLEX", "G_SUPLEX_START", "HOLD"] {
            assert!(
                res.outputs
                    .iter()
                    .any(|v| matches!(v, ActionOutput::SoundResource(s) if s == sound))
            );
        }
        assert_eq!(
            wave_damage(&p.runtime, &mut p.skill_environment.modifier),
            233
        );
    }
    assert!(weapon_powers.len() > 1);
    Ok(())
}

/// 检查试探超时、伪造第二段、抓取中断与换房解绑。
#[test]
fn fighter_suplex_miss_and_interrupt() -> Result<()> {
    let a = archive()?;
    let mut p = fighter(&a, true)?;
    let mp = p.usage.mp.value;
    let forced = request(
        CharacterState::for_job(FighterState::Suplex),
        vec![KEY as i32, 0],
    );
    assert!(p.receive_state(&forced).is_err());
    frame(&mut p, 1, true)?;
    assert!(p.usage.mp.value < mp);
    assert_eq!(
        p.runtime.action.state.job::<FighterState>(),
        Some(FighterState::TryGrab)
    );
    assert!(p.receive_state(&forced).is_err());
    frame(&mut p, 300, false)?;
    assert_eq!(
        p.runtime.action.state.job::<FighterState>(),
        Some(FighterState::TryGrab)
    );
    frame(&mut p, 301, false)?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.runtime.damage_box_enabled);
    let path = "map/lorien/s2.map";
    let map = CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    let mut t = fighter(&a, true)?;
    t.runtime.network_identity = Some(TARGET);
    p.receive_state(&request(
        CharacterState::for_job(FighterState::TryGrab),
        vec![ID],
    ))?;
    confirm(&mut p)?;
    assert!(p.receive_state(&forced).is_err());
    assert!(p.sync_target_with(&mut t, KEY, &map, None)?.is_none());
    assert_eq!(t.runtime.action.state, CharacterState::Down);
    assert!(!Grab::eligible(&t.runtime));
    assert_eq!(t.runtime.skill_effects.grab_guard.strong_count(), 1);
    p.receive_state(&request(CharacterState::Standing, vec![]))?;
    assert!(p.sync_target_with(&mut t, KEY, &map, None)?.is_none());
    assert_eq!(t.runtime.action.state, CharacterState::Damage);
    assert_eq!(t.runtime.skill_effects.grab_guard.strong_count(), 0);
    assert!(!p.runtime.damage_box_enabled);
    frame(&mut p, 801, false)?;
    assert!(p.runtime.damage_box_enabled);
    p.receive_state(&request(
        CharacterState::for_job(FighterState::TryGrab),
        vec![ID],
    ))?;
    confirm(&mut p)?;
    p.leave_room_objects(802)?;
    assert_eq!(p.grab_target(), None);
    assert!(p.objects.instances.is_empty());
    assert!(p.direct_contact(TARGET, 300).is_none());
    Ok(())
}

/// 受体在落地前从活动表注销。允许零排除项，不能用旧身份继续直击，也不能伪造正常分支。
#[test]
fn fighter_suplex_target_removed() -> Result<()> {
    let a = archive()?;
    let mut p = fighter(&a, true)?;
    let mut peer = fighter(&a, false)?;
    frame(&mut p, 1, true)?;
    confirm(&mut p)?;
    peer.receive_state(&request(
        CharacterState::for_job(FighterState::TryGrab),
        vec![ID],
    ))?;
    assert!(peer.bind_peer_grab(TARGET, 23));
    peer.receive_state(&request(
        CharacterState::for_job(FighterState::Suplex),
        vec![KEY as i32, 0],
    ))?;
    p.check_grab_target(&[]);
    assert!(p.grab_target().is_none());
    let mut messages = Vec::new();
    for t in (11..2001).step_by(10) {
        frame(&mut p, t, false)?;
        assert!(p.direct_contact(TARGET, 299).is_none());
        p.objects.publish_creations(0, &mut messages)?;
        if !messages.is_empty() {
            break;
        }
    }
    assert_eq!(messages.len(), 1);
    let packet = StationaryObjectPacket::<2>::decode_body(&messages[0].body)?;
    assert_eq!(packet.data, [0; 2]);
    assert!(!peer.receive_skill_object(packet.clone(), 0, 1)?);
    peer.check_grab_target(&[]);
    assert!(peer.receive_skill_object(packet, 0, 1)?);
    for actor in [&mut p, &mut peer] {
        assert!(!actor.objects.instances[0].excludes_target(TARGET));
        assert!(
            !actor
                .objects
                .outputs
                .iter()
                .any(|o| matches!(o.3, crate::action::Command::Particle(..)))
        );
    }
    Ok(())
}

/// 两个方向的主体单次直击、冲击波排除、错误身份拒收、独立尘土和两端自然回收。
#[test]
fn fighter_suplex_peer_lifecycle() -> Result<()> {
    let a = archive()?;
    for right in [false, true] {
        let mut p = fighter(&a, true)?;
        let mut peer = fighter(&a, false)?;
        let direction = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        for actor in [&mut p, &mut peer] {
            actor.runtime.resources.facing = direction;
            actor.runtime.resources.worn_ids[11] = if right { 0x2a7c } else { 0 };
            actor.particles.quality = 2;
        }
        frame(&mut p, 1, true)?;
        confirm(&mut p)?;
        peer.receive_state(&request(
            CharacterState::for_job(FighterState::TryGrab),
            vec![ID],
        ))?;
        assert!(peer.bind_peer_grab(TARGET, 23));
        peer.receive_state(&request(
            CharacterState::for_job(FighterState::Suplex),
            vec![KEY as i32, 0],
        ))?;
        let mut messages = Vec::new();
        let mut direct = 0;
        for t in (11..2001).step_by(10) {
            frame(&mut p, t, false)?;
            if p.direct_contact(TARGET, 299).is_some() {
                direct += 1;
            }
            p.objects.publish_creations(0, &mut messages)?;
            if !messages.is_empty() {
                break;
            }
        }
        assert_eq!(direct, 1);
        assert_eq!(messages.len(), 1);
        assert!(p.direct_contact(TARGET, 299).is_none());
        assert!(peer.receive_direct(TARGET));
        assert!(!peer.receive_direct(TARGET));
        let packet = StationaryObjectPacket::<6>::decode_body(&messages[0].body)?;
        assert_eq!(packet.data, excluded(KEY));
        assert_eq!(packet.parameter, if right { 267 } else { 233 });
        assert_eq!(packet.position, [if right { 353 } else { 447 }, 300, 0]);
        let mut bad = packet.clone();
        bad.data[5] ^= 1;
        assert!(!peer.receive_skill_object(bad, 0, 1)?);
        assert!(!peer.receive_skill_object(packet.clone(), 1, 1)?);
        assert!(peer.receive_skill_object(packet.clone(), 0, 1)?);
        assert!(!peer.receive_skill_object(packet, 0, 1)?);
        for actor in [&mut p, &mut peer] {
            let now = actor.runtime.resources.now_ms;
            let pos = actor.runtime.position();
            let object = &actor.objects.instances[0];
            assert_eq!(object.definition.index, u32::from(SHOCK));
            assert_eq!(object.animation.as_ref().unwrap().flip_type, Some(3));
            assert!(object.excludes_target(TARGET));
            assert!(!object.excludes_target([TARGET[0], TARGET[1] + 1]));
            assert_eq!(
                object.attack.as_ref().unwrap().damage,
                if right { 267. } else { 233. }
            );
            actor.objects.advance(now + 1, pos, true)?;
            actor.objects.advance(now + 2, pos, true)?;
            if actor.runtime.controlling {
                let expected = [if right { 355 } else { 445 }, 299, 0];
                assert!(actor.objects.outputs.iter().any(|(_, point, _, command)| {
                    *point == expected
                        && matches!(command, crate::action::Command::Particle(path, _)
                        if path == actor.runtime.resources.surface.landing_particle(true))
                }));
            }
            actor.particles.advance(&a, &mut actor.objects, now + 2)?;
            actor.particles.advance(&a, &mut actor.objects, now + 3)?;
            assert_eq!(
                actor
                    .objects
                    .effects
                    .iter()
                    .filter(|e| e.path.ends_with("suplexdust.ani"))
                    .count(),
                1
            );
            for dt in (10..=2000).step_by(10) {
                actor.objects.advance(now + dt, pos, true)?;
                actor.particles.advance(&a, &mut actor.objects, now + dt)?;
            }
            assert!(actor.objects.instances.is_empty());
            assert!(actor.objects.effects.is_empty());
            assert!(actor.particles.particles.is_empty());
        }
    }
    Ok(())
}

/// 雷霆背摔仍要求有效受体和单独 MP。验证控制端 15、观察端重放、感电四列与动画结束回收。
#[test]
fn fighter_suplex_thunder() -> Result<()> {
    let a = archive()?;
    for enough in [false, true] {
        let mut p = fighter(&a, true)?;
        let mut peer = fighter(&a, false)?;
        for actor in [&mut p, &mut peer] {
            actor.install_skills(&a, &[[9, 1], [11, 1]])?;
            actor.runtime.resources.facing = MovementDirection::Right;
            actor.receive_state(&request(
                CharacterState::for_job(FighterState::TryGrab),
                vec![ID],
            ))?;
        }
        confirm(&mut p)?;
        assert!(peer.bind_peer_grab(TARGET, 23));
        peer.receive_state(&request(
            CharacterState::for_job(FighterState::Suplex),
            vec![KEY as i32, 0],
        ))?;
        let cost =
            p.runtime.skills.skills[&11].mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
        p.usage.mp.value = if enough { cost } else { cost - 1 };
        let mut sent = Vec::new();
        for now in (10..=2000).step_by(10) {
            // 单独检查背摔落地前一刻的 MP 边界，不让自然恢复在此期间进位。
            p.runtime.regeneration.mp_fraction = 0.;
            frame(&mut p, now, false)?;
            p.objects.publish_creations(0, &mut sent)?;
            if !sent.is_empty() {
                break;
            }
        }
        assert_eq!(sent.len(), if enough { 2 } else { 1 });
        assert_eq!(p.usage.mp.value, if enough { 0 } else { cost - 1 });
        if !enough {
            continue;
        }
        let wave = StationaryObjectPacket::<6>::decode_body(&sent[0].body)?;
        let packet = StationaryObjectPacket::<35>::decode_body(&sent[1].body)?;
        assert_eq!(
            (packet.index, packet.position, packet.parameter),
            (21011, [355, 299, 0], 460)
        );
        assert_eq!(packet.data[0], 1);
        let hit = crate::passive_object::CNTemporaryHitData::decode(&packet.data[1..19])?;
        assert_eq!(hit.target, TARGET);
        assert_eq!(hit.contact.size, [0., 0., 30.]);
        assert!(!peer.receive_skill_object(packet.clone(), 0, 1)?);
        assert!(peer.receive_skill_object(wave, 0, 1)?);
        let mut bad = packet.clone();
        bad.data[19] ^= 1;
        assert!(!peer.receive_skill_object(bad, 0, 1)?);
        assert!(peer.receive_skill_object(packet.clone(), 0, 1)?);
        assert!(!peer.receive_skill_object(packet, 0, 1)?);
        for actor in [&mut p, &mut peer] {
            let now = actor.runtime.resources.now_ms;
            let o = &actor.objects.instances[1];
            let slot = &o.attack.as_ref().unwrap().active_status[0];
            assert_eq!(
                (
                    slot.probability,
                    slot.level,
                    slot.duration,
                    slot.parameters.as_slice()
                ),
                (20., 21, 4000, &[65][..])
            );
            assert_eq!(o.pending_single_contact(TARGET), actor.runtime.controlling);
            assert!(!o.excludes_target([TARGET[0], TARGET[1] + 1]));
            for dt in (10..=1600).step_by(10) {
                actor
                    .objects
                    .advance(now + dt, actor.runtime.position(), true)?;
            }
            assert!(
                actor
                    .objects
                    .instances
                    .iter()
                    .all(|o| o.dead || o.definition.index != 21011)
            );
        }
    }
    Ok(())
}

/// 6E1FD0 对 STUCK 与无伤害碰撞不破盾。两席验证 1A 去重、临时能力和 100 毫秒恢复动作。
#[test]
fn fighter_nen_flower_shield() -> Result<()> {
    use crate::combat::character_hit::{DefenseHit, HitCharacter};
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let mut p = fighter(&a, true)?;
    let mut peer = fighter(&a, false)?;
    for actor in [&mut p, &mut peer] {
        actor.install_skills(&a, &[[72, 1]])?;
        actor.update(1, &Default::default(), None)?;
        assert!(
            actor
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("nenshield/stay1.ani"))
        );
    }
    let mut attack = crate::attack::AttackInfo::default();
    attack.weapon_damage_apply = false;
    let empty = attack.clone();
    attack.damage = 100.;
    for (atk, stuck) in [
        (&empty, false),
        (&attack, true),
        (&attack, false),
        (&attack, false),
    ] {
        let fresh = p.objects.effects.is_empty();
        let hit = DefenseHit {
            attack: atk,
            direction: MovementDirection::Left,
            contact: CollisionBox::from_bounds([400, 300, 0, 1, 1, 1]),
            stuck,
            seed: Some(1),
            attacker_flags: 1,
        };
        p.before_defense(hit)?;
        let expected = if fresh && atk.has_damage() && !stuck {
            0
        } else {
            100
        };
        assert_eq!(p.defense_against(1, atk)?.damage_percent, expected);
        p.after_defense(TARGET)?;
    }
    assert_eq!(p.objects.effects.len(), 2);
    let messages = p.take_nen_notifications();
    assert_eq!(messages.len(), 1);
    let packet = SkillEffectPacket::<1>::decode_body(&messages[0].body)?;
    assert_eq!((packet.skill, packet.data), (72, [0]));
    assert!(peer.receive_skill_effect(packet)?);
    assert!(peer.receive_skill_effect(packet)?);
    assert_eq!(peer.objects.effects.len(), 2);
    let (_, remaining, changes) = p
        .runtime
        .common_skills
        .timed_statuses(1)
        .find(|(skill, _, _)| *skill == 72)
        .unwrap();
    assert_eq!(remaining, 20000);
    assert_eq!(
        changes
            .iter()
            .map(|c| (c.kind, c.value))
            .collect::<Vec<_>>(),
        [(1, 10.), (12, 1.), (11, 1.)]
    );
    // 6E21F8 的第三实参为零。1A 只重放破裂，属性登记来自本机的受击回调。
    p.disenchant()?;
    let rows = p.runtime.status_changes(2)
        .map(|(c, left, id)| (c.kind, c.percent, left, id))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [(1, false), (12, true), (11, true)]
            .map(|(kind, percent)| (kind, percent, Some(19999), Some(72)))
    );
    assert_eq!(peer.runtime.status_changes(2).count(), 0);
    assert_eq!(p.runtime.status_changes(20001).count(), 0);
    for actor in [&mut p, &mut peer] {
        actor.runtime.resources.now_ms = 359901;
        actor.advance_nen_flower()?;
        assert!(
            actor
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("nenshield/bloom1.ani"))
        );
        actor.runtime.resources.now_ms = 360001;
        actor.advance_nen_flower()?;
    }
    let restored = SkillEffectPacket::<1>::decode_body(&p.take_nen_notifications()[0].body)?;
    assert_eq!(restored.data, [1]);
    assert!(peer.receive_skill_effect(restored)?);
    assert!(
        peer.effects
            .animations
            .iter()
            .any(|e| e.attached && e.path.ends_with("nenshield/stay1.ani"))
    );
    Ok(())
}
