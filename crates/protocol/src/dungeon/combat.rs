//! 普通怪物的死亡命令与地面掉落通知。物品 UID 与模板、怪物 UID 各自独立。
use crate::Reader;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
pub const DUNGEON_PERMISSIONS: u16 = 5;
/// DungeonPermissionRules 按账号合并每个地下城已开放的最高难度。
pub fn permissions_body(rows: &[(u16, u8)]) -> Result<Vec<u8>> {
    let mut body = u16::try_from(rows.len())?.to_le_bytes().to_vec();
    for &(dungeon, difficulty) in rows {
        body.extend(dungeon.to_le_bytes());
        body.push(difficulty);
    }
    Ok(body)
}
pub const DIE_MONSTER: u16 = 42;
pub const DIE_CHARACTER: u16 = 43;
pub const USE_COIN: u16 = 44;
pub const CHANGE_CHARAC_LIVE: u16 = 32;
/// 4387FC → 437F7D。只通知持有药效的连接，无正文。
pub const REVIVAL_CHARAC_TIMEOUT: u16 = 241;
pub const MONSTER_DIED: u16 = 38;
/// 43040D 在通知 38 之后同步精英印记总量，独立于同号的丢弃物品命令。
pub const CITRIS_NOTIFICATION_50: u16 = 50;
pub const BOSS_CHECK: u16 = 127;
pub const DUNGEON_CLEAR: u16 = 31;
pub const GET_ITEM: u16 = 46;
pub const ITEM_PICKED: u16 = 39;
pub const SCORE_SCROLL_STATE: u16 = 72;
pub const CARD_SELECT_RIGHT_STATE: u16 = 73;
pub const SELECT_CARD: u16 = 74;
pub const EPLP_COMMAND: u16 = 75;
pub const SET_PLAY_RESULT: u16 = 49;
pub const PLAY_RESULT: u16 = 34;
pub const CLEAR_REWARD: u16 = 35;

/// 4883AF…488512 的普通拾取，两个随机字段分别写在物品坐标前后。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetItem {
    pub uid: u16,
    pub kind: u8,
    pub actor_position: [u16; 2],
    pub random: [u16; 2],
    pub item_position: [u16; 2],
}
impl GetItem {
    /// 9D0F64 的选择字节位于 UID 后，原普通拾取路径写零。
    pub fn choice_body(&self, roll: bool) -> Vec<u8> {
        let mut body = self.body();
        body[2] = u8::from(roll);
        body
    }
    /// 频道同时接受普通拾取与窗口 72h 的两个选项。
    pub fn parse_choice(b: &[u8]) -> Result<(Self, bool)> {
        let mut bytes: [u8; 16] = b.try_into()?;
        let choice = std::mem::take(&mut bytes[2]);
        ensure!(choice <= 1, "invalid loot choice");
        Ok((Self::parse(&bytes)?, choice == 1))
    }

    /// 角色和物品的坐标均为世界平面坐标低字。
    pub fn body(&self) -> Vec<u8> {
        let mut b = self.uid.to_le_bytes().to_vec();
        b.extend([0, self.kind]);
        b.extend(self.actor_position.into_iter().flat_map(u16::to_le_bytes));
        b.extend(self.random[0].to_le_bytes());
        b.extend(self.item_position.into_iter().flat_map(u16::to_le_bytes));
        b.extend(self.random[1].to_le_bytes());
        b
    }
    /// 拒绝截断拾取正文或非本分支的第二个操作。
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let uid = r.u16()?;
        ensure!(r.u8()? == 0, "not a field pickup");
        let kind = r.u8()?;
        let actor_position = [r.u16()?, r.u16()?];
        let first = r.u16()?;
        let item_position = [r.u16()?, r.u16()?];
        let random = [first, r.u16()?];
        r.finish()?;
        Ok(Self {
            uid,
            kind,
            actor_position,
            random,
            item_position,
        })
    }
}

