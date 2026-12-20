//! 用原 MAP、0x16 及真实召唤脚本检查第八席、回放和控制权。
use super::*;
use crate::{
    character::active_status::ActiveStatus,
    passive_object::{ObjectDefinition, fairy::Fairy},
};
use dnf_protocol::{
    peer::MAP_OBJECT_NETWORK,
    pvp::{PvpRoomInfo, PvpRoomState, PvpSeatInfo, PvpSeats},
};
use dnf_pvf::summon::Kind;

/// 两名参战者之间保留观察席和空席，不压缩第八席的网络域。
fn room_info(map: u16) -> PvpRoomInfo {
    let changes = (0..8)
        .map(|seat| {
            let (actor, team) = match seat {
                0 => (11, 1),
                4 => (33, 3),
                7 => (22, 2),
                _ => (u16::MAX, 0xff),
            };
            PvpSeatInfo { actor, team, seat }
        })
        .collect();
    PvpRoomInfo {
        title: 0,
        name: None,
        password: false,
        state: PvpRoomState {
            room: 1,
            state: 0,
            host: 0,
            map,
            mode: 1,
            extra: 0,
        },
        seats: PvpSeats {
            room: 1,
            mode: 1,
            changes,
        },
    }
}

/// 用测试地图的实际碰撞和职业角色，不把地下城怪物表带到对战房间。
fn setup(
    map: u16,
) -> Result<(
    Archive,
    Room,
    Battle,
    Battle,
    PlayerCharacter,
    PlayerCharacter,
)> {
    let (pvf, _, _, _) = fixture()?;
    let catalog = MapCatalog::load(&pvf)?;
    let data = &catalog.maps[&map];
    let collision = CNRDMap::load(&pvf, &data.path, &data.map)?;
    let entry = crate::dungeon::DungeonEntry::pvp(map, collision, [0; 4], 1, Default::default());
    let room = entry.room().unwrap();
    let mut host = Battle::load(&pvf, &catalog, room, false, 0)?;
    let mut guest = Battle::load(&pvf, &catalog, room, false, 0)?;
    let mut local = actor(&pvf, 11, [180, 200, 0])?;
    let mut remote = actor(&pvf, 22, [450, 250, 0])?;
    let info = room_info(map);
    for (b, p, id) in [(&mut host, &mut local, 11), (&mut guest, &mut remote, 22)] {
        b.install_control(id, None, 0);
        b.install_pvp_control(&info)?;
        assert_eq!(b.roster.group(33), None);
        assert_eq!(b.roster.group(22), Some(1));
        assert_eq!(b.roster.members[7], Some(22));
        p.runtime.pvp_group = b.roster.group(id);
        p.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
    }
    Ok((pvf, entry.room.unwrap(), host, guest, local, remote))
}

/// 保留 16 原字段，改由第八席生成指定模板。控制者单独由房主送达。
fn spawn(
    pvf: &Archive,
    room: &Room,
    host: &mut Battle,
    guest: &mut Battle,
    owner: &mut PlayerCharacter,
    index: u16,
    pos: [i32; 3],
) -> Result<[u16; 2]> {
    let mut p = native_summon()?;
    p.source = [0x111, 22];
    p.team = 1;
    let row = &mut p.monsters[0];
    row.index = index;
    row.level = 1;
    row.identity = [0xf007, index];
    row.position = pos.map(|v| v as i16);
    row.action = 0;
    row.data.clear();
    row.parameters.as_mut().unwrap().lifetime = 60000;
    let mut invalid = p.clone();
    invalid.team = 0;
    assert!(!host.receive_summon(pvf, &room.collision, owner, invalid, 0)?);
    let id = guest.summon(pvf, &room.collision, owner, p.clone(), 0)?[0];
    assert!(host.receive_summon(pvf, &room.collision, owner, p, 0)?);
    assert!(!guest.receive_master(11, id, 33));
    assert!(guest.receive_master(11, id, 22));
    host.monsters.last_mut().unwrap().set_master(Some(22), 0);
    for b in [host, guest] {
        let m = b.monsters.last_mut().unwrap();
        m.animation.advance(1)?;
        assert_eq!(m.team(), 1);
        assert_eq!(m.identity(), id);
    }
    Ok(id)
}

