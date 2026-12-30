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

    /// 测试从冷却表读取每条 KEY 的实际启动时间，包含 select 和导入，不干预脚本选择。
    #[cfg(test)]
    pub(crate) fn key_use_times(&self) -> &[Option<i32>] {
        &self.started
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
mod tests {
    use super::*;

    struct Scene {
        skill: bool,
        state: i32,
        calls: usize,
    }
    impl Environment for Scene {
        /// 让目标处于真实巴黎脚本的骑乘攻击范围。
        fn context(&mut self) -> Context {
            self.calls += 1;
            Context {
                from: [0; 3],
                to: [10, 0, 0],
                right: true,
                hp: [90, 100],
                level: 60,
                state: 0,
                target_state: self.state,
                random: 0,
                command: -1,
            }
        }
        /// 此分支不读 MP。
        fn mp(&self) -> [i32; 2] {
            panic!()
        }
        /// 此分支不读扣血事件。
        fn previous_hp(&self) -> Option<i32> {
            panic!()
        }
        /// 此分支不抽取概率。
        fn random(&mut self) -> u32 {
            panic!()
        }
        /// 此分支不检查冷却。
        fn cooling(&self, _: usize) -> bool {
            panic!()
        }
        /// 此分支不枚举其他对象。
        fn query(&self, _: Query) -> Option<i32> {
            panic!()
        }
        /// 只提供脚本请求的两个技能条件。
        fn operation(&mut self, op: Operation) -> Option<f32> {
            match op {
                Operation::CheckUseSkill(38) => Some(i32::from(self.skill) as f32),
                Operation::CheckUseSkill(14) => Some(0.),
                _ => panic!("{op:?}"),
            }
        }
    }

    /// 分支只有不同的非装备键时可以合流，穿入不同装备时不能在副本上猜测。
    #[test]
    fn ai_mixed_equipment() {
        use Instruction::{Input as Key, Jump, Switch};
        let key = |code| {
            Key(Input {
                code,
                hold: 20,
                check: 0,
                wait: Wait::Time(30),
            })
        };
        let mut source = Program(vec![
            key(0x100),
            Switch(vec![(5000, 2), (10000, 5)]),
            key(0x2e),
            key(0x2f),
            Jump(7),
            key(0),
            key(0x2f),
            key(0x30),
        ]);
        let project = |p: &Program| Controller::equipment_program(p, |s| (1..=2).contains(&s));
        let replay = project(&source).unwrap();
        let codes = replay
            .0
            .iter()
            .map(|op| {
                let Key(i) = op else { panic!() };
                assert_eq!(i.wait, Wait::Time(30));
                i.code
            })
            .collect::<Vec<_>>();
        assert_eq!(codes, [0x86, 0x86, 0x2f, 0x30]);
        source.0[6] = key(0x30);
        assert!(project(&source).is_none());
        source.0[0] = key(0x30);
        assert_eq!(project(&source).unwrap().0.len(), 1);
    }

    /// 原档受击换装只允许对应的纯数字键，异常优先分支、边界重复值和缺件均不能启动。
    #[test]
    fn ai_equipment_events() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let values = OperatingValues::load(&pvf)?;
        for (path, threshold, slots) in [
            ("swordman/siran/siran", 70, 0..1),
            ("swordman/sayoung/sayoung", 40, 1..6),
            ("swordman/sayoung/sayoung_grim", 40, 1..6),
            ("gunner/reonidas/reonidas", 30, 1..5),
        ] {
            let path = format!("aicharacter/{path}.aic");
            let scripts = Scripts::load(&pvf, &values, &path, 0)?;
            let mut ai = Controller::new(Arc::new(scripts), 0);
            let hp = [threshold, 100];
            let valid = |i| slots.contains(&i);
            assert!(
                ai.mirror_equipment(0, threshold, hp, |_| Some(false), valid)
                    .is_none()
            );
            assert!(
                ai.mirror_equipment(0, 100, hp, |_| Some(false), |_| false)
                    .is_none()
            );
            if threshold == 40 {
                for status in [3, 16] {
                    assert!(
                        ai.mirror_equipment(0, 100, hp, |i| Some(i == status), valid)
                            .is_none()
                    );
                }
            }
            assert!(!ai.playing());
            assert!(
                ai.mirror_equipment(1, 100, hp, |_| Some(false), valid)
                    .is_some(),
                "{path}"
            );
            let mut keys = Vec::new();
            for now in (1..1000).step_by(16) {
                if let Some(input) = ai.advance_input(now, 0, || panic!("unexpected random"))? {
                    keys.push((input.code - 0x2e) as usize);
                }
            }
            assert_eq!(keys, slots.collect::<Vec<_>>(), "{path}");
            assert!(!ai.playing());
        }
        Ok(())
    }

    /// 同一份真实模板分别驱动分支边界、导入返回和多次循环。
    #[test]
    fn ai_key_programs() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let values = OperatingValues::load(&pvf)?;
        let start = |path: &str, file: &str| -> Result<Controller> {
            let scripts = Arc::new(Scripts::load(&pvf, &values, path, 0)?);
            let i = scripts
                .character
                .keys
                .iter()
                .position(|k| k.file.ends_with(file))
                .context("missing test key")?;
            let mut ai = Controller::new(scripts, 0);
            ai.select(i.try_into()?, 1).context("failed to start key")?;
            Ok(ai)
        };
        for (roll, code) in [
            (0, Some(-6)),
            (999, Some(-6)),
            (1000, Some(0x4e)),
            (4999, Some(0x4e)),
            (5000, None),
            (9999, None),
        ] {
            let mut ai = start("aicharacter/priest/deius/deius.aic", "/10step.key")?;
            assert_eq!(ai.advance_input(1, 0, || roll)?.map(|i| i.code), code);
            assert_eq!(ai.playing(), code.is_some());
        }
        let mut ai = start(
            "aicharacter/swordman/aganzo_friend/aganzo_friend.aic",
            "/f.key",
        )?;
        for n in 0..10 {
            let i = ai.advance_input(1 + n * 200, 0, || panic!())?.unwrap();
            assert_eq!(i.code, if n % 2 == 0 { -5 } else { 0x3c });
            if n % 2 == 0 {
                assert_eq!(i.keys(true, Some(([5, 8], [5, 9])), 0), [0, 3]);
            }
        }
        assert!(ai.advance_input(2001, 0, || panic!())?.is_none() && !ai.playing());
        let mut ai = start("aicharacter/_weresist/gunner/choa/body.aic", "/genari.key")?;
        assert_eq!(ai.advance_input(1, 0, || 0)?.unwrap().code, -9);
        assert_eq!(ai.stack.len(), 2);
        for n in 1..100 {
            if !ai.playing() {
                break;
            }
            ai.advance_input(1 + n * 1000, 0, || 0)?;
        }
        assert!(!ai.playing());
        Ok(())
    }

    /// 使用非数字返回值、真实按键文件和 4D1175 的移动分支验证控制器。
    #[test]
    fn ai_character_keys() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let path = "aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic";
        let scripts = Arc::new(Scripts::load(&pvf, &OperatingValues::load(&pvf)?, path, 0)?);
        let mut scene = Scene {
            skill: true,
            state: 4,
            calls: 0,
        };
        let mut ai = Controller::new(scripts.clone(), 100);
        let key = ai.think(100, &mut scene).context("missing key")?;
        let selected = &scripts.character.keys[key];
        assert_eq!(selected.name, "Enchant_Poison");
        assert!(pvf.read(&selected.file)?.starts_with(b"[input]"));
        assert_eq!(scene.calls, 1);
        let first = ai.advance_input(100, 0, || panic!())?.unwrap();
        assert_eq!((first.code, first.hold), (0x86, 30));
        assert_eq!(ai.advance_input(400, 0, || panic!())?, None);
        assert_eq!(ai.advance_input(401, 3, || panic!())?, None);
        let skill = ai.advance_input(402, 6, || panic!())?.unwrap();
        assert_eq!((skill.code, skill.hold), (0x100 + 38, 50));
        assert_eq!(ai.advance_input(603, 0, || panic!())?, None);
        assert_eq!(ai.current, None);
        let mut ai = Controller::new(scripts.clone(), 100);
        assert_eq!(ai.think(100, &mut scene), Some(key));
        ai.finish(key);
        scene.skill = false;
        assert_eq!(ai.think(399, &mut scene), None);
        assert_eq!(scene.calls, 2);
        assert_eq!(ai.think(400, &mut scene), None);
        assert_eq!((ai.movement, ai.destination), (Some(1), Some(0)));
        let disk = scripts
            .character
            .keys
            .iter()
            .position(|key| key.name == "Double_Disk")
            .unwrap();
        assert_eq!(ai.select(disk as i32, 500), Some(disk));
        ai.finish(disk);
        assert_eq!(ai.select(disk as i32, 5499), None);
        assert_eq!(ai.select(disk as i32, 5500), Some(disk));
        assert!(!Controller::new(scripts, 500).cooling(disk, 501));
        Ok(())
    }
}
