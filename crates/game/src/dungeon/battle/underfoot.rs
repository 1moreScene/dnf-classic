//! 暗黑城原生派生回调。状态 8、方向选择、命中历史与物件取号沿用公共战斗流程。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::AddHitObject;
use crate::global::motion::IsMovablePosCollisionObject;
use super::*;
use crate::{particle::Emitter, particle_scene::GraphicSource, passive_object::EffectClip};

/// 4FC663…4FC69A 的同优先级状态请求。+6AC 成功时会覆盖 +60C 和 +5FC 的待发请求。
pub(super) enum DestinationRequest {
    Goal(crate::action::Key, [i32; 2]),
    Attack(i32),
}

pub(super) struct Horse {
    pub(super) dash: Arc<Motion>,
    death: EffectClip,
    aura: Arc<GraphicSource>,
    ints: [i32; 6],
}
impl Horse {
    /// 7E9870 读取六个整数槽，7E956E 换走路主体，7E99E0 在死亡时另建独立动画。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        load: impl FnOnce(&str) -> Result<Option<Motion>>,
    ) -> Result<Option<Arc<Self>>> {
        if id != 1081 {
            return Ok(None);
        }
        Ok(Some(Arc::new(Self {
            dash: Arc::new(
                load("monster/headlessknight/knight_animation/dash.ani")?
                    .context("missing dash")?,
            ),
            death: EffectClip::load(pvf, "monster/headlessknight/knight_animation/die.ani")?,
            aura: crate::global::particle::CreateParticleCreater(pvf, "monster/headlessknight/particle/aura.ptl")?,
            ints: mob.field("[int data]")?.numbers()?,
        })))
    }
}
#[derive(Default)]
pub(super) struct Rider {
    pub(super) phase: u8,
    pub(super) damage: i32,
    window: i32,
    spin: Option<i32>,
    reacting: bool,
    aura: Option<Emitter>,
    dead: bool,
    gait: Option<i32>,
}
impl Rider {
    /// 7E8F65 在构造时启动累计受伤时钟，旋转攻击另有自己的开始时间。
    pub(super) fn new(now: i32) -> Self {
        Self {
            window: now,
            ..Default::default()
        }
    }
}
impl Monster {
    /// 7E99E0 退招停止 18 组声音，原槽 2、5 各自重启清命中计时。
    pub(super) fn enter_rider(&mut self, now: i32) {
        let Some(r) = self.rider.as_mut() else { return };
        if r.spin.take().is_some() {
            r.reacting = false;
            self.native.sound_groups.push((18, None));
        }
        match self.state {
            State::Attack(i) => match self.data.skills[i].index {
                0 | 6 => self.native.sounds.push("R_B_HEADLESS"),
                3 => self.native.sounds.push("B_SQUARESWDA"),
                1 | 4 => self.native.sounds.push("BR_BGLOVEC"),
                2 | 5 => {
                    r.spin = Some(now);
                    self.native
                        .sound_groups
                        .push((18, Some("B_HEADLESS_LANCE")));
                }
                _ => {}
            },
            _ => {}
        }
    }
    /// 944751 → 7E9780 在 50A220 前检查 +1C0 的 PTL 标志，STUCK 也进入此门。
    pub(super) fn rider_counter(
        &mut self,
        p: &mut PlayerCharacter,
        controller: bool,
    ) -> Result<()> {
        if let Some(data) = &self.data.horse
            && self.rider.as_ref().is_some_and(|r| !r.reacting)
            && self.hp > 0
            && (p.runtime.damage.random_value() as i32) % 100 < data.ints[4]
            && self.state_packet().state == 0
        {
            if controller {
                let slot = self.data.attack_slot(5).context("missing dash counter")?;
                self.switch(State::Attack(slot), p.runtime.resources.now_ms)?;
            }
            self.rider.as_mut().unwrap().reacting = true;
        }
        Ok(())
    }
    /// 7E9110 先处理独立受伤窗口和旋转重击，再按原 if/else 顺序每帧只跨一段血量。
    fn advance_rider(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let Some(d) = self.data.horse.clone() else {
            return Ok(());
        };
        let point = self.position();
        let max = self.max_hp();
        let r = self.rider.as_mut().unwrap();
        if self.hp <= 0 {
            if !r.dead {
                r.dead = true;
                if let Some(group) = r.gait.take() {
                    self.native.sound_groups.push((group, None));
                }
                d.death
                    .emit(&mut player.particles, point, self.right, None, now)?;
            }
            return Ok(());
        }
        let gait = (self.walking_velocity[0] != 0.).then_some(if r.phase > 0 { 16 } else { 17 });
        if gait != r.gait {
            if let Some(group) = r.gait.take() {
                self.native.sound_groups.push((group, None));
            }
            if let Some(group) = gait {
                self.native.sound_groups.push((
                    group,
                    Some(if group == 16 {
                        "B_HORSE_RUN"
                    } else {
                        "B_HORSE_WALK"
                    }),
                ));
            }
            r.gait = gait;
        }
        if let Some(start) = &mut r.spin
            && now.wrapping_sub(*start) > 200
        {
            self.consumed = false;
            self.grass_history.reset_for_attack();
            *start = now;
        }
        let mut counter = false;
        if now.wrapping_sub(r.window) > d.ints[5] {
            counter = controller && r.damage > d.ints[3];
            r.window = now;
            r.damage = 0;
        }
        let emitter = r.aura.get_or_insert_with(|| player.particles.emitter(now));
        if !player.particles.emit_following(
            &d.aura,
            emitter,
            [point[0], point[1] - 70, point[2]],
            now,
            None,
        )? {
            r.aura = None;
        }
        let previous_phase = r.phase;
        match r.phase {
            0 if self.hp < max / 3 * 2 => {
                r.phase = 1;
                for (kind, v) in [(stat::MOVE_SPEED, d.ints[1]), (stat::ATTACK_SPEED, d.ints[2])] {
                    *self.native_multipliers.entry(kind).or_insert(1.) += v as f32 * 0.01;
                }
            }
            1 if self.hp < max / 2 => r.phase = 2,
            2 if self.hp < max / 3 => {
                r.phase = 3;
                for raw in [4, 5] {
                    let i = self.data.attack_slot(raw).context("missing dash slot")?;
                    self.attack_timers[i].set_enabled(true);
                }
            }
            _ => {}
        }
        // 7E96AF、7E96EF 在提升速度和首次跨半血时各交一次，两端均可执行。
        if r.phase != previous_phase && matches!(r.phase, 1 | 2) {
            let line = 4 + usize::from(r.phase);
            self.request_speech(24, Some(line), false);
        }
        if counter {
            let i = self.data.attack_slot(6).context("missing horse attack")?;
            self.switch(State::Attack(i), now)?;
        }
        Ok(())
    }
    /// 8287F0 在状态零分别取敌方可驱散附加和 CNGhost 的范围查询，再写原槽开关。
    pub(super) fn advance_underfoot(
        &mut self,
        p: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.info.monster_index == 1094 && party.controller {
            self.skeleton_head(now)?;
        }
        if self.rider.is_some() {
            return self.advance_rider(p, party.controller, now);
        }
        if native_rtti::soul_eter(self.info.monster_index) && self.state_packet().state == 0 && party.controller {
            let chars = std::iter::once((&*p, p.runtime.combat_team()))
                .chain(
                    party
                        .others
                        .iter()
                        .map(|q| (*q, q.runtime.combat_team())),
                )
                .chain(
                    apcs.iter()
                        .filter(|a| !a.acknowledged)
                        .map(|a| (&a.player, a.team)),
                );
            let mut buff = party
                .before
                .iter()
                .chain(party.after)
                .any(|m| self.opposes(m) && m.has_dispellable());
            let mut ghost = false;
            for (q, team) in chars {
                buff |= self.team() != team && q.runtime.common_skills.has_dispellable();
                ghost |= q
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.ghost_contains(self.position()));
            }
            for (slot, enabled) in [(2, buff), (3, ghost)] {
                if let Some(i) = self.data.attack_slot(slot) {
                    self.attack_timers[i].set_enabled(enabled);
                }
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 7E1120、7E8FD0、7EAAB0、825200 等共享 5018D5 的模式时钟。
    pub(super) fn underfoot_mode(&self) -> bool {
        let id = self.info.monster_index;
        self.data.knight.is_some()
            || native_rtti::soul_eter(id)
            || native_rtti::dingo(id)
            || native_rtti::spirit_mode(id)
            || native_rtti::higher_spirit_mode(id)
            || native_rtti::skeleton_mode(id)
            || native_rtti::stone_skeleton(id)
            || native_rtti::szak_skeleton(id)
            || native_rtti::dark_elf_guard(id)
            || matches!(id, 1081 | 1094 | 50091 | 50096)
    }
    /// 508B7A、508BCB 从第一行 +50/+40 取纵向外界。+2558 是视野，横向距离保留 0.9f 和 0.5f。
    pub(super) fn alignment_step(&mut self, target: [i32; 3]) -> [i32; 2] {
        let [x, y, _] = self.position();
        let [tx, ty, _] = target;
        let up = ty < y;
        let range = self
            .data
            .attack_kinds
            .first()
            .map_or(0, |r| r.ranges[if up { 2 } else { 3 }][0]);
        let dy = if up { -1 } else { 1 };
        self.native_ai_mode.alignment = Some((ty - dy * range, dy));
        let dist = tx.abs_diff(x) as f32;
        let sight = self.sight.unwrap_or_default() as f32;
        let dx = if tx < x { -1 } else { 1 };
        [
            if dist >= sight * 0.9 {
                dx
            } else if dist <= sight * 0.5 {
                -dx
            } else {
                0
            },
            dy,
        ]
    }
    /// 7DB380 的状态 19 与 7EA7D0、849EF0 的状态 17 都把两个坐标交给 +648。
    pub(super) fn object_goal_state(&self) -> Option<u8> {
        match self.info.monster_index {
            1094 => Some(19),
            1100 | 50096 => Some(17),
            _ => None,
        }
    }
    /// 7EA880 取场景中第一朵暗花，7D9E20 则比较所有可见头骨的平面距离。
    fn goal_candidates(&self) -> impl Iterator<Item = crate::action::Candidate> + '_ {
        let (index, scene) = if self.info.monster_index == 1094 {
            (30540, &self.vapor.scene)
        } else {
            (799, &self.native_ai_mode.traps)
        };
        scene
            .iter()
            .copied()
            .filter(move |c| c.kind == crate::action::Kind::Passive(index) && c.alive)
    }
    /// 接收时核对目标所属物件和在场位置，不能通过任意状态包指定追踪坐标。
    pub(super) fn accept_object_goal(&mut self, goal: [i32; 2], now: i32) -> Result<bool> {
        if self.info.monster_index == 1100 {
            if !self.chandelier_switch().is_some_and(|p| p[..2] == goal) { return Ok(false); }
            self.set_native_ai_destination(goal, now)?;
            return Ok(true);
        }
        let found = self.goal_candidates().find(|c| c.position[..2] == goal);
        let Some(c) = found else { return Ok(false) };
        self.native_ai_mode.object_goal = Some(c.key);
        self.set_native_ai_destination(goal, now)?;
        Ok(true)
    }
    /// 7D9A00 在半血且仍有头部装备时申请原槽 4；卸装后使用 +6BC 的原槽零范围。
    fn skeleton_head(&mut self, now: i32) -> Result<()> {
        if self.hp <= 0 || self.state_packet().state != 0 {
            return Ok(());
        }
        let raw = if !self.removed_equipment.contains(&9) && self.hp < self.max_hp() / 2 {
            4
        } else if let Some(key) = self.native_ai_mode.object_goal {
            let found = self
                .goal_candidates()
                .find(|c| c.key == key && self.sees(c.position));
            let Some(c) = found else {
                self.native_ai_mode.object_goal = None;
                if self.native_ai_mode.mode == 25 {
                    self.change_native_ai_mode(13, now)?;
                }
                return Ok(());
            };
            let [x, y, _] = self.position();
            if !vehicle::attack_area(
                self.data.attack_kinds[0].ranges,
                [c.position[0] - x, c.position[1] - y],
                self.data
                    .attack_slot(4)
                    .and_then(|i| self.data.skills[i].throws.first())
                    .and_then(|t| t.object.definition.document.width)
                    .unwrap_or_default(),
                self.right,
                self.data.keep_distance.unwrap_or(0),
            ) {
                return Ok(());
            }
            0
        } else {
            return Ok(());
        };
        let i = self
            .data
            .attack_slot(raw)
            .context("missing headless skeleton attack")?;
        self.switch(State::Attack(i), now)
    }
    /// 7E1120 先更新模式再尾调 50B180。其余派生类先执行父回调，已经提交攻击时本轮不再抽普通槽。
    pub(super) fn advance_underfoot_ai(
        &mut self,
        target: Option<[i32; 3]>,
        now: i32,
    ) -> Result<bool> {
        if !self.underfoot_mode() {
            return Ok(false);
        }
        let id = self.info.monster_index;
        let has = target.is_some();
        let ranged = native_rtti::dark_elf_guard(id);
        if !ranged {
            self.advance_native_ai_mode_base(has, now)?;
        }
        let mode = self.native_ai_mode.mode;
        if mode == 0 {
            // 82522C 在状态 13 时禁止提交 +6DC，保留当前动作。
            if !native_rtti::higher_spirit_mode(id) || self.state_packet().state != 13 {
                self.initialize_native_ai_mode(now)?;
            }
        } else {
            let next = match (id, mode, has) {
                (_, 5, false) if native_rtti::spirit_mode(id) || native_rtti::higher_spirit_mode(id) => None,
                (_, 4 | 5, false) => Some(13),
                (_, 1, false) if ranged => Some(15),
                (_, 1, true) if ranged => Some(2),
                (50096, 4, true) => Some(2),
                (_, 4 | 13..=15, true) if ranged => Some(1),
                (1081, 13, true) => Some(5),
                (50096, 13, true) => None,
                (_, 4 | 13..=15, true) if self.knight.is_some() => Some(5),
                (_, 13..=15, true) => Some(4),
                _ => None,
            };
            if let Some(next) = next {
                self.change_native_ai_mode(next, now)?;
            }
        }
        if self.data.szak_guard.is_some() {
            self.szak_after_skeleton(has, now)?;
        }
        // 824F40 的 +6EC 与 824220 和亚德炎共用 23001 的发现、接近和吞食。
        if self.data.lower_spirit.is_some() && self.advance_ador_decoy_ai(now)? {
            return Ok(true);
        }
        if ranged {
            self.advance_native_ai_mode_base(has, now)?;
        }
        if self.alignment_attack(has, now)? {
            return Ok(true);
        }
        Ok(false)
    }

    /// 7EA9E2 和 7D9DE7 仅提交坐标，须等 +238 接受后才能进入 25。5090B4 只能消费先前已接受的目标。
    pub(super) fn destination_request(&mut self, now: i32) -> Result<Option<DestinationRequest>> {
        let id = self.info.monster_index;
        if !matches!(id, 50096 | 1094) {
            return Ok(None);
        }
        if self.native_ai_mode.mode == 25 {
            if id == 50096 && self.destination_callback_due(now) {
                // 7EAA66 先排入 8(3)，7EAA8F 随后调用 501570，即使后续换招也已经离开追踪。
                self.change_native_ai_mode(13, now)?;
                self.native_ai_mode.object_goal = None;
                return Ok(Some(DestinationRequest::Attack(3)));
            }
            return Ok(None);
        }
        if !self.native_ai_mode_due(now) {
            return Ok(None);
        }
        let mut visible = self.goal_candidates().filter(|c| self.sees(c.position));
        let found = match id {
            50096 if (self.hp as f32) < self.max_hp() as f32 * 0.5 => visible.next(),
            1094 if self.removed_equipment.contains(&9) => {
                visible.min_by_key(|c| crate::global::motion::GetDistanceObject(self.position(), c.position, false))
            }
            _ => None,
        };
        Ok(found.map(|c| DestinationRequest::Goal(c.key, [c.position[0], c.position[1]])))
    }

    /// 只有普通选招没有覆盖本次请求时才实际切换，避免同轮既发追踪又发攻击。
    pub(super) fn commit_destination(&mut self, request: DestinationRequest, now: i32) -> Result<()> {
        match request {
            DestinationRequest::Goal(key, goal) => {
                self.native_ai_mode.object_goal = Some(key);
                self.set_native_ai_destination(goal, now)?;
                self.native_ai_mode.pending_goal = Some(goal);
                Ok(())
            }
            DestinationRequest::Attack(slot) => self.directed_attack(slot, now),
        }
    }
}

impl Monster {
    /// 80F4A4、812D97 使用方式二且没有扩展，7DDCE9 等直接创建并通过 +38 跳过继承。
    pub(super) fn queue_native_summon(
        &mut self,
        index: u16,
        level: u8,
        circle: bool,
        position: [i32; 3],
    ) -> Result<()> {
        let inherited = if circle { self.inheritance() } else { 0 };
        let packet = crate::passive_object::native_summon_packet(
            self.identity(),
            index,
            self.team(),
            level,
            position,
            self.right,
            inherited,
            0,
        )?;
        self.native_summons.push((circle, packet));
        Ok(())
    }
    /// 80F456 的等级浮点倍率和 812D7B 的固定等级同时供 15h、16h 核对。
    pub(super) fn native_circle_child(&self, basis: i32) -> Option<(u16, u8)> {
        if let Some((id, level, _)) = self.spirit_child() {
            return Some((id, level));
        }
        match self.info.monster_index {
            _ if self.data.sorceress.is_some() => Some((self.data.sorceress.as_ref()?.child, basis.try_into().ok()?)),
            1010 => self.offering_row(),
            id if native_rtti::dingo(id) => Some((1095, basis.try_into().ok()?)),
            50091 => Some((413, basis.try_into().ok()?)),
            _ => self.knight_child(),
        }
    }
    /// 两名骑士的等级来自固定槽和来源等级倍率。
    pub(super) fn knight_child(&self) -> Option<(u16, u8)> {
        let k = self.data.knight.as_ref()?;
        match self.info.monster_index {
            711 => Some((705, k.ints[2].try_into().ok()?)),
            50068 if self.is_map_monster() => Some((
                50068,
                (f64::from(self.info.monster_level) * f64::from(k.ints[10]) * f64::from(0.01_f32))
                    as u8,
            )),
            _ => None,
        }
    }
    /// 原生分支逐字段重建 16h，不以接收端落后的受伤阶段、朝向或坐标拒绝已发生的派生回调。
    pub(super) fn permits_underfoot_summon(
        &self,
        p: &dnf_protocol::peer::SummonPacket,
        basis: i32,
    ) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        let inherited = if let Some((index, level)) = self.native_circle_child(basis) {
            if (row.index, row.level, row.position[2]) != (index, level, 0) {
                return false;
            }
            self.inheritance()
        } else if let Some(robot)=self.alarm_robot(){
            if (row.index,row.level)!=robot || row.position[2]!=0{return false;}
            0
        } else if self.info.monster_index==60011{
            if !matches!(row.index,50071|5005|5006|5007)||i32::from(row.level)!=self.robot_level()||row.position[2]!=0{return false;}
            0
        } else if native_rtti::goliath(self.info.monster_index) && let Some(m) = &self.data.magma {
            if !match row.index {
                601 => m.ints[2..=3].contains(&i32::from(row.level)),
                50069 => m.ints[2] == i32::from(row.level),
                _ => false,
            } {
                return false;
            }
            0
        } else {
            return false;
        };
        let Ok(mut expected) = crate::passive_object::native_summon_packet(
            self.identity(),
            row.index,
            self.team(),
            row.level,
            row.position.map(i32::from),
            row.direction != 0,
            inherited,
            0,
        ) else {
            return false;
        };
        expected.monsters[0].identity = row.identity;
        *p == expected
    }
}

