//! Citris 选角后的城镇入场、区域成员和位置通知。
use crate::Reader;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// CitrisCompat 将参考服的 229、230 映射为客户端的 E0、E1。
pub const DISGUISE_REQUEST: u16 = 224;
pub const DISGUISE_CANCEL: u16 = 225;

/// 424D61、424D6D 的 USERINFO0 外观，零值表示显示原角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Disguise {
    #[default]
    None,
    Npc(u16),
    Monster(u16),
}

impl Disguise {
    /// 58A342、58A356 以一字节类型和小端目标编号发送。
    pub fn body(self) -> [u8; 3] {
        let (kind, target) = match self {
            Self::None => (0, 0),
            Self::Npc(id) => (1, id),
            Self::Monster(id) => (2, id),
        };
        let [lo, hi] = target.to_le_bytes();
        [kind, lo, hi]
    }

    /// 同一城镇身份可携带多行，读取时只消费当前行的三个字节。
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self> {
        Ok(match (reader.u8()?, reader.u16()?) {
            (0, 0) => Self::None,
            (1, id) if id != 0 => Self::Npc(id),
            (2, id) if id != 0 => Self::Monster(id),
            _ => anyhow::bail!("invalid disguise"),
        })
    }

    /// 取消另走 E1，E0 不接受空目标或额外正文。
    pub fn request(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let target = Self::read(&mut reader)?;
        ensure!(target != Self::None, "empty disguise request");
        reader.padding()?;
        Ok(target)
    }
}

pub const CITRIS_COMMAND_142: u16 = 142;
pub const RECOVER_STAMINA: u16 = 9;
pub const START_GAME: u16 = 15;
pub const CHANGE_TUTORIAL_FLAG: u16 = 153;
pub const LEARN_SKILL_TUTORIAL: u8 = 17;
pub const USE_SKILL_TUTORIAL: u8 = 45;
pub const OPEN_SKILL_TUTORIAL: u8 = 46;
pub const JOB_CHANGE_TUTORIAL: u8 = 64;

/// A79B80 排除城镇提示 19、21、22，正常阅读和确认跳过都登记模块。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeTutorialFlag {
    pub module: u8,
    pub request_reward: bool,
}

impl ChangeTutorialFlag {
    /// A79BC8..A79BE9 先写四字节模块号，再写一字节奖励请求。
    pub fn body(self) -> [u8; 5] {
        let mut body = [0; 5];
        body[..4].copy_from_slice(&u32::from(self.module).to_le_bytes());
        body[4] = u8::from(self.request_reward);
        body
    }

    /// 只接收完整正文或末尾补零的一块密文对应的明文。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let module = r.u32()?;
        let reward = r.u8()?;
        r.padding()?;
        ensure!(module < 66 && reward <= 1, "invalid tutorial flag");
        Ok(Self { module: module as u8, request_reward: reward != 0 })
    }
}

/// 4118AE 的应答仅携带金币余额，原槽位与物品编号保持不变。
impl crate::inventory::CNRDInventory {
    /// 4118E1..4118F7 更新主背包中零号货币槽。
    pub fn set_gold(&mut self, balance: u32) -> Result<()> {
        let Some(gold) = self
            .spaces
            .get_mut(&0)
            .and_then(|s| s.get_mut(&0))
            .filter(|i| i.id == 0)
        else {
            anyhow::bail!("missing gold slot");
        };
        gold.additional = balance;
        Ok(())
    }
}

impl crate::Client {
    /// 41F727..41F7A3 每项为槽、编号和数量。物品为更新后的持有量，金币为本次增量。
    pub fn change_tutorial_flag(&mut self, flag: ChangeTutorialFlag) -> Result<Vec<[u32; 2]>> {
        use crate::inventory::{Item, ItemList, UPDATE_ITEM_LIST};
        self.send(CHANGE_TUTORIAL_FLAG, &flag.body())?;
        if !flag.request_reward {
            return Ok(Vec::new());
        }
        let reply = self.wait(1, CHANGE_TUTORIAL_FLAG)?;
        let mut r = Reader::new(&reply.body);
        ensure!(r.u8()? == 1, "tutorial flag rejected");
        let mut rows = Vec::new();
        let mut items = Vec::new();
        for _ in 0..r.u8()? {
            let slot = r.u16()?;
            let id = r.u32()?;
            let count = r.u32()?;
            ensure!((id == 0 && slot == 0) || (id != 0 && slot >= 3), "invalid tutorial slot");
            let mut item = self.player_data.inventory.item(0, slot).cloned().unwrap_or_default();
            ensure!(item.id == 0 || item.id == id, "tutorial slot mismatch");
            item = Item {
                slot,
                id,
                additional: if id == 0 {
                    item.additional.checked_add(count).ok_or_else(|| anyhow::anyhow!("tutorial gold overflow"))?
                } else {
                    count
                },
                ..item
            };
            items.push(item);
            rows.push([id, count]);
        }
        r.finish()?;
        if !items.is_empty() {
            self.receive_notification(&crate::Frame {
                kind: 0,
                opcode: UPDATE_ITEM_LIST,
                body: ItemList { space: 0, cargo_capacity: None, items }.body(false)?,
            })?;
        }
        Ok(rows)
    }

