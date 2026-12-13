//! Citris 选角后的城镇字段和位置通知；只承载当前场景入场，不伪造组队和战斗状态。
use crate::Reader;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const CITRIS_COMMAND_142: u16 = 142;
pub const START_GAME: u16 = 15;
pub const SET_USER_AREA: u16 = 38;
/// 42368A 通知表第 27 项，42991B 进入选图，参考端没有为它命名。
pub const WORLD_MAP_NOTIFICATION: u16 = 27;

pub const SET_USER_POSITION: u16 = 37;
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Selection {
    pub character_id: u32,
    pub cera: u32,
    pub actor_id: u16,
    pub town: u8,
}
impl Selection {
    /// 完整越过可变会员、任务位组和教学模块，禁止把固定尾偏移当作城镇编号。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "selection rejected");
        let character_id = r.u32()?;
        let cera = r.u32()?;
        let actor_id = r.u16()?;
        r.take(6)?;
        let premiums = r.u8()?;
        for _ in 0..premiums {
            r.take(5)?;
        }
        r.u32()?;
        r.take(60)?;
        let groups = r.u8()?;
        for _ in 0..groups {
            r.u8()?;
            let length = r.u32()? as usize;
            ensure!(length <= 65536, "quest bit block too large");
            r.take(length)?;
        }
        let town = r.u8()?;
        r.u8()?;
        let modules = r.u8()? as usize;
        r.take(modules)?;
        r.take(4)?;
        r.finish()?;
        ensure!(
            character_id != 0 && actor_id != 0 && town != 0,
            "invalid town selection identity"
        );
        Ok(Self {
            character_id,
            cera,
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
        for p in self.position {
            body.extend(p.to_le_bytes());
        }
        body.extend([self.direction, 3]);
        body
    }
    /// 校验完整 USER_AREA，包括末尾显示状态和精确长度。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let result = Self {
            actor_id: r.u16()?,
            town: r.u8()?,
            area: r.u8()?,
            position: [r.u16()?, r.u16()?],
            direction: r.u8()?,
        };
        ensure!(r.u8()? == 3, "unsupported area presence state");
        r.finish()?;
        Ok(result)
    }
}