pub(super) struct Reinforcement {
    checked: i32,
    defended: i32,
    recovery: Option<i32>,
    pub(super) quake: bool,
    pub(super) quake_targets: Vec<[u16; 2]>,
}
impl Reinforcement {
    /// 7E1440、7E2530、7E2600 各从构造时刻单独计时。
    pub(super) fn new(now: i32) -> Self {
        Self {
            checked: now,
            defended: now,
            recovery: None,
            quake: false,
            quake_targets: Vec::new(),
        }
    }
}

impl Monster {
    /// 7E14C0 模式 22 提交状态 17，防御主体取原 ETC 槽零。
    pub(super) fn dingo_guarding(&self) -> bool {
        native_rtti::dingo(self.info.monster_index) && self.state == State::Custom(0)
    }

    /// 7E1710 在 5074E0 后乘 D0A520，使用 x87 乘单精度常量后截断。
    pub(super) fn guard_damage(&self, damage: i32) -> i32 {
        if self.dingo_guarding() {
            (damage as f64 * f64::from(0.2_f32)) as i32
        } else if self.szak_guarding() {
            crate::numeric::truncate_i32(f64::from(damage) * f64::from(0.1_f32))
        } else {
            damage
        }
    }

    /// 7E2793 暂时覆盖能力类别零 +208，离开防御重新使用正常恢复值。
    pub(super) fn guard_regeneration(&self) -> Option<i32> {
        self.reinforcement.as_ref()?.recovery
    }