    /// 9B2868 无正文。收到成功应答后等本人恢复通知，复用现有属性与音效处理。
    pub fn recover_stamina(&mut self) -> Result<Result<u32, u8>> {
        self.send(RECOVER_STAMINA, &[])?;
        let frame = self.wait(1, RECOVER_STAMINA)?;
        match frame.body.as_slice() {
            [0, code @ (18 | 19 | 22)] => Ok(Err(*code)),
            [1, a, b, c, d] => {
                let balance = u32::from_le_bytes([*a, *b, *c, *d]);
                self.player_data.inventory.set_gold(balance)?;
                self.wait_matching(0, CITRIS_NOTIFICATION_4, |f| Ok(f.body == [100]))?;
                Ok(Ok(balance))
            }
            _ => anyhow::bail!("invalid RECOVER_STAMINA reply"),
        }
    }
}
pub const SET_USER_AREA: u16 = 38;
/// 42368A 通知表第 27 项，42991B 进入选图，参考端没有为它命名。
pub const WORLD_MAP_NOTIFICATION: u16 = 27;

/// 429965..429B7A 读取的通知 27。资格由服务端按全队完成记录判定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldMapSelection {
    pub hell_percent: u32,
    pub hell_enabled: bool,
    pub missing_seats: Vec<u16>,
}

impl WorldMapSelection {
    /// BuildHellSelection 的当前发送端不列出未完成席位，保留 EXE 支持的变长字段。
    pub fn body(&self) -> Result<Vec<u8>> {
        ensure!(self.hell_percent <= 100 && self.missing_seats.len() <= 4, "invalid selection");
        let mut body = self.hell_percent.to_le_bytes().to_vec();
        body.extend([self.hell_enabled.into(), self.missing_seats.len() as u8]);
        for &seat in &self.missing_seats {
            ensure!(seat < 4 || seat == u16::MAX, "invalid hell seat");
            body.extend(seat.to_le_bytes());
        }
        Ok(body)
    }

    /// 429A50 仅跳过 FFFF 的提示，429AC9 仍按原计数禁用按钮。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let hell_percent = r.u32()?;
        let enabled = r.u8()?;
        let count = r.u8()?;
        ensure!(hell_percent <= 100 && enabled <= 1 && count <= 4, "invalid selection");
        let mut missing_seats = Vec::new();
        for _ in 0..count {
            let seat = r.u16()?;
            ensure!(seat < 4 || seat == u16::MAX, "invalid hell seat");
            missing_seats.push(seat);
        }
        r.finish()?;
        Ok(Self { hell_percent, hell_enabled: enabled != 0, missing_seats })
    }
}

