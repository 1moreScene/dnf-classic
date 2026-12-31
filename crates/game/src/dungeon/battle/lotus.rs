//! 81F94D 落石与增援独立抽取，16h 的落地、控制权和对象号复用公共召唤流程。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::object::IsBoss;
use super::*;
use crate::character::active_status::ActiveStatus;
use crate::character::runtime_resources::ActionOutput;
use dnf_protocol::peer::{SummonMonster, SummonPacket};

impl Monster {
    /// 81EF10、82CC80 的同队计数包含 251，但 81FB33 创建候选中没有它。
    pub(super) fn starfish_count(&self, party: &PartyFrame<'_>) -> usize {
        party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| {
                !m.acknowledged
                    && (250..=253).contains(&m.info.monster_index)
                    && m.team() == self.team()
            })
            .count()
    }

    /// 81FA84 至 81FC71 每个目标有两次独立机会。81E7C0 在存活且 +3020 为零时拒绝位置查询，
    /// 所以保留倒数至零时的最后一次抽样，+3020 仅在实际 +2DC 调用期间打开。
    pub(super) fn draw_starfish(
        &mut self,
        [x, y, z]: [i32; 3],
        count: usize,
        mut draw: impl FnMut(u32) -> i32,
    ) -> bool {
        if count >= 3 {
            return false;
        }
        let mut fired = false;
        for _ in 0..2 {
            if draw(100) >= 50 {
                continue;
            }
            let height = z + 500 + draw(200);
            let mut point = [x, y, height];
            for _ in 0..=100 {
                point[0] = x + draw(40) - 20;
                point[1] = y + draw(20) - 10;
            }
            let index = [250, 252, 253][draw(3) as usize];
            self.native.starfish.push((index, point));
            fired = true;
        }
        fired
    }

    /// 7A6880(3) 的当前等级减一，普通模式不带出场参数，FFFF 走公共继承值计算。
    pub(super) fn starfish_packet(
        &self,
        index: u16,
        point: [i32; 3],
        identity: [u16; 2],
    ) -> SummonPacket {
        SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index,
                identity,
                action: 0,
                data: Vec::new(),
                direction: self.right.into(),
                level: self.info.monster_level.saturating_sub(1),
                position: point.map(|v| v as i16),
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        }
    }

    /// 控制端抽取结果通过 16h 下发，接收方复核来源、同队、当前招式、编号、等级和出场参数。
    pub(super) fn permits_starfish(&self, p: &SummonPacket) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        self.hp > 0
            && !self.acknowledged
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==14)
            && matches!(row.index, 250 | 252 | 253)
            && row.position[2] >= 500
            && *p == self.starfish_packet(row.index, row.position.map(i32::from), row.identity)
    }
}

impl Battle {
    /// 6CA3E0 在受体控制端与悬空拘束共用角色的定位、状态九和释放通知。
    pub fn lotus_hold(&self, target: [u16; 2]) -> Option<crate::character::grab::Suspension> {
        self.monsters
            .iter()
            .filter(|m| m.info.monster_index == 3002)
            .flat_map(|m| &m.objects.instances)
            .find_map(|o| o.lotus_hold(target))
    }
}

/// 820750、81EA40、81F280 通过 +3B0 使用 MOB 的整组附加动作，编号不按文件去重。
pub(super) const MOTIONS: &[usize] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35,
];

/// 820750、81F280 的巢穴层和 E77C60、E77C70 的四臂层，后两臂位于主体之前。
const LAIR: [i32; 5] = [-500, -400, -300, -100, -100];
const ARMS: [i32; 4] = [-600, -100, 200, 300];
const EFFECTS: [i32; 4] = [-590, -90, 210, 310];

/// E77BE4…E77BEF 同时供 8204E4 随机抽取和 81FD80 互斥检查。
pub(super) const MIND: [ActiveStatus; 3] = [
    ActiveStatus::Confuse,
    ActiveStatus::Sleep,
    ActiveStatus::Stun,
];

