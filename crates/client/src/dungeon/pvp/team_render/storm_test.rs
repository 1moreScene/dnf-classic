//! 78BB53 的剑阵落地和 792CDE 的多次斩击必须共用一份 15h，分别产生 13h 和 14h。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    jobs::swordman::state::SwordmanState,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, HIT, HP_DAMAGE, HitPacket, HpDamagePacket, MOTION, SET_STATE,
    SetStatePacket, StationaryObjectPacket,
};

/// 两席从相同的准备动作起步，之后仅由施放席发布剑阵及连续取剑动作。受击席在同帧重复扫描。
#[test]
fn swordman_hundred_duel() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let skills = Some((11, 0, 0x11, vec![[86, 1]]));
    let (mut host, mut actor, _) =
        setup_players(&mut assets, roster, &maps, 50025, 11, skills.clone())?;
    let (mut peer, mut target, _) = setup_players(&mut assets, roster, &maps, 50025, 21, skills)?;
    for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut target)] {
        let duel = room.pvp.as_mut().unwrap();
        duel.opening.age = START_MS;
        for person in [local, &mut room.others[0].active] {
            duel.install_participation(person, 91000)?;
            prepare_sword(&mut person.player, person.actor_id == 11)?;
        }
        room.outgoing.clear();
    }
    let caster = actor.player.runtime.network_identity.unwrap();
    let victim = target.player.runtime.network_identity.unwrap();
    let motion = CharacterState::for_job(SwordmanState::HundredSwordMove);
    let mut field = None;
    let mut moves = 0;
    let mut hits = vec![];
    let mut outside = false;
    let mut resumed = false;
    let mut hp = vec![target.player.runtime.hp.value];
    for now in (91010..=101000).step_by(10) {
        for p in [
            &mut actor.player,
            &mut target.player,
            &mut host.others[0].active.player,
            &mut peer.others[0].active.player,
        ] {
            p.update(now, &Default::default(), None)?;
            p.runtime.attributes.stuck_on_attack = -1000.;
        }
        for sending in [true, false] {
            let (from, local, to, other) = if sending {
                (&mut host, &mut actor, &mut peer, &mut target)
            } else {
                (&mut peer, &mut target, &mut host, &mut actor)
            };
            local
                .player
                .apply_before_collisions(Some(&mut from.outgoing))?;
            from.collect_objects(local)?;
            from.pvp_collisions(local, &assets.pvf)?;
            if !sending {
                let before = local.player.runtime.hp.value;
                from.pvp_collisions(local, &assets.pvf)?;
                assert_eq!(
                    local.player.runtime.hp.value, before,
                    "同帧重复扣血 t={now}"
                );
            }
            local
                .player
                .apply_state_notification(Some(&mut from.outgoing))?;
            from.collect_objects(local)?;
            // 50025 实际开场附近取剑会短暂越过下沿。双方动作仍推进，下一有效坐标沿用原基准。
            let previous = from.previous;
            from.collect_motion(local, now)?;
            if sending
                && !from
                    .world
                    .collision_map()
                    .accepts_peer_position(local.player.runtime.position())
            {
                outside = true;
                assert_eq!(from.previous, previous);
                assert!(!from.outgoing.iter().any(|m| m.opcode == MOTION));
            }
            for msg in std::mem::take(&mut from.outgoing) {
                let op = msg.opcode;
                match op {
                    MOTION => resumed |= sending && outside,
                    CREATE_PASSIVE_OBJECT => {
                        let packet = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                        assert!(sending && packet.index == 20051 && packet.owner == Some(caster));
                        assert!(packet.parameter > 0 && i32::from_le_bytes(packet.data) > 0);
                        assert!(field.replace(packet).is_none(), "重复创建剑阵");
                    }
                    SET_STATE => {
                        let state = SetStatePacket::decode_body(&msg.body)?;
                        if sending && i32::from(state.state) == motion.native_code() {
                            moves += 1;
                        }
                    }
                    HIT => {
                        let hit = HitPacket::decode_body(&msg.body)?;
                        let packet = field.as_ref().context("未登记剑阵就收到命中")?;
                        assert!(!sending && !hit.stuck);
                        assert_eq!((hit.attacker, hit.target), (packet.identity, victim));
                        let source = &from.others[0].active.player.objects.instances;
                        let object = source
                            .iter()
                            .find(|o| o.network_identity() == Some(packet.identity))
                            .unwrap();
                        let expected = if moves == 0 {
                            packet.parameter
                        } else {
                            i32::from_le_bytes(packet.data)
                        };
                        assert_eq!(object.attack.as_ref().unwrap().damage, expected as f32);
                        hits.push(moves);
                    }
                    HP_DAMAGE => {
                        let report = HpDamagePacket::decode_body(&msg.body)?;
                        assert!(!sending && report.target == victim && report.damage > 0);
                        assert_eq!(report.hp, local.player.runtime.hp.value);
                        assert!(report.hp < *hp.last().unwrap());
                        hp.push(report.hp);
                    }
                    _ => continue,
                }
                assert!(
                    to.receive(local.actor_id, msg, other, &assets.pvf)?,
                    "拒收 {op:x} t={now} 取剑={moves} 命中={hits:?}"
                );
            }
        }
        if moves >= 3
            && peer.others[0]
                .active
                .player
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 20051 && !o.attack_enabled)
        {
            break;
        }
    }
    // 第一次取剑只移动，第二、三次取剑各开放一段斩击。落地和后两段各扣一次。
    assert_eq!(moves, 3);
    assert!(outside && resumed, "需要覆盖越界取剑和恢复同步两段");
    assert_eq!(hits, [0, 2, 3], "落地与斩击的 HP 序列 {hp:?}");
    assert_eq!(hp.len(), hits.len() + 1);
    assert_eq!(
        host.others[0].active.player.runtime.hp.value,
        target.player.runtime.hp.value
    );
    Ok(())
}