/// 42AFDC…42B15B 的普通通关报告。两个分数和受击修正的读取位置也由 SettlementHandler 核对。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct PlayResult {
    pub categories: [u16; 6],
    pub hit_adjustment: i32,
    pub style: u16,
    pub technic: u16,
    pub grade: u16,
    pub value_54: u16,
    pub value_6c: u32,
}
impl PlayResult {
    /// 每项单独转成小端，不发送 Rust 布局对齐字节。
    pub fn body(&self) -> Vec<u8> {
        let mut b = self
            .categories
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        b.extend(self.hit_adjustment.to_le_bytes());
        b.extend(
            [self.style, self.technic, self.grade, self.value_54]
                .into_iter()
                .flat_map(u16::to_le_bytes),
        );
        b.extend(self.value_6c.to_le_bytes());
        b
    }
    /// 不信任客户端提交的总档位，按参考服 ResolvePlayResultScores 复算。
    pub fn score(body: &[u8]) -> Result<u8> {
        let mut r = Reader::new(body);
        r.take(12)?;
        let hits = (r.u32()? as i32).clamp(-70, 0);
        let total = i32::from(r.u16()?.min(70)) + i32::from(r.u16()?.min(70)) + hits;
        r.take(8)?;
        r.padding()?;
        Ok(match total {
            105.. => 100,
            95.. => 98,
            85.. => 95,
            70.. => 85,
            55.. => 78,
            45.. => 72,
            40.. => 67,
            35.. => 62,
            _ => total.max(0) as u8,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DieMonster {
    pub uid: u16,
    pub killer: u16,
    pub values: [u32; 4],
    pub contributions: Vec<(u16, u16, u32, u16)>,
    /// 50BCE8、4D28AA 在贡献行后依次写死亡对象 +98、+9C 的低十六位。
    pub position: [u16; 2],
    pub random: u16,
}
impl DieMonster {
    /// 4D25FB 至 4D291D，普通怪物不设置被动对象标志。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = self.uid.to_le_bytes().to_vec();
        b.extend(self.killer.to_le_bytes());
        b.extend(self.values.into_iter().flat_map(u32::to_le_bytes));
        b.push(self.contributions.len().try_into()?);
        for &(a, c, d, e) in &self.contributions {
            b.extend(a.to_le_bytes());
            b.extend(c.to_le_bytes());
            b.extend(d.to_le_bytes());
            b.extend(e.to_le_bytes());
        }
        b.extend(self.position.into_iter().flat_map(u16::to_le_bytes));
        b.extend([0, 0]);
        b.extend(self.random.to_le_bytes());
        Ok(b)
    }
    /// 完整越过贡献行再检查两个标志，拒绝把对象破坏当作怪物击杀。
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let uid = r.u16()?;
        let killer = r.u16()?;
        let values = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
        let mut contributions = vec![];
        for _ in 0..r.u8()? {
            contributions.push((r.u16()?, r.u16()?, r.u32()?, r.u16()?));
        }
        let position = [r.u16()?, r.u16()?];
        ensure!(r.take(2)? == [0, 0], "not an ordinary monster");
        let random = r.u16()?;
        r.padding()?;
        Ok(Self {
            uid,
            killer,
            values,
            contributions,
            position,
            random,
        })
    }
}

/// 4AA090 的命令 42。第一项是被动对象模板号，不能用怪物运行编号查表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestroyPassiveObject {
    pub index: u16,
    pub random: u16,
}

impl DestroyPassiveObject {
    /// 4AA10F…4AA214 写 FFFF、空统计、空贡献、零坐标和被动对象标志。
    pub fn body(self) -> Vec<u8> {
        let mut bytes = vec![0; 29];
        bytes[..2].copy_from_slice(&self.index.to_le_bytes());
        bytes[2..4].copy_from_slice(&u16::MAX.to_le_bytes());
        bytes[26] = 1;
        bytes[27..].copy_from_slice(&self.random.to_le_bytes());
        bytes
    }

