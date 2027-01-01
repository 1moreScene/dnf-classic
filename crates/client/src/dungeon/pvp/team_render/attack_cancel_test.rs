//! 两个独立决斗场和练习对手均使用本机安装的原始技能表、攻击资料与角色控制权。
use super::*;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    collision::CollisionBox,
    combat::character_hit::receive_attack_hit,
    jobs::{player::PlayerCharacter, swordman::state::SwordmanState},
};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, DualSwordHitPacket, HIT, HP_DAMAGE, ObjectMessage};

/// 用实际光剑和相同的席位资料进入房间。
fn sword_room(
    assets: &mut Assets,
    maps: &MapCatalog,
    local: u16,
    practice: bool,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let mut roster = [(EMPTY, OPEN); 8];
    roster[1] = (11, 1);
    if !practice {
        roster[0] = (21, 2);
    }
    let gear = dnf_protocol::player::EquippedItem {
        slot: 9,
        id: 28205,
        durability: 10,
        attribute: 0,
        look: 0,
        additional: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let (mut room, mut actor, _) = equipped_players(
        assets,
        roster,
        maps,
        50025,
        local,
        Some((11, 0, 1, vec![[67, 1], [72, 1], [58, 1], [59, 1]])),
        Some(gear),
    )?;
    if practice {
        let p = room.pvp.as_mut().unwrap();
        p.info.state.mode = dnf_protocol::pvp::PRACTICE;
        p.info.seats.mode = dnf_protocol::pvp::PRACTICE;
        room.install_practice(assets, maps, &mut actor, 5301, false, 0)?;
        room.practice_settings(&mut actor, [true; 5], 100)?;
    }
    let p = room.pvp.as_mut().unwrap();
    p.opening.age = START_MS;
    for person in std::iter::once(&mut actor).chain(room.others.iter_mut().map(|m| &mut m.active)) {
        p.install_participation(person, 41000)?;
        prepare(&mut person.player, person.actor_id == 11)?;
    }
    if let Some(apc) = room.combat.battle.practice_apc_mut() {
        prepare(&mut apc.player, false)?;
    }
    room.outgoing.clear();
    Ok((room, actor))
}

/// 排除随机 STUCK 和致死，不跳过本体接收、追击判定或防御结算。
fn prepare(p: &mut PlayerCharacter, sword: bool) -> Result<()> {
    let r = &mut p.runtime;
    r.damage.clock = || 0;
    r.regeneration_scene.pvp_elapsed_ms = Some(41000);
    r.set_pvp_standing_protection(false);
    r.attributes.set_base("[stuck resistance]", -100000)?;
    r.attributes.set_base("[hp max]", 100000)?;
    r.assign_hp(100000, true);
    for (axis, pos) in r
        .physics
        .axes
        .iter_mut()
        .zip([if sword { 400. } else { 445. }, 300., 0.])
    {
        axis.position = pos;
        axis.velocity = 0.;
    }
    p.update(41000, &Default::default(), None)?;
    p.runtime.resources.facing = if sword {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    Ok(())
}

/// 两席重放同一份动作初值，正式接收器负责安装该段 ATK。
fn attack(p: &mut PlayerCharacter, skill: i32) -> Result<()> {
    let stages = match skill {
        67 => vec![(CharacterState::NormalAttack, vec![0, 67])],
        72 => vec![
            (
                CharacterState::for_job(SwordmanState::RapidMoveSlash),
                vec![0, 1],
            ),
            (
                CharacterState::for_job(SwordmanState::RapidMoveSlash),
                vec![1, 4],
            ),
        ],
        58 => vec![(CharacterState::for_job(SwordmanState::VaneSlash), vec![0])],
        _ => unreachable!(),
    };
    for (state, arguments) in stages {
        p.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    p.runtime.resources.motions.attack.stuck = -100.;
    Ok(())
}

/// 受击席发本体 13，攻击席发 15、1A 和追击 13。接收席一段只允许一次 HP 变化和一次 14。
#[test]
fn attack_cancel_peer() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for skill in [67, 72] {
        let (mut host, mut actor) = sword_room(&mut assets, &maps, 11, false)?;
        let (mut peer, mut target) = sword_room(&mut assets, &maps, 21, false)?;
        attack(&mut actor.player, skill)?;
        // 让两份里鬼触点在前一段到期前完成登记。重传首段时不得占用第二段。
        let id = target.player.runtime.network_identity.unwrap();
        let mut due = vec![];
        let offsets: &[i32] = if skill == 67 { &[0, 10] } else { &[0] };
        for &offset in offsets {
            let time = 41000 + offset;
            let from = &mut peer.others[0].active.player;
            from.runtime.resources.now_ms = time;
            actor.player.runtime.resources.now_ms = time;
            if offset == 0 {
                attack(from, skill)?;
            }
            let attacker = from.runtime.network_identity.unwrap();
            let hp = target.player.runtime.hp.value;
            let packet = dnf_game::global::network::SendHitObjectPacketWithNoStuck(
                from,
                attacker,
                id,
                CollisionBox::from_bounds([445 + offset, 300, 30, 10, 10, 10]),
            );
            let hit = receive_attack_hit(&packet, from, &mut target.player, &target.rules, None)?;
            assert!(hit.received && hit.report.is_some());
            assert!(target.player.runtime.hp.value < hp);
            assert!(host.receive(
                21,
                ObjectMessage::Hit(packet).message()?,
                &mut actor,
                &assets.pvf
            )?);
            host.collect_objects(&mut actor)?;
            for msg in std::mem::take(&mut host.outgoing) {
                let opcode = msg.opcode;
                if opcode == CHANGE_SKILL_EFFECT {
                    let q = DualSwordHitPacket::decode_body(&msg.body)?;
                    assert_eq!(q.target, id);
                    due.push(time + i32::from(q.delay));
                }
                assert!(
                    peer.receive(11, msg, &mut target, &assets.pvf)?,
                    "skill={skill}, opcode={opcode:x}"
                );
            }
        }
        assert!(due.len() >= offsets.len());
        if skill == 67 {
            attack(&mut actor.player, 58)?;
            attack(&mut peer.others[0].active.player, 58)?;
        }
        // 先走完观察席的计时，再交付本批两份迟到的真实命中。
        if skill == 67 {
            let remote = &mut peer.others[0].active.player;
            for &now in &due {
                remote
                    .objects
                    .advance(now, remote.runtime.position(), true)?;
            }
        }
        for now in due {
            let hp = target.player.runtime.hp.value;
            actor.player.runtime.resources.now_ms = now - 1;
            host.pvp_collisions(&mut actor, &assets.pvf)?;
            assert!(host.outgoing.iter().all(|m| m.opcode != HIT));
            actor.player.runtime.resources.now_ms = now;
            for _ in 0..2 {
                host.pvp_collisions(&mut actor, &assets.pvf)?;
            }
            let messages = std::mem::take(&mut host.outgoing)
                .into_iter()
                .filter(|m| m.opcode == HIT)
                .collect::<Vec<_>>();
            assert_eq!(messages.len(), 1, "skill={skill}, now={now}");
            let msg = &messages[0];
            peer.outgoing.clear();
            assert!(peer.receive(11, msg.clone(), &mut target, &assets.pvf)?);
            let after = target.player.runtime.hp.value;
            assert!(after < hp);
            assert!(!peer.receive(11, msg.clone(), &mut target, &assets.pvf)?);
            assert_eq!(target.player.runtime.hp.value, after);
            assert_eq!(
                peer.outgoing
                    .iter()
                    .filter(|m| m.opcode == HP_DAMAGE)
                    .count(),
                1
            );
        }
    }
    Ok(())
}

/// 同一刀设置零延迟和模拟延迟，抓取试探期间交付旧接触，比较逐段 HP 和抓取申请。
#[test]
fn attack_cancel_practice() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for delay in [0, 100] {
        let (mut room, mut actor) = sword_room(&mut assets, &maps, 11, true)?;
        room.practice_settings(&mut actor, [true; 5], delay)?;
        let p = &mut actor.player;
        attack(p, 67)?;
        let motion = p.runtime.resources.current_motion().unwrap().0;
        let path = "equipment/character/swordman/weapon/beamsword/beamswdb1/weaponcombolight1.ani";
        let ani = dnf_pvf::ani::Animation::parse(&assets.pvf.read(path)?)?;
        let clip = dnf_game::animation::AnimationClip::from_animation(&ani)?;
        p.runtime
            .resources
            .motions
            .install_weapon_bodies(motion, vec![std::sync::Arc::new(clip)])?;
        let mut previous = room
            .combat
            .battle
            .practice_apc()
            .unwrap()
            .player
            .runtime
            .hp
            .value;
        let mut losses = Vec::new();
        let mut contact = None;
        let mut caught = false;
        for now in (41010..=41500).step_by(10) {
            if contact.is_none() {
                actor
                    .player
                    .update(now, &Default::default(), Some(room.world.collision_map()))?;
            } else {
                actor.player.runtime.resources.now_ms = now;
            }
            room.attack_apcs(&mut actor, now)?;
            let hp = room
                .combat
                .battle
                .practice_apc()
                .unwrap()
                .player
                .runtime
                .hp
                .value;
            if hp < previous {
                losses.push(now);
                previous = hp;
            }
            if contact.is_none()
                && actor
                    .player
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.dual_object())
            {
                contact = Some(now);
                attack(&mut actor.player, 58)?;
            }
            if actor
                .player
                .runtime
                .pending_request()
                .is_some_and(|q| q.state == CharacterState::for_job(SwordmanState::VaneSlash))
            {
                assert!(!caught, "同一接触重复确认抓取");
                actor.player.apply_state_notification(None)?;
                assert!(actor.player.grab_target().is_some());
                caught = true;
            }
            if contact.is_some_and(|t| now > t + delay as i32 + 60) {
                break;
            }
        }
        let t = contact.context("missing original contact")? + delay as i32;
        assert_eq!(losses, [t, t + 50], "delay={delay}");
        assert_eq!(caught, delay > 0);
    }
    Ok(())
}

