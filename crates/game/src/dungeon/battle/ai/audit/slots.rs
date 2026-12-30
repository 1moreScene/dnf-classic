//! 记录正式模板安装的决策树、动作和攻击表，供 tests/test_monster_ai_slots.py 按原槽追溯。
use super::*;
use serde_json::Value;
use std::fs::File;
use std::io::BufWriter;

pub(super) struct Audit {
    out: BufWriter<File>,
    cases: BTreeMap<String, Vec<Case>>,
}

/// 递归列出决策树每条返回路径，保留短路顺序与导入位置。
fn branches(node: &Decision, path: &mut Vec<String>, out: &mut Vec<Value>) {
    match node {
        Decision::Return(id) => {
            if *id >= 0 {
                out.push(json!([id, path]));
            }
        }
        Decision::Import(tree) => {
            path.push("Import".into());
            branches(tree, path, out);
            path.pop();
        }
        Decision::Think(condition, yes, no) => {
            for (prefix, child) in [("+", yes), ("-", no)] {
                path.push(format!("{prefix}{condition:?}"));
                branches(child, path, out);
                path.pop();
            }
        }
    }
}

/// 收集主体和消息分别装入的行为。部分消息表与移动表来自同一份 ACT。
fn actions(
    owner: &Monster,
    rank: u8,
) -> (
    BTreeMap<String, Vec<Value>>,
    BTreeMap<String, BTreeMap<String, Value>>,
) {
    let data = &owner.data;
    let mut emitted = BTreeMap::new();
    let mut out = BTreeMap::new();
    let mut visit = |label: String, m: &Motion| {
        let mut list = Vec::new();
        for p in [m.movement.as_deref(), m.messages.as_deref()]
            .into_iter()
            .flatten()
        {
            for e in p.attack_edges() {
                if !list.contains(&e) {
                    list.push(e);
                }
            }
        }
        if !list.is_empty() {
            if rank == 0
                && let Some(p) = &m.movement
                && list.iter().any(|e| {
                    e["command"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("AttackAction"))
                })
            {
                emitted.insert(label.clone(), dispatch(owner, p, m.clip.frames.len()));
            }
            out.insert(label, list);
        }
    };
    visit("待机".into(), &data.idle);
    for (label, motion) in [
        ("移动", data.walk.as_ref()),
        ("跳跃", data.jump_motion.as_deref()),
        ("坐下", data.sitting.as_ref()),
        ("倒地", data.down.as_ref()),
        ("受击1", data.damage[0].as_ref()),
        ("受击2", data.damage[1].as_ref()),
    ] {
        if let Some(body) = motion {
            visit(label.into(), body);
        }
    }
    for s in &data.skills {
        visit(format!("攻击{}", s.index), &s.motion);
    }
    for (i, m) in &data.custom {
        visit(format!("CUSTOM{i}"), m);
    }
    for ((_, f), m) in &data.action_files {
        visit(f.clone(), m);
    }
    if let Some(def) = &data.proc_action {
        let list = def.program.attack_edges();
        if !list.is_empty() {
            out.insert("处理动作".into(), list);
        }
    }
    (out, emitted)
}

impl Audit {
    /// 只有显式指定输出时才增加逐槽检查，原来的登记表可独立生成。
    pub(super) fn open() -> Result<Option<Self>> {
        let Some(file) = std::env::var_os("MONSTER_SLOT_TRACE") else {
            return Ok(None);
        };
        Ok(Some(Self {
            out: BufWriter::new(File::create(file)?),
            cases: if let Some(input) = std::env::var_os("MONSTER_SLOT_INPUTS") {
                serde_json::from_reader(File::open(input)?)?
            } else {
                BTreeMap::new()
            },
        }))
    }

