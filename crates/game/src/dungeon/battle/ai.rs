//! 7AC930 的动作判定由控制者执行，返回的是脚本攻击序号，副本只接受状态包。
use crate::global::object::{GetDirection, GetState, getJob};
use super::*;
use dnf_pvf::monster::ai::{
    Context as AiContext, Decision, Field, OperatingValues, Operation, Query,
};

/// 4CDCC7 与 7AB30B 共用 +8 平面距离及 D263B8 的倍率，等于边界时可见。
pub(super) fn within_vision(from: [i32; 3], to: [i32; 3], vision: i32) -> bool {
    // D263B8 的 binary64 还原为分数，避免先舍入为双精度再经 C5C294 截断。
    // x87 的 10 和 500 分别得到 13 和 699，直接用 f64 运算会变成 14 和 700。
    let limit = crate::combat::targeting::vision_limit(vision);
    crate::global::motion::GetDistanceObject(from, to, false) <= limit
}

/// 546030、5462A0、545C32 的变量按本次回调隔离。
#[derive(Clone, Copy)]
pub(super) enum Event {
    Hit(bool),
    Attack(bool),
    Cube(i32, bool),
}

/// 545770 → 539FA0 每次把变量 16 清为 -1。54631D…54632F 只在攻击成功时写 1。
fn attack_success(event: Option<Event>) -> f32 {
    if matches!(event, Some(Event::Attack(false))) { 1. } else { -1. }
}

/// 539FA0 清空事件变量。545CDA、54632F 只在非 STUCK 时写入，54607C 仅在无色事件写两列。
fn event_value(field: Field, event: Option<Event>, distance: impl FnOnce() -> i32) -> Option<f32> {
    Some(match (field, event) {
        (Field::Hit, Some(Event::Hit(false))) => 1.,
        (Field::AttackSuccess, _) => attack_success(event),
        (Field::CubeItemNumber, Some(Event::Cube(n, _))) => n as f32,
        (Field::SecondType, Some(Event::Cube(_, second))) => i32::from(second) as f32,
        (Field::Distance, Some(Event::Hit(_) | Event::Attack(_))) => {
            i32::from(distance() >= 150) as f32
        }
        (Field::Hit | Field::CubeItemNumber | Field::SecondType | Field::Distance, _) => -1.,
        _ => return None,
    })
}

/// 7AC375、7ABFB0 的独立定时器和 +308C。保留有符号余数及切换后持续到下一次抽取的结果。
#[derive(Default)]
pub(super) struct Intelligence {
    last: Option<i32>,
    alternate: Option<i32>,
}

impl Intelligence {
    /// 7ACA25 在每次可行动的思考中执行一次，即使这次已经提交了攻击。
    fn update(&mut self, created: i32, now: i32, [chance, term]: [i32; 2], mut random: impl FnMut() -> u32) -> Option<i32> {
        if now.wrapping_sub(self.last.unwrap_or(created)) >= term {
            self.last = Some(now);
            self.alternate = if random() as i32 % 100 < chance {
                None
            } else {
                Some(random() as i32 % 3 + 2)
            };
        }
        self.alternate
    }
}

pub(super) struct Action {
    tree: Arc<Decision>,
    event: Option<Arc<Decision>>,
    destination: Option<Arc<Decision>>,
    destination_term: i32,
    keep_distance: i32,
    keep_range: Option<[i32; 4]>,
    vision: i32,
    back_vision: i32,
    term: i32,
    probability: i32,
    movement: [i32; 2],
}

impl Action {
    /// 548380 按难度取脚本，7AC9EE 调用槽 2。不把未支持的子树当成成功返回。
    pub(super) fn load(
        pvf: &Archive,
        doc: &Doc,
        owner: &str,
        difficulty: u8,
        values: &OperatingValues,
    ) -> Result<Option<Self>> {
        let pattern = doc.pattern(owner)?;
        let term = pattern.think_term;
        let [probability, chance, interval] = pattern.intelligence;
        let scripts = pattern.scripts(difficulty)?;
        let Some(Some(file)) = scripts.get(2) else {
            return Ok(None);
        };
        let event = match scripts.first() {
            Some(Some(path)) => Decision::load(pvf, values, owner, path)?,
            _ => None,
        };
        let destination = match scripts.get(1) {
            Some(Some(path)) => Decision::load(pvf, values, owner, path)?,
            _ => None,
        };
        // 548465 忽略 53A0C3 的失败标志。542550 的两个结果槽仍为 -1，
        // 53B2FA → 53B588 为假，542D4E 读到原值。缺文件时不改选其他攻击。
        let tree = if pvf.find(file).is_err() {
            Some(Arc::new(Decision::Return(-1)))
        } else {
            Decision::load(pvf, values, owner, file)?
        };
        let keep_range = doc
            .last("[keep range distance with target]")
            .map(|d| d.numbers())
            .transpose()?;
        Ok(tree.map(|tree| Self {
            keep_range,
            tree,
            event,
            destination,
            destination_term: pattern.destination_term,
            keep_distance: pattern.keep_distance,
            vision: pattern.vision,
            back_vision: pattern.back_vision,
            term,
            probability,
            movement: [chance, interval],
        }))
    }
}