    /// 7E26A0、7E29B0 的音效在动作切换时播放。伤害和恢复都在受体控制端计算。
    pub(super) fn enter_entrance_pair(&mut self, previous: State, now: i32) {
        if self.data.entrance_pair.is_none() {
            return;
        };
        if self.info.monster_index == 50091 {
            self.reinforcement.as_mut().unwrap().quake_targets.clear();
        }
        if native_rtti::dingo(self.info.monster_index)
            && previous == State::Custom(0)
            && !self.dingo_guarding()
        {
            self.reinforcement.as_mut().unwrap().recovery = None;
            self.set_mode_clock(13, now);
        }
        if self.dingo_guarding() {
            let params = self.data.entrance_pair.as_ref().unwrap();
            let base = self
                .selected_regeneration
                .unwrap_or(self.data.hp_regeneration);
            let value = base as f32 as f64
                + f64::from(self.max_hp()) * f64::from(params[2]) * f64::from(0.01_f32);
            self.reinforcement.as_mut().unwrap().recovery = Some(value as i32);
            self.native.sounds.push("DINGO_GUARD");
        }
        if let State::Attack(i) = self.state {
            match (self.info.monster_index, self.data.skills[i].index) {
                (id, 0 | 1) if native_rtti::dingo(id) => self.native.sounds.extend(["DINGO_ATK", "DINGO_SWORD"]),
                (id, 2) if native_rtti::dingo(id) => self.native.sounds.push("DINGO_ATK_SHIELD"),
                (50091, 0) => self
                    .native
                    .sounds
                    .extend(["R_HUMFRI_ATK", "HUMFRI_IRONHAMMER"]),
                _ => {}
            }
        }
    }

