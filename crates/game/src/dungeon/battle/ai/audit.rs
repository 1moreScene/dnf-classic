//! 按登记编号和难度比较脚本分支与实际装入的攻击表，不依赖地图能否刷出该怪物。
use super::*;
use dnf_pvf::monster::ai::{Condition, Variable};
use serde_json::json;
use std::collections::BTreeSet;
use std::io::Write;

mod slots;

#[derive(Default)]
struct Graph {
    returns: BTreeSet<i32>,
    checks: BTreeSet<usize>,
    operations: BTreeSet<String>,
    imports: usize,
}

impl Graph {
    /// 展开编译后的两侧子树，导入复用调用者的事件环境。返回值只是静态上界。
    fn visit(&mut self, node: &Decision) {
        match node {
            Decision::Return(n) => {
                self.returns.insert(*n);
            }
            Decision::Import(tree) => {
                self.imports += 1;
                self.visit(tree);
            }
            Decision::Think(test, yes, no) => {
                match test {
                    Condition::InCooltime(index)
                    | Condition::Query(Query::AttackEnabled(index, _)) => {
                        self.checks.insert(*index);
                    }
                    Condition::External(op) => {
                        self.operations.insert(format!("{op:?}"));
                    }
                    Condition::Compare(Variable::External(field), _) => {
                        self.operations.insert(format!("{field:?}"));
                    }
                    Condition::HpDown(..) => {
                        self.operations.insert("PreviousHp".into());
                    }
                    _ => {}
                }
                self.visit(yes);
                self.visit(no);
            }
        }
    }
}

