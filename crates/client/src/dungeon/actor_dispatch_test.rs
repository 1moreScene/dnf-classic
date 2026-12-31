use super::*;
use dnf_game::character::{
    StateRequest, casting::Casting, movement::MovementDirection, state::CharacterState,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HP_DAMAGE, ObjectMessage,
    SET_STATE, SetStatePacket,
};

/// 固定原两次 13h 的命中时机。创建、动作切换和子物件编号仍由实际的 05、15、17 建立。
fn cast(source: &mut PlayerCharacter, remote: &mut PlayerCharacter, now: i32) -> Result<()> {
    for caster in [source, remote] {
        caster.runtime.resources.now_ms = now;
        caster.runtime.resources.facing = MovementDirection::Right;
        for (axis, x) in caster.runtime.physics.axes.iter_mut().zip([180., 60., 0.]) {
            axis.position = x;
            axis.velocity = 0.;
        }
        let skill = &caster.runtime.skills.skills[&98];
        let args = Casting::arguments(
            98,
            skill.casting_time(&mut caster.skill_environment),
            skill.static_data(0, Some(&mut caster.skill_environment)),
            1,
        );
        for arguments in [args.to_vec(), vec![1]] {
            caster.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
    }
    Ok(())
}

/// 两端只交换技能自身的真实创建和状态消息，命中框出现后再走对应角色回调。
fn advance(source: &mut PlayerCharacter, remote: &mut PlayerCharacter, now: i32) -> Result<()> {
    for p in [&mut *source, &mut *remote] {
        p.runtime.resources.now_ms = now;
        p.objects.advance(now, [0; 3], true)?;
    }
    let mut out = Vec::new();
    source.objects.publish_creations(1, &mut out)?;
    source.objects.publish_removals(&mut out)?;
    for msg in out {
        match msg.opcode {
            CREATE_PASSIVE_OBJECT => assert!(remote.receive_emp_storm(&msg.body, 1, now)?),
            SET_STATE => remote
                .objects
                .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?,
            DESTROY_OBJECT => remote
                .objects
                .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?,
            _ => continue,
        }
    }
    Ok(())
}

/// 两份独立的队伍地图或决斗场。第 1 席是施放者，第 0 席控制受体。
fn replay(duel: bool) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let start = 41000;
    let mut room = |id| -> Result<(DungeonScene, ActiveCharacter)> {
        let (mut room, mut local) = if duel {
            use dnf_protocol::pvp::{EMPTY, OPEN};
            let mut roster = [(EMPTY, OPEN); 8];
            roster[0] = (9, 2);
            roster[1] = (10, 1);
            let (mut room, mut local, _) = pvp::team_render::setup_players(
                &mut assets,
                roster,
                &maps,
                50025,
                id,
                Some((10, 5, 0x14, vec![[57, 5], [98, 1], [99, 1]])),
            )?;
            room.pvp.as_mut().unwrap().update_clock(
                start,
                &room.combat.finale,
                &mut Default::default(),
                &mut local.player,
            )?;
            (room, local)
        } else {
            let (mut room, mut local) = equipment::tests::party_room(&mut assets, id, 0)?;
            room.combat.battle.monsters.clear();
            assets.mount("dungeon-noirpera-apc-resources.json")?;
            room.fixture_apc(&mut assets, &maps, 1301, 0)?;
            let a = &mut room.combat.battle.apcs[0];
            assert_eq!(a.master, Some(9));
            a.team = 100;
            let caster = if id == 10 {
                &mut local.player
            } else {
                &mut room.others[0].active.player
            };
            *caster = PlayerCharacter::load_job(&assets.pvf, 5, [180., 60., 0.], 0, 0, 60, 4)?;
            caster.install_skills(&assets.pvf, &[[57, 5], [98, 1], [99, 1]])?;
            caster.runtime.controlling = id == 10;
            caster.runtime.physics.locally_controlled = id == 10;
            caster.runtime.network_identity = Some([0x111, 10]);
            caster
                .objects
                .install_scene([0x111, 10], id != 10, [].into());
            (room, local)
        };
        let victim = if !duel {
            &mut room.combat.battle.apcs[0].player
        } else if id == 9 {
            &mut local.player
        } else {
            &mut room.others[0].active.player
        };
        victim.runtime.attributes.set_base("[hp max]", 1000000)?;
        victim.runtime.assign_hp(1000000, true);
        victim.runtime.set_pvp_standing_protection(false);
        victim.runtime.damage.clock = || 0;
        victim.update(start, &Default::default(), None)?;
        room.outgoing.clear();
        Ok((room, local))
    };
    let (mut caster, mut source) = room(10)?;
    let (mut host, mut local) = room(9)?;
    cast(&mut source.player, &mut host.others[0].active.player, start)?;
    let victim = if duel { Actor::Local } else { Actor::Apc(0) };
    let target = host
        .dispatch_actor(&local, victim)
        .runtime
        .network_identity
        .unwrap();
    if !duel {
        host.begin_application_dispatch();
    }
    let mut next = None;
    for now in (start..=start + 5000).step_by(20) {
        local.player.runtime.resources.now_ms = now;
        caster.others[0].active.player.runtime.resources.now_ms = now;
        for room in [&mut host, &mut caster] {
            if !duel {
                room.combat.battle.apcs[0].player.runtime.resources.now_ms = now;
            }
        }
        advance(&mut source.player, &mut host.others[0].active.player, now)?;
        if next.is_some_and(|t| now < t) {
            continue;
        }
        let kind = if next.is_none() { 22278 } else { 22280 };
        let Some(o) = source
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == kind && !o.attack_boxes().is_empty())
        else {
            continue;
        };
        let packet = HitPacket {
            attacker: o.local_identity(),
            target,
            contact_x_bits: 480f32.to_bits(),
            contact_remaining: [60, 20, 1, 1, 1],
            stuck: false,
            random_seed: 128,
        };
        if next.is_none() {
            next = Some(now + i32::from(o.emp_lightning().unwrap().2));
        }
        if duel {
            let i = host.others[0]
                .active
                .player
                .objects
                .instances
                .iter()
                .position(|o| o.local_identity() == packet.attacker)
                .unwrap();
            assert!(host.receive_pvp_direct(&mut local, 0, i, &packet, &assets.pvf)?);
            assert!(caster.receive(
                9,
                ObjectMessage::Hit(packet.clone()).message()?,
                &mut source,
                &assets.pvf
            )?);
        } else {
            assert!(caster.exchange_actor_area(
                &mut source,
                Actor::Local,
                Actor::Apc(0),
                &packet,
                now
            )?);
            let bolt = host.others[0]
                .active
                .player
                .objects
                .instances
                .iter_mut()
                .find(|o| o.triggered_contact())
                .unwrap();
            let id = bolt.local_identity();
            bolt.attack.as_mut().unwrap().stuck = -1000.;
            assert!(host.receive(
                10,
                ObjectMessage::Hit(packet.clone()).message()?,
                &mut local,
                &assets.pvf
            )?);
            host.dispatch_local(&mut local, &assets.pvf)?;
            let mut wire = Vec::new();
            host.submit_frame(&mut local, &mut wire)?;
            let order = wire
                .iter()
                .filter(|m| matches!(m.opcode, HIT | HP_DAMAGE))
                .map(|m| m.opcode)
                .collect::<Vec<_>>();
            if kind == 22278 {
                assert_eq!(order, [HP_DAMAGE]);
            } else {
                assert_eq!(order, [HP_DAMAGE, HIT, HP_DAMAGE]);
            }
            for msg in wire {
                if msg.opcode == HIT {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    assert_eq!((hit.attacker, hit.target, hit.stuck), (id, target, false));
                    assert_eq!(
                        host.receive_actor_area(&mut local, 10, &hit, now)?,
                        Some(false)
                    );
                    assert!(caster.receive(9, msg.clone(), &mut source, &assets.pvf)?);
                    assert!(!caster.receive(9, msg, &mut source, &assets.pvf)?);
                } else if msg.opcode == HP_DAMAGE {
                    assert!(caster.receive(9, msg, &mut source, &assets.pvf)?);
                }
            }
            assert!(host.take_actor_reports(&mut local, target).is_empty());
            assert_eq!(caster.combat.battle.apcs[0].killer, Some(10));
            assert_eq!(
                caster.combat.battle.apcs[0].player.runtime.hp.value,
                host.combat.battle.apcs[0].player.runtime.hp.value
            );
            if kind == 22278 {
                continue;
            }
            return Ok(());
        }
        let requests = local
            .player
            .runtime
            .resources
            .statuses
            .take_direct_requests();
        assert_eq!(host.take_actor_reports(&mut local, target).len(), 1);
        if kind == 22278 {
            assert!(requests.is_empty());
            continue;
        }
        let [request] = requests.as_slice() else {
            panic!("expected one direct request, got {}", requests.len())
        };
        assert_eq!(request.cause(), Some(&packet));
        let hp = local.player.runtime.hp.value;
        let bolt = host.others[0]
            .active
            .player
            .objects
            .instances
            .iter_mut()
            .find(|o| request.matches(o))
            .unwrap();
        bolt.attack.as_mut().unwrap().stuck = -1000.;
        let id = bolt.local_identity();
        let hit = host
            .prepare_actor_direct(&mut local, request)?
            .context("target seat did not dispatch")?;
        assert_eq!((hit.attacker, hit.target, hit.stuck), (id, target, false));
        assert_eq!(
            host.receive_actor_area(&mut local, 10, &hit, now)?,
            Some(false)
        );
        let mut wrong = hit.clone();
        wrong.attacker = packet.attacker;
        assert!(!host.receive_actor_direct(&mut local, request, &wrong, &assets.pvf)?);
        assert!(request.valid());
        host.outgoing.clear();
        assert!(host.receive_actor_direct(&mut local, request, &hit, &assets.pvf)?);
        assert!(!request.valid());
        assert!(!host.receive_actor_direct(&mut local, request, &hit, &assets.pvf)?);
        let after = local.player.runtime.hp.value;
        assert!(after < hp);
        let reports = host.take_actor_reports(&mut local, target);
        assert_eq!(reports.len(), 1);
        let (damage, pos) = reports[0];
        assert_eq!(pos, local.player.runtime.position());
        assert_eq!(
            (damage.attacker, damage.target, damage.hp),
            (id, target, after)
        );
        assert!(host.take_actor_reports(&mut local, target).is_empty());
        let wire = ObjectMessage::Hit(hit).message()?;
        assert!(caster.receive(9, wire.clone(), &mut source, &assets.pvf)?);
        assert!(!caster.receive(9, wire, &mut source, &assets.pvf)?);
        assert!(caster.receive(9, damage.message(), &mut source, &assets.pvf)?);
        assert_eq!(host.pvp.as_ref().unwrap().last_attacker, 10);
        assert_eq!(caster.others[0].active.player.runtime.hp.value, after);
        return Ok(());
    }
    anyhow::bail!("no qualifying follow-up contact")
}

/// 仅为同时持有两份完整场景的调试测试预留线程栈。
fn run(duel: bool) -> Result<()> {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || replay(duel))?
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// 异席玩家施放、房主控制 APC，实际攻击对象与 13h 发送方分开。
#[test]
fn at_spitfire_emp_apc_dispatch() -> Result<()> {
    run(false)
}

/// 决斗场两端共享受体回调与远端重放，覆盖重复 13h 和冒用来源。
#[test]
fn at_spitfire_emp_duel_dispatch() -> Result<()> {
    run(true)
}
