//! ItemCompoundRules 的普通生产配方。副职业、附魔配方使用各自格式。
use crate::{
    Archive,
    appearance::numbered_paths,
    equipment::ItemFields,
    npc::{ItemShop, Npc},
};
use anyhow::{Context, Result, ensure};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompoundRecipe {
    pub gold: u32,
    pub materials: Vec<(u32, u32)>,
    pub products: Vec<(u32, u32)>,
    pub skills: Vec<(u32, u32)>,
}
impl CompoundRecipe {
    /// [int data] 为材料、产物、技能三个带长度的二元组表，零号材料为金币。
    pub fn parse(fields: &ItemFields) -> Result<Self> {
        Self::read(fields, false)
    }

    /// 8D2BA4 的副职业尾标志只在 EXJ 登记的配方路径读取。
    pub fn expert(fields: &ItemFields) -> Result<Self> {
        Self::read(fields, true)
    }

    /// 两种生产共享三个长度前缀表，不能把附魔材料解释为普通产物。
    fn read(fields: &ItemFields, expert: bool) -> Result<Self> {
        ensure!(
            matches!(
                fields.value("[stackable type]"),
                "[recipe]" | "[etc]" | "[waste]"
            ),
            "not compound"
        );
        let field = fields.field("[int data]").context("missing recipe")?;
        ensure!(field.closed, "unclosed recipe");
        let mut values = field.values.iter();
        let mut next =
            || -> Result<u32> { Ok(values.next().context("truncated recipe")?.parse()?) };
        let mut gold = 0u32;
        let mut lists = [vec![], vec![], vec![]];
        for (i, list) in lists.iter_mut().enumerate() {
            let n = next()?;
            ensure!(n <= 100, "invalid recipe count");
            for _ in 0..n {
                let (key, count) = (next()?, next()?);
                ensure!(count != 0, "zero amount");
                if key == 0 {
                    ensure!(i == 0, "invalid gold");
                    gold = gold.checked_add(count).context("gold overflow")?;
                } else {
                    list.push((key, count));
                }
            }
        }
        let [materials, products, skills] = lists;
        ensure!(
            (values.len() == 0 || values.len() == 1 && match values.next().unwrap().as_str() {
                "0" => true,
                "1" | "2" => expert,
                _ => false,
            })
                && !products.is_empty()
                && (gold > 0 || !materials.is_empty()),
            "invalid ordinary recipe"
        );
        Ok(Self {
            gold,
            materials,
            products,
            skills,
        })
    }
    /// NPC 生产必须同时在 [product item] 和对应 SHP 中出现，不让普通商店图纸绕过消耗。
    pub fn npc_recipes(pvf: &Archive) -> Result<std::collections::BTreeSet<u32>> {
        let mut recipes = std::collections::BTreeSet::new();
        for path in numbered_paths(&pvf.read("npc/npc.lst")?)?.values() {
            let path = format!("npc/{path}");
            let Ok(raw) = pvf.read(&path) else { continue };
            if let Some(shop) = Npc::parse(&path, &raw)?.role("[product item]") {
                recipes.extend(
                    ItemShop::load(pvf, shop.try_into()?)?
                        .items
                        .into_iter()
                        .filter_map(|v| u32::try_from(v).ok()),
                );
            }
        }
        Ok(recipes)
    }
}
