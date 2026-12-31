//! 4D1124…4D11B9 按键流、移动方法和目的地选择。脚本共享，计时和当前按键属于实例。
use anyhow::{Context as _, Result};
use dnf_pvf::{
    Archive,
    monster::ai::{
        Context, Decision, Field, OperatingValues, Operation, Query,
        character::Character,
        key::{Input, Instruction, Program, Spawn, Wait},
    },
};
use std::sync::Arc;

pub struct Scripts {
    pub character: Character,
    pub path: String,
    slots: Vec<Option<Arc<Decision>>>,
    programs: Vec<Option<Program>>,
    pub diagnostics: Vec<String>,
}

impl Scripts {
    /// 以 AIC 所在目录定位四个入口与导入。保留空槽，不让后续序号前移。
    pub fn load(
        pvf: &Archive,
        values: &OperatingValues,
        path: &str,
        difficulty: u8,
    ) -> Result<Self> {
        let character =
            Character::parse(path, &pvf.read(path)?).with_context(|| path.to_owned())?;
        let slots = character.compile(pvf, values, path, difficulty)?;
        let mut programs = Vec::with_capacity(character.keys.len());
        let mut diagnostics = Vec::new();
        for key in &character.keys {
            let raw = match pvf.find(&key.file) {
                Ok(entry) => pvf.read_entry(entry)?,
                Err(e) => {
                    diagnostics.push(format!("{}: {e:#}", key.file));
                    programs.push(None);
                    continue;
                }
            };
            match Program::parse(&raw) {
                Ok(program) => programs.push(Some(program)),
                Err(e) => {
                    diagnostics.push(format!("{}: {e:#}", key.file));
                    programs.push(Program::playback(&raw).ok());
                }
            }
        }
        Ok(Self {
            character,
            path: path.to_owned(),
            slots,
            programs,
            diagnostics,
        })
    }
}

impl Scripts {
    /// 直接创建的编号供 15h 选择解码器，等级、朝向及运动仍由实际接收函数核对。
    pub fn creates_object(&self,index:u16)->bool {
        self.creations().any(|s|s.index==u32::from(index) && matches!(s.kind,dnf_pvf::monster::ai::key::Creation::PassiveObject(_)))
    }

    /// 收包只允许模板已登记的创建指令，资源路径从本地 KEY 解析。
    pub(crate) fn creations(&self) -> impl Iterator<Item = &Spawn> {
        self.programs
            .iter()
            .flatten()
            .flat_map(|p| &p.0)
            .filter_map(|op| match op {
                Instruction::Create(s) => Some(s),
                _ => None,
            })
    }
}

/// 事件与技能、队伍和物品查询在实际选中的分支才执行。
pub trait Environment {
    /// 对应 545770 每次进入一个根脚本时更新的变量。
    fn context(&mut self) -> Context;
    /// 53A440 以角色当前值和上限填充 MP 操作数。
    fn mp(&self) -> [i32; 2];
    /// 事件入口提供变更前的 HP，平时无需伪造扣血事件。
    fn previous_hp(&self) -> Option<i32>;
    /// 使用控制端的同一随机源。
    fn random(&mut self) -> u32;
    /// 查询技能实例自身的冷却。
    fn cooling(&self, index: usize) -> bool;
    /// 共用范围、距离和人数查询。
    fn query(&self, query: Query) -> Option<i32>;
    /// 返回角色专属操作或事件槽的值，未提供的槽中止本次求值。
    fn operation(&mut self, operation: Operation) -> Option<f32>;
    /// 5454F0 在求值槽一之前复位本次目的地搜索的条件。
    fn reset_destination(&mut self) {}
    /// 546520 只在新的模式下标有效时更新实例和随机范围。
    fn select_destination(&mut self, _mode: i32, _range: Option<[i32; 4]>) {}
}

#[derive(Default)]
struct Cursor {
    key: usize,
    next: usize,
    waiting: Option<(Wait, i32)>,
    repetitions: std::collections::BTreeMap<usize, i32>,
}

pub struct Controller {
    pub scripts: Arc<Scripts>,
    current: Option<usize>,
    equipment: Option<Program>,
    stack: Vec<Cursor>,
    pub creations: Vec<Spawn>,
    held: std::collections::BTreeMap<i32, i32>,
    started: Vec<Option<i32>>,
    next_think: i32,
    pub movement: Option<i32>,
    pub destination: Option<i32>,
}