/// 使用原 OBJ 的帧、脚底、攻击资料和阵营。
fn device(pvf: &Archive, index: u32, pos: [i32; 3], remote: bool) -> Result<ObjectWorld> {
    let mut w = ObjectWorld::default();
    w.install_map_control(Arc::from([]), remote);
    w.create_stationary(
        Arc::new(ObjectDefinition::load(pvf, index)?),
        pos,
        true,
        0,
        0,
        (MAP_OBJECT_NETWORK, Some(8)),
    )?;
    w.advance(1, [0; 3], true)?;
    Ok(w)
}

/// 同处毒沼，免疫类不挂接，普通怪物只减两成。只有控制方可以触发中毒。
#[test]
fn swamp() -> Result<()> {
    let (pvf, room, mut host, mut guest, mut local, mut remote) = setup(50039)?;
    let pos = [265, 223, 0];
    for index in [1, 5001] {
        spawn(&pvf, &room, &mut host, &mut guest, &mut remote, index, pos)?;
    }
    let pool = device(&pvf, 1011, pos, false)?;
    for (battle, player) in [(&mut host, &mut local), (&mut guest, &mut remote)] {
        let rate = battle.monsters[0].movement_rate();
        let immune = battle.monsters[1].movement_rate();
        for now in [10, 1010, 1011] {
            let mut changes = vec![];
            battle.advance_summon_fields(
                &pool,
                &room.collision,
                player,
                &mut changes,
                true,
                true,
                now,
            )?;
            assert_eq!(
                changes
                    .iter()
                    .map(|(id, c)| (*id, c.kind, c.value))
                    .collect::<Vec<_>>(),
                vec![([0xf007, 1], 11, -20.), ([0xf007, 1], 8, -20.)]
            );
            battle.sync_equipment_auras(std::iter::empty(), &changes)?;
            assert_eq!(
                battle.monsters[0].movement_rate(),
                (rate as f32 * 0.8) as i32
            );
            assert_eq!(battle.monsters[1].movement_rate(), immune);
            assert_eq!(
                battle.monsters[0]
                    .statuses
                    .as_ref()
                    .is_some_and(|s| s.has(ActiveStatus::Poison)),
                now > 1010 && battle.local_actor() == 22
            );
            assert!(battle.monsters[1].statuses.is_none());
        }
        battle.monsters[0].position[0] += 500.;
        let mut changes = vec![];
        battle.advance_summon_fields(
            &pool,
            &room.collision,
            player,
            &mut changes,
            true,
            true,
            1061,
        )?;
        assert!(changes.is_empty());
        battle.sync_equipment_auras(std::iter::empty(), &changes)?;
        assert_eq!(battle.monsters[0].movement_rate(), rate);
    }
    let packet = guest.monsters[0].statuses.as_ref().unwrap().outgoing[0].clone();
    let source = crate::character::active_status::ActiveStatusSource {
        identity: Some([MAP_OBJECT_NETWORK, 8]),
        ..Default::default()
    };
    assert!(!host.receive_monster_status(&pvf, 33, &packet, source, 1062)?);
    assert!(host.receive_monster_status(&pvf, 22, &packet, source, 1062)?);
    Ok(())
}

