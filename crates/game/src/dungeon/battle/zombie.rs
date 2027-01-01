//! CNZombieZombie 的选敌反应与 CNZombieHollowEye 的投眼通知。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{ProcAnimation, Rewind};
use super::*;
use crate::{combat::character_hit::HitCharacter, passive_object::PassiveObject};
use dnf_protocol::peer::{MonsterMessagePacket, StationaryObjectPacket};

struct Impact {
    controller: u16,
    position: [i32; 3],
    origin: [i32; 3],
    right: bool,
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) growth: motion_scale::Growth,
    last: Option<crate::action::Key>,
    bleeding: bool,
    /// 838053 在首次进入四分之一生命时置位。恢复后再次下降也不重置。
    low_announced: bool,
    pub(super) command: bool,
    impact: Option<Impact>,
}

impl Monster {
    /// 8379F0 先执行 50B180，再在巡逻和追击之间切换。
    pub(super) fn zombie_mode(&mut self, now: i32) -> Result<()> {
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now),
            4 if !target => self.change_native_ai_mode(13, now),
            13..=15 if target => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }?;
        // 837E50 先完整调用 8379F0，返回后有 2% 的机会再抽取一次 501530。
        if native_rtti::hela(self.info.monster_index) {
            self.request_etc_choice(0, 1, Some(2), true); // 837E75
        }
        Ok(())
    }

    /// 838000 在 507180 后按原请求值和 +244 的四分之一比较。0C、14 和本机共用首次标志。
    pub(super) fn hela_hp_speech(&mut self, value: i32) {
        if value > 0 && native_rtti::hela(self.info.monster_index)
            && f64::from(value as f32) <= f64::from(self.max_hp()) * 0.25
            && let Some(zombie) = &mut self.zombie
            && !std::mem::replace(&mut zombie.low_announced, true)
        {
            self.request_speech(24, Some(1), true); // 838086
        }
    }

    /// 837D30 在换目标时取出血槽。8386F0 的属性修正只在布尔值变化时加减。
    fn zombie_target_changed(
        &mut self,
        bleeding: bool,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let zombie = self.zombie.as_mut().unwrap();
        if bleeding != zombie.bleeding {
            zombie.bleeding = bleeding;
            zombie.command = bleeding;
            let speed = self.native_multipliers.get(&stat::MOVE_SPEED).copied().unwrap_or(1.);
            self.set_native_attribute_multiplier(stat::MOVE_SPEED, speed + if bleeding { 0.3 } else { -0.3 });
            if self.state == State::Moving
                && let Some(speed) = self.motion_speed(self.state)
            {
                self.animation.setSpeedRate(speed, now)?;
            }
            self.zombie_bite_rate(bleeding);
        }
        if bleeding {
            self.request_speech(
                24,
                Some((player.runtime.damage.random_value() % 2) as usize),
                true, // 8387D8 在二选一之后仍经 501530。
            );
        }
        Ok(())
    }

    /// 839637 的派生分支只处理原始槽二。
    pub(super) fn throwing_eye(&self) -> bool {
        native_rtti::hollow_eye(self.info.monster_index)
            && matches!(self.state, State::Attack(i) if self.data.skills[i].index == 2)
    }

    /// 837EC0 重启主体，837BC0 挂两层附图。837960 离开动作时与主体一起卸下。
    fn start_eye(&mut self, seed: u32, now: i32) -> Result<()> {
        self.attack_motion.eye_seed = Some(seed);
        Rewind(&mut self.animation, now)?;
        ProcAnimation(&mut self.animation, now)?;
        self.native_layer(2, 1, [0; 2], now)?;
        self.native_layer(3, 3, [0; 2], now)
    }

    /// 837D30 按 +2430 的实际变更更新属性和台词，接收席也读取刚同步的目标。
    pub(super) fn advance_zombie(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if self.control.target != self.zombie.as_ref().unwrap().last {
            self.zombie.as_mut().unwrap().last = self.control.target;
            if let Some(bleeding) = self.target_bleeding(player, party, apcs) {
                self.zombie_target_changed(bleeding, player, now)?;
            }
        }
        self.publish_eye_seed(player, party)
    }

    /// 839662 → 837A70 由控制席发布一次种子，投出由 83832C 按当前帧单独判断。
    pub(super) fn publish_eye_seed(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        if party.controller && self.throwing_eye() && self.attack_motion.eye_seed.is_none() {
            let seed = player.runtime.damage.random_value();
            self.start_eye(seed, self.attack_motion.started)?;
            if !party.others.is_empty() {
                party.summons.created.push(
                    MonsterMessagePacket::with_seed(
                        self.identity(),
                        self.master().context("missing zombie controller")?,
                        0x0e,
                        seed,
                    )?
                    .message()?,
                );
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 943215 → 501AA0 → 838090 按派生对象分派同长度 0Eh，重复种子不能重开已发射的动作。
    pub(super) fn receive_zombie_eye(
        &mut self,
        sender: u16,
        p: &MonsterMessagePacket,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.object && native_rtti::hollow_eye(m.info.monster_index))
        else {
            return Ok(None);
        };
        let Some(seed) = p.seed() else {
            return Ok(Some(false));
        };
        if p.controller != sender
            || sender == self.roster.local
            || !self.roster.members.contains(&Some(sender))
            || m.master() != Some(sender)
            || m.acknowledged
            || m.hp <= 0
            || !m.throwing_eye()
            || m.attack_motion.eye_seed.is_some()
        {
            return Ok(Some(false));
        }
        m.start_eye(seed, now)?;
        Ok(Some(true))
    }
}

impl Instance {
    /// 6D1FF0 的 +32C 在目标端读取真实防御百分比。其他席只记录本次 13 允许的创建者和轨迹。
    pub(super) fn eye_contact(
        &mut self,
        o: &PassiveObject,
        stuck: bool,
        controller: u16,
        victim: Option<&mut PlayerCharacter>,
    ) -> Result<()> {
        self.impact = None;
        if stuck {
            return Ok(());
        }
        if let Some(v) = victim
            && v.defense_against(
                o.local_identity()[1].into(),
                o.attack.as_ref().context("missing zombie eye attack")?,
            )?
            .damage_percent
                <= 0
        {
            return Ok(());
        }
        self.impact = Some(Impact {
            controller,
            right: o.motion.right,
            origin: o
                .motion
                .spawn
                .position
                .map(crate::physics::round_coordinate),
            position: o.position(),
        });
        Ok(())
    }
}

impl Monster {
    /// 6D206E 以眼球的 +528 原创建者、当前眼球坐标和方向调用 4FA3A0。爆炸归受体控制席。
    pub(super) fn publish_eye_explosion(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let Some(impact) = self.zombie.as_mut().unwrap().impact.take_if(|i| {
            player
                .runtime
                .network_identity
                .is_some_and(|id| id[1] == i.controller)
        }) else {
            return Ok(());
        };
        let start = party.summons.created.len();
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            self.data.attack_motion.stationary[&30005].clone(),
            impact.position,
            impact.right.into(),
            0,
            false,
        )?;
        party
            .summons
            .contact_creations
            .extend(party.summons.created.drain(start..));
        Ok(())
    }
}

