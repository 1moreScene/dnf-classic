//! E1CCFC，CNLordofLight 的状态、附层与两种创建入口。
use super::*;
use crate::passive_object::EffectClip;
use dnf_protocol::peer::{MonsterMessagePacket, StationaryObjectPacket};

/// 80920A 状态十七参数。809175 写入的落雷等级与攻击概率槽独立。
pub(super) const ALTITUDE: i32 = 200;
pub(super) const THUNDER: (u16, i32, i16) = (30072, 20, 150);

pub(super) struct Parameters {
    layers: Vec<Motion>,
    pub(super) shield: Motion,
    charge: EffectClip,
    guard: EffectClip,
    death: EffectClip,
    blast: Arc<crate::passive_object::ObjectDefinition>,
    fragments: [Arc<crate::particle_scene::GraphicSource>; 2],
    chance: u32,
}
#[derive(Default)]
pub(super) struct Instance {
    copy_id: Option<[u16; 2]>,
    quest_active: bool,
    copy: bool,
    revealed: bool,
    blast_created: bool,
    balloon: bool,
    pub(super) shield: bool,
    shield_visible: bool,
    pub(super) vertical: Option<crate::physics::MotionAxis>,
    last_rise: i32,
    fired: u8,
    bolt: usize,
    warned: bool,
    pub(super) returning: bool,
}

impl Monster {
    /// 808876 的哨兵阻止分身再次请求 0Eh。分身独立于地图击杀表，关闭自身攻击和受击。
    pub(super) fn lord_copy(&self) -> bool {
        self.lord.as_ref().is_some_and(|s| s.copy)
    }

    /// 8088E2 的临时坐标不进入绘制或地图校正。
    pub(super) fn lord_copy_hidden(&self) -> bool {
        self.lord.as_ref().is_some_and(|s| s.copy && !s.revealed)
    }

    /// 809A12 仅本体收到自己的移除回调时检查任务快照。
    pub(super) fn lord_reveal(&self) -> Option<[u16; 2]> {
        let s = self.lord.as_ref()?;
        if s.quest_active || !crate::combat::is_boss(self.info.monster_type) {
            return None;
        }
        s.copy_id
    }

    /// 809AE5、E6BED8 的原文与时长。由同一个 539A70 气泡消费者显示。
    pub fn take_lord_balloon(&mut self) -> Option<(&'static str, u64)> {
        std::mem::take(&mut self.lord.as_mut()?.balloon).then_some(("......", 10000))
    }
}

impl Battle {
    /// 7B90C4 → 809185 在构造时查询进行中任务 20，结果不随本体的生命或控制权变化。
    pub fn set_lord_quest(&mut self, active: bool) {
        for m in &mut self.monsters {
            if let Some(s) = m.lord.as_mut() {
                s.quest_active = active;
            }
        }
    }

    /// 80850C 在第一次分配控制席前使用入场控制权。808532 是尾跳转，不能等到半血再取号。
    pub(super) fn register_lords(&mut self, player: &mut PlayerCharacter, now: i32) -> Result<()> {
        let controller = self.local_actor();
        for i in 0..self.monsters.len() {
            let m = &self.monsters[i];
            if !m
                .lord
                .as_ref()
                .is_some_and(|s| !s.copy && s.copy_id.is_none())
                || !crate::combat::is_boss(m.info.monster_type)
                || m.master() != Some(controller)
                || m.acknowledged
                || m.hp <= 0
            {
                continue;
            }
            let used = self.monsters.iter().map(|m| m.identity()[1]).collect();
            let uid = summon::allocate(player, &used)?;
            let packet = MonsterMessagePacket {
                object: m.identity(),
                controller,
                command: 0x0e,
                arguments: vec![uid.into()],
            };
            if self.receive_lord_copy(&packet, now)? {
                player.objects.summon_ids.insert(uid);
                if self.roster.members.iter().flatten().count() > 1 {
                    self.summons.created.push(packet.message()?);
                }
            }
        }
        self.summons.registered_lords = true;
        Ok(())
    }