impl Controller {
    /// 为每名角色分配独立的按键冷却和思考时钟。
    pub fn new(scripts: Arc<Scripts>, now: i32) -> Self {
        Self {
            started: vec![None; scripts.character.keys.len()],
            scripts,
            current: None,
            equipment: None,
            stack: Vec::new(),
            creations: Vec::new(),
            held: Default::default(),
            next_think: now,
            movement: None,
            destination: None,
        }
    }

    /// 542D70 在时间戳及冷却值都非零时比较到期点，等于到期时间时允许再次使用。
    fn cooling(&self, key: usize, now: i32) -> bool {
        self.started
            .get(key)
            .copied()
            .flatten()
            .is_some_and(|time| {
                let duration = self.scripts.character.keys[key].cooltime;
                time != 0 && duration != 0 && (now as u32) < (time.wrapping_add(duration) as u32)
            })
    }

    /// 546140 每次进入根节点重新取环境。导入节点在该次求值内沿用环境。
    fn evaluate(&self, slot: usize, now: i32, env: &mut impl Environment) -> Option<i32> {
        let tree = self.scripts.slots.get(slot)?.as_ref()?;
        let context = env.context();
        let env = std::cell::RefCell::new(env);
        tree.evaluate(
            context,
            || env.borrow_mut().random(),
            |i| env.borrow().cooling(i),
            |q| env.borrow().query(q),
            |op| match op {
                Operation::Value(Field::Mp) => {
                    let [current, max] = env.borrow().mp();
                    Some((f64::from(current as f32) / f64::from(max as f32) * 100.) as f32)
                }
                Operation::Value(Field::CurrentMp) => Some(env.borrow().mp()[0] as f32),
                Operation::PreviousHp => env.borrow().previous_hp().map(|v| v as f32),
                Operation::CheckKeyCooltime(id) => {
                    Some(i32::from(usize::try_from(id).is_ok_and(|i| self.cooling(i, now))) as f32)
                }
                _ => env.borrow_mut().operation(op),
            },
        )
    }

    /// 4D0E6D…4D0EDF 对负数、越界和冷却中的按键不启动新动作。
    pub fn select(&mut self, index: i32, now: i32) -> Option<usize> {
        let key = usize::try_from(index).ok()?;
        if self.cooling(key, now) || self.scripts.programs.get(key)?.is_none() {
            return None;
        }
        *self.started.get_mut(key)? = Some(now);
        self.current = Some(key);
        self.equipment = None;
        self.stack.clear();
        self.stack.push(Cursor {
            key,
            ..Default::default()
        });
        self.held.clear();
        Some(key)
    }

