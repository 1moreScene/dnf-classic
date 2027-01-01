//! 本版 261 至 263 仅有命令枚举。以下是项目公会仓库扩展，复用 Cell、物品行和角色名编码。
use crate::{Reader, avatar::Cell, inventory::Item, name_bytes, put_string};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const GUILD_CARGO_PUSH_ITEM: u16 = 261;
pub const GUILD_CARGO_POP_ITEM: u16 = 262;
pub const GUILD_CARGO_MOVE_ITEM: u16 = 263;
/// 与个人金库的 NOTI13 空间 2 分离。命令用于打开、按页查看流水、扩容和金币，通知用于全量快照。
pub const GUILD_STORAGE: u16 = u16::MAX - 3;
pub const LOG_PAGE_SIZE: usize = u8::MAX as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Push,
    Pop,
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    History(u32),
    Upgrade(u8),
    Gold {
        deposit: bool,
        amount: u32,
        revision: u32,
    },
    Item {
        kind: Transfer,
        from: Cell,
        to: Cell,
        amount: u32,
        revision: u32,
    },
}

impl Action {
    /// 角色不能提交物品属性或目标公会。使用槽号、编号和读取时的版本校验旧窗口。
    pub fn write(self, out: &mut Vec<u8>) -> u16 {
        match self {
            Self::Open => out.push(0),
            Self::History(page) => {
                out.push(1);
                out.extend(page.to_le_bytes());
            }
            Self::Upgrade(stage) => out.extend([2, stage]),
            Self::Gold {
                deposit,
                amount,
                revision,
            } => {
                out.extend([3, deposit.into()]);
                out.extend(amount.to_le_bytes());
                out.extend(revision.to_le_bytes());
            }
            Self::Item {
                kind,
                from,
                to,
                amount,
                revision,
            } => {
                from.write(out);
                to.write(out);
                out.extend(amount.to_le_bytes());
                out.extend(revision.to_le_bytes());
                return match kind {
                    Transfer::Push => GUILD_CARGO_PUSH_ITEM,
                    Transfer::Pop => GUILD_CARGO_POP_ITEM,
                    Transfer::Move => GUILD_CARGO_MOVE_ITEM,
                };
            }
        }
        GUILD_STORAGE
    }

    /// 按命令区分方向，拒绝未知子命令及非零尾部。
    pub fn parse(op: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let action = if op == GUILD_STORAGE {
            match r.u8()? {
                0 => Self::Open,
                1 => Self::History(r.u32()?),
                2 => Self::Upgrade(r.u8()?),
                3 => Self::Gold {
                    deposit: flag(&mut r)?,
                    amount: r.u32()?,
                    revision: r.u32()?,
                },
                _ => anyhow::bail!("unknown guild storage operation"),
            }
        } else {
            Self::Item {
                kind: match op {
                    GUILD_CARGO_PUSH_ITEM => Transfer::Push,
                    GUILD_CARGO_POP_ITEM => Transfer::Pop,
                    GUILD_CARGO_MOVE_ITEM => Transfer::Move,
                    _ => anyhow::bail!("unknown guild cargo packet"),
                },
                from: Cell::read(&mut r)?,
                to: Cell::read(&mut r)?,
                amount: r.u32()?,
                revision: r.u32()?,
            }
        };
        r.padding()?;
        Ok(action)
    }
}

/// 布尔量仅接受两个值，防止非法方向被误解为存入。
fn flag(r: &mut Reader<'_>) -> Result<bool> {
    let n = r.u8()?;
    ensure!(n <= 1, "invalid guild storage flag");
    Ok(n == 1)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub timestamp: u32,
    pub name: String,
    pub deposit: bool,
    /// 沿用个人背包的金币编号 0，其余均为原物品编号。
    pub item: u32,
    pub amount: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub guild_id: u32,
    pub stage: u8,
    pub capacity: u16,
    pub gold: u32,
    pub revision: u32,
    pub items: BTreeMap<u16, Item>,
    pub log: Vec<Entry>,
    pub page: u32,
    pub more: bool,
}

impl Snapshot {
    /// 校验完整记录，防止已删基地复用旧仓、损坏行挤占仓库容量。
    fn validate(&self) -> Result<()> {
        ensure!(
            self.guild_id > 0
                && self.stage <= 5
                && (self.stage == 0) == (self.capacity == 0)
                && (self.stage != 0 || self.gold == 0)
                && self.items.iter().all(|(&slot, item)| slot < self.capacity
                    && item.slot == slot
                    && item.id != 0
                    && item.id != u32::MAX
                    && matches!(item.avatar_sockets.len(), 0 | 30))
                && self.log.iter().all(|r| r.amount != 0 && !r.name.is_empty()),
            "invalid guild storage data"
        );
        Ok(())
    }

    /// 共享仓库混装多种空间，用单个标记指定是否带装扮扩展，行内沿用 Item 的固定布局。
    pub fn body(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut b = self.guild_id.to_le_bytes().to_vec();
        b.push(self.stage);
        b.extend(self.capacity.to_le_bytes());
        b.extend(self.gold.to_le_bytes());
        b.extend(self.revision.to_le_bytes());
        b.extend(self.page.to_le_bytes());
        b.push(self.more.into());
        b.push(self.log.len().try_into()?);
        for entry in &self.log {
            b.extend(entry.timestamp.to_le_bytes());
            put_string(&mut b, &name_bytes(&entry.name)?);
            b.push(entry.deposit.into());
            b.extend(entry.item.to_le_bytes());
            b.extend(entry.amount.to_le_bytes());
        }
        b.extend(u16::try_from(self.items.len())?.to_le_bytes());
        for item in self.items.values() {
            let avatar = !item.avatar_sockets.is_empty();
            b.push(avatar.into());
            item.write(avatar, &mut b)?;
        }
        Ok(b)
    }

