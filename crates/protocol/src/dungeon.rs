//! Citris 普通地下城进图协议。命令和通知各有独立编号空间，外层继续使用公共帧。
use crate::{Frame, Reader};
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

mod combat;
mod tower;
pub use tower::*;
pub use combat::*;
pub const GIVEUP_GAME: u16 = 45;
/// Citris 选图从普通级到王者级使用零起算的难度。
pub const MAX_DIFFICULTY: u8 = 3;
pub const SELECT_DUNGEON: u16 = 16;
pub const DUNGEON_INFO: u16 = 28;
pub const START_MAP: u16 = 29;
pub const DEATHTOWER_INFO: u16 = 154;
pub const START_DEATHTOWER_MAP: u16 = 155;
pub const DEATHTOWER_STAGE_COMMAND: u16 = 169;
pub const HELL_PARTY_VALUE: u16 = 221;
/// 6C5427 的无正文命令，CitrisCompat 将原编号 245 映射到 HELLPARTY_START。
pub const HELLPARTY_START: u16 = 245;
pub const FINISH_LOADING: u16 = 40;
pub const MOVE_MAP: u16 = 48;
pub const FINISH_LOADING_NOTIFICATION: u16 = 30;

/// Citris 2009 选角末通知及 4353FF 的自动选择。
pub const TUTORIAL_NOTIFICATION: u16 = 136;
pub const TUTORIAL: SelectDungeon = SelectDungeon {
    dungeon_index: 10000,
    dungeon_difficulty: 0,
    mode: 0,
};

impl crate::Client {
    /// 新手副本没有选图通知 27。等待 136 时一并接收选角后的属性和背包。
    pub fn bootstrap_tutorial(&mut self) -> Result<()> {
        let notice = self.wait(0, TUTORIAL_NOTIFICATION)?;
        ensure!(notice.body == b"0000000", "invalid tutorial notification");
        self.send(crate::town::START_GAME, &[])?;
        ensure!(self.wait(1, crate::town::START_GAME)?.body == [0, 0x15], "unexpected tutorial start");
        Ok(())
    }

    /// 9546AF 发送无正文 GIVEUP_GAME。本人区域、街道名单及状态零共同确认回城。
    pub fn giveup_game(&mut self) -> Result<crate::town::AreaState> {
        self.send(GIVEUP_GAME, &[])?;
        self.wait_return()
    }

    /// 模块 31 和命令 45 均等待本人区域、名单与状态，不重复发送放弃。
    pub fn wait_return(&mut self) -> Result<crate::town::AreaState> {
        use crate::town;
        let actor = self
            .player_data
            .actor_id
            .ok_or_else(|| anyhow::anyhow!("no selected actor"))?;
        let own = self.wait_matching(0, town::USER_AREA, |frame| {
            Ok(town::AreaState::parse(&frame.body)?.actor_id == actor)
        })?;
        let state = town::AreaState::parse(&own.body)?;
        town::area_users(&self.wait(0, town::AREA_USERS)?.body, &state)?;
        self.wait_matching(0, town::USER_STATE, |frame| {
            Ok(town::user_states(&frame.body)?.contains(&(actor, 0)))
        })?;
        self.masters = Default::default();
        self.player_data.details.retain(|d| d.actor_id == actor);
        Ok(state)
    }

    /// 选图允许服务端直接发送通知 28。命令拒绝立即返回，其他异步通知保持原顺序交回调用者。
    pub fn select_dungeon(&mut self, request: &SelectDungeon) -> Result<Option<Frame>> {
        self.send(SELECT_DUNGEON, &request.body())?;
        let mut reply = None;
        let mut expected_map = None;
        self.wait_until(|frame| {
            match (frame.kind, frame.opcode) {
                (1, SELECT_DUNGEON) => {
                    ensure!(reply.is_none() && expected_map.is_none(), "repeated SELECT_DUNGEON");
                    reply = Some(frame.clone());
                    if SelectDungeonReply::parse(&frame.body)?.is_rejected() {
                        return Ok(true);
                    }
                }
                (0, DUNGEON_INFO | DEATHTOWER_INFO) => {
                    ensure!(expected_map.is_none(), "repeated dungeon info");
                    expected_map = Some(if frame.opcode == DUNGEON_INFO { START_MAP } else { START_DEATHTOWER_MAP });
                }
                (0, START_MAP | START_DEATHTOWER_MAP) => {
                    ensure!(expected_map == Some(frame.opcode), "missing or mismatched dungeon info");
                    return Ok(true);
                }
                (0, FINISH_LOADING_NOTIFICATION) => bail!("premature FINISH_LOADING"),
                _ => {}
            }
            Ok(false)
        })?;
        Ok(reply)
    }

