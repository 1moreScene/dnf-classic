//! 8D35A3..8D5806 按每一对 if、then 保留条件与效果顺序，8D718A 的常驻光环独立保存。
use super::*;

/// 8D3981 与 8D5609 均调用 8D0AD0。条件里的原文不带 ATK 的方括号。
pub fn condition_element(name: &str) -> i32 {
    match name {
        "fire" => 0,
        "water" => 1,
        "dark" => 2,
        "light" => 3,
        "none" | "all" => 4,
        _ => -1,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChangeStatus {
    pub kind: i32,
    pub percent: bool,
    pub value: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemAura {
    pub change: ChangeStatus,
    pub radius: i32,
}

impl ChangeStatus {
    /// 8D01B0 与 8D718A 是两张不同的名称表。未命中的字段保留原无效下标 50。
    fn read(r: &mut Reader, permanent: bool, float: bool) -> Result<Self> {
        let key = r.string()?;
        let percent = r.string()? == "%";
        let value = if float { r.float()? } else { r.integer()? as f32 };
        Ok(Self::from_parts(&key, permanent, percent, value))
    }

    /// EQU 条件和 STK 的属性名、单位和数值顺序不同，归并后共用属性编号。
    pub fn from_parts(key: &str, permanent: bool, percent: bool, value: f32) -> Self {
        let kind = match key {
            "physical attack" => 0,
            "magical attack" => 1,
            "magical defense" => 2,
            "physical defense" => 3,
            "equipment physical attack" => 4,
            "equipment physical defense" => 5,
            "jump power" if permanent => 4,
            "jump power" => 8,
            "attack speed" => 10,
            "move speed" => 11,
            "cast speed" => 12,
            "hp max" => 13,
            "hp regen rate" => 14,
            "physical critical hit rate" => 15,
            "magical critical hit rate" => 16,
            "physical back attack critical rate" => 17,
            "magical back attack critical rate" => 18,
            "fire element" => 20,
            "water element" => 21,
            "dark element" => 22,
            "light element" => 23,
            "all element" if permanent => 24,
            "all active status resistance" if permanent => 26,
            "stuck resistance" => 27,
            "mp regen rate" => 29,
            "hit recovery" if permanent => 30,
            "equipment magical attack" => 31,
            "equipment magical defense" => 32,
            "stuck" => 33,
            "mp max" => 48,
            _ if permanent => 50,
            "physical equipment attack" => 4,
            "physical equipment defense" => 5,
            "physical critical hit" => 15,
            "magical critical hit" => 16,
            "physical back attack critical" => 17,
            "fire resistance" => 20,
            "water resistance" => 21,
            "dark resistance" => 22,
            "light resistance" => 23,
            "all elemental resistance" => 24,
            "all activestatus resistance" => 26,
            "extra speed rate" => 30,
            "magical equipment attack" => 31,
            "magical equipment defense" => 32,
            "rigidity" => 41,
            "fire attack" => 42,
            "water attack" => 43,
            "dark attack" => 44,
            "light attack" => 45,
            _ => 50,
        };
        Self { kind, percent, value }
    }
}

impl ItemAura {
    /// 8D75D2 与 8D4DB8 都读取单精度数，最后读取整数半径。
    pub(super) fn read(r: &mut Reader, permanent: bool) -> Result<Self> {
        Ok(Self {
            change: ChangeStatus::read(r, permanent, true)?,
            radius: r.integer()?,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PassiveObjectEffect {
    pub index: u32,
    pub offset: [i32; 3],
    pub level: i32,
    pub mode: i32,
    pub particle: String,
}

#[derive(Debug, Clone, Serialize)]
pub enum EquipmentTest {
    Cooltime(i32),
    Casting(i32),
    Distance(String),
    MyActiveStatus(String),
    MyState(String),
    TargetActiveStatus(String),
    Element(String),
    AttackCondition(String),
    AttackType(String),
    TargetType(String),
    Hit(i32),
    AttackSuccess(i32),
    UseSkill(String, i32),
    StatChange(String, String, String, i32),
    CheckDamage(String, i32),
    MyDeath(i32),
    TargetDeath(i32),
    Overkill(i32),
    DisablePvp(i32),
    Time(i32, i32),
    Skill(Vec<(String, i32)>),
    Attacker(String, i32),
    EventUseSkill(String, i32),
    EventAttackSuccess(i32),
    Module(Vec<String>),
    Unknown(ItemField),
}

#[derive(Debug, Clone, Serialize)]
pub enum EquipmentEffect {
    ConsumeItem(u32, i32),
    Target(String, Option<i32>),
    Duration(i32),
    Probability(i32),
    ActiveStatus(String, i32, Vec<i32>),
    Disenchant(i32),
    Buff(String),
    AddAbsoluteDamage(String, String, i32),
    AddAbsoluteDefense(String, String, i32),
    AuraActive(ItemAura),
    Stat(ChangeStatus),
    PassiveObject(Vec<PassiveObjectEffect>),
    SummonMonster(u32, i32, i32),
    SummonApc(u32, i32, i32),
    Thorn(i32),
    Knockback(i32),
    Reduction(String, i32),
    Restore(String, String, i32, i32),
    ReduceDuration(String, i32),
    ReduceProbability(String, i32),
    ElementalWeapon(String),
    SkillLevelup(String, i32, i32),
    IncreaseDamage(String, i32),
    IncreaseCriticalDamage(String, i32),
    Unknown(ItemField),
}

#[derive(Debug, Clone, Serialize)]
pub struct EquipmentCondition {
    pub tests: Vec<EquipmentTest>,
    pub effects: Vec<EquipmentEffect>,
}

impl EquipmentCondition {
    /// 8D57F9 在 then 结束后才递增序号，不跨作用域寻找同名段。
    pub(super) fn collect(fields: &ItemFields) -> Result<Vec<Self>> {
        let mut result = Vec::new();
        for (i, field) in fields.0.iter().enumerate().filter(|(_, f)| f.tag == "[if]") {
            let then = fields
                .0
                .get(i + 1)
                .filter(|t| t.tag == "[then]")
                .with_context(|| format!("line {}: missing [then]", field.line))?;
            ensure!(
                field.closed && then.closed && field.values.is_empty() && then.values.is_empty(),
                "line {}: invalid equipment condition",
                field.line
            );
            result.push(Self {
                tests: field
                    .children
                    .0
                    .iter()
                    .map(EquipmentTest::read)
                    .collect::<Result<_>>()?,
                effects: then
                    .children
                    .0
                    .iter()
                    .map(EquipmentEffect::read)
                    .collect::<Result<_>>()?,
            });
        }
        Ok(result)
    }
}

/// 读取一条完整参数记录，禁止把下一条标签当作本条的缺省参数。
fn finish<T>(f: &ItemField, r: Reader, value: T) -> Result<T> {
    ensure!(
        !r.more() && f.children.0.is_empty(),
        "line {}: excess parameters in {}",
        f.line,
        f.tag
    );
    Ok(value)
}

impl EquipmentTest {
    /// 8D3654..8D40D9，列表和单项参数分别读取，条件与效果中的同名字段分开。
    fn read(f: &ItemField) -> Result<Self> {
        let mut r = f.reader();
        let v = match f.tag.as_str() {
            "[cooltime]" => Self::Cooltime(r.integer()?),
            "[casting]" => Self::Casting(r.integer()?),
            "[distance]" => Self::Distance(r.string()?),
            "[my active status]" => Self::MyActiveStatus(r.string()?),
            "[my state]" => Self::MyState(r.string()?),
            "[target active status]" => Self::TargetActiveStatus(r.string()?),
            "[element]" => Self::Element(r.string()?),
            "[attack condition]" => Self::AttackCondition(r.string()?),
            "[attack type]" => Self::AttackType(r.string()?),
            "[target type]" => Self::TargetType(r.string()?),
            "[hit]" => Self::Hit(r.integer()?),
            "[attack success]" => Self::AttackSuccess(r.integer()?),
            "[use skill]" => Self::UseSkill(r.string()?, r.integer()?),
            "[stat change]" => {
                Self::StatChange(r.string()?, r.string()?, r.string()?, r.integer()?)
            }
            "[check damage]" => Self::CheckDamage(r.string()?, r.integer()?),
            "[my death]" => Self::MyDeath(r.integer()?),
            "[target death]" => Self::TargetDeath(r.integer()?),
            "[overkill]" => Self::Overkill(r.integer()?),
            "[disable pvp]" => Self::DisablePvp(r.integer()?),
            "[time]" => Self::Time(r.integer()?, r.integer()?),
            "[skill]" => {
                ensure!(f.closed, "missing [/skill]");
                Self::Skill(list(&mut r, |r| Ok((r.string()?, r.integer()?)))?)
            }
            "[attacker]" => Self::Attacker(r.string()?, r.integer()?),
            "[event use skill]" => Self::EventUseSkill(r.string()?, r.integer()?),
            "[event attack success]" => Self::EventAttackSuccess(r.integer()?),
            "[module]" => {
                ensure!(f.closed, "missing [/module]");
                Self::Module(list(&mut r, Reader::string)?)
            }
            _ => return Ok(Self::Unknown(f.clone())),
        };
        finish(f, r, v)
    }
}

impl EquipmentEffect {
    /// 8D41A9..8D57D4，保留重复目标、效果顺序、被动对象坐标和独立粒子路径。
    fn read(f: &ItemField) -> Result<Self> {
        let mut r = f.reader();
        let v = match f.tag.as_str() {
            "[consume item]" => Self::ConsumeItem(number(&mut r)?, r.integer()?),
            "[target]" => {
                let kind = r.string()?;
                let distance = matches!(
                    kind.as_str(),
                    "all enemy" | "enemy near" | "enemy far" | "enemy hp min" | "enemy hp max"
                )
                .then(|| r.integer())
                .transpose()?;
                Self::Target(kind, distance)
            }
            "[duration]" => Self::Duration(r.integer()?),
            "[probability]" => Self::Probability(r.integer()?),
            "[active status]" => {
                let kind = r.string()?;
                let n = match kind.as_str() {
                    "blind" | "slow" | "haste" => 2,
                    "stone" | "confuse" | "weakness" | "armor break" | "weapon break"
                    | "poison" | "lightning" | "bleeding" => 1,
                    "burn" | "bless" | "curse" => 4,
                    _ => 0,
                };
                Self::ActiveStatus(
                    kind,
                    r.integer()?,
                    (0..n).map(|_| r.integer()).collect::<Result<_>>()?,
                )
            }
            "[disenchant]" => Self::Disenchant(r.integer()?),
            "[buff]" => Self::Buff(r.string()?),
            "[add absolute damage]" => {
                Self::AddAbsoluteDamage(r.string()?, r.string()?, r.integer()?)
            }
            "[add absolute defense]" => {
                Self::AddAbsoluteDefense(r.string()?, r.string()?, r.integer()?)
            }
            "[aura active]" => Self::AuraActive(ItemAura::read(&mut r, false)?),
            "[stat]" => Self::Stat(ChangeStatus::read(&mut r, false, false)?),
            "[passive object]" => {
                ensure!(f.closed, "missing [/passive object]");
                Self::PassiveObject(list(&mut r, |r| {
                    Ok(PassiveObjectEffect {
                        index: number(r)?,
                        offset: r.integers()?,
                        level: r.integer()?,
                        mode: r.integer()?,
                        particle: r.string()?,
                    })
                })?)
            }
            "[summon monster]" => Self::SummonMonster(number(&mut r)?, r.integer()?, r.integer()?),
            "[summon apc]" => Self::SummonApc(number(&mut r)?, r.integer()?, r.integer()?),
            "[thorn]" => Self::Thorn(r.integer()?),
            "[knockback]" => Self::Knockback(r.integer()?),
            "[reduction]" => Self::Reduction(r.string()?, r.integer()?),
            "[restore]" => Self::Restore(r.string()?, r.string()?, r.integer()?, r.integer()?),
            "[reduce duration at pvp module]"
            | "[reduce duration to human armor at pvp module]" => {
                Self::ReduceDuration(f.tag.clone(), r.integer()?)
            }
            "[reduce probability at pvp module]"
            | "[reduce probability to human armor at pvp module]" => {
                Self::ReduceProbability(f.tag.clone(), r.integer()?)
            }
            "[elemental weapon]" => Self::ElementalWeapon(r.string()?),
            "[skill levelup]" => Self::SkillLevelup(r.string()?, r.integer()?, r.integer()?),
            "[increase damage]" => Self::IncreaseDamage(r.string()?, r.integer()?),
            "[increase critical damage]" => Self::IncreaseCriticalDamage(r.string()?, r.integer()?),
            _ => return Ok(Self::Unknown(f.clone())),
        };
        finish(f, r, v)
    }
}
