//! STK 的使用声明。恢复、战斗召唤、场地 NPC 和经验药共享角色等级及背包资格。
use super::*;
use super::change_status as stat;

/// 483BE0、PvfScriptHelpers.IsTowerTemporaryItem 对整个编号区间生效，包含材料 6515。
pub fn is_tower_temporary_item(id: u32) -> bool {
    (6500..7000).contains(&id)
}

/// 4C7448..4C74A8 对玩家的全部 STK 检查 DGN 开关。只豁免 24 的塔限制，宠物条件另查。
pub fn meets_tower_item_limit(id: u32, tower: Option<bool>) -> bool {
    tower != Some(true) || id == 24 || is_tower_temporary_item(id)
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

/// 47E6A0 的普通能力与 482870 的异常抗性分别挂接。
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ItemStats {
    pub changes: Vec<ChangeStatus>,
    /// 已由派生工厂传给 +50 的分类，未指定时使用 47D120。
    pub category: Option<i32>,
    /// 592350 的每个附加对象带独立分类，按能力号保存，移除某一项不能改变其余项的分类。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<(i32, i32)>,
    pub alternative: Option<(u32, Vec<ChangeStatus>)>,
    pub remove_harmful: bool,
    pub resistances: Vec<(usize, i32)>,
    pub duration_ms: i32,
    pub party: bool,
    pub maintenance: [bool; 4],
    pub buff: Option<(String, i32)>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub enum WeaponPotion {
    Circle {
        index: u16,
        data: [i32; 3],
    },
    Direct {
        element: Option<i32>,
        category: i32,
        duration_ms: i32,
    },
}

impl ItemStats {
    /// 589BA6 先取工厂逐项分类，普通 STK 由 47D120 返回 578F40 的分类。
    pub fn change_category(&self, kind: i32) -> i32 {
        if let Some(&(_, category)) = self.categories.iter().find(|row| row.0 == kind) {
            return category;
        }
        self.category.unwrap_or(match kind {
            stat::STRENGTH => 82,
            stat::INTELLIGENCE => 84,
            stat::SPIRIT => 85,
            stat::VITALITY => 83,
            stat::PHYSICAL_ATTACK => 87,
            stat::PHYSICAL_DEFENSE => 86,
            stat::JUMP_POWER => 112,
            stat::ATTACK_SPEED => 91,
            stat::MOVE_SPEED => 90,
            stat::CAST_SPEED => 133,
            stat::HP_MAX => 134,
            stat::HP_REGEN => 135,
            stat::PHYSICAL_CRITICAL => 137,
            stat::MAGICAL_CRITICAL => 136,
            stat::FIRE_RESISTANCE..=stat::LIGHT_RESISTANCE => kind + 120,
            stat::ALL_ACTIVE_STATUS_RESISTANCE => 81,
            stat::STUCK_RESISTANCE => 144,
            stat::MP_REGEN => 145,
            stat::EXTRA_SPEED_RATE => 146,
            stat::MP_MAX => 175,
            _ => 0,
        })
    }

    /// 578FA4 在 +50 的上限参数为 -1 时取 FD63D8。仅列物品工厂和 47D120 使用的分类。
    pub fn category_limit(category: i32) -> usize {
        match category {
            0 => 0,
            96..=106 => 5,
            _ => 1,
        }
    }

    /// 4770B0 → 592350 按创建顺序挂接能力和对应的类别。
    fn from_changes(duration_ms: i32, rows: &[(i32, bool, f32, i32)]) -> Self {
        let mut stats = Self { duration_ms, ..Default::default() };
        for &(kind, percent, value, category) in rows {
            stats.changes.push(ChangeStatus { kind, percent, value });
            stats.categories.push((kind, category));
        }
        stats
    }

    /// 8D97E5 逐组三列读到段尾，8D989D 在能力表未命中时改查异常抗性表。
    fn read(fields: &ItemFields, r: &mut Reader) -> Result<Self> {
        let mut stats = Self::default();
        while r.more() {
            let percent = r.string()? != "+";
            let value = r.integer()?;
            let name = r.string()?;
            let change = ChangeStatus::from_parts(&name, false, percent, value as f32);
            if change.kind == stat::INVALID {
                // 8D0883 未命中的返回值为零。
                let index = match name.as_str() {
                    "freeze resistance" | "curse resistance" | "hold resistance" => {
                        crate::character::STATUS_RESISTANCE_TAGS
                            .iter()
                            .position(|s| s.trim_matches(['[', ']']) == name)
                            .context("missing CHR status resistance")?
                    }
                    _ => 0,
                };
                stats.resistances.push((index, value));
            } else {
                stats.changes.push(change);
            }
        }
        let mut duration = fields
            .field("[stat change duration]")
            .context("missing stat duration")?
            .reader();
        stats.duration_ms = duration.integer()?;
        stats.party = match duration.string()?.as_str() {
            "myself" => false,
            "party" => true,
            _ => bail!("invalid stat target"),
        };
        ensure!(
            stats.duration_ms > 0 && !duration.more(),
            "invalid stat duration"
        );
        if let Some(f) = fields.field("[effect maintenance]") {
            let mut r = f.reader();
            let flags = r.integers::<4>()?;
            ensure!(
                !r.more() && flags.iter().all(|v| matches!(*v, 0 | 1)),
                "invalid effect flags"
            );
            stats.maintenance = flags.map(|v| v == 1);
        }
        stats.read_buff(fields)?;
        Ok(stats)
    }

    /// 47F700 的霸体独立于属性变化，二者同时存在时只登记一次。
    fn read_buff(&mut self, fields: &ItemFields) -> Result<()> {
        if let Some(f) = fields.field("[buff]") {
            let mut r = f.reader();
            let key = r.string()?;
            let ms = r.integer()?;
            ensure!(
                key == "superarmor" && ms > 0 && r.string()? == "myself" && !r.more(),
                "invalid stat buff"
            );
            self.buff = Some((key, ms));
            if self.duration_ms == 0 {
                self.duration_ms = ms;
            }
        }
        Ok(())
    }
}

/// 5924D0 取有符号奇偶；593650 的脚本型硬币按五个整数确定界限、资源和数值。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct FortuneCoin {
    threshold: Option<i32>,
    pub recovery: RecoveryAmount,
    pub loss: f64,
}

impl FortuneCoin {
    /// 592804、5928BF 直接使用单精度常数。593580 分支的百分数另乘 D15FF4。
    pub(super) fn read(id: u32, fields: &ItemFields) -> Result<Option<Self>> {
        let coin = match id {
            1047 => Self {
                threshold: None,
                recovery: RecoveryAmount { value: RecoveryValue::Ratio(0.2), duration_ms: 100 },
                loss: f64::from(0.15_f32),
            },
            7575 | 2600011 => {
                let values = fields.args("[int data]").iter().map(|s| s.parse::<i32>())
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let &[limit, 0, gain, loss, duration_ms] = values.as_slice() else {
                    bail!("invalid HP fortune coin {id}");
                };
                Self {
                    threshold: Some(limit),
                    recovery: RecoveryAmount { value: RecoveryValue::Percent(gain), duration_ms },
                    loss: f64::from(loss as f32) * f64::from(0.01_f32),
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(coin))
    }

    /// 593681..5936BF 用 18h 中同一个时刻做有符号除法，界限为零时不进入成功分支。
    pub fn good(self, time: u32) -> bool {
        match self.threshold {
            None => time as i32 % 2 == 1,
            Some(limit) => limit != 0 && time as i32 % 100 <= limit,
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Consumable {
    pub coin: Option<FortuneCoin>,
    /// 593F30 的三个零参数表示自身全部状态以及允许解除的附加对象。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dispel_all: bool,
    /// CNHolyBlessing 的有效期。原说明的 20 分钟与 STK 的冷却时长相同，生效和消耗分别计时。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holy_blessing_ms: Option<i32>,
    pub stats: Option<ItemStats>,
    pub enchant: Option<WeaponPotion>,
    pub summon: Option<ItemSummon>,
    pub npc: Option<u32>,
    pub experience: Option<ExperiencePotion>,
    pub costs: Vec<(u32, u32)>,
    pub need_material: Option<(u32, u32)>,
}

impl Consumable {
    /// 第三列控制频道保存和 188 恢复，普通房间内的短效药不写库。
    pub fn persistent_duration(&self) -> Option<i32> {
        self.experience
            .filter(|e| e.maintenance[2])
            .map(|e| e.duration_ms)
            .or_else(|| {
                self.stats
                    .as_ref()
                    .filter(|s| s.maintenance[2])
                    .map(|s| s.duration_ms)
            })
    }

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
                "[stat change]",
                "[buff]",
            ]
            .iter()
            .any(|t| fields.field(t).is_some())
        {
            return Ok(None);
        }
        let mut item = Self::default();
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
                "[stat change]" => {
                    ensure!(
                        f.closed && f.children.0.is_empty() && r.more(),
                        "invalid stat change"
                    );
                    item.stats = Some(ItemStats::read(fields, &mut r)?);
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
        if item.stats.is_none() && fields.field("[buff]").is_some() {
            let mut stats = ItemStats::default();
            stats.read_buff(fields)?;
            item.stats = Some(stats);
        }
        ensure!(
            usize::from(item.summon.is_some())
                + usize::from(item.npc.is_some())
                + usize::from(item.experience.is_some())
                + usize::from(item.stats.is_some())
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
    /// 5956A0 物品工厂。脚本没有声明这些派生类的参数，玩家和 APC 共同读取此处。
    pub(super) fn install_use_factory(&mut self, id: u32) {
        if self.kind != "[waste]" {
            return;
        }
        match id {
            // 596BB1 → 596CAB → 595640，D37F24+C0 指向 5AAC50。成功使用仅登记本人的复活资格。
            2600020 => {
                self.consumable.get_or_insert_with(Default::default).holy_blessing_ms =
                    Some(self.cool_time.duration_ms);
            }
            // 596BFE → 595580 → 5AB500，立即分派对象消息 1，再延时 30000 毫秒清除。
            2600027 => {
                self.consumable.get_or_insert_with(Default::default).stats = Some(ItemStats {
                    buff: Some(("unbreakable".to_owned(), 30_000)),
                    duration_ms: 30_000,
                    ..Default::default()
                });
            }
            // 596C35 → 4770B0、5922C0。FD63D8 的 180 类最多保留一份。
            2600021 => {
                self.consumable.get_or_insert_with(Default::default).stats = Some(ItemStats {
                    category: Some(180),
                    changes: vec![ChangeStatus { kind: 49, percent: true, value: -30. }],
                    duration_ms: 600_000,
                    ..Default::default()
                });
            }
            // 595904、595978 → 594FA0，原封传递 12 字节创建资料。
            1017 | 1018 => {
                self.consumable.get_or_insert_with(Default::default).enchant =
                    Some(WeaponPotion::Circle {
                        index: 48018,
                        data: [60_000, (id - 1017) as i32, 93],
                    })
            }
            // 595EEB、595F0D → 592260 → 5AAEA0，使用瞬间生成原地冲击波。
            1025 | 6506 => {
                self.projectile = Some(Box::new(ThrowItem {
                    style: 0,
                    values: [48001, 2, 0, 0, 0, 0],
                    particle: String::new(),
                }))
            }
            // 59E156 → 58B240 仅有普通 +C0 → 47F700。仍走 47 扣件和组冷却，不能从名字补造属性。
            6507..=6510 => {
                self.consumable.get_or_insert_with(Default::default);
            }
            // 595D09、595E19、5963F3、59649E 等走相同的 592350 工厂，效果按各自的类别叠加。
            6502 | 6503 | 6518 | 6519 => {
                let (duration, value) = if id < 6518 { (1_800_000, 10.) } else { (300_000, 5.) };
                let rows = if matches!(id, 6502 | 6518) {
                    [(stat::MOVE_SPEED, true, value, 103), (stat::ATTACK_SPEED, true, value, 104)]
                } else {
                    [(stat::PHYSICAL_ATTACK, true, value, 105), (stat::PHYSICAL_DEFENSE, true, value, 106)]
                };
                self.consumable.get_or_insert_with(Default::default).stats =
                    Some(ItemStats::from_changes(duration, &rows));
            }
            // 5956A0 的其他多对象药剂与塔中掉落的药剂共用属性和计时入口。
            6504 | 6505 | 6511 | 6513 | 6514 => {
                let stats = match id {
                    6504 => ItemStats::from_changes(600_000, &[(stat::STUCK_RESISTANCE, false, 7., 100)]),
                    6505 => ItemStats::from_changes(1_800_000, &[
                        (stat::FIRE_RESISTANCE, false, 15., 96),
                        (stat::WATER_RESISTANCE, false, 15., 97),
                        (stat::DARK_RESISTANCE, false, 15., 98),
                        (stat::LIGHT_RESISTANCE, false, 15., 99),
                    ]),
                    6511 => ItemStats::from_changes(60_000, &[(stat::PHYSICAL_CRITICAL, false, 50., 92)]),
                    6513 => ItemStats::from_changes(30_000, &[
                        (stat::STRENGTH, false, 150., 82),
                        (stat::INTELLIGENCE, false, 150., 84),
                        (stat::VITALITY, true, -100., 83),
                        (stat::PHYSICAL_DEFENSE, true, -100., 86),
                        (stat::CANCEL_ELEMENT_RESISTANCE, true, -100., 79),
                    ]),
                    _ => ItemStats::from_changes(1_800_000, &[
                        (stat::MAGICAL_ATTACK, true, 10., 102),
                        (stat::MAGICAL_DEFENSE, true, 10., 101),
                    ]),
                };
                self.consumable.get_or_insert_with(Default::default).stats = Some(stats);
            }
            // 596113 → 593F30 → 5AAFE0，使用者本人解除异常，再处理可解除附加。
            6512 => {
                self.use_wav = Some("USE_DEBUFF".into());
                self.consumable.get_or_insert_with(Default::default).dispel_all = true;
            }
            // 595AE4..595B9D 暗属性攻击与暗抗是两个独立效果。
            1082 => {
                let duration_ms = 60_000;
                let c = self.consumable.get_or_insert_with(Default::default);
                c.enchant = Some(WeaponPotion::Direct {
                    element: Some(2),
                    category: 93,
                    duration_ms,
                });
                c.stats = Some(ItemStats {
                    category: Some(79),
                    changes: vec![ChangeStatus {
                        kind: stat::DARK_RESISTANCE,
                        percent: false,
                        value: 10.,
                    }],
                    duration_ms,
                    ..Default::default()
                });
                self.use_wav = Some("CHARM_FIRE_USE".into());
            }
            // 59651C、5965D4、5967D7、596864 先构造能力，后两项还由 594380 恢复 HP。
            7099 | 7100 | 7158 | 7159 => {
                let kind = if matches!(id, 7100 | 7158) { stat::INTELLIGENCE } else { stat::STRENGTH };
                self.consumable.get_or_insert_with(Default::default).stats = Some(ItemStats {
                    changes: vec![ChangeStatus {
                        kind,
                        percent: false,
                        value: 50.,
                    }],
                    duration_ms: if id < 7158 { 1_800_000 } else { 300_000 },
                    ..Default::default()
                });
            }
            // 5AAAB0 → 5AA900 仅跳过加速和祝福，随后给攻击者的未命中值加 -1000。
            7104 => {
                self.use_wav = Some("USE_DEBUFF".into());
                self.consumable.get_or_insert_with(Default::default).stats = Some(ItemStats {
                    changes: vec![ChangeStatus {
                        kind: stat::STUCK,
                        percent: false,
                        value: -1000.,
                    }],
                    remove_harmful: true,
                    duration_ms: 30_000,
                    ..Default::default()
                });
            }
            // 594277 和 5942C7 依次创建物理和魔法暴击；594975 以余数选择两组之一。
            7109 | 7186 => {
                let cookie = id == 7109;
                let changes = |kinds: &[i32]| {
                    kinds
                        .iter()
                        .map(|&kind| ChangeStatus {
                            kind,
                            percent: true,
                            value: if cookie { 20. } else { 30. },
                        })
                        .collect()
                };
                self.consumable.get_or_insert_with(Default::default).stats = Some(ItemStats {
                    changes: changes(&[stat::PHYSICAL_CRITICAL, stat::MAGICAL_CRITICAL]),
                    category: Some(0),
                    alternative: (!cookie).then(|| (50, changes(&[stat::STRENGTH, stat::INTELLIGENCE, stat::VITALITY, stat::SPIRIT]))),
                    duration_ms: if cookie { 20_000 } else { 30_000 },
                    ..Default::default()
                });
            }
            // 593FD0 每次使用才抽取属性。
            1091 => {
                self.consumable.get_or_insert_with(Default::default).enchant =
                    Some(WeaponPotion::Direct {
                        element: None,
                        category: 0,
                        duration_ms: 30_000,
                    })
            }
            _ => {}
        }
    }

    /// 客户端和频道使用同一套等级、禁用和塔内资格。实例的到期时间由库存查询负责。
    pub fn usable_in_dungeon(&self, id: u32, level: i32, unix_seconds: i64) -> bool {
        self.usable_in_room(id,level,unix_seconds,None)
    }

    /// 4C743E…4C74A8 及 InventoryHandlers.cs 的塔外限制，24 仍须通过 STK 的使用检查。
    pub fn usable_in_room(&self, id: u32, level: i32, unix_seconds: i64, tower: Option<bool>) -> bool {
        if !meets_tower_item_limit(id, tower) || (tower.is_none() && is_tower_temporary_item(id)) {
            return false;
        }
        // 47D840 的 +19C 非空时仅模块 3 允许召唤 APC，和图标资格是两次独立检查。
        if tower.is_some() && self.consumable.as_ref().and_then(|c| c.summon).is_some_and(|s| s.apc) {
            return false;
        }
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
            return true;
        }
        self.recovery
            .as_ref()
            .is_some_and(|r| r.accepts_recovery(level))
    }
}