    /// 地图和角色资源已装入后才报告就绪，等待服务端的通知 30 再恢复输入。
    pub fn finish_loading(&mut self, request: &FinishLoading) -> Result<()> {
        self.send(FINISH_LOADING, &request.body())?;
        let done = self.wait(0, FINISH_LOADING_NOTIFICATION)?;
        Notification::parse(&done)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectDungeon {
    pub dungeon_index: u16,
    pub dungeon_difficulty: u8,
    /// B238B9 从选图对象 +1BC 读取，按原始字节传输。
    pub mode: u8,
}

impl SelectDungeon {
    /// B23884 三次写入宽度依次为 2、1、1。
    pub fn body(&self) -> Vec<u8> {
        let mut data = self.dungeon_index.to_le_bytes().to_vec();
        data.extend([self.dungeon_difficulty, self.mode]);
        data
    }
    /// 支持精确正文和公共命令解密后的零填充块。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let result = Self {
            dungeon_index: r.u16()?,
            dungeon_difficulty: r.u8()?,
            mode: r.u8()?,
        };
        r.padding()?;
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectDungeonReply {
    Accepted,
    Rejected { code: u8, detail: Option<u8> },
    MissingHellTickets { seats: Vec<u16> },
}

impl SelectDungeonReply {
    /// 两种拒绝正文都会结束选图请求，不能继续等待通知 28。
    pub fn is_rejected(&self) -> bool {
        !matches!(self, Self::Accepted)
    }

    /// DungeonEntryHandler 的缺票名单按物理席位升序写出，每名成员只出现一次。
    fn check_missing(seats: &[u16]) -> Result<()> {
        ensure!((1..=4).contains(&seats.len()) && seats.iter().all(|s| *s < 4)
            && seats.windows(2).all(|w| w[0] < w[1]), "invalid hell ticket seats");
        Ok(())
    }

    /// 412344 至 412681 的五条拒绝分支额外读取一个字节。
    fn needs_detail(code: u8) -> bool {
        matches!(code, 0x11 | 0xab | 0xac | 0xbb | 0xb2)
    }
    /// 41229A 成功分支没有附加正文，地下城配置由通知 28 提供。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let result = match r.u8()? {
            1 => Self::Accepted,
            0 => {
                let code = r.u8()?;
                if code == 27 {
                    let count = r.u8()?;
                    let seats = (0..count).map(|_| r.u16()).collect::<Result<Vec<_>>>()?;
                    Self::check_missing(&seats)?;
                    Self::MissingHellTickets { seats }
                } else {
                    let detail = Self::needs_detail(code).then(|| r.u8()).transpose()?;
                    Self::Rejected { code, detail }
                }
            }
            status => bail!("invalid SELECT_DUNGEON status {status}"),
        };
        r.finish()?;
        Ok(result)
    }
    /// 检查失败码对应的参数数量，禁止遗漏或者补造成员信息。
    pub fn body(&self) -> Result<Vec<u8>> {
        match self {
            Self::Accepted => Ok(vec![1]),
            Self::MissingHellTickets { seats } => {
                Self::check_missing(seats)?;
                let mut body = vec![0, 27, seats.len() as u8];
                for seat in seats {
                    body.extend(seat.to_le_bytes());
                }
                Ok(body)
            }
            Self::Rejected { code, detail } => {
                ensure!(
                    *code != 27 && Self::needs_detail(*code) == detail.is_some(),
                    "invalid SELECT_DUNGEON detail"
                );
                let mut body = vec![0, *code];
                body.extend(detail);
                Ok(body)
            }
        }
    }
}