impl Battle {
    /// 81FD42 按 IRDActiveObject 查找，81FE85 仅由非主角目标的控制端请求异常和发送 0E。
    pub(super) fn resolve_lotus_mind(
        &mut self,
        index: usize,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let caster = &mut self.monsters[index];
        caster.apply_lotus_mind(player, true)?;
        for a in &mut self.apcs {
            if !a.acknowledged && !a.unsummoning() && a.team != caster.team() {
                caster.apply_lotus_mind(&mut a.player, false)?;
            }
        }
        let source = caster.status_source();
        let team = caster.team();
        let args = std::mem::take(&mut caster.native.mind);
        for entry in args.chunks_exact(3).filter(|entry| entry[0] != 0x111) {
            let id = [entry[0] as u16, entry[1] as u16];
            let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == id) else {
                continue;
            };
            if m.master() != Some(self.roster.local)
                || !m.active()
                || m.acknowledged
                || m.hp <= 0
                || m.team() == team
                || m.statuses
                    .as_ref()
                    .is_some_and(|s| MIND.iter().any(|&kind| s.has(kind)))
            {
                continue;
            }
            let kind = ActiveStatus::from_id(entry[2])?;
            if kind == ActiveStatus::Sleep && m.data.down.is_none() {
                continue;
            }
            let level = m.info.monster_level;
            let states = m.monster_statuses(&player.runtime.resources.statuses);
            let mut slot = kind.parameters(&states.table, 8, MONSTER);
            source.adjust_request(kind, &mut slot);
            if slot.duration > 0 {
                kind.adjust(
                    &states.table,
                    states.level_delta(slot.level, source, level),
                    &mut slot,
                );
            }
            states.request_monster_status(id, kind, &slot, source, now)?;
        }
        Ok(())
    }
}

pub(super) struct Instance {
    mind_start: i32,
    sequence: Option<(usize, u8)>,
    pub(super) closing_request: Option<usize>,
    smoke: Option<[i32; 3]>,
}

impl Instance {
    /// 820AD8…820B05 首次计时从构造开始，未进入连续攻击。
    pub(super) fn new(now: i32) -> Box<Self> {
        Box::new(Self {
            mind_start: now,
            sequence: None,
            closing_request: None,
            smoke: None,
        })
    }
}

impl Monster {
    /// 81FDBC、81F060 均取手镯槽，角色免疫与全员判定共用同一装备。
    pub(super) fn hyper_jammer(player: &PlayerCharacter) -> bool {
        player.runtime.resources.worn_ids[17] == 22053
    }