impl Template {
    /// 7ABBC0 检查原始攻击序号。装载时略过的空动作不能让其余下标前移。
    pub(super) fn attack_slot(&self, index: usize) -> Option<usize> {
        self.skills.binary_search_by_key(&index, |s| s.index).ok()
    }
}

impl Monster {
    /// 压测仅对齐攻击起点，后续帧、触发器与创建对象仍走本机控制的正常路径。
    #[cfg(any(test, feature = "probe"))]
    pub fn probe_attack(&mut self, slot: usize, now: i32) -> Result<()> {
        let attack = self.data.attack_slot(slot).context("压测缺少攻击槽")?;
        self.switch(State::Attack(attack), now)
    }

    /// 501ED0 还检查 +25FC 的近端距离。7AB290 独立读取脚本视野和后方开关。
    pub(super) fn sees(&self, target: [i32; 3]) -> bool {
        let Some(action) = &self.data.action else {
            let Some(sight) = self.current_sight().filter(|&v| v != 0) else {
                return true;
            };
            // 501F90 的直接成功分支，保持距离超过视野时同样允许选中。
            let vision = self.data.keep_distance.map_or(sight, |v| v.max(sight));
            return within_vision(self.position(), target, vision);
        };
        if action.vision == 0 {
            return true;
        }
        let from = self.position();
        if action.back_vision == -1 && from[0] != target[0] && self.right != (target[0] > from[0]) {
            return false;
        }
        within_vision(from, target, action.vision)
    }

    /// 501DD4 与 4FB734 均从当前战斗对象的异常槽读取混乱，不使用创建时快照。
    pub(super) fn confused(&self) -> bool {
        self.statuses
            .as_ref()
            .is_some_and(|s| s.has(crate::character::active_status::ActiveStatus::Confuse))
    }
    /// 501967 → 50B660。状态零的旧式怪物先安排下一次检查，再筛选攻击候选。
    pub(super) fn attack_check(&mut self, now: i32, random: impl FnOnce() -> u32) -> bool {
        let Some(delay) = self.data.delay else {
            return now.wrapping_sub(self.next_attack) >= 0;
        };
        if self.data.skills.is_empty() || now.wrapping_sub(self.next_attack) < 0 {
            return false;
        }
        // 43E3F0 取队伍号。50B6DC 对 0..11 以外的队伍检查入场时间。
        if !self.in_player_team() && now.wrapping_sub(self.created) < 3000 {
            return false;
        }
        let spread = crate::numeric::truncate_i32(f64::from(delay) * f64::from(0.2_f32));
        // 原指令的 idiv 需要非零除数，零间隔声明不消耗随机数。
        let offset = if spread == 0 {
            0
        } else {
            (random() as i32).wrapping_rem(spread) - spread / 2
        };
        self.next_attack = now.wrapping_add(delay).wrapping_add(offset);
        true
    }

    /// 545770 在每次进入根脚本时重新取值，导入子树沿用同一份变量。
    fn ai_context(&self, target: [i32; 3], target_state: i32, random: u32) -> AiContext {
        AiContext {
            from: self.position(),
            to: target,
            right: self.right,
            hp: [self.hp, self.max_hp()],
            state: i32::from(self.state_packet().state),
            target_state,
            level: self.info.monster_level.into(),
            random: random as i32 % 100,
            command: self.order.as_ref().map_or(-1, |o| o.command),
        }
    }

    /// 50E5BF…50E685 的计时器供事件、周期思考共用。
    fn refresh_cooltimes(&mut self, now: i32) {
        let reduction=self.summoner_cooldown(now);
        // 5A7812 读取未修正的技能间隔乘 0.8。保留计时起点，离开范围立即恢复。
        let flit=self.info.monster_index==60030 && self.aura_changes.iter().any(|v|v.kind==30 && v.percent && v.value==20.);
        for (timer, skill) in self.attack_timers.iter_mut().zip(&self.data.skills) {
            let base=if flit {(f64::from(skill.cooltime)*0.8) as i32}else{skill.cooltime};
            timer.ready(super::summoner_support::cooltime(base,reduction), now);
        }
        for i in 0..self.data.skills.len() {
            if let Some(enabled)=self.knight_attack_enabled(self.data.skills[i].index,now){
                self.attack_timers[i].set_enabled(enabled);
            }
        }
    }