/// 48FF3C 至 49022D 的完整 MOVE_MAP 正文，保留尚未证实用途的原写入值。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveMap {
    pub position: [u8; 2],
    pub actor_position: [u32; 2],
    pub value_490033: u16,
    pub values_54: [u16; 4],
    pub values_6c: [u32; 4],
    pub random: u16,
}

impl MoveMap {
    /// 52C320 依次取四项，先写完全部 +54 低字再连续写入 +6C。
    pub fn body(&self) -> Vec<u8> {
        let mut data = self.position.to_vec();
        data.extend(self.actor_position.into_iter().flat_map(u32::to_le_bytes));
        data.extend(self.value_490033.to_le_bytes());
        data.extend(self.values_54.into_iter().flat_map(u16::to_le_bytes));
        data.extend(self.values_6c.into_iter().flat_map(u32::to_le_bytes));
        data.extend(self.random.to_le_bytes());
        data
    }

    /// 坐标后仍有必读字段，只允许公共命令的零填充。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let result = Self {
            position: [r.u8()?, r.u8()?],
            actor_position: [r.u32()?, r.u32()?],
            value_490033: r.u16()?,
            values_54: [r.u16()?, r.u16()?, r.u16()?, r.u16()?],
            values_6c: [r.u32()?, r.u32()?, r.u32()?, r.u32()?],
            random: r.u16()?,
        };
        r.padding()?;
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DungeonInfo {
    pub dungeon_index: u16,
    pub dungeon_difficulty: u8,
    pub maze_index: u8,
    pub boss_position: [u8; 2],
    /// 429E47/429E55 另存一组坐标，9F6849 在小地图比较；不是 START_MAP 的落点。
    pub seal_door_position: [u8; 2],
}