    /// 7E18E0、7E19C0 扫描在场模板，不按召唤来源分组。7E1DD0、7E1FC0 分别对上下落点调用 +B8。
    pub(super) fn advance_entrance_pair(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        let [x, y, _] = self.position();
        let id = self.info.monster_index;
        let clock = self.reinforcement.as_mut().unwrap();
        if now.wrapping_sub(clock.checked) > 5000 {
            clock.checked = now;
            if party.controller {
                let (index, level) = self
                    .native_circle_child(self.vapor.basis)
                    .context("missing reinforcement")?;
                let present = party.before.iter().chain(party.after).any(|m| {
                    !m.acknowledged
                        && (m.info.monster_index == index
                            || index == 1095 && m.info.monster_index == 55013)
                });
                if !present {
                    for dy in [20, -20] {
                        let position = [x, y + dy, 0];
                        let mut foot = self.footprint();
                        foot.position = position;
                        if IsMovablePosCollisionObject(map, &foot, self.data.floating_height, &[]) {
                            self.queue_native_summon(index, level, true, position)?;
                        }
                    }
                }
            }
        }
        if id == 50091
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f > 3)
            && self.attack_motion.emitted == 0
        {
            self.attack_motion.emitted = 1;
            if party.controller {
                let p = self.data.entrance_pair.as_ref().unwrap();
                self.objects.outputs.push((
                    0,
                    self.position(),
                    self.right,
                    crate::action::Command::Shake([p[0], p[1]]),
                ));
                self.reinforcement.as_mut().unwrap().quake = true;
            }
        }
        if !party.controller
            || !native_rtti::dingo(id)
            || !matches!(
                self.state,
                State::Waiting | State::Moving | State::Custom(0)
            )
        {
            return Ok(());
        }
        // 7E1770 仅统计仍有效的敌对玩家。边界包含 MOB 整数槽 0、1 的值。
        let p = self.data.entrance_pair.as_ref().unwrap();
        let all_close = std::iter::once(player)
            .chain(party.others.iter().copied())
            .all(|c| {
                let r = &c.runtime;
                let [tx, ty, _] = r.position();
                self.enemy_of_character(c, r.combat_team())
                    && !r.hp.dead
                    && !r.protected()
                    && (tx - x).abs() <= p[0]
                    && (ty - y).abs() <= p[1]
            });
        if self.dingo_guarding() {
            if all_close && now.wrapping_sub(self.native_ai_mode.entered) > 333 {
                self.switch(State::Waiting, now)?;
                self.change_native_ai_mode(4, now)?;
            }
        } else if !all_close
            && now.wrapping_sub(self.reinforcement.as_ref().unwrap().defended) > 500
        {
            self.reinforcement.as_mut().unwrap().defended = now;
            self.change_native_ai_mode(22, now)?;
            self.switch(State::Custom(0), now)?;
        }
        Ok(())
    }
}

