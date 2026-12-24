//! 507FA0 → 4BD1F0 → 9388C0 → 4BF9E0。+428 的第四个参数为 1，发送权在攻击者。
use super::*;
use crate::character::active_status::{ActiveStatus, ActiveStatuses};
use dnf_protocol::peer::ActiveStatusPacket;

impl Monster {
    /// +544 直接使用抗性，绕开 ATK 附加槽的等级差和智力加成。
    fn champion_roll(resistance: i32, roll: u32) -> bool {
        ActiveStatus::after_resistance(20., resistance) * 100. > f64::from(roll % 10000)
    }

    /// 5080AC 读取当前攻击方等级，9388C0 按受体类型取表，524430 只在发送端修正一次。
    pub(super) fn champion_slot(
        &self,
        kind: ActiveStatus,
        states: &ActiveStatuses,
        flags: u32,
        level: i32,
    ) -> crate::attack::AttackActiveStatus {
        let source = self.status_source();
        let mut slot = kind.parameters(&states.table, source.level / 10 + 1, flags);
        let delta = states.level_delta(slot.level, source, level);
        kind.adjust(&states.table, delta, &mut slot);
        slot
    }

    /// 独立物件的 +268 使用自己的虚表。怪物本体才进入此处，STUCK 也调用一次。
    pub(super) fn champion_actor_hit(
        &self,
        player: &mut PlayerCharacter,
        apcs: &mut [Apc],
        others: &[&PlayerCharacter],
        registry: &mut summon::Registry,
        target: [u16; 2],
    ) -> Result<()> {
        let Some(kind) = self.display().attack_status() else {
            return Ok(());
        };
        let Some(actor) = std::iter::once(&*player)
            .chain(others.iter().copied())
            .chain(apcs.iter().filter(|a| !a.acknowledged).map(|a| &a.player))
            .find(|a| a.runtime.network_identity == Some(target) && !a.runtime.hp.dead)
        else {
            return Ok(());
        };
        let r = &actor.runtime;
        let resistance = kind.resistance(&r.attributes)?;
        let flags = r.queue.object_flags;
        let level = r.level;
        let slot = self.champion_slot(kind, &r.resources.statuses, flags, level.into());
        if !Self::champion_roll(resistance, player.runtime.damage.random_value()) {
            return Ok(());
        }
        let source = self.status_source();
        let packet = source.packet(target, &slot);
        if let Some(victim) = std::iter::once(&mut *player)
            .chain(apcs.iter_mut().map(|a| &mut a.player))
            .find(|a| a.runtime.network_identity == Some(target))
        {
            victim.runtime.set_active_status(
                kind,
                slot.level,
                slot.duration,
                &slot.parameters,
                source,
            )?;
        } else {
            registry.status_mirrors.push((packet.clone(), source));
        }
        if !others.is_empty() {
            registry.created.push(packet.message()?);
        }
        Ok(())
    }

    /// 对立召唤物与混乱目标用相同 +544 和 +428。受体的 +42C 仍可拒绝安装。
    pub(super) fn champion_monster_hit(
        &self,
        target: &mut Monster,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let Some(kind) = self.display().attack_status() else {
            return Ok(());
        };
        if !Self::champion_roll(
            target.resistance(kind),
            player.runtime.damage.random_value(),
        ) {
            return Ok(());
        }
        let id = target.identity();
        let level = target.info.monster_level;
        let states = target.monster_statuses(&player.runtime.resources.statuses);
        let slot = self.champion_slot(kind, states, MONSTER, level.into());
        states.request_monster_status(id, kind, &slot, self.status_source(), now)?;
        Ok(())
    }

    /// 只有本体持有对应属性、等级和来源均匹配时才可跨目标控制权发送 0E。
    pub(super) fn owns_status(&self, sender: u16, p: &ActiveStatusPacket) -> bool {
        self.master() == Some(sender)
            && !self.acknowledged
            && self.active()
            && p.source == Some(self.identity())
            && p.parent.is_none()
            && p.level == u16::from(self.info.monster_level) / 10 + 1
            && self
                .display()
                .attack_status()
                .is_some_and(|kind| p.status == kind as u8)
    }
}

impl Battle {
    /// 房间推进时队友是只读快照。结束后在本机队友副本安装已抽中的同一份请求。
    pub fn apply_status_mirrors<'a>(
        &mut self,
        mut actors: impl Iterator<Item = &'a mut PlayerCharacter>,
    ) -> Result<()> {
        if self.summons.status_mirrors.is_empty() {
            return Ok(());
        }
        for actor in &mut actors {
            for (packet, source) in &self.summons.status_mirrors {
                if actor.runtime.network_identity == Some(packet.target) {
                    actor.runtime.receive_active_status(packet, *source)?;
                }
            }
        }
        self.summons.status_mirrors.clear();
        Ok(())
    }

    /// 943F99 对跨席角色和 APC 同样只安装。验证控制权及原表参数，不能借精英身份向任意槽发包。
    pub fn receive_champion_status<'a>(
        &'a mut self,
        sender: u16,
        p: &ActiveStatusPacket,
        actors: impl Iterator<Item = &'a mut PlayerCharacter>,
    ) -> Result<Option<bool>> {
        if sender == self.local_actor() || p.target[0] != 0x111 || p.target == [0x111, sender] {
            return Ok(None);
        }
        let Some(m) = self.monsters.iter().find(|m| m.owns_status(sender, p)) else {
            return Ok(None);
        };
        let Some(actor) = actors
            .chain(
                self.apcs
                    .iter_mut()
                    .filter(|a| !a.acknowledged)
                    .map(|a| &mut a.player),
            )
            .find(|a| a.runtime.network_identity == Some(p.target))
        else {
            return Ok(Some(false));
        };
        let r = &mut actor.runtime;
        let kind = ActiveStatus::from_id(p.status.into())?;
        let slot = m.champion_slot(
            kind,
            &r.resources.statuses,
            r.queue.object_flags,
            r.level.into(),
        );
        if *p != m.status_source().packet(p.target, &slot) {
            return Ok(Some(false));
        }
        Ok(Some(r.install_status_packet(p, m.status_source())?))
    }
}