    /// 543700 检查当前转移。跳转和对象创建立即执行，只有输入记录等待下一次更新。
    pub fn advance_input(
        &mut self,
        now: i32,
        state: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<Option<Input>> {
        let Some(root) = self.current else {
            return Ok(None);
        };
        let result = self.advance(now, state, &mut random);
        if result.is_err() || self.stack.is_empty() {
            self.finish(root);
        }
        result
    }

    /// 5448F5 的循环计数只属于当前实例。导入按 AIC 文件表查找并保留父流的返回位置。
    fn advance(
        &mut self,
        now: i32,
        state: i32,
        random: &mut impl FnMut() -> u32,
    ) -> Result<Option<Input>> {
        // 一帧最多扫描整份已登记程序一次。无输入的循环耗尽本帧额度后从同一游标继续。
        let mut remaining: usize = self
            .scripts
            .programs
            .iter()
            .flatten()
            .map(|p| p.0.len() + 1)
            .sum();
        while let Some(frame) = self.stack.last_mut() {
            if remaining == 0 {
                return Ok(None);
            }
            remaining -= 1;
            if let Some((wait, start)) = frame.waiting {
                match wait {
                    Wait::Invalid => return Ok(None),
                    Wait::Time(ms) if now as u32 <= start.wrapping_add(ms) as u32 => {
                        return Ok(None);
                    }
                    Wait::Random(n, range) if random() as i32 % range >= n => {
                        self.stack.pop();
                        continue;
                    }
                    _ => {}
                }
            }
            let i = frame.next;
            let program = self
                .equipment
                .as_ref()
                .or(self.scripts.programs[frame.key].as_ref())
                .context("unavailable KEY")?;
            let Some(op) = program.0.get(i) else {
                self.stack.pop();
                continue;
            };
            if let Instruction::Input(input) = op
                && i != 0
                && !input.accepts(state)
            {
                return Ok(None);
            }
            frame.waiting = None;
            frame.next += 1;
            match op {
                Instruction::Input(input) => {
                    frame.waiting = Some((input.wait, now));
                    return Ok(Some(*input));
                }
                Instruction::Create(spawn) => self.creations.push(spawn.clone()),
                Instruction::Exit => {
                    self.stack.pop();
                }
                Instruction::Switch(cases) => {
                    let roll = random() as i32 % 10000;
                    if let Some((_, dest)) = cases.iter().find(|(limit, _)| roll < *limit) {
                        frame.next = *dest;
                    }
                }
                Instruction::Jump(to) => frame.next = *to,
                Instruction::Repeat { start, count } => {
                    let n = frame.repetitions.entry(i).or_default();
                    *n += 1;
                    if *n < *count {
                        frame.next = *start;
                    } else {
                        *n = 0;
                    }
                }
                Instruction::Import(name) => {
                    let owner = &self.scripts.character.keys[frame.key].file;
                    let path = if name.contains(['/', '\\']) {
                        dnf_pvf::normalize_path(name)
                    } else {
                        dnf_pvf::passive_object::relative(owner, name)?
                    };
                    let key = self
                        .scripts
                        .character
                        .keys
                        .iter()
                        .position(|k| k.file == path)
                        .with_context(|| format!("unregistered KEY import {path}"))?;
                    anyhow::ensure!(
                        !self.stack.iter().any(|f| f.key == key),
                        "recursive KEY import {path}"
                    );
                    self.started[key] = Some(now);
                    self.stack.push(Cursor {
                        key,
                        ..Default::default()
                    });
                }
            }
        }
        Ok(None)
    }

    /// 543773、543939 在严格超过期限时删除，重复按住同一键时延长原期限。
    pub fn press(
        &mut self,
        now: i32,
        input: Option<Input>,
        right: bool,
        target: Option<([i32; 2], [i32; 2])>,
        random: impl FnOnce() -> u32,
    ) -> impl Iterator<Item = i32> + '_ {
        self.held.retain(|_, end| *end as u32 >= now as u32);
        if let Some(input) = input
            && input.code < 0x100
        {
            let roll = if target.is_none() && (-10..=-5).contains(&input.code) {
                random()
            } else {
                0
            };
            for code in input.keys(right, target, roll) {
                if code >= 0 && code != 0x86 {
                    let end = self.held.entry(code).or_insert(now);
                    *end = end.wrapping_add(input.hold);
                }
            }
        }
        self.held.keys().copied()
    }

    /// 只保留本地已知的 EQU 输入。其它操作占用原来的输入帧，不执行技能、物品或对象创建。
    /// 随机转移只有所有可达目的地的换装序列一致才能继续，分歧点之前的输入仍然有效。
    fn equipment_program(program: &Program, equipped: impl Fn(usize) -> bool) -> Option<Program> {
        use Instruction::*;
        // 反向建立共享后缀。编号零表示结束，未知或循环依赖处也只保留此前确定的部分。
        let mut suffix = vec![0usize; program.0.len() + 1];
        let mut nodes: Vec<(dnf_pvf::monster::ai::key::Input, usize)> = Vec::new();
        let mut unique = std::collections::HashMap::new();
        for (i, op) in program.0.iter().enumerate().rev() {
            let next = suffix[i + 1];
            suffix[i] = match op {
                Input(input) => {
                    let mut input = *input;
                    if !(0x2e..=0x33).contains(&input.code)
                        || !equipped((input.code - 0x2e) as usize)
                    {
                        input.code = 0x86;
                        input.hold = 0;
                    }
                    if i == 0 {
                        input.check = 0;
                    }
                    let tail = match input.wait {
                        Wait::Invalid => 0,
                        Wait::Random(n, range) => {
                            input.wait = Wait::Pass;
                            if n >= range && range > 0 { next } else { 0 }
                        }
                        _ => next,
                    };
                    *unique.entry((input, tail)).or_insert_with(|| {
                        nodes.push((input, tail));
                        nodes.len()
                    })
                }
                Create(_) => next,
                Jump(to) if *to > i => *suffix.get(*to)?,
                Switch(cases) => {
                    let mut reachable = 0;
                    let mut common = None;
                    for &(limit, to) in cases {
                        if limit <= reachable {
                            continue;
                        }
                        let dest = *suffix.get(to)?;
                        common = Some(match common {
                            Some(other) if other != dest => 0,
                            _ => dest,
                        });
                        reachable = limit;
                        if limit >= 10000 {
                            break;
                        }
                    }
                    match common {
                        Some(dest) if reachable >= 10000 || dest == next => dest,
                        None => next,
                        _ => 0,
                    }
                }
                Exit | Import(_) | Repeat { .. } | Jump(_) => 0,
            };
        }
        let mut cursor = suffix[0];
        let mut output = Vec::new();
        let mut gear = false;
        while cursor != 0 {
            let (input, next) = nodes[cursor - 1];
            gear |= input.code != 0x86;
            if output.is_empty() && input.check != 0 {
                // 首条原输入前已有非输入指令，保留状态检查的原始位置。
                output.push(Jump(1));
            }
            output.push(Input(input));
            cursor = next;
        }
        gear.then_some(Program(output))
    }

