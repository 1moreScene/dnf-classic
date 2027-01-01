//! 8CF190 起的 etc/guild.etc 参数表，保留公会建筑和仓库的列。
use crate::{Archive, reader::Reader, script::TokenKind};
use anyhow::{Result, ensure};

#[derive(Debug, Default)]
pub struct GuildRules {
    pub create: u32,
    pub levels: Vec<[u32; 3]>,
    pub point_ratio: u32,
    pub exp_prob: u32,
    pub weights: Vec<[u32; 3]>,
    pub mail: u32,
    pub agit_level: u32,
    pub book_level: u32,
    pub books: Vec<[u32; 2]>,
    pub agit: Vec<[u32; 4]>,
    pub storage: Vec<[u32; 5]>,
}

/// 每个段读到下一个标签为止，行内若提前遇到标签则拒绝残行。
fn rows<const N: usize>(r: &mut Reader) -> Result<Vec<[u32; N]>> {
    let mut rows = Vec::new();
    while r.peek().is_some_and(|t| t.kind != TokenKind::Tag) {
        let mut row = [0; N];
        for n in &mut row {
            *n = r.integer()?.try_into()?;
        }
        rows.push(row);
    }
    Ok(rows)
}

impl GuildRules {
    /// 按项目确定的 1200 经验书等价比例，每点 40 经验。整笔超过本级门槛时不允许捐赠。
    pub fn donation_experience(&self, level: u8, current: u32, points: u32) -> Option<u32> {
        let index = usize::from(level);
        let cap = self.levels.get(index)?[1];
        let amount = points.checked_mul(40)?;
        (amount > 0 && index + 1 < self.levels.len() && current.checked_add(amount)? <= cap)
            .then_some(amount)
    }

    /// 9A42E7 使用的势力战券编号，需求数量取 [agit upgrade info]。
    pub const POWER_TICKET: u32 = 0xcbd;

    /// 只接受完整公会参数段，级别从一开始，频道内等级从零开始。
    pub fn load(a: &Archive) -> Result<Self> {
        Self::parse(&a.read("etc/guild.etc")?)
    }

    /// 8CF256..8CF303 将 [guild exp prob] 当作权重分组数，逐组展开闭区间。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut g = Self::default();
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let key = r.tag()?;
            ensure!(seen.insert(key.clone()), "duplicate guild field {key}");
            match key.as_str() {
                "[guild create cost]" => g.create = r.integer()?.try_into()?,
                "[guild levelup cost]" => g.levels = rows(&mut r)?,
                "[guild point acquirement ratio]" => g.point_ratio = r.integer()?.try_into()?,
                "[guild exp prob]" => g.exp_prob = r.integer()?.try_into()?,
                "[guild exp weight]" => g.weights = rows(&mut r)?,
                "[guild mail]" => g.mail = r.integer()?.try_into()?,
                "[guild level demand for agit]" => g.agit_level = r.integer()?.try_into()?,
                "[guild level demand for buying guild exp book]" => {
                    g.book_level = r.integer()?.try_into()?
                }
                "[guild exp book]" => g.books = rows(&mut r)?,
                "[agit upgrade info]" => g.agit = rows(&mut r)?,
                "[guild storage upgrade info]" => g.storage = rows(&mut r)?,
                "[guild parameter end]" => break,
                _ => anyhow::bail!("unknown guild tag {key}"),
            }
        }
        ensure!(
            !r.more()
                && !g.levels.is_empty()
                && g.levels.len() <= usize::from(u8::MAX)
                && g.levels
                    .iter()
                    .enumerate()
                    .all(|(i, v)| v[0] == i as u32 + 1)
                && g.levels.windows(2).all(|pair| pair[0][1] < pair[1][1])
                && seen.contains("[guild create cost]")
                && !g.weights.is_empty()
                && g.exp_prob as usize == g.weights.len(),
            "invalid guild parameters"
        );
        // 8CF3DF、8CF43A 都固定读取五行。允许独立解析不含建筑的公会参数片段。
        ensure!(
            !seen.contains("[agit upgrade info]") || g.agit.iter().map(|r| r[0]).eq(1..=5),
            "invalid guild agit stages"
        );
        ensure!(
            !seen.contains("[guild storage upgrade info]") || g.storage.iter().map(|r| r[0]).eq(1..=5),
            "invalid guild storage stages"
        );
        // 参考服 ReadGuildRules 不接受重复覆盖同一等级的组，也不要求每个等级都有权重。
        let mut assigned = [false; 256];
        for &[lo, hi, _] in &g.weights {
            ensure!(lo > 0 && lo <= hi && hi <= u8::MAX.into(), "invalid guild experience range");
            for slot in &mut assigned[lo as usize..=hi as usize] {
                ensure!(!*slot, "overlapping guild experience ranges");
                *slot = true;
            }
        }
        Ok(g)
    }

    /// 对应 syncGuild 的 reachedUpgradeThreshold，末级没有可购买的下一级。
    pub fn upgrade_ready(&self, level: u8, experience: u32) -> bool {
        let index = usize::from(level);
        index + 1 < self.levels.len() && experience >= self.levels[index][1]
    }

    /// 9A40CC、9A44F6 用当前阶段索引下一行，零为创建，返回目标阶段、金币、点数、势力战券。
    pub fn agit_upgrade(&self, current: u8) -> Option<[u32; 4]> {
        self.agit.get(usize::from(current)).copied()
    }

    /// 8CF43A 读取的仓库表。项目按阶段、金币、点数、势力战券、额外栏位解释五列。
    pub fn storage_upgrade(&self, current: u8) -> Option<[u32; 5]> {
        self.storage.get(usize::from(current)).copied()
    }

    /// 21592 为新增格数。未购买时为零，拒绝越级和无法编码的栏位数。
    pub fn storage_capacity(&self, stage: u8) -> Option<u16> {
        self.storage.get(..usize::from(stage))?.iter()
            .try_fold(0u16, |slots, row| slots.checked_add(row[4].try_into().ok()?))
    }

    /// 8CF35C..8CF39D 以物品编号查表。能否实例化仍由 stackable.lst 和 STK 决定。
    pub fn book_experience(&self, item: u32) -> Option<u32> {
        self.books.iter().find(|row| row[0] == item).map(|row| row[1])
    }
}