    /// 使用原槽而非压缩后的向量索引，将声明和角色实际使用的表并排输出。
    pub(super) fn inspect(
        &mut self,
        pvf: &Archive,
        m: &Monster,
        rank: u8,
        path: &str,
        doc: &Doc,
    ) -> Result<()> {
        let mut tree = Vec::new();
        let mut event = Vec::new();
        if let Some(action) = &m.data.action {
            branches(&action.tree, &mut Vec::new(), &mut tree);
            if let Some(root) = &action.event {
                branches(root, &mut Vec::new(), &mut event);
            }
        }
        let mut skills = Vec::new();
        let tag = doc
            .0
            .iter()
            .rev()
            .find(|d| matches!(d.tag.as_str(), "[attack action]" | "[action list]"))
            .map(|d| d.tag.as_str());
        let mut selected = vec![];
        if let Some(list) = self.cases.get(&format!("{}-{rank}", m.info.monster_index)) {
            for case in list {
                selected.push(case.run(pvf, m)?);
            }
        }
        for skill in &m.data.skills {
            let i = skill.index;
            let kind = m
                .data
                .attack_kinds
                .get(i)
                .map(|k| json!([k.parameters, k.ranges, k.enabled]));
            let act = match (doc.resource(path, "[attack motion]", i)?, tag) {
                (None, Some(name)) => doc.resource(path, name, i)?,
                _ => None,
            };
            skills.push(json!({"slot":i,"body":skill.motion.body,"act":act,"probe":(rank==0).then(||native(m,skill)),"kind":kind,"enabled":skill.enabled,"cool":skill.cooltime,
                "enemy":skill.attack.as_ref().map(|a|a.attack_enemy),"friend":skill.attack.as_ref().map(|a|a.attack_friend)}));
        }
        let (edges, emitted) = actions(m, rank);
        let transitions = if rank == 0 && m.data.action.is_none() {
            native_entries(m)?
        } else {
            vec![]
        };
        let row = json!({"id":m.info.monster_index,"rank":rank,"hp":m.max_hp(),"level":m.info.monster_level,
            "transitions":transitions,"selected":selected,"tag":tag,"probability":m.data.action.as_ref().map(|a|a.probability),"tree":tree,"event":event,"skills":skills,"edges":edges,"emitted":emitted,"keep":m.data.keep_distance,"sight":m.sight,"delay":m.data.delay});
        writeln!(self.out, "{row}")?;
        Ok(())
    }
}

/// 仅设置进入根脚本前的外界条件。原动作表、脚本求值、查询和换招均由怪物实例完成。
#[derive(serde::Deserialize)]
struct Case {
    slot: usize,
    root: String,
    level: u16,
    percent: i32,
    state: i32,
    target: i32,
    delta: [i32; 2],
    draws: Vec<u32>,
    cool: Vec<usize>,
    command: i32,
    damage: i32,
    cube: i32,
    status: i32,
    #[serde(default)]
    abnormal: bool,
    actors: Vec<[i32; 4]>,
    switches: Vec<(usize, usize, bool)>,
}

impl Case {
    /// 不将期望槽传入任何选招函数。区分真实初始开关和为检查分支而提供的外部开关。
    fn run(&self, pvf: &Archive, prototype: &Monster) -> Result<Value> {
        let mut info = prototype.info.clone();
        info.monster_level = self.level.try_into()?;
        let mut m = Monster::spawn(prototype.data.clone(), info, prototype.position(), true, 0)?;
        m.right = true;
        m.switch(
            match self.state {
                3 => State::Knockback(0),
                4 => State::Damage,
                _ => State::Waiting,
            },
            0,
        )?;
        let now = 20000;
        if self.abnormal {
            use crate::character::active_status::{ActiveStatus, ActiveStatuses};
            let mut statuses = ActiveStatuses::load(pvf)?;
            // 短时灼伤仅提供异常 18 的一个实际成员，不替换条件求值器。
            let status = crate::attack::AttackActiveStatus {
                status: 9,
                level: 1,
                probability: 100.,
                duration: 2,
                parameters: vec![0, 1, 1, 1],
            };
            statuses.set_monster(ActiveStatus::Burn, &status, m.status_source(), now - 1)?;
            ensure!(statuses.has(ActiveStatus::Burn));
            m.statuses = Some(Box::new(statuses));
        }
        if self.command >= 0 {
            m.order = Some(commands::Order::new(self.command, 0, None, 0));
        }
        for &slot in &self.cool {
            if let Some(i) = m.data.attack_slot(slot) {
                m.attack_timers[i].start(m.data.skills[i].cooltime, now - 1);
            }
        }
        let mut overrides = vec![];
        for &(slot, index, on) in &self.switches {
            if m.trigger_enabled(slot, index) != i32::from(on) {
                m.trigger_overrides.probe_attack(slot, index, on);
                overrides.push((slot, index, on));
            }
        }
        if self.damage > 0 {
            m.ai_events.window.start(2, now - 1);
            m.ai_events.window.add_damage(self.damage, now - 1);
        }
        m.hp = ((i64::from(m.max_hp()) * i64::from(self.percent) / 100) as i32).max(1);
        let [x, y, z] = m.position();
        let target = [x + self.delta[0], y + self.delta[1], z];
        let actor = |position, kind, index, team| Actor {
            position,
            kind,
            index,
            team,
            alive: true,
            right: false,
            width: 0,
        };
        let team = i32::from(m.team());
        let mut scene = vec![
            (Some(m.identity()), Actor::monster(&m)),
            (Some([0x111, 11]), actor(target, 4, 0, team ^ 1)),
        ];
        for &[kind, id, dx, dy] in &self.actors {
            scene.push((
                None,
                actor(
                    [x + dx, y + dy, z],
                    kind,
                    id,
                    if kind == 4 { team ^ 1 } else { team },
                ),
            ));
        }
        m.ai_events.scene = scene.into();
        let mut draws = self.draws.iter().copied();
        let random = || draws.next().unwrap_or(0);
        let chosen = if self.root == "周期" {
            m.decide_attack(target, self.target, now, random, |m, q| m.query(q, target))
        } else {
            let event = match self.root.as_str() {
                "命中" => Event::Attack(false),
                "无色" => Event::Cube(self.cube, false),
                "受击" if native_rtti::ai_hit_event(m.info.monster_index.into()) => {
                    Event::Hit(false)
                }
                _ => return Ok(json!([self.slot, null, "未分派"])),
            };
            m.hit_event(target, self.target, event, now, random, |s| {
                s as i32 == self.status
            })?;
            if let State::Attack(i) = m.state {
                Some(i)
            } else {
                None
            }
        };
        Ok(json!([
            self.slot,
            chosen.map(|i| m.data.skills[i].index),
            overrides
        ]))
    }
}

