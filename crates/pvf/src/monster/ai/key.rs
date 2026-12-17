//! 53F040 的按键流输入记录。控制流和创建记录与输入共享同一程序计数器。
use crate::{reader::Reader, script::TokenKind};
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wait {
    Pass,
    /// 53F497 对未知转移保留 -1，53E9CF 不推进当前输入。
    Invalid,
    Time(i32),
    Random(i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Input {
    pub code: i32,
    pub hold: i32,
    pub check: u8,
    pub wait: Wait,
}

/// 53EBF0 的返回值。负数表示由角色转换的方向或连击，技能编号从 0x100 起算。
fn code(name: &str) -> Option<i32> {
    Some(match name {
        "left" => 0,
        "right" => 1,
        "up" => 2,
        "down" => 3,
        "space" => 0xd,
        "1" | "2" | "3" | "4" | "5" | "6" => 0x2e + i32::from(name.as_bytes()[0] - b'1'),
        "a" | "c" | "d" | "f" | "g" | "h" | "s" | "x" | "z" => {
            0x37 + i32::from(name.as_bytes()[0] - b'a')
        }
        "" => 0x86,
        "current direction" => -2,
        "opposite direction" => -3,
        "combo attack" => -4,
        "target current direction" => -5,
        "target opposite direction" => -6,
        "target current direction x" => -7,
        "target opposite direction x" => -8,
        "target current direction y" => -9,
        "target opposite direction y" => -10,
        _ => name
            .strip_prefix("skill:")?
            .parse::<i32>()
            .ok()?
            .checked_add(0x100)?,
    })
}

impl Input {
    /// 53E7C3 首次提交 X，4E0F00 将余下段数留给角色，−1 取职业的普通攻击动作总数。
    pub fn combo_buffer(self, attacks: usize) -> Option<i32> {
        (self.code == -4).then(|| {
            if self.hold == 0 {
                attacks as i32
            } else {
                self.hold.wrapping_sub(1)
            }
        })
    }

    /// 53F2B2…53F4C8 按键、按住时间和转移条件分开读，不能越过创建对象或循环继续播放。
    pub fn sequence(raw: &[u8]) -> Result<Option<Vec<Self>>> {
        let mut r = Reader::new(raw)?;
        Ok(Program::read(&mut r, false, false).ok().and_then(|p| {
            p.0.into_iter()
                .map(|op| match op {
                    Instruction::Input(input) => Some(input),
                    _ => None,
                })
                .collect()
        }))
    }

    /// 53E6F0 转换普通键和复合方向。没有目标时使用本次随机选出的水平轴。
    pub fn keys(self, right: bool, target: Option<([i32; 2], [i32; 2])>, random: u32) -> [i32; 2] {
        let pair = |key| [key, 0x86];
        match self.code {
            -2 => pair(i32::from(right)),
            -3 => pair(i32::from(!right)),
            -4 => pair(0x4e),
            -10..=-5 => {
                let Some((from, to)) = target else {
                    return pair((random & 1) as i32);
                };
                let opposite = self.code % 2 == 0;
                let x = i32::from((from[0] < to[0]) ^ opposite);
                let y = 2 + i32::from((from[1] < to[1]) ^ opposite);
                match self.code {
                    -5 | -6 => [x, y],
                    -7 | -8 => pair(x),
                    _ => pair(y),
                }
            }
            n => pair(n),
        }
    }

    /// 543450 检查即将进入的记录。状态 6 只在第一类检查中通过。
    pub fn accepts(&self, state: i32) -> bool {
        self.check == 0 || matches!(state, 0 | 11) || (self.check == 1 && state == 6)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Coordinate {
    Fixed(i32),
    Range(i32, i32),
    Select(Vec<i32>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Creation {
    PassiveObject(String),
    Monster { circle: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spawn {
    pub kind: Creation,
    pub index: u32,
    pub level: i32,
    pub position: [Coordinate; 3],
    pub my_base: bool,
    pub my_direction: bool,
    pub check: u8,
}

#[derive(Debug, Clone)]
pub enum Instruction {
    Input(Input),
    Create(Spawn),
    Import(String),
    Exit,
    Switch(Vec<(i32, usize)>),
    Jump(usize),
    Repeat { start: usize, count: i32 },
}

#[derive(Debug, Clone)]
pub struct Program(pub Vec<Instruction>);

/// 只消费指定标签，保留紧邻的下一条指令。
fn take(r: &mut Reader, tag: &str) -> bool {
    if r.peek()
        .is_some_and(|t| t.kind == TokenKind::Tag && t.value == tag)
    {
        r.at += 1;
        true
    } else {
        false
    }
}

/// AF3E80 的坐标分量。原档内未闭合的选择表遇到下一标签才结束。
fn coordinate(r: &mut Reader) -> Result<Coordinate> {
    Ok(if take(r, "[RANDOM]") {
        Coordinate::Range(r.integer()?, r.integer()?)
    } else if take(r, "[RANDOM SELECT]") {
        let mut list = Vec::new();
        while r.peek().is_some_and(|v| v.kind == TokenKind::Atom) {
            list.push(r.integer()?);
        }
        ensure!(!list.is_empty(), "empty random selection");
        // AF3FB4 反复调用 899580，失败时已经读走非数值终止符。
        let end = r.exact_tag()?;
        ensure!(
            matches!(end.as_str(), "[/RANDOM SELECT]" | "[RANDOM SELECT]"),
            "invalid random selection end"
        );
        Coordinate::Select(list)
    } else {
        Coordinate::Fixed(r.integer()?)
    })
}

/// 53FE19 和 5403DC 使用不同的创建记录，状态检查保留在本条内。
fn creation(r: &mut Reader, monster: bool) -> Result<Spawn> {
    ensure!(take(r, "[INDEX]"), "missing index");
    let index = r.integer()?.try_into()?;
    let kind = if monster {
        Creation::Monster { circle: true }
    } else {
        ensure!(take(r, "[PARTICLE FILENAME]"), "missing particle filename");
        Creation::PassiveObject(r.string()?)
    };
    ensure!(take(r, "[LEVEL]"), "missing level");
    let level = r.integer()?;
    ensure!(take(r, "[POS]"), "missing position");
    let position = [coordinate(r)?, coordinate(r)?, coordinate(r)?];
    let mut spawn = Spawn {
        kind,
        index,
        level,
        position,
        my_base: false,
        my_direction: false,
        check: 0,
    };
    loop {
        match r.exact_tag()?.as_str() {
            "[USE MY DIRECTION]" => spawn.my_direction = true,
            "[USE MY BASEPOS]" => spawn.my_base = true,
            "[state check]" => spawn.check = 1,
            "[state check2]" => spawn.check = 2,
            "[MAGIC CIRCLE]" if monster => spawn.kind = Creation::Monster { circle: true },
            "[NO EFFECT]" if monster => spawn.kind = Creation::Monster { circle: false },
            "[/CREATE PASSIVEOBJECT]" if !monster => break,
            "[/SUMMON MONSTER]" if monster => break,
            other => bail!("invalid creation tag {other}"),
        }
    }
    Ok(spawn)
}

impl Program {
    /// 540AB3…540E96 先登记循环与分支目标，不按次数展开脚本。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::read(&mut Reader::new(raw)?, true, false)
    }

    /// 542F30 只记第一条诊断。按原读取顺序保留已经登记的输入和循环。
    pub fn playback(raw: &[u8]) -> Result<Self> {
        Self::read(&mut Reader::new(raw)?, true, true)
    }

    /// 540F8D 在输入记录后遇到非标签即返回。独立顺序检查仍拒绝多余参数。
    fn read(r: &mut Reader, playback: bool, tolerant: bool) -> Result<Self> {
        let mut ops = Vec::new();
        let mut scratch = tolerant.then_some(0);
        Self::block(r, &mut ops, 0, &mut scratch)?;
        if playback
            && matches!(
                ops.last(),
                Some(Instruction::Input(Input {
                    wait: Wait::Pass,
                    ..
                }))
            )
            && r.at + 1 == r.values.len()
            && r.peek().is_some_and(|t| t.kind == TokenKind::Atom)
        {
            r.integer()?;
        }
        ensure!(!r.more() && !ops.is_empty(), "invalid KEY root");
        Ok(Self(ops))
    }

    /// 544844 用一万作除数，540E72 将百分数乘一百后向零截断。
    fn block(
        r: &mut Reader,
        ops: &mut Vec<Instruction>,
        depth: usize,
        scratch: &mut Option<i32>,
    ) -> Result<()> {
        ensure!(depth < 128, "KEY nesting too deep");
        while let Some(t) = r.peek() {
            if t.kind != TokenKind::Tag
                || matches!(t.value.as_str(), "[loop end]" | "[percent]" | "[/switch]")
            {
                break;
            }
            let line = t.line;
            let tag = r.exact_tag()?;
            let op = match tag.as_str() {
                "[input]" => {
                    let tolerant = scratch.is_some();
                    let check = if take(r, "[state check]") {
                        1
                    } else if take(r, "[state check2]") {
                        2
                    } else {
                        // 543100 已消费标签，未知类型经 53F34C 记录后继续读键名。
                        if tolerant && r.peek().is_some_and(|t| t.kind == TokenKind::Tag) {
                            r.exact_tag()?;
                        }
                        0
                    };
                    let name = r.string()?;
                    let code = code(&name)
                        .or_else(|| tolerant.then_some(-1))
                        .with_context(|| format!("{line}: invalid key {name}"))?;
                    // 89B570 读到字符串时不写数值目标，沿用上次的 [ebp-14]。
                    let hold = if tolerant && r.peek().is_some_and(|t| t.kind == TokenKind::Quoted)
                    {
                        r.string()?;
                        scratch.unwrap()
                    } else {
                        r.integer()?
                    };
                    let transition =
                        if tolerant && r.peek().is_some_and(|t| t.kind == TokenKind::Atom) {
                            r.integer()?;
                            None
                        } else {
                            Some(r.string()?)
                        };
                    let wait = match transition.as_deref() {
                        Some("pass") => Wait::Pass,
                        Some("time") => Wait::Time(r.integer()?),
                        Some("random") => {
                            let [n, range] = r.integers()?;
                            ensure!(range > 0, "{line}: invalid random divisor");
                            Wait::Random(n, range)
                        }
                        _ if tolerant => Wait::Invalid,
                        other => bail!("{line}: invalid wait {other:?}"),
                    };
                    if let Some(value) = scratch {
                        *value = match wait {
                            Wait::Time(ms) | Wait::Random(_, ms) => ms,
                            _ => hold,
                        };
                    }
                    Instruction::Input(Input {
                        check,
                        code,
                        hold,
                        wait,
                    })
                }
                "[CREATE PASSIVEOBJECT]" | "[SUMMON MONSTER]" => {
                    Instruction::Create(creation(r, tag == "[SUMMON MONSTER]")?)
                }
                "[exit]" => Instruction::Exit,
                "[import key]" => Instruction::Import(r.string()?),
                "[loop start]" => {
                    let count = r.integer()?;
                    let start = ops.len();
                    Self::block(r, ops, depth + 1, scratch)?;
                    ensure!(
                        take(r, "[loop end]") && ops.len() > start && count > 0,
                        "{line}: invalid loop"
                    );
                    Instruction::Repeat { start, count }
                }
                "[switch]" => {
                    let at = ops.len();
                    ops.push(Instruction::Exit);
                    let mut cases = Vec::new();
                    let mut jumps = Vec::new();
                    let mut sum = 0i32;
                    while take(r, "[percent]") {
                        let weight = r.float()?;
                        ensure!((0.0..=100.).contains(&weight), "{line}: invalid weight");
                        sum = sum
                            .checked_add((f64::from(weight) * 100.) as i32)
                            .context("weight overflow")?;
                        cases.push((sum, ops.len()));
                        Self::block(r, ops, depth + 1, scratch)?;
                        jumps.push(ops.len());
                        ops.push(Instruction::Exit);
                    }
                    ensure!(
                        take(r, "[/switch]") && !cases.is_empty(),
                        "{line}: invalid switch"
                    );
                    let end = ops.len();
                    for j in jumps {
                        ops[j] = Instruction::Jump(end);
                    }
                    ops[at] = Instruction::Switch(cases);
                    continue;
                }
                _ => bail!("{line}: unknown KEY tag {tag}"),
            };
            ops.push(op);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 检查所有 KEY 的结构，复杂动作保留独立诊断，不能只读头几个输入就标为可播放。
    #[test]
    fn ai_key_archive() -> Result<()> {
        let pvf = crate::Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &crate::KeyMaterial::default(),
        )?;
        let mut counts = [0; 2];
        let mut errors = Vec::new();
        let mut combos = 0;
        for entry in pvf.entries().iter().filter(|e| e.path.ends_with(".key")) {
            counts[0] += 1;
            let raw = pvf.read_entry(entry)?;
            counts[1] += usize::from(Input::sequence(&raw)?.is_some());
            for op in Program::playback(&raw)
                .with_context(|| entry.path.clone())?
                .0
            {
                if let Instruction::Input(input) = op {
                    if input.code == -4 {
                        combos += 1;
                        assert_eq!(input.combo_buffer(4), Some(input.hold - 1));
                        assert_eq!(Input { hold: 0, ..input }.combo_buffer(4), Some(4));
                    } else {
                        assert!(input.combo_buffer(4).is_none());
                    }
                }
            }
            if let Err(e) = Program::parse(&raw) {
                let playback = Program::playback(&raw)?;
                let inputs: Vec<_> = playback
                    .0
                    .iter()
                    .filter_map(|item| match item {
                        Instruction::Input(input) => Some(input),
                        _ => None,
                    })
                    .collect();
                if entry.path.ends_with("grenadier/key/combo.key") {
                    assert_eq!(inputs.len(), 7);
                    assert_eq!(inputs[2].hold, 100);
                    assert_eq!(inputs[2].wait, Wait::Invalid);
                } else if entry.path.ends_with("blueface2/key/h.key") {
                    assert_eq!(inputs[1].check, 0);
                    assert!(
                        playback
                            .0
                            .iter()
                            .any(|op| matches!(op, Instruction::Create(_)))
                    );
                } else {
                    assert!(inputs.iter().any(|input| input.code == -1));
                }
                errors.push(format!("{}: {e:#}", entry.path));
            }
        }
        println!("KEY total and input-only {counts:?}");
        println!("KEY errors {errors:?}");
        assert_eq!(combos, 205);
        assert_eq!(counts, [2732, 2591]);
        let mut paths: Vec<_> = errors
            .iter()
            .map(|s| s.split(':').next().unwrap())
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            [
                "aicharacter/_weresist/swordman/blueface2/key/h.key",
                "aicharacter/gunner/grenadier/key/combo.key",
                "aicharacter/gunner/samorana/key/sliding2.key",
                "aicharacter/magician/marome/key/jump_dash.key"
            ]
        );
        Ok(())
    }
}
