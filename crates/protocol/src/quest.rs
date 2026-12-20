//! 552811、5528F4、552AA9、555885。任务参数不含客户端自报的奖励或职业。
use crate::{Client, Reader};
use anyhow::{Result, ensure};
pub const ACCEPT_QUEST: u16 = 33;
pub const GIVEUP_QUEST: u16 = 34;
pub const SET_QUEST_TRIGGER: u16 = 35;
pub const FINISH_QUEST: u16 = 36;
pub const ACCEPTABLE_QUEST_LIST: u16 = 21;

#[derive(Clone, Copy, Debug)]
pub enum Request {
    Accept(u16),
    GiveUp(u16),
    Trigger(u16, bool),
    Building(u16, u8),
    Finish(u16, u16, u16),
}
impl Request {
    /// 552AB1..552AEE 顺序读取任务编号、零起算选项和提交次数。
    pub fn parse(op: u16, b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let id = r.u16()?;
        let request = match op {
            ACCEPT_QUEST => Self::Accept(id),
            GIVEUP_QUEST => Self::GiveUp(id),
            SET_QUEST_TRIGGER => {
                let b = r.u8()?;
                if b <= 1 {
                    Self::Trigger(id, b == 0)
                } else {
                    ensure!(b & !0x70 == 0, "invalid building trigger");
                    Self::Building(id, b)
                }
            }
            FINISH_QUEST => {
                let choice = r.u16()?;
                let times = r.u16()?;
                ensure!(times != 0, "invalid repetitions");
                Self::Finish(id, choice, times)
            }
            _ => anyhow::bail!("invalid quest request"),
        };
        r.padding()?;
        Ok(request)
    }
    /// 任务索引与操作类型保持分离。
    pub fn id(self) -> u16 {
        match self {
            Self::Accept(k)
            | Self::GiveUp(k)
            | Self::Trigger(k, _)
            | Self::Building(k, _)
            | Self::Finish(k, ..) => k,
        }
    }
}
/// 416EDA..417153 结果窗持有命令 36 的展示数据，不复用通知 37 的累计经验。
#[derive(Clone, Debug, Default)]
pub struct Reward {
    pub experience: u32,
    pub items: Vec<[u32; 2]>,
}

/// 只有普通物品格式才创建 55。职业类成功仅更新身份、技能和进度。
#[derive(Clone, Debug)]
pub enum Reply {
    Error(u8),
    Progress(u32),
    Done,
    Reward(Reward),
}

impl Client {
    /// 提交前等待目标进度确认，避免材料不足时继续发放奖励请求。
    pub fn quest(&mut self, request: Request) -> Result<Reply> {
        let mut b = request.id().to_le_bytes().to_vec();
        let op = match request {
            Request::Accept(_) => ACCEPT_QUEST,
            Request::GiveUp(_) => GIVEUP_QUEST,
            Request::Trigger(_, ready) => {
                b.push((!ready).into());
                SET_QUEST_TRIGGER
            }
            Request::Building(_, bit) => {
                b.push(bit);
                SET_QUEST_TRIGGER
            }
            Request::Finish(_, choice, times) => {
                b.extend(choice.to_le_bytes());
                b.extend(times.to_le_bytes());
                FINISH_QUEST
            }
        };
        self.send(op, &b)?;
        // 本机 GM 也会主动下发其它任务的完成或触发应答。
        let frame = self.wait_matching(1, op, |f| Ok(f.body.first()!=Some(&1)
            || f.body.get(1..3)==Some(&request.id().to_le_bytes())))?;
        if let [0, e] = frame.body.as_slice() {
            return Ok(Reply::Error(*e));
        }
        let mut r = Reader::new(&frame.body);
        ensure!(
            r.u8()? == 1 && r.u16()? == request.id(),
            "unexpected quest response"
        );
        let mut reply = Reply::Done;
        match request {
            Request::Accept(_) => {
                // 416759..41688D 接取回包带最终物品槽快照，复用普通物品更新入口。
                use crate::inventory::{Item, ItemList, UPDATE_ITEM_LIST};
                let progress = r.u32()?;
                ensure!(
                    progress > 0 && progress < (1 << 27),
                    "invalid quest progress"
                );
                let mut items = Vec::new();
                for _ in 0..r.u8()? {
                    items.push(Item {
                        slot: r.u16()?,
                        id: r.u32()?,
                        additional: r.u32()?,
                        ..Default::default()
                    });
                }
                r.finish()?;
                if !items.is_empty() {
                    self.receive_notification(&crate::Frame {
                        kind: 0,
                        opcode: UPDATE_ITEM_LIST,
                        body: ItemList {
                            space: 0,
                            cargo_capacity: None,
                            items,
                        }
                        .body(false)?,
                    })?;
                }
                return Ok(reply);
            }
            Request::Trigger(_, ready) => {
                ensure!(r.u32()? == u32::from(!ready), "unexpected quest progress");
            }
            Request::Building(..) => {
                let progress = r.u32()?;
                ensure!(progress < 1 << 27, "invalid building progress");
                reply = Reply::Progress(progress);
            }
            Request::Finish(..) => reply = Reply::finish_payload(&mut r)?,
            Request::GiveUp(_) => {}
        }
        r.finish()?;
        if matches!(request, Request::GiveUp(_) | Request::Finish(..)) {
            self.wait(0, ACCEPTABLE_QUEST_LIST)?;
        }
        Ok(reply)
    }
}

impl Reply {
    /// 从命令 36 的完整成功回包还原奖励，供离线回放复用在线解析。
    pub fn finish_response(id: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1 && r.u16()? == id, "unexpected quest response");
        let reply = Self::finish_payload(&mut r)?;
        r.finish()?;
        Ok(reply)
    }

    /// 416D31..417220 根据任务种类读取扣料行，再依据奖励类型读取物品、进化或职业。
    fn finish_payload(r: &mut Reader<'_>) -> Result<Self> {
        let mut reply = Reply::Done;
        let kind = r.u8()?;
        let experience = r.u32()?;
        if kind == 0 {
            let n = r.u8()?;
            r.take(usize::from(n) * 7)?;
        } else {
            ensure!((1..=6).contains(&kind), "unexpected quest type");
        }
        match r.u8()? {
            0 => {
                let mut items = Vec::new();
                for _ in 0..r.u8()? {
                    r.u16()?;
                    items.push([r.u32()?, r.u32()?]);
                    r.take(3)?;
                }
                reply = Reply::Reward(Reward { experience, items });
            }
            // 41718B..4171A4 进化分支只清除已装备宠物的标记。
            10 => {}
            1 | 2 | 20 => {
                r.u8()?;
                for _ in 0..2 {
                    let n = r.u8()?;
                    r.take(usize::from(n) * 3)?;
                }
            }
            _ => anyhow::bail!("unexpected quest reward"),
        }
        Ok(reply)
    }
}
