//! 877950、877DE0、8787A0 的鼠塔和 873F90 的鼠群。塔为投掷物，鼠群复用 7B1700。
use crate::global::animation::IsEnd;
use super::*;
use crate::action::Kind;
use dnf_pvf::ani::Animation;

pub(super) enum Parameters {
    Piper {
        delay: i32,
        threshold: i32,
        window: i32,
        lifetime: i32,
        tops: Vec<i32>,
        rush: Projectile,
    },
    Wave(i32),
}

impl Parameters {
    /// 877471…877547 与 873232 从各自 MOB 读数。62018C 取来源对象，AD61F0(2,1) 取当前帧上沿。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        if !matches!(id, 1077 | 1078 | 1080 | 1096) {
            return Ok(None);
        }
        let d = mob
            .field("[int data]")?
            .values
            .iter()
            .map(|v| v.parse::<i32>())
            .collect::<Result<Vec<_>, _>>()?;
        if id == 1080 {
            return Ok(Some(Box::new(Self::Wave(
                *d.first().context("rat wave count")?,
            ))));
        }
        ensure!(d.len() >= 6, "piper parameters");
        let frames = crate::animation::bounds::BodyFrames::default();
        let start = Animation::parse(
            &pvf.read("passiveobject/monster/peterthepiper/ani/rattowerstart.ani")?,
        )?;
        let mut tops = Vec::new();
        for i in 0..start.frames.len() {
            tops.push(
                frames
                    .attack_image(pvf, &["dungeon-entry-resources.json"], &start, i)?
                    .map_or(0, |[_, bottom, _, height]| bottom + height),
            );
        }
        Ok(Some(Box::new(Self::Piper {
            delay: d[0],
            threshold: d[3],
            window: d[4],
            lifetime: d[5],
            tops,
            rush: Projectile::load(
                pvf,
                30529,
                "monster/peterthepiper/particle/ratrushcenter.ptl",
            )?,
        })))
    }
}

#[derive(Default)]
pub(super) struct Instance {
    observed_removals: i32,
    cooltimes: Vec<i32>,
    first_phase: bool,
    second_phase: bool,
    changed_teams: bool,
    divided_at: Option<i32>,
    rush_started: Option<i32>,
    rush_hit: bool,
    rush_shot: bool,
    armed: bool,
    /// 本次离地来自鼠塔。控制席在交给重力后清除，观察席在收到落地坐标后清除。
    pub(super) tower_height: bool,
    damage: i32,
    window_start: i32,
    pending: bool,
    last_wave: i32,
    resume: Option<i32>,
    wave_requested: bool,
    wave_limit: Option<i32>,
    count: i32,
}

impl Monster {
    /// 876520、873280 在 50B180 后对模式 4、5、13、14、15 做同样的目标检查。
    pub(super) fn piper_mode(&mut self, now: i32) -> Result<()> {
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match (self.native_ai_mode.mode, target) {
            (0, _) => self.initialize_native_ai_mode(now),
            (4 | 5, false) => self.change_native_ai_mode(13, now),
            (13..=15, true) => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }
    }