    /// 先按贡献行数定位标志。普通怪物保留原解析入口，被动对象只接受本版实际写出的字段。
    pub fn parse(b: &[u8]) -> Result<Option<Self>> {
        let Some(&count) = b.get(20) else { return Ok(None) };
        if b.get(26 + 10 * usize::from(count)) != Some(&1) {
            return Ok(None);
        }
        let mut r = Reader::new(b);
        let index = r.u16()?;
        ensure!(r.u16()? == u16::MAX && r.take(22)? == [0; 22] && r.u8()? == 1,
            "invalid passive object destruction");
        let random = r.u16()?;
        r.padding()?;
        Ok(Some(Self { index, random }))
    }
}

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq)]
pub struct GroundItem {
    pub uid: u16,
    pub index: u32,
    pub additional: u32,
    pub durability: u16,
    pub enhance: u8,
    pub value: u16,
    pub owner: u16,
}
impl GroundItem {
    /// 地面金币与金币袋共用分账，通知 29、38 保留各自的图像编号。
    pub fn is_gold(&self) -> bool {
        matches!(self.index, 0 | 1199)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonsterDied {
    pub uid: u16,
    pub drops: Vec<GroundItem>,
    pub marks: u8,
    pub boss: Option<[u8; 2]>,
}
impl MonsterDied {
    /// CombatHandler 的普通掉落记录在归属席位之后附带精英计数和可选领主坐标。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = self.uid.to_le_bytes().to_vec();
        b.push(self.drops.len().try_into()?);
        for i in &self.drops {
            b.extend(i.uid.to_le_bytes());
            b.extend(i.index.to_le_bytes());
            b.extend(i.additional.to_le_bytes());
            b.extend(i.durability.to_le_bytes());
            b.push(i.enhance);
            b.extend(i.value.to_le_bytes());
            b.extend(i.owner.to_le_bytes());
        }
        b.extend([0, self.marks, self.boss.is_some() as u8]);
        if let Some(p) = self.boss {
            b.extend(p);
        }
        Ok(b)
    }
    /// 42C9DE 只消费通知中给出的实际掉落条目。
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let uid = r.u16()?;
        let mut drops = vec![];
        for _ in 0..r.u8()? {
            drops.push(GroundItem {
                uid: r.u16()?,
                index: r.u32()?,
                additional: r.u32()?,
                durability: r.u16()?,
                enhance: r.u8()?,
                value: r.u16()?,
                owner: r.u16()?,
            });
        }
        ensure!(r.u8()? == 0, "unsupported death extension");
        let marks = r.u8()?;
        // 42D2DF 只在标志等于 1 时读取两字节，(0,0) 也是合法的领主格。
        let boss = if r.u8()? == 1 {
            Some([r.u8()?, r.u8()?])
        } else {
            None
        };
        r.finish()?;
        Ok(Self {
            uid,
            drops,
            marks,
            boss,
        })
    }
}