    /// 8087D0 → 51F117 把网络域零和一个 WORD 的编号分别写入 +B8 与 +BC。
    pub(super) fn receive_lord_copy(&mut self, p: &MonsterMessagePacket, now: i32) -> Result<bool> {
        let [uid] = p.arguments.as_slice() else {
            return Ok(false);
        };
        let Ok(uid) = u16::try_from(*uid) else {
            return Ok(false);
        };
        let id = [0, uid];
        if uid == u16::MAX || self.has_object(id) || self.summons.retired.contains(&id) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.object
                && m.master() == Some(p.controller)
                && m.lord
                    .as_ref()
                    .is_some_and(|s| !s.copy && s.copy_id.is_none())
                && crate::combat::is_boss(m.info.monster_type)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let [_, y, z] = m.position();
        let mut copy = m.spawn_copy(id, [-3000, y, z], 0, now)?;
        copy.info.monster_type = 3;
        copy.sight = Some(-1);
        copy.lord.as_mut().unwrap().copy = true;
        m.lord.as_mut().unwrap().copy_id = Some(id);
        self.monsters.push(copy);
        Ok(true)
    }

    /// 809A4C 在本体原位置显示零队分身，Z 取 +210。仅分身自己的控制者创建一次模式一冲击波。
    pub(super) fn reveal_lord_copy(
        &mut self,
        id: [u16; 2],
        [x, y, _]: [i32; 3],
        right: bool,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id && m.lord_copy_hidden())
        else {
            return Ok(());
        };
        m.set_attack_position([x, y, m.data.floating_height]);
        m.right = right;
        let s = m.lord.as_mut().unwrap();
        s.revealed = true;
        s.balloon = true;
        if m.master() == Some(local) {
            let seat = self
                .roster
                .members
                .iter()
                .position(|a| *a == Some(local))
                .context("missing controller")?;
            let networked = self.roster.members.iter().flatten().count() > 1;
            let def = m.data.lord.as_ref().unwrap().blast.clone();
            m.objects.install_native_scene(id, m.objects.snapshot());
            m.publish_stationary(
                player,
                &mut self.summons,
                seat as u8,
                networked,
                now,
                id,
                def,
                m.position(),
                right.into(),
                1,
                false,
            )?;
            m.lord.as_mut().unwrap().blast_created = true;
        }
        Ok(())
    }

    /// 15h 模式一使用分身而非本体的控制席、坐标和朝向，同一分身不接受第二个编号。
    pub fn receive_lord_blast(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 48001 || p.parameter != 1 {
            return Ok(None);
        }
        if !self.accepts_stationary(sender, p) || !p.direction.horizontal() {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.lord
                    .as_ref()
                    .is_some_and(|s| s.copy && s.revealed && !s.blast_created)
                && p.position.map(i32::from) == m.position()
                && p.direction.initial_right() == m.right
        }) else {
            return Ok(Some(false));
        };
        m.objects
            .install_native_scene(m.identity(), m.objects.snapshot());
        m.install_stationary(p, m.data.lord.as_ref().unwrap().blast.clone(), now)?;
        m.lord.as_mut().unwrap().blast_created = true;
        self.summons.shots.insert(p.identity);
        Ok(Some(true))
    }
}

impl Parameters {
    /// 8089C0、809033、80956B、808930 分别读取 ETC 0、4/5/3、1/2、6。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Arc<Self>>> {
        if id != 3000 {
            return Ok(None);
        }
        let layer = |i| motion("[etc motion]", i)?.context("missing CNLordofLight motion");
        custom.insert(0, layer(0)?);
        Ok(Some(Arc::new(Self {
            layers: (1..=5).map(layer).collect::<Result<_>>()?,
            shield: layer(6)?,
            blast: Arc::new(crate::passive_object::ObjectDefinition::load(pvf, 48001)?),
            death: EffectClip::load(pvf, "monster/lordoflight/lol/die.ani")?,
            fragments: [
                crate::particle_scene::GraphicSource::load(
                    pvf,
                    "monster/lordoflight/lolparticle/diearmorparticle.ptl",
                )?,
                crate::particle_scene::GraphicSource::load(
                    pvf,
                    "monster/lordoflight/lolparticle/diehikari.ptl",
                )?,
            ],
            chance: mob.field("[int data]")?.integer(0)?.try_into()?,
            charge: EffectClip::load(pvf, "common/commoneffect/animation/concentrationeffect.ani")?,
            guard: EffectClip::load(pvf, "monster/lordoflight/lol/guardeffect.ani")?,
        })))
    }
}

