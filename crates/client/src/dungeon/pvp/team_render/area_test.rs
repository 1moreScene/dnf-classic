//! 挑衅只按在场和敌我关系选人，命中及抓取另查复活保护。
use super::*;
use dnf_game::character::{StateRequest, state::CharacterState};
use dnf_protocol::peer::SkillTargetPacket;

/// 队伍范围测试中用于学习、施放和核对目标名单的挑衅技能号。
const TAUNT: u8 = 44;
/// 挑衅生效后在受体属性变化中检查的 STUCK 类别号。
const STUCK: i32 = 33;

/// 6F9057 结束施放时只有控制席发出名单，其他席等待 1A。
fn cast_taunt(caster: &mut ActiveCharacter) -> Result<()> {
    for (state, arguments) in [
        (CharacterState::Buff, vec![i32::from(TAUNT)]),
        (CharacterState::Standing, vec![]),
    ] {
        caster.player.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 逐席核对两套资格，保护期保留场上身体，但禁止受击和抓取。
fn check_scene(room: &DungeonScene, local: &ActiveCharacter, now: i32) -> Result<()> {
    let pvp = room.pvp.as_ref().unwrap();
    for actor in std::iter::once(local).chain(room.others.iter().map(|m| &m.active)) {
        let id = actor.actor_id;
        let r = &actor.player.runtime;
        assert_eq!(r.combat_team(), pvp.team(id)?);
        assert_eq!(r.on_field(), pvp.live(id));
        assert_eq!(
            r.pvp_hit_group(),
            pvp.hittable(id, now).then_some(pvp.team(id)?)
        );
        let key = dnf_game::action::Key::Character(r.network_identity.unwrap());
        let hold = local
            .player
            .objects
            .hold_targets
            .iter()
            .find(|v| v.key == key);
        assert_eq!(hold.is_some(), pvp.live(id), "角色={id} 时间={now}");
        if let Some(body) = hold
            && !pvp.hittable(id, now)
        {
            assert!(!body.hittable && !body.grabbable && !body.grabbable_without_flag);
        }
    }
    Ok(())
}

/// 同点放置正式对手、友方、观察席以及候补或处于保护期的角色，检查实际挑衅的名单和属性。
#[test]
fn pvp_area_participation() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (mode, side) in [(1, 2), (1, 1), (2, 2), (2, 1), (4, 2), (4, 1)] {
        let mut roster = [(EMPTY, OPEN); 8];
        roster[..5].copy_from_slice(&[
            (11, side),
            (21, 3 - side),
            (12, side),
            (13, 3),
            (22, 3 - side),
        ]);
        let (mut room, mut local, _) = setup_players(
            &mut assets,
            roster,
            &maps,
            50025,
            11,
            Some((11, 1, 3, vec![[TAUNT, 1]])),
        )?;
        let pvp = room.pvp.as_mut().unwrap();
        pvp.opening.age = START_MS;
        if mode == 2 {
            pvp.info.state.mode = 2;
            pvp.info.seats.mode = 2;
            pvp.turn = [0, 1];
        }
        if mode == 4 {
            pvp.info.state.mode = 4;
            pvp.info.seats.mode = 4;
            pvp.protected_until[2] = Some(1000);
            pvp.protected_until[4] = Some(1000);
        }
        let position = local.player.runtime.position();
        for other in &mut room.others {
            assert!(
                other
                    .active
                    .player
                    .runtime
                    .teleport(room.world.collision_map(), position)
            );
        }
        room.update_auras(&mut local, &assets.pvf, 10)?;
        check_scene(&room, &local, 10)?;
        cast_taunt(&mut local)?;
        let mut out = vec![];
        local.player.apply_state_notification(Some(&mut out))?;
        let targets = out
            .iter()
            .filter_map(|msg| SkillTargetPacket::decode_body(&msg.body).ok())
            .find(|p| p.skill == TAUNT)
            .context("没有挑衅目标表")?
            .targets;
        room.update_auras(&mut local, &assets.pvf, 20)?;
        let pvp = room.pvp.as_ref().unwrap();
        for other in &room.others {
            let id = other.active.actor_id;
            let r = &other.active.player.runtime;

            let picked = targets.contains(&r.network_identity.unwrap());
            let applied = r.common_skills.changes().any(|v| v.kind == STUCK);
            let expected = pvp.live(id) && pvp.info.enemies(local.actor_id, id);
            assert_eq!(
                (picked, applied),
                (expected, expected),
                "施放队={side} 模式={mode} 角色={id}"
            );
        }
        // 角色还保留在房间地址表，场上身份必须随换人、保护到期、频道确认死亡和结算刷新。
        let pvp = room.pvp.as_mut().unwrap();
        match mode {
            2 => pvp.turn = [0, 4],
            4 => {}
            _ => pvp.dead[1] = true,
        }
        room.update_auras(&mut local, &assets.pvf, 1000)?;
        check_scene(&room, &local, 1000)?;
        room.pvp.as_mut().unwrap().finished = true;
        room.update_auras(&mut local, &assets.pvf, 1010)?;
        check_scene(&room, &local, 1010)?;
    }
    Ok(())
}

/// 从另一席的房间分派 1A。失效对象跳过，非法整表拒收不占用机会，确认死亡先于延迟交付。
#[test]
fn pvp_area_receiver() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[..5].copy_from_slice(&[(11, 2), (21, 1), (12, 2), (13, 3), (22, 1)]);
    let (mut room, mut local, _) = setup_players(
        &mut assets,
        roster,
        &maps,
        50025,
        21,
        Some((11, 1, 3, vec![[TAUNT, 1]])),
    )?;
    let pvp = room.pvp.as_mut().unwrap();
    pvp.opening.age = START_MS;
    pvp.info.state.mode = 4;
    pvp.info.seats.mode = 4;
    pvp.protected_until[1] = Some(1000);
    pvp.protected_until[2] = Some(1000);
    room.update_auras(&mut local, &assets.pvf, 10)?;
    let sender = room
        .others
        .iter_mut()
        .find(|m| m.active.actor_id == 11)
        .unwrap();
    cast_taunt(&mut sender.active)?;
    let identity = sender.active.player.runtime.network_identity.unwrap();
    let message = |ids: &[u16]| {
        SkillTargetPacket {
            identity,
            skill: TAUNT,
            targets: ids.iter().map(|&id| [identity[0], id]).collect(),
        }
        .message()
    };
    for bad in [12, 21, 11] {
        assert!(!room.receive(11, message(&[21, bad])?, &mut local, &assets.pvf)?);
    }
    let valid = message(&[22, 13, 21])?;
    assert!(room.receive(11, valid.clone(), &mut local, &assets.pvf)?);
    assert!(!room.receive(11, valid, &mut local, &assets.pvf)?);
    room.pvp.as_mut().unwrap().dead[4] = true;
    room.update_auras(&mut local, &assets.pvf, 20)?;
    for a in std::iter::once(&local).chain(room.others.iter().map(|m| &m.active)) {
        let affected = a
            .player
            .runtime
            .common_skills
            .changes()
            .any(|v| v.kind == STUCK);
        assert_eq!(affected, a.actor_id == 21, "接收席的角色={}", a.actor_id);
    }
    Ok(())
}
