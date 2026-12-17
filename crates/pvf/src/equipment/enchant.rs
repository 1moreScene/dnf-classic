//! 怪物卡片、附魔配方及附魔师的 EXJ。材料编号、配方编号和实例上的卡片编号各自独立。
use super::*;

#[derive(Debug)]
pub struct MonsterCard {
    pub image: String,
    pub int_data: [i32; 2],
    pub foil: bool,
    pub unlimited_challenge: bool,
    pub slots: Vec<u8>,
    pub ability: Ability,
}

#[derive(Debug)]
pub struct EnchantRecipe {
    pub materials: Vec<(u32, u32)>,
    pub skills: Vec<(u32, u32)>,
    pub mode: Option<i32>,
}

#[derive(Debug, Default)]
pub struct Enchanter {
    pub cards: BTreeMap<u32, MonsterCard>,
    pub recipes: BTreeMap<u32, EnchantRecipe>,
    pub items: BTreeMap<u32, [u32; 3]>,
    pub experience: Vec<(u32, u32, TextValue)>,
    pub rates: Vec<[i32; 4]>,
    pub skills: Vec<(u32, u32)>,
    pub quests: Vec<u32>,
    pub giveup_cost: Vec<u32>,
}

/// 8D9ADF 的子段复用 8D3360，禁止遗漏未知标签或让 then 属性落到常驻表。
pub(super) fn ability(fields: &ItemFields) -> Result<Ability> {
    for (i, f) in fields.0.iter().enumerate() {
        ensure!(
            Ability::direct_tag(&f.tag)
                || f.tag == "[item aura]"
                || f.tag == "[if]"
                || (f.tag == "[then]" && i > 0 && fields.0[i - 1].tag == "[if]"),
            "unknown enchant field {}",
            f.tag
        );
    }
    let a = Ability::from_fields(fields)?;
    for c in &a.conditions {
        ensure!(
            !c.tests
                .iter()
                .any(|t| matches!(t, EquipmentTest::Unknown(_)))
                && !c
                    .effects
                    .iter()
                    .any(|t| matches!(t, EquipmentEffect::Unknown(_))),
            "unknown enchant condition"
        );
    }
    Ok(a)
}

/// 8D2A10 的材料、产物、技能均以一项数量和等长二元组排列。
fn pairs(r: &mut Reader) -> Result<Vec<(u32, u32)>> {
    let n = usize::try_from(r.integer()?)?;
    ensure!(n <= (r.values.len() - r.at) / 2, "truncated recipe");
    (0..n)
        .map(|_| {
            let pair = (number(r)?, number(r)?);
            ensure!(pair.0 > 0 && pair.1 > 0, "invalid recipe entry");
            Ok(pair)
        })
        .collect()
}

impl Enchanter {
    /// 58AD30、58AE38 跳过图像与标志。反引号内的 [enchant] 是配方类别。
    pub(super) fn register(&mut self, id: u32, fields: &ItemFields) -> Result<()> {
        if let Some(f) = fields.field("[enchant]") {
            ensure!(
                fields.value("[stackable type]") == "[material expert job]"
                    && fields.number("[sub type]") == Some(1)
                    && f.closed
                    && f.values.is_empty()
                    && fields.0.iter().filter(|v| v.tag == "[enchant]").count() == 1,
                "invalid card"
            );
            let mut slots = vec![];
            let mut strings = fields
                .field("[string data]")
                .context("missing card image")?
                .reader();
            let image = strings.string()?;
            let mut numbers = fields
                .field("[int data]")
                .context("missing card data")?
                .reader();
            let int_data = numbers.integers()?;
            ensure!(!image.is_empty() && !numbers.more(), "invalid card data");
            let (mut foil, mut unlimited_challenge) = (false, false);
            while strings.more() {
                let name = strings.string()?;
                match name.as_str() {
                    "[foil]" => {
                        foil = true;
                        continue;
                    }
                    "[unlimited challenge]" => {
                        unlimited_challenge = true;
                        continue;
                    }
                    _ => {}
                }
                let s = slot(&name)?;
                ensure!((9..19).contains(&s) && !slots.contains(&s), "bad card slot");
                slots.push(s);
            }
            ensure!(!slots.is_empty(), "card without slot");
            self.cards.insert(
                id,
                MonsterCard {
                    image,
                    int_data,
                    foil,
                    unlimited_challenge,
                    slots,
                    ability: ability(&f.children)?,
                },
            );
        } else if fields.value("[stackable type]") == "[recipe]"
            && fields.value("[string data]") == "[enchant]"
        {
            let mut r = fields
                .field("[int data]")
                .context("missing recipe")?
                .reader();
            let materials = pairs(&mut r)?;
            ensure!(
                !materials.is_empty() && pairs(&mut r)?.is_empty(),
                "invalid enchant recipe"
            );
            let skills = pairs(&mut r)?;
            let mode = r.more().then(|| r.integer()).transpose()?;
            ensure!(
                !r.more() && matches!(mode, None | Some(1 | 2)),
                "invalid recipe tail"
            );
            self.recipes.insert(
                id,
                EnchantRecipe {
                    materials,
                    skills,
                    mode,
                },
            );
        }
        Ok(())
    }

