//! MOB、怪物装备动作和共用数表。反引号内的条件词仍是参数，结束标签与重复声明均按原序保留。
use crate::{
    Archive,
    appearance::numbered_paths,
    passive_object::{Declaration, declarations, relative},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct MonsterDocument(pub Vec<Declaration>);
impl MonsterDocument {
    /// 词法解析不跳过专用 AI、事件及当前没有执行器的区段。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Ok(Self(declarations(raw)?))
    }
    /// 按 LST 登记建立模板索引。
    pub fn paths(pvf: &Archive) -> Result<BTreeMap<u32, String>> {
        numbered_paths(&pvf.read("monster/monster.lst")?)
    }
    /// 使用通知模板编号解析 MOB，不能用怪物实例编号查登记表。
    pub fn load(pvf: &Archive, paths: &BTreeMap<u32, String>, id: u16) -> Result<(String, Self)> {
        let path = relative(
            "monster/monster.lst",
            paths.get(&u32::from(id)).context("unregistered MOB")?,
        )?;
        let doc = Self::parse(&pvf.read(&path)?).with_context(|| path.clone())?;
        Ok((path, doc))
    }
    /// 读取独立标签，表内同名行由调用者按区段访问。
    pub fn get(&self, name: &str) -> Option<&Declaration> {
        self.0.iter().find(|r| r.tag == name)
    }
    /// 读取必需区段，不使用隐式零值。
    pub fn field(&self, name: &str) -> Result<&Declaration> {
        self.get(name).with_context(|| format!("missing {name}"))
    }
    /// 等级上下限外使用端点，区间内按两端数值插值。
    pub fn scaled(&self, name: &str, level: i32) -> Result<i32> {
        let [a, b] = self.field(name)?.numbers()?;
        let [min, max] = self.field("[level]")?.numbers()?;
        Ok(if min >= max {
            a
        } else {
            a + (b - a) * (level.clamp(min, max) - min) / (max - min)
        })
    }
    /// 保留空路径索引；动作与对应攻击资料按各自数组的同一序号配对。
    pub fn resource(&self, owner: &str, tag: &str, index: usize) -> Result<Option<String>> {
        self.get(tag)
            .and_then(|r| r.values.get(index))
            .filter(|s| !s.is_empty())
            .map(|n| relative(owner, n))
            .transpose()
    }
    /// 9053D0 顺序读取三个有符号整数。保留第一项原值，第三项是禁用效果的位掩码。
    pub fn die_effect(&self) -> Result<Option<[i32; 3]>> {
        self.get("[die effect]")
            .map(Declaration::numbers)
            .transpose()
    }

    /// 9041F3 读取十个单精度值，每项对应 502F70 中一个独立的属性。
    pub fn summon_skill_status_up_rate(&self) -> Result<Option<[f32; 10]>> {
        let Some(row) = self.get("[summon skill status up rate]") else {
            return Ok(None);
        };
        ensure!(
            row.values.len() == 10,
            "invalid summon skill status up rate"
        );
        let mut rates = [0.; 10];
        for (rate, raw) in rates.iter_mut().zip(&row.values) {
            *rate = raw.parse::<f32>()?;
            ensure!(rate.is_finite(), "invalid summon skill rate");
        }
        Ok(Some(rates))
    }

    /// 9041BE 读取能力表编号，未声明时沿用初始的第零张表。
    pub fn ability_table(&self) -> Result<usize> {
        self.get("[ability table]")
            .map_or(Ok(0), |d| Ok(d.integer(0)?.try_into()?))
    }

    /// 905411 将每次读到的头像路径和帧号写入同一对字段，空路径不加载。
    pub fn face(&self) -> Result<Option<(String, i32)>> {
        let Some(d) = self.0.iter().rev().find(|d| d.tag == "[face image]") else {
            return Ok(None);
        };
        let name = d.first()?;
        Ok((!name.is_empty()).then_some((name.to_ascii_lowercase(), d.integer(1)?)))
    }

    /// 普通地图的怪物名指向 string.lst，运行时由已有的中文词条表解析。
    pub fn name(&self) -> Result<crate::character::TextValue> {
        let name = self.field("[name]")?.first()?;
        if name.starts_with('<') {
            crate::character::TextValue::reference(name)
        } else {
            Ok(crate::character::TextValue::Literal { text: name.into() })
        }
    }

    /// 903F30 以 FECC90 表顺序查找类别，未知项和没有对应图标的项都保留在原声明中。
    pub fn categories(&self) -> Vec<usize> {
        const NAMES: [&str; 41] = [
            "[human]",
            "[beast]",
            "[plant]",
            "[insect]",
            "[machine]",
            "[organic]",
            "[hybrid]",
            "[undead]",
            "[devil]",
            "[spirit]",
            "[dragon]",
            "[melee combat]",
            "[range combat]",
            "[close-passive]",
            "[close-carefully]",
            "[full-superarmor]",
            "[close-tough]",
            "[close-manace]",
            "[human armor]",
            "[fort armor]",
            "[divine armor]",
            "[goblin]",
            "[tau]",
            "[lugaru]",
            "[fixture]",
            "[stay]",
            "[melee]",
            "[missile]",
            "[energy]",
            "[physical]",
            "[magical]",
            "[bullet]",
            "[cannon]",
            "[explosion]",
            "[inflame]",
            "[non inflame]",
            "[light]",
            "[dark]",
            "[water]",
            "[fire]",
            "[fort]",
        ];
        self.0
            .iter()
            .filter(|d| d.tag == "[category]")
            .flat_map(|d| &d.values)
            .filter_map(|v| NAMES.iter().position(|name| *name == v))
            .collect()
    }

    /// 9050A0 按 899AA0 的五个属性名登记可抽取的下标，保留声明顺序和重复项。
    pub fn champion_elements(&self) -> Vec<usize> {
        const NAMES: [&str; 5] = [
            "[fire element]",
            "[water element]",
            "[dark element]",
            "[light element]",
            "[no element]",
        ];
        self.get("[common champion elemental property]")
            .into_iter()
            .flat_map(|d| &d.values)
            .filter_map(|v| NAMES.iter().position(|name| *name == v))
            .collect()
    }

    /// 904100 按 FED140 表登记，运算数经 899580 读取为整数。
    pub fn ability_category(&self) -> Result<Vec<Ability>> {
        const NAMES: [&str; 14] = [
            "[ATTACK_SPEED]",
            "[MOVE_SPEED]",
            "[PHYSICAL_ATTACK]",
            "[PHYSICAL_DEFENSE]",
            "[MAGICAL_ATTACK]",
            "[MAGICAL_DEFENSE]",
            "[EQUIPMENT_PHYSICAL_ATTACK]",
            "[EQUIPMENT_PHYSICAL_DEFENSE]",
            "[EQUIPMENT_MAGICAL_ATTACK]",
            "[EQUIPMENT_MAGICAL_DEFENSE]",
            "[HP MAX]",
            "[HIT_RECOVERY]",
            "[STUCK]",
            "[HP MAX BOSS]",
        ];
        let mut out = Vec::new();
        for d in self.0.iter().filter(|d| d.tag == "[ability category]") {
            let (rows, rest) = d.values.as_chunks::<3>();
            ensure!(
                rest.is_empty(),
                "invalid ability category at line {}",
                d.line
            );
            for [name, op, raw] in rows {
                let Some(index) = NAMES.iter().position(|s| s == name) else {
                    continue;
                };
                ensure!(
                    matches!(op.as_str(), "*" | "+"),
                    "invalid ability operation {op}"
                );
                out.push(Ability {
                    index,
                    multiply: op == "*",
                    amount: crate::script::integer_value(raw)?,
                });
            }
        }
        Ok(out)
    }
}

