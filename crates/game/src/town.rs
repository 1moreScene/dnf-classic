//! 城镇的门、回程落点和准入。客户端与服务端均以源区域实际登记的门为准。
use anyhow::{Context, Result, ensure};
pub mod travel;
use dnf_protocol::town::AreaState;
use dnf_pvf::{
    Archive,
    town::{Map, Town, WorldMap},
};

#[derive(Debug, PartialEq, Eq)]
pub enum Destination {
    Area(AreaState),
    WorldMap(i32),
    GuildAgit,
    MissingReturnGate,
    RequiresClear { town: u8, dungeon: i32 },
}

/// 选角响应 411637..411686 将势力战和公会基地转到赫顿玛尔，再查找登录区域。
pub fn login_entry(archive: &Archive, town: u8, actor_id: u16) -> Result<AreaState> {
    let town = match town {
        7 | 8 => 2,
        id => id,
    };
    gate_entry(archive, town, actor_id)
}

/// 从指定城镇的 TWN 取首个 [gate] 及出生点；离线地图检查也可直接指定城镇。
pub fn gate_entry(archive: &Archive, town: u8, actor_id: u16) -> Result<AreaState> {
    let declaration = Town::load(archive, town)?;
    let gate = declaration.login_area()?;
    let [x, y] = gate.parameters.as_slice() else {
        anyhow::bail!("town {town} gate needs login coordinates");
    };
    Ok(AreaState {
        actor_id,
        town,
        area: gate.id,
        position: [(*x).try_into()?, (*y).try_into()?],
        direction: 5,
    })
}

/// 57F930/57FA70 向命令 38 写入的势力战出生点与赫顿玛尔返回点。
/// 转正后才有正式的势力编号。待加入的 3、4 不可直接作为目的地。
pub fn power_war_entry(actor_id: u16, side: u8) -> Option<AreaState> {
    let (town, area, position) = match side {
        1 => (7, 0, [597, 400]),
        2 => (7, 4, [313, 384]),
        0 => (2, 0, [272, 272]),
        _ => return None,
    };
    Some(AreaState { actor_id, town, area, position, direction: 5 })
}

/// Warfare.twn 以受限的敌方为标签名。禁止对手越过对方出生区的门。
pub fn power_war_gate(archive: &Archive, area: u8, side: u8) -> Result<bool> {
    let map = Town::load(archive, 7)?;
    Ok(matches!((map.area(area)?.kind.as_str(), side),
        ("[normal]", 1 | 2) | ("[safe zone against b]", 1) | ("[safe zone against a]", 2)))
}

/// 57F4D0 和 B1EAB0 在个人战点前先核实正式归属。417524、41266F 共用错误码。
pub fn power_dungeon_error(winner: u8, side: u8, points: u16, minimum: u16) -> Option<u8> {
    if !matches!(side, 1 | 2) || side != winner {
        Some(0xbb)
    } else if points < minimum {
        Some(0xb2)
    } else {
        None
    }
}

/// 48FDA0 按声明顺序取第一个包含角色原点的半开矩形，停留时以记录序号去重。
pub fn gate_at(map: &Map, [x, y]: [i32; 2]) -> Option<usize> {
    map.town_movable_area
        .iter()
        .position(|&[left, top, width, height, _, _]| {
            crate::world::contains_point([left, top, width, height], [x, y])
        })
}

/// 4902D0 先找反向通路，再查公会入口记录，使用原始整数中心作为发包坐标。
pub fn arrival(map: &Map, from: [u8; 2]) -> Result<Option<[u16; 2]>> {
    let Some(&[x, y, w, h, _, _]) = map
        .town_movable_area
        .iter()
        .find(|r| r[4..] == from.map(i32::from))
        .or_else(|| map.guild_agit_entrance_info.first())
    else {
        return Ok(None);
    };
    Ok(Some(gate_center([x, y, w, h])?))
}

/// 49030F 对矩形宽高做有符号整数除法，传送点必须能装入协议坐标。
fn gate_center([x, y, w, h]: [i32; 4]) -> Result<[u16; 2]> {
    Ok([
        x.checked_add(w / 2)
            .context("gate x overflow")?
            .try_into()?,
        y.checked_add(h / 2)
            .context("gate y overflow")?
            .try_into()?,
    ])
}

/// B20648 将进入公会基地前的城镇和区域保存在会话中，基地内换层不覆盖。
pub fn agit_origin(
    previous: Option<&AreaState>,
    saved: Option<[u8; 2]>,
    next: u8,
) -> Option<[u8; 2]> {
    let old = previous?;
    if next != 8 {
        return None;
    }
    if old.town == 8 {
        saved
    } else {
        Some([old.town, old.area])
    }
}

/// B205C0 依基地阶段选择地图，离开时只允许返回原区域。删除基地后仍允许出门。
pub fn agit_destination(
    archive: &Archive,
    source: &AreaState,
    stage: Option<u8>,
    origin: Option<[u8; 2]>,
) -> Result<Option<AreaState>> {
    let [town, area] = if source.town == 8 {
        let Some(previous) = origin else {
            return Ok(None);
        };
        previous
    } else {
        let area = match stage {
            None | Some(0) => return Ok(None),
            Some(1) => 0,
            Some(2..=3) => 1,
            Some(_) => 2,
        };
        [8, area]
    };
    let (_, map) = Map::load(archive, Town::load(archive, town)?.area(area)?)?;
    let position = if let Some(pos) = arrival(&map, [source.town, source.area])? {
        pos
    } else if source.town == 8
        && let Some(&[x, y, w, h, _, _]) = map.town_movable_area.iter().find(|r| r[4..] == [-2, -2])
    {
        // Elvengard/Gate.map 缺少独立返回记录，使用原入口矩形中心，避免读取未初始化坐标。
        gate_center([x, y, w, h])?
    } else {
        return Ok(None);
    };
    Ok(Some(AreaState {
        actor_id: source.actor_id,
        town,
        area,
        position,
        direction: 5,
    }))
}