/// 多只召唤物接触同一地刺时各有两秒间隔，控制方 13 和 14 分开回放。
#[test]
fn needle() -> Result<()> {
    let (pvf, room, mut host, mut guest, mut local, mut remote) = setup(50037)?;
    let pos = [760, 247, 0];
    for index in [1, 1000] {
        spawn(&pvf, &room, &mut host, &mut guest, &mut remote, index, pos)?;
    }
    let mut obj = device(&pvf, 1014, pos, true)?;
    let mut copy = device(&pvf, 1014, pos, false)?;
    let o = &mut obj.instances[0];
    let other = &mut copy.instances[0];
    host.attack_summons(other, &mut local, 5)?;
    assert!(host.hits.is_empty());
    guest.attack_summons(o, &mut remote, 5)?;
    assert_eq!(guest.hits.len(), 2);
    for (i, p) in guest.hits.iter().enumerate() {
        let hp = host.monsters[i].hp;
        assert!(!host.receive_summon_field_hit(33, other, &mut local, p, 5)?);
        assert!(host.receive_summon_field_hit(22, other, &mut local, p, 5)?);
        assert_eq!(host.monsters[i].hp, hp);
        if !p.stuck {
            let report = guest.monsters[i].take_damage_reports().remove(0);
            assert!(report.hp < hp);
            assert!(host.receive_damage(22, report, &room.collision)?);
            assert_eq!(host.monsters[i].hp, guest.monsters[i].hp);
        }
    }
    assert!(
        host.monsters
            .iter()
            .zip(&guest.monsters)
            .any(|(m, _)| m.hp < m.max_hp())
    );
    for m in &mut guest.monsters {
        assert!(!m.field.needle_contact(2005));
        assert!(m.field.needle_contact(2006));
    }
    Ok(())
}

/// APC 按组接收加速，沼泽全额投影，拒绝由怪物所有者跨队分发。
#[test]
fn group_apc() -> Result<()> {
    use crate::character::equipment_effects::summon::{SummonRequest, Summons};
    let (pvf, room, mut host, mut guest, mut local, mut player) = setup(50038)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let pos = [445, 284, 0];
    let owner = [0x111, 22];
    let mut pending = Summons::default();
    let mut remote = Summons::default();
    for (kind, index, level, duration) in [
        (Kind::Apc, 20405, 55, 30000),
        (Kind::Monster, 1000, 50, 60000),
    ] {
        for (list, replica) in [(&mut pending, false), (&mut remote, true)] {
            assert!(list.create_at(
                &pvf,
                SummonRequest {
                    owner,
                    target: pos,
                    right: true,
                    kind,
                    index,
                    level,
                    duration,
                    limit: 1,
                },
                0,
                1,
                false
            )?);
            let s = list.0.last_mut().unwrap();
            s.bind_summon(
                0xf007,
                replica,
                owner,
                SummonOptions::action(duration, kind == Kind::Apc),
                [130, 120],
                None,
            )?;
        }
    }
    for msg in pending.publish(&mut player.objects, &[owner, [0x111, 11]], 0)? {
        let p = SummonActorPacket::decode(msg.opcode, &msg.body)?;
        assert!(remote.receive_creation(&pvf, owner, p, 0)?);
        assert!(!remote.receive_creation(&pvf, owner, p, 0)?);
    }
    for (battle, list, p) in [
        (&mut host, &mut remote, &mut local),
        (&mut guest, &mut pending, &mut player),
    ] {
        battle.install_equipment_summons(
            &pvf,
            &room.collision,
            &room,
            &catalog,
            &rules,
            list,
            &[],
            p,
            0,
        )?;
        assert_eq!((battle.apcs.len(), battle.monsters.len()), (1, 1));
        assert!(list.0.iter().all(|s| s.in_battle));
        assert_eq!(battle.apcs[0].player.runtime.pvp_group, Some(1));
        assert_eq!(battle.monsters[0].identity()[0], 0xf007);
    }
    assert_eq!(guest.apcs[0].identity(), host.apcs[0].identity());
    assert_eq!(guest.monsters[0].identity(), host.monsters[0].identity());
    let pool = device(&pvf, 1008, pos, true)?;
    let mut rows = vec![];
    guest.advance_summon_fields(
        &pool,
        &room.collision,
        &mut player,
        &mut rows,
        true,
        true,
        10,
    )?;
    assert_eq!(
        rows.iter()
            .filter(|(id, _)| *id == guest.apcs[0].identity())
            .map(|(_, c)| (c.kind, c.value))
            .collect::<Vec<_>>(),
        vec![(11, -40.), (8, -40.)]
    );
    let obj = ObjectDefinition::load(&pvf, 2610)?;
    let f = Fairy::from_index(2610).unwrap();
    assert!(f.group);
    let effect = f.effect(&obj.document.int_data)?;
    let a = &mut guest.apcs[0];
    for team in [0, 1] {
        a.receive_group_fairy(&effect, [0xf000, 16], team, &guest.rules, &pvf, 20)?;
        assert_eq!(
            a.player.runtime.has_active_status(ActiveStatus::Haste),
            team == 1
        );
    }
    let start = a.player.runtime.position();
    let mut fan = device(&pvf, 269, [start[0] - 60, start[1], 0], true)?;
    fan.install_map_control(Arc::from([a.candidate()?]), true);
    fan.update_devices(&pvf, 0, &mut ObjectWorld::default(), 251)?;
    for now in [251, 281] {
        guest.advance_summon_fields(
            &fan,
            &room.collision,
            &mut player,
            &mut Vec::new(),
            true,
            true,
            now,
        )?;
    }
    assert_eq!(guest.apcs[0].player.runtime.position()[0], start[0] + 2);
    guest.update(&mut player, &room.collision, 300, &[])?;

    // 只剩一个 APC 时，模拟客户端先删除已经退场的本体，再收集这一帧的通知。
    guest.monsters.clear();
    let id = guest.apcs[0].identity();
    assert!(guest.apcs[0].begin_unsummon(400)?);
    guest.install_equipment_summons(
        &pvf,
        &room.collision,
        &room,
        &catalog,
        &rules,
        &mut pending,
        &[],
        &mut player,
        1250,
    )?;
    assert!(guest.retired_equipment_apc(0));
    guest.apcs.remove(0);
    assert!(guest.has_summon_work());
    let mut messages = Vec::new();
    guest.collect_peer(owner, [0; 2], 1250, &mut messages)?;
    assert_eq!(
        messages
            .iter()
            .filter_map(|m| m.destroyed_apc())
            .collect::<Vec<_>>(),
        [id[1]]
    );
    assert!(!guest.has_summon_work());
    Ok(())
}