pub const SET_USER_POSITION: u16 = 37;
pub const USER_STATE: u16 = 3;
/// 4257B1 恢复体力，42BA89 接收放弃地下城后的体力。
pub const CITRIS_NOTIFICATION_4: u16 = 4;
pub const CITRIS_NOTIFICATION_33: u16 = 33;
pub const FATIGUE: u16 = 36;
/// TownPresence.LeaveLocked 无目的地、无活动编号时发送两字节 ActorId。
pub const CITRIS_NOTIFICATION_6: u16 = 6;
pub const USER_MOVE: u16 = 22;
pub const USER_AREA: u16 = 23;
pub const AREA_USERS: u16 = 24;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PositionUpdate {
    pub position: [u16; 2],
    pub direction: u8,
    pub speed: u16,
}
impl PositionUpdate {
    /// 原 4B2110 的 SET_USER_POSITION 正文；速度是城镇倍率乘一百的低十六位。
    pub fn body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(7);
        body.extend(self.position[0].to_le_bytes());
        body.extend(self.position[1].to_le_bytes());
        body.push(self.direction);
        body.extend(self.speed.to_le_bytes());
        body
    }
    /// 读取七字节正文，不擅自将原入口允许的方向字节限定为 1..9；外层填充由外层处理。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let result = Self {
            position: [reader.u16()?, reader.u16()?],
            direction: reader.u8()?,
            speed: reader.u16()?,
        };
        reader.finish()?;
        Ok(result)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MoveNotification {
    pub actor_id: u16,
    pub update: PositionUpdate,
}
impl MoveNotification {
    /// 参考 TownPresence.Move 的通知 22：对象编号后跟七字节位置正文。
    pub fn body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(9);
        body.extend(self.actor_id.to_le_bytes());
        body.extend(self.update.body());
        body
    }
    /// 严格读取通知 22 的九字节正文；对象是否存在由场景消费者判断。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let actor_id = reader.u16()?;
        let update = PositionUpdate::parse(reader.take(7)?)?;
        reader.finish()?;
        Ok(Self { actor_id, update })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fatigue {
    pub used: u16,
    pub maximum: u16,
    pub cumulative: u16,
    pub buff: u16,
}

impl Fatigue {
    /// 42C2DB 连读四个无符号短整数，顺序与 BuildFatigue 相同。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let value = Self {
            used: r.u16()?,
            maximum: r.u16()?,
            cumulative: r.u16()?,
            buff: r.u16()?,
        };
        r.finish()?;
        ensure!(value.used <= value.maximum, "invalid fatigue");
        Ok(value)
    }

    /// 通知 36 保留累计疲劳和活动加成，不把剩余值写入已使用量。
    pub fn body(&self) -> Vec<u8> {
        [self.used, self.maximum, self.cumulative, self.buff]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Selection {
    pub completed_modules: std::collections::BTreeSet<u8>,
    pub active_quests: std::collections::BTreeMap<u16,u32>,
    pub quest_order: Vec<u16>,
    pub quest_bits: std::collections::BTreeMap<u8, Vec<u8>>,
    pub fatigue: Fatigue,
    pub character_id: u32,
    pub cera: u32,
    pub premiums: std::collections::BTreeMap<u8, u32>,
    pub actor_id: u16,
    pub town: u8,
}
impl Selection {
    /// 4116DC..41173D 按数量读取已完成的教学模块，城镇编号在任务位组之后。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "selection rejected");
        let character_id = r.u32()?;
        let cera = r.u32()?;
        let actor_id = r.u16()?;
        let fatigue = Fatigue {
            used: r.u16()?,
            maximum: r.u16()?,
            buff: r.u16()?,
            cumulative: 0,
        };
        let mut premiums = std::collections::BTreeMap::new();
        for _ in 0..r.u8()? {
            premiums.insert(r.u8()?, r.u32()?);
        }
        r.u32()?;
        let mut active_quests=std::collections::BTreeMap::new();
        let mut quest_order=Vec::new();
        for _ in 0..10 {
            let id=r.u16()?;
            let progress=r.u32()?;
            if id != u16::MAX {
                ensure!(active_quests.insert(id,progress).is_none(),"duplicate active quest");
                quest_order.push(id);
            }
        }
        let groups = r.u8()?;
        let mut quest_bits = std::collections::BTreeMap::new();
        for _ in 0..groups {
            let key = r.u8()?;
            let length = r.u32()? as usize;
            ensure!(length <= 65536, "quest bit block too large");
            ensure!(
                quest_bits.insert(key, r.take(length)?.to_vec()).is_none(),
                "duplicate quest bit block"
            );
        }
        let town = r.u8()?;
        r.u8()?;
        let modules = r.u8()? as usize;
        let completed_modules = r.take(modules)?.iter().copied().collect();
        r.take(4)?;
        r.finish()?;
        ensure!(
            character_id != 0 && actor_id != 0 && town != 0,
            "invalid town selection identity"
        );
        Ok(Self {
            completed_modules,
            active_quests,
            quest_order,
            quest_bits,
            fatigue,
            character_id,
            cera,
            premiums,
            actor_id,
            town,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AreaState {
    pub actor_id: u16,
    pub town: u8,
    pub area: u8,
    pub position: [u16; 2],
    pub direction: u8,
}
impl AreaState {
    /// 23 和 24 共享同一组坐标、方向和显示状态，24 将城镇和区域提至表头。
    fn write_location(&self, out: &mut Vec<u8>) {
        for value in self.position {
            out.extend(value.to_le_bytes());
        }
        out.extend([self.direction, 3]);
    }
    /// 完整消费一行，拒绝当前服务未实现的显示状态。
    fn read_location(actor_id: u16, town: u8, area: u8, r: &mut Reader<'_>) -> Result<Self> {
        ensure!(actor_id != 0, "empty town actor");
        let state = Self {
            actor_id,
            town,
            area,
            position: [r.u16()?, r.u16()?],
            direction: r.u8()?,
        };
        ensure!(r.u8()? == 3, "unsupported area presence state");
        Ok(state)
    }
    /// SET_USER_AREA 不含角色编号与末尾的显示状态，方向紧随坐标。
    pub fn request_body(&self) -> Vec<u8> {
        let mut body = vec![self.town, self.area];
        for p in self.position {
            body.extend(p.to_le_bytes());
        }
        body.push(self.direction);
        body
    }
    /// 按命令读取城镇与区域，外层负责检查加密帧填充。
    pub fn read_request(actor_id: u16, r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            actor_id,
            town: r.u8()?,
            area: r.u8()?,
            position: [r.u16()?, r.u16()?],
            direction: r.u8()?,
        })
    }

    /// 构造参考服务端的 USER_AREA 通知，末尾的原生显示状态为 3。
    pub fn body(&self) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend(self.actor_id.to_le_bytes());
        body.extend([self.town, self.area]);
        self.write_location(&mut body);
        body
    }
    /// 校验完整 USER_AREA，包括末尾显示状态和精确长度。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let result = Self::read_location(r.u16()?, r.u8()?, r.u8()?, &mut r)?;
        r.finish()?;
        Ok(result)
    }
}

