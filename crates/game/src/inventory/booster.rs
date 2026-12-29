//! 486980、A6C950 的背包总重及 58A490 的开包资格，频道与本机共用。
use super::*;
use crate::character::attributes::CharacterAttributes;
use dnf_protocol::player::PlayerData;
use dnf_pvf::equipment::{BoosterChoice, BoosterInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryWeight {
    pub current: i32,
    pub maximum: i32,
}

impl InventoryWeight {
    /// 只统计 44EA1B、44EA27 登记的两个空间。穿戴从角色详情取一次，忽略仓库和未穿戴装扮。
    pub fn calculate(
        catalog: &Catalog,
        data: &PlayerData,
        attributes: &CharacterAttributes,
    ) -> Result<Self> {
        let mut current = 0i32;
        for space in [0, 7] {
            if let Some(bag) = data.inventory.spaces.get(&space) {
                for item in bag.values() {
                    if space == 0 && item.slot < QUICK_ITEM_SLOTS.start {
                        continue;
                    }
                    let grams = item_grams(catalog, item.id, item.additional)?;
                    current = current.wrapping_add(grams);
                }
            }
        }
        // 4C6E10 经 +44C 排除默认占位。详情只含实际穿戴，不以损坏与否筛选。
        for item in &data
            .local_details()
            .context("missing worn equipment")?
            .equipment
        {
            current = current.wrapping_add(catalog.get(item.id)?.weight);
        }
        Ok(Self {
            current,
            maximum: attributes.integer("[inventory limit]")?,
        })
    }

    /// 58A4C4 用有符号严格小于；按开启之前的总重判定。
    pub fn can_open(self) -> bool {
        self.current < self.maximum
    }
}

/// 根据 Citris60-Server SpecialRewardGrantRules 与 PremiumRules.Bindings 分离非普通发奖。
pub fn booster_info<'a>(
    catalog: &'a Catalog,
    archive: &Archive,
    id: u32,
    now: i64,
) -> Result<&'a BoosterInfo> {
    let stk = catalog.1.stackables.get(&id).context("未注册的礼包")?;
    ensure!(
        matches!(stk.kind.as_str(), "[booster]" | "[booster random]"),
        "非背包开启类型"
    );
    ensure!(!stk.disabled && !expired(stk, now), "脚本禁用或已过期");
    let info = stk
        .booster
        .as_deref()
        .context("缺少完整的 [booster info]")?;
    ensure!(!info.groups.is_empty(), "无奖励组");
    let mut draws = 0;
    for group in &info.groups {
        ensure!(
            group.draws > 0 && group.draws <= 100 - draws && group.total > 0,
            "抽取次数或权重无效"
        );
        draws += group.draws;
        for choice in &group.choices {
            ensure!(choice.item > 0 && choice.count > 0, "无效奖励编号或数量");
            let id = choice.item;
            match id {
                1 => continue, // 复活币写进度余额，不进入普通槽
                _ if cargo_reward_capacity(id).is_some() => continue,
                _ if catalog.1.premium.contract(id).is_some() => continue,
                137 | 193 => {
                    bail!("账号权益 {id}")
                }
                _ => {}
            }
            if choice.avatar.is_some() || catalog.0.get(&id).is_some_and(|v| v.avatar.is_some()) {
                booster_avatar(catalog, archive, &group.tag, choice)?;
                continue;
            }
            ensure!(
                !catalog.0.get(&id).is_some_and(|v| v.slot == 19),
                "宠物实例 {id}"
            );
            ensure!(
                !catalog
                    .1
                    .stackables
                    .get(&id)
                    .is_some_and(|s| expired(s, now)),
                "奖励已过期 {id}"
            );
            destination(catalog, archive, id).with_context(|| format!("奖励分栏 {id}"))?;
        }
    }
    Ok(info)
}

/// 自助领取只展开全部奖励确定且全是契约的礼包。混合、随机或要材料的仍由开包入口处理。
pub fn contract_booster(
    catalog: &Catalog,
    id: u32,
    count: u32,
    level: i32,
    now: i64,
    claim: bool,
) -> Result<Option<Vec<cash_shop::Grant>>> {
    let Some(stk) = catalog.1.stackables.get(&id) else {
        return Ok(None);
    };
    if stk.kind != "[cera booster]" && !(claim && stk.kind == "[booster]") {
        return Ok(None);
    }
    let Some(info) = stk.booster.as_deref() else {
        return Ok(None);
    };
    if info.need_material.is_some() || info.groups.is_empty() {
        return Ok(None);
    }
    let mut grants = Vec::new();
    for group in &info.groups {
        let [choice] = group.choices.as_slice() else {
            return Ok(None);
        };
        if choice.avatar.is_some() || catalog.1.premium.contract(choice.item).is_none() {
            return Ok(None);
        }
        ensure!(group.total > 0 && group.draws > 0 && choice.count > 0, "无效契约奖励组");
        grants.push(cash_shop::Grant {
            id: choice.item,
            count: count.checked_mul(group.draws)
                .and_then(|n| n.checked_mul(choice.count)).context("契约数量溢出")?,
            days: 0,
        });
    }
    ensure!(stk.meets_level_and_enabled(level) && !expired(stk, now), "契约礼包不可用");
    Ok(Some(grants))
}

