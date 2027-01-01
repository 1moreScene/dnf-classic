//! premiumlist.etc 的期限与效果分别索引，不能从商品名推断天数。
use super::*;

pub const PRIVATE_STORE: u8 = 8;
pub const AUCTION_COUPON: u8 = 29;
pub const MONARCH: u8 = 22;
pub const EXPERT: u8 = 27;
pub const LETHE: u8 = 33;
pub const LETHE_CONFIRM: u32 = 195;

// Citris60-Server PremiumRules.Bindings 的物品、期限、功能三元组。
const CONTRACTS: &[(u32, u8, u8)] = &[
    (137, 30, AUCTION_COUPON),
    (193, 30, AUCTION_COUPON),
    (30, 17, MONARCH),
    (31, 18, MONARCH),
    (32, 19, MONARCH),
    (33, 20, MONARCH),
    (34, 21, MONARCH),
    (35, 22, MONARCH),
    (741, 36, MONARCH),
    (43, 23, EXPERT),
    (44, 24, EXPERT),
    (45, 25, EXPERT),
    (46, 26, EXPERT),
    (47, 27, EXPERT),
    (742, 37, EXPERT),
    // 参考服缺此行。原服 explain_200 明示五天、越五级和返 SP，793 配对 32，期限 40 与 27 同名。
    (200, 40, EXPERT),
    (194, 31, LETHE),
    (196, 32, LETHE),
    (197, 34, LETHE),
    (198, 34, LETHE),
    (720, 35, LETHE),
    (743, 38, LETHE),
    (744, 39, LETHE),
];

#[derive(Debug, Default)]
pub struct PremiumRules {
    contracts: BTreeMap<u32, (u8, u32)>,
    equipment: BTreeMap<u8, u8>,
    experience: BTreeMap<u8, u16>,
    pub skill_allowance: u8,
}
impl PremiumRules {
    /// 8B6401、8B6C61、8B6D14 依次读取部位分组、越级学习和穿戴修正。
    pub(super) fn load(archive: &Archive) -> Result<Self> {
        let mut rules = Self::default();
        let mut groups = vec![Vec::new()];
        let mut terms = BTreeMap::new();
        let mut types = BTreeSet::new();
        let mut names = BTreeMap::new();
        let mut kind = 0u8;
        for row in crate::passive_object::declarations(&archive.read("etc/premiumlist.etc")?)? {
            match row.tag.as_str() {
                "[overequip list]" => {
                    let mut i = 0;
                    while i < row.values.len() {
                        let n = usize::try_from(row.integer(i)?)?;
                        ensure!(
                            (1..=32).contains(&n) && i + n < row.values.len(),
                            "bad equipment group"
                        );
                        groups.push(
                            row.values[i + 1..=i + n]
                                .iter()
                                .map(|s| super::slot(s))
                                .collect::<Result<_>>()?,
                        );
                        i += n + 1;
                    }
                }
                "[type]" => {
                    kind = row.integer(0)?.try_into()?;
                    ensure!(
                        (1..45).contains(&kind) && types.insert(kind),
                        "invalid premium type"
                    );
                }
                "[name]" => {
                    names.insert(kind, row.first()?.to_owned());
                }
                "[term]" => {
                    terms.insert(kind, u32::try_from(row.integer(0)?)?);
                }
                "[exp]" => {
                    let percent = u16::try_from(row.integer(0)?)?;
                    ensure!(kind != 0 && percent <= 3650, "invalid premium experience");
                    rules.experience.insert(kind, percent);
                }
                "[over skill]" if kind == EXPERT => {
                    rules.skill_allowance = row.integer(0)?.try_into()?
                }
                "[over equipinfo]" if kind == MONARCH => {
                    let n = usize::try_from(row.integer(0)?)?;
                    ensure!(
                        n <= 32 && row.values.len() == 1 + 2 * n,
                        "invalid over equipinfo"
                    );
                    for i in 0..n {
                        let index = usize::try_from(row.integer(i * 2 + 1)?)?;
                        ensure!(index > 0, "invalid premium group");
                        for &part in groups.get(index).context("missing premium group")? {
                            rules
                                .equipment
                                .insert(part, row.integer(i * 2 + 2)?.try_into()?);
                        }
                    }
                }
                _ => {}
            }
        }
        ensure!(
            names.contains_key(&EXPERT)
                && names.get(&EXPERT) == names.get(&40)
                && terms.get(&40) == Some(&5),
            "invalid expert term"
        );
        for &(item, term, effect) in CONTRACTS {
            ensure!(types.contains(&effect), "missing contract effect");
            let days = *terms.get(&term).context("missing contract term")?;
            ensure!((1..=3650).contains(&days), "invalid contract duration");
            rules.contracts.insert(item, (effect, days * 86400));
        }
        Ok(rules)
    }
    /// ReadPremiumDefinitions 将通关经验百分比绑定到当前 [type]，不能借用其他服务的数值。
    pub fn experience_percent(&self, kind: u8) -> Option<u16> {
        self.experience.get(&kind).copied()
    }
    /// 返回生效权益编号与单件秒数。
    pub fn contract(&self, item: u32) -> Option<(u8, u32)> {
        self.contracts.get(&item).copied()
    }
    /// 4841F0 仅改变穿戴等级判定，保留原角色等级参与属性计算。
    pub fn equip_level(&self, part: u8, level: u8, active: bool) -> u8 {
        if active {
            level.saturating_add(*self.equipment.get(&part).unwrap_or(&0))
        } else {
            level
        }
    }
}
