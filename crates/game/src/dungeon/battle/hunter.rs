//! CNHunter 的选敌、声波、吐毒与 CNRollingHunter 的投射物反击。保留原 MOB 空槽。
use super::*;
use crate::{
    character::movement::jumping_parameters, particle::Emitter, particle_scene::GraphicSource,
};
use dnf_protocol::peer::{MonsterMessagePacket, ObjectDirection};

pub(super) struct Definition {
    speed: f32,
    sonic: Option<[Arc<GraphicSource>; 2]>,
    counter: Option<[i32; 2]>,
}

impl Definition {
    /// 81C539、81C8FF 读取首项。81E0DB 与 81E10F 另取反击概率和冷却。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Arc<Self>>> {
        if !get_up::hunter(id) {
            return Ok(None);
        }
        let ints = mob.field("[int data]")?;
        let sonic = if get_up::can_jump(id) {
            None
        } else {
            Some([
                GraphicSource::load(pvf, "monster/hunter/particle/sonic1.ptl")?,
                GraphicSource::load(pvf, "monster/hunter/particle/sonic2.ptl")?,
            ])
        };
        Ok(Some(Arc::new(Self {
            speed: ints.integer(0)? as f32 * 0.01,
            sonic,
            counter: if id == 50095 {
                Some([ints.integer(1)?, ints.integer(2)?])
            } else {
                None
            },
        })))
    }
}

#[derive(Default)]
pub(super) struct Instance {
    found: bool,
    breathing: bool,
    hard_breath: bool,
    sonic_at: i32,
    sonic: Option<Box<[Emitter; 2]>>,
    seed: Option<u32>,
    spit_frame: Option<usize>,
    last_roll: i32,
    rolling: bool,
}

impl Instance {
    /// 81E0F5 在对象初始化时启动反击时钟。
    pub(super) fn new(now: i32) -> Self {
        Self {
            last_roll: now,
            ..Default::default()
        }
    }
}

impl Monster {
    /// +6E0、+6E4 的第一列决定移动倍率，第二列的好战性和攻击概率由公共回调处理。
    pub(super) fn hunter_condition(&mut self, old: [i32; 2], new: [i32; 2]) {
        if old[0] != 0 && new[0] != 0 {
            return;
        }
        let speed = self.data.hunter.as_ref().unwrap().speed;
        let value = self.native_multipliers.get(&11).copied().unwrap_or(1.);
        self.set_native_attribute_multiplier(
            11,
            if new[0] == 0 {
                value + speed
            } else {
                value - speed
            },
        );
        if new[0] == 0 {
            let row = usize::from(!get_up::hunter_master(self.info.monster_index));
            self.request_speech(24, Some(row), false);
        }
    }

    /// 81BC00 在 50B180 之后保留模式 16。状态六每次重新思考时，以百像素为各轴的停止界限。
    pub(super) fn hunter_mode(&mut self, target: Option<[i32; 3]>, now: i32) -> Result<()> {
        self.advance_native_ai_mode_base(target.is_some(), now)?;
        if self.native_ai_mode.mode == 16 {
            return Ok(());
        }
        let Some(target) = target else {
            return self.change_native_ai_mode(13, now);
        };
        self.change_native_ai_mode(5, now)?;
        if matches!(self.state, State::Jump(_)) {
            let [x, y, _] = self.position();
            let dirs = [
                if (x - target[0]).abs() <= 100 {
                    MovementDirection::Stopped
                } else {
                    facing(x < target[0])
                },
                if (y - target[1]).abs() <= 100 {
                    MovementDirection::Stopped
                } else if y < target[1] {
                    MovementDirection::Down
                } else {
                    MovementDirection::Up
                },
            ];
            let diagonal = !dirs.contains(&MovementDirection::Stopped);
            let rate = self.movement_rate();
            if let Some(axes) = &mut self.attack_motion.axes {
                for (i, movement) in jumping_parameters(false, [1., 1.])?.into_iter().enumerate() {
                    axes[i].velocity = movement.resolve(dirs[i], diagonal, rate).velocity;
                }
            }
        }
        Ok(())
    }

    /// 81D610 对所有普通攻击安装音效。退招时清空本次声波发射器和吐毒帧标记。
    pub(super) fn enter_hunter(&mut self, previous: State, now: i32) {
        let h = self.hunter.as_mut().unwrap();
        h.seed = None;
        h.spit_frame = None;
        h.sonic = None;
        if h.breathing || h.rolling {
            self.native.sound_groups.push((16, None));
            h.breathing = false;
            h.rolling = false;
        }
        if self.state == State::Down && previous != State::Down {
            self.native.sounds.push("HUNTER_DIE");
        }
        let State::Attack(i) = self.state else { return };
        let rolling = self.info.monster_index == 50095;
        self.native
            .sounds
            .push(if rolling { "AUPPER_HIT" } else { "HUNTER_ATK" });
        match self.data.skills[i].index {
            2 if native_rtti::alex(self.info.monster_index) => {
                self.request_speech(24, Some(0), false)
            }
            4 => {
                self.native.sounds.push("HUNTER_SCREAM");
                h.sonic_at = now;
                self.request_speech(24, Some(0), false);
            }
            5 if rolling => {
                self.native
                    .sound_groups
                    .push((16, Some("ROLLING_HUNTER_LOOP")));
                h.last_roll = now;
                h.rolling = true;
            }
            _ => {}
        }
    }