    /// 52B210 以脚本原下标检查开关，缺失的动作不视为可用。
    fn cooling(&self, id: usize) -> bool {
        self.data
            .attack_slot(id)
            .is_none_or(|i| !matches!(self.attack_timers[i], AttackTimer::Ready))
    }

    /// 7ACC70 与 7ACB80 共用事件树，按本次事件设置输入变量。
    pub(super) fn actor_event(
        &mut self,
        p: &PlayerCharacter,
        event: Event,
        now: i32,
    ) -> Result<()> {
        let r = &p.runtime;
        if self.huntress_trying() && matches!(event, Event::Attack(false)) {
            self.huntress_hit(p,now)?;
        }
        if matches!(event, Event::Attack(false)) && let Some(exec) = &mut self.proc_action {
            exec.hit = r.network_identity.map(crate::action::Key::Character);
        }
        if matches!(event, Event::Attack(false))
            && let Some(exec) = &mut self.act_movement
        {
            exec.hit = r.network_identity.map(crate::action::Key::Character);
            if let Some(key)=exec.hit {exec.state.grabbable.insert(key,crate::character::grab::Grab::eligible(r));}
        }
        let mut clock = r.damage.clock;
        self.hit_event(
            r.position(),
            GetState(&r.action).native_code(),
            event,
            now,
            || crate::random::next_time_random(None, &mut r.damage.random.borrow_mut(), &mut clock),
            |id| r.resources.statuses.has(id),
        )
        .map(|_| ())
    }

    /// 545967 在每次求根时允许检查自身。未分配异常表的怪物等价于各槽均未激活。
    fn own_ai_status(&self, id: i32) -> Option<f32> {
        use crate::character::active_status::ActiveStatus;
        let active = ActiveStatus::ai_matches(id, |s| self.statuses.as_ref().is_some_and(|t| t.has(s)))?;
        Some(i32::from(active) as f32)
    }

    /// 7ACCE0…7ACDDF 先求事件，再决定是否请求状态 8。非负返回值独立阻止常规受击。
    pub(super) fn hit_event(
        &mut self,
        target: [i32; 3],
        target_state: i32,
        event: Event,
        now: i32,
        mut random: impl FnMut() -> u32,
        target_status: impl Fn(crate::character::active_status::ActiveStatus) -> bool,
    ) -> Result<bool> {
        use crate::character::active_status::ActiveStatus;
        if matches!(event, Event::Attack(false)) {
            // +268→7F5600→+6EC→7F7490，非 STUCK 的原槽 3 在检查受体类型之前清除 +304C。
            if self.huntress_scream && matches!(self.state,State::Attack(i) if self.data.skills[i].index==3) {
                self.huntress_scream=false;
            }
            self.action_trigger(crate::action::Event::AttackSuccess, now);
        }
        if self.state == State::ComeIn || self.hp <= 0 || self.data.action.as_ref().is_none_or(|a| a.event.is_none()) {
            return Ok(false);
        }
        self.refresh_cooltimes(now);
        let action = self.data.action.as_ref().unwrap();
        let tree = action.event.as_ref().unwrap();
        let env = self.ai_context(target, target_state, random());
        let distance = || crate::global::motion::GetDistanceObject(self.position(), target, false);
        let mut window = self.ai_events.window;
        let index = tree.evaluate(
            env,
            &mut random,
            |id| self.cooling(id),
            |q| Some(self.query(q, target)),
            |op| {
                Some(match op {
                    // 5453A0 和 545C8A 都发生在 7ACF14 的常规伤害之前。
                    Operation::PreviousHp => self.hp as f32,
                    Operation::Value(field) => event_value(field, Some(event), distance)?,
                    // 546356 取 +22B4，不读动作序号 +20DC。4C1523 初始化为 -1。
                    Operation::MyAttack(id) => i32::from(
                        matches!(event, Event::Attack(_)) && self.ai_events.attack_skill == id,
                    ) as f32,
                    Operation::DamageCheck(min) => i32::from(window.check(min, now)) as f32,
                    Operation::MyActiveStatus(id) => {
                        self.own_ai_status(id)?
                    }
                    Operation::TargetActiveStatus(id) => {
                        i32::from(ActiveStatus::ai_matches(id, &target_status)?) as f32
                    }
                    _ => return None,
                })
            },
        );
        self.ai_events.window = window;
        let Some(index) = index else { return Ok(false) };
        let pass = random() as i32 % 100 < action.probability;
        if pass
            && now.wrapping_sub(self.created) >= 2000
            && let Ok(id) = usize::try_from(index)
            && let Some(slot) = self.data.attack_slot(id)
            && self.state != State::Attack(slot)
        {
            self.switch(State::Attack(slot), now)?;
        }
        Ok(index >= 0)
    }

