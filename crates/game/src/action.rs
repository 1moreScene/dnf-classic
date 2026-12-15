//! ACT 触发器按实例记录开关、次数与时间。未知条件不能当作无条件成立。
use crate::random::SeededRandom;
use anyhow::{Context, Result, bail, ensure};
use dnf_pvf::{action::ActionDocument, passive_object::Declaration};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Destroy,
    Enter,
    Frame(usize),
    Tick,
    AttackSuccess,
    Damage,
    End,
}
#[derive(Clone, Debug)]
pub struct Create {
    pub index: u32,
    pub level: i32,
    pub position: [i32; 3],
    pub coordinates: Option<[Number; 3]>,
    pub particle: String,
    pub base_position: bool,
    pub warning: Option<[i32; 4]>,
    pub no_effect: bool,
    pub choices: Vec<u32>,
    pub object_z: bool,
    pub map_position: bool,
    pub my_direction: bool,
    pub direction: Option<bool>,
}
/// AF6A4E、AF6D0D 读取的是动作种类和额外动作下标，状态基数由接收对象提供。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTarget {
    Stand,
    Custom(usize),
}
#[derive(Clone, Debug)]
pub enum Command {
    Destroy,
    Frame(i32),
    SetAction(ActionTarget),
    AttackRect(Option<bool>),
    Speed([Option<Number>; 3], bool),
    Restore(i32, bool),
    Particle(String, [i32; 3]),
    Sound(String),
    Create(Create),
    Trigger(usize, bool),
    Shake([i32; 2]),
    Direction(Option<bool>),
    Speech(String),
    Width([i32; 2]),
    PassType(String),
    AtEnd(ActionTarget),
    ResetTrigger(usize),
    RandomDirection,
    Flash([i32; 7]),
    ChangeAttack(String),
    FaceMovement(bool),
    Assign(String, Expression),
    RandomCustom([i32; 2]),
    SelectCustom(Vec<usize>),
    Team(i32),
    Homing(bool),
}
#[derive(Clone, Debug)]
pub enum Expression {
    Time,
    Constant(i32),
    Variable(String, i32),
}
impl Expression {
    /// 变量、整数及偏移量分别解码，不把缺少的变量读成文本数值。
    fn parse(d: &Declaration, fields: &[Declaration], i: &mut usize) -> Result<Self> {
        if d.values.is_empty() {
            ensure!(
                next(fields, i)?.tag == "[GET TIME]",
                "unsupported ACT operand"
            );
            return Ok(Self::Time);
        }
        let v = d.first()?;
        if let Ok(n) = v.parse() {
            return Ok(Self::Constant(n));
        }
        let add = if fields.get(*i).is_some_and(|x| x.tag == "[+]") {
            next(fields, i)?.integer(0)?
        } else {
            0
        };
        Ok(Self::Variable(v.to_owned(), add))
    }
    /// 未初始化的条件操作数不触发行为。
    fn value(&self, vars: &BTreeMap<String, i32>, now: i32) -> Option<i32> {
        match self {
            Self::Time => Some(now),
            Self::Constant(n) => Some(*n),
            Self::Variable(key, add) => vars.get(key).map(|n| n.wrapping_add(*add)),
        }
    }
}
struct Comparison(Expression, String, Expression);
pub struct Subject {
    pub frame: i32,
    pub z: i32,
    pub hp: Option<i32>,
    pub max: Option<i32>,
    pub index: u32,
}
enum Check {
    Z(String, i32),
    Hp(String, i32, bool),
    Index(Vec<i32>),
    Chance([i32; 2]),
}
/// 统一检查 ACT 的整数关系，包括存档中反写的运算符。
fn compare(a: i64, op: &str, b: i64) -> bool {
    match op {
        "[=]" => a == b,
        "[>=]" | "[=>]" => a >= b,
        "[<=]" | "[=<]" => a <= b,
        "[<]" => a < b,
        "[>]" => a > b,
        "[!=]" => a != b,
        _ => false,
    }
}
impl Check {
    /// 对象自身的高度、编号及生命条件不需要地图选择器。
    fn test(&self, s: &Subject, rng: &mut SeededRandom) -> bool {
        match self {
            Self::Z(op, n) => compare(s.z.into(), op, (*n).into()),
            Self::Hp(op, n, pct) => match (s.hp, s.max) {
                (Some(hp), Some(max)) if *pct => {
                    compare(i64::from(hp) * 100, op, i64::from(max) * i64::from(*n))
                }
                (Some(hp), _) if !*pct => compare(hp.into(), op, (*n).into()),
                _ => false,
            },
            Self::Index(list) => list.contains(&(s.index as i32)),
            Self::Chance([n, den]) => {
                *den > 0 && (rng.next_value() % (*den as u32)) < (*n).max(0) as u32
            }
        }
    }
}
/// 一组自检查保留原顺序；不支持的目标类型留给外部场景。
fn checkup(fields: &[Declaration], i: &mut usize, checks: &mut Vec<Check>) -> Result<()> {
    loop {
        let d = next(fields, i)?;
        match d.tag.as_str() {
            "[ZPOS]" | "[HP]" => {
                let op = next(fields, i)?;
                let n = op.integer(0)?;
                if d.tag == "[ZPOS]" {
                    checks.push(Check::Z(op.tag.clone(), n));
                } else {
                    let percent = fields.get(*i).is_some_and(|x| x.tag == "[%]");
                    if percent {
                        *i += 1;
                    }
                    checks.push(Check::Hp(op.tag.clone(), n, percent));
                }
            }
            "[IS INDEX]" => {
                checks.push(Check::Index(
                    (0..d.values.len())
                        .map(|n| d.integer(n))
                        .collect::<Result<_>>()?,
                ));
                ensure!(next(fields, i)?.tag == "[/IS INDEX]", "missing index end");
            }
            "[RANDOM CHECK]" => checks.push(Check::Chance(d.numbers()?)),
            "[/CHECKUP]" => return Ok(()),
            _ => bail!("{}: unsupported ACT check {}", d.line, d.tag),
        }
    }
}