    /// 只重放已确认扣血能确定的装备键。遇到控制端私有条件停止。
    pub(crate) fn mirror_equipment(
        &mut self,
        now: i32,
        previous: i32,
        hp: [i32; 2],
        status: impl Fn(i32) -> Option<bool>,
        equipped_slot: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        use dnf_pvf::monster::ai::Condition;
        let mut node = self.scripts.slots.first()?.as_deref()?;
        let mut crossed = false;
        let key = loop {
            match node {
                Decision::Return(key) if crossed => break *key,
                Decision::Import(tree) => node = tree,
                Decision::Think(condition, yes, no) => {
                    let pass = match condition {
                        Condition::HpDown(mode, threshold) => {
                            let pass = Condition::hp_down(*mode, *threshold, previous as f32, hp);
                            crossed |= pass;
                            pass
                        }
                        Condition::External(Operation::MyActiveStatus(id)) => status(*id)?,
                        _ => return None,
                    };
                    node = if pass { yes } else { no };
                }
                _ => return None,
            }
        };
        let program = self
            .scripts
            .programs
            .get(usize::try_from(key).ok()?)?
            .as_ref()?;
        let projection = Self::equipment_program(program, equipped_slot)?;
        let key = self.select(key, now)?;
        self.equipment = Some(projection);
        Some(key)
    }

    /// 交出控制权时撤销本机按键，保留冷却表。接管端已有的换装流继续使用原游标。
    pub(crate) fn release_input(&mut self) {
        if let Some(key) = self.current {
            self.finish(key);
        }
        self.creations.clear();
    }

    /// 事件入口使用第零槽，与周期思考分开。
    pub fn event(&mut self, now: i32, env: &mut impl Environment) -> Option<usize> {
        let result = self.evaluate(0, now, env)?;
        self.select(result, now)
    }

    /// 4D115C 先检查动作。未启动按键才依次求移动方法和目的地，越界值保留原状态。
    pub fn think(&mut self, now: i32, env: &mut impl Environment) -> Option<usize> {
        if now.wrapping_sub(self.next_think) < 0 {
            return None;
        }
        self.next_think = now.wrapping_add(self.scripts.character.pattern.think_term);
        if self.current.is_some() {
            return None;
        }
        // 4D116B 只在 4D0E50 真正启动 KEY 时跳过移动，空槽也要继续走 3、1。
        if let Some(key) = self.evaluate(2, now, env).and_then(|n| self.select(n, now)) {
            return Some(key);
        }
        if let Some(method @ 0..=1) = self.evaluate(3, now, env) {
            self.movement = Some(method);
        }
        env.reset_destination();
        if let Some(mode @ 0..=13) = self.evaluate(1, now, env) {
            env.select_destination(mode, self.scripts.character.profile.keep_range);
            self.destination = Some(mode);
        }
        None
    }

    /// 4D1124…4D1151 在思考时钟到期且没有活动按键流时重新评分。
    pub(crate) fn refresh_target(&self, now: i32) -> bool {
        self.current.is_none() && now.wrapping_sub(self.next_think) >= 0
    }

    /// 有活动流时由 KEY 控制移动输入。
    pub fn playing(&self) -> bool {
        self.current.is_some()
    }

    /// 消费端结束当前按键流，旧动作的延迟结束不能取消其他按键。
    pub fn finish(&mut self, key: usize) {
        if self.current == Some(key) {
            self.current = None;
            self.equipment = None;
            self.stack.clear();
            self.held.clear();
        }
    }
}

#[cfg(test)]
#[path = "ai_character_test.rs"]
mod tests;

#[cfg(test)]
include!("ai_character_support_test.rs");
