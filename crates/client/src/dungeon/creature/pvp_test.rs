//! 用通知 45 的真实宽屏地图检查本地、观察端、练习场的宠物输入、跟随及被动。
use super::*;
use crate::dungeon::pvp::team_render::setup_players;
use dnf_protocol::{
    peer::{HitPacket, ObjectDirection, StationaryObjectPacket},
    player::PublicProfile,
    pvp::{EMPTY, OPEN, PRACTICE},
};

/// 对手的宠物等级来自公开穿戴，只有自己的角色能读取通知 105。
fn profile(assets: &mut Assets, actor: u16, item: u32, alive: bool) {
    assets.title_overrides.set_profile(
        actor,
        PublicProfile {
            creature_item: item,
            creature_alive: alive,
            ..Default::default()
        },
    );
}

/// 以实际账号键位跨过普通和终结阈值，检查场景没有创建攻击或消费 MP。
fn press(
    room: &mut DungeonScene,
    active: &mut ActiveCharacter,
    ui: &mut GameUi,
    assets: &mut Assets,
    audio: &mut SceneAudio,
    start: i32,
) -> Result<i32> {
    let owner = active.actor_id;
    room.advance_creatures(assets, active, ui, audio, start)?;
    let times = room.creatures[&owner].info.recovery;
    let map = dnf_protocol::options::KeyMap::default();
    let mut bindings = dnf_game::character::input::CharacterInputBindings::configured(&map, true);
    let before = (active.player.usage.mp.value, room.outgoing.len());
    let mut now = start;
    for delay in times {
        // 532C30 每 200 毫秒重算跟随速度，不能把同一帧的移动速度直接外推到两分钟后。
        let previous = now;
        now += delay.max(1);
        for tick in (previous + 40..now).step_by(40) {
            room.advance_creatures(assets, active, ui, audio, tick)?;
        }
        active
            .player
            .runtime
            .checker
            .update(now - 1, &Default::default())?;
        room.devices.primary.set_key(i32::from(map.0[8]), true);
        let held = bindings.sample(&mut room.devices, &mut active.player.runtime, true);
        assert!(held.contains(&(LogicalKey::Creature as i32)));
        active.player.runtime.checker.update(now, &held)?;
        room.devices.primary.set_key(i32::from(map.0[8]), false);
        room.advance_creatures(assets, active, ui, audio, now)?;
        let pet = &room.creatures[&owner];
        assert!(pet.charge.is_none() && pet.recovered.is_none() && !pet.casting());
        assert!(pet.pending.is_none() && pet.transformation.is_none());
        assert!(room.creature_key(active, &ui.data).is_none());
        assert!(active.player.objects.instances.is_empty() && room.summons.0.is_empty());
        assert_eq!((active.player.usage.mp.value, room.outgoing.len()), before);
    }
    Ok(now)
}

