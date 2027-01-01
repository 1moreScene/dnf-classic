//! 以两塔的实际 DGN 和通知 155 复核连续换层时的角色、物件与受控动作。
use super::*;
use dnf_game::character::{StateRequest, active_status::ActiveStatus};
use dnf_protocol::{
    dungeon::{MapCreateInfo, Notification, SelectDungeon},
    party::Party,
    player::PlayerData,
};
use dnf_pvf::town::WorldMap;

/// 读取 DGN 排定的下一张地图，测试时不生成会打断普攻的敌人。
fn next_floor(entry: &DungeonEntry) -> Result<Frame> {
    let (floor, map_index, _) = entry.next_tower_map().unwrap();
    Notification::StartDeathTowerMap {
        floor,
        map_random_seed: u32::from(map_index),
        map: MapCreateInfo {
            map_index,
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        },
    }
    .frame()
}

/// 按控制端的普攻通知实际分派装备事件。一次进入只允许生成一个对象。
fn shoot(
    room: &mut DungeonScene,
    actor: &mut ActiveCharacter,
    assets: &Assets,
    now: i32,
) -> Result<()> {
    let r = &mut actor.player.runtime;
    r.resources.now_ms = now;
    assert!(
        r.queue
            .addSetStatePacket(CharacterState::NormalAttack, vec![0], 1, true, false)
    );
    actor
        .player
        .apply_notifications(Some(&mut room.outgoing))?;
    room.equipment_state_changed(actor, &assets.pvf, now)?;
    let objects = &actor.player.objects.instances;
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].definition.index, 8085);
    assert_eq!(
        room.outgoing
            .drain(..)
            .map(|m| m.opcode)
            .collect::<Vec<_>>(),
        [0x05, 0x2D, 0x15]
    );
    Ok(())
}

/// 先在出手期间换层，再在被抓取期间换层。分别覆盖本机与接收端的动作恢复。
#[test]
fn tower_floor_actions() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::dungeon::benchmark_room::mount_battle_assets(&mut assets)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let gate = WorldMap::load(&assets.pvf, 100)?;
    for dungeon_index in [11000, 11001] {
        let mut entry = DungeonEntry::select(
            &assets.pvf,
            &gate,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        entry.notify(&assets.pvf, &maps, &entry.tower_info().unwrap().frame()?)?;
        entry.notify(&assets.pvf, &maps, &next_floor(&entry)?)?;
        let (mut role, mut details) = loadout(&assets, 9)?;
        role.appearance[0].item = 28284;
        details.equipment.truncate(1);
        details.equipment[0].id = 28284;
        details.skills.push([46, 1]);
        let mut actor = ActiveCharacter::from_assets(&mut assets, &role, &details, false, 0)?;
        actor.player.runtime.controlling = true;
        actor.player.usage.mp.value = 1;
        let mut room = DungeonScene::load(&mut assets, entry, &maps, &mut actor, role, 0, 0)?;
        assert_eq!(
            actor.player.usage.mp.value,
            actor.player.skill_environment.maximum_mp
        );
        let (other, details) = loadout(&assets, 10)?;
        room.install_party(
            &mut assets,
            Some(Party {
                id: 1,
                title: 0,
                capacity: 2,
                members: [Some(9), Some(10), None, None],
                leader: 0,
            }),
            9,
            &BTreeMap::from([(10, other)]),
            &PlayerData {
                details: vec![details],
                ..Default::default()
            },
            0,
        )?;
        room.entry.release_loading()?;
        room.update_auras(&mut actor, &assets.pvf, 100)?;
        actor.player.runtime.hp.value = 7;
        actor.player.usage.mp.value = 3;
        // 上挑的冷却跨过两次换层，不能跟异常状态一起重置。
        actor
            .player
            .runtime
            .skills
            .skills
            .get_mut(&46)
            .unwrap()
            .set_cool_time(5000, 100);
        for now in [200, 400] {
            shoot(&mut room, &mut actor, &assets, now - 100)?;
            if now == 400 {
                assert!(actor.player.runtime.update_object_hold(true, false, None));
                actor.player.apply_notifications(None)?;
                assert_eq!(GetState(&actor.player.runtime.action), CharacterState::Down);
                assert!(actor.player.runtime.queue.addSetStatePacket(
                    CharacterState::Down,
                    vec![],
                    3,
                    true,
                    false
                ));
                let r = &mut actor.player.runtime;
                r.queue.setEnableChangeState(false);
                r.attack_enabled = false;
                r.hit_enabled = false;
                r.pause_for_hit(500)?;
                assert!(r.set_active_status(
                    ActiveStatus::Hold,
                    1,
                    5000,
                    &[],
                    Default::default()
                )?);
                assert!(r.movement.direction_request_blocked);
            }
            let remote = &mut room.others[0].active.player;
            remote.runtime.resources.now_ms = now - 100;
            assert!(remote.runtime.set_active_status(
                ActiveStatus::Freeze,
                1,
                5000,
                &[],
                Default::default()
            )?);
            remote.receive_state(&StateRequest {
                state: CharacterState::Down,
                arguments: vec![],
                priority: 3,
                sent: true,
            })?;
            assert_eq!(GetState(&remote.runtime.action), CharacterState::Down);
            let frame = next_floor(&room.entry)?;
            room.change_room(
                &mut assets,
                &maps,
                &frame,
                &mut actor,
                &mut Default::default(),
                now,
            )?;
            room.entry.release_loading()?;
            assert!(actor.player.objects.instances.is_empty());
            room.equipment_state_changed(&mut actor, &assets.pvf, now)?;
            assert!(
                actor.player.objects.instances.is_empty(),
                "换层重发光炎剑火球，地下城 {dungeon_index}"
            );
            assert!(room.outgoing.is_empty());
            for a in [&actor, &room.others[0].active] {
                let r = &a.player.runtime;
                assert_eq!(GetState(&r.action), CharacterState::Standing);
                assert!(r.queue.getSendState().is_none());
                assert!(r.resources.statuses.active().next().is_none());
                assert!(
                    r.queue.enabled && r.attack_enabled && r.hit_enabled && r.damage_box_enabled
                );
                assert!(!r.movement.direction_request_blocked && r.hit_pause.is_none());
                let (_, clock) = r.resources.motions.getCurrentAnimation().unwrap();
                assert!(!clock.IsPause());
            }
            assert_eq!(
                (actor.player.runtime.hp.value, actor.player.usage.mp.value),
                (7, 3)
            );
            assert_eq!(
                actor.player.runtime.skills.skills[&46].remaining_cool_time(now),
                5100 - now
            );
        }
        shoot(&mut room, &mut actor, &assets, 500)?;
        // 换层时队友已经阵亡，角色复位不能复活他或盖掉死亡动作。
        let dead = &mut room.others[0].active.player.runtime;
        dead.assign_hp(0, true);
        assert!(dead.hp.dead);
        dead.attack_enabled = false;
        let frame = next_floor(&room.entry)?;
        room.change_room(
            &mut assets,
            &maps,
            &frame,
            &mut actor,
            &mut Default::default(),
            600,
        )?;
        let dead = &room.others[0].active.player.runtime;
        assert!(dead.hp.dead && !dead.attack_enabled);
        assert_eq!(dead.hp.value, 0);
    }
    Ok(())
}