    /// 81EFD0…81F132 在 +60C 最后检查 111h 角色。全员装备时只在生命条件零关掉原槽 16。
    pub(super) fn lotus_mind_enabled<'a>(
        &mut self,
        players: impl Iterator<Item = &'a PlayerCharacter>,
    ) {
        let protected = players.into_iter().all(Self::hyper_jammer);
        if (!protected || self.low_health_condition())
            && let Some(i) = self.data.attack_slot(16)
        {
            self.attack_timers[i].set_enabled(!protected);
        }
    }

    /// 81FFDA…81FFEA 的严格大于门槛。81E686 在退出精神攻击时重启，不占用通用攻击间隔。
    pub(super) fn lotus_mind_ready(&self, now: i32) -> bool {
        self.lotus
            .as_ref()
            .is_none_or(|s| now.wrapping_sub(s.mind_start) > 5000)
    }

    /// 81FFF0…8200CC 在基类安装攻击主体前改变 +240 的攻速倍率，整组六次只增减各一次。
    pub(super) fn prepare_lotus(&mut self, next: State, now: i32) {
        let Some(s) = self.lotus.as_mut() else { return };
        s.closing_request = None;
        if matches!(self.state, State::Attack(i) if self.data.skills[i].index == 16) {
            s.mind_start = now;
        }
        let slot = match next {
            State::Attack(i) => Some(self.data.skills[i].index),
            _ => None,
        };
        let was_active = s.sequence.is_some();
        if let Some((mode, left)) = s.sequence {
            s.sequence = if left > 0 && matches!(slot, Some(0..=7)) {
                Some((mode, left - 1))
            } else {
                None
            };
        }
        if let Some(n @ (10 | 11)) = slot {
            s.sequence = Some((n - 10, 6));
        }
        let active = s.sequence.is_some();
        if was_active != active {
            let base = self.native_multipliers.get(&stat::ATTACK_SPEED).copied().unwrap_or(1.);
            self.set_native_attribute_multiplier(stat::ATTACK_SPEED, base + if active { 2. } else { -2. });
        }
    }

    /// 81FFFD…82001D 第六次续击结束后仍有状态 8 请求，+238 在安装主体前改为待机。
    pub(super) fn lotus_state(&self, next: State) -> State {
        if matches!(next, State::Attack(_))
            && matches!(self.lotus.as_ref().and_then(|s| s.sequence), Some((_, 0)))
        {
            State::Waiting
        } else {
            next
        }
    }

    /// 820660 由控制端在末帧选下一个槽。4FD0C5 发送 +484 中登记的原请求，收包方不取随机数。
    pub(super) fn lotus_next(&mut self, now: i32, draw: impl FnOnce() -> u32) -> Result<bool> {
        let Some((mode, left)) = self.lotus.as_ref().and_then(|s| s.sequence) else {
            return Ok(false);
        };
        let slot = [[1, 3, 5, 7], [0, 2, 4, 6]][mode][(draw() % 4) as usize];
        let i = self
            .data
            .attack_slot(slot)
            .context("missing CNLotus leg slot")?;
        self.switch(State::Attack(i), now)?;
        if left == 0 && self.state == State::Waiting {
            self.lotus.as_mut().unwrap().closing_request = Some(slot);
        }
        Ok(true)
    }

    /// 4A8B20 独立附层不会随动作切换消失。保留尚未卸下的五块巢穴与待机触手。
    pub(super) fn lotus_persistent(data: &Template, clock: &CNRDAnimation) -> bool {
        data.attack_motion.lotus.is_some()
            && data
                .attack_motion
                .extra
                .range(..=13)
                .any(|(_, m)| Arc::ptr_eq(&clock.clip, &m.clip))
    }

    /// 原 +108 先按动画实例解除旧节点，再用 +104 的末参 1 继承速度，不把附层攻击框合入主体。
    fn lotus_layer(&mut self, slot: usize, layer: Option<i32>, now: i32) -> Result<()> {
        let m = self
            .data
            .attack_motion
            .extra
            .get(&slot)
            .context("missing CNLotus ETC motion")?;
        self.attached
            .retain(|(a, _)| !Arc::ptr_eq(&a.clock.clip, &m.clip));
        let Some(layer) = layer else { return Ok(()) };
        Self::attach_layer_at_speed(
            &mut self.attached,
            m,
            layer,
            [0; 2],
            now,
            self.animation.speed_percent,
        )?;
        // 单帧巢穴只由 81F280 换成破损层，不随通用临时附层的结束标志回收。
        if slot < 10
            && m.clip.frames.len() == 1
            && let Some((a, _)) = self
                .attached
                .iter_mut()
                .find(|(a, _)| Arc::ptr_eq(&a.clock.clip, &m.clip))
        {
            a.clock.phase_end = Some(0);
        }
        Ok(())
    }

    /// 820750 的初始层，81F280 切换破损层。两组巢穴的层号与左右朝向共用。
    fn lotus_lair(&mut self, destroyed: bool, now: i32) -> Result<()> {
        for (n, layer) in LAIR.into_iter().enumerate() {
            if destroyed {
                self.lotus_layer(n, None, now)?;
            }
            self.lotus_layer(n + if destroyed { 5 } else { 0 }, Some(layer), now)?;
        }
        Ok(())
    }

    /// 820750、81E1B0 与 81EA40，单臂进出只改变对应待机触手，其余保持独立时钟。
    fn lotus_ready(&mut self, slot: Option<usize>, entering: bool, now: i32) -> Result<()> {
        let arms = match slot {
            Some(n @ 0..=7) => n / 2..n / 2 + 1,
            Some(10 | 11) => return Ok(()),
            _ => 0..4,
        };
        for n in arms {
            self.lotus_layer(10 + n, (!entering).then_some(ARMS[n]), now)?;
        }
        Ok(())
    }

    /// 820D63、820D7C 在离开待机或横扫时停止组 16，再开启新循环。
    fn lotus_loop(&mut self, state: State, start: bool) {
        let tag = match state {
            State::Waiting => "LOTUS_READY_LOOP",
            State::Attack(i) if self.data.skills[i].index == 15 => "LOTUS_SWEEP_LOOP",
            _ => return,
        };
        self.native.sound_groups.push((0x10, start.then_some(tag)));
    }

    /// 820750 初始化五层巢穴和四条待机触手。后续只在真实换招时挂卸。
    pub(super) fn init_lotus(&mut self, now: i32) -> Result<()> {
        self.native.first_target_sound = Some("LOTUS_LAUGH"); // 820ABA…820AD3
        self.lotus_lair(false, now)?;
        self.lotus_ready(None, false, now)?;
        self.lotus_loop(self.state, true);
        Ok(())
    }

    /// 820086 先恢复上一招的臂，82012A 再按原攻击下标卸下下一招占用的臂。
    pub(super) fn enter_lotus(&mut self, previous: State, now: i32) -> Result<()> {
        self.lotus_loop(previous, false);
        self.lotus_loop(self.state, true);
        if let State::Attack(i) = previous {
            self.lotus_ready(Some(self.data.skills[i].index), false, now)?;
        }
        if self.state == State::Down {
            // 81E720 先执行 507180，再核对死亡标志和类型 3、8，两端都交 548E20。
            if IsBoss(self.info.monster_type) {
                self.objects.outputs.push((
                    0,
                    self.position(),
                    self.right,
                    crate::action::Command::Shake([4, 1000]),
                ));
            }
            self.lotus_lair(true, now)?;
            self.lotus_ready(None, true, now)?;
            self.lotus_layer(15, Some(100), now)?;
            self.native.sounds.extend(["LOTUS_DIE", "LOTUS_BREAK"]);
            let [x, y, z] = self.position();
            self.lotus.as_mut().unwrap().smoke =
                Some([x + if self.right { 90 } else { -90 }, y + 2, z + 120]);
            return Ok(());
        }
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        self.lotus_ready(Some(slot), true, now)?;
        match slot {
            0..=7 => {
                self.native.sounds.push("TRAP_OCTOPUS_SWING");
                let arm = slot / 2;
                let offset = if slot % 2 == 0 { 4 } else { 0 };
                self.lotus_layer(28 + offset + arm, Some(ARMS[arm]), now)?;
                if self.lotus.as_ref().unwrap().sequence.is_none() {
                    self.lotus_layer(20 + offset + arm, Some(EFFECTS[arm]), now)?;
                }
            }
            8 => self.native.sounds.extend(["LOTUS_TWIST", "LOTUS_READY"]),
            9 => {
                self.native.sounds.push("TRAP_OCTOPUS_SWING");
                for (arm, layer) in ARMS.into_iter().enumerate() {
                    self.lotus_layer(32 + arm, Some(layer), now)?;
                }
            }
            10 | 11 => self.lotus_layer(18 + slot - 10, Some(-200), now)?,
            // 81ED88 与 820C3B 仍提交原 +118 标签，BEA139 的未登记名称由声音表静默忽略。
            12..=15 => self.native.sounds.push("LOTUS_READY"),
            16 => {
                self.lotus_layer(17, Some(-200), now)?;
                self.lotus_layer(16, Some(400), now)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 820B30 两端共用 +3018 的一次门。空表即时返回，落点和异常的随机选择只在控制端进行。
    pub(super) fn lotus_frame(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        if self.native.fired || self.attack_motion.extra.is_some() {
            return Ok(());
        }
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or_default();
        match self.data.skills[i].index {
            // 820BAA、820CD6 调用无位置的 4498C0，820C42 则通过对象的 +118。
            0..=7 if frame >= 3 => player
                .runtime
                .resources
                .outputs
                .push(ActionOutput::GlobalSound("LOTUS_ATK".into())),
            8 if frame >= 3 => self.native.sounds.push("LOTUS_SWEEP"),
            slot @ 12..=15 if frame == 3 => {
                let targets = self.visible_active_enemies(player, party, apcs);
                if targets.is_empty() {
                    // 820CB3 → 81E6E0，落石也不消耗原来的两秒等待帧。
                    self.set_extra(14, now, entered)?;
                } else if party.controller && self.attack_motion.emitted == 0 {
                    self.lotus_attack(slot, player, party, &targets, now)?;
                }
                if slot == 15 {
                    player
                        .runtime
                        .resources
                        .outputs
                        .push(ActionOutput::GlobalSound("R_BELIEVER_ALERT".into()));
                }
            }
            16 if party.controller
                && !IsEnd(&self.animation)
                && frame == 1
                && self.attack_motion.emitted == 0 =>
            {
                self.attack_motion.emitted = 1;
                self.send_lotus_mind(player, party, apcs)?;
            }
            _ => return Ok(()),
        }
        self.native.fired = true;
        Ok(())
    }

    /// 81F280 → 520160 只发出一批独立烟尘，随场景自然结束，不受死亡确认包先后影响。
    pub(super) fn emit_lotus_smoke(&mut self, player: &mut PlayerCharacter, now: i32) {
        if let Some(position) = self.lotus.as_mut().and_then(|s| s.smoke.take())
            && let Some(smoke) = &self.data.attack_motion.lotus_smoke
        {
            player
                .particles
                .emit_at_position(smoke, position, self.right, now);
        }
    }
}