/// 固定站位和随机来源。剑阵、技能伤害、物件寿命、双方判交仍读取实际决斗场资料。
fn prepare_sword(p: &mut dnf_game::jobs::player::PlayerCharacter, caster: bool) -> Result<()> {
    let r = &mut p.runtime;
    r.regeneration_scene.pvp_elapsed_ms = Some(91000);
    r.set_pvp_standing_protection(false);
    r.damage.clock = || 0;
    r.attributes.set_base("[stuck resistance]", -100000)?;
    r.attributes.set_base("[hp max]", 100000)?;
    r.assign_hp(100000, true);
    for (axis, pos) in r
        .physics
        .axes
        .iter_mut()
        .zip([if caster { 300. } else { 450. }, 340., 0.])
    {
        axis.position = pos;
        axis.velocity = 0.;
    }
    p.update(91000, &Default::default(), None)?;
    if caster {
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(SwordmanState::HundredSwordReady),
            arguments: vec![1],
            priority: 1,
            sent: true,
        })?;
    }

    Ok(())
}

/// 在练习场记录首个有攻击框的落地帧及每次重新开放的帧，逐段对照模拟延迟后的实扣。
#[test]
fn swordman_hundred_practice() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    let movement = CharacterState::for_job(SwordmanState::HundredSwordMove);
    for delay in [0, 100, 300] {
        let (mut room, mut actor, _) = setup_players(
            &mut assets,
            roster,
            &maps,
            50025,
            11,
            Some((11, 0, 0x11, vec![[86, 1]])),
        )?;
        let duel = room.pvp.as_mut().unwrap();
        duel.info.state.mode = dnf_protocol::pvp::PRACTICE;
        duel.info.seats.mode = dnf_protocol::pvp::PRACTICE;
        room.install_practice(&mut assets, &maps, &mut actor, 5301, false, 0)?;
        room.practice_settings(&mut actor, [true; 5], delay)?;
        let duel = room.pvp.as_mut().unwrap();
        duel.opening.age = START_MS;
        duel.install_participation(&mut actor, 91000)?;
        prepare_sword(&mut actor.player, true)?;
        let apc = &mut room.combat.battle.practice_apc_mut().unwrap().player;
        prepare_sword(apc, false)?;
        let mut hp = apc.runtime.hp.value;
        let mut moves = 0;
        let mut openings = vec![];
        let mut losses = vec![];
        for now in (91010..=101000).step_by(10) {
            let p = &mut actor.player;
            p.update(now, &Default::default(), Some(room.world.collision_map()))?;
            p.runtime.attributes.stuck_on_attack = -1000.;
            p.apply_before_collisions(None)?;
            if openings.len() < 3
                && !openings.iter().any(|&(step, _)| step == moves)
                && p.objects.instances.iter().any(|o| {
                    o.definition.index == 20051
                        && !o.dead
                        && o.attack_enabled
                        && !o.attack_boxes().is_empty()
                })
            {
                openings.push((moves, now));
            }
            // 保留同一个可受击的练习对手。这里只推进受击时钟，排除 AI 走位及受身离开剑阵。
            room.combat
                .battle
                .practice_apc_mut()
                .unwrap()
                .player
                .runtime
                .resources
                .now_ms = now;
            room.attack_apcs(&mut actor, now)?;
            let after = room
                .combat
                .battle
                .practice_apc()
                .unwrap()
                .player
                .runtime
                .hp
                .value;
            if after < hp {
                losses.push(now);
                hp = after;
            }
            room.attack_apcs(&mut actor, now)?;
            assert_eq!(
                room.combat
                    .battle
                    .practice_apc()
                    .unwrap()
                    .player
                    .runtime
                    .hp
                    .value,
                hp,
                "重复结算 delay={delay} t={now}"
            );
            let p = &mut actor.player;
            if p.runtime
                .pending_request()
                .is_some_and(|q| q.state == movement)
            {
                moves += 1;
            }
            p.apply_state_notification(None)?;
            if openings.len() == 3 && now >= openings[2].1 + delay as i32 {
                break;
            }
        }
        assert_eq!(
            openings.iter().map(|e| e.0).collect::<Vec<_>>(),
            [0, 2, 3],
            "delay={delay}"
        );
        let expected: Vec<_> = openings.iter().map(|e| e.1 + delay as i32).collect();
        assert_eq!(losses, expected, "delay={delay} openings={openings:?}");
    }
    Ok(())
}