/// 50E9B0、50A2A6、4EA05B 及 500DD0 使用新生实例，避免上个条件回调留下开关或攻击状态。
fn native_entries(m: &Monster) -> Result<Vec<Value>> {
    let mut result = vec![];
    let fresh = || Monster::spawn(m.data.clone(), m.info.clone(), m.position(), true, 0);
    for hp in [0, 2] {
        for allies in 0..=2 {
            let mut p = fresh()?;
            p.apply_condition([hp, allies]);
            for (idx, s) in p.data.skills.iter().enumerate() {
                let Some(k) = p.data.attack_kinds.get(s.index) else {
                    continue;
                };
                let rate = p.condition_chance(s.index, k.parameters[0]);
                let open = p.attack_timers[idx].ready(s.cooltime, i32::MAX / 2);
                if open != s.enabled || rate != k.parameters[0] {
                    result.push(json!([s.index, "500DD0", hp, allies, open, rate]));
                }
            }
        }
    }
    if !m.data.counters.is_empty() {
        for low in [false, true] {
            for ranged in [false, true] {
                for roll in [0, 99] {
                    let mut p = fresh()?;
                    if low {
                        p.hp = 1;
                    }
                    p.advance_counter();
                    let hit = AttackInfo {
                        damage_reaction: 1,
                        ..Default::default()
                    };
                    if p.counter_on_hit(&hit, ranged, 20000, || roll)?
                        && let State::Attack(i) = p.state
                    {
                        result.push(json!([
                            p.data.skills[i].index,
                            "50A2A6",
                            p.hp,
                            ranged,
                            roll
                        ]));
                    }
                }
            }
        }
    }
    if m.data.attack_motion.hold_warp.is_some() {
        let mut p = fresh()?;
        p.warp_cube(Some([0x111, 11]), 20000)?;
        if let State::Attack(i) = p.state {
            result.push(json!([p.data.skills[i].index, "4EA05B"]));
        }
    }
    Ok(result)
}

