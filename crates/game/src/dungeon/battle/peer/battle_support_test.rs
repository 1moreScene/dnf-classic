/// 天界各入口共用只读的同版 PVF 和 MAP 目录。每次仍重建房间、控制关系及对象。
fn antberr_archive() -> &'static (Archive, MapCatalog) {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = crate::test_archive().unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    &DATA
}

/// 从洛兰实际地图生成一只怪物和固定席位，测试走正式的对象注册和帧更新。
fn fixture() -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
    map_fixture(3, 1)
}

/// 按地图第一条怪物配置创建房间，保留原出生点和碰撞地图。
fn map_fixture(
    map_index: u16,
    level: u8,
) -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
    placement_fixture(map_index, 0, level)
}

/// 保留指定摆放行的怪物编号和实际出生点，隔离同房其他怪物的干扰。
fn placement_fixture(
    map_index: u16,
    list_index: u8,
    level: u8,
) -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, battle, group) = placement_with_maps(&pvf, &maps, map_index, list_index, level)?;
    Ok((pvf, room, battle, group))
}

/// 批量回放共用原归档和已装载的地图目录。每次新建房间与战斗，互不沿用状态和冷却。
fn placement_with_maps(
    pvf: &Archive,
    maps: &MapCatalog,
    map_index: u16,
    list_index: u8,
    level: u8,
) -> Result<(Room, Battle, dnf_protocol::party::Party)> {
    let entry = &maps.maps[&map_index];
    let m = MapMonster {
        prefix: 0,
        list_index,
        monster_unique_id: 10000,
        monster_index: entry.map.dungeon.placement(list_index).unwrap().index.try_into()?,
        monster_level: level,
        monster_type: 0,
        is_box_monster: 0,
        box_index: 0,
    };
    let room = Room {
        shadow_type: Default::default(),
        monster_difficulty: MonsterDifficulty::new(
            &dnf_pvf::town::dungeon::DungeonScript {
                basis_level: Some(level.into()),
                ..Default::default()
            },
            0,
        )?,
        map_index,
        gates: vec![],
        start_area: None,
        collision: CNRDMap::load(pvf, &entry.path, &entry.map)?,
        start: StartMap {
            position: [0; 2],
            map_random_seed: 0,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: vec![m],
                items: vec![],
                hell_enabled: 0,
            }),
        },
    };
    let battle = Battle::load(pvf, maps, &room, false, 0)?;
    let group = dnf_protocol::party::Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(11), Some(22), None, None],
        leader: 0,
    };
    Ok((room, battle, group))
}

/// 本人与远端玩家走同一角色装载路径，按 111 和角色号参与候选查找。
fn actor(pvf: &Archive, id: u16, pos: [i32; 3]) -> Result<PlayerCharacter> {
    let mut player = PlayerCharacter::load_job(pvf, 0, pos.map(|v| v as f32), 0, 0, 1, 0)?;
    player.runtime.network_identity = Some([0x111, id]);
    // 使即时攻击和普通碰撞都使用可重放的原初始种子，避免系统时钟随机触发 STUCK。
    player.runtime.damage.clock = || 0;
    Ok(player)
}

/// 让两端通过真实 NUDPCore 可靠队列聚合并逐包解码。重复投递数据报不能生成第二组事件。
fn transfer(sender: u8, packets: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
    use dnf_protocol::nudp::{FLUSH_MS, NUDPCore};
    let target = 1 - sender;
    let mut from = NUDPCore::new(sender)?;
    let mut to = NUDPCore::new(target)?;
    from.register(target)?;
    to.register(sender)?;
    let mut datagrams = Vec::new();
    for p in &packets {
        datagrams.extend(from.send(target, &p.encode(), true, 0)?);
    }
    datagrams.extend(from.update(FLUSH_MS + 1)?.into_iter().map(|(_, d)| d));
    for data in datagrams {
        for _ in 0..2 {
            let ack = to.receive(sender, &data)?;
            from.receive(target, &ack)?;
        }
    }
    assert_eq!(from.pending(), 0);
    let received = to
        .drain()
        .map(|(_, p)| PeerMessage::decode(&p))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(packets, received);
    Ok(received)
}

impl Battle {
    /// 复用洛兰双席夹具。角色对照使用与 APC 相同的对象号，便于逐字节核对 1Ah。
    pub(crate) fn typhoon_room(a: &Archive, sender: u16) -> Result<Self> {
        let maps = MapCatalog::load(a)?;
        let (_, mut battle, mut party) = placement_with_maps(a, &maps, 3, 0, 1)?;
        party.members[0] = Some(sender);
        battle.install_control(22, Some(party), 0);
        Ok(battle)
    }

    /// 使用既有的 NUDPCore 双席发送、重发和解码测试，核对线上字节保持不变。
    pub(crate) fn typhoon_transfer(events: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
        transfer(0, events)
    }
}
