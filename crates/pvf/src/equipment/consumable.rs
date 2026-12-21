//! STK 的使用声明。恢复、战斗召唤、场地 NPC 和经验药共享角色等级及背包资格。
use super::*;

/// 483BE0、PvfScriptHelpers.IsTowerTemporaryItem 对整个编号区间生效，包含材料 6515。
pub fn is_tower_temporary_item(id: u32) -> bool {
    (6500..7000).contains(&id)
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct ItemSummon {
    pub apc: bool,
    pub index: u32,
    pub levels: [i32; 2],
    pub duration: i32,
    /// 保留第五列原值，47D390、47D540 本身每次只创建一只。
    pub parameter: i32,
}

impl ItemSummon {
    /// 47D3D0、47D580 仅当两端都是 -1 才跟随使用者等级。
    pub fn levels(self, owner: i32) -> [i32; 2] {
        if self.levels == [-1; 2] {
            [owner; 2]
        } else {
            self.levels
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ExperiencePotion {
    pub rate: f32,
    pub duration_ms: i32,
    pub maintenance: [bool; 4],
}

#[derive(Debug, Serialize)]
pub struct Consumable {
    pub summon: Option<ItemSummon>,
    pub npc: Option<u32>,
    pub experience: Option<ExperiencePotion>,
    pub costs: Vec<(u32, u32)>,
    pub need_material: Option<(u32, u32)>,
}

impl Consumable {
    /// 8D995E、8D99BE、8D8A92 使用顶层参数，不能把其他脚本内同名子句当成主动道具。
    pub(super) fn read(fields: &ItemFields) -> Result<Option<Box<Self>>> {
        if !matches!(
            fields.value("[stackable type]"),
            "[waste]" | "[unlimited waste]"
        ) || fields.args("[usable job]") != ["[all]"]
            || ![
                "[monster summons]",
                "[summon apc]",
                "[summon npc]",
                "[exp bonus rate]",
            ]
            .iter()
            .any(|t| fields.field(t).is_some())
        {
            return Ok(None);
        }
        let mut item = Self {
            costs: Vec::new(),
            need_material: None,
            summon: None,
            npc: None,
            experience: None,
        };
        for f in &fields.0 {
            let mut r = f.reader();
            match f.tag.as_str() {
                "[monster summons]" | "[summon apc]" => {
                    let [index, low, high, duration, parameter] = r.integers()?;
                    ensure!(
                        duration > 0 && low <= high && (low > 0 || [low, high] == [-1; 2]),
                        "invalid summon"
                    );
                    item.summon = Some(ItemSummon {
                        apc: f.tag == "[summon apc]",
                        index: index.try_into()?,
                        levels: [low, high],
                        duration,
                        parameter,
                    });
                }
                "[summon npc]" => item.npc = Some(r.integer()?.try_into()?),
                "[consume item]" | "[need material]" => {
                    while r.more() {
                        let [id, count] = r.integers()?;
                        ensure!(id > 0 && count > 0, "invalid material requirement");
                        let pair = (id as u32, count as u32);
                        if f.tag == "[consume item]" {
                            item.costs.push(pair);
                        } else {
                            ensure!(
                                item.need_material.replace(pair).is_none(),
                                "duplicate material"
                            );
                        }
                    }
                }
                "[exp bonus rate]" => {
                    let rate = r.float()?;
                    let mut duration = fields
                        .field("[stat change duration]")
                        .context("missing effect duration")?
                        .reader();
                    let duration_ms = duration.integer()?;
                    ensure!(
                        rate.is_finite()
                            && rate > 0.
                            && duration_ms > 0
                            && duration.string()? == "myself"
                            && !duration.more(),
                        "invalid experience declaration"
                    );
                    let flags = fields
                        .field("[effect maintenance]")
                        .context("missing effect flags")?
                        .reader()
                        .integers::<4>()?;
                    ensure!(
                        flags.iter().all(|v| matches!(*v, 0 | 1)),
                        "invalid persistence flags"
                    );
                    item.experience = Some(ExperiencePotion {
                        rate,
                        duration_ms,
                        maintenance: flags.map(|v| v == 1),
                    });
                }
                _ => continue,
            }
            ensure!(!r.more(), "trailing arguments in {}", f.tag);
        }
        ensure!(
            usize::from(item.summon.is_some())
                + usize::from(item.npc.is_some())
                + usize::from(item.experience.is_some())
                == 1,
            "ambiguous use declaration"
        );
        Ok(Some(Box::new(item)))
    }
}

/// InventoryHandlers.TryGetCeraVoucherAmount：先按编号判定，再从整数资料首列取有效面额。
pub(super) fn cera_voucher(id: u32, fields: &ItemFields) -> Option<u32> {
    if fields.value("[stackable type]") != "[waste]" {
        return None;
    }
    let amount = match id {
        133 => 5000,
        134 => 10000,
        135 => 30000,
        136 => 50000,
        190..=192 | 740 => 2000,
        _ => return None,
    };
    Some(
        fields
            .value("[int data]")
            .parse::<u32>()
            .ok()
            .filter(|v| (100..=1_000_000_000).contains(v))
            .unwrap_or(amount),
    )
}

impl Stackable {
    /// 客户端和频道使用同一套等级、禁用和塔内资格。实例的到期时间由库存查询负责。
    pub fn usable_in_dungeon(&self, id: u32, level: i32, unix_seconds: i64) -> bool {
        if self
            .expiration_date
            .is_some_and(|t| t > 0 && i64::from(t) <= unix_seconds)
        {
            return false;
        }
        if !self.meets_level_and_enabled(level) {
            return false;
        }
        if self.consumable.is_some() || self.projectile.is_some() || self.cera_voucher.is_some() {
            return !is_tower_temporary_item(id);
        }
        self.recovery
            .as_ref()
            .is_some_and(|r| r.allowed_in_normal_dungeon(id, level))
    }
}