/// 对单人站立时不出招的脚本改变一个条件，走正式思考入口和场景查询。只对比选槽，不伪造收包。
fn check_context(prototype: &Monster) -> Result<()> {
    let id = prototype.info.monster_index;
    let spawn = || {
        Monster::spawn(
            prototype.data.clone(),
            prototype.info.clone(),
            prototype.position(),
            true,
            0,
        )
    };
    let choose = |mut m: Monster, state| -> Result<_> {
        m.switch(State::Waiting, 0)?;
        let target = [525, 180, 0];
        Ok(
            m.decide_attack(target, state, 20000, || 0, |m, q| m.query(q, target))
                .map(|i| m.data.skills[i].index),
        )
    };
    match id {
        61134 | 61137..=61139 => {
            for state in [0, 1, 3, 4, 11, 8] {
                ensure!(
                    choose(spawn()?, state)? == (state == 8).then_some(0),
                    "{id} 目标状态 {state}"
                );
            }
        }
        61329 => {
            for command in [0, 1, 2] {
                let mut m = spawn()?;
                m.order = Some(commands::Order::new(command, 0, None, 0));
                ensure!(
                    choose(m, 0)? == (command == 1).then_some(3),
                    "{id} 命令 {command}"
                );
            }
        }
        61513..=61519 | 61521 => {
            for (index, dx, enemy, count, expected) in [
                (61520, 25, true, 1, Some(0)),
                (61520, 51, true, 1, None),
                (61520, 25, false, 1, None),
                (61520, 25, true, 2, None),
                (61521, 25, true, 1, None),
            ] {
                let mut m = spawn()?;
                let actor = Actor {
                    position: [500 + dx, 180, 0],
                    team: i32::from(m.team()) ^ i32::from(enemy),
                    kind: 2,
                    index,
                    alive: true,
                    width: 0,
                    right: true,
                };
                m.ai_events.scene = (1..=count).map(|n| (Some([2, n]), actor)).collect();
                ensure!(
                    choose(m, 0)? == expected,
                    "{id} 范围 {dx} 编号 {index} 敌对 {enemy} 数量 {count}"
                );
            }
        }
        2 | 4 | 55002 => {
            let (base, retreat) = if id == 4 { (3, 10) } else { (5, 15) };
            for (condition, factor) in [(None, 1), (Some([0, 0]), 2), (Some([0, 1]), 1)] {
                let chance = base * factor;
                for (align, back, expected) in [
                    (chance - 1, 99, 2),
                    (chance, retreat - 1, 3),
                    (chance, retreat, 1),
                ] {
                    let mut m = spawn()?;
                    m.condition = condition;
                    m.native_ai_mode.mode = 1;
                    let mut rolls = [align, back].into_iter();
                    m.island_mode(Some([530, 180, 0]), 1000, 334, || rolls.next().unwrap())?;
                    ensure!(
                        m.native_ai_mode.mode == expected,
                        "{id} 对齐 {align} 后退 {back}"
                    );
                    ensure!(rolls.next().is_some() == (expected == 2), "{id} 抽取次数");
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// 以只读场景和独立实例遍历周期与事件入口。记录首次实际选中的原槽和输入，不把强制切换算入。
fn script_probes(
    prototype: &Monster,
    roots: &[serde_json::Value],
) -> Result<Vec<serde_json::Value>> {
    let mut evidence = Vec::new();
    if prototype.data.action.is_none() {
        return Ok(evidence);
    }
    for root in [2, 0] {
        let mut untested: BTreeSet<_> = roots[root]["returns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| usize::try_from(v.as_u64()?).ok())
            .filter(|&slot| prototype.data.attack_slot(slot).is_some())
            .collect();
        // 同一血量、距离会分别经过不同随机值。事件单独覆盖无色、有效命中和 STUCK。
        let mut chosen = BTreeSet::new();
        for n in 0..480 {
            if untested.is_empty() {
                break;
            }
            let mut m = Monster::spawn(
                prototype.data.clone(),
                prototype.info.clone(),
                prototype.position(),
                true,
                0,
            )?;
            m.switch(State::Waiting, 0)?;
            // 后半轮只让已选过且确有正冷却的动作进入计时，检查原决策树的备选分支。
            let mut cooling = Vec::new();
            if n >= 240 {
                for (i, skill) in m.data.skills.iter().enumerate() {
                    if chosen.contains(&skill.index) && skill.cooltime > 0 {
                        m.attack_timers[i].start(skill.cooltime, 19999);
                        cooling.push(skill.index);
                    }
                }
                if cooling.is_empty() {
                    break;
                }
            }
            let percent = [100, 75, 50, 30, 10, 1][(n / 8) % 6];
            m.hp = ((i64::from(m.max_hp()) * percent / 100) as i32).max(1);
            let dx = [20, 80, 149, 150, 151, 300, -40, 500][n % 8];
            let dy = if n % 17 == 0 { 45 } else { 0 };
            let target = [500 + dx, 180 + dy, 0];
            let state = [0, 8, 7, 1, 3, 4, 6][n % 7];
            let roll = (n * 37 % 100) as u32;
            let mut draws = [roll, 0].into_iter();
            let random = || draws.next().unwrap_or(0);
            m.ai_events.scene = Arc::new([(
                Some([0x111, 11]),
                Actor {
                    position: target,
                    team: i32::from(m.team()) ^ 1,
                    kind: 4,
                    index: 0,
                    alive: true,
                    width: 0,
                    right: false,
                },
            )]);
            let (selected, event) = if root == 2 {
                (
                    m.decide_attack(target, state, 20000, random, |m, q| m.query(q, target)),
                    "周期",
                )
            } else {
                let (event, label) = match n % 5 {
                    0 if native_rtti::ai_hit_event(m.info.monster_index.into()) => {
                        (Event::Hit(false), "受击")
                    }
                    0 => continue,
                    1 => (Event::Attack(false), "攻击命中"),
                    2 => (Event::Attack(true), "攻击 STUCK"),
                    3 => (Event::Cube(1, false), "无色 1"),
                    _ => (Event::Cube(3, true), "无色 3 第二类"),
                };
                m.hit_event(target, state, event, 20000, random, |_| false)?;
                (
                    if let State::Attack(i) = m.state {
                        Some(i)
                    } else {
                        None
                    },
                    label,
                )
            };
            if let Some(i) = selected {
                let slot = m.data.skills[i].index;
                ensure!(
                    roots[root]["returns"]
                        .as_array()
                        .is_some_and(|a| a.contains(&json!(slot))),
                    "编号 {} 根 {root} 越界选槽 {slot}",
                    m.info.monster_index
                );
                if untested.remove(&slot) {
                    chosen.insert(slot);
                    evidence.push(json!([
                        slot,
                        event,
                        m.hp,
                        m.max_hp(),
                        dx,
                        dy,
                        state,
                        roll,
                        cooling
                    ]));
                }
            }
        }
    }
    Ok(evidence)
}

/// 检查正式装入的 ACT 中以自身为目标的换招。静态引用不代替触发条件和即时收发的验证。
fn action_sources(data: &Template) -> BTreeMap<usize, BTreeSet<String>> {
    let mut sources = BTreeMap::<usize, BTreeSet<String>>::new();
    let mut visit = |label: &str, body: &Motion| {
        let Some(program) = body.movement.as_ref() else {
            return;
        };
        for skill in &data.skills {
            if program.attack_successor(skill.index) {
                sources
                    .entry(skill.index)
                    .or_default()
                    .insert(label.to_owned());
            }
        }
    };
    visit("待机", &data.idle);
    for (label, motion) in [
        ("移动", data.walk.as_ref()),
        ("跳跃", data.jump_motion.as_deref()),
        ("坐下", data.sitting.as_ref()),
        ("倒地", data.down.as_ref()),
        ("受击1", data.damage[0].as_ref()),
        ("受击2", data.damage[1].as_ref()),
    ] {
        if let Some(body) = motion {
            visit(label, body);
        }
    }
    for skill in &data.skills {
        visit(&format!("攻击{}", skill.index), &skill.motion);
    }
    for (index, motion) in &data.custom {
        visit(&format!("CUSTOM{index}"), motion);
    }
    for ((_, path), motion) in &data.action_files {
        visit(path, motion);
    }
    sources
}

/// 使用模板等级下限做隔离装载，不把测试构造的非地图对象当成真实出生样本。
#[test]
#[ignore = "由 tests/test_monster_ai_registry.py 提供结果路径"]
fn monster_ai_registry() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let paths = &maps.monster_resources.paths;
    let mut callbacks = BTreeSet::new();
    let oracle: serde_json::Value =
        serde_json::from_slice(&std::fs::read(std::env::var("MONSTER_AI_ORACLE")?)?)?;
    for mode in 0..30 {
        for scripted in [false, true] {
            let (times, axes) = walking::Mode::Native(mode).parameters(scripted);
            assert_eq!(
                json!([times, axes]),
                oracle["walk"][scripted as usize][mode as usize],
                "模式 {mode}"
            );
        }
    }
    let mut output = std::io::BufWriter::new(std::fs::File::create(std::env::var(
        "MONSTER_AI_REGISTRY",
    )?)?);
    let mut trace = slots::Audit::open()?;
    for &id in paths.keys() {
        let (path, doc) = Doc::load(&pvf, paths, id.try_into()?)?;
        let pattern = doc.pattern(&path)?;
        let level = doc.field("[level]")?.integer(0)?.clamp(1, 60) as u8;
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: id.try_into()?,
            monster_level: level,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        };
        for rank in 0..4 {
            let mut roots = Vec::new();
            let mut results = BTreeSet::new();
            let scripts = pattern.scripts(rank)?;
            for (slot, file) in scripts.iter().enumerate() {
                let Some(file) = file else {
                    roots.push(json!(null));
                    continue;
                };
                let tree = Decision::load(&pvf, &maps.monster_tables.operating, &path, file)?;
                let missing = pvf.find(file).is_err();
                ensure!(tree.is_some() != missing, "{id} {rank} {file}");
                let mut graph = Graph::default();
                if let Some(tree) = tree {
                    graph.visit(&tree);
                }
                if matches!(slot, 0 | 2) {
                    results.extend(
                        graph
                            .returns
                            .iter()
                            .filter_map(|&v| usize::try_from(v).ok()),
                    );
                }
                roots.push(json!({"path":file,"missing":missing,"returns":graph.returns,"checks":graph.checks,"ops":graph.operations,"imports":graph.imports}));
            }
            let mut row = json!({"id":id,"path":path,"difficulty":rank,"roots":roots,"intelligence":pattern.intelligence,"level":level});
            let mut difficulty = MonsterDifficulty::without_dungeon();
            difficulty.basis = i32::from(level);
            difficulty.difficulty = rank;
            // 926BF3 的两张特殊表以地下城而非怪物等级为键。隔离建模选各表首个真实键。
            if let Some(name) = match doc.ability_table()? {
                2 => Some("warroom"),
                3 => Some("chaos"),
                _ => None,
            } {
                let table =
                    Doc::parse(&pvf.read(&format!("monster/{name}monsterbaseparameter.tbl"))?)?;
                difficulty.dungeon_index = Some(table.field("")?.integer(0)?.try_into()?);
                row["table_key"] = json!(difficulty.dungeon_index);
            }
            let mut probe = || -> Result<_> {
                let data = Template::load(
                    &pvf,
                    paths,
                    &info,
                    &maps.monster_tables,
                    &maps.monster_resources,
                    Origin::Map(difficulty, 0),
                )?;
                let mut m = Monster::spawn(Arc::new(data), info.clone(), [500, 180, 0], true, 0)?;
                if let Some(trace) = &mut trace {
                    trace.inspect(&pvf, &m, rank, &path, &doc)?;
                }
                check_context(&m)?;
                let probes = script_probes(&m, &roots)?;
                let entry = native_rtti::ai_mode_callback(info.monster_index);
                let key = format!("{entry:X}");
                let cases = oracle["pursuit"][&key].as_array();
                ensure!(m.uses_pursuit() == cases.is_some(), "追击入口 {key}");
                if let Some(cases) = cases
                    && callbacks.insert(entry)
                {
                    for case in cases {
                        let [mode, target, roll, expected, draws]: [i32; 5] =
                            serde_json::from_value(case.clone())?;
                        m.native_ai_mode.mode = mode;
                        let mut calls = 0;
                        m.advance_factory_pursuit(target != 0, 0, || {
                            calls += 1;
                            roll as u32
                        })?;
                        ensure!(
                            (m.native_ai_mode.mode, calls) == (expected, draws),
                            "{key} {case} 实际 {} {calls}",
                            m.native_ai_mode.mode
                        );
                    }
                }
                let skills = m
                    .data
                    .skills
                    .iter()
                    .map(|s| s.index)
                    .collect::<BTreeSet<_>>();
                let enabled = m
                    .data
                    .skills
                    .iter()
                    .filter(|s| s.enabled)
                    .map(|s| s.index)
                    .collect::<Vec<_>>();
                let absent = results.difference(&skills).copied().collect::<Vec<_>>();
                ensure!(
                    m.data.action.is_some() == native_rtti::ai_monster(id),
                    "AI factory mismatch"
                );
                Ok(
                    json!({"sources":action_sources(&m.data),"probes":probes,"skills":skills,"enabled":enabled,"absent":absent,"script":m.data.action.is_some(),"walk":m.data.walk.is_some()}),
                )
            };
            match probe() {
                Ok(instance) => row["instance"] = instance,
                Err(error) => row["error"] = json!(format!("{error:#}")),
            }
            writeln!(output, "{row}")?;
        }
    }
    output.flush()?;
    assert_eq!(
        callbacks.len(),
        oracle["pursuit"].as_object().unwrap().len()
    );
    Ok(())
}

/// 首次、到期前、到期、长帧和时钟回绕均只在思考入口抽取，未命中时额外消耗一次随机数。
#[test]
fn monster_ai_intelligence_clock() {
    let mut state = Intelligence::default();
    let start = i32::MAX - 2000;
    let mut rolls = [70, 2, 69, 90, 1].into_iter();
    for (elapsed, expected) in [
        (2999, None),
        (3000, Some(4)),
        (5999, Some(4)),
        (6000, None),
        (16000, Some(3)),
    ] {
        assert_eq!(
            state.update(start, start.wrapping_add(elapsed), [70, 3000], || rolls
                .next()
                .unwrap()),
            expected
        );
    }
    assert!(rolls.next().is_none());
}

/// 变量 17、53、54 在独立事件之间不共享，受击失败保留负一，无色技能的第二标志允许显式零值。
#[test]
fn monster_ai_event_defaults() {
    for event in [None, Some(Event::Hit(true)), Some(Event::Attack(false))] {
        assert_eq!(event_value(Field::Hit, event, || 0), Some(-1.));
        assert_eq!(event_value(Field::CubeItemNumber, event, || 0), Some(-1.));
        assert_eq!(event_value(Field::SecondType, event, || 0), Some(-1.));
    }
    assert_eq!(
        event_value(Field::Hit, Some(Event::Hit(false)), || 0),
        Some(1.)
    );
    assert_eq!(
        event_value(Field::SecondType, Some(Event::Cube(2, false)), || 0),
        Some(0.)
    );
    assert_eq!(
        event_value(Field::Distance, Some(Event::Cube(2, true)), || panic!()),
        Some(-1.)
    );
}
