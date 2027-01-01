//! 真实战场八席，蓝队跨首尾两席，另有红队和自由席。
use super::*;
use crate::game_ui::GameUi;
use dnf_game::character::{StateRequest, attribute_record::AttributeRecord};
use dnf_protocol::{
    peer::{ObjectMessage, SetStatePacket, SummonCircleData, UseItemPacket},
    player::{CharacterStats, PlayerData},
    warroom::{self as wire, Notification, Seat, Spawn, WarRoomInfo},
};
use dnf_pvf::town::dungeon::WarRoomEqualize;

/// 多个视角共用同一份战斗素材和角色情报。
fn open_assets() -> Result<Assets> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    benchmark_room::mount_battle_assets(&mut assets)?;
    Ok(assets)
}

/// 使用相同的 CHR、EQU、技能和战场天平，从不同席位装配同一间战场。
fn mixed_room(
    assets: &mut Assets,
    actor: u16,
) -> Result<(DungeonScene, ActiveCharacter, ActiveCharacter)> {
    let maps = MapCatalog::load(&assets.pvf)?;
    let levels = WarRoomEqualize::load(&assets.pvf)?;
    let level = &levels.levels[2];
    let mut characters = BTreeMap::new();
    let mut data = PlayerData {
        actor_id: Some(actor),
        ..Default::default()
    };
    for id in 11..=18 {
        let mut ch = Character {
            slot: id,
            name: format!("角色{id}"),
            job: 0,
            growth: 0,
            level: level.basis,
            pvp_grade: 0,
            appearance: vec![],
        };
        let mut details = benchmark_room::swordman_details(assets, id, level.basis as i8)?;
        if id == 18 {
            ch.job = 3;
            ch.growth = 2;
            ch.appearance = dnf_protocol::default_appearance(ch.job)?;
            let weapon = ch.appearance.iter_mut().find(|v| v.slot == 9).unwrap();
            weapon.item = 33622;
            weapon.look = weapon.item;
            details.equipment[0].id = weapon.item;
            details.equipment[0].look = weapon.look;
            details.equipment[0].durability = 1;
            let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
            details.stats = CharacterStats::new(
                AttributeRecord::for_level(&doc, level.basis as i8, ch.grow_type())?.wire(100),
            )?;
            details.skills = vec![[25, 10]];
        }
        characters.insert(id, ch);
        data.details.push(details);
    }
    let mut local = ActiveCharacter::from_assets(
        assets,
        &characters[&actor],
        data.local_details().unwrap(),
        false,
        0,
    )?;
    let info = WarRoomInfo {
        room: 1,
        map: 45002,
        level_separation: 2,
        dungeon_kind: 0,
        list_index: 1,
        state: wire::BATTLE_SPAWN,
        seats: std::array::from_fn(|i| Seat {
            state: [2, 1, 0, 1, 0, 1, 0, 2][i],
            actor: 11 + i as u16,
        }),
    };
    let mut room = DungeonScene::load_war(
        assets,
        &maps,
        &mut local,
        &characters,
        &data,
        info,
        level,
        0,
    )?;
    // 本用例直接进入阶段 3，补上待机首帧在装备事件前完成的地图机关和等级绑定。
    room.bind_map_contents(&local)?;
    room.war_notification(&Notification::Start.frame()?, 0, &mut local)?;
    let spawn = Spawn {
        uid: 100,
        kind: 0,
        sequence: 0,
        level: level.basis,
        position: 0,
        interval: 16,
    };
    room.war_notification(
        &Notification::Monsters(4, vec![spawn]).frame()?,
        0,
        &mut local,
    )?;
    let mut mage =
        ActiveCharacter::from_assets(assets, &characters[&18], &data.details[7], false, 0)?;
    let pvf = &assets.pvf;
    mage.install_war_room(pvf, &characters[&18], &data.details[7], false, level)?;
    for a in std::iter::once(&mut local).chain(room.others.iter_mut().map(|m| &mut m.active)) {
        let r = &mut a.player.runtime;
        r.physics.axes[0].position = 300. + f32::from(a.actor_id);
        r.physics.axes[1].position = 200.;
    }
    Ok((room, local, mage))
}

