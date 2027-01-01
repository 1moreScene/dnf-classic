//! 7AC930 在各席更新脚本目标和决策，7AC448 只允许控制者提交攻击。
use dnf_pvf::equipment::change_status as stat;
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
    pub(super) destination_term: i32,
    pub(super) targeting: dnf_pvf::monster::ai::character::Targeting,
    pub(super) change_target: bool,
    keep_distance: i32,
    keep_range: Option<[i32; 4]>,
    vision: i32,
    back_vision: i32,
    pub(super) term: i32,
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
        let targeting = dnf_pvf::monster::ai::character::Targeting::for_monster(doc)?;
        // 4D7420 默认 +250 为 1。9039DB 按原值写入，零才锁住已选目标。
        let change_target = doc.last("[no change target]").map(|d| d.integer(0)).transpose()?.unwrap_or(1) != 0;
        Ok(tree.map(|tree| Self {
            targeting,
            change_target,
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

    /// 7ADA1E 先运行周期树，7ADB0E 才进入 50D820 的冷却更新。事件与思考只查询已经写回的开关。
    pub(super) fn advance_script_cooltimes(&mut self, now: i32) {
        if self.data.action.is_none() || self.hp <= 0 || self.state == State::ComeIn {
            return;
        }
        let reduction = self.summoner_cooldown(now);
        // 5A7812 读取未修正的技能间隔乘 0.8。保留计时起点，离开范围立即恢复。
        let flit = self.info.monster_index == 60030
            && self.aura_changes.iter().any(|v| {
                v.kind == stat::EXTRA_SPEED_RATE && v.percent && v.value == 20.
            });
        for (i, (timer, skill)) in self.attack_timers.iter_mut().zip(&self.data.skills).enumerate() {
            let base = if flit {
                (f64::from(skill.cooltime) * 0.8) as i32
            } else {
                skill.cooltime
            };
            let cooltime = super::summoner_support::cooltime(base, reduction);
            timer.ready(cooltime, now);
            // 50E58F…50E685 在本次恢复后仍处于状态 8 时重新查计时标志，未到期的槽不会重启。
            if self.state == State::Attack(i) {
                timer.start(cooltime, now);
            }
        }
    }

    /// 派生骑士的血量和踩地许可在脚本读取前单独写入，不推进公共冷却。
    fn refresh_knight_gates(&mut self, now: i32) {
        if self.data.knight.is_none() {
            return;
        }
        for i in 0..self.data.skills.len() {
            if let Some(enabled) = self.knight_attack_enabled(self.data.skills[i].index, now) {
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
        if matches!(event, Event::Attack(_)) {
            let hit = r.network_identity.map(crate::action::Key::Character);
            if let (Some(exec), Some(key)) = (&mut self.act_movement, hit) {
                exec.state.grabbable.insert(key, crate::character::grab::Grab::eligible(r));
            }
            self.body_act_contact(hit, now);
        }
        self.actor_ai_event(p, event, now)
    }

    /// 4F953F 和 4F9554 只向实际碰撞源的两个 ACT 投递。STUCK 跳过 +290，仍进入 AE5820。
    pub(super) fn body_act_contact(&mut self, hit: Option<crate::action::Key>, now: i32) {
        if let Some(exec) = &mut self.proc_action {
            exec.hit = hit;
        }
        if let Some(exec) = &mut self.act_movement {
            exec.hit = hit;
        }
        self.action_trigger(crate::action::Event::AttackSuccess, now);
    }

    /// 54631D 的 AI 变量与 ACT 触发器分离。物件自身已经处理接触，不能再触发创建者的动作。
    pub(super) fn actor_ai_event(
        &mut self,
        p: &PlayerCharacter,
        event: Event,
        now: i32,
    ) -> Result<()> {
        let r = &p.runtime;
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
        }
        if self.state == State::ComeIn || self.hp <= 0 || self.data.action.as_ref().is_none_or(|a| a.event.is_none()) {
            return Ok(false);
        }
        self.refresh_knight_gates(now);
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

    /// 隔离决策回放直接提供目标和查询结果，仍遵守 545A20 的思考间隔。
    #[cfg(test)]
    pub(super) fn decide_attack(
        &mut self,
        target: [i32; 3],
        target_state: i32,
        now: i32,
        random: impl FnMut() -> u32,
        query: impl FnMut(&Monster, Query) -> i32,
    ) -> Option<usize> {
        let term = self.data.action.as_ref()?.term;
        if !Self::take_interval(&mut self.next_think, term, now) {
            return None;
        }
        self.evaluate_script_action(target, target_state, now, true, random, query)
    }

    /// 7AC9D1 仅在可行动的思考帧执行攻击树，7AC9F7 在求出返回值后才取随机数。
    fn evaluate_script_action(
        &mut self,
        target: [i32; 3],
        target_state: i32,
        now: i32,
        controller: bool,
        mut random: impl FnMut() -> u32,
        mut query: impl FnMut(&Monster, Query) -> i32,
    ) -> Option<usize> {
        let env = self.ai_context(target, target_state, random());
        self.refresh_knight_gates(now);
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
            && controller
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

    /// 7AC930 先用旧目标计算落点，再处理空目标和思考重选，最后检查命令时长。
    pub(super) fn script_turn(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let Some(action) = &self.data.action else { return Ok(()) };
        let (term, destination_term) = (action.term, action.destination_term);
        let standing = matches!(self.state, State::Waiting | State::Moving);
        let old = self.script_target();
        if standing && now.wrapping_sub(self.next_destination) >= 0 {
            let target = self.script_actor(player, party, apcs)
                .map(|t| (t.position(), t.width(), t.right()));
            self.destination(target, map, now, || player.runtime.damage.random_value());
        } else if !standing {
            Self::take_interval(&mut self.next_destination, destination_term, now);
        }
        // 7AC995 即使受击、攻击或由远端控制也执行。与 7AC9DB 同帧时保留两次赋值。
        if old.is_none() {
            self.search_script_target(player, party, apcs)?;
        }
        if Self::take_interval(&mut self.next_think, term, now) && standing {
            self.search_script_target(player, party, apcs)?;
            // 5458E9 空目标仍提供状态 −1，允许依赖自身和同伴的攻击与落点树。
            let (pos, state) = self.script_actor(player, party, apcs)
                .map_or(([0; 3], -1), |t| (t.position(), t.state()));
            if let Some(slot) = self.evaluate_script_action(
                pos, state, now, party.controller,
                || player.runtime.damage.random_value(), |m, q| m.query(q, pos),
            ) {
                self.switch(State::Attack(slot), now)?;
                #[cfg(test)]
                self.record_selected_attack(slot);
            }
        }
        self.command_focus(now);
        if self.script_target() != old {
            player.objects.update_ai_target(crate::action::Key::Monster(self.identity()), self.script_target());
        }
        Ok(())
    }

    /// 7ABC24 计算失败时不下达新目的地，已提交的方向仍由 501C80 管理。
    pub(super) fn script_walk(
        &mut self, map: &CNRDMap, dt: i32, now: i32, random: impl FnMut() -> u32,
    ) -> Result<()> {
        let walk = if self.route.has_destination() || self.control.heading.is_some() {
            self.tracking_walk(map, self.route.destination(self.position()), now, random)
        } else {
            Walk::Direction([0; 2])
        };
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
            // 547272 初始化为 14。547BAA 有目标时提交自身位置，槽 1 在本帧稍后才选择模式。
            let mode = self.destination_mode.unwrap_or(14);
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
            if self.route.has_destination() {
                // 7ABC76 → 5010A0 仅在落点有效时重新登记方向。
                self.control.heading = None;
            }
        }
        self.route.destination(self.position())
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
#[path = "ai_test.rs"]
mod tests;

#[cfg(test)]
#[path = "ai/audit_test.rs"]
mod audit;

#[cfg(test)]
include!("ai_hooks_test.rs");
