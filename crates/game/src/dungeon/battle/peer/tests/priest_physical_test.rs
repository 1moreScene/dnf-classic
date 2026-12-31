//! 洛兰真实怪物的虎袭抓取、释放与 13、15 先后顺序。
use super::*;
use crate::{character::StateRequest, jobs::priest::PriestState};
use dnf_protocol::peer::StationaryObjectPacket;

/// 75E805 四段状态参数原样进入职业状态二十五。
fn stage(p: &mut PlayerCharacter, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(PriestState::Smasher),
        arguments,
        priority: 4,
        sent: true,
    })
}

/// 角色控制端和怪物控制端分别回放相同动作，只有怪物控制席能生成 24031。
#[test]
fn priest_physical_cross_seat_grab() -> Result<()> {
    let (a, room, mut host, party) = fixture()?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let map = &room.collision;
    let target = host.monsters[0].identity();
    let key = u32::from(target[0]) << 16 | u32::from(target[1]);
    let owner = [0x111, 22];
    let mut local = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 0)?;
    let mut remote = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 0)?;
    for (b, p, controls) in [
        (&mut guest, &mut local, true),
        (&mut host, &mut remote, false),
    ] {
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = controls;
        p.objects.install_scene(owner, !controls, [].into());
        p.install_skills(&a, &[[8, 1]])?;
        p.update(0, &Default::default(), None)?;
        p.runtime.resources.facing = MovementDirection::Right;
        let m = &mut b.monsters[0];
        m.animation.advance(0)?;
        assert_eq!(m.master(), Some(11));
        stage(p, vec![0])?;
        assert!(p.probing_grab());
        let attack = p.runtime.resources.motions.attack.clone();
        let bounds = crate::collision::CollisionBox::from_bounds([320, 100, 60, 1, 1, 1]);
        m.grab_contact(p, &attack, bounds, !controls)?;
        if controls {
            p.apply_local_notifications()?;
        } else {
            assert!(p.runtime.queue.unsent().is_none());
            assert!(p.bind_peer_grab(target, 25));
            stage(p, vec![1, key as i32])?;
        }
        assert_eq!(p.grab_target(), Some(key));
        assert!(stage(p, vec![1, key as i32]).is_err());
    }
    let m = &mut host.monsters[0];
    assert!(m.sync_grab(std::iter::once(&remote), map, 10, true)?);
    m.sync_hold(10, true)?;
    assert_eq!(m.state, State::Held);
    assert!(guest.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    for (b, p, controller) in [
        (&mut guest, &mut local, false),
        (&mut host, &mut remote, true),
    ] {
        let m = &mut b.monsters[0];
        stage(p, vec![2])?;
        assert!(m.sync_grab(std::iter::once(&*p), map, 20, controller)?);
        assert!(
            p.runtime
                .resources
                .motions
                .hit_history
                .objects
                .contains(&m.hit_key())
        );
        stage(p, vec![3, 1])?;
        let s = &p.runtime.skills.skills[&8];
        assert_eq!(
            p.runtime.resources.motions.attack.damage_bonus,
            s.attack_percent(1, None) * (100 + s.static_data(8, None)) / 100 - 100
        );
        assert!(!m.sync_grab(std::iter::once(&*p), map, 30, controller)?);
        if controller {
            assert_eq!(m.state, State::Damage);
            assert_eq!(
                m.state_packet().arguments[3..],
                [s.static_data(5, None), s.static_data(6, None)]
            );
        }
    }
    let mut pool = crate::passive_object::ObjectWorld::default();
    host.summons.created.clear();
    host.resolve_smasher(&mut remote, Some(&mut pool), true, 30)?;
    host.resolve_smasher(&mut remote, Some(&mut pool), true, 30)?;
    assert_eq!(host.summons.created.len(), 3);
    let msgs = &host.summons.created;
    let release = dnf_protocol::peer::SetStatePacket::decode_body(&msgs[0].body)?;
    let hit = dnf_protocol::peer::HitPacket::decode_body(&msgs[1].body)?;
    let packet = StationaryObjectPacket::<25>::decode_body(&msgs[2].body)?;
    assert_eq!(release.state, 4);
    assert_eq!(hit.attacker, owner);
    assert_eq!(hit.target, target);
    assert!(!hit.stuck);
    assert_eq!(packet.index, 24031);
    assert_eq!(packet.owner, Some(owner));
    assert_eq!(packet.parameter, key as i32);
    assert_eq!(packet.identity[0], dnf_protocol::peer::passive_network(0));
    assert!(guest.receive_object(11, ObjectMessage::State(release), map)?);
    assert!(!guest.receive_smasher_hit(&mut local, 22, &hit)?);
    assert!(guest.receive_smasher_hit(&mut local, 11, &hit)?);
    assert!(!guest.receive_smasher_hit(&mut local, 11, &hit)?);
    let mut bad = packet.clone();
    bad.data[0] ^= 1;
    assert!(!guest.receive_smasher_body(&mut local, 0, bad, 30)?);
    assert!(!guest.receive_smasher_body(&mut local, 1, packet.clone(), 30)?);
    assert!(guest.receive_smasher_body(&mut local, 0, packet.clone(), 30)?);
    assert!(!guest.receive_smasher_body(&mut local, 0, packet, 30)?);
    for (b, p) in [(&mut guest, &mut local), (&mut host, &mut remote)] {
        let s = &p.runtime.skills.skills[&8];
        let duration = s.static_data(4, None);
        let o = &p.objects.instances[0];
        assert_eq!(
            o.attack.as_ref().unwrap().damage_bonus,
            s.attack_percent(5, None) - 100
        );
        assert!(o.history.objects.contains(&b.monsters[0].hit_key()));
        assert_eq!(o.body_target, Some(key));
        assert!(o.created_on_target_of(owner));
        assert_eq!(o.isMyControlObject(), b.roster.local == 11);
        b.monsters[0].switch(State::Waiting, 40)?;
        b.sync_body_hits(p, true, 40)?;
        assert!(p.objects.instances[0].dead);
        let mut removals = vec![];
        p.objects.publish_removals(&mut removals)?;
        p.objects.publish_removals(&mut removals)?;
        assert_eq!(removals.len(), usize::from(b.roster.local == 11));
        if let Some(msg) = removals.first() {
            assert_eq!(msg.opcode, dnf_protocol::peer::DESTROY_OBJECT);
        }
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(!p.runtime.damage_box_enabled);
        p.update(duration, &Default::default(), None)?;
        assert!(p.runtime.damage_box_enabled);
    }
    Ok(())
}

