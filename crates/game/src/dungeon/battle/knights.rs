//! 814DE0 的 CNSoldier、驱逐者、五守卫与锤王。原生状态、动画、对象与命中分别交给现有公共消费者。
use crate::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use crate::global::attack::GetAttackType;
use crate::global::object::{GetDirection, GetXPos, GetZPos, IsMyControlObject};
use crate::global::status::sendSetActiveStatusPacket;
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{SetStatePacket, StationaryObjectPacket, passive_network};
mod legion;
mod visual;
mod wake;
pub(super) use wake::{expeller_start,Wake};
use wake::Start;

pub(super) struct Parameters {
    pub(super) slide: Option<AttackInfo>,
    start: Start,
    armor_break: bool,
    visual: visual::Resources,
    flame: Option<Arc<crate::character::flame_aura::Definition>>,
    counter: Option<Arc<crate::character::fire_bomb::Definition>>,
    pub(super) ints: Vec<i32>,
    objects: BTreeMap<u16, Arc<ObjectDefinition>>,
}

#[derive(Default)]
pub(super) struct Knight {
    pub(super) slide_target: Option<[u16; 2]>,
    formation_clock: Option<i32>,
    pub(super) formation_position: Option<[i32; 2]>,
    visual: visual::Instance,
    pub(super) messages: Vec<dnf_protocol::peer::MonsterMessagePacket>,
    ice_target: Option<[u16; 2]>,
    damage_window: i32,
    damage_total: i32,
    stomp_ready: i32,
    pub awake: bool,
    started: bool,
    called: bool,
    legs_broken: bool,
    phase: i8,
    pub stage: usize,
    mode: Option<u8>,
    since: i32,
    duration: i32,
    next: i32,
    next_defense: i32,
    release_defense: bool,
    camouflaged: bool,
    camouflage_at: i32,
    next_teleport: i32,
    contacted: bool,
    pub scale: f32,
    pub pending: Vec<SetStatePacket>,
    cast: Option<(i32, bool)>,
    stomps: usize,
    pub contacts: Vec<dnf_protocol::peer::StatusObjectPacket>,
}

impl Parameters {
    /// 80BCE0、810080、812610 等读取 MOB 的原整数槽；对象加载复用同一工厂。
    pub(super) fn load(pvf: &Archive, mob: &Doc, id: u16, path: &str, level: i32) -> Result<Option<Box<Self>>> {
        let expeller = expeller_start(id);
        let len = match id {
            _ if expeller.is_some() => 0,
            711 => 14,
            50064 => 16,
            50065 => 9,
            id if native_rtti::guard_block(id) => 13,
            50067 => 5,
            50068 => 11,
            _ => return Ok(None),
        };
        let row = mob.field("[int data]")?;
        let ints = (0..len)
            .map(|i| row.integer(i))
            .collect::<Result<Vec<_>>>()?;
        let counter = if id == 50064 {
            Some(crate::character::fire_bomb::Definition::load(
                pvf, ints[13], ints[14], ints[15],
            )?)
        } else {
            None
        };
        let slots: &[u16] = match id {
            711 => &[30312],
            50067 => &[30310],
            50068 => &[30311],
            id if native_rtti::guard_block(id) => &[42003, 42004, 42005, 42006, 48011],
            _ => &[],
        };
        let mut objects = BTreeMap::new();
        for &i in slots {
            objects.insert(i, ObjectDefinition::load(pvf, i.into())?.into());
        }
        let flame = if id == 50064 {
            Some(crate::character::flame_aura::Definition::load(
                pvf, ints[8], ints[9], ints[10],
            )?)
        } else {
            None
        };
        Ok(Some(Box::new(Self {
            // 80D84B 通过 537A00 固定取附加攻击槽 0，与普通攻击槽分开。
            slide: if id == 704 {
                let file = mob.resource(path, "[etc attack info]", 0)?.context("missing Legion sliding attack")?;
                Some(AttackInfo::from_monster_script(&pvf.read(&file)?, level)?)
            } else { None },
            start: expeller.unwrap_or(if id == 711 { Start::Idle } else { Start::Guard }),
            // 81177F 默认开，813DAD、810534、8103F6、810288 和 80D546 分别关闭。
            armor_break: native_rtti::expeller(id) || id == 701,
            visual: visual::Resources::load(pvf, id)?,
            flame,
            ints,
            objects,
            counter,
        })))
    }
}

impl Monster {
    /// 7A70A0 只控制抓取，不能用它阻断普通命中和受击反馈。
    pub(super) fn knight_grabbable(&self) -> bool {
        self.wake.is_none() && self.knight.as_ref().is_none_or(|k| k.cast.is_none())
    }

    /// 80B950 在状态 17 的主体结束之前拒绝普通 AI 改态，受击、运动校正仍照常消费。
    pub(super) fn knight_defending(&self) -> bool {
        self.knight.as_ref().is_some_and(|k| k.mode == Some(17))
    }

    /// 80C48D…80C4B5 在主体完成后由控制席请求状态零，接收端用同一入口卸下防御动作。
    fn end_knight_defense(&mut self, now: i32) -> Result<()> {
        let k = self.knight.as_mut().unwrap();
        k.mode = None;
        k.release_defense = false;
        self.attack_motion.extra = None;
        self.attack_motion.axes = None;
        self.walking_velocity = [0.; 2];
        self.animation = CreateAnimation(self.data.idle.clip.clone(), now)?;
        ProcAnimation(&mut self.animation, now)?;
        self.refresh_instance_clip();
        Ok(())
    }

    /// 80C47E 只在 +60C 的检查帧读结束位，812973 也能经 80AC40 排队状态零。
    pub(super) fn finish_soldier_defense(&mut self, now: i32) -> Result<()> {
        if !self.knight_defending()
            || self.hp <= 0
            || !native_rtti::expeller(self.info.monster_index)
        {
            return Ok(());
        }
        if self.knight.as_ref().unwrap().release_defense
            || self.native_ai_mode_due(now) && IsEnd(&self.animation)
        {
            self.end_knight_defense(now)?;
            self.state_changed = true;
        }
        Ok(())
    }

    /// 8107C0 将守护模式剩余时间交给 4BACF0，与 ACT 施法共用原五十像素读条。
    pub(super) fn knight_gauge_width(&self) -> Option<i32> {
        let k = self.knight.as_ref()?;
        if !native_rtti::guard_block(self.info.monster_index) || !k.awake || !k.mode.is_some_and(|mode| mode < 2) {
            return None;
        }
        let elapsed = self.last.unwrap_or(self.created).wrapping_sub(k.since);
        (k.duration > 0 && elapsed >= 0 && elapsed < k.duration)
            .then(|| crate::character::casting::gauge_width(elapsed, k.duration))
    }