/// 脚本绝对期限为 Unix 秒，实例剩余期限另由库存事务校验。
fn expired(stk: &Stackable, now: i64) -> bool {
    stk.expiration_date
        .is_some_and(|t| t > 0 && i64::from(t) <= now)
}

/// 8D90DB、8D90E8 的装扮附加列与 EQU 共同限定期限和选项。预检和发放共用模板。
pub fn booster_avatar(
    catalog: &Catalog,
    archive: &Archive,
    tag: &str,
    choice: &BoosterChoice,
) -> Result<(Item, u16)> {
    let id = choice.item;
    let avatar = catalog
        .0
        .get(&id)
        .and_then(|e| e.avatar.as_deref())
        .with_context(|| format!("缺少装扮 {id}"))?;
    // [etc] 中的装扮只接受唯一可选属性。不能从多项能力中替玩家选择。
    let days = match (tag, choice.avatar) {
        ("[avatar]", Some((days, 0))) if avatar.select_ability.is_empty() => days,
        ("[etc]", None) if avatar.select_ability.len() == 1 => 0,
        _ => bail!("装扮发放 {id}"),
    };
    if days > 0
        && let Some(&period) = avatar.integers.get("[usable period]")
    {
        ensure!(i32::from(days) == period, "装扮期限不一致 {id}");
    }
    // 指定天数的装扮无永久孔位。未指定时继续使用 EQU 的期限和永久孔位规则。
    let sockets = (days > 0).then_some([0; 5]);
    let (_, item) = template_with_sockets(catalog, archive, id, 0, 0, sockets)?;
    Ok((item, days))
}

/// 逐表核对默认分支、每个正权重区间、强化边界与真实奖励模板。
#[test]
#[ignore]
fn consumable_lottery_tables() -> Result<()> {
    use dnf_pvf::equipment::{LotteryParameters, LotteryRule};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let archive = Archive::from_bytes(std::fs::read(path)?, &Default::default())?;
    let catalog = Catalog::load_runtime(&archive)?;
    let params = LotteryParameters::load(&archive)?;
    for (n, band) in [(0,0..=0), (7399,0..=0), (7400,1..=6), (9899,1..=6), (9900,7..=10), (9999,7..=10)] {
        assert_eq!(params.band(n), Some(band));
    }
    let mut tables = [0; 3];
    let mut rejected = std::collections::BTreeSet::new();
    let mut invalid = std::collections::BTreeMap::<_,std::collections::BTreeSet<_>>::new();
    let mut tested = std::collections::BTreeMap::new();
    for (&id, stk) in &catalog.1.stackables {
        let group = match stk.kind.as_str() {
            "[legacy]" => 0,
            "[upgradable legacy]" => 1,
            "[stackable legacy]" => 2,
            _ => continue,
        };
        tables[group] += 1;
        if group == 2 {
            assert!(stk.lottery_window().is_none());
            continue;
        }
        let Ok(rule) = LotteryRule::read(&catalog, &archive, id) else {
            rejected.insert(id);
            continue;
        };
        assert_eq!(rule.select(100_000), rule.default);
        let mut start = 0;
        for (end, value) in rule.choices.iter().copied().chain([(100_001, rule.default)]) {
            if end == start { continue; }
            assert_eq!(rule.select(start), value);
            assert_eq!(rule.select(end - 1), value);
            start = end;
            let ok = *tested.entry((value.item, value.count)).or_insert_with(|| {
                destination(&catalog, &archive, value.item).is_ok_and(|d| d.stackable || value.count == 1)
                    && template(&catalog, &archive, value.item, 0, 0).is_ok()
            });
            if !ok { invalid.entry(id).or_default().insert(value.item); }
        }
    }
    assert_eq!(tables, [81, 136, 3]);
    assert_eq!(rejected, [7038, 7070].into());
    eprintln!("含不可发放分支的奖池 {invalid:?}");
    assert_eq!(invalid.keys().copied().collect::<Vec<_>>(), [7150, 7235, 7254]);
    Ok(())
}