/// 蓝队首尾两席的药剂、装备及召唤，使用实际目标组号发送并接收。
#[test]
fn warroom_mixed_groups() -> Result<()> {
    let mut assets = open_assets()?;
    let (mut room, mut local, mut mage) = mixed_room(&mut assets, 11)?;
    let pvf = &assets.pvf;
    let mut attack = BTreeMap::new();
    for a in std::iter::once(&local).chain(room.others.iter().map(|m| &m.active)) {
        attack.insert(
            a.actor_id,
            a.player.runtime.attributes.integer("[physical attack]")?,
        );
    }
    assert_eq!(attack.len(), 8);

    // 所有人在附魔范围内，只有两名蓝队角色获得 13h 和 18h 的队友加成。
    room.outgoing.clear();
    room.used_stackable(&mut local, pvf, 1017, 90000, &mut Default::default())?;
    assert_eq!(
        room.outgoing.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [0x18, 0x15, 0x13, 0x13, 0x17]
    );
    let stats = UseItemPacket {
        identity: [0x111, 18],
        item: 1028,
        time: 140000,
    };
    assert!(room.receive(18, stats.message(), &mut local, pvf)?);
    for a in std::iter::once(&local).chain(room.others.iter().map(|m| &m.active)) {
        let ally = matches!(a.actor_id, 11 | 18);
        let r = &a.player.runtime;
        assert_eq!(r.resources.enchantments.len(), usize::from(ally));
        assert_eq!(
            r.attributes.integer("[physical attack]")?,
            attack[&a.actor_id] + if ally { 15 } else { 0 }
        );
    }

    // 在同一条装备事件中先选同队，再切换到指定的敌方。每个落点都继承来源组号。
    let item = 33656;
    local.effects.install(&[EffectSource {
        enchant: None,
        item,
        slot: assets.equipped_catalog()?.get(item)?.slot,
        set: None,
        aura: None,
        conditions: vec![dnf_pvf::equipment::EquipmentCondition {
            tests: vec![dnf_pvf::equipment::EquipmentTest::EventAttackSuccess(1)],
            effects: vec![
                Effect::Target("party".into(), None),
                Effect::SummonMonster(900, 1, 0),
                Effect::Target("enemy".into(), None),
                Effect::SummonMonster(900, 1, 0),
            ],
        }],
    }]);
    room.event(
        &mut local,
        pvf,
        EquipmentEvent::EventAttackSuccess,
        EventContext {
            target: Some([0x111, 12]),
            ..Default::default()
        },
        0,
    )?;
    assert_eq!(
        room.summons
            .0
            .iter()
            .map(|s| (s.position[0], s.team))
            .collect::<Vec<_>>(),
        [(311, 1), (318, 1), (312, 1)]
    );
    let summon = UseItemPacket {
        identity: [0x111, 17],
        item: 1015,
        time: 240000,
    };
    assert!(room.receive(17, summon.message(), &mut local, pvf)?);
    assert!(!room.receive(17, summon.message(), &mut local, pvf)?);
    assert_eq!(room.summons.0.last().unwrap().team, 9);

    // 05h 先登记赫德尔。错误组号的 15h 不消耗声明，正确报文只允许创建一次。
    let owner = [0x111, 18];
    let sender = &mut mage.player;
    sender.runtime.controlling = true;
    sender.runtime.pvp_group = Some(1);
    sender.objects.install_scene(owner, false, [].into());
    sender.runtime.resources.facing = MovementDirection::Right;
    room.others
        .iter_mut()
        .find(|m| m.active.actor_id == 18)
        .unwrap()
        .active
        .player
        .runtime
        .resources
        .facing = MovementDirection::Right;
    for arguments in [vec![0, 0, 25, 0, 700, 2, 4, 4], vec![1, 0]] {
        let state = CharacterState::Casting;
        sender.receive_state(&StateRequest {
            state,
            arguments: arguments.clone(),
            priority: 1,
            sent: true,
        })?;
        let message = ObjectMessage::State(SetStatePacket {
            network_id: owner[0],
            object_id: owner[1],
            state: state.native_code() as u8,
            arguments,
        })
        .message()?;
        assert!(room.receive(18, message, &mut local, pvf)?);
    }
    let mut created = summon::Summons::default();
    sender.create_skill_circle(pvf, &mut created, 7, 1, 0)?;
    let messages = created.publish(&mut sender.objects, &[owner], 0)?;
    assert_eq!(messages.len(), 1);
    let (mut p, mut circle) = SummonCircleData::decode(&messages[0].body)?;
    assert_eq!(circle.team, 1);
    circle.team = 0;
    p.data = circle.encode();
    assert!(!room.receive(18, p.message(), &mut local, pvf)?);
    assert!(room.receive(18, messages[0].clone(), &mut local, pvf)?);
    assert!(!room.receive(18, messages[0].clone(), &mut local, pvf)?);
    let delivered = room.summons.0.last().unwrap();
    assert_eq!(
        (delivered.owner, delivered.index, delivered.team),
        (owner, 900, 1)
    );
    Ok(())
}

/// 5274A0 第三个参数仅在开启过滤时排除同组，红队接收端也必须接受蓝队发来的 15h 和 13h。
#[test]
fn warroom_burn_filter() -> Result<()> {
    use dnf_game::character::active_status::{ActiveStatus::Burn, StatusAttack};
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HIT, StatusObjectPacket};
    let mut assets = open_assets()?;
    let (mut room, mut local, _) = mixed_room(&mut assets, 11)?;
    let (mut peer, mut remote, _) = mixed_room(&mut assets, 12)?;
    let pvf = &assets.pvf;
    let r = &mut peer
        .others
        .iter_mut()
        .find(|m| m.active.actor_id == 11)
        .unwrap()
        .active
        .player
        .runtime;
    let args = Burn.parameters(
        &r.resources.statuses.table,
        i32::from(r.level),
        r.queue.object_flags,
    );
    assert_eq!(args.parameters[2], 1);
    let source = ActiveStatusSource::character(r)?;
    assert!(r.set_active_status(Burn, args.level, args.duration, &args.parameters, source)?);
    let damage = r.resources.statuses.get(Burn).instances[0].parameters[1];
    for filter_team in [true, false] {
        room.outgoing.clear();
        local
            .player
            .runtime
            .resources
            .statuses
            .attacks
            .push(StatusAttack::Burn {
                damage,
                filter_team,
            });
        room.status_attacks(&mut local, pvf)?;
        let mut targets = vec![];
        for msg in std::mem::take(&mut room.outgoing) {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let (p, _) = StatusObjectPacket::decode_directed(&msg.body)?;
                assert_eq!(p.index, StatusAttack::BURN);
                targets.push(p.target[1]);
            }
            if filter_team && matches!(msg.opcode, CREATE_PASSIVE_OBJECT | HIT) {
                assert!(peer.receive(11, msg, &mut remote, pvf)?);
            }
        }
        targets.sort_unstable();
        assert_eq!(
            targets,
            (12..=if filter_team { 17 } else { 18 }).collect::<Vec<u16>>()
        );
    }
    Ok(())
}