    /// 501AA0 的公共头要求控制角色 UID；所有派生消息经同一个可靠队列发出。
    fn knight_message(&mut self, command: u16, arguments: Vec<i32>) {
        if let Some(controller) = self.master() {
            let object = self.identity();
            self.knight
                .as_mut()
                .unwrap()
                .messages
                .push(dnf_protocol::peer::MonsterMessagePacket {
                    object,
                    controller,
                    command,
                    arguments,
                });
        }
    }

    /// 80BA80 累计 5074E0 返回的伤害；第三攻击槽把该窗口清零，STUCK 的预估不累计。
    pub(super) fn native_damage_contact(&mut self, damage: i32) {
        if let Some(r)=&mut self.rider {r.damage=r.damage.wrapping_add(damage);}
        if self.info.monster_index != 711 {
            return;
        }
        let third = matches!(self.state,State::Attack(i) if self.data.skills[i].index==3);
        let k = self.knight.as_mut().unwrap();
        if third {
            k.damage_total = 0;
        } else {
            k.damage_total = k.damage_total.wrapping_add(damage);
        }
    }

    /// 80A090 的 32Ch 防御响应。按 x87 乘原 f32 再截断，物理打击得到 34，切割 25，魔法 50。
    pub(super) fn knight_damage_percent(&self, attack: &AttackInfo) -> i32 {
        let Some(k) = &self.knight else { return 100 };
        if !k.awake || self.knight_absorbs(attack) {
            return 0;
        }
        if k.mode != Some(17) {
            return 100;
        }
        let rate = if GetAttackType(attack) == 1 {
            0.5_f32
        } else {
            match attack.hit_attack_type {
                0 => 0.35_f32,
                1 => 0.25_f32,
                _ => 1.,
            }
        };
        crate::numeric::truncate_i32(100. * f64::from(rate))
    }

    /// 80B950 在未唤醒和防御状态拒绝普通受击动作，生命和反馈仍由公共命中回调处理。
    pub(super) fn knight_reaction_blocked(&self, attack: &AttackInfo) -> bool {
        self.soldier_sleeping() || self.knight.as_ref().is_some_and(|k| k.mode == Some(17))
            || self.knight_absorbs(attack)
    }

    /// 80D170、80D320 修改的是 IMAGE POS 的 Y 分量，ADBEAA、ADBEB7 证实其结构位置。
    pub(super) fn knight_image_position(&self) -> [i32; 2] {
        if self.knight.as_ref().is_some_and(|k| k.phase == 2) {
            [0, 40]
        } else {
            [0; 2]
        }
    }

    /// 80BE40 的 +230/+240/+260 分别是移速、攻速和恢复倍率；80C2DA 的火守卫只改前两项。
    pub(super) fn update_knight_rates(&mut self) {
        let Some(k) = &self.knight else { return };
        let p = &self.data.knight.as_ref().unwrap().ints;
        let (speed, recovery) = match self.info.monster_index {
            50065 => (
                k.stage as f32 * p[5] as f32 * 0.01,
                k.stage as f32 * p[6] as f32 * 0.01,
            ),
            50064 => (k.stage as f32 * p[11] as f32 * 0.01, 0.),
            _ => return,
        };
        for (kind, value) in [(10, speed), (11, speed), (34, recovery)] {
            if value == 0. {
                self.native_multipliers.remove(&kind);
            } else {
                self.native_multipliers.insert(kind, 1.+value);
            }
        }
    }

    /// 火守卫 18h/1Ah 的收包和本机切换都先更新相同的倍率，动画事件仍由主体推进统一派发。
    pub(super) fn set_knight_fire_stage(&mut self, stage: u8, code: u8) {
        if self.info.monster_index != 50064 {
            return;
        }
        if code == 0x18 {
            self.request_speech(24, Some(1), true); // 80CD41
        }
        if let Some(k) = &mut self.knight {
            if code == 0x18 {
                self.native.sounds.push("CONDITION_HASTE");
            } else if code == 0x1a {
                self.native.sounds.push("CONDITION_SLOW");
            }
            k.stage = stage.into();
        }
        self.update_knight_rates();
    }

    /// 80A000 的生命先落单精度。80EFE0 在一次伤害跨过多档时依次卸装，只播放一份粒子。
    fn knight_phase(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        if !self.data.knight.as_ref().unwrap().armor_break {
            return Ok(());
        }
        let phase = [0.75_f32, 0.5, 0.2]
            .iter()
            .filter(|&&p| f64::from(self.hp as f32) <= self.max_hp() as f64 * f64::from(p))
            .count() as i8
            - 1;
        let k = self.knight.as_mut().unwrap();
        if phase <= k.phase {
            return Ok(());
        }
        k.phase = phase;
        if phase == 2 {
            k.legs_broken = true;
            if controller {
                self.knight_message(0x13, vec![]);
            }
        }
        let slots: &[usize] = match phase {
            0 => &[0, 1],
            1 => &[0, 1, 17],
            _ => &[0, 1, 17, 14],
        };
        self.remove_equipment(slots);
        let offset = self.knight_image_position();
        for (sub, _) in &mut self.attached {
            sub.clock.image_position_offset = offset;
        }
        self.emit_soldier_parts(player, now);
        Ok(())
    }

    /// 80FA2E 和 80F130 共用 +3048，坐标取对象的 Z 加 65；侍剑骑兵受击不卸 EQU。
    pub(super) fn soldier_hit(&mut self, player: &mut PlayerCharacter, stuck: bool, now: i32) {
        self.trigger_soldier(now);
        // 809D87…809DA5 的声音只要求状态 17，STUCK 省略的是 +708 的滑动与火花。
        if self.knight_defending() {
            self.native.sounds.push("STAFF_HIT");
        }
        if let Some(p)=&self.data.statue {
            let [x,y,z]=self.position();
            player.particles.emit_at_position(&p.broken,[x-20,y,z+20],self.right,now);
        }
        if self.info.monster_index == 705 && !stuck {
            self.emit_soldier_parts(player, now);
        }
    }

    /// 520160 交付断甲物件的粒子，不新增活动怪物或复制受击判定。
    fn emit_soldier_parts(&self, player: &mut PlayerCharacter, now: i32) {
        let mut point = self.position();
        point[2] += 65;
        player.particles.emit_at_position(
            &self.data.knight.as_ref().unwrap().visual.broken,
            point,
            self.right,
            now,
        );
    }