    /// 545A20、545A60 以当前时刻重新计时，跨过多个间隔也只触发一次。
    fn take_interval(next: &mut i32, term: i32, now: i32) -> bool {
        if now.wrapping_sub(*next) < 0 {
            return false;
        }
        *next = now.wrapping_add(term);
        true
    }

    /// 7AC941、7AC9A8 先消费两个独立间隔。非站立时不计算落点，也不运行攻击树。
    pub(super) fn advance_busy_ai_clocks(&mut self, now: i32) {
        if let Some(action) = &self.data.action {
            Self::take_interval(&mut self.next_destination, action.destination_term, now);
            Self::take_interval(&mut self.next_think, action.term, now);
        }
    }

    /// 7AC9D1 仅在可行动的思考帧执行攻击树，7AC9F7 在求出返回值后才取随机数。
    pub(super) fn decide_attack(
        &mut self,
        target: [i32; 3],
        target_state: i32,
        now: i32,
        mut random: impl FnMut() -> u32,
        mut query: impl FnMut(&Monster, Query) -> i32,
    ) -> Option<usize> {
        let action = self.data.action.as_ref()?;
        if !Self::take_interval(&mut self.next_think, action.term, now) {
            return None;
        }
        let env = self.ai_context(target, target_state, random());
        self.refresh_cooltimes(now);
        let action = self.data.action.as_ref()?;
        let index = action
            .tree
            .evaluate(
                env,
                &mut random,
                |id| self.cooling(id),
                |q| Some(query(self, q)),
                |op| match op {
                    Operation::MyActiveStatus(id) => self.own_ai_status(id),
                    Operation::Value(field) => event_value(field, None, || 0),
                    _ => None,
                },
            )
            .unwrap_or(-1);
        // 7AC430 以入场计时器 +302C 限制最早攻击。概率比较以有符号整数执行。
        let selected = if random() as i32 % 100 < action.probability
            && now.wrapping_sub(self.created) >= 2000
        {
            usize::try_from(index).ok().and_then(|id| self.data.attack_slot(id))
        } else {
            None
        };
        // 7ACA77…7ACAA1 检查 +308C 的范围后固定 push 2，并不把抽到的 3 或 4 传给 546520。
        if let Some(value) = self.ai_events.intelligence.update(self.created, now, action.movement, &mut random) {
            self.route.reset();
            if (0..=13).contains(&value) {
                self.route.select(2, random, action.keep_range);
                self.destination_mode = Some(2);
            }
            return selected;
        }
        if selected.is_some() {
            return selected;
        }
        // 7ACA3B…7ACA75 未出招时进入槽 1。负数和越界结果不改写目的地类型。
        if let Some(tree) = &action.destination {
            let env = self.ai_context(target, target_state, random());
            let mut route = std::mem::take(&mut self.route);
            route.reset();
            if let Some(mode @ 0..=13) = tree.evaluate(
                env,
                &mut random,
                |id| self.cooling(id),
                |q| Some(query(self, q)),
                // 7ACA5C → 546140 → 545770 → 539FA0 每次清为 -1。
                // 只有攻击事件入口 54632F 写成功值，不能沿用上次命中或把未写字段当成缺少条件。
                |op| match op {
                    Operation::Value(field) => event_value(field, None, || 0),
                    Operation::MyActiveStatus(id) => self.own_ai_status(id),
                    _ => route.parameter(op).then_some(1.),
                },
            ) {
                route.select(mode, random, action.keep_range);
                self.destination_mode = Some(mode);
            }
            self.route = route;
        }
        None
    }

