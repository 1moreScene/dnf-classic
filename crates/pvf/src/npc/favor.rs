//! 8FA2EA 的公共好感度表与 8FB323 的各 NPC 礼物、心情和回礼声明。
use super::*;
use std::collections::BTreeMap;

pub struct NpcFavorCatalog {
    pub settings: FavorSettings,
    pub rules: BTreeMap<u16, FavorRule>,
}
pub struct FavorSettings {
    pub ids: Vec<u16>,
    pub thresholds: [u16; 4],
    pub quest: u32,
    pub begin: u8,
    pub maximum: u32,
}
pub struct FavorRule {
    pub default: u16,
    pub daily: u32,
    pub cycle: Vec<(u8, i64)>,
    pub keys: BTreeMap<u32, u32>,
    rates: [i32; 3],
    preferences: Vec<Preference>,
    pub rewards: BTreeMap<(u8, u8, u8), Vec<[u32; 3]>>,
}
struct Preference {
    level: u8,
    item: Option<u32>,
    group: String,
    minimum: u32,
    delta: i32,
}

/// 与频道的心情值及变化值保持相同的顺序。
fn ordinal(names: [&str; 3], value: &str) -> Result<u8> {
    names
        .iter()
        .position(|s| *s == value)
        .map(|i| i as u8)
        .context("unknown favor key")
}
/// 把脚本心情映射到收发值。
fn mood(value: &str) -> Result<u8> {
    ordinal(["bad", "normal", "good"], value)
}

impl FavorSettings {
    /// 对话窗只需要公共等级和名单，无须反复解析全部 NPC。
    pub fn load(a: &Archive) -> Result<Self> {
        let f = ItemFields::parse(&a.read("npc/common.dat")?)?;
        let mut thresholds = [0; 4];
        for row in f.args("[npc favor exp]").chunks(2) {
            ensure!(row.len() == 2, "missing favor threshold");
            let i: usize = row[0].parse()?;
            ensure!((1..=thresholds.len()).contains(&i), "invalid favor level");
            thresholds[i - 1] = row[1].parse()?;
        }
        ensure!(
            thresholds[0] > 0 && thresholds.windows(2).all(|w| w[0] < w[1]),
            "unordered favor"
        );
        Ok(Self {
            thresholds,
            ids: f
                .args("[favorable npc list]")
                .iter()
                .map(|v| v.parse())
                .collect::<Result<_, _>>()?,
            quest: f.value("[favor system begin quest]").parse()?,
            begin: f.value("[favor system begin level]").parse()?,
            maximum: f.value("[max favor level npc]").parse()?,
        })
    }
    /// 恰好达到上界时仍在当前级别。
    pub fn level(&self, value: u16) -> u8 {
        1 + self.thresholds[..3].partition_point(|v| *v < value) as u8
    }
}
impl NpcFavorCatalog {
    /// 只加载公共表列出的 NPC，避免把活动副本的同名实例重复登记。
    pub fn load(a: &Archive) -> Result<Self> {
        let settings = FavorSettings::load(a)?;
        let mut rules = BTreeMap::new();
        for &id in &settings.ids {
            let n = Npc::load(a, id.into())?;
            let rule = FavorRule::parse(&n.fields).with_context(|| n.path)?;
            ensure!(rules.insert(id, rule).is_none(), "duplicate favorable NPC");
        }
        Ok(Self { settings, rules })
    }
}
impl FavorRule {
    /// 在对应的父级段下按顺序读取，保留零物品回礼权重。
    fn parse(fields: &ItemFields) -> Result<Self> {
        let f = &fields
            .field("[favorable relationship]")
            .context("missing favor rule")?
            .children;
        let m = &f.field("[mood]").context("missing mood")?.children;
        let g = &f.field("[gift item]").context("missing gift")?.children;
        let mut cycle = vec![];
        for pair in m.args("[change]").chunks_exact(2) {
            let duration = pair[1].parse()?;
            ensure!(duration > 0, "empty mood interval");
            cycle.push((mood(&pair[0])?, duration));
        }
        ensure!(!cycle.is_empty(), "missing mood cycle");
        let mut keys = BTreeMap::new();
        for pair in m.args("[key item]").chunks_exact(2) {
            keys.insert(pair[0].parse()?, pair[1].parse()?);
        }
        let mut rates: [i32; 3] = numbers(g.args("[favor rate per mood]"))?
            .try_into()
            .ok()
            .context("missing rates")?;
        rates.reverse();
        let mut preferences = vec![];
        for field in &g.0 {
            if field.tag == "[favor rate per mood]" {
                continue;
            }
            let negative = field.tag.starts_with("[unprefer");
            let group = field.tag.ends_with(" group]");
            let stride = if negative { 3 } else { 4 };
            for row in field.values.chunks_exact(stride) {
                let delta: i32 = row[stride - 1].parse()?;
                preferences.push(Preference {
                    level: row[0].parse()?,
                    item: if group { None } else { Some(row[1].parse()?) },
                    group: row[1].clone(),
                    minimum: if negative { 0 } else { row[2].parse()? },
                    delta: if negative { -delta } else { delta },
                });
            }
        }
        let mut rewards = BTreeMap::new();
        for info in &f
            .field("[reward item]")
            .context("missing reward")?
            .children
            .0
        {
            let level = info.children.value("[favor level]").parse()?;
            for field in info.children.0.iter().filter(|x| x.tag == "[mood]") {
                let state = mood(field.values.first().context("missing mood")?)?;
                for favor in &field.children.0 {
                    let change = ordinal(["keep", "up", "down"], &favor.values[0])?;
                    let rows = rewards
                        .entry((level, state, change))
                        .or_insert_with(Vec::new);
                    for r in favor.values[1..].chunks_exact(3) {
                        rows.push([r[0].parse()?, r[1].parse()?, r[2].parse()?]);
                    }
                }
            }
        }
        Ok(Self {
            default: f.value("[default favor]").parse()?,
            daily: f.value("[max gift per day]").parse()?,
            cycle,
            keys,
            rates,
            preferences,
            rewards,
        })
    }
    /// 同时匹配物品及组名时取满足起送量的最大增量，否则取最小惩罚。只有正值受心情影响。
    pub fn delta(&self, level: u8, state: u8, item: u32, group: &str, count: u32) -> (i32, bool) {
        let (mut positive, mut negative, mut insufficient) = (0, 0, false);
        for p in &self.preferences {
            if p.level != level || !p.item.map_or(p.group == group, |id| id == item) {
                continue;
            }
            if p.delta > 0 {
                if count < p.minimum {
                    insufficient = true;
                } else {
                    positive = positive.max(p.delta);
                }
            } else if negative == 0 || p.delta > negative {
                negative = p.delta;
            }
        }
        (
            if positive > 0 {
                positive * self.rates[state as usize] / 100
            } else {
                negative
            },
            insufficient,
        )
    }
}
/// 用登记表逐条解析各自的心情、分级和物品偏好。
#[test]
fn npc_favor_rules() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let c = NpcFavorCatalog::load(&a)?;
    assert_eq!(c.rules.len(), 38);
    assert_eq!((c.settings.level(3000), c.settings.level(3001)), (3, 4));
    let r = &c.rules[&1];
    assert_eq!(r.delta(2, 2, 0, "food", 5), (36, false));
    assert_eq!(r.delta(2, 0, 0, "food", 4), (0, true));
    assert_eq!(r.delta(2, 2, 0, "cloth stuff", 5), (-50, false));
    Ok(())
}