impl DungeonInfo {
    /// 429D34 至 429E88 依次读取编号、难度、迷宫和两对坐标。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let info = Self {
            dungeon_index: r.u16()?,
            dungeon_difficulty: r.u8()?,
            maze_index: r.u8()?,
            boss_position: [r.u8()?, r.u8()?],
            seal_door_position: [r.u8()?, r.u8()?],
        };
        r.finish()?;
        Ok(info)
    }
    /// 只输出通知正文；四字节尾部由 write_server 统一处理。
    pub fn body(&self) -> Vec<u8> {
        let mut data = self.dungeon_index.to_le_bytes().to_vec();
        data.extend([self.dungeon_difficulty, self.maze_index]);
        data.extend(self.boss_position);
        data.extend(self.seal_door_position);
        data
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapMonster {
    /// 42A58E 在 ListIndex 前读取，42A694 传给 404F60 的最后一个参数。
    pub prefix: u16,
    pub list_index: u8,
    pub monster_unique_id: u16,
    pub monster_index: u16,
    pub monster_level: u8,
    pub monster_type: u8,
    pub is_box_monster: u8,
    pub box_index: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapItem {
    pub script_line_num: u8,
    pub item_unique_id: u16,
    pub item_index: u32,
    pub data: u32,
    pub durability: u16,
    pub amplify_type: u8,
    pub amplify_value: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapCreateInfo {
    pub map_index: u16,
    pub monsters: Vec<MapMonster>,
    pub items: Vec<MapItem>,
    /// 42A88F 在物品列表后读取，写入 108C72A。
    pub hell_enabled: u8,
}

impl MapMonster {
    /// 494F50…494F5B 在通知 29 中按类型区分两张独立的地图放置表。
    pub fn is_apc(&self)->bool { (5..=8).contains(&self.monster_type) }

    /// 参考服 MonsterRole 将 APC 的四种类型映射到同一份经验与奖励倍率表。
    pub fn role(&self)->u8 {
        if self.is_apc(){self.monster_type-5}else{self.monster_type}
    }
}

impl MapItem {
    /// 通知 29 的预分配项与怪物掉落实例共用地面身份，1199 的金额已在建房时确定。
    pub fn ground(&self) -> GroundItem {
        GroundItem {
            uid: self.item_unique_id,
            index: self.item_index,
            additional: self.data,
            durability: self.durability,
            enhance: self.amplify_type,
            value: self.amplify_value,
            owner: u16::MAX,
        }
    }
}

impl MapCreateInfo {
    /// 普通 START_MAP 的记录宽度与死亡之塔通知 155 不同。
    fn read(r: &mut Reader<'_>, tower: bool) -> Result<Self> {
        let map_index = r.u16()?;
        let mut monsters = Vec::new();
        for _ in 0..r.u8()? {
            monsters.push(MapMonster {
                prefix: if tower { 0 } else { r.u16()? },
                list_index: r.u8()?,
                monster_unique_id: r.u16()?,
                monster_index: r.u16()?,
                monster_level: r.u8()?,
                monster_type: r.u8()?,
                is_box_monster: r.u8()?,
                box_index: r.u8()?,
            });
        }
        let mut items = Vec::new();
        for _ in 0..r.u8()? {
            items.push(MapItem {
                script_line_num: r.u8()?,
                item_unique_id: r.u16()?,
                item_index: r.u32()?,
                data: r.u32()?,
                durability: r.u16()?,
                amplify_type: r.u8()?,
                amplify_value: r.u16()?,
            });
        }
        Ok(Self {
            map_index,
            monsters,
            items,
            hell_enabled: if tower { 0 } else { r.u8()? },
        })
    }
    /// 列表长度由正文实际行数确定，超出单字节上限时拒绝编码。
    fn write(&self, data: &mut Vec<u8>, tower: bool) -> Result<()> {
        data.extend(self.map_index.to_le_bytes());
        data.push(self.monsters.len().try_into()?);
        for m in &self.monsters {
            if tower {
                ensure!(m.prefix == 0, "hell prefix in death tower");
            } else {
                data.extend(m.prefix.to_le_bytes());
            }
            data.push(m.list_index);
            data.extend(m.monster_unique_id.to_le_bytes());
            data.extend(m.monster_index.to_le_bytes());
            data.extend([
                m.monster_level,
                m.monster_type,
                m.is_box_monster,
                m.box_index,
            ]);
        }
        data.push(self.items.len().try_into()?);
        for item in &self.items {
            data.push(item.script_line_num);
            data.extend(item.item_unique_id.to_le_bytes());
            data.extend(item.item_index.to_le_bytes());
            data.extend(item.data.to_le_bytes());
            data.extend(item.durability.to_le_bytes());
            data.push(item.amplify_type);
            data.extend(item.amplify_value.to_le_bytes());
        }
        if tower {
            ensure!(self.hell_enabled == 0, "hell flag in death tower");
        } else {
            data.push(self.hell_enabled);
        }
        Ok(())
    }
}

/// 42A451/42A455 的 IsSendMapInfo，494520 按 0、1、2 区分复用和重建。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapInfo {
    Reuse,
    Create(MapCreateInfo),
    Recreate(MapCreateInfo),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartMap {
    pub position: [u8; 2],
    pub map_random_seed: u32,
    /// 42A3A0 写入全局 108C651 的单字节。
    pub dungeon_flags: u8,
    pub info: MapInfo,
}

impl StartMap {
    /// 42A37D 起先读公共头，再按 IsSendMapInfo 决定是否读取完整房间。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let position = [r.u8()?, r.u8()?];
        let map_random_seed = r.u32()?;
        let dungeon_flags = r.u8()?;
        let info = match r.u8()? {
            0 => MapInfo::Reuse,
            1 => MapInfo::Create(MapCreateInfo::read(&mut r, false)?),
            2 => MapInfo::Recreate(MapCreateInfo::read(&mut r, false)?),
            v => bail!("unsupported IsSendMapInfo {v}"),
        };
        r.finish()?;
        Ok(Self {
            position,
            map_random_seed,
            dungeon_flags,
            info,
        })
    }
    /// 仅 1 和 2 追加生成记录；复用已有房间时不发送空列表代替。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut data = self.position.to_vec();
        data.extend(self.map_random_seed.to_le_bytes());
        data.push(self.dungeon_flags);
        match &self.info {
            MapInfo::Reuse => data.push(0),
            MapInfo::Create(info) | MapInfo::Recreate(info) => {
                data.push(if matches!(self.info, MapInfo::Create(_)) {
                    1
                } else {
                    2
                });
                info.write(&mut data, false)?;
            }
        }
        Ok(data)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishLoading {
    pub values: [u32; 2],
}

impl FinishLoading {
    /// B26695/B266B5 的返回值都为四字节，调用方提供原值，协议层不生成。
    pub fn body(&self) -> Vec<u8> {
        self.values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }
    /// 命令 40 与无正文的通知 30 分开校验。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let values = [r.u32()?, r.u32()?];
        r.padding()?;
        Ok(Self { values })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notification {
    DeathTowerInfo { dungeon_index: u32, floors: u16 },
    StartDeathTowerMap { floor: u16, map_random_seed: u32, map: MapCreateInfo },
    DungeonInfo(DungeonInfo),
    StartMap(StartMap),
    FinishLoading,
}

impl Notification {
    /// 必须先核对帧种类，防止将同编号的命令应答当作通知。
    pub fn parse(frame: &Frame) -> Result<Self> {
        ensure!(frame.kind == 0, "expected dungeon notification");
        Ok(match frame.opcode {
            DEATHTOWER_INFO | START_DEATHTOWER_MAP => {
                let mut r = Reader::new(&frame.body);
                let notice = if frame.opcode == DEATHTOWER_INFO {
                    Self::DeathTowerInfo { dungeon_index: r.u32()?, floors: r.u16()? }
                } else {
                    Self::StartDeathTowerMap {
                        floor: r.u16()?, map_random_seed: r.u32()?, map: MapCreateInfo::read(&mut r, true)?,
                    }
                };
                r.finish()?;
                notice
            }
            DUNGEON_INFO => Self::DungeonInfo(DungeonInfo::parse(&frame.body)?),
            START_MAP => Self::StartMap(StartMap::parse(&frame.body)?),
            FINISH_LOADING_NOTIFICATION => {
                ensure!(
                    frame.body.is_empty(),
                    "unexpected FINISH_LOADING notification payload"
                );
                Self::FinishLoading
            }
            other => bail!("unknown dungeon notification {other}"),
        })
    }
    /// 共用通知封装，原有发送器负责变换与四字节尾部。
    pub fn frame(&self) -> Result<Frame> {
        let (opcode, body) = match self {
            Self::DeathTowerInfo { dungeon_index, floors } => {
                let mut body = dungeon_index.to_le_bytes().to_vec();
                body.extend(floors.to_le_bytes());
                (DEATHTOWER_INFO, body)
            }
            Self::StartDeathTowerMap { floor, map_random_seed, map } => {
                let mut body = floor.to_le_bytes().to_vec();
                body.extend(map_random_seed.to_le_bytes());
                map.write(&mut body, true)?;
                (START_DEATHTOWER_MAP, body)
            }
            Self::DungeonInfo(v) => (DUNGEON_INFO, v.body()),
            Self::StartMap(v) => (START_MAP, v.body()?),
            Self::FinishLoading => (FINISH_LOADING_NOTIFICATION, Vec::new()),
        };
        Ok(Frame {
            kind: 0,
            opcode,
            body,
        })
    }
}

/// A0EF46 写阶段一，A17AAE 的阶段二按 52C320 追加四席 +54，和 MOVE_MAP 共用宽度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeathTowerStage {
    Start,
    Clear([u16; 4]),
}

impl DeathTowerStage {
    /// 169 无地图号，服务器按当前挑战与层号核对。
    pub fn body(&self) -> Vec<u8> {
        match self {
            Self::Start => vec![1],
            Self::Clear(values) => std::iter::once(2).chain(values.iter().flat_map(|v|v.to_le_bytes())).collect(),
        }
    }

    /// 保留四席原值。塔清场资格只取频道的存活表。
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let stage = match r.u8()? {
            1 => Self::Start,
            2 => Self::Clear([r.u16()?,r.u16()?,r.u16()?,r.u16()?]),
            _ => bail!("invalid death tower stage"),
        };
        r.padding()?;
        Ok(stage)
    }
}

/// 与普通移图同列宽，但第一次请求只发一字节。
#[test]
fn tower_stage_fields() -> Result<()> {
    for msg in [DeathTowerStage::Start, DeathTowerStage::Clear([10,20,30,40])] {
        let body=msg.body();
        assert_eq!(DeathTowerStage::parse(&body)?,msg);
        assert!(DeathTowerStage::parse(&body[..body.len()-1]).is_err());
    }
    Ok(())
}