    /// 7AC9EE 前的目标搜索允许空结果。5458E9 仍提供状态 −1，友军计数和落点选择照常执行。
    pub(super) fn script_turn(
        &mut self,
        target: Option<([i32; 3], i32, bool, i32)>,
        map: &CNRDMap,
        dt: i32,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<()> {
        let destination = self.destination(
            target.map(|(pos, width, right, _)| (pos, width, right)), map, now, &mut random,
        );
        let walk = if target.is_none() && self.destination_mode.is_none() {
            self.pending_walk(now).unwrap_or(Walk::Direction([0; 2]))
        } else {
            self.tracking_walk(map, destination, now, &mut random)
        };
        let (pos, state) = target.map_or(([0; 3], -1), |(pos, _, _, state)| (pos, state));
        if let Some(slot) = self.decide_attack(pos, state, now, random, |m, q| m.query(q, pos)) {
            self.switch(State::Attack(slot), now)?;
            #[cfg(test)]
            if self.state == State::Attack(slot) {
                self.ai_events.periodic_attack = Some(self.data.skills[slot].index);
            }
            return Ok(());
        }
        self.move_to(map, walk, dt, now)
    }

    /// 545A60 和 7ABC10 在下一次思考之前按独立间隔计算落点，移动期间不追着目标逐帧重算。
    pub(super) fn destination(
        &mut self,
        target: Option<([i32; 3], i32, bool)>,
        map: &CNRDMap,
        now: i32,
        random: impl FnMut() -> u32,
    ) -> [i32; 3] {
        let fallback = target.map_or_else(|| self.position(), |(pos, _, _)| pos);
        let Some(action) = &self.data.action else {
            return fallback;
        };
        if Self::take_interval(&mut self.next_destination, action.destination_term, now) {
            // 7ABC76 → 5010A0 重新登记起点和落点，方向命令独立于槽 1 的下一次思考。
            self.control.heading = None;
            let Some(mode) = self.destination_mode else {
                return fallback;
            };
            let foot = self.footprint();
            self.route.calculate(
                mode,
                foot,
                self.right,
                target,
                self.source(),
                &self.ai_events.scene,
                map,
                foot.position[2],
                action.keep_distance,
                action.keep_range,
                now,
                self.confused(),
                &mut false,
                random,
            );
        }
        if self.destination_mode.is_none() {
            fallback
        } else {
            self.route.destination(self.position())
        }
    }
}

/// 53BB92 所需的对象字段。将角色的只读字段与随机源分开借用。
#[derive(Clone, Copy)]
pub(super) struct Actor {
    pub(super) position: [i32; 3],
    pub(super) team: i32,
    pub(super) kind: i32,
    pub(super) index: i32,
    pub(super) alive: bool,
    pub(super) width: i32,
    pub(super) right: bool,
}
impl Actor {
    /// 53B384 与 53BB92 在怪物和角色上使用同一套选区、类型和敌我关系。
    pub(super) fn accepts(
        self,
        query: Query,
        from: [i32; 3],
        right: bool,
        attacker_team: i32,
        confused: bool,
        character: bool,
        same: bool,
    ) -> bool {
        let (area, team, kind, index) = match query {
            Query::Enemies(area) => (area, -1, 100, -1),
            Query::Count {
                area,
                team,
                kind,
                index,
            } => (area, team, kind, index),
            _ => return false,
        };
        let a = self;
        if matches!(query, Query::Enemies(_)) && (!a.alive || a.kind == 3) {
            return false;
        }
        // 53BD86 对指定角色、怪物和召唤物检查 +400；物件检查 +68。类型 all 直接进 53BD94。
        if kind != 100 && (!a.alive || kind != a.kind || index != -1 && index != a.index)
        {
            return false;
        }
        if !area.contains(from, a.position, right) {
            return false;
        }
        match team {
            -1 => crate::combat::relation::EnemyRelationContext {
                target_present: true,
                attribute_source_present: true,
                attribute_source_is_target: same,
                attribute_source_confused: confused,
                target_flags: if matches!(a.kind, 1 | 4) { 0x111 } else { 0 },
                mode: 0,
                attacker_character_present: character,
                target_character_present: matches!(a.kind, 1 | 4),
                mode6_relation_flag: false,
                attacker_team,
                target_team: a.team,
            }
            .is_enemy(|_| {}),
            0 => a.team == 200,
            1 => a.team == attacker_team,
            100 => true,
            _ => false,
        }
    }