/// CNChangeHp 的图形声明按 MOB 模板共享，实例只持有本次时钟。
pub(super) struct Heal {
    motion: EffectClip,
    particle: Arc<GraphicSource>,
}
impl Heal {
    /// 5AEB64 与 5AF1BF 的 ANI 和粒子预载。
    pub(super) fn load(pvf: &Archive) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            motion: crate::character::recovery::RecoveryVisual::clip(pvf, true)?,
            particle: crate::global::particle::CreateParticleCreater(pvf, "common/commoneffect/particle/healparticle.ptl")?,
        }))
    }
}
impl Monster {
    /// 472690 的数值进入公共恢复队列，观察席仅推进时钟和图形。
    pub(super) fn start_healing(&mut self, heal: &Heal, amount: i32, duration: i32, now: i32) -> Result<()> {
        self.healing_particle = Some(Arc::clone(&heal.particle));
        self.recovery
            .push(crate::character::recovery::RecoveryVisual::from_clip(
                &heal.motion,
                true,
                self.hit_height(),
                now,
            )?);
        self.sync.delayed.push((
            crate::character::equipment_effects::Restore::new(
                true, false, amount, 0, duration, now,
            ),
            None,
        ));
        Ok(())
    }
    /// 第四帧粒子取受体当时坐标，死亡或回收不保留动画引用。
    pub(super) fn advance_healing(&mut self, p: &mut PlayerCharacter, now: i32) -> Result<()> {
        if self.recovery.is_empty() {
            return Ok(());
        }
        if self.hp <= 0 || self.acknowledged {
            self.recovery.clear();
            self.healing_particle = None;
            return Ok(());
        }
        let particle = self.healing_particle.as_ref().context("missing HP recovery")?;
        let mut origin = self.position();
        origin[2] += 60;
        for v in &mut self.recovery {
            if let Some(tag) = v.advance_frame(now)? {
                self.native.sounds.push(tag);
                p.particles
                    .emit_at_position(particle, origin, true, now);
            }
        }
        self.recovery.retain(|v| !IsEnd(&v.effect.animation));
        if self.recovery.is_empty() { self.healing_particle = None; }
        Ok(())
    }