    /// 81D717、81D761 以原攻击槽发 1Dh。05 必须先建立同一次攻击。
    pub(super) fn hunter_command(&self) -> Option<u16> {
        let State::Attack(i) = self.state else {
            return None;
        };
        if self.hunter.is_none() || self.data.jump_motion.is_none() {
            return None;
        }
        match self.data.skills[i].index {
            2 => Some(0xe),
            3 => Some(0xf),
            _ => None,
        }
    }

    /// 81BE60 重置发射标志。种子只由控制者产生，81C0B0 的固定单发不取随机数。
    fn begin_spit(&mut self, seed: u32) {
        self.hunter.as_mut().unwrap().seed = Some(seed);
        self.native.sounds.push("HUNTER_READY");
    }

    /// 81CEB0 按实际 +F8 判等，81C120 的三连发须先见到前一枚的下一帧。
    fn hunter_spit(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        cmd: u16,
        now: i32,
    ) -> Result<()> {
        if party.controller && self.hunter.as_ref().unwrap().seed.is_none() {
            let seed = player.runtime.damage.random_value();
            self.begin_spit(seed);
            if !party.others.is_empty() {
                party.summons.created.push(
                    MonsterMessagePacket::hunter_spit(
                        self.identity(),
                        self.master().context("missing hunter controller")?,
                        cmd,
                        seed,
                    )?
                    .message()?,
                );
            }
        }
        let h = self.hunter.as_mut().unwrap();
        if h.seed.is_none() || self.control.target.is_none() {
            return Ok(());
        }
        let Some(frame) = self.animation.frame else {
            return Ok(());
        };
        let first = if cmd == 0xe { 6 } else { 8 };
        if cmd == 0xf
            && let Some((_, goal)) = self.live_target(player, party, apcs)
        {
            self.right = self.position()[0] < goal[0];
        }
        let h = self.hunter.as_mut().unwrap();
        let ready = match h.spit_frame {
            None => frame == first,
            Some(prev) if cmd == 0xf && prev < 12 && frame == prev + 1 => true,
            _ => false,
        };
        if !ready {
            return Ok(());
        }
        h.spit_frame = Some(frame);
        if frame % 2 == 0 {
            if frame == first {
                self.native_layer(0, 1000, [0, 0], now)?;
            }
            self.native.sounds.push("HUNTER_SPIT");
        }
        Ok(())
    }

    /// 81CF06、81CF0D 没有有效目标、错过判等帧或尚未接到起手时不能投掷。
    pub(super) fn hunter_shot_ready(&self, frame: usize) -> bool {
        self.control.target.is_some()
            && self
                .hunter
                .as_ref()
                .is_some_and(|h| h.spit_frame == Some(frame))
    }