/// 组数、边界、重叠和升级经验门槛均由脚本注册时检验，保留原表的空档。
#[cfg(test)]
#[test]
fn guild_rule_boundaries() -> Result<()> {
    let raw = "[guild create cost] 1 [guild levelup cost] 1 5 1 2 6 1 \
               [guild exp prob] 2 [guild exp weight] 1 15 200 17 99 100 [guild parameter end]";
    let rules = GuildRules::parse(raw.as_bytes())?;
    assert!(!rules.upgrade_ready(0, 4));
    assert!(rules.upgrade_ready(0, 5));
    assert!(!rules.upgrade_ready(1, 6));
    for bad in [
        raw.replace("2 6 1", "2 5 1"),
        raw.replace("prob] 2", "prob] 1"),
        raw.replace("1 15", "0 15"),
        raw.replace("17 99", "15 99"),
        raw.replace("17 99", "99 17"),
        raw.replace("17 99", "17 256"),
    ] {
        assert!(GuildRules::parse(bad.as_bytes()).is_err(), "{bad}");
    }
    Ok(())
}

/// 以原归档验证首行、末行及不同阶段的累加栏位；残缺和乱序的建筑参数表不得入库。
#[cfg(test)]
#[test]
fn guild_facility_rules() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let pvf = Archive::open(path, &Default::default())?;
    let rules = GuildRules::load(&pvf)?;
    assert_eq!(rules.agit_level, 5);
    assert_eq!(rules.agit_upgrade(0), Some([1, 2_000_000, 6_000, 3_500]));
    assert_eq!(rules.agit_upgrade(1), Some([2, 20_000, 2_000, 2]));
    assert_eq!(rules.agit_upgrade(4), Some([5, 50_000, 5_000, 5]));
    assert_eq!(rules.agit_upgrade(5), None);
    assert_eq!(rules.storage_upgrade(0), Some([1, 10_000, 1_000, 1, 16]));
    assert_eq!(rules.storage_upgrade(4), Some([5, 50_000, 5_000, 5, 24]));
    assert_eq!(rules.storage_upgrade(5), None);
    for (stage, slots) in [0, 16, 40, 64, 88, 112].into_iter().enumerate() {
        assert_eq!(rules.storage_capacity(stage.try_into()?), Some(slots));
    }
    assert_eq!(rules.storage_capacity(6), None);
    let source = String::from_utf8(pvf.read("etc/guild.etc")?)?;
    for key in ["[agit upgrade info]", "[guild storage upgrade info]"] {
        let invalid = source.replace(key, &format!("{key} 2"));
        assert!(GuildRules::parse(invalid.as_bytes()).is_err());
    }
    Ok(())
}