/// 五种武器和蓝拳离手均用相同的虎袭列。死亡或已注销时，不能再用旧编号生成 24031。
#[test]
fn priest_physical_character_grab() -> Result<()> {
    let (a, room, _, _) = fixture()?;
    let map = &room.collision;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let owner = [0x111, 22];
    let victim = [0x111, 11];
    let key = u32::from(victim[0]) << 16 | u32::from(victim[1]);
    let mut p = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 2)?;
    let mut t = PlayerCharacter::load_job(&a, 4, [360., 100., 0.], 0, 0, 60, 0)?;
    for (actor, id) in [(&mut p, owner), (&mut t, victim)] {
        actor.runtime.network_identity = Some(id);
        actor.objects.install_scene(id, false, [].into());
        actor.install_skills(&a, &[[8, 5]])?;
        actor.update(0, &Default::default(), None)?;
        actor.runtime.resources.facing = MovementDirection::Right;
    }
    let standing = StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 0,
        sent: true,
    };
    for i in 0..9 {
        let placed = i == 5;
        p.change_weapon(&a, &chr, i % 5)?;
        p.runtime.resources.motions.setCarryWeapon(!placed);
        p.receive_state(&standing)?;
        t.receive_state(&standing)?;
        stage(&mut p, vec![0])?;
        stage(&mut p, vec![1, key as i32])?;
        assert!(p.sync_target(&mut t, key, map)?.is_none());
        assert_eq!(t.runtime.action.state, CharacterState::Down);
        stage(&mut p, vec![2])?;
        let s = &p.runtime.skills.skills[&8];
        let dash = s.attack_percent(3, None) - 100;
        let direct = s.attack_percent(1, None) - 100;
        let body = s.attack_percent(5, None) - 100;
        assert_eq!(p.runtime.resources.motions.attack.damage_bonus, dash);
        assert!(p.sync_target(&mut t, key, map)?.is_none());
        let initial = p.objects.instances.len();
        if i == 6 {
            p.receive_state(&standing)?;
            assert!(p.sync_target(&mut t, key, map)?.is_none());
            assert_eq!(t.runtime.action.state, CharacterState::Damage);
            assert!(p.smasher_target().is_none());
        } else if i == 7 {
            p.check_grab_target(&[]);
            assert_eq!(p.grab_target(), None);
            stage(&mut p, vec![3, 0])?;
            assert!(p.sync_target(&mut t, key, map)?.is_none());
            assert!(p.smasher_target().is_none());
        } else if i == 8 {
            t.runtime.hp.dead = true;
            assert!(p.sync_target(&mut t, key, map)?.is_none());
            assert_eq!(p.grab_target(), None);
            assert!(p.smasher_target().is_none());
        } else {
            stage(&mut p, vec![3, 0])?;
            assert_eq!(p.runtime.resources.motions.attack.damage_bonus, direct);
            assert!(p.sync_target(&mut t, key, map)?.is_some());
            assert!(p.sync_target(&mut t, key, map)?.is_none());
            assert_eq!(t.runtime.action.state, CharacterState::Damage);
            let o = &p.objects.instances[initial];
            assert_eq!(o.attack.as_ref().unwrap().damage_bonus, body);
            assert_eq!(o.body_target, Some(key));
        }
        assert_eq!(p.objects.instances.len(), initial + usize::from(i < 6));
    }
    Ok(())
}

