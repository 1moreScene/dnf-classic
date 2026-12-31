//! CNEvilEye 的 +238、+194 和状态 20。预警由 48012 自身创建 30303 和后续对象。
use crate::global::animation::CreateAnimation;
use super::*;

impl Battle {
    /// 944CEE、6BEA45 读取观察端创建的自指对象。目标已死亡且无受击框，不占后续 13 的位置。
    pub fn eye_death_contact(
        &self,
        packet: &dnf_protocol::peer::StatusObjectPacket,
        right: bool,
    ) -> bool {
        if packet.index != 42005
            || packet.owner != Some(packet.target)
            || packet.parameter != 1
            || !packet.keep_damage_reaction
            || packet.position != [0; 3]
            || packet.contact[3..] != [0; 3]
        {
            return false;
        }
        let [cx, cy, cz, ..] = packet.contact.map(i32::from);
        self.monsters.iter().any(|m| {
            let [x, y, z] = m.position();
            m.identity() == packet.target
                && native_rtti::evil_eye(m.info.monster_index)
                && m.death.is_some()
                && !m.acknowledged
                && m.right == right
                && (cx - x).abs() < 100
                && cy == y
                && (cz - z - 50).abs() < 50
        })
    }
}

/// +300C 为 1 时保存独立的发射时钟，结算参数留在原 Death 内。
pub(super) struct Dying {
    last: i32,
    remaining: u8,
    smoke: Option<(
        Arc<crate::particle_scene::GraphicSource>,
        crate::particle::Emitter,
    )>,
}

impl Dying {
    /// 7FF490 初始化次数，800103 用收到死亡状态时的对象时间开始首轮间隔。
    pub(super) fn new(now: i32) -> Self {
        Self {
            last: now,
            remaining: 5,
            smoke: None,
        }
    }
}

impl Monster {
    /// 7FFE46、80006A 写入 +12C。AD95AE 绘制原帧后，AD95E5 只给当前主体重画白色。
    pub fn eye_death_overlay(&self) -> Option<(i16, [u8; 4])> {
        if self.hp > 0 || !native_rtti::evil_eye(self.info.monster_index) {
            return None;
        }
        let death = self.death.as_ref().filter(|d| !d.finished)?;
        let alpha = if death.eye.is_some() {
            let age = self.last.unwrap_or(death.at).wrapping_sub(death.at);
            crate::random::interpolate_range(255., 0., age, 1000) as u8
        } else {
            255
        };
        // BA9E40(5, 0) 和 BA9E40(5, -1) 都设置单色开关，混合模式保持普通。
        Some((5, [255, 255, 255, alpha]))
    }

    /// 8000DB 的局部状态 9 不作为死亡状态再次广播。
    pub(super) fn eye_dying(&self) -> bool {
        self.death.as_ref().is_some_and(|d| d.eye.is_some())
    }

    /// 7FFCE5 安装 Die.ani。7FFD33 超时且已接管时才重新提交保存的死亡参数。
    pub(super) fn advance_eye_death(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if self.attack_motion.extra != Some(2) {
            self.set_extra(2, now, &mut Vec::new())?;
        }
        let id = self.identity();
        let [x, y, z] = self.position();
        let death = self.death.as_mut().unwrap();
        if party.controller && now.wrapping_sub(death.at) > 4000 {
            death.eye = None;
            death.at = now;
            death.finished = death.action == 0;
            self.attack_motion.extra = None;
            self.animation = CreateAnimation(self.data.motion(State::Down).clip.clone(), now)?;
            self.refresh_instance_clip();
            self.state_changed = true;
            // 05 只有死亡动作，不从控制者身份猜测击杀者。
            if self.is_map_monster() {
                self.killer.get_or_insert(u16::MAX);
            }
            return Ok(());
        }
        let view = death.eye.as_mut().unwrap();
        if view.remaining == 0 {
            let (source, clock) = view.smoke.get_or_insert_with(|| {
                let base = self.data.attack_motion.eye_smoke.as_deref().unwrap();
                (
                    death::smoke_source(base, self.data.weight, 3000),
                    player.particles.emitter(now),
                )
            });
            let point = [x + if self.right { 50 } else { -50 }, y, 60];
            player
                .particles
                .emit_following(source, clock, point, now, None)?;
        } else if now.wrapping_sub(view.last) > 300 {
            // 7FF0D0 只有新控制者抽正负号和偏移量，观察席返回零且不消耗随机数。
            let mut offset = |bound| -> i32 {
                if !party.controller {
                    return 0;
                }
                let negative = player.runtime.damage.random_value() % 100 < 50;
                let value = (player.runtime.damage.random_value() % bound) as i32;
                if negative { -value } else { value }
            };
            let point = [x + offset(100u32), y, z + 50 + offset(50u32)];
            // 6BE920 目标是自身。Die.ani 没有受击框，4F920D 拒绝后续 13。
            if !party.others.is_empty() {
                use dnf_protocol::peer::{StatusObjectPacket, passive_network};
                let [cx, cy, cz] = point.map(|v| v as i16);
                let packet = StatusObjectPacket {
                    owner: Some(id),
                    identity: [passive_network(party.seat), player.objects.allocate_id()?],
                    index: 42005,
                    parameter: 1,
                    position: [0; 3],
                    target: id,
                    contact: [cx, cy, cz, 0, 0, 0],
                    keep_damage_reaction: true,
                };
                party
                    .summons
                    .created
                    .push(packet.directed_message(self.right.into()));
            }
            view.remaining -= 1;
            view.last = now;
        }
        Ok(())
    }

