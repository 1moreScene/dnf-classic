//! ACT 触发器按实例记录开关、次数与时间。未知条件不能当作无条件成立。
mod color;
pub use color::{ColorChange, ColorEffect};
mod reader;
#[cfg(test)]
mod playback_tests;
pub use reader::{Message, playback_document};
use reader::Reader;
mod trigger;
pub(crate) use trigger::{FrameTriggers,TriggerAction,TriggerOverrides};
pub use trigger::{TriggerScene, TriggerSlot};
mod force;
mod placement;
pub use force::{ForcePosition, PositionBinding};
pub mod appendage;
mod draw_change;
pub use draw_change::DrawGate;
pub(crate) use draw_change::DrawChanges;
pub use appendage::Appendage;
pub use placement::{JumpOut, Placement, SpawnSummon, Summon};
mod selection;
use crate::random::SeededRandom;
use anyhow::{Context, Result, bail, ensure};
use dnf_pvf::{action::ActionDocument, passive_object::Declaration};
pub use selection::{Candidate, DamageSource, Identity, Key, Kind, Subject};
use selection::{Selector, Step};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Destroy,
    Enter,
    Exit,
    Frame(usize),
    Tick,
    AttackSuccess,
    Damage,
    MoveCollision(Option<usize>),
    End,
}
#[derive(Clone, Debug)]
pub struct Create {
    /// 4FA44E 的归属和 4FA528 的本机网络号可以属于不同角色。
    pub parent: Option<Identity>,
    pub controller: Option<Identity>,
    pub master: Option<Key>,
    pub target_team: bool,
    pub index: u32,
    pub level: i32,
    pub position: [i32; 3],
    pub coordinates: Option<[Number; 3]>,
    pub particle: String,
    pub base_position: bool,
    pub warning: Option<[i32; 4]>,
    pub warning_parameters: Option<[Number; 4]>,
    pub creator_right: bool,
    pub no_effect: bool,
    pub choices: Vec<u32>,
    pub object_z: bool,
    pub map_position: bool,
    pub my_direction: bool,
    pub direction: Option<dnf_protocol::peer::ObjectDirection>,
}
impl Create {
    /// AE3840 → BD7B40 查询失败返回空指针，AEB9B3 在放置和发包前选择无运动分支。
    /// 只处理归档目录未命中，存在的 PTL 仍由后续消费者读取和校验。
    pub(crate) fn check_particle(&mut self, pvf: &dnf_pvf::Archive, owner: &str) -> Result<()> {
        if !self.particle.is_empty()
            && let Ok(path) = dnf_pvf::passive_object::relative(owner, &self.particle)
            && let Err(error) = pvf.find(&path)
        {
            self.particle.clear();
            return Err(error);
        }
        Ok(())
    }