/// TownPresence.Enter 先写本人，再按 ActorId 写同区域角色。
pub fn area_users_body(owner: &AreaState, peers: &[&AreaState]) -> Result<Vec<u8>> {
    let mut body = vec![owner.town, owner.area];
    body.extend(u16::try_from(peers.len() + 1)?.to_le_bytes());
    for user in std::iter::once(owner).chain(peers.iter().copied()) {
        ensure!(
            (user.town, user.area) == (owner.town, owner.area),
            "mixed area users"
        );
        body.extend(user.actor_id.to_le_bytes());
        user.write_location(&mut body);
    }
    Ok(body)
}

/// 通知 24 必须包含唯一且与本人通知 23 完全一致的记录。完整核对后只交付远端行。
pub fn area_users(body: &[u8], owner: &AreaState) -> Result<Vec<AreaState>> {
    let mut r = Reader::new(body);
    let (town, area, count) = (r.u8()?, r.u8()?, usize::from(r.u16()?));
    ensure!(
        (town, area) == (owner.town, owner.area),
        "area users town differs"
    );
    ensure!(
        count > 0 && body.len() == 4 + count * 8,
        "invalid area users length"
    );
    let mut ids = std::collections::BTreeSet::new();
    let mut peers = Vec::with_capacity(count - 1);
    for _ in 0..count {
        let row = AreaState::read_location(r.u16()?, town, area, &mut r)?;
        ensure!(ids.insert(row.actor_id), "duplicate area actor");
        if row.actor_id == owner.actor_id {
            ensure!(&row == owner, "area users identity differs");
        } else {
            peers.push(row);
        }
    }
    r.finish()?;
    ensure!(
        ids.contains(&owner.actor_id),
        "area users missing local actor"
    );
    Ok(peers)
}

/// WorldAndPvpPackets.BuildUserState 的单人状态。
pub fn user_state_body(actor_id: u16, activity: u8) -> Vec<u8> {
    let mut body = vec![1];
    body.extend(actor_id.to_le_bytes());
    body.push(activity);
    body
}

/// 42566A 以单字节数量读取角色编号和活动状态。
pub fn user_states(body: &[u8]) -> Result<Vec<(u16, u8)>> {
    let mut r = Reader::new(body);
    let mut states = Vec::new();
    for _ in 0..r.u8()? {
        states.push((r.u16()?, r.u8()?));
    }
    r.finish()?;
    Ok(states)
}
