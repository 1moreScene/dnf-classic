//! Grenselos 的房间控制表、等级天平和 DGN 参数。各表索引沿用原文件次序。
use super::{Archive, DungeonScript, Parameter, Reader, TextValue};
use crate::monster::MonsterDocument;
use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Debug)]
pub struct WarArea {
    pub time_table: Vec<u32>,
    pub counter: Vec<u32>,
    pub door_fee: Vec<u32>,
    pub ban_interval: u32,
}

impl WarArea {
    /// 8B29CB 从 ETC 目录打开 WarArea.etc。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Self::parse(&pvf.read("etc/wararea.etc")?)
    }

    /// 8B2AAF、8B2B3D、8B2BBF、8B2C39 分别写入时间、入场费用、间隔和对应计数。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw)?;
        let (mut times, mut counts, mut fees, mut ban) = (None, None, None, None);
        while reader.more() {
            let tag = reader.tag()?;
            let slot = match tag.as_str() {
                "[time table]" => &mut times,
                "[counter]" => &mut counts,
                "[door fee]" => &mut fees,
                "[ban interval]" => {
                    ensure!(ban.is_none(), "duplicate {tag}");
                    ban = Some(u32::try_from(reader.integer()?)?);
                    continue;
                }
                _ => bail!("unknown WarArea tag {tag}"),
            };
            ensure!(slot.is_none(), "duplicate {tag}");
            let values = reader.list(&format!("[/{}", &tag[1..]))?;
            *slot = Some(
                values
                    .into_iter()
                    .map(u32::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        let area = Self {
            time_table: times.context("missing [time table]")?,
            counter: counts.context("missing [counter]")?,
            door_fee: fees.context("missing [door fee]")?,
            ban_interval: ban.context("missing [ban interval]")?,
        };
        // +00…+5F、+60…+BF 各 24 个整数。+E8 是首次最大计数的下标。
        ensure!(
            !area.time_table.is_empty()
                && area.time_table.len() <= 24
                && area.time_table.len() == area.counter.len(),
            "invalid war area counters"
        );
        ensure!(
            !area.door_fee.is_empty() && area.door_fee.len() <= 10,
            "invalid [door fee]"
        );
        Ok(area)
    }

    /// CFD468 写入档号偏移，9B5047 和 B292FC 在确认及实际开战时使用同一费用列。
    pub fn fee(&self, index: u8) -> Result<u32> {
        self.door_fee
            .get(usize::from(index) + 2)
            .copied()
            .context("unknown war area fee")
    }
}

#[derive(Clone, Debug)]
pub struct WarRoomLevel {
    pub minimum: u8,
    pub basis: u8,
    pub name: TextValue,
    pub rows: Vec<[f32; 13]>,
    /// 本档独立交给角色时保留文件级倍率，避免每个物件重读完整 TBL。
    pub slave_hp_equalization: f32,
}

impl WarRoomLevel {
    /// 9B500E…502C、A2E352…36A、A5A4D2…4EC 在选档和邀请时都允许两个端点。
    pub fn accepts(&self, level: u8) -> bool {
        (self.minimum..=self.basis).contains(&level)
    }
}

#[derive(Clone, Debug)]
pub struct WarRoomEqualize {
    pub levels: Vec<WarRoomLevel>,
    pub slave_hp_equalization: f32,
}

impl WarRoomEqualize {
    /// 44E037 的战场 TBL 和混沌的天平表独立加载。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Self::parse(&pvf.read("etc/warroomequalize.tbl")?)
    }

    /// 8BD43E…8BD5D9 每档先读两个等级及名字，随后恰好 99 行，每行 13 个单精度倍率。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut levels = Vec::new();
        let mut slave = None;
        while r.more() {
            let tag = r.tag()?;
            match tag.as_str() {
                "[equalization]" => {
                    let count = r.count()?;
                    ensure!(
                        levels.is_empty() && count != 0,
                        "invalid [equalization] count"
                    );
                    for _ in 0..count {
                        let minimum = u8::try_from(r.integer()?)?;
                        let basis = u8::try_from(r.integer()?)?;
                        ensure!(
                            minimum > 0 && minimum <= basis && basis <= 99,
                            "invalid war levels"
                        );
                        let name = TextValue::from_token(r.next()?)?;
                        let rows = (0..99)
                            .map(|_| r.floats::<13>())
                            .collect::<Result<Vec<_>>>()?;
                        ensure!(rows.iter().all(|row| row[0] > 0.), "invalid war level rate");
                        levels.push((minimum, basis, name, rows));
                    }
                    ensure!(r.ended("[/equalization]")?, "extra war equalization rows");
                }
                "[slave hp equalization]" => {
                    ensure!(slave.is_none(), "duplicate {tag}");
                    slave = Some(r.float()?);
                }
                _ => bail!("unknown WarRoomEqualize tag {tag}"),
            }
        }
        ensure!(!levels.is_empty(), "missing [equalization]");
        let slave_hp_equalization = slave.context("missing [slave hp equalization]")?;
        Ok(Self {
            levels: levels
                .into_iter()
                .map(|(minimum, basis, name, rows)| WarRoomLevel {
                    minimum,
                    basis,
                    name,
                    rows,
                    slave_hp_equalization,
                })
                .collect(),
            slave_hp_equalization,
        })
    }
}