    /// 7FEFE0 先更新公共模式。4 与 5 有目标时各有一成机会切换，丢失目标回到 13。
    pub(super) fn eye_mode(
        &mut self,
        target: bool,
        now: i32,
        mut draw: impl FnMut() -> u32,
    ) -> Result<()> {
        self.advance_native_ai_mode_base(target, now)?;
        match (self.native_ai_mode.mode, target) {
            (0, _) => self.initialize_native_ai_mode(now),
            (4 | 5, false) => self.change_native_ai_mode(13, now),
            (mode @ (4 | 5), true) if draw() % 100 < 10 => {
                self.change_native_ai_mode(if mode == 4 { 5 } else { 4 }, now)
            }
            (13..=15, true) => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }
    }

    /// 8001B6…80020D 在原状态 0 检查。405070 → BC3CF0 初始化期限为零。
    fn eye_due(&self, previous: State, now: i32) -> bool {
        matches!(previous, State::Waiting | State::Moving)
            && self
                .native
                .eye_cycle
                .is_none_or(|start| now.wrapping_sub(start) >= 30_000)
    }

    /// 状态 20 与普通攻击槽 3 的单次落雷分离。
    pub(super) fn eye_closed(&self) -> bool {
        self.state == State::Custom(3) && native_rtti::evil_eye(self.info.monster_index)
    }

    /// 800182 开激光时直接设置霸体，7FF661 的消息 3 则经 4BE320 保持五秒。
    pub(super) fn eye_armor(&self) -> bool {
        (self.attack_motion.extra == Some(0) && self.eye_laser())
            || (self.eye_closed() && self.native.eye_pulse.is_some())
    }

    /// 80013A 震地使用附层 5，其他三招使用 1。7FF639 在状态 20 上挂入闭眼层。
    pub(super) fn enter_eye(&mut self, previous: State, now: i32) -> Result<()> {
        // 8001ED 排入 20 后仍在 800224 提交原状态。942E14 只清除与已提交值相同的请求。
        self.native.eye_pending = self.eye_due(previous, now)
            && matches!(
                self.state,
                State::Attack(_) | State::Damage | State::Knockback(_)
            );
        if self.native.eye_pending {
            self.native.eye_cycle = Some(now);
        }
        self.native.eye_pulse = None;
        if let State::Attack(i) = self.state {
            let layer = if self.data.skills[i].index == 0 { 5 } else { 1 };
            self.native_layer(layer, 1, [0; 2], now)?;
        } else if self.eye_closed() {
            self.native.eye_cycle = Some(now);
            self.native.eye_pulse = Some(now);
            self.native_layer(3, 1, [0; 2], now)?;
        }
        Ok(())
    }

    /// 7FF6CA 严格超过 500 毫秒再读现有目标。无目标也重置间隔，长帧不补发。
    pub(super) fn advance_closed_eye(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        let Some(last) = self.native.eye_pulse else {
            if party.controller {
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        };
        if party.controller && now.wrapping_sub(last) > 500 {
            if let Some((_, [x, y, _])) = self.live_target(player, party, apcs) {
                self.native.thunder = Some([x, y]);
                self.native.sounds.push("EYE_APPEAR");
            }
            self.native.eye_pulse = Some(now);
        }
        // 7FF765 先判发射再检查结束，下一次更新才移除附层并请求待机。
        if now.wrapping_sub(self.attack_motion.started) >= 5000 {
            self.native.eye_pulse = None;
        }
        Ok(())
    }
}