/// 原 925B60 的每一行由属性编号、运算符及整数操作数组成。
pub struct Ability {
    pub index: usize,
    pub multiply: bool,
    pub amount: i32,
}

/// FECD7C 的四张表都以等级或专用索引开头，后接十个整数。
pub type BaseParameter = [i32; 11];

/// 90B88C 先读怪物与 APC 两组倍率，再按难度和等级登记每行十三个值。
pub struct MonsterTables {
    base: Vec<BTreeMap<i32, BaseParameter>>,
    pub monster: [[f32; 4]; 13],
    pub apc: [[f32; 4]; 13],
    pub levels: [BTreeMap<i32, [f32; 13]>; 4],
}

impl MonsterTables {
    /// 90B48A…90B886 按表登记，不以 MAP 的精英或领主标记选择文件。
    pub fn load(pvf: &Archive) -> Result<Self> {
        let mut base = Vec::new();
        for name in [
            "monsterbaseparameter",
            "summonmonsterbaseparameter",
            "warroommonsterbaseparameter",
            "chaosmonsterbaseparameter",
        ] {
            let doc = MonsterDocument::parse(&pvf.read(&format!("monster/{name}.tbl"))?)?;
            let mut data = BTreeMap::new();
            let (rows, rest) = doc.field("")?.values.as_chunks::<11>();
            ensure!(rest.is_empty(), "invalid {name}.tbl");
            for row in rows {
                let mut values = [0; 11];
                for (x, raw) in values.iter_mut().zip(row) {
                    *x = raw.parse()?;
                }
                ensure!(
                    data.insert(values[0], values).is_none(),
                    "duplicate {name} index"
                );
            }
            base.push(data);
        }
        let doc = MonsterDocument::parse(&pvf.read("monster/monsterapcdifficultybonus.tbl")?)?;
        let mut common = [[[0.; 4]; 13]; 2];
        let raw = &doc.field("")?.values;
        ensure!(raw.len() == 104, "invalid monster difficulty header");
        for (out, value) in common.iter_mut().flatten().flatten().zip(raw) {
            *out = value.parse()?;
        }
        let mut levels = std::array::from_fn(|_| BTreeMap::new());
        for (data, name) in levels
            .iter_mut()
            .zip(["[normal]", "[expert]", "[master]", "[king]"])
        {
            let (rows, rest) = doc.field(name)?.values.as_chunks::<14>();
            ensure!(rest.is_empty(), "invalid monster difficulty {name}");
            for row in rows {
                let mut values = [0.; 13];
                for (x, raw) in values.iter_mut().zip(&row[1..]) {
                    *x = raw.parse()?;
                }
                ensure!(
                    data.insert(row[0].parse()?, values).is_none(),
                    "duplicate difficulty level"
                );
            }
        }
        let [monster, apc] = common;
        Ok(Self {
            base,
            monster,
            apc,
            levels,
        })
    }

    /// 926D60 按首列相等查找，MOB 的 [level] 区间仅参与其他属性的插值。
    pub fn row(&self, table: usize, index: i32) -> Result<BaseParameter> {
        self.base
            .get(table)
            .and_then(|t| t.get(&index))
            .copied()
            .with_context(|| format!("unknown monster table {table}, index {index}"))
    }
}