impl Monster {
    /// 808BE0、808CE0 的第二个栈参数为 HP 档。离开低血量仍只开盾一次。
    pub(super) fn lord_condition(&mut self, old: [i32; 2], new: [i32; 2]) {
        let Some(s) = self.lord.as_mut() else { return };
        if (old[0] == 0 || new[0] == 0) && !s.shield {
            s.shield = true;
            self.native.sounds.push("SHIELD_FLASH");
        }
        let mut speed = self.native_multipliers.get(&11).copied().unwrap_or(1.);
        if old[0] == 0 {
            speed -= 0.3;
        }
        if old == [2, 0] {
            speed += 0.3;
        }
        if new[0] == 0 || new == [2, 0] {
            speed += 0.3;
        }
        self.set_native_attribute_multiplier(11, speed);
    }

    /// 808480 用单精度常量乘伤害百分比，再向零截断。
    pub(super) fn lord_shield(&self) -> bool {
        self.lord.as_ref().is_some_and(|s| s.shield)
    }

    /// 8098D0 在目标 Y+1 处创建跟随的防御效果。
    pub(super) fn lord_contact(&mut self, now: i32) -> Result<()> {
        if self.lord_shield() {
            let effect = self.data.lord.as_ref().unwrap().guard.following(
                now,
                self.position(),
                [0, 1, 0],
                self.right,
            )?;
            self.objects.effects.push(effect);
        }
        Ok(())
    }

    /// 808F27 在基类装入原槽前检查实际目标距离。接收端只回放已确定的槽。
    pub(super) fn lord_attack(&mut self, i: usize, target: [i32; 3], now: i32) -> Result<()> {
        let i = if self.data.skills[i].index == 1
            && object_distance(self.position(), target) < self.data.attack_kinds[2].ranges[0][0]
        {
            self.data.attack_slot(2).context("missing Nova")?
        } else {
            i
        };
        self.switch(State::Attack(i), now)
    }