/// 从管理者实际创建预警和雪块。落地后命中一次，使用 48045 的 ATK、控制者与来源。
#[test]
fn snow() -> Result<()> {
    let (pvf, room, mut host, mut guest, mut local, mut remote) = setup(50019)?;
    let pos = [1325, 298, 0];
    let id = spawn(&pvf, &room, &mut host, &mut guest, &mut remote, 1, pos)?;
    let mut w = device(&pvf, 48047, pos, false)?;
    local
        .objects
        .install_scene([0x111, 11], false, Arc::from([]));
    w.instances[0].drop_snow([pos[0], pos[1], 400]);
    w.route_map_children(0, &mut local.objects);
    crate::particle_scene::ParticleScene::default().advance(&pvf, &mut local.objects, 1)?;
    for now in (41..5000).step_by(20) {
        local.objects.advance(now, [0; 3], true)?;
        for o in local
            .objects
            .instances
            .iter_mut()
            .filter(|o| o.definition.index == 48045)
        {
            guest.attack_summons(o, &mut remote, now)?;
            if let Some(p) = guest.hits.first() {
                assert_eq!((p.attacker, p.target), (o.local_identity(), id));
                assert!(!p.stuck);
                assert!(guest.monsters[0].hp < guest.monsters[0].max_hp());
                guest.attack_summons(o, &mut remote, now + 1)?;
                assert_eq!(guest.hits.len(), 1);
                return Ok(());
            }
        }
    }
    anyhow::bail!("missing snow hit")
}