/// 对战和练习都保留出战外观，无主动按键、蓄力、变身或者来自 81h 的状态、命中和创建。
#[test]
fn creature_pvp_input_and_peer() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut audio = SceneAudio::default();
    for practice in [false, true] {
        let mut roster = [(EMPTY, OPEN); 8];
        roster[1] = (11, 1);
        if !practice {
            roster[0] = (21, 2);
        }
        let (mut room, mut active, _) = setup_players(&mut assets, roster, &maps, 50025, 11, None)?;
        if practice {
            let p = room.pvp.as_mut().unwrap();
            p.info.state.mode = PRACTICE;
            p.info.seats.mode = PRACTICE;
            room.install_practice(&mut assets, &maps, &mut active, 5301, false, 0)?;
        } else {
            profile(&mut assets, 21, 63009, true);
            let mut other = equipped(&assets, 21, 63009)?;
            room.member_equipment_in_scene(
                &mut assets,
                other.data.details.remove(0),
                Some(&active),
            )?;
        }
        let p = room.pvp.as_mut().unwrap();
        let start = p.start;
        p.update_clock(start, &room.combat.finale, &mut audio, &mut active.player)?;
        assert!(p.live(11) && room.ready());
        let mut ui = equipped(&assets, 11, 63009)?;
        let now = press(
            &mut room,
            &mut active,
            &mut ui,
            &mut assets,
            &mut audio,
            start,
        )?;
        let mut scene = room.scene(&mut assets, &mut font, &active)?;
        scene.find("creature-11-0")?;
        if !practice {
            scene.find("creature-21-0")?;
            for state in [4, 5] {
                let packet = SetStatePacket {
                    network_id: CREATURE_NETWORK,
                    object_id: 21,
                    state,
                    arguments: vec![],
                };
                assert!(!room.receive(
                    21,
                    ObjectMessage::State(packet).message()?,
                    &mut active,
                    &assets.pvf
                )?);
            }
            let hit = HitPacket {
                attacker: [CREATURE_NETWORK, 21],
                target: active.player.runtime.network_identity.unwrap(),
                contact_x_bits: 0,
                contact_remaining: [0; 5],
                stuck: false,
                random_seed: 1,
            };
            assert!(!room.receive(
                21,
                ObjectMessage::Hit(hit).message()?,
                &mut active,
                &assets.pvf
            )?);
            let object = StationaryObjectPacket {
                owner: Some([CREATURE_NETWORK, 21]),
                identity: [passive_network(0), 1],
                index: 60002,
                parameter: 0,
                direction: ObjectDirection::Right,
                position: [0; 3],
                data: [],
            };
            assert!(!room.receive(21, object.message(), &mut active, &assets.pvf)?);
            let pet = &room.creatures[&21];
            assert!(!pet.casting() && pet.pending.is_none() && pet.charge.is_none());
        }
        let mut canvas = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_CREATURE_UI_SCREEN_DIR") {
            let label = if practice { "practice" } else { "duel" };
            canvas.save(&Path::new(&dir).join(format!("creature-{label}.png")))?;
        }
        let mut ui = equipped(&assets, 11, 63040)?;
        press(
            &mut room,
            &mut active,
            &mut ui,
            &mut assets,
            &mut audio,
            now + 1,
        )?;
    }
    Ok(())
}

/// 88B6A0 仅给主人增加 18 的冥想。更换公开身份、饱食度归零和观察席切换都撤下旧增量。
#[test]
fn creature_pvp_passive() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut audio = SceneAudio::default();
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let (mut room, mut active, _) = setup_players(&mut assets, roster, &maps, 50025, 11, None)?;
    let mut ui = equipped(&assets, 11, 63011)?;
    profile(&mut assets, 21, 63011, true);
    let mut other = equipped(&assets, 21, 63011)?;
    room.member_equipment_in_scene(&mut assets, other.data.details.remove(0), Some(&active))?;
    let p = room.pvp.as_mut().unwrap();
    let start = p.start;
    p.update_clock(start, &room.combat.finale, &mut audio, &mut active.player)?;
    room.update_auras(&mut active, &assets.pvf, start)?;
    let rate =
        |actor: &ActiveCharacter| actor.player.runtime.attributes.integer("[mp regen speed]");
    let base = [rate(&active)?, rate(&room.others[0].active)?];
    for (step, expected) in [[15, 15], [15, 15], [15, 0], [0, 0]]
        .into_iter()
        .enumerate()
    {
        if step == 2 {
            profile(&mut assets, 21, 63011, false);
        }
        if step == 3 {
            ui.data.creatures.get_mut(&1).unwrap().stomach = 0;
        }
        let now = start + step as i32 + 1;
        room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, now)?;
        room.update_auras(&mut active, &assets.pvf, now)?;
        assert_eq!(
            [
                rate(&active)? - base[0],
                rate(&room.others[0].active)? - base[1]
            ],
            expected
        );
    }
    assert!(room.creatures.is_empty());
    ui.data.creatures.get_mut(&1).unwrap().stomach = 100;
    room.pvp.as_mut().unwrap().info.seats.changes[1].team = 3;
    room.advance_creatures(&mut assets, &mut active, &mut ui, &mut audio, start + 5)?;
    assert!(room.creatures.is_empty());
    Ok(())
}