    /// 81C620 覆写攻击表第二行。81D00F 每三十毫秒至多调用一次两个 PTL，旧粒子由场景回收。
    pub(super) fn advance_hunter(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let [x, y, z] = self.position();
        let jumping = self.data.jump_motion.is_some();
        let low = self.low_health_condition();
        let h = self.hunter.as_mut().unwrap();
        if jumping && low {
            h.hard_breath = true;
        }
        if !h.found && self.control.target.is_some() {
            self.native.sounds.push("HUNTER_FIND");
            h.found = true;
        }
        if self.state == State::Moving && self.walking_velocity != [0.; 2] && !h.breathing {
            self.native.sound_groups.push((
                16,
                Some(if h.hard_breath {
                    "HUNT_HARD_BREATH_LOOP"
                } else {
                    "HUNT_BREATH_LOOP"
                }),
            ));
            h.breathing = true;
        }
        if let Some(cmd) = self.hunter_command() {
            return self.hunter_spit(player, party, apcs, cmd, now);
        }
        if jumping
            && !matches!(self.state, State::Jump(_))
            && let Some(slot) = self.data.attack_slot(1)
        {
            let enabled = self
                .live_target(player, party, apcs)
                .is_some_and(|(_, p)| (x - p[0]).abs() < 150);
            self.attack_timers[slot].set_enabled(enabled);
        }
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4) {
            return Ok(());
        }
        let Some(sources) = self.data.hunter.as_ref().unwrap().sonic.as_ref() else {
            return Ok(());
        };
        let h = self.hunter.as_mut().unwrap();
        let clocks = h.sonic.get_or_insert_with(|| {
            Box::new(std::array::from_fn(|_| {
                player.particles.emitter(h.sonic_at)
            }))
        });
        if now.wrapping_sub(h.sonic_at) >= 30 {
            let origin = [x + if self.right { 65 } else { -65 }, y, z + 60];
            for (clock, source) in clocks.iter_mut().zip(sources) {
                if clock.complete() {
                    clock.restart(now);
                }
                player
                    .particles
                    .emit_following(source, clock, origin, now, None)?;
            }
            h.sonic_at = now;
        }
        Ok(())
    }

    /// 81D520 的 +1C0 由两条命中公共入口检查，STUCK 也会经过；先抽概率再查严格大于冷却。
    pub(super) fn rolling_counter(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let Some([chance, delay]) = self.data.hunter.as_ref().and_then(|d| d.counter) else {
            return Ok(());
        };
        if controller
            && self.hp > 0
            && ((player.runtime.damage.random_value() % 100) as i32) < chance
            && now.wrapping_sub(self.hunter.as_ref().unwrap().last_roll) > delay
        {
            self.start_native_slot(5, now)?;
        }
        Ok(())
    }

    /// 81D16D 的原槽五只归 CNRollingHunter。
    pub(super) fn rolling_hunter(&self) -> bool {
        self.info.monster_index == 50095
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==5)
    }

    /// 81C9D3 先抽缺省偏移，+2430 只决定方向，再取登记表首个 111h 的坐标加减 400。
    pub(super) fn rolling_hunter_goal(
        &self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> [i32; 3] {
        let [x, y, _] = self.position();
        let fallback = [
            x + 60,
            y + 60 + (player.runtime.damage.random_value() % 60) as i32,
            0,
        ];
        let [tx, _, _] = self
            .live_target(player, party, apcs)
            .map_or(fallback, |(_, p)| p);
        let first = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .chain(apcs.iter().filter(|a| !a.acknowledged).map(|a| &a.player))
            .min_by_key(|p| {
                p.runtime
                    .network_identity
                    .and_then(|id| {
                        self.target_order
                            .get(&crate::action::Key::Character(id))
                            .copied()
                    })
                    .unwrap_or(usize::MAX)
            })
            .unwrap();
        let [fx, fy, _] = first.runtime.position();
        // 4C8C80 对两轴的有符号参数再乘方向，Y 的两次换向相消。
        [fx + if tx >= x { 400 } else { -400 }, fy, 0]
    }

    /// 81CB9E 用起跳时的速度和重力预测落点。81CCBA 的落地只震屏一次，受击中断不补发。
    pub(super) fn rolling_hunter_frame(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        launching: bool,
    ) -> Result<()> {
        if launching && let Some(axes) = self.attack_motion.axes {
            let seconds = f64::from(crate::numeric::truncate_i32(
                f64::from(axes[2].velocity) * -1000. / f64::from(axes[2].acceleration) * 2.,
            )) * f64::from(0.001_f32);
            let foot = self.footprint();
            let predicted = std::array::from_fn(|i| {
                foot.position[i]
                    + crate::numeric::truncate_i32(f64::from(axes[i].velocity) * seconds)
            });
            let [x, y] = CNRDMap::find_position(predicted, 480, |x, y| {
                let point = CollisionFootprint {
                    position: [x, y, 0],
                    ..foot
                };
                map.can_place_instance(&point, self.data.floating_height, &[], &self.passage)
            })
            .unwrap_or(predicted);
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                self.data.attack_motion.stationary[&48012].clone(),
                [x, y, 0],
                ObjectDirection::from(false),
                1,
                false,
            )?;
            self.attack_motion.emitted += 1;
        }
        let h = self.hunter.as_mut().unwrap();
        if h.rolling && self.attack_motion.extra == Some(1) && self.position[2] <= 0. {
            h.rolling = false;
            self.native.sound_groups.push((16, None));
            if party.controller {
                self.objects.outputs.push((
                    0,
                    self.position(),
                    self.right,
                    crate::action::Command::Shake([2, 300]),
                ));
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 943215 → 501AA0 → 81D930。0Eh 与同族通知共用长度，必须先分派到 CNHunter 虚表。
    pub(super) fn receive_hunter_spit(
        &mut self,
        sender: u16,
        p: &MonsterMessagePacket,
    ) -> Option<bool> {
        let m = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.object && m.hunter.is_some())?;
        let Some(seed) = p.hunter_seed() else {
            return Some(false);
        };
        if p.controller != sender
            || sender == self.roster.local
            || !self.roster.members.contains(&Some(sender))
            || m.master() != Some(sender)
            || m.acknowledged
            || m.hp <= 0
            || m.hunter_command() != Some(p.command)
            || m.hunter.as_ref().unwrap().seed.is_some()
        {
            return Some(false);
        }
        m.begin_spit(seed);
        Some(true)
    }
}
