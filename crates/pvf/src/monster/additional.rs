//! 908771 先走怪物声明，再在 908782 交给 9001B0。保留可重复区段及额外的源参数。
use super::{Declaration, MonsterDocument};
use crate::script::{float_value, integer_value};
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug, Default, Clone, Copy)]
pub struct Durability {
    pub count: i32,
    pub damage: i32,
}
impl Durability {
    /// 7AD8BF 两项非零时只在创建阶段写当前 HP，+244 仍读取能力上限。
    pub fn initial(self, maximum: i32) -> i32 {
        if self.count != 0 && self.damage != 0 {
            self.count.wrapping_mul(self.damage)
        } else {
            maximum
        }
    }
    /// 7AB631 在 5074E0 算完伤害后取代返回值。
    pub fn hit(self, damage: i32) -> i32 {
        if self.damage != 0 {
            self.damage
        } else {
            damage
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Facing {
    pub fix_move_direction: bool,
    pub by_target: bool,
    pub movement: i32,
}
impl Facing {
    /// 5017A0 的普通怪物有目标时直接比较横坐标。+2D4C 开启才按 +E8 移动方向。
    pub fn base_standing(self, current: bool, x: i32, target: i32, velocity: f32) -> bool {
        if !self.fix_move_direction {
            x < target
        } else if velocity.abs() > 5. {
            velocity > 0.
        } else {
            current
        }
    }

    /// 7AB78D、7AB7DD 站立时检查转向开关和移动方向，方向 4 保留当前值。
    pub fn standing(self, current: bool, x: i32, target: i32, velocity: f32) -> bool {
        // 4A69C0、D23814、D23818 只在水平速度越过正负 5 时给出方向。
        if !self.by_target || velocity.abs() <= 5. {
            return current;
        }
        match self.movement {
            0 | 2 => x < target,
            _ => velocity > 0.,
        }
    }
}

#[derive(Debug)]
pub struct TargetingBonus<'a> {
    pub weights: [i32; 22],
    pub states: &'a [String],
    pub statuses: &'a [String],
    pub trailing: &'a [String],
}

#[derive(Debug)]
pub struct SuperArmor<'a> {
    pub condition: &'a str,
    pub arguments: Vec<i32>,
    pub extra: &'a [String],
    pub kind: &'a str,
    pub parameters: [i32; 4],
}
#[derive(Debug)]
pub enum Argument<'a> {
    Value(i32),
    Rate(f32),
    Name(&'a str),
    Pair([i32; 2]),
    Triple([i32; 3]),
}
#[derive(Debug)]
pub enum Field<'a> {
    Number(i32),
    Pair([i32; 2]),
    Range([i32; 4]),
    Rates([f32; 2]),
    Names(&'a [String]),
    Numbers(Vec<i32>),
    Entry(&'a [String], [i32; 2]),
    Pairs(Vec<[i32; 2]>),
    Speech(Vec<(&'a str, &'a str, i32)>),
    Ready(i32, Vec<(&'a str, i32)>),
    Special {
        count: Option<i32>,
        fields: Vec<(&'a str, Argument<'a>)>,
    },
    Super(Vec<SuperArmor<'a>>),
    Targeting(TargetingBonus<'a>),
    /// 只在原档或样例中出现，尚无该版本根标签读取证据。
    Source(&'a [String]),
    End,
}

/// 903A18 在第 21、22 个权重后分别读取状态名、异常状态名，903B3C 结束循环，余下源参数单独保留。
pub(super) fn targeting(row: &Declaration) -> Result<TargetingBonus<'_>> {
    let mut i = 0;
    let mut weights = [0; 22];
    let mut groups = [&row.values[..0]; 2];
    for (n, x) in weights.iter_mut().enumerate() {
        *x = row.integer(i)?;
        i += 1;
        if n >= 20 {
            let start = i;
            while row.values.get(i).is_some_and(|v| v.starts_with('[')) {
                i += 1;
            }
            groups[n - 20] = &row.values[start..i];
            // 903B14 → 89ACE0 已读走状态名之后的数值终止项。部分 MOB 没有该列。
            if n == 20 && row.values.get(i).is_some_and(|v| v == "0")
                && row.values.get(i+1).is_some_and(|v| integer_value(v).is_ok())
                && row.values.get(i+2).is_some_and(|v| v.starts_with('[')) {
                i += 1;
            }
        }
    }
    Ok(TargetingBonus {
        weights,
        states: groups[0],
        statuses: groups[1],
        trailing: &row.values[i..],
    })
}

/// 906049…9069F2 的子键与根标签分开处理。函数 1 的抓取动作多带两个有符号参数。
fn special(row: &Declaration) -> Result<Field<'_>> {
    let count = (row.tag == "[counter attack]")
        .then(|| row.integer(0))
        .transpose()?;
    let mut i = usize::from(count.is_some());
    let mut fields = vec![];
    while let Some(name) = row.values.get(i) {
        i += 1;
        let text = || {
            row.values
                .get(i)
                .map(String::as_str)
                .context("missing special attack argument")
        };
        let (arg, n) = match name.as_str() {
            "[damage type]" => (Argument::Name(text()?), 1),
            "[ememy distance rate]" => (Argument::Rate(float_value(text()?)?), 1),
            "[offset]" => (Argument::Pair([row.integer(i)?, row.integer(i + 1)?]), 2),
            "[function index]" if row.tag == "[hold attack]" && row.integer(i)? == 1 => (
                Argument::Triple([1, row.integer(i + 1)?, row.integer(i + 2)?]),
                3,
            ),
            "[shakeable]" => (
                Argument::Triple([row.integer(i)?, row.integer(i + 1)?, row.integer(i + 2)?]),
                3,
            ),
            "[function index]"
            | "[attack index]"
            | "[probability]"
            | "[need hp]"
            | "[start frame index]"
            | "[end frame index]"
            | "[jump type]"
            | "[jump height]"
            | "[jump speed]"
            | "[jump direction]"
            | "[on collision custom animation index]"
            | "[limited x cood]"
            | "[limited y cood]"
            | "[first speed]"
            | "[last speed]"
            | "[dash time]"
            | "[dash ready time]"
            | "[animation first index]"
            | "[animation index]"
            | "[min hold]"
            | "[max hold]"
            | "[warp style]"
            | "[target offset]"
            | "[after attack]"
            | "[after appear time]"
            | "[cool time]" => (Argument::Value(row.integer(i)?), 1),
            _ => bail!("unknown {} option {name}", row.tag),
        };
        fields.push((name.as_str(), arg));
        i += n;
    }
    Ok(Field::Special { count, fields })
}

/// 9069F2 与 906B86 各用不同条件头，后半段同为模式和四个整数。
fn armor(row: &Declaration) -> Result<Field<'_>> {
    let attack = row.tag == "[atk super on scr]";
    let mut entries = vec![];
    let mut i = 0;
    while let Some(first) = row.values.get(i) {
        let (condition, start, count) = if attack {
            ("[attack index]", i, 1)
        } else {
            (
                first.as_str(),
                i + 1,
                match first.as_str() {
                    "[always]" => 2,
                    "[on hp]" | "[on time]" | "[counter]" => 3,
                    _ => bail!("unknown event {first}"),
                },
            )
        };
        let end = start + count;
        let arguments = (start..end)
            .map(|j| row.integer(j))
            .collect::<Result<_>>()?;
        let j = if attack {
            end
        } else {
            row.values
                .len()
                .checked_sub(5)
                .context("short super armor")?
        };
        ensure!(j >= end, "short super armor condition");
        let kind = row.values.get(j).context("missing armor kind")?.as_str();
        ensure!(
            matches!(kind, "[breakable]" | "[half]" | "[unbreakable]"),
            "invalid armor kind {kind}"
        );
        let parameters = [
            row.integer(j + 1)?,
            row.integer(j + 2)?,
            row.integer(j + 3)?,
            row.integer(j + 4)?,
        ];
        entries.push(SuperArmor {
            condition,
            arguments,
            kind,
            parameters,
            extra: &row.values[end..j],
        });
        i = j + 5;
    }
    Ok(Field::Super(entries))
}

impl MonsterDocument {
    /// 905182 分别写入启用位和吊灯受击次数。未启用的声明不发起场景查询。
    pub fn chandelier_hits(&self) -> Result<Option<i32>> {
        let Some(row) = self.last("[is on the object]") else { return Ok(None) };
        let [enabled, count] = row.numbers()?;
        Ok((enabled != 0).then_some(count))
    }

    /// 904696 依次写开关和 STUCK 点数。保留开启但数值为零的声明。
    pub fn attack_super_armor(&self) -> Result<Option<i32>> {
        let Some(row) = self.last("[superarmor on attack]") else {
            return Ok(None);
        };
        let Some(Field::Pair([enabled, points])) = field(row)? else {
            bail!("invalid attack armor");
        };
        Ok((enabled != 0).then_some(points))
    }

    /// 512CA0 两个字段只复制非零值。
    pub fn durability(&self) -> Result<Durability> {
        let mut value = Durability::default();
        for row in &self.0 {
            let dst = match row.tag.as_str() {
                "[destroy count]" => &mut value.count,
                "[destroy count damage]" => &mut value.damage,
                _ => continue,
            };
            let n = row.integer(0)?;
            if n != 0 {
                *dst = n;
            }
        }
        Ok(value)
    }
    /// 5110D4、51118F 先赋初值，5118D7、511AF3 复制模板值。
    pub fn facing(&self) -> Result<Facing> {
        let number = |tag| self.last(tag).map(|d| d.integer(0)).transpose();
        // 5593A2 初值为零。905B7E 读到零时不重写此前已设置的标志。
        let mut fix_move_direction = false;
        for row in self.0.iter().filter(|r| r.tag == "[fix move direction]") {
            fix_move_direction |= row.integer(0)? != 0;
        }
        Ok(Facing {
            fix_move_direction,
            by_target: number("[change direction by target]")?.unwrap_or(1) != 0,
            movement: number("[is direction to move]")?.unwrap_or(0),
        })
    }
    /// 55A8D0、906F93 分别初始化和装入有目标、无目标两项 HP 恢复系数。
    pub fn hp_regen_rate(&self) -> Result<[f32; 2]> {
        if let Some(row) = self.last("[hp regen rate]")
            && let Some(Field::Rates(v)) = field(row)?
        {
            return Ok(v);
        }
        Ok([0.; 2])
    }
    /// 逐行按源顺序展开扩展声明。独立的属性表、动作、投掷与掉落由各自读取器处理。
    pub fn additional(&self) -> impl Iterator<Item = Result<(&Declaration, Field<'_>)>> {
        self.0.iter().filter_map(|r| match field(r) {
            Ok(Some(f)) => Some(Ok((r, f))),
            Ok(None) => None,
            Err(e) => Some(Err(e.context(format!("{} line {}", r.tag, r.line)))),
        })
    }
}

/// 仅对当前版本已定位的声明赋予数值语义，不把旧样例的同名字段套入能力表。
fn field(row: &Declaration) -> Result<Option<Field<'_>>> {
    let v = &row.values;
    let size = |n| {
        ensure!(v.len() == n, "expected {n} values, got {}", v.len());
        Ok::<_, anyhow::Error>(())
    };
    let f = match row.tag.as_str() {
        "[floating height]"
        | "[targeting time term]"
        | "[targeting on attack]"
        | "[targeting on damage]"
        | "[targeting high level]"
        | "[targeting low level]"
        | "[targeting high HP]"
        | "[targeting low HP]"
        | "[targeting nearest]"
        | "[targeting attacker]"
        | "[targeting from direction]"
        | "[targeting low physical attack]"
        | "[targeting low physical defense]"
        | "[targeting low magical attack]"
        | "[targeting low magical defense]"
        | "[targeting downed]"
        | "[keep distance]"
        | "[out of targetting]"
        | "[spawn prob]"
        | "[is grabable]"
        | "[keep distance with target]"
        | "[no change target]"
        | "[set damage check]"
        | "[fix move direction]"
        | "[change direction by target]"
        | "[is direction to move]"
        | "[flying mark]"
        | "[overhead gauge type]"
        | "[destroy count]"
        | "[destroy count damage]" => {
            size(1)?;
            Field::Number(row.integer(0)?)
        }
        "[superarmor on attack]" if v.len() == 1 => Field::Pair([row.integer(0)?, 0]),
        "[HP regen speed]"
        | "[cast speed]"
        | "[jump power]"
        | "[superarmor on attack]"
        | "[diving sight]"
        | "[is on the object]"
        | "[drop item offset]"
        | "[rigidity]"
        | "[fire attack]"
        | "[water attack]"
        | "[dark attack]"
        | "[light attack]" => {
            size(2)?;
            Field::Pair(row.numbers()?)
        }
        "[keep range distance with target]" => {
            size(4)?;
            Field::Range(row.numbers()?)
        }
        "[hp regen rate]" => {
            size(2)?;
            Field::Rates([float_value(&v[0])?, float_value(&v[1])?])
        }
        "[proc action]"
        | "[monster title]"
        | "[ambient sound]"
        | "[attack sound]"
        | "[appear sound]"
        | "[damage sound]"
        | "[die sound]"
        | "[overturn motion]"
        | "[jump motion]"
        | "[jumpattack motion]"
        | "[overturn action]"
        | "[basic action]"
        | "[last action]"
        | "[jumpattack info]" => {
            size(1)?;
            Field::Names(v)
        }
        "[etc action]" | "[etc motion]" | "[etc attack info]" => Field::Names(v),
        "[come in action]" | "[come in action ex]" => {
            let n = if row.tag == "[come in action]" { 1 } else { 2 };
            size(n + 2)?;
            Field::Entry(&v[..n], [row.integer(n)?, row.integer(n + 1)?])
        }
        "[int data]" => Field::Numbers(v.iter().map(|x| integer_value(x)).collect::<Result<_>>()?),
        "[reflection object]" => {
            let (rows, tail) = v.as_chunks::<2>();
            ensure!(tail.is_empty(), "short reflection pair");
            Field::Pairs(
                rows.iter()
                    .map(|[a, b]| Ok([integer_value(a)?, integer_value(b)?]))
                    .collect::<Result<_>>()?,
            )
        }
        "[speech on situation]" => {
            let (rows, tail) = v.as_chunks::<3>();
            ensure!(tail.is_empty(), "short speech row");
            Field::Speech(
                rows.iter()
                    .map(|[a, b, c]| Ok((a.as_str(), b.as_str(), integer_value(c)?)))
                    .collect::<Result<_>>()?,
            )
        }
        "[ready action]" => {
            ensure!(
                v.len() >= 4
                    && v[0] == "[motion index]"
                    && v[2] == "[effect ani file & layer index]",
                "invalid ready action"
            );
            let (pairs, tail) = v[4..].as_chunks::<2>();
            ensure!(
                tail.is_empty() && usize::try_from(row.integer(3)?)? == pairs.len(),
                "invalid layer count"
            );
            Field::Ready(
                row.integer(1)?,
                pairs
                    .iter()
                    .map(|[a, b]| Ok((a.as_str(), integer_value(b)?)))
                    .collect::<Result<_>>()?,
            )
        }
        "[counter attack]" | "[jump attack]" | "[dash attack]" | "[hold attack]"
        | "[warp attack]" => special(row)?,
        "[event super on scr]" | "[atk super on scr]" => armor(row)?,
        "[targeting bonus]" => Field::Targeting(targeting(row)?),
        "[hero]"
        | "[add gravity in aerial]"
        | "[level of difficulty]"
        | "[ex]"
        | "[pattern]"
        | "[pattern cooltime]"
        | "[come in motion]"
        | "[moveback action]"
        | "[catch item]"
        | "[HP MAX]"
        | "[MP MAX]"
        | "[layer]"
        | "[physical attack]"
        | "[physical defense]"
        | "[magical attack]"
        | "[magical defense]"
        | "[equipment physical attack]"
        | "[equipment physical defense]"
        | "[equipment magical defense]"
        | "[deelement resistance]"
        | "[deadlystrike resistance]"
        | "[jump speed]"
        | "[/herog]"
        | "[/etc attack infp]"
        | "[/pattern colltime]" => Field::Source(v),
        name if name.starts_with("[/") => Field::End,
        _ => return Ok(None),
    };
    Ok(Some(f))
}