    /// 80DAC0、80BB40 只在进入原攻击槽时启动独立计时，攻击速度读取公共最终值。
    pub(super) fn enter_knight_attack(&mut self, now: i32) -> Result<()> {
        let Some(k) = self.knight.as_mut().filter(|k| k.awake) else {
            return Ok(());
        };
        if k.mode == Some(17) && self.state != State::Waiting {
            k.mode = None;
            k.release_defense = false;
        }
        if self.state == State::Down {
            self.stop_soldier_audio();
        }
        let slot = if let State::Attack(i) = self.state {
            Some(self.data.skills[i].index)
        } else {
            None
        };
        if (self.info.monster_index, slot) == (704, Some(0)) {
            self.native.sounds.push("LEGION_SHOUT");
        }
        let kind = match (self.info.monster_index, slot) {
            (711, Some(3)) => Some((1, "HAMMER_KING_01")),
            (50068, Some(2)) => Some((5, "LIGHT_GUARD_SHINE")),
            _ => None,
        };
        if let Some((layer, sound)) = kind {
            let delay = self.data.knight.as_ref().unwrap().ints[6];
            let speed = self.attack_rate();
            let k = self.knight.as_mut().unwrap();
            k.cast = Some((
                now.wrapping_add((delay as f64 * 1000. / speed as f64) as i32),
                false,
            ));
            if self.info.monster_index == 711 {
                k.damage_total = 0;
            }
            let sound = if self.info.monster_index == 711 {
                let line = 2 + k.stomps;
                let sound = ["HAMMER_KING_01", "HAMMER_KING_02", "HAMMER_KING_03"][k.stomps];
                k.stomps = (k.stomps + 1) % 3;
                if k.stomps == 0 {
                    k.stomp_ready = now.wrapping_add(self.data.knight.as_ref().unwrap().ints[10]);
                }
                // 80DB14 在轮换之前用 +31A4 同时确定文本下标与声音。
                self.request_speech(24, Some(line), false);
                sound
            } else {
                self.request_speech(24, Some(2), true); // 80BBD9
                sound
            };
            self.native.sounds.push(sound);
            self.native_layer(layer, 1, [0, -self.hit_height()], now)?;
            let offset = self.knight_image_position();
            for (a, _) in &mut self.attached {
                a.clock.image_position_offset = offset;
            }
        } else {
            self.knight.as_mut().unwrap().cast = None;
            self.attached.retain(|(a, _)| a.layer != 1);
        }
        Ok(())
    }