/// 直接对照 504E30、505800。记录双向外框、内框和三列概率，开关、冷却和派生回调分列。
fn native(m: &Monster, skill: &Skill) -> Value {
    let Some(k) = m.data.attack_kinds.get(skill.index) else {
        return Value::Null;
    };
    let [[f, a], [b, h], [u, c], [d, e]] = k.ranges;
    let keep = m.data.keep_distance.unwrap_or(0);
    let mut points = vec![];
    let [x, y, z] = m.position();
    let team = m.team();
    let odds = m.condition_chance(skill.index, k.parameters[0]);
    for right in [true, false] {
        let sign = if right { 1 } else { -1 };
        let left = sign * (keep - b - 5);
        let edge = sign * (keep + f + 5);
        let inside = [left, edge, 0, -a, h]
            .into_iter()
            .find(|&dx| vehicle::attack_area(k.ranges, [dx, -u - 3], [20, 12], right, keep))
            .unwrap_or(left);
        for [dx, dy] in [
            [left, -u - 3],
            [left - sign, -u - 3],
            [edge, d + 3],
            [edge + sign, d + 3],
            [0, 0],
            [-a, -c],
            [h, e],
            [-a + 1, -c + 1],
            [h - 1, e - 1],
            [inside, -u - 4],
            [inside, d + 4],
        ] {
            let area = vehicle::attack_area(k.ranges, [dx, dy], [20, 12], right, keep);
            points.push(json!([right, dx, dy, area]));
        }
    }
    let mut draws = vec![];
    let [dx, dy] = points
        .iter()
        .find(|v| v[0] == m.right && v[3] == true)
        .map(|v| [v[1].as_i64().unwrap() as i32, v[2].as_i64().unwrap() as i32])
        .unwrap_or_default();
    for (flags, t) in [(0x111, team ^ 1), (0x221, team ^ 1), (0x211, team)] {
        let target = events::AttackTarget {
            position: [x + dx, y + dy, z],
            size: [20, 12],
            team: t,
            flags,
        };
        let rate = if flags == 0x221 {
            k.parameters[2]
        } else {
            odds
        };
        let threshold = (rate * 100.).ceil() as u32;
        for n in [0, threshold.saturating_sub(1), threshold.min(9999), 9999] {
            let mut count = 0;
            let ok = m.attack_kind(skill, k, std::iter::once(&target), || {
                count += 1;
                n
            });
            draws.push(json!([flags, n, count, ok]));
        }
    }
    json!({"points":points,"samples":draws,"delta":[dx,dy],"right":m.right,"odds":odds,
        "empty":m.attack_kind(skill,k,std::iter::empty(),||0)})
}

/// 从前置 ACT 的受体、帧和事件求实际命令，不指定期望攻击。按命令发出计数，不视为实战选槽。
fn dispatch(owner: &Monster, p: &crate::action::Program, frames: usize) -> BTreeMap<String, Value> {
    use crate::action::{Command, Event, Key, Kind, Subject};
    let mut out = BTreeMap::new();
    let mut me = owner.instance_candidate();
    let id = [0x111, 11];
    let target = Key::Character(id);
    me.ai_target = Some(target);
    me.right = true;
    let [x, y, _] = me.position;
    for seed in 0..24 {
        let mut random = crate::random::SeededRandom { seed };
        let mut vars = BTreeMap::new();
        let mut state = crate::action::State::new(p, 0);
        let dx = [20, 120, 300, -30][seed as usize % 4];
        let height = [0, 100, 0][seed as usize % 3];
        me.position[2] = height;
        if seed >= 12 {
            me.hp = Some(1);
        }
        let actor = crate::action::Candidate {
            key: target,
            network: Some(id),
            kind: Kind::Character(0),
            team: Some(me.team.unwrap_or(0) ^ 1),
            position: [x + dx, y, 0],
            ai_target: None,
            right: false,
            ..me
        };
        let mut subject = Subject {
            frame: 0,
            me,
            objects: &[actor],
            master: None,
            hit: None,
            attacker: None,
            removed: None,
        };
        let events = std::iter::once(Event::Enter)
            .chain((0..frames).flat_map(|i| {
                [
                    Event::Frame(i),
                    Event::Tick,
                    Event::Tick,
                    Event::AttackSuccess,
                ]
            }))
            .chain([Event::End]);
        for (tick, event) in events.enumerate() {
            if let Event::Frame(frame) = event {
                subject.frame = frame as i32;
            }
            if event == Event::AttackSuccess {
                subject.hit = Some(target);
            }
            let mut stop = false;
            for cmd in state.dispatch(p, event, tick as i32, &mut vars, &mut random, &subject) {
                if let Command::AttackAction(number, end) = cmd {
                    let slot = number.draw(&mut random);
                    out.entry(slot.to_string()).or_insert_with(|| {
                        json!([
                            seed,
                            dx,
                            height,
                            me.hp,
                            subject.frame,
                            format!("{event:?}"),
                            end
                        ])
                    });
                    stop |= !end;
                }
            }
            if stop {
                break;
            }
        }
    }
    out
}