/// 437A41 调用 B20410 强制离开已删除的基地，取原图首个通路中心而非公会门。
pub fn deleted_agit_exit(
    archive: &Archive, source: &AreaState, origin: Option<[u8; 2]>,
) -> Result<Option<AreaState>> {
    let Some([town, area]) = origin.filter(|_| source.town == 8) else {
        return Ok(None);
    };
    first_gate_arrival(archive, source.actor_id, town, area)
}

/// 437ABE..437B03 只在基地内且当前区域对应时，第二或第四阶段通知才强制换层。
pub fn upgraded_agit_destination(
    archive: &Archive, source: &AreaState, stage: u8,
) -> Result<Option<AreaState>> {
    let area = match (source.town, source.area, stage) {
        (8, 0, 2) => 1,
        (8, 1, 4) => 2,
        _ => return Ok(None),
    };
    first_gate_arrival(archive, source.actor_id, 8, area)
}

/// B20410 强制换图时，读取目标区域的首个通路中心，朝向沿用方向五。
fn first_gate_arrival(
    archive: &Archive, actor_id: u16, town: u8, area: u8,
) -> Result<Option<AreaState>> {
    let (_, map) = Map::load(archive, Town::load(archive, town)?.area(area)?)?;
    let Some(&[x, y, w, h, _, _]) = map.town_movable_area.first() else {
        return Ok(None);
    };
    Ok(Some(AreaState {
        actor_id,
        town,
        area,
        position: gate_center([x, y, w, h])?,
        direction: 5,
    }))
}

/// B20920 分派普通门、公会入口及地下城门；缺少通关记录时不开放受限城镇。
pub fn destination(
    archive: &Archive,
    source: &AreaState,
    gate: [i32; 6],
    cleared: impl Fn(i32) -> bool,
) -> Result<Destination> {
    let [_, _, _, _, town, area] = gate;
    if town == -2 {
        return Ok(Destination::GuildAgit);
    }
    if town == -1 {
        let current = Town::load(archive, source.town)?;
        let area = current.area(source.area)?;
        ensure!(
            area.kind == "[dungeon gate]",
            "worldmap outside dungeon gate"
        );
        return Ok(Destination::WorldMap(
            *area.parameters.first().context("missing worldmap id")?,
        ));
    }
    let town = town.try_into()?;
    let area = area.try_into()?;
    let target = Town::load(archive, town)?;
    if let Some(dungeon) = target.dungeon_what_must_be_cleared
        && dungeon != -1
        && !cleared(dungeon)
    {
        return Ok(Destination::RequiresClear { town, dungeon });
    }
    let (_, map) = Map::load(archive, target.area(area)?)?;
    let Some(position) = arrival(&map, [source.town, source.area])? else {
        // B1EBE0 的公会返回区域来自会话。没有反向记录时不构造虚假传送点。
        return Ok(Destination::MissingReturnGate);
    };
    Ok(Destination::Area(AreaState {
        actor_id: source.actor_id,
        town,
        area,
        position,
        direction: 5,
    }))
}

/// A79610 先派发城镇引导。阿法利亚使用有符号大于 30 的比较，边界值仍取低级提示。
pub fn gate_tutorial(town: u8, level: u8) -> Option<i32> {
    match town {
        2 => Some(19),
        4 => Some(21 + i32::from(level > 30)),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum WorldMapGate {
    /// 由无任务条件的地下城开放时，频道还要用同一等级检查队员。
    Open { minimum: Option<i32> },
    RequiresLevel(i32),
    RequiresQuest,
}

/// B1F000…B1F0C0 中任务行命中即可打开选图，只有无任务条件的行在门前比较 DGN 等级。
/// 选图后仍按选中的地下城复核等级。普通入口已满足时无需再查询可选的隐藏图任务。
pub fn worldmap_gate(
    archive: &Archive,
    map: &WorldMap,
    level: u8,
    mut has_quest: impl FnMut(i32) -> Result<bool>,
) -> Result<WorldMapGate> {
    let minimum = map
        .visible_dungeons(archive, |_| false)?
        .iter()
        .map(|d| d.minimum_required_level)
        .min();
    if minimum.is_some_and(|min| i32::from(level) >= min) {
        return Ok(WorldMapGate::Open { minimum });
    }
    for &[_, condition] in &map.dungeons {
        if condition != -1 && has_quest(condition)? {
            return Ok(WorldMapGate::Open { minimum: None });
        }
    }
    Ok(match minimum {
        Some(min) => WorldMapGate::RequiresLevel(min),
        None => WorldMapGate::RequiresQuest,
    })
}

/// 4B338E 按当前城镇和区域选择虚拟角色移动音，斯顿雪域的区域 1 仍用石地。
pub fn walking_loop(town: u8, area: u8) -> &'static str {
    if town == 5 && area != 1 {
        "R_WALK_SNOW_LOOP"
    } else {
        "WALK_STONE_LOOP"
    }
}
