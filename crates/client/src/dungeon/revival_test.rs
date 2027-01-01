//! 真实房间和非连续席位。分开喂入频道的出资人应答与全队生死通知。
use super::*;
use crate::dungeon::{MapCatalog, room_fixture_test};
use dnf_protocol::{
    Frame,
    dungeon::{CHANGE_CHARAC_LIVE, Notification},
    party::Party,
    player::PlayerData,
};

/// 保留两处空席，第四席是本机，第二席是队长。
#[test]
fn revival_party_commands_and_lifetime() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let (mut room, mut local) = room_fixture_test::setup(&mut assets, 0)?;
    let me = local.actor_id;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [None, Some(11), None, Some(me)],
        leader: 1,
    };
    let mut data = PlayerData::default();
    data.details
        .push(room_fixture_test::swordman_details(&assets, 11, 50)?);
    let mut peer = room.view.character.clone();
    peer.slot = 11;
    peer.level = 50;
    room.install_party(&mut assets, Some(party), me, &[(11, peer)].into(), &data, 0)?;
    room.await_finish()?;
    room.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let live = |id: u16, state| {
        let [lo, hi] = id.to_le_bytes();
        Frame {
            kind: 0,
            opcode: CHANGE_CHARAC_LIVE,
            body: vec![lo, hi, state],
        }
    };
    let ack = |body| Frame {
        kind: 1,
        opcode: USE_COIN,
        body,
    };
    let commands = |room: &DungeonScene| {
        room.commands
            .iter()
            .filter(|(op, _)| *op == USE_COIN)
            .count()
    };
    assert_eq!(room.revival_seat(), 3);
    room.others[0].active.player.runtime.assign_hp(0, true);
    assert_eq!(room.coin_key(&local, "F10"), None);
    assert!(!room.request_coin(&local, 1, 1));
    assert_eq!(commands(&room), 0);
    room.battle_frame(&mut assets, &live(11, 0), 3, &mut local)?;
    assert_eq!(room.coin_key(&local, "F10"), Some(1));
    assert_eq!(room.coin_key(&local, "F9"), None);
    assert!(!room.request_coin(&local, 1, 0));
    assert_eq!(commands(&room), 0);
    for _ in 0..2 {
        assert!(!room.request_coin(&local, 1, 2));
    }
    assert_eq!(commands(&room), 1);
    assert_eq!(room.commands.last(), Some(&(USE_COIN, vec![11, 0])));
    room.battle_frame(&mut assets, &ack(vec![0, 19]), 3, &mut local)?;
    assert_eq!(room.revival.paid, 0);
    assert_eq!(room.revival.pending, None);
    assert!(!room.request_coin(&local, 1, 2));
    assert_eq!(commands(&room), 2);
    for _ in 0..2 {
        room.battle_frame(&mut assets, &ack(vec![1, 11, 0]), 3, &mut local)?;
    }
    assert_eq!(room.revival.paid, 1);
    assert!(room.confirmed_death(1));
    for _ in 0..2 {
        room.battle_frame(&mut assets, &live(11, 1), 3, &mut local)?;
    }
    assert_eq!(room.revivals, 1);
    assert!(!room.others[0].active.player.runtime.hp.dead);
    assert_eq!(room.coin_key(&local, "F10"), None);

    local.player.skill_environment.bindings.keys.insert(
        LogicalKey::Attack as i32,
        dnf_game::input::KeyBinding::keyboard(i32::from(
            dnf_game::input::keyboard_setting("V").unwrap(),
        )),
    );
    room.battle_frame(&mut assets, &live(me, 0), 3, &mut local)?;
    assert_eq!(room.coin_key(&local, "X"), None);
    assert_eq!(room.coin_key(&local, "F12"), None);
    assert_eq!(room.coin_key(&local, "V"), Some(3));
    room.revival_time(11_000);
    assert!(!room.awaiting_death_return());
    assert_eq!(room.revival_camera_target().unwrap().actor_id, 11);
    assert!(room.request_coin(&local, 3, 0));
    room.battle_frame(&mut assets, &live(11, 0), 3, &mut local)?;
    assert!(room.awaiting_death_return());
    assert!(room.revival_camera_target().is_none());
    room.revival_time(20_999);
    room.battle_frame(&mut assets, &live(11, 0), 3, &mut local)?;
    assert!(room.request_coin(&local, 3, 0));
    room.revival_time(21_000);
    assert!(!room.request_coin(&local, 3, 0));
    room.battle_frame(&mut assets, &live(11, 2), 3, &mut local)?;
    assert!(!room.awaiting_death_return());
    assert_eq!(room.revivals, 1);

    room.revival_time(i32::MAX - 50);
    room.retain_members(
        None,
        &mut crate::audio::SceneAudio::default(),
        Some(&mut local),
    );
    assert!(room.awaiting_death_return());
    room.revival_time(i32::MIN + 49);
    assert!(room.request_coin(&local, 3, 0));
    room.revival.failed = true;
    assert!(!room.request_coin(&local, 3, 0));
    assert!(!room.request_coin(&local, 3, 1));
    assert_eq!(commands(&room), 2);

    // 在免费复活时检查第十九槽的单次计时。第二十槽应留给普通帧，而不应被提前消费。
    use dnf_game::character::equipment_effects::EffectSource;
    use dnf_pvf::equipment::{EquipmentCondition, EquipmentTest};
    let now = local.player.runtime.resources.now_ms;
    let sources = [18, 19].map(|slot| EffectSource {
        item: 1,
        slot,
        set: None,
        enchant: None,
        aura: None,
        conditions: vec![EquipmentCondition {
            tests: vec![EquipmentTest::Time(1, 0)],
            effects: vec![],
        }],
    });
    local.effects.enter(1, now - 1, &sources);
    room.battle_frame(&mut assets, &live(me, 2), 3, &mut local)?;
    let next = local.effects.trigger(
        local.player.runtime.network_identity.unwrap(),
        EquipmentEvent::Timer,
        &Default::default(),
        now,
        &mut Default::default(),
    )?;
    assert_eq!(next.iter().map(|a| a.packet.slot).collect::<Vec<_>>(), [19]);
    Ok(())
}