/// 通知 35 的 Citris 2009 线序。组队分项已在基础经验内，满级时保留展示值。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClearReward {
    pub base: u32,
    pub rank: u32,
    pub party: u32,
    pub avatar: u32,
    pub event_type: u8,
    pub event: u32,
    pub item: u32,
    pub premium: u32,
    pub pc_room: u32,
    pub channel: u32,
    pub mentor: u32,
    pub pet: u32,
    pub free: [Vec<(u32, u32)>; 4],
    pub cost: u32,
}
impl ClearReward {
    /// AA1570 的八行顺序。42BD58 合并黑钻和网吧，活动与道具共用一次计时。
    pub fn bonuses(&self) -> Result<[u32; 8]> {
        Ok([
            self.rank,
            self.party,
            self.mentor,
            self.avatar,
            self.pet,
            self.event.checked_add(self.item).context("clear event overflow")?,
            self.premium.checked_add(self.pc_room).context("clear premium overflow")?,
            self.channel,
        ])
    }
    /// 与面板共用分项，先拆出组队值，服务端另行执行等级上限和公会规则。
    pub fn total(&self) -> Result<u32> {
        let base = self.base.checked_sub(self.party).context("invalid clear party bonus")?;
        self.bonuses()?.into_iter().try_fold(base, u32::checked_add)
            .context("clear experience overflow")
    }
    /// BuildClearReward 始终写齐四席空牌、付费牌占位以及末尾地狱进度。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = vec![0];
        for n in [self.base, self.rank, self.party, self.avatar] {
            b.extend(n.to_le_bytes());
        }
        b.push(self.event_type);
        // 42BD73 → 42BE8E 读取 MatchedChannel，AdaptCitrisClearReward 已将头部压为 46 字节。
        for n in [self.event, self.item, self.premium, self.pc_room, self.channel, self.mentor, self.pet] {
            b.extend(n.to_le_bytes());
        }
        b.push(0);
        for slot in &self.free {
            ensure!(slot.len() <= 2, "invalid free reward count");
            b.push(slot.len().try_into()?);
            for (index, amount) in slot {
                b.extend(index.to_le_bytes());
                b.extend(amount.to_le_bytes());
            }
        }
        b.extend(self.cost.to_le_bytes());
        b.extend([0; 12]);
        Ok(b)
    }
    /// 42BC8A 依次读本人经验和所有席位的牌。不能把最后一个人的金币当成本人的。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        r.u8()?;
        let base = r.u32()?;
        let rank = r.u32()?;
        let party = r.u32()?;
        let avatar = r.u32()?;
        let event_type = r.u8()?;
        let event = r.u32()?;
        let item = r.u32()?;
        let premium = r.u32()?;
        let pc_room = r.u32()?;
        let channel = r.u32()?;
        let mentor = r.u32()?;
        let pet = r.u32()?;
        ensure!(r.u8()? == 0, "unexpected clear reward object");
        let mut free: [Vec<(u32, u32)>; 4] = Default::default();
        for slot in &mut free {
            let count = r.u8()?;
            ensure!(count <= 2, "invalid free reward count");
            for _ in 0..count {
                slot.push((r.u32()?, r.u32()?));
            }
        }
        let cost = r.u32()?;
        // AdaptCitrisClearReward 的后两组各四席。黄金牌的实际归属与正文以 74 为准。
        for _ in 0..2 {
            for _ in 0..4 {
                let n = r.u8()?;
                ensure!(n <= 2, "invalid clear reward count");
                r.take(8 * usize::from(n))?;
            }
        }
        r.u32()?;
        r.finish()?;
        Ok(Self {
            base,
            rank,
            party,
            avatar,
            event_type,
            event,
            item,
            premium,
            pc_room,
            channel,
            mentor,
            pet,
            free,
            cost,
        })
    }
}

pub const DROP_ITEM: u16 = 40;
impl GroundItem {
    /// 42DEC0 角色丢弃的通知，第四个短整型是丢弃者，不代表拾取归属。
    pub fn dropped(&self, actor: u16, [x, y]: [i16; 2]) -> Vec<u8> {
        let mut b = self.uid.to_le_bytes().to_vec();
        b.extend(x.to_le_bytes());
        b.extend(y.to_le_bytes());
        b.extend(actor.to_le_bytes());
        b.extend(self.index.to_le_bytes());
        b.push(0);
        b.extend(self.additional.to_le_bytes());
        b.extend(self.durability.to_le_bytes());
        b.extend(0u32.to_le_bytes());
        b.push(self.enhance);
        b.extend(self.value.to_le_bytes());
        b
    }

    /// 地面实例对当前房间开放，详细属性由频道留存到拾取。
    pub fn read_drop(b: &[u8]) -> Result<(u16, [i32; 2], Self)> {
        let mut r = Reader::new(b);
        let uid = r.u16()?;
        let xy = [r.u16()? as i16 as i32, r.u16()? as i16 as i32];
        let actor = r.u16()?;
        let index = r.u32()?;
        let _ = r.u8()?;
        let additional = r.u32()?;
        let durability = r.u16()?;
        let _ = r.u32()?;
        let enhance = r.u8()?;
        let value = r.u16()?;
        r.finish()?;
        Ok((
            actor,
            xy,
            Self {
                uid,
                index,
                additional,
                durability,
                enhance,
                value,
                owner: u16::MAX,
            },
        ))
    }
}
