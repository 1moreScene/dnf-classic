//! 9A96E0 发送 REPAIR_EQUIPMENT，414540 按目标恢复装备及快捷栏耐久。
use crate::player::PlayerData;
use anyhow::{Result, ensure};

pub const REPAIR_EQUIPMENT: u16 = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepairTarget {
    pub space: u8,
    pub slot: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepairChange {
    pub target: RepairTarget,
    pub id: u32,
    pub before: u16,
    pub maximum: u16,
    pub attribute: u8,
}

impl RepairTarget {
    pub const ALL: Self = Self {
        space: 0,
        slot: u16::MAX,
    };

    /// 只接受三字节正文或尾部全零的一个完整块。
    pub fn parse(body: &[u8]) -> Result<Self, u8> {
        if !matches!(body.len(), 3 | 16) || body[3..].iter().any(|&b| b != 0) {
            return Err(19);
        }
        let space = body[0];
        let slot = u16::from_le_bytes([body[1], body[2]]);
        match space {
            0 if slot >= 3 => Ok(Self { space, slot }),
            3 if slot <= 22 || slot == u16::MAX => Ok(Self { space, slot }),
            _ => Err(17),
        }
    }

    /// 全部修理不遍历普通背包页，单件可指向背包中的装备。
    pub fn includes(self, target: Self) -> bool {
        if self.slot == u16::MAX {
            match target.space {
                0 => super::QUICK_ITEM_SLOTS.contains(&target.slot),
                3 => target.slot <= 22,
                _ => false,
            }
        } else {
            target == self
        }
    }

    /// 空间后接小端无符号短槽号，不提交金额。
    pub fn body(self) -> [u8; 3] {
        let [lo, hi] = self.slot.to_le_bytes();
        [self.space, lo, hi]
    }
}

impl PlayerData {
    /// 先验证全批槽位和原耐久，再同步本人的角色详情、库存镜像和金币。
    pub fn apply_repair(&mut self, changes: &[RepairChange], balance: u32) -> Result<()> {
        for change in changes {
            let RepairTarget { space, slot } = change.target;
            let item = self.inventory.spaces.get(&space).and_then(|v| v.get(&slot));
            if space == 3 {
                ensure!(
                    self.local_details()
                        .is_some_and(|d| d.equipment.iter().any(|i| u16::from(i.slot) == slot
                            && i.id == change.id
                            && i.attribute == change.attribute
                            && i.durability == change.before)),
                    "repair equipment changed"
                );
            }
            ensure!(
                item.map_or(space == 3, |i| i.id == change.id
                    && i.attribute == change.attribute
                    && i.durability == change.before),
                "repair slot changed"
            );
        }
        self.inventory.set_gold(balance)?;
        for change in changes {
            let RepairTarget { space, slot } = change.target;
            if space == 3
                && let Some(item) = self
                    .details
                    .iter_mut()
                    .find(|d| Some(d.actor_id) == self.actor_id)
                    .and_then(|d| d.equipment.iter_mut().find(|i| u16::from(i.slot) == slot))
            {
                item.durability = change.maximum;
            }
            if let Some(item) = self
                .inventory
                .spaces
                .get_mut(&space)
                .and_then(|v| v.get_mut(&slot))
            {
                item.durability = change.maximum;
            }
        }
        Ok(())
    }
}

impl crate::Client {
    /// 41450B 成功应答只回传余额与目标，按已确认的原槽位更新连接快照。
    pub fn repair_equipment(
        &mut self,
        target: RepairTarget,
        changes: &[RepairChange],
    ) -> Result<Result<u32, u8>> {
        let body = target.body();
        self.send(REPAIR_EQUIPMENT, &body)?;
        let reply = self.wait(1, REPAIR_EQUIPMENT)?;
        match reply.body.as_slice() {
            [0, error] => Ok(Err(*error)),
            [1, a, b, c, d, rest @ ..] if rest == body => {
                let balance = u32::from_le_bytes([*a, *b, *c, *d]);
                self.player_data.apply_repair(changes, balance)?;
                Ok(Ok(balance))
            }
            _ => anyhow::bail!("invalid REPAIR_EQUIPMENT reply"),
        }
    }
}