    /// 56EF50(1) 经职业注册表读取附魔师。保留制作类行，只有附魔型配方可执行附魔。
    pub(super) fn load_job(&mut self, archive: &Archive) -> Result<()> {
        let path = numbered_paths(&archive.read("character/expertjob.lst")?)?
            .remove(&1)
            .context("missing enchanter")?;
        let mut r = Reader::new(&archive.read(&format!("character/{path}"))?)?;
        let mut seen = BTreeSet::new();
        while r.more() {
            let tag = r.tag()?;
            ensure!(seen.insert(tag.clone()), "duplicate EXJ field");
            match tag.as_str() {
                "[clear quests]" => self.quests = list(&mut r, number)?,
                "[giveup cost]" => self.giveup_cost = list(&mut r, number)?,
                "[expertness exp]" => {
                    self.experience = list(&mut r, |r| Ok((number(r)?, number(r)?, r.text()?)))?
                }
                "[compound rate]" => self.rates = list(&mut r, |r| r.integers())?,
                "[skill]" => self.skills = list(&mut r, |r| Ok((number(r)?, number(r)?)))?,
                "[items]" => {
                    for (index, recipe, item, level) in list(&mut r, |r| {
                        Ok((number(r)?, number(r)?, number(r)?, number(r)?))
                    })? {
                        ensure!(
                            self.items.insert(recipe, [index, item, level]).is_none(),
                            "duplicate EXJ recipe"
                        );
                    }
                }
                _ => bail!("unknown enchanter field {tag}"),
            }
            expect(&mut r, &format!("[/{}", &tag[1..]))?;
        }
        ensure!(
            !self.experience.is_empty()
                && !self.rates.is_empty()
                && !self.skills.is_empty()
                && self.experience.windows(2).all(|p| p[0].0 < p[1].0)
                && self.rates.windows(2).all(|p| p[0][0] < p[1][0])
                && self.rates.iter().all(|v| (0..=100).contains(&v[1])),
            "invalid enchanter table"
        );
        for (&id, recipe) in &self.recipes {
            let mut cards = recipe
                .materials
                .iter()
                .filter(|p| self.cards.contains_key(&p.0));
            let card = cards.next().context("missing card material")?.0;
            ensure!(cards.next().is_none(), "ambiguous card");
            if let Some(row) = self.items.get(&id) {
                ensure!(row[1] == card, "EXJ card mismatch {id}");
            }
        }
        Ok(())
    }

    /// 46B77B、46BA5B 按实例编号取附魔能力。零为无附魔，非零必须是该部位的卡片。
    pub fn resolve(&self, slot: u8, id: u32) -> Result<Option<&Ability>> {
        if id == 0 {
            return Ok(None);
        }
        let card = self.cards.get(&id).context("unregistered enchant card")?;
        ensure!(
            card.slots.contains(&slot),
            "incompatible enchant card {id} for slot {slot}"
        );
        Ok(Some(&card.ability))
    }

    /// 56F3B0 在末档以上仍返回表长。
    pub fn rank(&self, exp: u32) -> usize {
        (self.experience.partition_point(|v| v.0 < exp) + 1).min(self.experience.len())
    }

    /// 48A65F..48A66E 在学习前检查对应副职业和熟练度。
    pub fn can_learn(&self, recipe: u32, exp: u32) -> bool {
        self.recipes.contains_key(&recipe)
            && self
                .items
                .get(&recipe)
                .is_some_and(|row| row[2] as usize <= self.rank(exp) + 2)
    }

    /// 56F3B0 使用包含上界的经验档，A36900、A394B0 按配方等级减熟练等级取首个足够大的键。
    pub fn rate(&self, recipe: u32, exp: u32) -> Result<&[i32; 4]> {
        ensure!(self.recipes.contains_key(&recipe), "not an enchant recipe");
        let level = self.items.get(&recipe).context("recipe outside EXJ")?[2];
        let rank = self.rank(exp);
        let delta = i32::try_from(level)? - i32::try_from(rank)?;
        self.rates
            .iter()
            .find(|v| delta <= v[0])
            .or_else(|| self.rates.last())
            .context("empty compound rate")
    }
}