#[derive(Clone, Debug)]
pub struct WarRoomRules {
    pub map: u16,
    pub spawn_prob: [u32; 4],
    pub spawn_cost: [u32; 4],
    pub monsters: [Vec<u16>; 4],
    pub spawn_step_max: u32,
    pub resource_pool: Vec<u32>,
    pub interval_rate: [f32; 4],
    pub base_interval: u32,
    pub random_interval: u32,
    pub max_monster: u8,
    pub kill_count_const: f32,
    pub join_cost_gold: u32,
    pub gold_drop_prob: u32,
    pub item_drop_prob: [u32; 4],
    pub exp_const: [u32; 4],
    pub item_drop: [Vec<u32>; 4],
    pub player_kc: u16,
    pub battle_spawn_time: u32,
    pub fatigue: u16,
    pub fatigue_result: u16,
}

impl DungeonScript {
    /// 8AC40F…8ACB 读取竞争地下城专用字段。其他副本不会因为单独声明金币等字段而成为战场。
    pub fn war_room_rules(&self) -> Result<Option<WarRoomRules>> {
        let find = |name: &str| {
            self.parameters
                .iter()
                .rev()
                .find(|(tag, _)| tag == name)
                .map(|(_, p)| p)
        };
        if find("[warroom map index]").is_none() {
            return Ok(None);
        }
        let number = |name: &str| -> Result<u32> {
            let Some(Parameter::Integer(n)) = find(name) else {
                bail!("missing {name}")
            };
            u32::try_from(*n).with_context(|| format!("invalid {name}"))
        };
        let list = |name: &str| -> Result<Vec<u32>> {
            let Some(Parameter::Integers(values)) = find(name) else {
                bail!("missing {name}")
            };
            values
                .iter()
                .copied()
                .map(u32::try_from)
                .collect::<Result<_, _>>()
                .with_context(|| format!("invalid {name}"))
        };
        let four = |name: &str| -> Result<[u32; 4]> {
            list(name)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid {name} width"))
        };
        let Some(Parameter::Float(kill_count_const)) = find("[kill count const]") else {
            bail!("missing [kill count const]")
        };
        let Some(Parameter::Floats(rates)) = find("[monster type spawn interval rate]") else {
            bail!("missing [monster type spawn interval rate]")
        };
        let mut monsters: [Vec<u16>; 4] = Default::default();
        let mut item_drop: [Vec<u32>; 4] = Default::default();
        let mut item_drop_prob = [0; 4];
        let mut exp_const = [0; 4];
        for (kind, name) in [
            "common monster",
            "common champion",
            "super champion",
            "boss",
        ]
        .into_iter()
        .enumerate()
        {
            let ids = list(&format!("[spawn {name} index]"))?;
            ensure!(
                !ids.is_empty() && ids.len() <= usize::from(u8::MAX) + 1,
                "invalid {name} index count"
            );
            monsters[kind] = ids
                .into_iter()
                .map(u16::try_from)
                .collect::<Result<_, _>>()?;
            item_drop[kind] = list(&format!("[{name} item drop list]"))?;
            item_drop_prob[kind] = number(&format!("[{name} item drop prob]"))?;
            exp_const[kind] = number(&format!("[{name} exp const]"))?;
        }
        let rules = WarRoomRules {
            map: number("[warroom map index]")?.try_into()?,
            spawn_prob: four("[monster type spawn prob]")?,
            spawn_cost: four("[monster type spawn cost]")?,
            monsters,
            spawn_step_max: number("[spawn step max]")?,
            resource_pool: list("[spawn step resource pool]")?,
            interval_rate: rates.as_slice().try_into()?,
            base_interval: number("[monster spawn base interval]")?,
            random_interval: number("[monster spawn random interval]")?,
            max_monster: number("[max monster]")?.try_into()?,
            kill_count_const: *kill_count_const,
            join_cost_gold: number("[join cost gold]")?,
            gold_drop_prob: number("[gold drop prob]")?,
            item_drop_prob,
            exp_const,
            item_drop,
            player_kc: number("[player kc]")?.try_into()?,
            battle_spawn_time: number("[battle spawn time]")?,
            fatigue: number("[fatigue]")?.try_into()?,
            fatigue_result: number("[fatigue result]")?.try_into()?,
        };
        ensure!(
            rules.resource_pool.len() == usize::try_from(rules.spawn_step_max)? + 1,
            "invalid [spawn step resource pool] size"
        );
        ensure!(
            rules.max_monster != 0
                && rules.spawn_cost.iter().all(|&cost| cost > 0)
                && rules.interval_rate.iter().all(|&rate| rate >= 0.),
            "invalid war spawn parameters"
        );
        Ok(Some(rules))
    }
}

impl WarRoomRules {
    /// 906CE6 对每个模板读取独立的 [spawn prob]。保留原权重，不能将和大于一百的组截掉。
    pub fn spawn_weights(&self, pvf: &Archive) -> Result<[Vec<u32>; 4]> {
        let paths = MonsterDocument::paths(pvf)?;
        let mut weights: [Vec<u32>; 4] = Default::default();
        for (entries, templates) in weights.iter_mut().zip(&self.monsters) {
            for &index in templates {
                let (path, mob) = MonsterDocument::load(pvf, &paths, index)?;
                let field = mob
                    .last("[spawn prob]")
                    .with_context(|| format!("missing {path} [spawn prob]"))?;
                entries.push(field.integer(0)?.try_into()?);
            }
        }
        Ok(weights)
    }
}