    /// 8082F0 先执行公共模式更新。809260 对近身的多个敌人另用整数槽零抽取。
    fn lord_mode(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.position()[2] != self.data.floating_height {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        if self.native_ai_mode.mode == 0 {
            self.initialize_native_ai_mode(now)?;
        }
        let mut draw = || player.runtime.damage.random_value() % 100;
        let next = match self.native_ai_mode.mode {
            13..=15 if target => Some(4),
            4 | 5 if !target => Some(13),
            4 if draw() < 10 => Some(5),
            5 if draw() < 30 => Some(4),
            _ => None,
        };
        if let Some(mode) = next {
            self.change_native_ai_mode(mode, now)?;
        }
        if target && matches!(self.state, State::Waiting | State::Moving) {
            let r = self.data.attack_kinds[2].ranges;
            let limit = ((r[0][0] + r[2][0]) as f32 * 1.5) as i32;
            let near = |p: &PlayerCharacter| {
                !p.runtime.hp.dead
                    && !p.effects.camouflaged
                    && object_distance(self.position(), p.runtime.position()) <= limit
            };
            let count = std::iter::once(&*player)
                .chain(party.others.iter().copied())
                .filter(|p| near(p))
                .count()
                + apcs
                    .iter()
                    .filter(|a| a.team != self.team() && !a.acknowledged && near(&a.player))
                    .count()
                + party
                    .before
                    .iter()
                    .chain(party.after)
                    .filter(|m| {
                        m.team() != self.team()
                            && m.hp > 0
                            && m.active()
                            && object_distance(self.position(), m.position()) <= limit
                    })
                    .count();
            if count >= 2
                && player.runtime.damage.random_value() % 100
                    < self.data.lord.as_ref().unwrap().chance
            {
                self.switch(
                    State::Attack(self.data.attack_slot(2).context("missing Nova")?),
                    now,
                )?;
            }
        }
        Ok(())
    }

    /// 808E70、8089C0 切入原生动作，停止上一招循环声。附层由公共换动作路径清除。
    pub(super) fn enter_lord(&mut self, previous: State, now: i32) -> Result<()> {
        let p = self.data.lord.as_ref().unwrap();
        let s = self.lord.as_mut().unwrap();
        s.fired = 0;
        s.returning = previous == State::Custom(0) && self.state == State::Waiting;
        if let State::Attack(i) = previous {
            match self.data.skills[i].index {
                1 => self.native.sound_groups.push((0xb1ff, None)),
                2 => self.native.sound_groups.push((0xb200, None)),
                _ => {}
            }
        }
        if previous == State::Custom(0) {
            for timer in &mut self.attack_timers {
                timer.set_enabled(true);
            }
            self.act_vertical = None;
        }
        if !matches!(
            self.state,
            State::Waiting | State::Moving | State::Custom(0)
        ) {
            s.vertical = None;
        }
        self.native.reset_shots();
        match self.state {
            State::Attack(i) => match self.data.skills[i].index {
                1 => {
                    self.native
                        .sound_groups
                        .push((0xb1ff, Some("ZIEG_LASER_READY_LOOP")));
                    self.native.sounds.push("ZIEG_CAST_LASER");
                }
                2 => {
                    self.native
                        .sound_groups
                        .push((0xb200, Some("ZIEG_NOVA_READY_LOOP")));
                    self.native.sounds.push("ZIEG_CAST_NOVA");
                    for slot in [4, 5, 3] {
                        Self::attach_layer(
                            &mut self.attached,
                            &p.layers[slot - 1],
                            100,
                            [0; 2],
                            now,
                        )?;
                    }
                }
                _ => {}
            },
            State::Custom(0) => {
                self.native.sounds.push("ZIEG_LAUGH");
                s.bolt = 1;
                s.warned = false;
                for timer in &mut self.attack_timers {
                    timer.set_enabled(false);
                }
                self.act_vertical = None;
                self.lord_float(ALTITUDE)?;
            }
            State::Waiting | State::Moving
                if !matches!(previous, State::Waiting | State::Moving) =>
            {
                self.lord_float(self.data.floating_height)?
            }
            State::Down => self.native.sounds.push("ZIEG_DIE_VOICE"),
            _ => {}
        }
        Ok(())
    }

    /// 808A34 以 522B60 设置竖直初速，521A60 在速度到零时停止加速。
    pub(super) fn lord_float(&mut self, height: i32) -> Result<()> {
        let distance = height - self.position()[2];
        let mut physics = self.attack_physics();
        self.lord.as_mut().unwrap().vertical = Some(physics.floating_axis(distance)?);
        Ok(())
    }

    /// 808610 每个帧号只消费一次，下一帧先解除闩锁，预警由控制者登记。
    fn lord_bolts(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let frame = self.animation.frame.unwrap_or(0);
        let s = self.lord.as_mut().unwrap();
        if frame == s.bolt && !s.warned && s.bolt <= 10 {
            s.warned = true;
            if controller {
                let mut point = self.footprint();
                let [x, y, _] = self.position();
                for _ in 0..=100 {
                    point.position = [
                        x + (player.runtime.damage.random_value() % 400) as i32 - 201,
                        y + (player.runtime.damage.random_value() % 100) as i32 - 51,
                        0,
                    ];
                    if map.can_place_instance(&point, 0, &[], &self.passage) {
                        break;
                    }
                }
                self.native
                    .markers
                    .push([point.position[0], point.position[1]]);
            }
        } else if frame == s.bolt + 1 {
            s.bolt += 1;
            s.warned = false;
        }
        if controller && self.animation.finished {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }

    /// 809B30 按本次主体帧分派。8091A0 的十五秒时钟即使未找到目标也会刷新。
    pub(super) fn advance_lord(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<()> {
        let s = self.lord.as_mut().unwrap();
        // 808610 请求状态十八后，本轮不能再由走位覆盖待发布的回落。
        s.returning = false;
        if s.shield && !s.shield_visible {
            Self::attach_layer(
                &mut self.attached,
                &self.data.lord.as_ref().unwrap().shield,
                100,
                [0, -self.data.floating_height],
                now,
            )?;
            s.shield_visible = true;
        }
        if let Some(z) = &mut s.vertical {
            z.advance(dt, None)?;
            self.position[2] = z.position;
            // 521A60 按整毫秒截止，残留的小数速度不能在停住后继续累积。
            if z.acceleration_remaining_ms == 0 {
                self.position[2] = if self.state == State::Custom(0) {
                    ALTITUDE
                } else {
                    self.data.floating_height
                } as f32;
                s.vertical = None;
            }
        }
        if self.state == State::Custom(0) {
            return self.lord_bolts(player, map, party.controller, now);
        }
        if party.controller && self.native_ai_mode_due(now) {
            self.lord_mode(player, party, apcs, now)?;
        }
        let State::Attack(i) = self.state else {
            let age = now.wrapping_sub(self.created);
            let s = self.lord.as_mut().unwrap();
            if party.controller && age.wrapping_sub(s.last_rise) > 15000 {
                s.last_rise = age;
                if matches!(self.state, State::Waiting | State::Moving)
                    && self.control.target.is_some()
                {
                    self.switch(State::Custom(0), now)?;
                }
            }
            return Ok(());
        };
        let frame = self.animation.frame.unwrap_or(0);
        let slot = self.data.skills[i].index;
        let bit = match (slot, frame) {
            (0, 3..) | (2, 4) | (1, 2) => 1,
            (1, 5) => 2,
            (1, 6) => 4,
            _ => return Ok(()),
        };
        let s = self.lord.as_mut().unwrap();
        if s.fired & bit != 0 {
            return Ok(());
        }
        s.fired |= bit;
        let p = self.data.lord.as_ref().unwrap();
        match slot {
            0 => self.native.sounds.push("SWING_LONG"),
            2 => {
                self.native.sound_groups.push((0xb200, None));
                self.native.sounds.push("ZIEG_NOVA_FIRE");
            }
            1 if frame == 6 => {
                for (slot, layer) in [(1, 100), (2, 200)] {
                    Self::attach_layer(
                        &mut self.attached,
                        &p.layers[slot - 1],
                        layer,
                        [0; 2],
                        now,
                    )?;
                }
                self.native.sound_groups.push((0xb1ff, None));
            }
            1 => {
                let (pos, segments) =
                    salvo::laser_placement(self.position(), self.right, map, [70, 120]);
                let index = if frame == 2 {
                    self.objects
                        .effects
                        .push(p.charge.independent(now, pos, self.right)?);
                    48029
                } else {
                    self.native.sounds.push("ZIEG_LASER_FIRE");
                    46003
                };
                if party.controller {
                    let def = self.data.attack_motion.stationary[&index].clone();
                    self.native_stationary(
                        player,
                        party,
                        now,
                        self.identity(),
                        def,
                        pos,
                        self.right.into(),
                        segments,
                        false,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 809610 在移除回调创建独立死亡动作与两组粒子，不能被主体回收打断。
    pub(super) fn lord_removed(
        &self,
        scene: &mut crate::particle_scene::ParticleScene,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let Some(p) = &self.data.lord else {
            return Ok(());
        };
        let mut pos = self.position();
        player
            .objects
            .effects
            .push(p.death.independent(now, pos, self.right)?);
        pos[2] += 50;
        for source in &p.fragments {
            scene.emit_at_position(source, pos, self.right, now);
        }
        Ok(())
    }

    /// 15h 仅接受同一次 Cast 的两种声明，按地图和发射方向复算坐标、段数。
    pub(super) fn receive_lord_laser(
        &mut self,
        p: &StationaryObjectPacket<0>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==1) {
            return Ok(false);
        }
        let bit = match p.index {
            48029 => 1,
            46003 => 2,
            _ => return Ok(false),
        };
        let (pos, n) = salvo::laser_placement(self.position(), self.right, map, [70, 120]);
        if self.native.received_laser & bit != 0
            || p.direction.initial_right() != self.right
            || p.position.map(i32::from) != pos
            || n != p.parameter
        {
            return Ok(false);
        }
        self.install_stationary(p, self.data.attack_motion.stationary[&p.index].clone(), now)?;
        self.native.received_laser |= bit;
        Ok(true)
    }
}