    /// 先解析整页再替换旧快照，校验重复槽位、错误的套接字扩展和尾随数据。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let mut s = Self {
            guild_id: r.u32()?,
            stage: r.u8()?,
            capacity: r.u16()?,
            gold: r.u32()?,
            revision: r.u32()?,
            page: r.u32()?,
            more: flag(&mut r)?,
            ..Self::default()
        };
        for _ in 0..r.u8()? {
            s.log.push(Entry {
                timestamp: r.u32()?,
                name: r.gbk_string(64)?,
                deposit: flag(&mut r)?,
                item: r.u32()?,
                amount: r.u32()?,
            });
        }
        for _ in 0..r.u16()? {
            let space = u8::from(flag(&mut r)?);
            let item = Item::read(&mut r, space, &mut |_| Ok(false))?;
            ensure!(
                (space == 0 || item.avatar_sockets.len() == 30)
                    && s.items.insert(item.slot, item).is_none(),
                "invalid guild storage item"
            );
        }
        r.finish()?;
        s.validate()?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三种命令方向和版本必须原样往返，不接受截断、非法方向及额外的非零字节。
    #[test]
    fn guild_storage_actions() -> Result<()> {
        let item = |kind| Action::Item {
            kind,
            from: Cell { slot: 73, id: 3171 },
            to: Cell { slot: 110, id: 0 },
            amount: 10,
            revision: 0x12345678,
        };
        for operation in [
            Action::Open,
            Action::History(2),
            Action::Upgrade(5),
            Action::Gold {
                deposit: true,
                amount: 500,
                revision: 7,
            },
            item(Transfer::Push),
            item(Transfer::Pop),
            item(Transfer::Move),
        ] {
            let mut body = Vec::new();
            let op = operation.write(&mut body);
            assert_eq!(Action::parse(op, &body)?, operation);
            for n in 0..body.len() {
                assert!(Action::parse(op, &body[..n]).is_err());
            }
            body.resize(body.len().div_ceil(16) * 16, 0);
            assert_eq!(Action::parse(op, &body)?, operation);
            *body.last_mut().unwrap() = 1;
            assert!(Action::parse(op, &body).is_err());
        }
        assert!(Action::parse(GUILD_STORAGE, &[3, 2, 1, 0, 0, 0, 0, 0, 0, 0]).is_err());
        Ok(())
    }

    /// 升降职、退会、删基地及跨公会延迟包都不能保留旧仓；个人金库独立。
    #[test]
    fn guild_storage_lifetime() -> Result<()> {
        use crate::{guild::*, player::PlayerData};
        let mut p = PlayerData {
            guild_id: 7,
            ..Default::default()
        };
        p.inventory.cargo_capacity = Some(8);
        p.receive(GUILD_MEMBER_GRADE, &[1])?;
        p.receive(
            GUILD_INFO,
            &GuildInfo {
                name: "公会".into(),
                agit: true,
                ..Default::default()
            }
            .body()?,
        )?;
        let snapshot = Snapshot {
            guild_id: 7,
            stage: 1,
            capacity: 16,
            gold: 100,
            revision: 5,
            items: BTreeMap::from([(
                2,
                Item {
                    slot: 2,
                    id: 39000,
                    avatar_sockets: vec![0; 30],
                    ..Default::default()
                },
            )]),
            log: vec![Entry {
                name: "阿拉德".to_owned(),
                timestamp: 1234,
                item: 39000,
                amount: 1,
                deposit: true,
            }],
            ..Default::default()
        };
        let body = snapshot.body()?;
        p.receive(GUILD_STORAGE, &body)?;
        assert_eq!(p.guild_storage.as_ref(), Some(&snapshot));
        for n in 0..body.len() {
            assert!(p.receive(GUILD_STORAGE, &body[..n]).is_err());
        }
        for old in [
            Snapshot {
                revision: 4,
                ..snapshot.clone()
            },
            Snapshot {
                guild_id: 3,
                ..snapshot.clone()
            },
        ] {
            p.receive(GUILD_STORAGE, &old.body()?)?;
            assert_eq!(p.guild_storage.as_ref(), Some(&snapshot));
        }
        p.receive(GUILD_MEMBER_GRADE_CHANGED, &[4])?;
        p.receive(GUILD_STORAGE, &body)?;
        assert!(p.guild_storage.is_none());
        p.receive(GUILD_MEMBER_GRADE_CHANGED, &[3])?;
        p.receive(GUILD_STORAGE, &body)?;
        assert!(p.guild_storage.is_some());
        p.receive(GUILD_AGIT_DELETED, &[])?;
        p.receive(GUILD_STORAGE, &body)?;
        assert!(p.guild_storage.is_none());
        p.receive(GUILD_DISMISS, &[])?;
        p.receive(GUILD_STORAGE, &body)?;
        assert!(p.guild_storage.is_none());
        assert_eq!(p.inventory.cargo_capacity, Some(8));
        Ok(())
    }
}