    /// 怪物事件与地图 APC 共用本帧只读快照。物件保留所属角色或怪物的队伍。
    pub(super) fn snapshot(
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        monsters: &[Monster],
        apcs: &[Apc],
        map: &[Self],
    ) -> Arc<[(Option<[u16; 2]>, Self)]> {
        let mut out = Vec::new();
        let mut include = |id, actor: Self, w: &ObjectWorld, present: bool| {
            if present {
                out.push((id, actor));
            }
            for o in &w.instances {
                out.push((
                    Some(o.local_identity()),
                    Self {
                        position: o.position(),
                        width: o.width.unwrap_or_default()[0],
                        right: o.motion.right,
                        team: o.team.unwrap_or(actor.team),
                        kind: 3,
                        index: o.definition.index as i32,
                        alive: !o.dead,
                    },
                ));
            }
        };
        for p in std::iter::once(player).chain(others.iter().copied()) {
            include(p.runtime.network_identity, Self::player(p), &p.objects, true);
        }
        // 53BB92 按房间实例枚举。死亡结算只移除怪物本体，不移除仍在等待行为的 OBJ。
        for m in monsters.iter().filter(|m| m.active() && (!m.acknowledged || !m.objects.instances.is_empty())) {
            include(Some(m.identity()), Self::monster(m), &m.objects, !m.acknowledged);
        }
        for a in apcs.iter().filter(|a| !a.acknowledged && !a.unsummoning()) {
            include(
                Some(a.identity()),
                Self {
                    team: a.team.into(),
                    kind: 1,
                    index: a.getAICharacterIndex().into(),
                    ..Self::player(&a.player)
                },
                &a.player.objects,
                true,
            );
        }
        out.extend(map.iter().copied().map(|a| (None,a)));
        out.into()
    }
    /// 53BD30 角色下标由职业取得。
    pub(super) fn player(p: &PlayerCharacter) -> Self {
        Self {
            position: p.runtime.position(),
            width: p.runtime.footprint[0],
            right: GetDirection(&p.runtime.resources) == MovementDirection::Right,
            team: p.runtime.combat_team().into(),
            kind: 4,
            index: getJob(&p.skill_environment),
            alive: !p.runtime.hp.dead,
        }
    }
    /// 53BCE8、53BD60 以 +2CF8 分开频道怪物和召唤物。
    fn monster(m: &Monster) -> Self {
        Self {
            position: m.position(),
            width: m.data.width[0],
            right: m.right,
            team: m.team().into(),
            kind: if m.summon.is_some() { 5 } else { 2 },
            index: m.info.monster_index.into(),
            alive: m.hp > 0,
        }
    }
}

impl Monster {
    /// 53B698…53B72E 事件与周期入口共用实例上的触发器开关。
    fn trigger_enabled(&self, id: usize, index: usize) -> i32 {
        i32::from(self.data.attack_slot(id).is_some_and(|slot| {
            self.data.skills[slot].motion.triggers.enabled(
                &self.trigger_overrides,
                crate::action::TriggerAction::Attack(id),
                index,
            )
        }))
    }