    /// 812B20 的地震与 810880 的闪光均只触发一次。跳跃高度和朝向在触发时查询。
    pub(super) fn advance_knight_cast(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &mut [Apc],
        now: i32,
    ) -> Result<()> {
        let Some((at, false)) = self.knight.as_ref().and_then(|k| k.cast) else {
            return Ok(());
        };
        if now.wrapping_sub(at) <= 0 {
            return Ok(());
        }
        self.knight.as_mut().unwrap().cast = Some((at, true));
        self.attached.retain(|(a, _)| a.layer != 1);
        if self.info.monster_index == 711 {
            if party.controller {
                let height = self.data.knight.as_ref().unwrap().ints[9];
                for target in std::iter::once(&*player)
                    .chain(party.others.iter().copied())
                    .chain(apcs.iter().map(|a| &a.player))
                {
                    if !target.runtime.hp.dead && GetZPos(&target.runtime) <= height {
                        let [x, y, _] = target.runtime.position();
                        let mut clock = target.runtime.damage.clock;
                        let dx = (next_time_random(
                            None,
                            &mut target.runtime.damage.random.borrow_mut(),
                            &mut clock,
                        ) % 60) as i32
                            - 30;
                        self.queue_native_contact(
                            &target.runtime,
                            30312,
                            0,
                            true,
                            CollisionBox::from_bounds([x + dx, y, 10, 30, 30, 5]),
                        );
                    }
                }
            }
            player.runtime.resources.play("HAMMER_KING_CRASH");
            self.emit_knight_quake(player, now)?;
        } else if self.info.monster_index == 50068 {
            use crate::character::active_status::ActiveStatus;
            let level = self.data.knight.as_ref().unwrap().ints[9];
            let source = self.status_source();
            let x = self.position()[0];
            for target in std::iter::once(&mut *player).chain(
                apcs.iter_mut()
                    .filter(|a| IsMyControlObject(&a.player.runtime))
                    .map(|a| &mut a.player),
            ) {
                let r = &mut target.runtime;
                if r.hp.dead || !IsMyControlObject(r) {
                    continue;
                }
                let faces = (GetXPos(r) <= x
                    && GetDirection(&r.resources) == MovementDirection::Right)
                    || (GetXPos(r) > x && GetDirection(&r.resources) == MovementDirection::Left);
                if faces {
                    let slot = ActiveStatus::Stun.parameters(
                        &r.resources.statuses.table,
                        level,
                        r.queue.object_flags,
                    );
                    sendSetActiveStatusPacket(r, &slot, source)?;
                }
                let mut slot = ActiveStatus::Lightning.parameters(
                    &r.resources.statuses.table,
                    level,
                    r.queue.object_flags,
                );
                slot.parameters = vec![
                    ActiveStatus::Lightning.powers(&r.resources.statuses.table, level)[0] as i32,
                ];
                sendSetActiveStatusPacket(r, &slot, source)?;
            }
            if party.controller {
                let def = self.data.knight.as_ref().unwrap().objects[&30311].clone();
                let points: Vec<_> = std::iter::once(&*player)
                    .chain(party.others.iter().copied())
                    .chain(apcs.iter().map(|a| &a.player))
                    .filter(|t| !t.runtime.hp.dead)
                    .map(|t| {
                        let [x, y, _] = t.runtime.position();
                        [x, y, 0]
                    })
                    .collect();
                for point in points {
                    self.native_stationary(
                        player,
                        party,
                        now,
                        self.identity(),
                        def.clone(),
                        point,
                        dnf_protocol::peer::ObjectDirection::Neutral,
                        0,
                        false,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// 锤王三次连续发动同一原槽；第五名骑士的独立计时尚未结束时不能由动画结束抢先收招。
    pub(super) fn finish_knight_attack(&mut self, controller: bool, now: i32) -> Result<bool> {
        let Some(k) = &self.knight else {
            return Ok(false);
        };
        if k.mode == Some(17) {
            return Ok(true);
        }
        let Some((_, fired)) = k.cast else {
            return Ok(false);
        };
        if !fired {
            return Ok(true);
        }
        if self.info.monster_index == 711 && k.stomps != 0 {
            if controller {
                self.switch(self.state, now)?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// 专用通知保留原 05 的状态号和参数，不覆盖本帧的普通状态包。
    fn knight_request(&mut self, code: u8, args: Vec<i32>, now: i32) -> Result<()> {
        self.receive_knight_state(code, &args, now)?;
        let [network_id, object_id] = self.identity();
        self.knight.as_mut().unwrap().pending.push(SetStatePacket {
            network_id,
            object_id,
            state: code,
            arguments: args,
        });
        Ok(())
    }

    /// 810780、80BF00、80BB40 均为不换普通动作的派生状态；17 才安装防御主体。
    pub(super) fn receive_knight_state(
        &mut self,
        code: u8,
        args: &[i32],
        now: i32,
    ) -> Result<bool> {
        let Some(p) = &self.data.knight else {
            return Ok(false);
        };
        let maximum = self.max_hp();
        let k = self.knight.as_mut().unwrap();
        let id = self.info.monster_index;
        match (id, code, args) {
            (id, 27 | 28, [slot @ 0..=2]) if native_rtti::guard_block(id) => {
                k.mode = Some(code - 27);
                k.duration = p.ints[*slot as usize]
                    - (self.hp as f32 / maximum as f32 * p.ints[3] as f32) as i32;
                k.since = now;
                if k.awake {
                    // 81080C 在唤醒完成后才允许 27、28 的台词和声音。
                    self.request_speech(24, Some(usize::from(code - 26)), true); // 810823
                    self.native.sounds.push("SUPERARMOR");
                }
            }
            (50065, 29 | 30, []) => {
                k.stage = (code - 28) as usize;
                self.native.sounds.push("CONDITION_HASTE");
            }
            (50065, 31, []) => {
                k.camouflaged = true;
                k.camouflage_at = now;
                k.next_teleport = now.wrapping_add(1000);
            }
            (50068, 35, []) if k.stage < 3 => {
                k.stage += 1;
                self.request_speech(24, Some(1), false); // 80BB61
            }
            (50064, 34, []) => {
                self.request_speech(24, Some(2), false); // 80CDF0
                self.native.sounds.push("FIRE_GUARD_LAUGH");
            }
            (_, 0, []) if k.mode == Some(17) => {
                self.end_knight_defense(now)?;
            }
            (_, 17, []) if k.awake && !matches!(id, 701 | 704) => {
                if k.mode == Some(17) {
                    return Ok(true);
                }
                // 80ACDB…80AD01 清两根轴。移动、待机在原版同属状态零。
                self.switch(State::Waiting, now)?;
                self.walking_velocity = [0.; 2];
                self.attack_motion.axes = None;
                self.control.heading = None;
                self.knight.as_mut().unwrap().mode = Some(17);
                self.set_extra(0, now, &mut vec![])?;
            }
            _ => return Ok(false),
        }
        self.update_knight_rates();
        if let Some(speed) = self.motion_speed(self.state) {
            self.pending_body_frames
                .extend(self.animation.setSpeedRate(speed, now)?);
        }
        Ok(true)
    }

    /// 8122A0 按当前物理/魔法模式决定吸收，返回的是本次最终伤害，不修改共享 ATK。
    pub(super) fn knight_absorbs(&self, attack: &AttackInfo) -> bool {
        native_rtti::guard_block(self.info.monster_index)
            && self
                .knight
                .as_ref()
                .is_some_and(|k| k.awake && k.mode == Some(GetAttackType(attack) as u8))
    }

    /// 811AD0 初始关闭原槽三；812C19 在生命低于 60% 且三连独立冷却结束时开放。
    pub(super) fn knight_attack_enabled(&self, index: usize, now: i32) -> Option<bool> {
        if self.info.monster_index == 711 && index == 3 {
            let k = self.knight.as_ref()?;
            let threshold = self.data.knight.as_ref()?.ints[5];
            return Some(
                (self.hp as f64)
                    < self.max_hp() as f64 * f64::from(threshold) * f64::from(0.01_f32)
                    && now.wrapping_sub(k.stomp_ready) >= 0,
            );
        }
        if self.info.monster_index == 50068 && index == 2 {
            return Some(
                self.hp as f64 / self.max_hp() as f64 <= self.data.knight.as_ref()?.ints[8] as f64,
            );
        }
        None
    }

    /// 8122A0 反击的是攻击者的角色归属，火骑士的第二阶段按整数槽 12 取百分比。
    pub(super) fn knight_reflect(
        &mut self,
        attack: &AttackInfo,
        damage: i32,
        target: &crate::character::runtime::CharacterRuntime,
        mut contact: CollisionBox,
        now: i32,
    ) {
        let Some(k) = &self.knight else { return };
        if !k.awake || damage < 0 {
            return;
        }
        let indices: Vec<_> = if self.knight_absorbs(attack) {
            if GetAttackType(attack) == 0 || attack.elemental_properties.is_empty() {
                vec![48011]
            } else {
                attack
                    .elemental_properties
                    .iter()
                    .filter_map(|&v| [42004, 42003, 42005, 42006].get(v as usize).copied())
                    .collect()
            }
        } else if self.info.monster_index == 50064 && k.stage == 2 {
            vec![42004]
        } else {
            return;
        };
        let value = if self.info.monster_index == 50064 {
            ((damage as f64
                * self.data.knight.as_ref().unwrap().ints[12] as f64
                * f64::from(0.01_f32)) as i32)
                .max(1)
        } else {
            damage
        };
        let keep = self.info.monster_index != 50064;
        if self.knight_absorbs(attack) {
            self.sync.delayed.push((
                crate::character::equipment_effects::Restore::new(true, false, damage, 0, 500, now),
                None,
            ));
            self.native.sounds.push("R_DEFEN_GUARD_LAUGH");
        }
        // 80E020 平移原接触框；8122A0 改成攻击者附近坐标，均保留原尺寸并只随机一次。
        let mut clock = target.damage.clock;
        let position = target.position();
        for axis in 0..3 {
            let offset =
                (next_time_random(None, &mut target.damage.random.borrow_mut(), &mut clock) % 60)
                    as i32
                    - 30;
            contact.origin[axis] = if keep {
                (position[axis] + offset) as f32
            } else {
                contact.origin[axis] + offset as f32
            };
        }
        for i in indices {
            self.queue_native_contact(target, i, value, keep, contact);
        }
        self.knight_contact(now);
    }

    /// 80E020 的接触计数发生在目标回调，包含 STUCK；爆炸仍由附加效果受体控制端创建。
    pub(super) fn knight_counter_contact(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        if self.knight.as_ref().is_none_or(|k| !k.awake) {
            return Ok(());
        }
        if let Some(definition) = self.data.knight.as_ref().and_then(|p| p.counter.clone())
            && player.fire_bomb_contact(definition, now)?
            && controller
        {
            self.knight_request(34, vec![], now)?;
        }
        Ok(())
    }

    /// 6BE920 的目标和六分量是即时对象数据，不把受击者再当作攻击资料来源。
    fn queue_native_contact(
        &mut self,
        target: &crate::character::runtime::CharacterRuntime,
        index: u16,
        parameter: i32,
        keep: bool,
        contact: CollisionBox,
    ) {
        let Some(id) = target.network_identity else {
            return;
        };
        let [x, y, z] = target.position();
        let owner = Some(self.identity());
        self.knight
            .as_mut()
            .unwrap()
            .contacts
            .push(dnf_protocol::peer::StatusObjectPacket {
                keep_damage_reaction: keep,
                index,
                parameter,
                owner,
                identity: [0; 2],
                target: id,
                position: [x as i16, y as i16, z as i16],
                contact: [
                    contact.origin[0],
                    contact.origin[1],
                    contact.origin[2],
                    contact.size[0],
                    contact.size[1],
                    contact.size[2],
                ]
                .map(|v| crate::numeric::truncate_i32(f64::from(v)) as i16),
            });
    }

    /// 80BFA0 收到全部命中通知后显形；不足一秒的保护时间仍由同一时钟保留。
    pub(super) fn knight_contact(&mut self, now: i32) {
        if self.info.monster_index == 50065
            && let Some(k) = &mut self.knight
        {
            k.contacted = true;
            if now.wrapping_sub(k.camouflage_at) > 1000 {
                k.camouflaged = false;
                k.next = now.wrapping_add(self.data.knight.as_ref().unwrap().ints[0]);
            }
        }
    }

    /// 813830 的部件在本体动作之后取同一个朝向、比例和动画时钟。
    pub(super) fn knight_scale(&self) -> f32 {
        self.knight.as_ref().map_or(1., |k| k.scale)
    }

    /// 810CC0 的伪装沿用公共选敌排除；对象仍保留，可被已发出的范围攻击接触。
    pub(super) fn camouflaged(&self) -> bool {
        self.act_effects.hidden.is_some() || self.knight.as_ref().is_some_and(|k| k.camouflaged)
    }

    /// 810CC0 的伪装透明度取公共状态时钟，不注销对象或阻断场地异常。
    pub(super) fn camouflage_alpha(&self) -> u8 {
        if let Some((start, _)) = self.act_effects.hidden {
            return crate::character::equipment_effects::buff::camouflage_alpha(start, self.last.unwrap_or(start), !self.hostile);
        }
        if self.knight.as_ref().is_some_and(|k| k.camouflaged) {
            let k = self.knight.as_ref().unwrap();
            crate::character::equipment_effects::buff::camouflage_alpha(
                k.camouflage_at,
                self.last.unwrap_or(self.created),
                false,
            )
        } else {
            255
        }
    }

    /// 811CE0 的七个双字按原顺序交付 CNTrackingIceWave；0x15 保留完整 28 字节附加数据。
    fn knight_ice(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let p = self.data.knight.as_ref().unwrap();
        let targets: Vec<_> = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .filter(|p| !p.runtime.hp.dead)
            .filter_map(|p| p.runtime.network_identity)
            .collect();
        if targets.is_empty() {
            return Ok(());
        }
        let target = targets[player.runtime.damage.random_value() as usize % targets.len()];
        let d = &p.ints;
        let words = [
            i32::from(target[0]),
            i32::from(target[1]),
            d[0],
            d[4],
            d[1],
            d[2],
            d[3],
        ];
        let def = p.objects[&30310].clone();
        let point = self.position();
        let id = self
            .objects
            .create_at_level(def, point.map(|v| v as f32), self.right, now, 0)?;
        self.objects.start_ice_wave(id, words, now)?;
        let identity = [
            passive_network(party.seat),
            summon::allocate(player, &Default::default())?,
        ];
        let stats = self.attack_values();
        let o = self.objects.instances.last_mut().unwrap();
        o.peer_id = Some(identity);
        o.inherit_monster(&stats);
        player.objects.summon_ids.insert(identity[1]);
        self.objects.published.insert(identity);
        party.summons.shots.insert(identity);
        if !party.others.is_empty() {
            let mut data = [0; 28];
            for (dst, v) in data.chunks_exact_mut(4).zip(words) {
                dst.copy_from_slice(&v.to_le_bytes());
            }
            party.summons.created.push(
                StationaryObjectPacket {
                    owner: Some(self.identity()),
                    identity,
                    index: 30310,
                    parameter: 0,
                    position: point.map(|v| v as i16),
                    direction: self.right.into(),
                    data,
                }
                .message(),
            );
        }
        self.knight.as_mut().unwrap().next = now.wrapping_add(d[0]);
        self.knight.as_mut().unwrap().ice_target = Some(target);
        self.knight_message(0x0f, target.map(i32::from).to_vec());
        if player.runtime.network_identity == Some(target) {
            player.runtime.resources.play("R_ICE_GUARD");
        }
        Ok(())
    }

    /// 所有骑士先执行共享血量阶段，再由控制端请求派生状态；接收端只推进动画与显示。
    pub(super) fn advance_knight(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        dt: i32,
        now: i32,
    ) -> Result<()> {
        if self.knight.as_ref().is_none_or(|k| !k.awake) || self.hp <= 0 {
            return Ok(());
        }
        // 812D9D…812DCA 在控制权分支外执行，首个召唤时钟到点即触发，已达召唤上限仍发言。
        if self.info.monster_index == 711 && self.knight.as_ref().is_some_and(|k| !k.called && now.wrapping_sub(k.next) >= 0) {
            self.knight.as_mut().unwrap().called = true;
            self.request_speech(24, Some(0), false); // 812DAF
            self.native.sounds.push("R_HAMMER_KING");
        }
        self.knight_phase(player, party.controller, now)?;
        self.advance_knight_visual(player, now)?;
        // 522D60 先积分上一帧的轴。接收端只推进 04 已安装的轴，防御后退由下方独立处理。
        if (self.legion_sliding() || matches!(self.state, State::Attack(_))) && !self.knight_defending() {
            self.fly(map, dt)?;
        }
        if self.knight.as_ref().unwrap().mode == Some(17) {
            if IsEnd(&self.animation)
                && party.controller
                && !native_rtti::expeller(self.info.monster_index)
            {
                self.end_knight_defense(now)?;
                self.state_changed = true;
            } else {
                self.fly(map, dt)?;
            }
            return Ok(());
        }
        if self.info.monster_index == 50064 {
            let stage = self.guard_height.as_ref().map_or(0, |g| g.stage as usize);
            let k = self.knight.as_mut().unwrap();
            k.stage = stage;
            let target = 1.
                + stage.saturating_sub(1) as f32
                    * self.data.knight.as_ref().unwrap().ints[7] as f32
                    * 0.01;
            let previous_scale = k.scale;
            k.scale = if k.scale < target {
                (k.scale + 0.02).min(target)
            } else {
                (k.scale - 0.02).max(target)
            };
            if previous_scale != k.scale {
                self.refresh_instance_clip();
            }
            self.update_knight_rates();
            if let Some(speed) = self.motion_speed(self.state) {
                self.pending_body_frames
                    .extend(self.animation.setSpeedRate(speed, now)?);
            }
        }
        if !party.controller {
            return Ok(());
        }
        if self.info.monster_index == 711 {
            let p = &self.data.knight.as_ref().unwrap().ints;
            let k = self.knight.as_mut().unwrap();
            if now.wrapping_sub(k.damage_window) > p[11] {
                let retaliate = k.damage_total > p[12];
                k.damage_total = 0;
                k.damage_window = now;
                if retaliate && let Some(slot) = self.data.attack_slot(4) {
                    self.switch(State::Attack(slot), now)?;
                }
            }
        }
        let can_defend = self.soldier_can_defend()
            && matches!(self.state, State::Waiting | State::Moving)
            && self.native_ai_mode.mode != 22
            && self
                .knight
                .as_ref()
                .is_some_and(|k| !k.camouflaged && now.wrapping_sub(k.next_defense) >= 0);
        if can_defend {
            let k = self.knight.as_mut().unwrap();
            k.next_defense = now.wrapping_add(100);
            let chance = if native_rtti::guard_block(self.info.monster_index) {
                self.data.knight.as_ref().unwrap().ints[6]
            } else {
                3
            };
            // 80D3F0 先判断当前目标的攻击状态，再核对相反朝向及严格小于 150 的平面距离。
            if let Some((position, state, character, right)) = self.guard_target_facing(player, party, apcs)
                && self.right != right
                && (matches!(state, 7 | 8) || character && state == 12)
                && crate::global::motion::GetDistanceObject(self.position(), position, false) < 150
                && player.runtime.damage.random_value() % 100 < chance as u32
            {
                // 80AC10 进入模式 22 后请求 17。由公共 05 发布当前动作，换主补发也保留 17。
                if native_rtti::expeller(self.info.monster_index) {
                    self.change_native_ai_mode(22, now)?;
                }
                self.receive_knight_state(17, &[], now)?;
                self.state_changed = true;
                return Ok(());
            }
        }
        let id = self.info.monster_index;
        let k = self.knight.as_ref().unwrap();
        match id {
            711 if now.wrapping_sub(k.next) >= 0 => {
                let p = &self.data.knight.as_ref().unwrap().ints;
                let count = party
                    .before
                    .iter()
                    .chain(party.after)
                    .filter(|m| m.info.monster_index == 705 && m.hp > 0)
                    .count();
                let interval = p[1];
                let (index, level) = self.knight_child().context("missing hammer summon")?;
                let limit = p[3] as usize;
                self.knight.as_mut().unwrap().next = now.wrapping_add(interval);
                if count < limit {
                    self.queue_native_summon(
                        index,
                        level,
                        true,
                        [map.columns() as i32 * 8, map.rows() as i32 * 6, 0],
                    )?;
                }
            }
            id if native_rtti::guard_block(id) && (!k.started || now.wrapping_sub(k.since) > k.duration) => {
                let code = if k.mode == Some(0) { 28 } else { 27 };
                let slot = (player.runtime.damage.random_value() % 3) as i32;
                self.knight.as_mut().unwrap().started = true;
                self.knight_request(code, vec![slot], now)?;
            }
            50065 => {
                let p = &self.data.knight.as_ref().unwrap().ints;
                let ratio = self.hp as f32 / self.max_hp() as f32;
                if k.stage < 2 && ratio < p[k.stage + 3] as f32 * 0.01 {
                    self.knight_request(if k.stage == 0 { 29 } else { 30 }, vec![], now)?;
                }
                let k = self.knight.as_mut().unwrap();
                if !k.camouflaged && now.wrapping_sub(k.next) >= 0 {
                    self.knight_request(31, vec![], now)?;
                }
                let k = self.knight.as_mut().unwrap();
                if k.camouflaged && now.wrapping_sub(k.next_teleport) > 0 {
                    k.next_teleport = now.wrapping_add(1000);
                    for _ in 0..100 {
                        let x = (player.runtime.damage.random_value() % (map.columns() as u32 * 16))
                            as i32;
                        let y = (player.runtime.damage.random_value() % (map.rows() as u32 * 12))
                            as i32;
                        let mut f = self.footprint();
                        f.position = [x, y, 0];
                        if map.can_place_instance(&f, self.data.floating_height, &[], &self.passage)
                        {
                            self.set_attack_position([x, y, 0]);
                            self.knight_message(0x11, vec![x, y]);
                            break;
                        }
                    }
                }
            }
            50067 if now.wrapping_sub(k.next) >= 0 => {
                self.knight_ice(player, party, now)?;
            }
            50068
                if self.is_map_monster()
                    && k.stage < 3
                    && (self.hp as f32)
                        < self.max_hp() as f32
                            * self.data.knight.as_ref().unwrap().ints[k.stage] as f32
                            * 0.01 =>
            {
                let count = self.data.knight.as_ref().unwrap().ints[k.stage + 3];
                let (index,level) = self.knight_child().context("missing light summon")?;
                let width = map.columns() as i32 * 16;
                let y = map.rows() as i32 * 12 / 2;
                for n in 1..=count {
                    self.queue_native_summon(index, level, true, [width / (count + 1) * n, y, 0])?;
                }
                self.knight_request(35, vec![], now)?;
            }
            _ => {}
        }
        Ok(())
    }

}

impl Battle {
    /// 810BC8 以方向四、参数零创建 30311。派生状态与来源控制权核对后复用原 OBJ 工厂。
    pub fn receive_knight_thunder(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.roster.local
            || p.index != 30311
            || p.parameter != 0
            || p.direction != dnf_protocol::peer::ObjectDirection::Neutral
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.info.monster_index == 50068
                && m.hp > 0
                && m.knight.as_ref().is_some_and(|k| k.awake)
        }) else {
            return Ok(false);
        };
        if !matches!(m.state,State::Attack(i) if m.data.skills[i].index==2) {
            return Ok(false);
        }
        let def = m.data.knight.as_ref().unwrap().objects[&30311].clone();
        m.objects.create_stationary(
            def,
            p.position.map(i32::from),
            false,
            0,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        let stats = m.attack_values();
        m.objects
            .instances
            .last_mut()
            .unwrap()
            .inherit_monster(&stats);
        m.objects.remote = true;
        self.summons.shots.insert(p.identity);
        Ok(true)
    }
    /// 943215、501AA0 先验证对象和控制者，80A720/80DEA0 再读取各自参数并提交消费者。
    pub fn receive_monster_message(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::MonsterMessagePacket,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<bool> {
        self.receive_monster_message_with_party(sender, p, map, player, &[], now)
    }

    /// 506B24 的包头是受体控制者，发起通知的席位可以不同。角色位置取当前房间的实际实例。
    pub fn receive_monster_message_with_party(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::MonsterMessagePacket,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<bool> {
        if p.command == 0x0e && let Some(accepted) = self.receive_zombie_eye(sender, p, now)? {
            return Ok(accepted);
        }
        if matches!(p.command,0x0e|0x0f) && let Some(accepted)=self.receive_hunter_spit(sender,p) {
            return Ok(accepted);
        }
        if p.command == 0x0b || (p.command == 0x0e && p.arguments.len() == 2) {
            if sender == self.roster.local || !self.roster.members.contains(&Some(sender)) {
                return Ok(false);
            }
            return self.accept_alert(p, player, others, now);
        }
        if p.controller != sender
            || sender == self.roster.local
            || !self.roster.members.contains(&Some(sender))
        {
            return Ok(false);
        }
        if p.command == 0x0d {
            return self.accept_kinol(p, player, others, now);
        }
        if p.command==0x14 || matches!(p.command,0x0f|0x12) && p.arguments.is_empty(){
            return self.dragon_message(p,player,others,now);
        }
        if p.command==2 {return self.receive_golem_buff(p,now);}
        if p.command == 0x10 {
            return self.receive_hunter_jump(sender,p,now);
        }
        if p.command == 0x0e && p.arguments.is_empty() {
            return Ok(self.receive_soldier_call(sender, p.object, now));
        }
        if p.command == 0x0e && p.arguments.len() == 1 {
            // 836380 以两个 BYTE 读取和 8082C7 的分身编号等长的正文。
            if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == p.object
                && m.master() == Some(sender) && m.hp > 0 && !m.acknowledged && m.zepplin_firing())
            {
                return m.receive_zepplin_drift(p.arguments[0]);
            }
            return self.receive_lord_copy(p, now);
        }
        if p.command==0x0e {return self.apply_ador_message(sender,p,player,now);}
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.object
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.hp > 0
                && m.knight.as_ref().is_some_and(|k| k.awake)
        }) else {
            return Ok(false);
        };
        match (m.info.monster_index, p.command, p.arguments.as_slice()) {
            (50065, 0x11, [x, y]) => {
                if !m.knight.as_ref().unwrap().camouflaged {
                    return Ok(false);
                }
                let mut foot = m.footprint();
                foot.position = [*x, *y, 0];
                if !map.can_place_instance(&foot, m.data.floating_height, &[], &m.passage) {
                    return Ok(false);
                }
                m.set_attack_position([*x, *y, 0]);
            }
            (50067, 0x0f, [network, object]) => {
                let Ok(id) = u16::try_from(*object) else {
                    return Ok(false);
                };
                if *network != 0x111 || !self.roster.members.contains(&Some(id)) {
                    return Ok(false);
                }
                let target = [0x111, id];
                m.knight.as_mut().unwrap().ice_target = Some(target);
                if player.runtime.network_identity == Some(target) {
                    player.runtime.resources.play("R_ICE_GUARD");
                }
            }
            (_, 0x13, []) => {
                if !m.data.knight.as_ref().unwrap().armor_break {
                    return Ok(false);
                }
                // 809EA6 只写 +300C，卸装、图像偏移和粒子仍由 809F21 的生命阶段推进。
                m.knight.as_mut().unwrap().legs_broken = true;
            }
            _ => return Ok(false),
        }
        let _ = now;
        Ok(true)
    }
    /// 578430 每五百毫秒刷新范围；5E7270 子效果首次半周期，离开范围和来源消失共用回收。
    pub(super) fn advance_monster_auras(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        use crate::character::{
            equipment_effects::object_in_range, flame_aura::CNFlameDamageFromFlameAura,
        };
        let actors: Vec<_> = std::iter::once(&*player)
            .chain(others.iter().copied())
            .filter(|p| !p.runtime.hp.dead)
            .filter_map(|p| {
                p.runtime.network_identity.map(|id| {
                    (
                        id,
                        p.runtime.position(),
                        p.runtime.height,
                        p.runtime.combat_team(),
                        0x111,
                    )
                })
            })
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| !a.acknowledged && !a.player.runtime.hp.dead)
                    .map(|a| {
                        (
                            a.identity(),
                            a.player.runtime.position(),
                            a.player.runtime.height,
                            a.team,
                            0x111,
                        )
                    }),
            )
            .chain(
                self.monsters
                    .iter()
                    .filter(|m| m.hp > 0 && !m.acknowledged)
                    .map(|m| {
                        (
                            m.identity(),
                            m.position(),
                            m.hit_height(),
                            m.team(),
                            MONSTER,
                        )
                    }),
            )
            .collect();
        self.advance_timed_fire(player, &actors, now)?;
        let mut ice_hits = Vec::new();
        let mut curse_hits = Vec::new();
        let mut curse_allies = Vec::new();
        let local = self.local_actor();
        for m in &mut self.monsters {
            m.act_effects.advance(now)?;
            if m.act_effects.ice.is_none() && m.act_effects.curse.is_none() && m.act_effects.flame.is_none() && m.data.knight.as_ref().and_then(|p| p.flame.as_ref()).is_none() { continue; }
            let identity = m.identity();
            let position = m.position();
            let team = m.team();
            let controller = m.master() == Some(local);
            let confused = m.confused();
            let enemy = |id, other, flags| {
                crate::combat::relation::EnemyRelationContext::dungeon(
                    team.into(),
                    other,
                    confused,
                    identity == id,
                    flags,
                )
            };
            if m.hp <= 0 || m.acknowledged {
                m.act_effects.ice = None;
                if let Some(aura) = m.act_effects.curse.take() && controller {
                    aura.release(&mut curse_allies);
                }
            }
            if let Some(aura) = &mut m.act_effects.curse {
                // 5E9E0B 非控制端停留在检查阶段，不能用本地帧号提前关闭收包窗口。
                let controls = |id| id == [0x111, local] || self.apcs.iter().any(|a|
                    a.identity() == id && a.master == Some(local) && !a.acknowledged);
                aura.advance(&actors, identity, position, team, controller, controls, player, now,
                    &mut curse_allies, &mut curse_hits)?;
            }
            let source = m.status_source();
            if let Some(aura) = &mut m.act_effects.ice {
                aura.advance(&actors, position, identity, enemy, player, now, &mut ice_hits, source)?;
            }
            if m.hp <= 0 || m.acknowledged {
                m.act_effects.flame = None;
                continue;
            }
            if let Some(definition) = m.data.knight.as_ref().and_then(|p| p.flame.clone()) {
                if !m.knight.as_ref().is_some_and(|k| k.awake && k.stage != 0) {
                    m.act_effects.flame = None;
                    continue;
                }
                m.act_effects.flame.get_or_insert_with(|| act_effects::Flame::new(definition, now));
            }
            let Some(k) = m.act_effects.flame.as_mut() else { continue; };
            let definition = &k.definition;
            // 83C8CC 传入 1，5E732B 每帧把来源位置交给同一个粒子发射器。
            if m.sorceress.is_some() {
                let emitter = k.emitter.get_or_insert_with(|| player.particles.emitter(now));
                player.particles.emit_following(&definition.graphic, emitter, position, now, None)?;
            }
            if now.wrapping_sub(k.aura_scan) >= 0 {
                k.aura_scan = now.wrapping_add(500);
                k.aura.retain(|id, _| {
                    actors.iter().any(|(other, pos, _, t, flags)| {
                        id == other
                            && enemy(*other, (*t).into(), *flags)
                            && object_in_range(position, *pos, definition.radius)
                    })
                });
                for (id, pos, _, t, flags) in &actors {
                    if enemy(*id, (*t).into(), *flags)
                        && object_in_range(position, *pos, definition.radius)
                    {
                        k.aura.entry(*id).or_insert_with(|| {
                            CNFlameDamageFromFlameAura::new(definition, &mut player.particles, now)
                        });
                    }
                }
            }
            for (id, contact) in &mut k.aura {
                let Some((_, pos, height, _, _)) = actors.iter().find(|a| a.0 == *id) else {
                    continue;
                };
                if contact.advance(definition, *pos, &mut player.particles, now)? && controller {
                    player.runtime.resources.play("SIZZLE_HIT");
                    m.act_effects.contacts.push(dnf_protocol::peer::StatusObjectPacket {
                        owner: Some(identity),
                        identity: [0; 2],
                        target: *id,
                        index: 42004,
                        parameter: definition.damage,
                        keep_damage_reaction: false,
                        position: [0; 3],
                        contact: [
                            pos[0] as i16,
                            pos[1] as i16,
                            (pos[2] + height / 2) as i16,
                            0,
                            0,
                            0,
                        ],
                    });
                }
            }
        }
        self.apply_curse_allies(curse_allies, now)?;
        for p in curse_hits {
            self.apply_curse_contact(player, p);
        }
        for (p, source) in ice_hits {
            self.apply_ice_contact(player, p, source, now)?;
        }
        Ok(())
    }
    /// 944CEC 将原七个双字交给 6BF820。校验来源、控制席、生命周期及完整整数槽。
    pub fn receive_knight_ice(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<28>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if p.index != 30310
            || p.parameter != 0
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || !p.direction.horizontal()
        {
            return Ok(false);
        }
        let words: [i32; 7] = std::array::from_fn(|i| {
            i32::from_le_bytes(p.data[i * 4..i * 4 + 4].try_into().unwrap())
        });
        if words[0] != 0x111
            || !u16::try_from(words[1]).is_ok_and(|id| self.roster.members.contains(&Some(id)))
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.info.monster_index == 50067
                && m.hp > 0
        }) else {
            return Ok(false);
        };
        let d = &m.data.knight.as_ref().unwrap().ints;
        if words[2..] != [d[0], d[4], d[1], d[2], d[3]]
            || now.wrapping_sub(m.knight.as_ref().unwrap().next) < 0
        {
            return Ok(false);
        }
        let def = m.data.knight.as_ref().unwrap().objects[&30310].clone();
        let id = m.objects.create_stationary(
            def,
            p.position.map(i32::from),
            p.direction.initial_right(),
            0,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        m.objects.start_ice_wave(id, words, now)?;
        m.objects.remote = true;
        let stats = m.attack_values();
        let o = m.objects.instances.last_mut().unwrap();
        o.inherit_monster(&stats);
        m.knight.as_mut().unwrap().next = now.wrapping_add(d[0]);
        self.summons.shots.insert(p.identity);
        Ok(true)
    }
    /// 渲染端和网络端取同一来源属性快照。队列只消费一次，已经收招也不丢失同帧反击。
    pub fn take_native_contacts(
        &mut self,
    ) -> Vec<(
        dnf_protocol::peer::StatusObjectPacket,
        AttackerDamageProperties,
    )> {
        let mut out = self.take_timed_fire();
        for m in &mut self.monsters {
            let stats = m.attack_values();
            out.extend(m.act_effects.contacts.drain(..).map(|p| (p, stats.clone())));
            if let Some(k) = &mut m.knight {
                out.extend(k.contacts.drain(..).map(|p| (p, stats.clone())));
            }
        }
        out
    }

    /// 原即时对象沿所属骑士找控制席；不接受角色把任意模板或任意来源写成反伤。
    pub fn native_contact_source(
        &self,
        sender: u16,
        p: &dnf_protocol::peer::StatusObjectPacket,
    ) -> Option<AttackerDamageProperties> {
        // 15h 与随后的 13h 必须一致。石化来源恰好是骑士时也不能将原到期伤害当成反伤。
        if crate::character::active_status::StatusAttack::stone_expiration(p) {
            return None;
        }
        if self.timed_fire_contact(p) {
            return self.controls_aura_target(sender,p.target).then(||self.fire_timers[&p.target].stats.clone());
        }
        if let Some(m) = self.monsters.iter().find(|m| Some(m.identity()) == p.owner && !m.acknowledged)
            && (m.act_effects.ice.as_ref().is_some_and(|a| a.accepts(p))
                || m.act_effects.curse.as_ref().is_some_and(|a| a.accepts(p))) {
            return self.controls_aura_target(sender, p.target).then(|| m.attack_values());
        }
        let m = self.monsters.iter().find(|m| {
            Some(m.identity()) == p.owner && m.master() == Some(sender) && !m.acknowledged
        })?;
        if let Some(flame) = &m.act_effects.flame
            && m.sorceress.is_some() && m.hp > 0 && p.index == 42004
            && !p.keep_damage_reaction && p.parameter == flame.definition.damage {
            return Some(m.attack_values());
        }
        let k = m.knight.as_ref()?;
        let valid = match m.info.monster_index {
            711 => p.index == 30312 && p.parameter == 0,
            id if native_rtti::guard_block(id) => matches!(p.index, 42003..=42006 | 48011) && k.mode.is_some(),
            50064 => p.index == 42004,
            _ => false,
        };
        (valid
            && k.awake
            && p.parameter >= 0
            && p.keep_damage_reaction == (m.info.monster_index != 50064))
            .then(|| m.attack_values())
    }
}