    /// 876980 取世界中任一仍在场的 CNRatTowerObject。检查不限定同一发射者。
    pub(super) fn piper_tower(&self) -> bool {
        self.objects
            .action_scene()
            .iter()
            .any(|o| o.kind == Kind::Passive(30534) && o.alive)
            || self
                .objects
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == 30534)
    }

    /// 62018C 只取鼠塔自己的来源。副本可能晚一帧，04 的升高仍须匹配已登记鼠塔的 ANI 图像上沿。
    pub(super) fn piper_tower_height(&self, z: f32) -> bool {
        let Some(Parameters::Piper { tops, .. }) = self.data.piper.as_deref() else {
            return false;
        };
        z > 0.
            && self
                .objects
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == 30534)
            && tops.iter().skip(4).any(|&height| z == height as f32)
    }

    /// 6201D0 → 4A5CC0 → 522090 仅控制席覆写位置。失去承托后交给公共 Z 轴，不等待下一轮原槽 9。
    fn advance_tower_height(&mut self, tops: &[i32]) {
        let point = self.objects.instances.iter().find_map(|o| {
            if o.dead || o.definition.index != 30534 {
                return None;
            }
            let frame = o.animation.as_ref()?.frame?;
            if frame <= 3 {
                return None;
            }
            let [x, y, _] = o.position();
            Some([x, y, *tops.get(frame)?])
        });
        let s = self.piper.as_mut().unwrap();
        if let Some(point) = point {
            s.tower_height = true;
            self.act_vertical = None;
            self.set_attack_position(point);
        } else if s.tower_height
            && self.reaction.axes.is_none()
            && !matches!(self.state, State::Held | State::Down)
        {
            s.tower_height = false;
            if self.position[2] > 0. {
                self.act_vertical.get_or_insert(0.);
            }
        }
    }

    /// 8787A0 仅 CNRealPeterThePiper 的 +678 覆盖此分支。只在二次转职标志为真时抽取一次。
    pub(super) fn piper_cube(
        &mut self,
        second: bool,
        now: i32,
        random: impl FnOnce() -> u32,
    ) -> Result<()> {
        if self.info.monster_index == 1077
            && self.state == State::Waiting
            && second
            && (random() as i32) % 2 < 1
            && !self.piper_tower()
        {
            self.directed_attack(8, now)?;
        }
        Ok(())
    }

    /// 876610 先累计 5074E0 的结果，+300C 已锁存时才将返回伤害清零。
    pub(super) fn piper_damage(&mut self, amount: i32) -> i32 {
        if self.info.monster_index != 1077 {
            return amount;
        }
        let s = self.piper.as_mut().unwrap();
        s.damage = s.damage.wrapping_add(amount);
        if s.armed { 0 } else { amount }
    }

    /// 877EBC 在状态切换时检查锁存。保存切换时刻，等战斗层提供控制权和地图后执行 877F18。
    pub(super) fn piper_enter(&mut self, now: i32, received: bool) -> Result<()> {
        let Some(Parameters::Piper { .. }) = self.data.piper.as_deref() else {
            return Ok(());
        };
        let slot = match self.state {
            State::Attack(i) => Some(self.data.skills[i].index),
            _ => None,
        };
        let dead = self.hp <= 0 || self.state_packet().state == 5;
        // 8782F2 双端解除锁存。一次收集只保留最后的 05 时，副本可能直接看到控制端提交的待机。
        let released = received
            && (matches!(self.state, State::Waiting | State::Moving)
                || slot == Some(9) && !self.piper_tower());
        let s = self.piper.as_mut().unwrap();
        if dead {
            **s = Instance::default();
            self.clear_pipe_layers(0);
            return Ok(());
        }
        if released {
            s.armed = false;
        }
        s.resume = (s.armed && slot != Some(9) && !received).then_some(now);
        match slot {
            Some(0) => {
                // 878012 公共入口与 8788E1 子类追加入口同组同句，同帧最后一次仍是下标零。
                self.request_speech(24, Some(0), false);
            }
            Some(1..=3) => {
                if slot == Some(2) {
                    s.changed_teams = true;
                    s.divided_at = Some(now);
                }
                self.native.sounds.push("PIPE_01");
                let first = match slot {
                    Some(2) => 4,
                    Some(3) => 2,
                    _ => 0,
                };
                let offset = [0, -40 - self.hit_height()];
                self.native_layer(first, 200, offset, now)?;
                self.native_layer(first + 1, 100, offset, now)?;
            }
            Some(4 | 5) => self.native.sounds.push("PIPE_02"),
            Some(7) => {
                s.rush_started = Some(now);
                s.rush_hit = false;
                s.rush_shot = false;
                self.native.sounds.push("PIPE_03");
            }
            Some(6) => {
                self.native.sounds.push("MOUSE_WAVE");
                s.wave_requested |= !received;
            }
            Some(8) => {
                s.armed = true;
                s.pending = false;
                self.native.sounds.push("PIPE_03");
            }
            _ => {}
        }
        Ok(())
    }

    /// 877A20 和 8783C5 按 +3B0 对应的动画实例卸除，不按层号误删其他效果。
    fn clear_pipe_layers(&mut self, first: usize) {
        for i in first..6 {
            if let Some(motion) = self.data.extra_motion(i) {
                self.attached.retain(|(a, _)| a.path != motion.body);
            }
        }
    }

    /// 877320 的 +168 先对 211h 指定编号计数。计数超过一后，每次通知都执行 8773D0 和 8773F1。
    pub(super) fn piper_removed(&mut self, removed: u16) {
        if self.info.monster_index != 1077 || self.acknowledged || self.hp <= 0 {
            return;
        }
        let s = self.piper.as_mut().unwrap();
        if matches!(removed, 50100 | 50101 | 50506) {
            s.observed_removals += 1;
        }
        if s.observed_removals <= 1 {
            return;
        }
        if s.cooltimes.is_empty() {
            s.cooltimes = self.data.skills.iter().map(|v| v.cooltime).collect();
        }
        for value in &mut s.cooltimes {
            if *value > 1000 {
                *value -= 1000;
            }
        }
        if let Some(i) = self.data.attack_slot(2) {
            self.attack_timers[i].set_enabled(true);
        }
    }

    /// 50D84F 和 50E5BF 查同一份 +2BC8。没有实例改写时直接用模板值。
    pub(super) fn attack_cooltime(&self, i: usize) -> i32 {
        self.piper
            .as_ref()
            .and_then(|s| s.cooltimes.get(i))
            .copied()
            .unwrap_or(self.data.skills[i].cooltime)
    }

    /// 878603…878739 两个一次性分支。首档先整除再乘四，同帧越过两档也要推迟第二档。
    pub(super) fn piper_health(&mut self) {
        let maximum = self.max_hp();
        let real = self.info.monster_index == 1077;
        let s = self.piper.as_mut().unwrap();
        let mut enable = |slot, enabled| {
            if let Some(i) = self.data.attack_slot(slot) {
                self.attack_timers[i].set_enabled(enabled);
            }
        };
        if real && !s.first_phase && self.hp < maximum / 5 * 4 {
            s.first_phase = true;
            enable(3, true);
            enable(7, true);
        } else if real && !s.second_phase && self.hp < maximum / 2 {
            s.second_phase = true;
            enable(4, false);
            for slot in [6, 8, 2] {
                enable(slot, true);
            }
        }
        // 878073 在实际发动后锁存，8779A6 的共用更新每次撤销原槽 2 的启用位。
        if s.changed_teams {
            enable(2, false);
        }
    }

    /// 877F53 只在原槽 9 以外的状态切换上比较时钟。8782E3 在重入 9 时检查塔是否还存在。
    pub(super) fn piper_resume(
        &mut self,
        map: &CNRDMap,
        basis: i32,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let Some(&Parameters::Piper { delay, .. }) = self.data.piper.as_deref() else {
            return Ok(());
        };
        let s = self.piper.as_mut().unwrap();
        let resume = s.resume.take();
        let mut wave = std::mem::take(&mut s.wave_requested);
        if self.hp <= 0 || self.acknowledged || !controller {
            return Ok(());
        }
        if let Some(entered) = resume {
            self.directed_attack(9, now)?;
            let tower = self.piper_tower();
            let s = self.piper.as_mut().unwrap();
            let elapsed = entered.wrapping_sub(self.created);
            if !tower {
                s.armed = false;
                s.last_wave = elapsed;
                self.switch(State::Waiting, now)?;
            } else if elapsed.wrapping_sub(s.last_wave) > delay {
                s.last_wave = elapsed;
                wave = true;
            }
        }
        if wave {
            self.summon_circle_children(map, basis, &[(1080, 1)], self.position(), self.right);
        }
        Ok(())
    }

    /// 877A51、877AE1 的受伤窗口与 877F53 的召唤间隔互不重置。受控端只随 05、15、16 重放。
    pub(super) fn piper_update(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        basis: i32,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        if self.acknowledged || self.hp <= 0 {
            return Ok(());
        }
        let elapsed = now.wrapping_sub(self.created);
        let data = self.data.clone();
        let Some(parameters) = data.piper.as_deref() else {
            return Ok(());
        };
        let (threshold, window) = match parameters {
            Parameters::Wave(limit) => {
                let s = self.piper.as_mut().unwrap();
                s.wave_limit.get_or_insert_with(|| {
                    if *limit == -1 {
                        (player.runtime.damage.random_value() as i32) % 10
                    } else {
                        *limit
                    }
                });
                if controller && elapsed > 1000 && !matches!(self.state, State::Attack(_)) {
                    let [x, y, _] = self.position();
                    let target = self
                        .objects
                        .action_scene()
                        .iter()
                        .find(|o| {
                            let flags = match o.kind {
                                Kind::Character(_) | Kind::Apc => 0x111,
                                Kind::Monster(_) => 0x211,
                                _ => return false,
                            };
                            o.alive
                                && o.team.and_then(|v| u16::try_from(v).ok()).is_some_and(|t| {
                                    !(200..=204).contains(&t) && self.attacks_team(t, flags)
                                })
                                && (o.position[0] - x).abs() <= 80
                                && (o.position[1] - y).abs() <= 10
                        })
                        .map(|o| o.key);
                    if let Some(key) = target {
                        self.control.target = Some(key);
                        self.directed_attack(0, now)?;
                    }
                }
                return Ok(());
            }
            Parameters::Piper {
                threshold,
                window,
                tops,
                ..
            } => {
                if controller {
                    self.advance_tower_height(tops);
                }
                (*threshold, *window)
            }
        };
        self.piper_health();
        self.piper_resume(map, basis, controller, now)?;
        let tower = self.piper_tower();
        if tower && let Some(states) = &mut self.statuses {
            for kind in crate::character::active_status::ActiveStatus::ALL {
                if states.has(kind) {
                    states.set_monster(kind, &Default::default(), Default::default(), now)?;
                }
            }
        }
        let s = self.piper.as_mut().unwrap();
        if elapsed.wrapping_sub(s.window_start) > window {
            s.window_start = elapsed;
            s.pending |= s.damage > threshold;
            s.damage = 0;
        }
        if s.pending
            && !tower
            && controller
            && self.pending_get_up.is_none()
            && self
                .act_movement
                .as_ref()
                .is_none_or(|m| m.pending.is_none())
        {
            return self.directed_attack(8, now);
        }
        Ok(())
    }

    /// 873FF6 在攻击主体结束时递增次数，即使攻击没碰到敌人也消费这次。达到 D0 走自身死亡。
    pub(super) fn finish_rat_wave(&mut self, now: i32) -> Result<bool> {
        if self.info.monster_index != 1080
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
            || !IsEnd(&self.animation)
        {
            return Ok(false);
        }
        let s = self.piper.as_mut().unwrap();
        s.count += 1;
        if s.wave_limit.is_some_and(|v| s.count >= v) {
            self.assign_act_hp(0, now)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// 877F70、878235 的非空参数块末四字节取 D5。7B179B 首次按原点尝试放置。
    pub(super) fn piper_child_duration(&self, index: u16) -> Option<i32> {
        match self.data.piper.as_deref()? {
            Parameters::Piper { lifetime, .. } if index == 1080 => Some(*lifetime),
            _ => None,
        }
    }
}

impl Battle {
    /// 876C10 以四个组队席位分队，空席不压缩。恢复写零，不改变房主、控制者及召唤归属。
    pub(super) fn advance_piper_teams(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) {
        if self.roster.groups.is_some() {
            return;
        }
        let mut separate = false;
        for m in &mut self.monsters {
            let Some(s) = m.piper.as_mut() else { continue };
            if let Some(start) = s.divided_at {
                if now.wrapping_sub(start) > 60000 || m.hp <= 0 || m.acknowledged {
                    s.divided_at = None;
                    m.clear_pipe_layers(4);
                } else {
                    separate = true;
                }
            }
        }
        if !separate && !self.roster.separate_teams {
            return;
        }
        self.roster.separate_teams = separate;
        let group = |id: [u16; 2]| (id[0] == 0x111).then(|| self.roster.group(id[1])).flatten();
        for actor in std::iter::once(&*player).chain(others.iter().copied()) {
            if let Some(team) = actor.runtime.network_identity.and_then(group) {
                actor.runtime.dungeon_team.set(team);
            }
        }
        // 876F4A、877167 仅改 +198 直接来源，87703C、87725B 仅改 +37C 直接召唤者。
        for o in &mut player.objects.instances {
            if let Some(team) = o.direct_character_team(group) {
                o.team = Some(i32::from(team));
            }
        }
        for m in &mut self.monsters {
            if let Some(team) = m.source().and_then(group) {
                m.team = team;
            }
        }
    }
}

impl Monster {
    /// 8781E0 在 7 启动时钟。877BE0 严格超过 3000 毫秒才读当时的角色目标，失败也消耗一次。
    pub(super) fn advance_rat_rush(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &mut [Apc],
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<()> {
        if !party.controller || self.hp <= 0 || self.acknowledged || !self.rush_due(now) {
            return Ok(());
        }
        self.piper.as_mut().unwrap().rush_started = None;
        let Some(crate::action::Key::Character(id)) = self.control.target else {
            return Ok(());
        };
        let Some(actor) = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .chain(
                apcs.iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| &a.player),
            )
            .find(|p| p.runtime.network_identity == Some(id))
        else {
            return Ok(());
        };
        let [x, y, z] = actor.runtime.position();
        if z >= 5 || actor.runtime.hp.dead || !actor.runtime.can_receive_checked_hit() {
            return Ok(());
        }
        let Some(Parameters::Piper { rush, .. }) = self.data.piper.as_deref() else {
            return Ok(());
        };
        let projectile = rush.clone();
        let packet = crate::global::network::SendHitObjectPacket(
            player,
            self.identity(),
            id,
            CollisionBox::from_bounds([x, y, z, 100, 100, 100]),
            false,
        );
        self.champion_actor_hit(player, apcs, party.others, party.summons, id)?;
        if player.runtime.network_identity == Some(id) {
            self.apply_body_hit(&packet, player, party.equipment_hits, rules, effects)?;
        } else if let Some(a) = apcs.iter_mut().find(|a| a.identity() == id) {
            let before = a.player.runtime.hp.value;
            self.apply_body_hit(&packet, &mut a.player, &mut Vec::new(), rules, effects)?;
            a.monster_event(self, before, true, now)?;
        }
        if !party.others.is_empty() {
            party.hits.push(packet);
        }
        self.native_moving(
            player,
            party,
            now,
            &projectile,
            [x, y, self.position()[2] - z],
            self.right,
            30,
        )?;
        self.native.sounds.push("MOUSE_RUSH");
        Ok(())
    }

    /// 877BE0 的时钟独立于当前动作。接收方分别消费手动命中和突袭物件，允许交换到达顺序。
    fn rush_due(&self, now: i32) -> bool {
        self.piper
            .as_ref()
            .and_then(|p| p.rush_started)
            .is_some_and(|t| now.wrapping_sub(t) > 3000)
    }

    /// 877CF5 的 4FAF50 使用受体原点及三项 100。与普通 ANI 接触分开核销。
    pub(super) fn rush_contact(&self, p: &HitPacket) -> bool {
        self.piper.is_some()
            && self.info.monster_index != 1080
            && p.contact_remaining[2..] == [100; 3]
    }

    /// 944433 将 13 交给受体。控制者、目标和来源由调用处核对，额外拒绝过早、重复、浮空和非有限坐标。
    pub(super) fn accept_rush_hit(&mut self, p: &HitPacket, now: i32) -> bool {
        if self.hp <= 0
            || self.acknowledged
            || p.stuck
            || !self.rush_due(now)
            || self.piper.as_ref().unwrap().rush_hit
            || p.contact_remaining[1] >= 5
            || !f32::from_bits(p.contact_x_bits).is_finite()
            || self
                .control
                .target
                .is_some_and(|key| key != crate::action::Key::Character(p.target))
        {
            return false;
        }
        self.piper.as_mut().unwrap().rush_hit = true;
        true
    }

    /// 877D7C → 4FA8F0。完整核对 15h 的原 PTL、等级、身份域、地图范围及本次原槽 7。
    pub(super) fn receive_rat_rush(
        &mut self,
        p: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some(Parameters::Piper { rush, .. }) = self.data.piper.as_deref() else {
            return Ok(false);
        };
        let [x, y, z] = p.motion.position;
        if !self.rush_due(now)
            || self.piper.as_ref().unwrap().rush_shot
            || p.parameter != 30
            || p.motion.right != self.right
            || !(0..map.columns() as i32 * 16).contains(&x)
            || !(0..map.rows() as i32 * 12).contains(&y)
            || self.position()[2].wrapping_sub(z) >= 5
            || z > self.position()[2]
            || p.motion != rush.movement(p.motion.position, p.motion.right, rush.initial_yaw()?)?
        {
            return Ok(false);
        }
        let attack = self.attack_values();
        let o = rush.fire_at_level(
            &mut self.objects,
            now,
            p.motion.position,
            p.motion.right,
            rush.lifetime().unwrap_or(-1),
            [i32::from(rush.initial_yaw()?), rush.pitch()],
            p.parameter,
        )?;
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        o.receive_projectile(p.identity);
        self.native.sounds.push("MOUSE_RUSH");
        self.piper.as_mut().unwrap().rush_shot = true;
        Ok(true)
    }
}