    /// 53B357、53B384 和 53BB92 共用本帧场景，只在求到对应分支时遍历。
    pub(super) fn query(&self, query: Query, target: [i32; 3]) -> i32 {
        match query {
            Query::AttackEnabled(id, index) => self.trigger_enabled(id, index),
            Query::TargetDistance => crate::global::motion::GetDistanceObject(self.position(), target, false),
            Query::PartySize => self.ai_events.members as i32,
            Query::Enemies(_) | Query::Count { .. } => {
                let from = self.position();
                let team = self.team().into();
                let confused = self.confused();
                let me = Some(self.identity());
                self.ai_events
                    .scene
                    .iter()
                    .filter(|(id, a)| {
                        a.accepts(query, from, self.right, team, confused, false, *id == me)
                    })
                    .count() as i32
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 分别统计主体、完整编译和回放入口，防止把回放忽略的行为算作完整支持。
    #[test]
    fn act_archive() -> Result<()> {
        use crate::action::{Motion, Program};
        use dnf_pvf::action::ActionDocument;
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let mut counts = [[0usize; 4]; 2];
        let mut failures = Vec::new();
        let mut reasons = BTreeMap::new();
        for e in pvf.entries().iter().filter(|e| e.path.ends_with(".act")) {
            let row = &mut counts[usize::from(!e.path.starts_with("monster/"))];
            let raw = pvf.read_entry(e)?;
            let doc = crate::action::playback_document(&raw)?;
            row[0] += 1;
            match Motion::playback(&doc) {
                Ok(_) => row[1] += 1,
                Err(err) => failures.push(format!("{} {err}", e.path)),
            }
            row[2] += usize::from(Program::compile(&ActionDocument::parse(&raw)?).is_ok());
            match Program::compile_for_playback(&doc) {
                Ok(_) => row[3] += 1,
                Err(error) => {
                    let message = error.to_string();
                    let reason = message
                        .split_once(": ")
                        .map_or(message.as_str(), |(_, tail)| tail);
                    *reasons.entry(reason.to_owned()).or_insert(0) += 1;
                }
            }
        }
        println!(
            "ACT total, motion, strict, playback {counts:?} errors {:?}",
            &failures[..failures.len().min(12)]
        );
        assert_eq!([counts[0][0], counts[1][0]], [4346, 3222]);
        assert!(failures.is_empty());
        assert!(reasons.is_empty(), "ACT playback diagnostics {reasons:?}");
        for row in counts {
            assert_eq!(row[0], row[1]);
            assert_eq!(row[3], row[0]);
        }
        Ok(())
    }

    /// 全归档检查实际引用的普通难度动作树，以及含攻击指令的怪物 ACT 及其 ATK 依赖。
    #[test]
    fn mob_action_archive() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let values = OperatingValues::load(&pvf)?;
        let mut coverage = [[[0; 3]; 4]; 4];
        let mut actions = 0;
        let mut missing = 0;
        let mut decisions = 0;
        let mut messages = [0usize; 2];
        let mut resets = 0;
        let mut changes = 0;
        for entry in pvf.entries() {
            let p = &entry.path;
            if p.ends_with(".mob") {
                let doc = Doc::parse(&pvf.read_entry(entry)?)?;
                let pattern = doc.pattern(p)?;
                for (difficulty, slots) in coverage.iter_mut().enumerate() {
                    for (slot, file) in pattern
                        .scripts(difficulty as u8)?
                        .iter()
                        .take(4)
                        .enumerate()
                    {
                        let Some(file) = file else { continue };
                        let missing_entry = pvf.find(file).is_err();
                        let compiled = Decision::load(&pvf, &values, p, file)?.is_some();
                        slots[slot][0] += 1;
                        slots[slot][1] += usize::from(missing_entry);
                        slots[slot][2] += usize::from(compiled);
                        if slot != 2 {
                            continue;
                        }
                        if difficulty == 0 {
                            actions += 1;
                            missing += usize::from(missing_entry);
                            decisions += usize::from(compiled);
                        }
                        let installed = Action::load(&pvf, &doc, p, difficulty as u8, &values)?;
                        if missing_entry {
                            assert!(
                                matches!(
                                    installed.as_ref().map(|a| a.tree.as_ref()),
                                    Some(Decision::Return(-1))
                                ),
                                "{file}"
                            );
                        } else if !compiled {
                            println!("unhandled {difficulty} {p} -> {file}");
                        } else {
                            assert!(installed.is_some(), "{file}");
                        }
                    }
                }
            } else if p.starts_with("monster/") && p.ends_with(".act") {
                let raw = pvf.read_entry(entry)?;
                let doc = crate::action::playback_document(&raw)
                    .with_context(|| p.clone())?;
                crate::action::FrameTriggers::read(&doc).with_context(|| p.clone())?;
                if doc
                    .behaviors
                    .iter()
                    .flatten()
                    .any(|r| r.tag == "[ETC_COMMAND]")
                {
                    messages[0] += 1;
                    messages[1] +=
                        usize::from(crate::action::Program::monster_messages(&doc).is_some());
                }
                let frames =
                    crate::action::Program::frame_attacks(&doc).with_context(|| p.clone())?;
                resets += frames.resets.len();
                changes += frames.files.len();
                for name in frames.files.values() {
                    let path = relative(p, name)?;
                    AttackInfo::from_script(&pvf.read(&path)?).with_context(|| path)?;
                }
            }
        }
        println!(
            "MOB AI {decisions}/{actions}, missing {missing}, ACT resets {resets}, ATK changes {changes}"
        );
        println!("MOB slots {coverage:?}, ACT ETC_COMMAND {messages:?}");
        assert_eq!(coverage[0][2], [actions, missing, decisions]);
        assert_eq!(missing, 10);
        assert_eq!(messages[0], 40);
        assert_eq!(messages[1], 40);
        for slots in coverage {
            assert_eq!(slots[0], [440, 10, 430]);
            assert_eq!(slots[1], [440, 3, 437]);
            assert_eq!(slots[2], [440, 10, 430]);
            assert_eq!(slots[3], [440, 2, 438]);
        }
        assert_eq!(actions, 440);
        assert!(decisions == 430 && resets >= 467 && changes >= 19);
        Ok(())
    }

    /// 原始动作脚本的冷却、概率和计时均由实例处理，测试不依赖系统时钟。
    #[test]
    fn mob_ai_action() -> Result<()> {
        assert_eq!(attack_success(Some(Event::Attack(false))), 1.);
        assert_eq!(attack_success(None), -1.);
        assert_eq!(attack_success(Some(Event::Attack(true))), -1.);
        assert_eq!(attack_success(Some(Event::Hit(false))), -1.);
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let path = "monster/newmonsters/aganzo/pubman/gang3.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let action = Action::load(&pvf, &doc, path, 0, &OperatingValues::load(&pvf)?)?
            .context("missing AI action")?;
        assert_eq!((action.term, action.probability), (500, 50));
        assert_eq!(
            action.tree.run(
                AiContext {
                    from: [0; 3],
                    to: [100, 0, 0],
                    right: true,
                    hp: [1, 1],
                    state: 0,
                    target_state: 0,
                    level: 1,
                    random: 0,
                    command: -1
                },
                || panic!(),
                |_| false,
                |_| panic!()
            ),
            0
        );
        Ok(())
    }

    /// 逐一装载原档中写累计窗口的四个动作。LIMIT 1 不随动画回环重启。
    #[test]
    fn mob_damage_trigger_archive() -> Result<()> {
        use crate::action::{Event, FrameTriggers, TriggerAction, TriggerOverrides};
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let mut facing = Doc::parse(b"[is direction to move] 0")?.facing()?;
        for (file, enter, frame, repeat) in [
            ("bwanga/action/move.act", None, Some(5000), Some(5000)),
            ("bwanga/action/move2.act", None, Some(5000), Some(5000)),
            (
                "bantu/_buffalomalaga/action/move.act",
                Some(2000),
                None,
                None,
            ),
            (
                "goblinkingdom/golgo/action/nochair_stay.act",
                None,
                Some(3000),
                None,
            ),
        ] {
            let path = format!("monster/newmonsters/{file}");
            let doc = crate::action::playback_document(&pvf.read(&path)?)?;
            let triggers = FrameTriggers::read(&doc)?;
            let mut flags = TriggerOverrides::default();
            let mut dispatch = |event, now, frame| {
                triggers.dispatch(
                    &mut flags,
                    &mut facing,
                    TriggerAction::Move,
                    event,
                    frame,
                    now,
                    0,
                    0.,
                )
            };
            assert_eq!(dispatch(Event::Enter, 0, 0), enter, "{file}");
            assert_eq!(dispatch(Event::Frame(0), 0, 0), frame, "{file}");
            // AE788A 同帧重复采样不能重置。观察到非零帧后再回零才是新一轮。
            assert_eq!(dispatch(Event::Frame(0), 100, 0), None, "{file}");
            dispatch(Event::Tick, 250, 1);
            assert_eq!(dispatch(Event::Frame(0), 500, 0), repeat, "{file}");
            assert_eq!(dispatch(Event::Enter, 1000, 0), enter, "{file}");
            assert_eq!(dispatch(Event::Frame(0), 1000, 0), frame, "{file}");
        }
        Ok(())
    }

    /// 同一 ACT 的两个实例分别持有开关。前一个实例关闭自身后，另一个仍可触发。
    #[test]
    fn mob_act_flags() -> Result<()> {
        use crate::action::{FrameTriggers, TriggerAction, TriggerOverrides};
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let doc = crate::action::playback_document(
            &pvf.read("monster/newmonsters/snowman/frenken/action/howl.act")?,
        )?;
        let triggers = FrameTriggers::read(&doc)?;
        let action = TriggerAction::Attack(5);
        let mut facing = Doc::parse(b"[is direction to move] 0")?.facing()?;
        let mut first = TriggerOverrides::default();
        let second = TriggerOverrides::default();
        assert!(triggers.enabled(&first, action, 0));
        assert!(!triggers.enabled(&first, action, 1));
        triggers.enter(&mut first, &mut facing, action, 0);
        assert!(triggers.enabled(&first, action, 0));
        triggers.enter(&mut first, &mut facing, action, 1);
        assert!(!triggers.enabled(&first, action, 0));
        assert!(triggers.enabled(&second, action, 0));
        let doc = crate::action::playback_document(
            &pvf.read("monster/newmonsters/ranjerus/jeff/action/oder_comeon.act")?,
        )?;
        let triggers = FrameTriggers::read(&doc)?;
        assert!(facing.by_target);
        triggers.enter(&mut first, &mut facing, TriggerAction::Attack(0), 1);
        assert!(!facing.by_target);
        let mob = Doc::parse(&pvf.read("monster/newmonsters/slime/slime_firm/slime_firm.mob")?)?;
        let dur = mob.durability()?;
        assert_eq!(dur.initial(400), 5);
        assert_eq!(dur.hit(100), 1);
        Ok(())
    }
}

#[cfg(test)]
mod audit;