    /// AEB9B3、AEBB18 解析当前接收者的坐标和方向。怪物与被动对象共用同一套基准点。
    pub(crate) fn place(&mut self, me: Candidate, target: Candidate, creator: Candidate) {
        if self.level == -1 {
            self.level = target.level
        }
        let facing = self.direction.unwrap_or_else(|| {
            (if self.my_direction {
                me.right
            } else {
                target.right
            })
            .into()
        });
        self.direction = Some(facing);
        // AEB9B3 无 PTL 与 AEBB18 带 PTL 的基准点和 Z 叠加规则不同。
        if !self.map_position {
            let ptl = !self.particle.is_empty();
            let origin = if ptl && self.base_position {
                me
            } else {
                target
            };
            if !(if ptl {
                origin.right
            } else {
                facing.offset_right()
            }) {
                self.position[0] = self.position[0].wrapping_neg();
            }
            for k in 0..3 {
                if k < 2 || ptl || self.object_z {
                    self.position[k] = self.position[k].wrapping_add(origin.position[k]);
                }
            }
        }
        self.map_position = true;
        self.object_z = false;
        if !self.particle.is_empty() {
            // 4FB627、4FB66B 对带 PTL 的创建先把 4 换成创建者朝向，然后只区分是否为 1。
            if self.warning.is_none() {
                let right = if facing == dnf_protocol::peer::ObjectDirection::Neutral {
                    creator.right
                } else {
                    facing.offset_right()
                };
                self.direction = Some(right.into());
            }
        }
    }
}
/// AF6A4E、AF6D0D 读取的是动作种类和额外动作下标，状态基数由接收对象提供。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTarget {
    Stand,
    Custom(usize),
}
/// AF7F14 依次读取持续时间、半径、队伍、数值类型、基准、增减量及间隔。
#[derive(Clone, Copy, Debug)]
pub struct HpAura {
    pub duration:i32, pub radius:i32, pub team:i32, pub percent:bool,
    pub maximum:bool, pub amount:i32, pub period:i32,
}
#[derive(Clone, Debug)]
pub enum Command {
    Category(usize, bool),
    Overturn,
    HpAura(HpAura),
    CurseAura([i32; 4]),
    IceAura([i32; 3]),
    PartyTarget([i32; 2]),
    RandomTarget,
    SelectedTarget(Key),
    FaceTarget(bool),
    DamageCheck(i32),
    Knockback,
    Casting([i32;2]),
    Destroy,
    /// AFD5A0 在本地执行前向对端广播所选对象。
    Notify(usize, usize, Vec<Identity>),
    Wind([i32; 5]),
    MonsterCreation(usize),
    SendBehavior(Number),
    AttackAction(Number, bool),
    Message(Message),
    HoldDownAnimation,
    Camouflage(bool, i32),
    LimitControl(i32),
    Grabable(bool),
    AddLayer([Number; 4]),
    RemoveLayer(i32),
    SetColor([i32; 3]),
    ZAcceleration(Number),
    AppendHit([Number; 3]),
    /// 跨对象执行需要保留接收方的身份、方向及动作发生时的坐标。
    Directed(Candidate, Box<Command>),
    Frame(i32),
    SetAction(ActionTarget),
    AttackRect(Option<bool>),
    DamageBox(Option<bool>),
    Appendage(Appendage),
    Hold,
    Down {
        direction: i32,
        phase: i32,
        kind: i32,
        values: [Number; 2],
    },
    DamageState([i32; 5]),
    ClearForce,
    Force(ForcePosition),
    ForcedPosition([i32; 3]),
    Speed([Option<Number>; 3], bool),
    SetHp(Number),
    Restore(i32, bool),
    RestoreMp(i32, bool),
    Summon(Summon),
    SpawnSummon(SpawnSummon),
    Teleport(Placement),
    MoveTo([i32; 3]),
    Particle(String, [i32; 3]),
    AttachedParticle(String),
    /// OBJ 4ABEE3 从所属对象取三轴位置，原偏移不随朝向翻转。
    FollowingParticle(String, [i32; 3]),
    GasParticle(String),
    StopSound,
    /// +118 和 +11C 对同一个对象声组分别播放和停止，不能停掉末击所在的普通声道。
    MotionSound(i32, Option<String>),
    Sound(String),
    Create(Create),
    Trigger(TriggerSlot, Option<bool>),
    Shake([i32; 2]),
    Direction(Option<bool>),
    DirectionFromSource(bool),
    DirectionToTarget,
    Speech(String),
    Width([i32; 2]),
    PassType(String),
    AtEnd(ActionTarget),
    RandomDirection,
    Flash([i32; 7]),
    ChangeAttack(String),
    ChangeActionFile(TriggerAction, String),
    FaceMovement(bool),
    Assign(String, Expression),
    RandomCustom([i32; 2]),
    SelectCustom(Vec<usize>),
    Team(i32),
    ColorChange(ColorChange),
    Outline(Option<[i32; 4]>),
    ActiveStatus(crate::attack::AttackActiveStatus),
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
/// 按 58C700 和 58C7A0 统一检查 ACT 的速度与整数关系，包括存档中反写的运算符。
fn compare<T: PartialOrd>(a: T, op: &str, b: T) -> bool {
    match op {
        "[=]" => a == b,
        "[>=]" | "[=>]" => a >= b,
        "[<=]" | "[=<]" => a <= b,
        "[<]" => a < b,
        "[>]" => a > b,
        "[!=]" | "[><]" | "[<>]" | "[=!]" => a != b,
        _ => false,
    }
}
impl Comparison {
    /// IF 内使用整数比较，保留旧脚本的 => 拼法。
    fn matches(&self, vars: &BTreeMap<String, i32>, now: i32) -> bool {
        let (Some(a), Some(b)) = (self.0.value(vars, now), self.2.value(vars, now)) else {
            return false;
        };
        compare(a, &self.1, b)
    }
}
#[derive(Default)]
struct Trigger {
    implicit_proc: bool,
    event: Option<Event>,
    self_destroy: bool,
    frames: Option<[i32; 2]>,
    limit: Option<usize>,
    disabled: bool,
    tests: Vec<Comparison>,
    steps: Vec<Step>,
}
/// 读取紧邻的子指令，保留声明行用于定位错误。
fn next<'a>(fields: &'a [Declaration], i: &mut usize) -> Result<&'a Declaration> {
    let d = fields.get(*i).with_context(|| match fields.last() {
        Some(last) => format!("{}: incomplete ACT instruction after {}", last.line, last.tag),
        None => "incomplete ACT instruction".to_owned(),
    })?;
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
    /// FRAME、LIMIT 与事件分别限制同一段 DO BEHAVIOR。
    fn parse(fields: &[Declaration], reader: Reader) -> Result<Self> {
        Self::parse_with_proc(fields, reader, false)
    }

    /// AE5175 先检查来源的 +128。只有拥有独立处理动作的调用方才可执行 DO PROC BEHAVIOR。
    fn parse_with_proc(fields: &[Declaration], reader: Reader, proc_available: bool) -> Result<Self> {
        let mut t = Self::default();
        let mut i = 0;
        while i < fields.len() {
            let d = next(fields, &mut i)?;
            match d.tag.as_str() {
                "[ENABLE]" => t.disabled = !switch(next(fields, &mut i)?)?,
                "[LIMIT]" => t.limit = Some(d.integer(0)?.try_into()?),
                "[FRAME]" => t.frames = Some(d.numbers()?),
                // AFAE89 读取四个参数，AFAF09 跳过 AFC1B9，不提交检查。
                "[CHECK AREA]" => {
                    ensure!(reader == Reader::Playback || d.values.len() == 4, "{}: expected four [CHECK AREA] parameters", d.line);
                    let _: [i32; 4] = d.numbers()?;
                }
                "[CHECKUP]" | "[/CHECKUP]" => {}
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
                "[ON DESTROY ME]" => {
                    t.event = Some(Event::Destroy);
                    t.self_destroy = true;
                }
                "[ON END ACTION]" => t.event = Some(Event::Exit),
                // AFFF36..AFFF55 的转换结果不参与判断，B00680 直接返回成功。
                "[IS END MAP]" => {}
                "[ON SET ACTION]" => t.event = Some(Event::Enter),
                "[ON ATTACKSUCCESS]" => t.event = Some(Event::AttackSuccess),
                "[ON MOVE COLLISION]" => t.event = Some(Event::MoveCollision(None)),
                // AFBE53 的 2Fh 只有一个整数，AE74E6 选择被阻挡的轴。
                "[AXIS INDEX]" => {
                    ensure!(matches!(t.event, Some(Event::MoveCollision(_))), "AXIS INDEX outside ON MOVE COLLISION");
                    let [axis] = d.numbers()?;
                    if (0..=2).contains(&axis) {
                        t.event = Some(Event::MoveCollision(Some(axis as usize)));
                    }
                }
                "[ON DAMAGE]" => t.event = Some(Event::Damage),
                "[DO BEHAVIOR]" | "[DIRECT DO BEHAVIOR]" | "[DO PROC BEHAVIOR]" => {
                    // AFC153 仍要读选择器，裸行为号之后遇到组尾时本条不提交。
                    if reader == Reader::Playback && i == fields.len() && !d.values.is_empty() {
                        break;
                    }
                    let target = next(fields, &mut i)?;
                    if reader == Reader::Playback
                        && !matches!(
                            target.tag.as_str(),
                            "[ME]"
                                | "[LAST ATTACKER]"
                                | "[LAST ATTACKSUCCESS]"
                                | "[CHARACTER ATTACKSUCCESS]"
                                | "[SUMMON MASTER]"
                                | "[TARGET]"
                                | "[CHECKUP OBJECT]"
                                | "[LOAD TARGET]"
                        )
                    {
                        break; // AFC153 → AFC3A3
                    }
                    let selector = Selector::parse(target, false)?;
                    if reader == Reader::Playback
                        && matches!(selector, Selector::Load(_))
                        && target.values.len() < 2
                    {
                        break;
                    }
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
                        vec![
                            target
                                .integer(usize::from(matches!(selector, Selector::Load(_))))?
                                .try_into()?,
                        ]
                    };
                    // AE5175 只向 +114 返回的独立 proc action 派发。当前 OBJ 只安装基本、额外和末动作。
                    if d.tag != "[DO PROC BEHAVIOR]" || proc_available {
                        t.steps.push(Step::Behavior(selector, choices));
                    }
                }
                "[WHICH]" if reader.ends_selection(fields.get(i)) => break,
                tag if reader.ends_group(tag, false) => break,
                _ => t.steps.push(Step::parse(d, fields, &mut i, reader)?),
            }
        }
        ensure!(
            t.event == Some(Event::Destroy)
                || !t
                    .steps
                    .iter()
                    .any(|s| matches!(s, Step::Which(Selector::Destroyed))),
            "DESTROY OBJECT outside destroy event"
        );
        ensure!(
            t.event == Some(Event::Damage) || !t.steps.iter().any(|s| matches!(s, Step::Damage(_))),
            "damage check outside ON DAMAGE"
        );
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
            // AE73FD 默认允许 X 和 Y。普通 OBJ 未细分平面阻挡轴时保留原平面事件。
            Some(Event::MoveCollision(None)) => matches!(event, Event::MoveCollision(None | Some(0 | 1))),
            Some(expected) => expected == event,
            None if self.frames.is_some() => matches!(event, Event::Frame(_)),
            // AE5320、AE5B70 允许没有 ON 标签的独立处理动作参与，AE5820 则要求显式命中标签。
            None => event == Event::Tick || self.implicit_proc && matches!(event, Event::Damage | Event::Destroy),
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
    /// 对端核对创建参数的取值范围，不因本地随机序列不同而重新决定控制端的选择。
    pub(crate) fn contains(&self, value: i32) -> bool {
        match self {
            Self::Fixed(n) => *n == value,
            Self::Range(a, b) => (*a.min(b)..=*a.max(b)).contains(&value),
            Self::Choice(list) => list.contains(&value),
        }
    }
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
                    "{}: missing end of ACT random list before {}", current.line, current.tag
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
fn create(fields: &[Declaration], i: &mut usize, reader: Reader) -> Result<Create> {
    let (mut index, mut level, mut position) = (None, None, None);
    let (mut map_position, mut my_direction, mut direction) = (false, false, None);
    let mut base_position = false;
    let mut warning_parameters = None;
    let mut no_effect = false;
    let mut particle = String::new();
    let mut choices = Vec::new();
    let mut object_z = false;
    let mut target_team = false;
    loop {
        let d = next(fields, i)?;
        match d.tag.as_str() {
            "[INDEX]" if d.values.is_empty() => {
                let list = next(fields, i)?;
                // AF506A → AF3E80 按数值操作数读取 INDEX，AF4189…AF41B1 包含区间两端。
                if list.tag == "[RANDOM]" {
                    let [a,b] = list.numbers()?;
                    let (lo, hi) = (u16::try_from(a.min(b))?, u16::try_from(a.max(b))?);
                    choices.extend((lo..=hi).map(u32::from));
                    index = Some(choices[0]);
                    continue;
                }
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
            "[USE TARGET TEAM]" => target_team = true,
            "[LEVEL]" => level = Some(d.integer(0)?),
            "[POS]" => position = Some(vector(d, fields, i)?),
            "[PARTICLE FILENAME]" => particle = d.first()?.to_owned(),
            "[USE MAP POS]" => map_position = true,
            "[USE MY BASEPOS]" => base_position = true,
            "[NO EFFECT]" => no_effect = true,
            "[WARNING MARK]" => warning_parameters = Some(vector(d, fields, i)?),
            "[USE MY DIRECTION]" => my_direction = true,
            "[FIX DIRECTION]" => {
                direction = match next(fields, i)?.tag.as_str() {
                    "[RIGHT]" => Some(dnf_protocol::peer::ObjectDirection::Right),
                    "[LEFT]" => Some(dnf_protocol::peer::ObjectDirection::Left),
                    "[NEUTRAL]" => Some(dnf_protocol::peer::ObjectDirection::Neutral),
                    "[RANDOM]" => Some(dnf_protocol::peer::ObjectDirection::Random),
                    _ => bail!("invalid fixed direction"),
                }
            }
            "[/CREATE PASSIVEOBJECT]" => break,
            _ if reader == Reader::Playback => continue, // AF5379
            _ => bail!("{}: unsupported ACT creation parameter {}", d.line, d.tag),
        }
    }
    Ok(Create {
        parent: None,
        controller: None,
        master: None,
        target_team,
        base_position,
        warning: None,
        warning_parameters,
        creator_right: true,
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
fn speed(fields: &[Declaration], i: &mut usize, reader: Reader) -> Result<Command> {
    let mut values = [None, None, None];
    let mut mirror = false;
    // AF6012 在文件尾也提交已经读到的轴。
    while reader == Reader::Strict || *i < fields.len() {
        let d = next(fields, i)?;
        match d.tag.as_str() {
            "[X AXIS]" | "[Y AXIS]" | "[Z AXIS]" => {
                let axis = match d.tag.as_str() { "[X AXIS]" => 0, "[Y AXIS]" => 1, _ => 2 };
                // AF3F64 读到首个非整数即交还外层。AF5FFD 继续扫描后面的轴。
                let number = if reader == Reader::Playback && d.values.is_empty()
                    && let Some(list) = fields.get(*i).filter(|v| v.tag == "[RANDOM SELECT]")
                {
                    ensure!(!list.values.is_empty(), "empty ACT speed choices");
                    *i += 1;
                    Number::Choice((0..list.values.len()).map(|n| list.integer(n)).collect::<Result<_>>()?)
                } else {
                    let [n] = vector(d, fields, i)?;
                    n
                };
                values[axis] = Some(number);
            }
            "[USE MY DIRECTION]" => mirror = true,
            "[NOT USE DIRECTION]" => mirror = false,
            "[/SET SPEED]" => break,
            _ if reader == Reader::Playback => continue, // AF5FFD
            _ => bail!("{}: unsupported ACT speed {}", d.line, d.tag),
        }
    }
    Ok(Command::Speed(values, mirror))
}
/// 行为表条目只在完整解析后才交给运行时，防止残缺正文提前生成子对象。
fn behavior(fields: &[Declaration], reader: Reader) -> Result<Vec<Command>> {
    Ok(read_behavior(fields, reader)?.0)
}
/// AFA50D 提交指令后，外层从已消费标签的下一项继续扫描。
fn read_behavior(fields: &[Declaration], reader: Reader) -> Result<(Vec<Command>, usize)> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < fields.len() {
        let d = next(fields, &mut i)?;
        result.push(match d.tag.as_str() {
            "[/BEHAVIOR]" if reader == Reader::Playback => break,
            "[ACTIVE STATUS]" => {
                let kind = crate::character::active_status::ActiveStatus::ALL
                    .into_iter()
                    .find(|k| Some(k.name()) == d.values.first().map(String::as_str))
                    .context("unknown ACT status")?;
                ensure!(
                    d.values.len() == 4 + kind.parameter_count(),
                    "invalid ACT status parameters"
                );
                Command::ActiveStatus(crate::attack::AttackActiveStatus {
                    status: kind as i32,
                    probability: d.integer(1)? as f32,
                    level: d.integer(2)?,
                    duration: d.integer(3)?,
                    parameters: (4..d.values.len())
                        .map(|j| d.integer(j))
                        .collect::<Result<_>>()?,
                })
            }
            "[SET Z ACCEL]" => {
                let [value] = vector(d, fields, &mut i)?;
                Command::ZAcceleration(value)
            }
            // AF8DE2、AF15FB：只有一开启 +52C，+30C 查询同一字段。
            "[ADD LAYER]" => Command::AddLayer(vector(d, fields, &mut i)?),
            "[REMOVE LAYER]" => Command::RemoveLayer(d.integer(0)?),
            "[SET GRABABLE]" => Command::Grabable(d.integer(0)?==1),
            "[SET COLOR]" => Command::SetColor(d.numbers()?),
            "[SET HOLD DOWNANI]" => Command::HoldDownAnimation,
            "[CAMOUFLAGE]" => {
                let [on, duration] = d.numbers()?;
                Command::Camouflage(on == 1, duration)
            }
            "[MUCU LIMIT CONTROL]" => Command::LimitControl(d.integer(0)?),
            "[SEND MESSAGE]" => Command::Message(Message::parse(next(fields, &mut i)?)?),
            // AEF05A、AF1169 转换的是动作来源。被动对象不持有活动对象施法条或怪物的 AI 目标。
            "[CASTING]" => Command::Casting(d.numbers()?),
            // AFA1B2 读数后在 AFA206 释放临时指令，没有调用 AFCF20。
            "[CHARACTER COOLTIME RESET]" => {
                ensure!(reader == Reader::Playback || d.values.len() == 1, "{}: expected one [CHARACTER COOLTIME RESET] parameter", d.line);
                d.integer(0)?;
                continue;
            }
            "[CURSE APPENDAGE]" => Command::CurseAura(d.numbers()?),
            "[SET RANDOM TARGET]" => Command::RandomTarget,
            "[CHANGE DIRECTION BY TARGET]" => Command::FaceTarget(d.integer(0)? != 0),
            "[SET DAMAGE CHECK]" => Command::DamageCheck(if d.integer(0)? == 1 { d.integer(1)? } else { 0 }),
            // AF910E 遇到下一标签返回零且保留游标。严格入口仍报告缺少第二项。
            "[SET PARTY TARGET]" if reader == Reader::Playback && d.values.len() == 1 => {
                Command::PartyTarget([d.integer(0)?, 0])
            }
            "[SET PARTY TARGET]" => Command::PartyTarget(d.numbers()?),
            "[ICE APPENDAGE]" => Command::IceAura(d.numbers()?),
            "[SET OUTLINE]" => {
                let [enabled, r, g, b, width] = d.numbers()?;
                Command::Outline((enabled == 1).then_some([r, g, b, width]))
            }
            "[COLOR CHANGE EFFECT]" => Command::ColorChange(ColorChange::parse(fields, &mut i)?),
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
            "[CHANGE ACTION FILE]" => {
                // AF991A…AF9B38 的行为 31h，仅受击、攻击和自定义动作读取下标。
                let a = next(fields, &mut i)?;
                let slot = match a.tag.as_str() {
                    "[STAY]" => TriggerAction::Stay,
                    "[MOVE]" => TriggerAction::Move,
                    "[SIT]" => TriggerAction::Sit,
                    "[DAMAGE]" => TriggerAction::Damage(a.integer(0)?.try_into()?),
                    "[DOWN]" => TriggerAction::Down,
                    "[OVERTURN]" => TriggerAction::Overturn,
                    "[JUMP]" => TriggerAction::Jump,
                    "[JUMPATTACK]" => TriggerAction::JumpAttack,
                    "[ATTACK]" => TriggerAction::Attack(a.integer(0)?.try_into()?),
                    "[CUSTOM]" => TriggerAction::Custom(a.integer(0)?.try_into()?),
                    // AF9ABA 对未知动作槽结束本组，不改写之前已提交的动作。
                    "[MOVEBACK]" if reader == Reader::Playback => break,
                    tag => bail!("invalid action slot {tag}"),
                };
                let indexed = matches!(
                    slot,
                    TriggerAction::Damage(_) | TriggerAction::Attack(_) | TriggerAction::Custom(_)
                );
                ensure!(
                    a.values.len() == 1 + usize::from(indexed),
                    "invalid action file arguments"
                );
                Command::ChangeActionFile(slot, a.values[usize::from(indexed)].clone())
            }
            "[WIND APPENDAGE]" => Command::Wind(d.numbers()?),
            "[FLASH SCREEN]" => Command::Flash(d.numbers()?),
            // AF7065 调用 899580；遇到子标签时返回零且不吃掉该标签，外层再按未知标签结束本组。
            "[ADD CATEGORY]" | "[REMOVE CATEGORY]" if reader == Reader::Playback && d.values.is_empty() => Command::Category(0, d.tag == "[ADD CATEGORY]"),
            "[ADD CATEGORY]" | "[REMOVE CATEGORY]" => Command::Category(d.integer(0)?.try_into()?, d.tag=="[ADD CATEGORY]"),
            "[SET OVERTURN]" => Command::Overturn,
            "[HP APPENDAGE]" => {
                let [duration,radius] = d.numbers()?;
                let team = match next(fields,&mut i)?.tag.as_str(){
                    "[MY TEAM]"=>0, "[ENEMY TEAM]"=>1,"[ALL]"=>2, t=>bail!("invalid HP APPENDAGE team {t}"),
                };
                let percent=next(fields,&mut i)?.tag=="[%]";
                let base=next(fields,&mut i)?;
                let maximum=base.tag=="[HP MAX]";
                let [amount,period]=base.numbers()?;
                ensure!(next(fields,&mut i)?.tag=="[/HP APPENDAGE]", "missing HP APPENDAGE end");
                Command::HpAura(HpAura{duration,radius,team,percent,maximum,amount,period})
            }
            "[SET HP]" => {
                let [value] = vector(d, fields, &mut i)?;
                Command::SetHp(value)
            }
            "[SET DIRECTION]" => match next(fields, &mut i)?.tag.as_str() {
                "[LEFT]" => Command::Direction(Some(false)),
                "[RIGHT]" => Command::Direction(Some(true)),
                "[REVERSE]" => Command::Direction(None),
                "[TO TARGET]" => Command::DirectionToTarget,
                // AF6871 只识别 TO TARGET，单独 TARGET 没有写入方向指令。
                "[TARGET]" => continue,
                "[MY DIRECTION]" => Command::DirectionFromSource(false),
                "[MY OPPOSITE DIRECTION]" => Command::DirectionFromSource(true),
                v => bail!("unsupported ACT direction {v}"),
            },
            "[SET TEAM]" => Command::Team(d.integer(0)?),
            "[SHAKING]" => Command::Shake(d.numbers()?),
            "[DESTROY]" => Command::Destroy,
            "[SET FRAME]" => Command::Frame(d.integer(0)?),
            "[SET SPEED]" => speed(fields, &mut i, reader)?,
            "[TRIGGER]" => {
                let Some(command) = TriggerSlot::command(d, fields, &mut i, reader)? else { break };
                command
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
                    "[DAMAGE]" => Command::Knockback,
                    "[PATTERN]" if reader == Reader::Playback => break,
                    // AF6CF1 仅取一个标量，随后 89ADB0 跳过下一个标签前的剩余整数。
                    "[ATTACK]" if reader == Reader::Playback && !value.values.is_empty() => {
                        Command::AttackAction(Number::Fixed(value.integer(0)?), false)
                    }
                    "[ATTACK]" => {
                        let [number] = vector(value, fields, &mut i)?;
                        Command::AttackAction(number, false)
                    }
                    "[STAND]" => Command::SetAction(ActionTarget::Stand),
                    "[HOLD]" => Command::Hold,
                    "[DOWN]" => {
                        // AF6AAE、AED65A。DEFAULT 在状态四的参数中写四，受体保持原朝向。
                        let side = next(fields, &mut i)?;
                        let direction = match side.tag.as_str() {
                            "[DEFAULT]" => 4,
                            "[LEFT]" => 0,
                            "[RIGHT]" => 1,
                            _ => bail!("invalid DOWN direction {}", side.tag),
                        };
                        let phase = side.integer(0)?;
                        ensure!((0..=2).contains(&phase), "invalid DOWN phase {phase}");
                        let force = next(fields, &mut i)?;
                        let kind = match force.tag.as_str() {
                            "[FORCE]" => 1,
                            "[BOUNCE]" => 3,
                            "[VALUE]" => 0,
                            _ => bail!("invalid DOWN operation {}", force.tag),
                        };
                        Command::Down {
                            direction,
                            phase,
                            kind,
                            values: vector(force, fields, &mut i)?,
                        }
                    }
                    _ => bail!("{}: unsupported ACT action {}", value.line, value.tag),
                };
                match (next(fields, &mut i)?.tag.as_str(), action) {
                    ("[NOW]", a) => a,
                    ("[END]", Command::AttackAction(n, _)) => Command::AttackAction(n, true),
                    ("[END]", Command::SetAction(target)) => Command::AtEnd(target),
                    _ => bail!("unsupported delayed action"),
                }
            }
            "[APPENDAGE]"
            | "[DELETE APPENDAGE]"
            | "[PULL APPENDAGE]"
            | "[HELLOFHEAL APPENDAGE]"
            | "[DISEASE APPENDAGE]"
            | "[MIND CONTROL APPENDAGE]" => {
                Command::Appendage(Appendage::parse(d, fields, &mut i, reader)?)
            }
            "[SET POS FORCE]" => Command::Force(ForcePosition::parse(fields, &mut i)?),
            "[SET DAMAGE BOX]" => {
                let op = next(fields, &mut i)?;
                Command::DamageBox(if op.tag == "[RESET]" {
                    None
                } else {
                    Some(switch(op)?)
                })
            }
            "[ATTACKRECT]" => {
                let operation = next(fields, &mut i)?;
                Command::AttackRect(if operation.tag == "[RESET]" {
                    None
                } else {
                    Some(switch(operation)?)
                })
            }
            "[SUMMON MONSTER]" | "[SUMMON APC]" => {
                Command::Summon(Summon::parse(&d.tag, fields, &mut i, reader)?)
            }
            "[SEND DO BEHAVIOR]" => {
                let dst = next(fields, &mut i)?;
                ensure!(
                    matches!(dst.tag.as_str(), "[ME]" | "[CHECKUP OBJECT]"),
                    "unsupported SEND DO BEHAVIOR selector"
                );
                let [n] = vector(dst, fields, &mut i)?;
                Command::SendBehavior(n)
            }
            "[APPEND HIT]" => Command::AppendHit(vector(d, fields, &mut i)?),
            "[TELEPORT]" => Command::Teleport(Placement::teleport(fields, &mut i, reader)?),
            "[CREATE PASSIVEOBJECT]" => Command::Create(create(fields, &mut i, reader)?),
            "[PARTICLE]"
                if reader == Reader::Playback && d.values.len() == 1 && fields.get(i).is_none_or(|v| v.tag == "[/BEHAVIOR]") =>
            {
                // AF87B6、AF87D1、AF87EC 顺序读三个整数，末尾失败返回零。
                Command::Particle(d.first()?.to_owned(), [0; 3])
            }
            "[PARTICLE]" => Command::Particle(
                d.first()?.to_owned(),
                [d.integer(1)?, d.integer(2)?, d.integer(3)?],
            ),
            "[RESTORE]" => {
                let value = next(fields, &mut i)?;
                ensure!(
                    matches!(value.tag.as_str(), "[HP]" | "[MP]"),
                    "unsupported restore target"
                );
                let percent = fields.get(i).is_some_and(|v| v.tag == "[%]");
                if percent || fields.get(i).is_some_and(|v| v.tag == "[POINT]") {
                    i += 1;
                }
                if value.tag == "[MP]" {
                    Command::RestoreMp(value.integer(0)?, percent)
                } else {
                    Command::Restore(value.integer(0)?, percent)
                }
            }
            tag if reader.ends_group(tag, true) => break,
            _ => bail!("{}: unsupported ACT behavior {}", d.line, d.tag),
        });
    }
    Ok((result, i))
}
pub struct SubAnimation {
    pub path: String,
    pub frame: i32,
    pub layer: i32,
    pub offset: [i32; 2],
}
/// AF438C 的 MOTION 声明可独立构造初始画面，行为执行仍必须完整编译触发器与行为表。
pub struct Motion {
    pub sub: Vec<SubAnimation>,
    speech: Vec<(String, i32, i32)>,
    sounds: BTreeMap<i32, Vec<(String, i32)>>,
}

/// AE4A14…AE4B1F 同一帧只抽一次。不足 100 的余量静音，不存在的帧不推进随机状态。
pub(crate) struct FrameSounds(BTreeMap<i32, Vec<(String, i32)>>);
impl FrameSounds {
    /// 怪物动作和被动对象共用同一张按帧登记的权重表。
    pub(crate) fn contains(&self, frame: usize) -> bool {
        self.0.contains_key(&(frame as i32))
    }

    /// 累加到首次超过抽样值的项为止。
    pub(crate) fn choose(&self, frame: i32, random: &mut SeededRandom) -> Option<&str> {
        let options = self.0.get(&frame)?;
        let total = options.iter().map(|(_, weight)| *weight).fold(0i32, i32::saturating_add);
        let draw = (random.next_value() % total.max(100) as u32) as i32;
        let mut sum = 0i32;
        for (sound, weight) in options {
            sum = sum.saturating_add(*weight);
            if draw < sum {
                return Some(sound);
            }
        }
        None
    }
}

impl Motion {
    /// 按回放读取器装入公共演出段，与行为是否可执行相互独立。
    pub fn playback(doc: &ActionDocument) -> Result<Self> {
        Self::read(doc, Reader::Playback)
    }

    /// 离线收集所有帧的候选声音，保留脚本原名且不执行概率抽样。
    pub fn sound_tags(&self) -> impl Iterator<Item = &str> {
        self.sounds.values().flatten().map(|(tag, _)| tag.as_str())
    }

    /// 从演出段移出按帧音效，空表不为动作分配存储。
    pub(crate) fn into_sounds(self) -> Option<Box<FrameSounds>> {
        (!self.sounds.is_empty()).then(|| Box::new(FrameSounds(self.sounds)))
    }
    /// 通用动作执行器和场景预载共用同一个附件、声音和台词读取器。
    pub fn parse(doc: &ActionDocument) -> Result<Self> {
        Self::read(doc, Reader::Strict)
    }
    /// 两种读取方式共享声明解释，回放入口允许跳过原读取器忽略的字段。
    fn read(doc: &ActionDocument, reader: Reader) -> Result<Self> {
        let mut speech = Vec::new();
        let mut sub = Vec::new();
        let mut sounds = BTreeMap::<i32, Vec<(String, i32)>>::new();
        for d in &doc.motion {
            match d.tag.as_str() {
                "[BASE ANI]" | "[/SOUND]" | "[/SUB ANI]" | "[/SUB ANI WITH XY]" => {}
                "[SUB ANI]" | "[SUB ANI WITH XY]" => {
                    // AF4747…AF47A3 在帧和层之后依次读取 X、Y。
                    let n = if d.tag == "[SUB ANI]" { 3 } else { 5 };
                    ensure!(
                        reader == Reader::Playback || d.values.len().is_multiple_of(n),
                        "{}: incomplete ACT sub animation ({} values, stride {n})", d.line, d.values.len()
                    );
                    // AF44CA、AF44E7 的失败分支不提交当前行，不撤销此前的完整附件。
                    for i in (0..d.values.len() / n).map(|row| row * n) {
                        sub.push(SubAnimation {
                            path: d.values[i].clone(),
                            frame: d.integer(i + 1)?,
                            layer: d.integer(i + 2)?,
                            offset: if n == 5 {
                                [d.integer(i + 3)?, d.integer(i + 4)?]
                            } else {
                                [0; 2]
                            },
                        });
                    }
                }
                "[/SPEECH]" => {}
                "[SPEECH]" => {
                    // AF4C12、AF4C2F 缺少帧号或概率时均绕过 AF4C3E。
                    ensure!(reader == Reader::Playback || d.values.len().is_multiple_of(3), "{}: incomplete ACT speech", d.line);
                    for i in (0..d.values.len() / 3).map(|row| row * 3) {
                        speech.push((d.values[i].clone(), d.integer(i + 1)?, d.integer(i + 2)?));
                    }
                }
                "[/SOUND PROBABILITY]" => {}
                "[SOUND]" | "[SOUND PROBABILITY]" => {
                    let stride = if d.tag == "[SOUND]" { 2 } else { 3 };
                    ensure!(
                        reader == Reader::Playback || d.values.len().is_multiple_of(stride),
                        "incomplete ACT sound"
                    );
                    for i in (0..d.values.len() / stride).map(|row| row * stride) {
                        let probability = if stride == 2 { 100 } else { d.integer(i + 2)? };
                        sounds
                            .entry(d.integer(i + 1)?)
                            .or_default()
                            .push((d.values[i].clone(), probability));
                    }
                }
                // AF4CA5 继续读取到下一项，不能把 XYZ 当成 XY。
                _ if reader == Reader::Playback => continue,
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
    sounds: FrameSounds,
}
/// 由同一触发器读取器提取的攻击命令，重复进入同一帧时由实例决定是否重新触发。
#[derive(Default)]
pub(crate) struct FrameAttacks {
    pub colors: BTreeMap<usize, ColorChange>,
    pub destroy: Option<usize>,
    pub files: BTreeMap<usize, String>,
    pub resets: std::collections::BTreeSet<usize>,
    pub enabled: BTreeMap<usize, bool>,
}

impl Program {
    /// AECE83 的销毁及 AED173 的零生命声明均可进入死亡链，频道只校验静态目标域。
    pub fn permits_destruction(&self, me: Candidate, objects: &[Candidate], target: Key) -> bool {
        self.destruction_target(me,objects,target,false)
    }

    /// 退出房间登记后只保留 AE5B70 能触发的独立行为，不能借用已死亡来源的普通攻击。
    pub(crate) fn permits_removal_destruction(&self,me:Candidate,objects:&[Candidate],target:Key)->bool{
        self.destruction_target(me,objects,target,true)
    }

    /// 频道与 33h 共用 WHICH 和索引、类型、队伍筛选。
    fn destruction_target(&self,me:Candidate,objects:&[Candidate],target:Key,removed:bool)->bool{
        let state = State::new(self, 0);
        // 频道没有 13h 的实际相交记录。LAST ATTACKSUCCESS 仍须指向同房另一个合法目标。
        let hit = (me.key != target).then_some(target);
        let subject = Subject { me, objects, master: me.master, frame: -1, hit, attacker: None, removed: None };
        self.triggers.iter().filter(|t| !removed || t.matches(Event::Destroy,-1)).any(|t| t.steps.iter().enumerate().any(|(at, step)| {
            let Step::Behavior(dst, choices) = step else { return false };
            choices.iter().any(|&index| self.destroys(index) || self.behaviors.get(index).is_some_and(|b|
                b.iter().any(|c| matches!(c, Command::SetHp(Number::Fixed(n)) if *n <= 0))))
                && Step::accepts(&t.steps[..at], *dst, &subject, &[target], &state)
        }))
    }

    /// 33h 使用本地行为中的 DESTROY，包中不接受外部自造的移除类型。
    pub(crate) fn destroys(&self, index: usize) -> bool {
        self.behaviors.get(index).is_some_and(|b| b.iter().any(|c| matches!(c, Command::Destroy)))
    }
    /// 消息单独装配时保留所有触发器及行为原下标。独立的演出行为不会屏蔽同帧消息。
    pub(crate) fn monster_messages(doc: &ActionDocument) -> Option<Box<Self>> {
        if !doc
            .behaviors
            .iter()
            .flatten()
            .any(|d| matches!(d.tag.as_str(),"[ETC_COMMAND]"|"[ATTACK_COMMAND]"))
        {
            return None;
        }
        let mut body = ActionDocument {
            triggers: doc.triggers.clone(),
            behaviors: doc.behaviors.clone(),
            ..Default::default()
        };
        for row in &mut body.behaviors {
            // 为消息分派保留选择所需的变量、开关及消息本身。未知条件仍由严格读取器拒绝。
            if !row
                .iter()
                .any(|d| matches!(d.tag.as_str(), "[SEND MESSAGE]" | "[TRIGGER]" | "[DIM]"))
            {
                row.clear();
            }
        }
        Self::compile(&body).ok().map(Box::new)
    }
    /// AF6DE5 的原始三项依次为命令、是否传目标和时长。
    pub(crate) fn has_order(&self, command: i32, duration: i32, focus: bool) -> bool {
        self.behaviors.iter().flatten().any(|c| {
            matches!(c,Command::Message(Message::Etc([id,send,time]))
                if *id==command && *time==duration && (!focus||*send==1))
        })
    }

    /// AF5B95 → AEC4BF。仅把无条件、单一自身接收者的帧变更提前编译，动态选择仍须实例派发。
    pub(crate) fn frame_attacks(doc: &ActionDocument) -> Result<FrameAttacks> {
        Self::attack_frames(doc, false)
    }

    /// 召唤物额外读取颜色与离场帧。物件只由实际触发器创建。
    pub(crate) fn attack_frames(doc: &ActionDocument, summoned: bool) -> Result<FrameAttacks> {
        let mut changes = FrameAttacks::default();
        let attack_command =
            |d: &Declaration| matches!(d.tag.as_str(), "[CHANGE ATTACKINFO]" | "[ATTACKRECT]")
                || (summoned && matches!(d.tag.as_str(), "[COLOR CHANGE EFFECT]" | "[DESTROY]"));
        if !doc.behaviors.iter().flatten().any(attack_command) {
            return Ok(changes);
        }
        for fields in &doc.triggers {
            // 不丢弃 CHECKUP、LIMIT、随机选择或事件条件后再无条件执行。
            let Some((frame, steps)) = fields.split_first() else { continue };
            if frame.tag != "[FRAME]" || steps.is_empty() || !steps.chunks(2).all(|pair| {
                matches!(pair, [op, me] if op.tag == "[DO BEHAVIOR]" && me.tag == "[ME]" && me.values.len() == 1)
            }) {
                continue;
            }
            let trigger = Trigger::parse(fields, Reader::Strict)?;
            let Some([first, last]) = trigger.frames else { continue };
            if first < 0 || first > last { continue; }
            // 一个 FRAME 可以依次调用多个行为。换招和销毁会结束旧动作，后续命令不能提前写入。
            let mut commands = Vec::new();
            for step in &trigger.steps {
                let Step::Behavior(Selector::Me, choices) = step else { break };
                let [slot] = choices.as_slice() else { break };
                let Some(body) = doc.behaviors.get(*slot) else { continue };
                if body.iter().any(attack_command) || body.iter().any(|d| matches!(d.tag.as_str(), "[SET ACTION]" | "[DESTROY]")) {
                    commands.extend(behavior(body, Reader::Playback)?);
                }
            }
            for cmd in commands {
                let index = first as usize;
                match cmd {
                    Command::ColorChange(color) if summoned && first == last => {
                        changes.colors.insert(index, color);
                    }
                    Command::Destroy => {
                        if summoned && first == last {
                            changes.destroy = Some(changes.destroy.map_or(index, |old| old.min(index)));
                        }
                        break;
                    }
                    Command::SetAction(_) | Command::AttackAction(_, false) => break,
                    Command::ChangeAttack(name) => {
                        changes.files.insert(index, name);
                    }
                    Command::AttackRect(None) if first == last => {
                        changes.resets.insert(index);
                    }
                    Command::AttackRect(Some(enabled)) => {
                        changes.enabled.insert(index, enabled);
                    }
                    _ => {}
                }
            }
        }
        Ok(changes)
    }

    /// 没有位移碰撞回调时不必为无界 PTL 触发额外的地图检查。
    pub(crate) fn checks_movement(&self) -> bool {
        self.triggers
            .iter()
            .any(|t| matches!(t.event, Some(Event::MoveCollision(_))))
    }
    /// 4AA6D0 → AE5820 在攻击成功后分发此事件，地图加载时也用已编译的触发器判断是否需要实例。
    pub(crate) fn observes_attack_success(&self) -> bool {
        self.triggers.iter().any(|t| t.event == Some(Event::AttackSuccess))
    }
    /// AE5C78 只把不带自身限制的销毁事件分发给旁观者。
    pub(crate) fn observes_removal(&self) -> bool {
        self.triggers
            .iter()
            .any(|t| t.implicit_proc || t.event == Some(Event::Destroy) && !t.self_destroy)
    }
    /// SEND DO BEHAVIOR 的行为下标在目标 ACT 上才可验证。
    pub(crate) fn has_behavior(&self, index: usize) -> bool {
        index < self.behaviors.len()
    }
    /// 对端也按本地动画帧播放音效和台词，不重新执行控制端的触发器。
    pub(crate) fn frame_commands(
        &self,
        event: Event,
        frame: i32,
        random: &mut SeededRandom,
    ) -> Vec<Command> {
        let mut out = Vec::new();
        if let Event::Frame(_) = event {
            for (text, at, probability) in &self.speech {
                if frame == *at
                    && (*probability >= 100 || ((random.next_value() % 100) as i32) < *probability)
                {
                    out.push(Command::Speech(text.clone()));
                }
            }
            if let Some(sound) = self.sounds.choose(frame, random) {
                out.push(Command::Sound(sound.to_owned()));
            }
        }
        out
    }
    /// 无触发器的行为表只能由外部对象请求，不能从动画帧自行推导一次触发。
    pub(crate) fn external_only(&self) -> bool {
        self.triggers.is_empty()
    }

    /// 装载 ACT 时一次核对创建指令，控制端和接收端共享同一个运动选择。
    pub(crate) fn creations_mut(&mut self) -> impl Iterator<Item = &mut Create> {
        self.behaviors.iter_mut().flatten().filter_map(|cmd| match cmd {
            Command::Create(create) => Some(create),
            _ => None,
        })
    }

    /// 由房间内角色选取或接近触发的创建行为，即便没有 ATK 也必须安装地图实例。
    pub(crate) fn character_creation(&self) -> bool {
        self.triggers.iter().any(|trigger| {
            let mut characters = false;
            for step in &trigger.steps {
                match step {
                    Step::Which(selector) => {
                        characters = matches!(selector, Selector::Characters | Selector::CharacterTeam);
                    }
                    Step::Behavior(_, ids) if characters => {
                        if ids.iter().filter_map(|&i| self.behaviors.get(i)).flatten()
                            .any(|c| matches!(c, Command::Create(_)))
                        {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        })
    }

    /// 33h 只携带行为号和受体。按该次 WHICH MONSTER → CHECKUP OBJECT 展开每个受体的 15h 声明。
    pub(crate) fn monster_target_creations(&self, trigger:usize, behavior:usize) -> Vec<usize> {
        let Some(t)=self.triggers.get(trigger) else {return vec![]};
        let mut monsters=false;
        for step in &t.steps {
            match step {
                Step::Which(sel)=>monsters=*sel==Selector::Monsters,
                Step::Behavior(Selector::Checked, choices) if monsters && choices.contains(&behavior)=>{
                    return self.behaviors.get(behavior).into_iter().flatten().filter_map(|c|match c {
                        Command::MonsterCreation(i)=>Some(*i), _=>None,
                    }).collect();
                }
                _=>{}
            }
        }
        vec![]
    }

    /// 33 传递的是触发器、行为与目标，风速和时长必须取本地原行为表。
    pub(crate) fn wind(&self, index: usize) -> Option<[i32; 5]> {
        self.behaviors.get(index)?.iter().find_map(|c| match c {
            Command::Wind(params) => Some(*params),
            _ => None,
        })
    }

    /// 33 只接受命中触发器明确声明的 HOLD 行为。回放使用该帧，不使用收包时的显示帧。
    pub(crate) fn hold_frame(&self,trigger:usize,index:usize)->Option<Option<usize>>{
        let t=self.triggers.get(trigger)?;
        if t.event!=Some(Event::AttackSuccess)||!self.behaviors.get(index)?.iter().any(|c|matches!(c,Command::Hold)){return None}
        match t.frames {
            None=>Some(None),
            Some([first,last]) if first==last=>Some(Some(first as usize)),
            _=>None,
        }
    }
    /// 地图怪物按行为表顺序绑定创建指令，计时、条件和跳帧仍由原触发器决定。
    pub(crate) fn bind_monster_objects(&mut self, owner: &str, mut load: impl FnMut(Create) -> Result<usize>) -> Result<()> {
        for command in self.behaviors.iter_mut().flatten() {
            match command {
                Command::Particle(path, _) => *path = dnf_pvf::passive_object::relative(owner, path)?,
                Command::Create(data) => {
                    // 坐标表达式保留到实际派发，连续发射不能共用一次抽取结果。
                    *command = Command::MonsterCreation(load(data.clone())?);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// 末动作装载阶段只索引可能创建的对象。真正的执行仍由触发器和实例行为决定。
    pub(crate) fn declarations(&self) -> impl Iterator<Item=&Command> {
        self.behaviors.iter().flatten()
    }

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
    /// 怪物的 ZPOS、ZSPEED 在同一帧内随物理变化。按更新重新检查，保留原 FRAME 上下界及 LIMIT。
    pub(crate) fn monster_movement(doc: &ActionDocument, proc_available: bool) -> Result<Self> {
        let mut program = Self::read_with_proc(doc, Reader::Playback, proc_available)?;
        for t in &mut program.triggers {
            if t.frames.is_some()
                && t.event.is_none()
                && t.steps.iter().any(|s| {
                    matches!(
                        s,
                        Step::Filter(selection::Check::Z(..) | selection::Check::Speed(..))
                    )
                })
            {
                t.event = Some(Event::Tick);
            }
        }
        Ok(program)
    }

    /// AF1DB3…AF1E63 相对当前 ACT 解析新文件，空字符串用于清除原槽。
    pub(crate) fn resolve_action_files(
        &mut self,
        owner: &str,
        mut visit: impl FnMut(TriggerAction, &str),
    ) -> Result<()> {
        for cmd in self.behaviors.iter_mut().flatten() {
            if let Command::ChangeActionFile(slot, path) = cmd
                && !path.is_empty()
            {
                *path = dnf_pvf::passive_object::relative(owner, path)?;
                visit(*slot, path);
            }
        }
        Ok(())
    }

    /// AEB490 允许以无 ATK 的动作收招。只保留本体能切到的攻击下标，忽略命令其他对象的切招。
    #[cfg(test)]
    pub(crate) fn attack_successor(&self, index: usize) -> bool {
        self.triggers.iter().flat_map(|t| &t.steps).any(|step| {
            let Step::Behavior(Selector::Me, choices) = step else {
                return false;
            };
            choices
                .iter()
                .filter_map(|&i| self.behaviors.get(i))
                .flatten()
                .any(|c| matches!(c, Command::AttackAction(n, _) if n.contains(index as i32)))
        })
    }

    /// 检查所有列表下标，不能在错误跳转时执行另一项。
    pub fn compile(doc: &ActionDocument) -> Result<Self> {
        Self::read(doc, Reader::Strict)
    }
    /// 保留客户端实际提交的指令和空组，严格检查仍用于单文件审计。
    pub fn compile_for_playback(doc: &ActionDocument) -> Result<Self> {
        Self::read(doc, Reader::Playback)
    }
    /// 512C75 保存独立处理动作；其 33h 动作类型为 13，行为仍取当前 ACT 的表。
    pub(crate) fn compile_for_proc(doc: &ActionDocument) -> Result<Self> {
        let mut program = Self::read_with_proc(doc, Reader::Playback, true)?;
        for t in &mut program.triggers {
            t.implicit_proc = t.event.is_none() && t.frames.is_none();
        }
        Ok(program)
    }
    /// AEB69C、AEB6CE 在派发时检查下标。联机接收仍须逐项校验。
    fn read(doc: &ActionDocument, reader: Reader) -> Result<Self> {
        Self::read_with_proc(doc, reader, false)
    }

    /// 普通 OBJ 没有 +128 时保持原来的跳过语义，不把处理动作的行为转给基本动作。
    fn read_with_proc(doc: &ActionDocument, reader: Reader, proc_available: bool) -> Result<Self> {
        let triggers = doc
            .triggers
            .iter()
            .map(|v| Trigger::parse_with_proc(v, reader, proc_available))
            .collect::<Result<Vec<_>>>()?;
        let behaviors = doc
            .behaviors
            .iter()
            .map(|v| behavior(v, reader))
            .collect::<Result<Vec<_>>>()?;
        if reader == Reader::Strict {
            for step in triggers.iter().flat_map(|t| &t.steps) {
                if let Step::Behavior(_, choices) = step
                    && let Some(index) = choices.iter().find(|&&i| i >= behaviors.len())
                {
                    bail!("invalid behavior index {index} (count {})", behaviors.len());
                }
            }
            for c in behaviors.iter().flatten() {
                if let Command::Trigger(slot, _) = c {
                    slot.check(triggers.len())?;
                }
            }
        }
        let Motion {
            speech,
            sub,
            sounds,
        } = Motion::read(doc, reader)?;
        let mut default_attack = None;
        let mut auto_end = None;
        for d in &doc.other {
            if d.tag == "[AUTOEND]" {
                // AF4D3B..AF4D82 同时写值和声明存在标记，显式零也要覆盖构造参数。
                auto_end = Some(d.integer(0)? == 1);
                continue;
            }
            if reader == Reader::Playback && d.tag != "[DEFAULT ATTACKINFO]" {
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
            sounds: FrameSounds(sounds),
        })
    }
}
#[derive(Default)]
pub struct State {
    pub(crate) grabbable: std::collections::HashMap<Key,bool>,
    pub(crate) saved: BTreeMap<i32, Key>,
    pub(crate) flags: trigger::TriggerFlags,
    timers: Vec<(bool, usize)>,
}
/// 一次行为的执行环境，接收端和本地分派共用同一份变量、随机序列和时钟。
pub(crate) struct BehaviorContext<'a, 'scene> {
    pub subject: &'a Subject<'scene>,
    pub vars: &'a mut BTreeMap<String, i32>,
    pub random: &'a mut SeededRandom,
    pub now: i32,
}

impl State {
    /// 切换动作时逐条恢复初始开关并清空次数。
    pub fn new(program: &Program, _now: i32) -> Self {
        Self {
            grabbable: Default::default(),
            saved: BTreeMap::new(),
            flags: Default::default(),
            timers: program
                .triggers
                .iter()
                .map(|v| (!v.disabled, 0))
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
        self.dispatch_with_triggers(p, event, BehaviorContext { subject, vars, random, now }, None)
    }

    /// 怪物动作与选招 AI 共用实例开关，其他 ACT 沿用各自的动作表。
    pub(crate) fn dispatch_with_triggers(
        &mut self,
        p: &Program,
        event: Event,
        BehaviorContext { subject, vars, random, now }: BehaviorContext<'_, '_>,
        mut monster: Option<(TriggerAction, &mut TriggerOverrides)>,
    ) -> Vec<Command> {
        let frame = subject.frame;
        let mut out = p.frame_commands(event, frame, random);
        for (i, t) in p.triggers.iter().enumerate() {
            let (enabled, count) = self.timers[i];
            if !enabled
                || !t.tests.iter().all(|v| v.matches(vars, now))
                || !t.matches(event, frame)
                || t.self_destroy && subject.removed.is_some()
                || t.limit.is_some_and(|n| n > 0 && n <= count)
            {
                continue;
            }
            let mut selection = selection::Selection {
                group: vec![&subject.me],
                allow_empty: false,
            };
            let mut destroy_after_hit = false;
            for step in &t.steps {
                let Step::Behavior(dst, choices) = step else {
                    if !selection.apply(step, subject, random, self) {
                        break;
                    }
                    continue;
                };
                if selection.group.is_empty() && !selection.allow_empty {
                    continue;
                }
                self.timers[i].1 += 1;
                let targets = dst.destinations(subject, &selection.group, self);
                if targets.is_empty() {
                    continue;
                }
                let index = choices[if choices.len() == 1 {
                    0
                } else {
                    random.next_value() as usize % choices.len()
                }];
                if !p.has_behavior(index) {
                    continue;
                }
                if subject.me.network.is_some()
                    && let Some(ids) = targets
                        .iter()
                        .map(|&k| subject.find(k)?.network)
                        .collect::<Option<Vec<_>>>()
                {
                    out.push(Command::Notify(i, index, ids));
                }
                if self.run(
                    p,
                    index,
                    &targets,
                    BehaviorContext {
                        subject,
                        vars,
                        random,
                        now,
                    },
                    event == Event::AttackSuccess,
                    &mut out,
                    &mut monster,
                ) {
                    // AE59E9 跳至 AE5B00，继续同一命中触发器的后续接收者。
                    // 在派发完它们的行为和 33 之后再回收源对象。
                    if event == Event::AttackSuccess && matches!(out.last(), Some(Command::Destroy))
                    {
                        out.pop();
                        destroy_after_hit = true;
                    } else {
                        return out;
                    }
                }
            }
            if destroy_after_hit {
                out.push(Command::Destroy);
                return out;
            }
        }
        out
    }
    /// AED095 取接收者自己的当前 ACT，行为编号属于接收者而非发起者。
    pub(crate) fn sent_behavior(
        &mut self,
        p: &Program,
        index: usize,
        s: &Subject,
        vars: &mut BTreeMap<String, i32>,
        rng: &mut SeededRandom,
        now: i32,
    ) -> Result<Vec<Command>> {
        ensure!(index < p.behaviors.len(), "invalid sent ACT behavior");
        let mut out = vec![];
        self.run(
            p,
            index,
            &[s.me.key],
            BehaviorContext {
                subject: s,
                vars,
                random: rng,
                now,
            },
            false,
            &mut out,
            &mut None,
        );
        Ok(out)
    }
    /// 946928 接收端按原动作和行为表校验，不重新抽取随机目标。
    pub(crate) fn receive(
        &mut self,
        p: &Program,
        trigger: usize,
        index: usize,
        targets: &[Key],
        context: BehaviorContext<'_, '_>,
    ) -> Result<Vec<Command>> {
        ensure!(
            self.accepts_targets(p, trigger, index, context.subject, targets),
            "invalid ACT behavior destination"
        );
        let mut out = vec![];
        self.timers[trigger].1 += 1;
        self.run(p, index, targets, context, false, &mut out, &mut None);
        Ok(out)
    }
    /// 只校验来源 ACT 和选择域，不重复执行副本已推进过的计时和变量写入。
    pub(crate) fn accepts_targets(&self, p: &Program, trigger: usize, index: usize,
        subject: &Subject, targets: &[Key]) -> bool {
        p.has_behavior(index) && !targets.is_empty() && p.triggers.get(trigger).is_some_and(|t|
            t.steps.iter().enumerate().any(|(i, step)| {
                matches!(step, Step::Behavior(dst,choices) if choices.contains(&index)
                 && Step::accepts(&t.steps[..i],*dst,subject,targets,self))
            }))
    }

    /// 同一条行为共用源 ACT，目标对象只接收实际派发给自己的指令。
    fn run(
        &mut self,
        p: &Program,
        index: usize,
        targets: &[Key],
        BehaviorContext {
            subject,
            vars,
            random,
            now,
        }: BehaviorContext<'_, '_>,
        hit_callback: bool,
        out: &mut Vec<Command>,
        monster: &mut Option<(TriggerAction, &mut TriggerOverrides)>,
    ) -> bool {
        // AEF97B 在遍历受体之前仅清空一次，保留同一行为中的所有目标。
        if p.behaviors[index]
            .iter()
            .any(|c| matches!(c, Command::Force(_)))
        {
            out.push(Command::ClearForce);
        }
        // DIM 写入当前 ACT 的变量表。向多个接收方施加效果时也只更新一次。
        let writes_to_source = targets.contains(&subject.me.key);
        if !writes_to_source && !targets.is_empty() {
            for command in &p.behaviors[index] {
                if let Command::Assign(key, value) = command
                    && let Some(n) = value.value(vars, now)
                {
                    vars.insert(key.clone(), n);
                }
            }
        }
        // AED114 在进入接收者循环前求值，每条 SET HP 在该批受体间共享一次取样。
        let raw = &p.behaviors[index];
        let sampled;
        let commands = if raw.iter().any(|c| {
            matches!(
                c,
                Command::RandomTarget | Command::SetHp(_) | Command::ZAcceleration(_) | Command::AttackAction(..)
            )
        }) {
            sampled = raw
                .iter()
                .filter_map(|c| Some(match c {
                    // AF13BA 按本次受体表抽一次。AF1437 要求 IRDCollisionObject。
                    Command::RandomTarget => {
                        if targets.is_empty() || !matches!(subject.me.kind, Kind::Monster(_)) {
                            return None;
                        }
                        let key = targets[random.next_value() as usize % targets.len()];
                        subject.find(key)?;
                        Command::SelectedTarget(key)
                    }
                    Command::ZAcceleration(n) => {
                        Command::ZAcceleration(Number::Fixed(n.draw(random)))
                    }
                    Command::AttackAction(n, end) => {
                        Command::AttackAction(Number::Fixed(n.draw(random)), *end)
                    }
                    Command::SetHp(n) => Command::SetHp(Number::Fixed(n.draw(random))),
                    _ => c.clone(),
                }))
                .collect::<Vec<_>>();
            &sampled
        } else {
            raw
        };
        // AECB20 从当前 ACT 的 +7C 找到写入开关的对象，行为接收者列表不改变这个来源。
        if !writes_to_source {
            for command in commands {
                if let Command::Trigger(slot, enabled) = *command {
                    self.apply_trigger(slot, enabled, monster);
                } else if matches!(command, Command::SetColor(_) | Command::HpAura(_) | Command::PartyTarget(_) | Command::SelectedTarget(_) | Command::Casting(_) | Command::AddLayer(_) | Command::RemoveLayer(_)) {
                    // AEFC81 写当前 ACT 的颜色，选择多个外部目标也只提交一次。
                    out.push(command.clone());
                }
            }
        }
        for &key in targets {
            if key != subject.me.key {
                if let Some(target) = subject.find(key) {
                    for command in commands {
                        if matches!(
                            command,
                            Command::Assign(..) | Command::Trigger(..) | Command::SetColor(_) | Command::HpAura(_) | Command::PartyTarget(_) | Command::SelectedTarget(_) | Command::Casting(_) | Command::AddLayer(_) | Command::RemoveLayer(_)
                        ) {
                            continue;
                        }
                        if hit_callback
                            && !matches!(subject.me.kind, Kind::Monster(_))
                            && Some(key) == subject.hit
                            && matches!(command, Command::ActiveStatus(_))
                        {
                            out.push(command.clone());
                        } else {
                            out.push(Command::Directed(*target, Box::new(command.clone())));
                        }
                    }
                }
                continue;
            }
            for command in commands {
                if let Command::Assign(key, value) = command {
                    if let Some(n) = value.value(vars, now) {
                        vars.insert(key.clone(), n);
                    }
                } else if let Command::SelectCustom(options) = command {
                    out.push(Command::SetAction(ActionTarget::Custom(
                        options[random.next_value() as usize % options.len()],
                    )));
                    return true;
                } else if let Command::RandomCustom([lo, hi]) = command {
                    out.push(Command::SetAction(ActionTarget::Custom(
                        *lo as usize
                            + random.next_value() as usize % (*hi as usize - *lo as usize + 1),
                    )));
                    return true;
                } else if let Command::Trigger(slot, enabled) = *command {
                    self.apply_trigger(slot, enabled, monster);
                } else {
                    out.push(command.clone());
                    // 立即换动作或销毁后，不再改写旧触发器、共享变量和随机序列。
                    if matches!(command, Command::Destroy | Command::SetAction(_)) {
                        return true;
                    }
                }
            }
        }
        false
    }
}