/// APC 与玩家同属 111h。虎袭对保罗的直接命中及 24031 由其管理席发出，归属仍是另一席的圣职者。
#[test]
fn priest_physical_apc_control() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HIT, SET_STATE, SetStatePacket};
    let (a, room, mut host, party) = fixture()?;
    let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    let ai = dnf_pvf::monster::ai::OperatingValues::load(&a)?;
    let scripts = std::sync::Arc::new(crate::ai_character::Scripts::load(
        &a,
        &ai,
        "aicharacter/_weresist/fighter/paul/body.aic",
        0,
    )?);
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let owner = [0x111, 22];
    let victim = [0x111, 30000];
    let key = u32::from(victim[0]) << 16 | u32::from(victim[1]);
    let mut local = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 0)?;
    let mut remote = PlayerCharacter::load_job(&a, 4, [320., 100., 0.], 0, 0, 60, 0)?;
    let mut controller = PlayerCharacter::load_job(&a, 4, [220., 100., 0.], 0, 0, 60, 0)?;
    controller.runtime.network_identity = Some([0x111, 11]);
    controller
        .objects
        .install_scene([0x111, 11], false, [].into());
    for (b, p, actor) in [(&mut host, &mut remote, 11), (&mut guest, &mut local, 22)] {
        b.monsters.clear();
        let info = dnf_protocol::dungeon::MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: victim[1],
            monster_index: 5606,
            monster_level: scripts.character.profile.identity.level,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        b.apcs.push(Apc::from_scripts(
            &a,
            &catalog,
            &rules,
            scripts.clone(),
            info,
            [360, 100, 0],
            100,
            0,
        )?);
        b.install_control(actor, Some(party.clone()), 0);
        b.apcs[0].player.update(0, &Default::default(), None)?;
        assert_eq!(b.apcs[0].master, Some(11));
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = actor == 22;
        p.objects.install_scene(owner, actor != 22, [].into());
        p.install_skills(&a, &[[8, 3]])?;
        p.update(0, &Default::default(), None)?;
        p.runtime.resources.facing = MovementDirection::Right;
        stage(p, vec![0])?;
        stage(p, vec![1, key as i32])?;
        assert!(b.apcs[0].sync_grab(p, &room.collision, true)?.is_none());
        stage(p, vec![2])?;
    }
    let held = host.apcs[0].outgoing.pop().context("missing held")?;
    assert_eq!(held.opcode, SET_STATE);
    let state = SetStatePacket::decode_body(&held.body)?;
    assert_eq!(state.state, 9);
    assert!(guest.receive_object(11, ObjectMessage::State(state), &room.collision)?);
    for (b, p) in [(&mut host, &mut remote), (&mut guest, &mut local)] {
        assert!(b.apcs[0].sync_grab(p, &room.collision, true)?.is_none());
        stage(p, vec![3, 0])?;
    }
    assert!(
        guest.apcs[0]
            .sync_grab(&mut local, &room.collision, true)?
            .is_none()
    );
    let bounds = host.apcs[0]
        .sync_grab(&mut remote, &room.collision, true)?
        .context("missing controlled contact")?;
    assert!(
        host.apcs[0]
            .sync_grab(&mut remote, &room.collision, true)?
            .is_none()
    );
    let packet =
        crate::global::network::SendHitObjectPacketWithNoStuck(&mut remote, owner, victim, bounds);
    host.hits.push(packet.clone());
    host.publish_smasher_apcs(&mut controller, std::iter::once(&mut remote), 0, 20)?;
    host.publish_smasher_apcs(&mut controller, std::iter::once(&mut remote), 0, 20)?;
    let mut delivered = vec![];
    host.collect_peer([0x111, 11], [0; 2], 20, &mut delivered)?;
    let mut order = vec![];
    for msg in delivered {
        match msg.opcode {
            SET_STATE => {
                let state = SetStatePacket::decode_body(&msg.body)?;
                if state.state == 4 {
                    assert!(guest.receive_object(
                        11,
                        ObjectMessage::State(state),
                        &room.collision
                    )?);
                    order.push(SET_STATE);
                }
            }
            HIT => {
                assert!(local.receive_smasher_direct(&packet));
                assert!(!local.receive_smasher_direct(&packet));
                order.push(HIT);
            }
            CREATE_PASSIVE_OBJECT => {
                let body = StationaryObjectPacket::<25>::decode_body(&msg.body)?;
                assert_eq!(body.owner, Some(owner));
                assert_eq!(body.parameter, key as i32);
                assert!(guest.receive_smasher_character(
                    std::iter::once(&mut local),
                    0,
                    body,
                    20
                )?);
                order.push(CREATE_PASSIVE_OBJECT);
            }
            _ => {}
        }
    }
    assert_eq!(order, vec![SET_STATE, HIT, CREATE_PASSIVE_OBJECT]);
    assert_eq!(local.objects.instances.len(), 1);
    Ok(())
}
