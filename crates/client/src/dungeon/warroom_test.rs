//! 原 MAP、角色详情和怪物工厂的宽屏回放，特意从最后一席开始。
use super::*;
use crate::{canvas::Canvas, font::Font, game_ui::GameUi};
use dnf_protocol::{
    dungeon::{MONSTER_DIED, MonsterDied},
    player::PlayerData,
    warroom::{self as wire, Notification, Seat, Spawn, WarRoomInfo, WarRoomResult},
};
use dnf_pvf::town::dungeon::WarRoomEqualize;
use std::collections::BTreeMap;
#[path = "warroom/touch_revival_test.rs"]
mod touch_revival;

/// 89 入场、88 锁房、90/91 启动与生成、38 击杀、95 复活及 92 后不再生成。
#[test]
fn warroom_eight_seats_three_bands() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    benchmark_room::mount_battle_assets(&mut assets)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let levels = WarRoomEqualize::load(&assets.pvf)?;
    assert_eq!(levels.levels.len(), 3);
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    for (i, level) in levels.levels.iter().enumerate() {
        let mut characters = BTreeMap::new();
        let mut data = PlayerData {
            actor_id: Some(18),
            ..Default::default()
        };
        for id in 11..=18 {
            characters.insert(
                id,
                Character {
                    slot: id,
                    name: format!("角色{id}"),
                    job: 0,
                    growth: 0,
                    level: level.minimum,
                    pvp_grade: 0,
                    appearance: vec![],
                },
            );
            data.details.push(benchmark_room::swordman_details(
                &assets,
                id,
                level.minimum as i8,
            )?);
        }
        let mut local = ActiveCharacter::from_assets(
            &mut assets,
            &characters[&18],
            data.local_details().unwrap(),
            false,
            0,
        )?;
        let mut info = WarRoomInfo {
            room: 1 + i as u16,
            map: 45000 + i as u16,
            level_separation: i as u8,
            dungeon_kind: 0,
            list_index: 1,
            state: wire::WAIT,
            seats: [Seat {
                state: wire::OPEN,
                actor: u16::MAX,
            }; 8],
        };
        info.seats[7] = Seat {
            state: 0,
            actor: 18,
        };
        let mut room = DungeonScene::load_war(
            &mut assets,
            &maps,
            &mut local,
            &characters,
            &data,
            info.clone(),
            level,
            0,
        )?;
        room.start_actor_clocks(&mut local, 0)?;
        let mut ui = GameUi::default();
        let mut audio = crate::audio::SceneAudio::default();
        room.update(&mut assets, &mut local, 16, 16, true, &mut audio, &mut ui)?;
        assert_eq!(room.local_seat, Some(7));
        assert_eq!(room.war_minimum(), Some(2));
        assert_eq!(room.war.as_ref().unwrap().room.dungeon, 2000 + i as u16);
        assert_eq!(local.player.runtime.pvp_group, Some(10));
        assert!(room.others.is_empty());
        assert!(room.combat.battle.is_host());
        room.scene(&mut assets, &mut font, &local)?
            .render(&mut assets, &mut font, &mut canvas)?;
        for (n, seat) in info.seats.iter_mut().enumerate() {
            *seat = Seat {
                state: 1 + (n % 2) as u8,
                actor: 11 + n as u16,
            };
        }
        for (n, state) in [wire::READY, wire::READY_LOCK, wire::BATTLE_SPAWN]
            .into_iter()
            .enumerate()
        {
            info.state = state;
            let t = 32 + 16 * n as i32;
            room.sync_war(
                &mut assets,
                &mut local,
                &characters,
                &data,
                info.clone(),
                t,
                &mut audio,
            )?;
            room.update(
                &mut assets,
                &mut local,
                t,
                t as u64,
                true,
                &mut audio,
                &mut ui,
            )?;
            assert!(!room.war.as_ref().unwrap().live());
        }
        assert_eq!(room.others.len(), 7);
        assert_eq!(local.player.runtime.pvp_group, Some(1));
        assert_eq!(room.combat.battle.host_actor(), 11);
        assert!(room.commands.is_empty());
        let rows = (0..4)
            .map(|kind| Spawn {
                uid: 100 + u16::from(kind),
                kind,
                sequence: 0,
                level: level.basis,
                position: kind,
                interval: 16,
            })
            .collect();
        room.war_notification(&Notification::Start.frame()?, 80, &mut local)?;
        room.war_notification(&Notification::Monsters(4, rows).frame()?, 80, &mut local)?;
        // 首帧尚未安装 211h，对端先收到 0C。只接受控制席和本波已登记的 UID。
        let hp = |uid, requested| {
            dnf_protocol::peer::HpPacket {
                identity: [0x211, uid],
                requested,
                decrease: 1,
            }
            .message()
        };
        assert!(!room.receive(12, hp(100, 2), &mut local, &assets.pvf)?);
        assert!(!room.receive(11, hp(99, 2), &mut local, &assets.pvf)?);
        assert!(room.receive(11, hp(100, 3), &mut local, &assets.pvf)?);
        assert!(room.receive(11, hp(100, 2), &mut local, &assets.pvf)?);
        assert!(!room.receive(12, hp(100, 1), &mut local, &assets.pvf)?);
        // 04 的完整运动及其增量都先于生成帧到达，不能在慢端漏掉第一份解码基准。
        let [x, y, _] = room
            .war
            .as_ref()
            .unwrap()
            .room
            .area
            .map
            .dungeon
            .monster_spawn_pos[0];
        let motion = dnf_protocol::peer::MotionPacket {
            object: [0x211, 100],
            owner: [0x111, 11],
            room: room.combat.position,
            position: [x as f32, y as f32, 0.],
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [0; 3],
            direction: 0,
        };
        let mut message = dnf_protocol::peer::ObjectMessage::Motion(motion).message()?;
        assert!(room.receive(11, message.clone(), &mut local, &assets.pvf)?);
        let next = dnf_protocol::peer::MotionPacket {
            direction: 1,
            ..motion
        };
        message.body = next.encode_after(&motion);
        assert!(room.receive(11, message, &mut local, &assets.pvf)?);
        for now in [96, 112, 128, 144, 160] {
            room.update(
                &mut assets,
                &mut local,
                now,
                now as u64,
                true,
                &mut audio,
                &mut ui,
            )?;
        }
        assert_eq!(room.combat.battle.monsters.len(), 4);
        assert_eq!(room.combat.battle.monsters[0].hp, 2);
        assert_eq!(room.combat.battle.motion(next.object), Some(next));
        room.scene(&mut assets, &mut font, &local)?
            .render(&mut assets, &mut font, &mut canvas)?;
        if let Some(folder) = std::env::var_os("DNF_WARROOM_FRAMES") {
            canvas
                .save(&std::path::Path::new(&folder).join(format!("war-map-{}.png", info.map)))?;
        }
        let body = MonsterDied {
            uid: 100,
            drops: vec![],
            marks: u8::MAX,
            boss: None,
        }
        .body()?;
        assert!(
            room.battle_frame(
                &mut assets,
                &Frame {
                    kind: 0,
                    opcode: MONSTER_DIED,
                    body
                },
                7,
                &mut local
            )?
            .is_none()
        );
        assert_eq!(room.war_kills(), Some((1, 4, Some(0))));
        // 同一 UID 重投以及上一波延迟回执均不允许累计第二次。
        let died = |uid| -> Result<Frame> {
            Ok(Frame {
                kind: 0,
                opcode: MONSTER_DIED,
                body: MonsterDied {
                    uid,
                    drops: vec![],
                    marks: u8::MAX,
                    boss: None,
                }
                .body()?,
            })
        };
        room.battle_frame(&mut assets, &died(100)?, 7, &mut local)?;
        assert_eq!(room.war_kills(), Some((1, 4, Some(0))));
        room.war_life(&assets, &mut local, 18, 0, 0, 176)?;
        assert!(local.player.runtime.hp.dead);
        room.war_life(&assets, &mut local, 18, 1, 1, 192)?;
        assert!(!local.player.runtime.hp.dead);
        room.add_war_points(7, 17);
        // 最后一只怪物的死亡回执先到，随后角色的 95 被拒。本波不能连续重试。
        let runtime = &mut local.player.runtime;
        runtime.assign_hp(0, true);
        runtime.action.state = dnf_game::character::state::CharacterState::Dead;
        runtime.resources.state_started_ms = runtime.resources.now_ms - 1000;
        room.report_war_death(&local)?;
        assert_eq!(room.commands.pop(), Some((95, vec![wire::OPEN])));
        assert!(room.death_sent);
        room.reject_war_death();
        room.report_war_death(&local)?;
        assert!(!room.death_sent && room.commands.is_empty());
        for state in [wire::BATTLE_PAUSE, wire::BATTLE_SPAWN, wire::RESULT] {
            info.state = state;
            room.sync_war(
                &mut assets,
                &mut local,
                &characters,
                &data,
                info.clone(),
                if state == wire::RESULT { 240 } else { 208 },
                &mut audio,
            )?;
            assert!(!room.war.as_ref().unwrap().live());
            assert!(room.combat.battle.monsters.iter().all(|m| !m.hostile));
            if state == wire::BATTLE_PAUSE {
                room.update(&mut assets, &mut local, 208, 208, true, &mut audio, &mut ui)?;
                assert_eq!(room.war_progress().unwrap().0, 1);
            }
            if state == wire::BATTLE_SPAWN {
                assert_eq!(room.war_points().unwrap().1[7], 17);
                assert_eq!(room.war_progress().unwrap().0, 2);
                assert!(local.player.runtime.defense.protected);
                let row = Spawn {
                    uid: 800,
                    kind: 0,
                    sequence: 0,
                    level: level.basis,
                    position: 0,
                    interval: 16,
                };
                room.war_notification(
                    &Notification::Monsters(4, vec![Spawn { uid: 799, ..row }, row]).frame()?,
                    208,
                    &mut local,
                )?;
                // 新波仍然死亡才允许重报。即使拒绝应答晚于死亡通知，也不得清除服务端确认。
                room.report_war_death(&local)?;
                assert_eq!(room.commands.pop(), Some((95, vec![wire::OPEN])));
                room.war_life(&assets, &mut local, 18, 0, 0, 208)?;
                room.reject_war_death();
                room.report_war_death(&local)?;
                assert!(room.death_sent && room.commands.is_empty());
                room.war_life(&assets, &mut local, 18, 1, 1, 208)?;
                assert!(!room.death_sent && !local.player.runtime.hp.dead);
                assert_eq!(room.war_kills(), Some((0, 2, None)));
                room.battle_frame(&mut assets, &died(100)?, 7, &mut local)?;
                assert!(room.receive(11, hp(799, 2), &mut local, &assets.pvf)?);
                room.battle_frame(&mut assets, &died(799)?, 7, &mut local)?;
                assert!(!room.receive(11, hp(799, 1), &mut local, &assets.pvf)?);
                assert_eq!(room.war_kills(), Some((1, 2, Some(0))));
                room.update(&mut assets, &mut local, 224, 224, true, &mut audio, &mut ui)?;
                assert_eq!(room.war_kills(), Some((1, 2, Some(16))));
                assert!(
                    room.combat
                        .battle
                        .monsters
                        .iter()
                        .all(|m| m.info.monster_unique_id != 799)
                );
                assert!(
                    room.combat
                        .battle
                        .monsters
                        .iter()
                        .any(|m| m.info.monster_unique_id == 800)
                );
                // 第八席仍可用 F9 到 F12 指定前四席，第五席阵亡不能占用截图键。
                for id in [11, 14, 15] {
                    room.war_life(&assets, &mut local, id, 0, 0, 224)?;
                }
                assert_eq!(room.coin_key(&local, "F9"), Some(0));
                assert_eq!(room.coin_key(&local, "F12"), Some(3));
                assert_eq!(room.coin_key(&local, "PrintScreen"), None);
                if i == 0 {
                    touch_revival::check(&mut room, &mut local, &mut assets, &mut font, &ui)?;
                }
            }
        }
        let result = WarRoomResult {
            finish_point: 1,
            sp: 0,
            original: 42,
            avatar: 0,
            premium: 0,
            channel: 0,
            member: 0,
        };
        room.war_notification(&Notification::Result(result).frame()?, 240, &mut local)?;
        room.update(&mut assets, &mut local, 240, 240, true, &mut audio, &mut ui)?;
        assert_eq!(room.war.as_ref().unwrap().room.result, Some(result));
        assert!(!room.combat.cleared);
    }
    Ok(())
}