    /// 61CBA2 检查 211h 后转型 FE619C。非 CNMarve 的命中只触发普通破碎效果。
    fn hit_room_trap(
        &mut self,
        object: &mut crate::passive_object::PassiveObject,
        packet: &HitPacket,
        rules: &DamageRules,
        room_seed: u32,
        now: i32,
    ) -> Result<bool> {
        if object.is_chandelier_switch() {
            return self.hit_durable_trap(object, packet, rules, room_seed, now);
        }
        let State::Attack(i) = self.state else { return Ok(false) };
        let Some(attack) = self.attack_skill(&self.data.skills, i).active_attack(
            self.attack_body(), self.act_movement.as_deref(), GetAnimationFrameIndex(&self.animation).unwrap_or_default(),
        ) else { return Ok(false) };
        // 62EBC0 只让可切断攻击通过。命中历史跟随攻击者，不能在同一动作内连续切断三段。
        let key = crate::global::network::GetObjectId(packet.target);
        if object.native_defense_response(attack).kind == 3
            || !AddHitObject(&mut self.grass_history, key)
        {
            return Ok(false);
        }
        if self.info.monster_index == 50096 && object.definition.index == 799 {
            let data = self.data.clone();
            self.start_healing(data.heal.as_deref().context("missing HP recovery")?, self.max_hp() / 4, 250, now)?;
            object.consume_flower();
        } else {
            object.map_contact(false, true, self.position()[0], now)?;
        }
        Ok(true)
    }
}
impl Battle {
    /// 动态 221h 机关经本体真实 ANI 框相交，13 以 MAP 行作目标，底座不再参与。
    pub fn attack_room_traps(
        &mut self,
        player: &mut PlayerCharacter,
        world: &mut ObjectWorld,
        hits: &mut Vec<HitPacket>,
        now: i32,
    ) -> Result<()> {
        if !world.instances.iter().any(|o| !o.dead && o.active_trap()) {
            return Ok(());
        }
        for m in &mut self.monsters {
            if m.master() != Some(self.roster.local) || m.acknowledged || m.hp <= 0 {
                continue;
            }
            let State::Attack(i) = m.state else { continue };
            let Some(frame) = GetAnimationFrameIndex(&m.animation) else {
                continue;
            };
            let Some(atk) = m.attack_skill(&m.data.skills,i).active_attack(m.attack_body(),m.act_movement.as_deref(), frame) else {
                continue;
            };
            if !atk.attack_enemy {
                continue;
            }
            for o in world
                .instances
                .iter_mut()
                .filter(|o| !o.dead && o.active_trap())
            {
                let Some(id) = o.network_identity() else {
                    continue;
                };
                if !crate::combat::relation::EnemyRelationContext::dungeon(
                    m.team().into(),
                    o.team.unwrap_or(200),
                    m.confused(),
                    false,
                    o.object_flags(),
                ) {
                    continue;
                }
                let Some(body) = m.animation.current_frame() else {
                    continue;
                };
                let Some(bounds) = intersect_animation_boxes(
                    &body.attack_boxes,
                    m.position(),
                    m.right,
                    o.damage_boxes(),
                    o.position(),
                    o.motion.right,
                ) else {
                    continue;
                };
                let key = crate::global::network::GetObjectId(id);
                if m.grass_history.objects.contains(&key) {
                    continue;
                }
                let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                    player,
                    m.identity(),
                    id,
                    bounds,
                );
                if m.hit_room_trap(o, &packet, &self.rules, self.room_seed, now)? {
                    hits.push(packet);
                }
            }
        }
        world.collect_outputs();
        Ok(())
    }
    /// 944433 在接收端查原发包席位及在场 MAP 行，不能因动画网络延迟再做一次位置判交。
    pub fn receive_room_trap_hit(
        &mut self,
        sender: u16,
        world: &mut ObjectWorld,
        p: &HitPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.attacker && !m.acknowledged && m.master() == Some(sender))
        else {
            return Ok(false);
        };
        let Some(o) = world
            .instances
            .iter_mut()
            .find(|o| o.network_identity() == Some(p.target) && !o.dead && o.active_trap())
        else {
            return Ok(false);
        };
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        if sender == self.roster.local
            || p.stuck
            || m.hp <= 0
            || p.target[0] != dnf_protocol::peer::MAP_OBJECT_NETWORK
            || !matches!(m.attack_skill(&m.data.skills,i).active_attack(m.attack_body(),m.act_movement.as_deref(),m.animation.frame.unwrap_or_default()),Some(a) if a.attack_enemy)
            || !crate::combat::relation::EnemyRelationContext::dungeon(
                m.team().into(),
                o.team.unwrap_or(200),
                m.confused(),
                false,
                o.object_flags(),
            )
            || !f32::from_bits(p.contact_x_bits).is_finite()
            || p.contact_remaining[2..].iter().any(|s| *s < 0)
        {
            return Ok(false);
        }
        if !m.hit_room_trap(o, p, &self.rules, self.room_seed, now)? {
            return Ok(false);
        }
        world.collect_outputs();
        Ok(true)
    }
}