impl Battle {
    /// 爆炸无附加参数。受体端与发射端时钟可不同，但 PTL 的直线范围、方向及 Y 轴必须相符。
    pub(super) fn receive_eye_explosion(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if !self.accepts_stationary(sender, p) || p.parameter != 0 {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner && native_rtti::hollow_eye(m.info.monster_index)
        }) else {
            return Ok(false);
        };
        let Some(impact) = m.zombie.as_ref().and_then(|z| z.impact.as_ref()) else {
            return Ok(false);
        };
        let Some(shot) = m.data.attack_slot(2).and_then(|i| {
            m.data.skills[i]
                .throws
                .iter()
                .find(|t| t.object.definition.index == 30004)
        }) else {
            return Ok(false);
        };
        let [x, y, z] = p.position.map(i32::from);
        let [x0, y0, z0] = impact.origin;
        let dx = if impact.right { x - x0 } else { x0 - x };
        if sender != impact.controller
            || p.direction != impact.right.into()
            || !(0..=shot.object.range(shot.life)).contains(&dx)
            || y != y0
            || !(0..=z0).contains(&z)
        {
            return Ok(false);
        }
        m.install_stationary(p, m.data.attack_motion.stationary[&30005].clone(), now)?;
        m.zombie.as_mut().unwrap().impact = None;
        Ok(true)
    }
}