impl Comparison {
    /// IF 内使用整数比较，保留旧脚本的 => 拼法。
    fn matches(&self, vars: &BTreeMap<String, i32>, now: i32) -> bool {
        let (Some(a), Some(b)) = (self.0.value(vars, now), self.2.value(vars, now)) else {
            return false;
        };
        compare(a.into(), &self.1, b.into())
    }
}
#[derive(Default)]
struct Trigger {
    event: Option<Event>,
    frames: Option<[i32; 2]>,
    limit: Option<usize>,
    interval: Option<i32>,
    disabled: bool,
    behaviors: Vec<Vec<usize>>,
    tests: Vec<Comparison>,
    checks: Vec<Check>,
    checked: Option<(String, i32)>,
}
/// 读取紧邻的子指令，保留声明行用于定位错误。
fn next<'a>(fields: &'a [Declaration], i: &mut usize) -> Result<&'a Declaration> {
    let d = fields.get(*i).context("incomplete ACT instruction")?;
    *i += 1;
    Ok(d)
}
/// 只有明确的 ON / OFF 才能更新开关。
fn switch(d: &Declaration) -> Result<bool> {
    match d.tag.as_str() {
        "[ON]" => Ok(true),
        "[OFF]" => Ok(false),
        _ => bail!("{}: unknown switch {}", d.line, d.tag),
    }
}
impl Trigger {
    /// FRAME、LIMIT、CHECK TIME 与事件分别限制同一段 DO BEHAVIOR。
    fn parse(fields: &[Declaration]) -> Result<Self> {
        let mut t = Self::default();
        let mut i = 0;
        while i < fields.len() {
            let d = next(fields, &mut i)?;
            match d.tag.as_str() {
                "[ENABLE]" => t.disabled = !switch(next(fields, &mut i)?)?,
                "[LIMIT]" => t.limit = Some(d.integer(0)?.try_into()?),
                "[FRAME]" => t.frames = Some(d.numbers()?),
                "[CHECK TIME]" => t.interval = Some(d.integer(0)?),
                "[CHECKUP]" => checkup(fields, &mut i, &mut t.checks)?,
                "[CHECKED NO]" => {
                    let op = next(fields, &mut i)?;
                    t.checked = Some((op.tag.clone(), op.integer(0)?));
                }
                "[IF]" => {
                    let left = Expression::parse(d, fields, &mut i)?;
                    let op = next(fields, &mut i)?;
                    ensure!(
                        matches!(
                            op.tag.as_str(),
                            "[=]" | "[>=]" | "[=>]" | "[<=]" | "[<]" | "[>]" | "[!=]"
                        ),
                        "unsupported ACT comparison"
                    );
                    let right = Expression::parse(op, fields, &mut i)?;
                    ensure!(
                        next(fields, &mut i)?.tag == "[/IF]",
                        "incomplete ACT comparison"
                    );
                    t.tests.push(Comparison(left, op.tag.clone(), right));
                }
                "[ON DESTROY OBJECT]" => t.event = Some(Event::Destroy),
                "[ON SET ACTION]" => t.event = Some(Event::Enter),
                "[ON ATTACKSUCCESS]" => t.event = Some(Event::AttackSuccess),
                "[ON DAMAGE]" => t.event = Some(Event::Damage),
                "[ON END OF ANIMATION]" => t.event = Some(Event::End),
                "[WHICH]" | "[DO BEHAVIOR]" | "[DIRECT DO BEHAVIOR]" => {
                    let target = next(fields, &mut i)?;
                    ensure!(
                        target.tag == "[ME]"
                            || (target.tag == "[CHECKUP OBJECT]"
                                && !t.checks.is_empty()
                                && d.tag != "[WHICH]"),
                        "{}: unsupported ACT selector {}",
                        target.line,
                        target.tag
                    );
                    if d.tag != "[WHICH]" {
                        let choices = if target.values.is_empty() {
                            let options = next(fields, &mut i)?;
                            ensure!(
                                options.tag == "[RANDOM SELECT]"
                                    && !options.values.is_empty()
                                    && next(fields, &mut i)?.tag == "[/RANDOM SELECT]",
                                "invalid ACT behavior selector"
                            );
                            (0..options.values.len())
                                .map(|n| Ok(usize::try_from(options.integer(n)?)?))
                                .collect::<Result<_>>()?
                        } else {
                            vec![target.integer(0)?.try_into()?]
                        };
                        t.behaviors.push(choices);
                    }
                }
                _ => bail!("{}: unsupported ACT condition {}", d.line, d.tag),
            }
        }
        Ok(t)
    }
    /// 不带事件的帧触发器只在进入目标帧时执行，命中触发器则检查命中当时的帧。
    fn matches(&self, event: Event, frame: i32) -> bool {
        if let Some([lo, hi]) = self.frames
            && (frame < lo || frame > hi)
        {
            return false;
        }
        match self.event {
            Some(expected) => expected == event,
            None if self.frames.is_some() => matches!(event, Event::Frame(_)),
            None => event == Event::Tick,
        }
    }
}
/// 同一向量可混合普通整数、随机区间和随机列表，列表后的整数仍属于原向量。
#[derive(Clone, Debug)]
pub enum Number {
    Fixed(i32),
    Range(i32, i32),
    Choice(Vec<i32>),
}
impl Number {
    /// 区间可能倒序；列表中的重复编号保留原来的权重。
    pub(crate) fn draw(&self, rng: &mut SeededRandom) -> i32 {
        match self {
            Self::Fixed(n) => *n,
            Self::Choice(v) => v[rng.next_value() as usize % v.len()],
            Self::Range(a, b) => {
                let lo = i64::from(*a.min(b));
                let hi = i64::from(*a.max(b));
                (lo + i64::from(rng.next_value()) % (hi - lo + 1)) as i32
            }
        }
    }
}
/// 读取一条或多条连续参数，不消费下个行为的首个标签。
fn vector<const N: usize>(
    d: &Declaration,
    fields: &[Declaration],
    i: &mut usize,
) -> Result<[Number; N]> {
    let mut out = Vec::new();
    let mut current = d;
    let mut start = 0;
    loop {
        for k in start..current.values.len() {
            out.push(Number::Fixed(current.integer(k)?));
        }
        if out.len() >= N {
            break;
        }
        let field = next(fields, i)?;
        match field.tag.as_str() {
            "[RANDOM]" => {
                out.push(Number::Range(field.integer(0)?, field.integer(1)?));
                current = field;
                start = 2;
            }
            "[RANDOM SELECT]" => {
                ensure!(!field.values.is_empty(), "empty ACT random list");
                out.push(Number::Choice(
                    (0..field.values.len())
                        .map(|n| field.integer(n))
                        .collect::<Result<_>>()?,
                ));
                current = next(fields, i)?;
                ensure!(
                    current.tag == "[/RANDOM SELECT]",
                    "missing end of ACT random list"
                );
                start = 0;
            }
            _ => bail!("{}: missing {} element", d.line, d.tag),
        }
    }
    out.try_into()
        .map_err(|_| anyhow::anyhow!("extra ACT parameters for {}", d.tag))
}
/// 创建行为中的位置、地图坐标及朝向不能影响下一条创建行为。
fn create(fields: &[Declaration], i: &mut usize) -> Result<Create> {
    let (mut index, mut level, mut position) = (None, None, None);
    let (mut map_position, mut my_direction, mut direction) = (false, false, None);
    let mut base_position = false;
    let mut warning = None;
    let mut no_effect = false;
    let mut particle = String::new();
    let mut choices = Vec::new();
    let mut object_z = false;
    loop {
        let d = next(fields, i)?;
        match d.tag.as_str() {
            "[INDEX]" if d.values.is_empty() => {
                let list = next(fields, i)?;
                ensure!(
                    list.tag == "[RANDOM SELECT]"
                        && !list.values.is_empty()
                        && next(fields, i)?.tag == "[/RANDOM SELECT]",
                    "invalid object index selector"
                );
                for n in 0..list.values.len() {
                    choices.push(list.integer(n)?.try_into()?);
                }
                index = Some(choices[0]);
            }
            "[INDEX]" => index = Some(d.integer(0)?.try_into()?),
            "[USE OBJECT ZPOS]" => object_z = true,
            "[LEVEL]" => level = Some(d.integer(0)?),
            "[POS]" => position = Some(vector(d, fields, i)?),
            "[PARTICLE FILENAME]" => particle = d.first()?.to_owned(),
            "[USE MAP POS]" => map_position = true,
            "[USE MY BASEPOS]" => base_position = true,
            "[NO EFFECT]" => no_effect = true,
            "[WARNING MARK]" => warning = Some(d.numbers()?),
            "[USE MY DIRECTION]" => my_direction = true,
            "[FIX DIRECTION]" => {
                direction = Some(match next(fields, i)?.tag.as_str() {
                    "[RIGHT]" => true,
                    "[LEFT]" => false,
                    _ => bail!("invalid fixed direction"),
                })
            }
            "[/CREATE PASSIVEOBJECT]" => break,
            _ => bail!("{}: unsupported ACT creation parameter {}", d.line, d.tag),
        }
    }
    Ok(Create {
        base_position,
        warning,
        no_effect,
        choices,
        object_z,
        index: index.context("missing object index")?,
        level: level.context("missing object level")?,
        position: [0; 3],
        coordinates: Some(position.context("missing object position")?),
        particle,
        map_position,
        my_direction,
        direction,
    })
}
/// 解析有结束符的速度段，不修改没有指定的轴。
fn speed(fields: &[Declaration], i: &mut usize) -> Result<Command> {
    let mut values = [None, None, None];
    let mut mirror = false;
    loop {
        let d = next(fields, i)?;
        match d.tag.as_str() {
            "[X AXIS]" => values[0] = Some(vector::<1>(d, fields, i)?.into_iter().next().unwrap()),
            "[Y AXIS]" => values[1] = Some(vector::<1>(d, fields, i)?.into_iter().next().unwrap()),
            "[Z AXIS]" => values[2] = Some(vector::<1>(d, fields, i)?.into_iter().next().unwrap()),
            "[USE MY DIRECTION]" => mirror = true,
            "[NOT USE DIRECTION]" => mirror = false,
            "[/SET SPEED]" => break,
            _ => bail!("{}: unsupported ACT speed {}", d.line, d.tag),
        }
    }
    Ok(Command::Speed(values, mirror))
}
/// 行为表条目只在完整解析后才交给运行时，防止残缺正文提前生成子对象。
fn behavior(fields: &[Declaration]) -> Result<Vec<Command>> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < fields.len() {
        let d = next(fields, &mut i)?;
        result.push(match d.tag.as_str() {
            "[DIM]" => {
                let op = next(fields, &mut i)?;
                ensure!(op.tag == "[=]", "unsupported ACT assignment");
                let expression = Expression::parse(op, fields, &mut i)?;
                ensure!(
                    next(fields, &mut i)?.tag == "[/DIM]",
                    "incomplete ACT assignment"
                );
                Command::Assign(d.first()?.to_owned(), expression)
            }
            "[SET DIRECTION]" if fields.get(i).is_some_and(|d| d.tag == "[RANDOM]") => {
                i += 1;
                Command::RandomDirection
            }
            "[IS DIRECTION TO MOVE]" => Command::FaceMovement(d.integer(0)? != 0),
            "[SAY SPEECH]" => Command::Speech(d.first()?.to_owned()),
            "[SET WIDTH]" => Command::Width(d.numbers()?),
            "[SET PASSTYPE]" => Command::PassType(d.first()?.to_owned()),
            "[CHANGE ATTACKINFO]" => Command::ChangeAttack(d.first()?.to_owned()),
            "[FLASH SCREEN]" => Command::Flash(d.numbers()?),
            "[SET DIRECTION]" => Command::Direction(match next(fields, &mut i)?.tag.as_str() {
                "[LEFT]" => Some(false),
                "[RIGHT]" => Some(true),
                "[REVERSE]" => None,
                v => bail!("unsupported ACT direction {v}"),
            }),
            "[SET USE HOMING]" => Command::Homing(if d.values.is_empty() {
                switch(next(fields, &mut i)?)?
            } else {
                d.integer(0)? != 0
            }),
            "[SET TEAM]" => Command::Team(d.integer(0)?),
            "[SHAKING]" => Command::Shake(d.numbers()?),
            "[DESTROY]" => Command::Destroy,
            "[SET FRAME]" => Command::Frame(d.integer(0)?),
            "[SET SPEED]" => speed(fields, &mut i)?,
            "[TRIGGER]" if fields.get(i).is_some_and(|d| d.tag == "[RESET]") => {
                i += 1;
                Command::ResetTrigger(d.integer(0)?.try_into()?)
            }
            "[TRIGGER]" => {
                Command::Trigger(d.integer(0)?.try_into()?, switch(next(fields, &mut i)?)?)
            }
            "[SET ACTION]" => {
                let value = next(fields, &mut i)?;
                let action = match value.tag.as_str() {
                    "[CUSTOM]" if value.values.is_empty() => {
                        let range = next(fields, &mut i)?;
                        if range.tag == "[RANDOM SELECT]" {
                            ensure!(
                                !range.values.is_empty()
                                    && next(fields, &mut i)?.tag == "[/RANDOM SELECT]",
                                "invalid ACT action choices"
                            );
                            Command::SelectCustom(
                                (0..range.values.len())
                                    .map(|i| Ok(range.integer(i)?.try_into()?))
                                    .collect::<Result<_>>()?,
                            )
                        } else {
                            ensure!(range.tag == "[RANDOM]", "unknown ACT action selector");
                            let bounds = range.numbers()?;
                            ensure!(
                                bounds[0] >= 0 && bounds[0] <= bounds[1],
                                "invalid random action"
                            );
                            Command::RandomCustom(bounds)
                        }
                    }
                    "[CUSTOM]" => {
                        Command::SetAction(ActionTarget::Custom(value.integer(0)?.try_into()?))
                    }
                    "[STAND]" => Command::SetAction(ActionTarget::Stand),
                    _ => bail!("{}: unsupported ACT action {}", value.line, value.tag),
                };
                match (next(fields, &mut i)?.tag.as_str(), action) {
                    ("[NOW]", a) => a,
                    ("[END]", Command::SetAction(target)) => Command::AtEnd(target),
                    _ => bail!("unsupported delayed action"),
                }
            }
            "[ATTACKRECT]" => {
                let operation = next(fields, &mut i)?;
                Command::AttackRect(if operation.tag == "[RESET]" {
                    None
                } else {
                    Some(switch(operation)?)
                })
            }
            "[CREATE PASSIVEOBJECT]" => Command::Create(create(fields, &mut i)?),
            "[PARTICLE]" => Command::Particle(
                d.first()?.to_owned(),
                [d.integer(1)?, d.integer(2)?, d.integer(3)?],
            ),
            "[RESTORE]" => {
                let value = next(fields, &mut i)?;
                ensure!(value.tag == "[HP]", "unsupported restore target");
                let percent = fields.get(i).is_some_and(|v| v.tag == "[%]");
                if percent {
                    i += 1;
                }
                Command::Restore(value.integer(0)?, percent)
            }
            _ => bail!("{}: unsupported ACT behavior {}", d.line, d.tag),
        });
    }
    Ok(result)
}
pub struct SubAnimation {
    pub path: String,
    pub frame: i32,
    pub layer: i32,
}
/// AF438C 的 MOTION 声明可独立构造初始画面，行为执行仍必须完整编译触发器与行为表。
pub struct Motion {
    pub sub: Vec<SubAnimation>,
    speech: Vec<(String, i32, i32)>,
    sounds: Vec<(String, i32)>,
}
impl Motion {
    /// 通用动作执行器和场景预载共用同一个附件、声音和台词读取器。
    pub fn parse(doc: &ActionDocument) -> Result<Self> {
        let mut speech = Vec::new();
        let mut sub = Vec::new();
        let mut sounds = Vec::new();
        for d in &doc.motion {
            match d.tag.as_str() {
                "[BASE ANI]" | "[/SOUND]" | "[/SUB ANI]" => {}
                "[SUB ANI]" => {
                    let n = 3;
                    ensure!(
                        d.values.len().is_multiple_of(n),
                        "incomplete ACT sub animation"
                    );
                    for i in (0..d.values.len()).step_by(n) {
                        sub.push(SubAnimation {
                            path: d.values[i].clone(),
                            frame: d.integer(i + 1)?,
                            layer: d.integer(i + 2)?,
                        });
                    }
                }
                "[/SPEECH]" => {}
                "[SPEECH]" => {
                    ensure!(d.values.len().is_multiple_of(3), "incomplete ACT speech");
                    for i in (0..d.values.len()).step_by(3) {
                        speech.push((d.values[i].clone(), d.integer(i + 1)?, d.integer(i + 2)?));
                    }
                }
                "[SOUND]" => {
                    ensure!(d.values.len().is_multiple_of(2), "missing sound frame");
                    for i in (0..d.values.len()).step_by(2) {
                        sounds.push((d.values[i].clone(), d.integer(i + 1)?));
                    }
                }
                _ => bail!("{}: unsupported ACT motion {}", d.line, d.tag),
            }
        }
        Ok(Self {
            speech,
            sub,
            sounds,
        })
    }
}
pub struct Program {
    pub default_attack: Option<String>,
    pub auto_end: Option<bool>,
    speech: Vec<(String, i32, i32)>,
    pub sub: Vec<SubAnimation>,
    triggers: Vec<Trigger>,
    behaviors: Vec<Vec<Command>>,
    sounds: Vec<(String, i32)>,
}
impl Program {
    /// 由资源所有者预装行为中声明的 ATK；运行中的实例不重复解包。
    pub fn attack_paths(&self) -> impl Iterator<Item = &str> {
        self.behaviors.iter().flatten().filter_map(|c| {
            if let Command::ChangeAttack(name) = c {
                Some(name.as_str())
            } else {
                None
            }
        })
    }
    /// 检查所有列表下标，不能在错误跳转时执行另一项。
    pub fn compile(doc: &ActionDocument) -> Result<Self> {
        let triggers = doc
            .triggers
            .iter()
            .map(|v| Trigger::parse(v))
            .collect::<Result<Vec<_>>>()?;
        let behaviors = doc
            .behaviors
            .iter()
            .map(|v| behavior(v))
            .collect::<Result<Vec<_>>>()?;
        for t in &triggers {
            ensure!(
                t.behaviors.iter().flatten().all(|&i| i < behaviors.len()),
                "invalid behavior index"
            );
        }
        for c in behaviors.iter().flatten() {
            if let Command::Trigger(index, _) | Command::ResetTrigger(index) = c {
                ensure!(*index < triggers.len(), "invalid trigger index");
            }
        }
        let Motion {
            speech,
            sub,
            sounds,
        } = Motion::parse(doc)?;
        let mut default_attack = None;
        let mut auto_end = None;
        for d in &doc.other {
            if d.tag == "[AUTOEND]" {
                // AF4D3B..AF4D82 同时写值和声明存在标记，显式零也要覆盖构造参数。
                auto_end = Some(d.integer(0)? == 1);
                continue;
            }
            ensure!(
                d.tag == "[DEFAULT ATTACKINFO]",
                "{}: unsupported ACT outer {}",
                d.line,
                d.tag
            );
            default_attack = Some(d.first()?.to_owned());
        }
        Ok(Self {
            default_attack,
            auto_end,
            speech,
            sub,
            triggers,
            behaviors,
            sounds,
        })
    }
}
#[derive(Default)]
pub struct State {
    timers: Vec<(bool, usize, i32)>,
}
impl State {
    /// 切换动作时每一条触发器得到新的执行次数与启用时刻。
    pub fn new(program: &Program, now: i32) -> Self {
        Self {
            timers: program
                .triggers
                .iter()
                .map(|v| (!v.disabled, 0, now))
                .collect(),
        }
    }
    /// 按声明顺序检查，前一行为对后续触发器的开关在同一帧生效。
    pub fn dispatch(
        &mut self,
        p: &Program,
        event: Event,
        now: i32,
        vars: &mut BTreeMap<String, i32>,
        random: &mut SeededRandom,
        subject: &Subject,
    ) -> Vec<Command> {
        let frame = subject.frame;
        let mut out = Vec::new();
        if let Event::Frame(_) = event {
            for (text, at, probability) in &p.speech {
                if frame == *at
                    && (*probability >= 100 || ((random.next_value() % 100) as i32) < *probability)
                {
                    out.push(Command::Speech(text.clone()));
                }
            }
            for (sound, at) in &p.sounds {
                if frame == *at {
                    out.push(Command::Sound(sound.clone()));
                }
            }
        }
        for (i, t) in p.triggers.iter().enumerate() {
            let (enabled, count, last) = self.timers[i];
            if !enabled
                || !t.tests.iter().all(|v| v.matches(vars, now))
                || !t.matches(event, frame)
                || t.limit.is_some_and(|n| n > 0 && n <= count)
                || t.interval.is_some_and(|ms| now.wrapping_sub(last) < ms)
            {
                continue;
            }
            let matched = t.checks.iter().all(|test| test.test(subject, random));
            if !t.checked.as_ref().map_or(matched, |(op, n)| {
                compare(i64::from(matched), op, (*n).into())
            }) {
                continue;
            }
            self.timers[i] = (enabled, count + 1, now);
            for choices in &t.behaviors {
                let index = choices[if choices.len() == 1 {
                    0
                } else {
                    random.next_value() as usize % choices.len()
                }];
                for command in &p.behaviors[index] {
                    if let Command::Assign(key, value) = command {
                        if let Some(n) = value.value(vars, now) {
                            vars.insert(key.clone(), n);
                        }
                    } else if let Command::SelectCustom(options) = command {
                        out.push(Command::SetAction(ActionTarget::Custom(
                            options[random.next_value() as usize % options.len()],
                        )));
                        return out;
                    } else if let Command::RandomCustom([lo, hi]) = command {
                        out.push(Command::SetAction(ActionTarget::Custom(
                            *lo as usize
                                + random.next_value() as usize % (*hi as usize - *lo as usize + 1),
                        )));
                        return out;
                    } else if let Command::ResetTrigger(n) = command {
                        self.timers[*n] = (!p.triggers[*n].disabled, 0, now);
                    } else if let Command::Trigger(n, enable) = command {
                        self.timers[*n].0 = *enable;
                        self.timers[*n].2 = now;
                    } else {
                        out.push(command.clone());
                        // 立即换动作或销毁后，不再改写旧触发器、共享变量和随机序列。
                        if matches!(command, Command::Destroy | Command::SetAction(_)) {
                            return out;
                        }
                    }
                }
            }
        }
        out
    }
}