/// 猛龙追击在离开冲刺后读取受体当前主体。免疫会消耗该段，恢复受击框后不能补打。
#[test]
fn attack_cancel_rapid_apc() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for protected in [false, true] {
        let (mut room, mut actor) = sword_room(&mut assets, &maps, 11, true)?;
        room.practice_settings(&mut actor, [true; 5], 0)?;
        let p = &mut actor.player;
        attack(p, 72)?;
        let attacker = p.runtime.network_identity.unwrap();
        let target = &mut room.combat.battle.practice_apc_mut().unwrap().player;
        let id = target.runtime.network_identity.unwrap();
        let first = dnf_game::global::network::SendHitObjectPacketWithNoStuck(
            p,
            attacker,
            id,
            CollisionBox::from_bounds([445, 300, 30, 10, 10, 10]),
        );
        assert!(receive_attack_hit(&first, p, target, &actor.rules, None)?.received);
        let hp = target.runtime.hp.value;
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        let mut created = Vec::new();
        p.objects.publish_creations(0, &mut created)?;
        let packet = created
            .iter()
            .find(|m| m.opcode == CHANGE_SKILL_EFFECT)
            .context("missing rapid hit")?;
        let now = 41000 + i32::from(DualSwordHitPacket::decode_body(&packet.body)?.delay);
        p.runtime.resources.now_ms = now;
        target.runtime.damage_box_enabled = !protected;
        room.measure_dual_targets(&mut assets, &mut actor, now)?;
        room.attack_apcs(&mut actor, now)?;
        let target = &mut room.combat.battle.practice_apc_mut().unwrap().player;
        let after = target.runtime.hp.value;
        assert_eq!(after < hp, !protected);
        target.runtime.damage_box_enabled = true;
        room.attack_apcs(&mut actor, now + 1)?;
        assert_eq!(
            room.combat
                .battle
                .practice_apc()
                .unwrap()
                .player
                .runtime
                .hp
                .value,
            after
        );
    }
    Ok(())
}
