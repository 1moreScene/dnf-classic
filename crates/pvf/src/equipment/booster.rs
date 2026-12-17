//! 8D8FF3..8D9155：独立保留每段抽取次数与按原序累加的权重。
use super::*;

#[derive(Debug, Serialize)]
pub struct BoosterInfo {
    pub groups: Vec<BoosterGroup>,
    pub need_material: Option<[u32; 2]>,
}

#[derive(Debug, Serialize)]
pub struct BoosterGroup {
    pub tag: String,
    pub draws: u32,
    pub total: u32,
    pub choices: Vec<BoosterChoice>,
}

#[derive(Debug, Serialize)]
pub struct BoosterChoice {
    pub item: u32,
    pub cumulative: u32,
    pub count: u32,
    pub avatar: Option<(u16, u8)>,
}

impl BoosterInfo {
    /// 缺闭合标记的脚本不展开。读取器保留原字段，不能从后续同名标签补出一组。
    pub(super) fn read(fields: &ItemFields) -> Result<Option<Self>> {
        let Some(info) = fields.field("[booster info]") else {
            return Ok(None);
        };
        if !info.closed
            || !info.values.is_empty()
            || fields
                .0
                .iter()
                .filter(|f| f.tag == "[booster info]")
                .count()
                != 1
        {
            return Ok(None);
        }
        let mut groups = Vec::new();
        for field in &info.children.0 {
            let avatar = match field.tag.as_str() {
                "[avatar]" | "[special avatar]" => true,
                "[stackable]" | "[cera]" | "[equipment]" | "[creature]" | "[etc]"
                | "[special creature]" | "[emblem]" => false,
                _ => return Ok(None),
            };
            if !field.closed || !field.children.0.is_empty() {
                return Ok(None);
            }
            let mut r = field.reader();
            let draws = number(&mut r)?;
            let mut choices = Vec::new();
            let mut total = 0u32;
            while r.more() {
                let item = number(&mut r)?;
                total = total
                    .checked_add(number(&mut r)?)
                    .context("booster weight overflow")?;
                // Citris60-Server ReadBoosterGroups 允许紧挨闭合标记的最后一行省略数量。
                let count = if r.more() || avatar {
                    number(&mut r)?
                } else {
                    1
                };
                let avatar = if avatar {
                    Some((r.integer()?.try_into()?, r.integer()?.try_into()?))
                } else {
                    None
                };
                choices.push(BoosterChoice {
                    item,
                    cumulative: total,
                    count,
                    avatar,
                });
            }
            groups.push(BoosterGroup {
                tag: field.tag.clone(),
                draws,
                total,
                choices,
            });
        }
        let need_material = if let Some(field) = fields.field("[need material]") {
            let mut r = field.reader();
            let pair = [number(&mut r)?, number(&mut r)?];
            ensure!(!r.more() && !field.closed, "invalid need material");
            Some(pair)
        } else {
            None
        };
        Ok(Some(Self {
            groups,
            need_material,
        }))
    }
}
impl BoosterGroup {
    /// 选择累计权重严格大于零基随机值的首行，跳过所有零权重行。
    pub fn choose(&self, roll: u32) -> Option<&BoosterChoice> {
        self.choices
            .get(self.choices.partition_point(|c| c.cumulative <= roll))
    }
}
