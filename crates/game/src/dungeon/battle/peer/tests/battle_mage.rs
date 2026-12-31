//! 真实房间的角色和怪物共用控制端抓取及 HP 改写顺序。
use super::*;
use crate::{character::StateRequest, collision::CollisionBox, jobs::mage::MageState};

/// 进入试探后，沿正式接触入口确认该房间分配的怪物身份。
fn touch(p: &mut PlayerCharacter, m: &mut Monster, skill: u8) -> Result<()> {
    let state = CharacterState::for_job(if skill == 65 {
        MageState::PokeThrow
    } else {
        MageState::DragonSpear
    });
    p.receive_state(&StateRequest {
        state,
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let b = CollisionBox::from_bounds([355, 100, 10, 1, 1, 1]);
    p.mage_melee_contact(b, m.position(), Some(m.identity()))?;
    p.grab_contact(m.identity(), b);
    p.apply_local_notifications()
}

/// 737048 命中表包含不可抓取者。745405 读的是确认时的位置，夹持偏移不能盖过远端的其他受体。
#[test]
fn battle_mage_spear_targets() -> Result<()> {
    let (a, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let m = &mut battle.monsters[0];
    m.animation.advance(0)?;
    for sign in [1, -1] {
        let owner = [0x111, 11];
        let mut p = PlayerCharacter::load_job(&a, 3, [600., 100., 0.], 1, 0, 60, 3)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.resources.facing = if sign > 0 {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        p.install_skills(&a, &[[69, 1]])?;
        touch(&mut p, m, 69)?;
        let mut close = m.object_candidate().context("missing candidate")?;
        close.position[0] = 600 + sign * 313;
        let mut far = close.clone();
        let id = [m.identity()[0], m.identity()[1] + 1];
        far.network = Some(id);
        far.key = crate::action::Key::Monster(id);
        far.position[0] = 600 + sign * 373;
        p.mage_melee_contact(
            CollisionBox::from_bounds([0; 6]),
            [600 + sign * 95, 100, 0],
            Some(id),
        )?;
        p.objects
            .install_scene(owner, false, vec![close, far].into());
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::DragonSpear),
            arguments: vec![1],
            priority: 1,
            sent: true,
        })?;
        let layers = p
            .effects
            .animations
            .iter()
            .filter(|layer| layer.attached && layer.path.contains("/dragonspear/chaser"))
            .collect::<Vec<_>>();
        assert_eq!(layers.len(), 14);
        assert!(layers.iter().all(|layer| layer.offset == [373, -43]));
    }
    Ok(())
}

/// 怪物状态九和旋转由实际受体读取，圆舞棍的直击与波分开，并且只对本次受体解抓一次。
#[test]
fn battle_mage_monster_poke() -> Result<()> {
    let (a, room, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut p = PlayerCharacter::load_job(&a, 3, [320., 100., 0.], 1, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(&a, &[[65, 1]])?;
    let m = &mut battle.monsters[0];
    m.animation.advance(0)?;
    touch(&mut p, m, 65)?;
    let mut tilted = false;
    let mut direct = 0;
    for now in (10..=2000).step_by(10) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        let held = m.sync_grab(std::iter::once(&p), &room.collision, now, true)?;
        m.sync_hold(now, true)?;
        if !held {
            break;
        }
        assert_eq!(m.state, State::Held);
        tilted |= m.animation.rotation > 1.;
        if p.direct_contact(m.identity(), m.position()[1]).is_some() {
            direct += 1;
        }
    }
    assert_eq!(direct, 1);
    assert!(tilted);
    assert!(m.held.is_none());
    assert_eq!(m.state, State::Damage);
    assert_eq!(m.animation.rotation, 0.);
    let wave = p
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 23028)
        .context("missing wave")?;
    assert!(wave.history.objects.contains(&m.hit_key()) || wave.excludes_target(m.identity()));
    Ok(())
}
/// 5D7EA0 首次致死后同一次附着期间连回血也只能保留一点，切到尾段才进入普通死亡和归属。
#[test]
fn battle_mage_monster_spear() -> Result<()> {
    let (a, room, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut p = PlayerCharacter::load_job(&a, 3, [320., 100., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(&a, &[[69, 1]])?;
    let m = &mut battle.monsters[0];
    m.animation.advance(0)?;
    touch(&mut p, m, 69)?;
    assert!(m.sync_grab(std::iter::once(&p), &room.collision, 0, true)?);
    m.sync_hold(0, true)?;
    assert_eq!(m.state, State::Held);
    assert_eq!(m.state_packet().arguments, [0, 0]);
    m.assign_act_hp(0, 10)?;
    assert_eq!(m.hp, 1);
    m.assign_act_hp(500, 20)?;
    assert_eq!(m.hp, 1);
    for stage in [1, 2] {
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(MageState::DragonSpear),
            arguments: vec![stage],
            priority: 1,
            sent: true,
        })?;
        assert_eq!(
            m.sync_grab(std::iter::once(&p), &room.collision, 20 + stage, true)?,
            stage == 1
        );
    }
    assert!(m.held.is_none());
    assert_eq!(m.hp, 0);
    Ok(())
}

/// 煌龙偃月命中按 +310，撤销时才检查 +30C(1)，两次取到的可抓取标志可以不同。
#[test]
fn battle_mage_spear_release_gate() -> Result<()> {
    for hp in [100_000, 1] {
        spear_contact(hp)?;
    }
    Ok(())
}

/// 13 本身可能打出致死伤害，不能等下一次房间更新再开始拦截 HP 请求。
fn spear_contact(hp: i32) -> Result<()> {
    let (a, room, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let mut p = PlayerCharacter::load_job(&a, 3, [320., 100., 0.], 1, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(&a, &[[69, 1]])?;
    let m = &mut battle.monsters[0];
    m.animation.advance(0)?;
    m.hp = hp;
    crate::global::state::SetGrabable(&mut m.grab_disabled, false);
    assert!(!m.eligible_for_grab() && m.has_damage_box());
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(MageState::DragonSpear),
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let packet = crate::global::network::SendHitObjectPacket(
        &mut p,
        [0x111, 11],
        m.identity(),
        CollisionBox::from_bounds([355, 100, 10, 1, 1, 1]),
        false,
    );
    assert!(m.receive_attack(
        &mut p,
        &packet,
        true,
        &battle.rules,
        &mut battle.effects,
        None
    )?);
    assert!(m.hp > 0, "initial HP {hp}");
    assert!(p.holds_target((u32::from(m.identity()[0]) << 16) | u32::from(m.identity()[1])));
    assert!(m.has_damage_box());
    assert!(m.sync_grab(std::iter::once(&p), &room.collision, 1, true)?);
    m.sync_hold(1, true)?;
    assert_eq!(m.state, State::Held);
    assert!(!m.sync_grab(std::iter::empty(), &room.collision, 2, true)?);
    if hp == 1 {
        assert_eq!(m.hp, 0);
    } else {
        assert_eq!(m.state, State::Waiting);
    }
    assert!(m.held.is_none());
    Ok(())
}

/// 起手坐标来自当前房间，蓄力中断时改变了角色位置则按公共 +C0 搜索范围决定回退位置。
#[test]
fn battle_mage_strength_release_position() -> Result<()> {
    let (a, room, battle, _) = fixture()?;
    let origin = battle.monsters[0].position();
    let mut p = PlayerCharacter::load_job(&a, 3, origin.map(|x| x as f32), 0, 0, 60, 3)?;
    p.install_skills(&a, &[[68, 1]])?;
    let start = StateRequest {
        state: CharacterState::for_job(MageState::HandStrike),
        arguments: vec![0, 68],
        priority: 1,
        sent: true,
    };
    let cancel = StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 1,
        sent: true,
    };
    p.receive_state_on_map(&start, &room.collision)?;
    p.runtime.physics.axes[0].position = -2000.;
    p.receive_state_on_map(&cancel, &room.collision)?;
    assert_eq!(p.runtime.position(), origin);
    Ok(())
}

/// 用实际快捷键、连按和蓄力经过装备层判交、13 命中、0C 生命、物件回收推进双席，不手工登记命中。
#[test]
fn battle_mage_room_replay() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use crate::input::BindingInputContext;
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HitPacket, SET_STATE,
        SetStatePacket,
    };
    use dnf_protocol::player::EquippedItem;
    let (a, maps) = antberr_archive();
    let rules = EquipmentRules::load(a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(a)?;
    for id in [65, 69, 13, 66, 68] {
        let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 60)?;
        let mut guest = Battle::load(a, maps, &room, false, 0)?;
        host.install_control(11, Some(group), 0);
        guest.install_control(22, Some(group), 0);
        let [x, y, _] = host.monsters[0].position();
        let initial = host.monsters[0].hp;
        let mut hp_changes = 0;
        let owner = [0x111, 11];
        let mut players = Vec::new();
        let gear = rules.collect(
            a,
            &catalog,
            3,
            &[EquippedItem {
                slot: 9,
                id: 33023,
                durability: 10,
                additional: 0,
                attribute: 0,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            }],
        )?;
        for (b, local) in [(&mut host, true), (&mut guest, false)] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.next_think = 10000;
            assert_eq!(initial, m.hp);
            m.animation.advance(0)?;
            let mut p = PlayerCharacter::load_job(
                a,
                3,
                [(x - 100) as f32, y as f32, 0.],
                gear.weapon_index()?,
                0,
                60,
                3,
            )?;
            p.runtime.network_identity = Some(owner);
            p.skill_environment.network_identity = Some(owner);
            p.objects.install_scene(owner, !local, Arc::from([]));
            p.install_skills(a, &[[id, 1]])?;
            p.runtime.skill_input.entries[0] = Some(id.into());
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 10,
                    ..Default::default()
                });
            gear.install_attacks(&mut p.runtime.resources);
            gear.install_modifiers(&mut p.skill_environment.modifier);
            gear.install_motion_layers(a, &catalog, &mut p.runtime.resources)?;
            p.runtime.resources.facing = MovementDirection::Right;
            p.update(0, &Default::default(), None)?;
            p.runtime.controlling = local;
            p.runtime.physics.locally_controlled = local;
            p.runtime.damage.clock = || 0;
            players.push(p);
        }
        let [p, copy] = players.as_mut_slice() else {
            unreachable!()
        };
        let other = actor(a, 22, [x - 150, y, 0])?;
        let mut binding = BindingInputContext::default();
        let mut held = false;
        let mut hits = vec![];
        let mut created = vec![];
        let mut removed = vec![];
        let mut states = vec![];
        let map = &room.collision;
        for now in (1..=5001).step_by(10) {
            binding.primary.set_key(
                p.skill_environment.bindings.shortcuts[0],
                now == 1 || id == 68 && now <= 2001 || id == 66 && now % 80 == 1,
            );
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut binding, &mut p.runtime, true);
            p.update(now, &keys, Some(map))?;
            copy.update(now, &Default::default(), Some(map))?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            p.objects.publish_creations(0, &mut out)?;
            for msg in out.drain(..) {
                match msg.opcode {
                    dnf_protocol::peer::CHANGE_SKILL_EFFECT if id == 66 => {
                        assert!(copy.receive_mage_effect(
                            dnf_protocol::peer::SkillEffectPacket::<2>::decode_body(&msg.body)?
                        )?);
                    }
                    SET_STATE => {
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        states.push((packet.state, packet.arguments.clone()));
                        assert!(copy.receive_object(
                            ObjectMessage::State(packet),
                            0,
                            map,
                            &mut None
                        )?);
                    }
                    CREATE_PASSIVE_OBJECT => {
                        assert!(copy.receive_mage_stationary_body(&msg.body, 0, now)?);
                        created.push(
                            copy.objects
                                .instances
                                .last()
                                .unwrap()
                                .network_identity()
                                .unwrap(),
                        );
                    }
                    _ => {}
                }
            }
            // 排除随机 STUCK，保留该次实际攻击表、受击姿态和网络乱序保护。
            p.runtime.attributes.stuck_on_attack = -1000.;
            for who in [&mut *p, &mut *copy] {
                who.objects
                    .advance_on_map(now, who.runtime.position(), true, Some(map))?;
                who.particles.advance(a, &mut who.objects, now)?;
            }
            host.update(p, map, now, &[&other])?;
            if host.monsters[0].state == State::Held {
                assert!(
                    host.monsters[0].animation.current_frame().is_some(),
                    "missing held animation at {now}"
                );
            }
            held |= host.monsters[0].state == State::Held;
            host.collect_peer(owner, [0; 2], now, &mut out)?;
            p.objects.publish_removals(&mut out)?;
            for msg in out {
                match msg.opcode {
                    SET_HP => {
                        let packet = dnf_protocol::peer::HpPacket::decode_body(&msg.body)?;
                        if packet.identity == guest.monsters[0].identity() {
                            hp_changes += usize::from(packet.requested < guest.monsters[0].hp);
                            assert!(guest.receive_object(11, ObjectMessage::Hp(packet), map)?);
                        }
                    }
                    HIT => {
                        let packet = HitPacket::decode_body(&msg.body)?;
                        hits.push(packet.attacker);
                        let previous = guest.monsters[0].hp;
                        assert!(
                            guest.receive_hit(copy, packet.clone())?,
                            "{id} {now} {states:?}"
                        );
                        assert!(!guest.receive_hit(copy, packet)?);
                        assert_eq!(previous, guest.monsters[0].hp, "13 不得在观察席重复扣血");
                    }
                    DESTROY_OBJECT => {
                        let uid = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        if created.contains(&uid) {
                            removed.push(uid);
                            copy.objects.receive_destroy(uid)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(
            held,
            matches!(id, 65 | 69),
            "skill={id} states={states:?} hits={hits:?}"
        );
        assert!(
            host.monsters[0].hp < initial,
            "no damage id={id}, states={states:?}, hits={hits:?} created={created:?}, removed={removed:?}"
        );
        assert_eq!(guest.monsters[0].hp, host.monsters[0].hp, "{id}");
        assert!(hp_changes > 0);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(host.monsters[0].held.is_none());
        if id == 65 {
            assert_eq!(hits, [owner, owner]);
            assert_eq!(created.len(), 1);
        } else if id == 69 {
            assert_eq!(created.len(), 8);
            assert_eq!(hits.first(), Some(&owner));
            assert!(hits.iter().any(|h| created.contains(h)), "{hits:?}");
        } else {
            assert!(created.is_empty());
            assert!(hits.iter().all(|&h| h == owner));
            assert!(
                if id == 66 {
                    hits.len() > 1
                } else {
                    hits.len() == 1
                },
                "{id}: {hits:?}"
            );
        }
        created.sort();
        removed.sort();
        assert_eq!(created, removed, "skill={id}");
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}
