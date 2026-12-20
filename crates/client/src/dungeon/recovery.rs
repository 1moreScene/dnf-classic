//! 主背包使用结果与 18h。远端只允许本人角色身份，APC 另走控制席位和镜像库存检查。
use super::*;
use dnf_game::character::{item_cool_time::StackableCoolTimes, recovery::cure};
use dnf_protocol::peer::UseItemPacket;
use dnf_pvf::Archive;

impl DungeonScene {
    /// 已确认的 47 号回复恰好结算一次。背包冷却用会话时钟，效果用角色所在场景的时钟。
    pub(crate) fn used_stackable(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &Archive,
        item: u32,
        session_now: i32,
        times: &mut StackableCoolTimes,
    ) -> Result<()> {
        let stk = local
            .catalog
            .1
            .stackables
            .get(&item)
            .context("missing stackable")?;
        let identity = local
            .player
            .runtime
            .network_identity
            .context("missing item user")?;
        if stk.projectile.is_none(){
            times.start(item, stk.cool_time, session_now, true, false);
        }
        let packet = UseItemPacket {
            identity,
            item,
            time: session_now as u32,
        };
        let before = self.outgoing.len();
        self.apply_item(local, pvf, packet, None)?;
        if !self.others.is_empty() {
            self.outgoing.insert(before, packet.message());
        }
        Ok(())
    }

    /// 945A97 按来源定位角色，验证身份和单调时钟。拒绝过期结果时不写入冷却或状态。
    pub(super) fn peer_stackable(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &Archive,
        packet: UseItemPacket,
        sender: u16,
    ) -> Result<bool> {
        let Some(index) = self.others.iter().position(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let source = &mut self.others[index];
        let r = &source.active.player.runtime;
        let Some(stk) = local.catalog.1.stackables.get(&packet.item) else {
            return Ok(false);
        };
        if r.network_identity != Some(packet.identity)
            || r.hp.dead
            || !stk.usable_in_dungeon(
                packet.item,
                r.level.into(),
                dnf_game::inventory::unix_seconds(),
            )
            || source
                .last_item
                .is_some_and(|last| packet.time.wrapping_sub(last) as i32 <= 0)
            || source
                .item_times
                .cooling(packet.item, stk.cool_time, packet.time as i32)
        {
            return Ok(false);
        }
        source.last_item = Some(packet.time);
        source
            .item_times
            .start(packet.item, stk.cool_time, packet.time as i32, true, false);
        self.apply_item(local, pvf, packet, Some(index))?;
        Ok(true)
    }

    /// 47F815 以使用者为起点，队伍解除作用于同队活动角色，每名角色只访问一次。
    fn apply_item(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &Archive,
        packet: UseItemPacket,
        remote: Option<usize>,
    ) -> Result<()> {
        let stk = &local.catalog.1.stackables[&packet.item];
        let rule = stk.recovery.as_deref().copied();
        let projectile = stk.projectile.clone();
        let summon = stk.consumable.as_ref().and_then(|c| c.summon);
        let npc = stk.consumable.as_ref().and_then(|c| c.npc);
        let duration = stk.cool_time.duration_ms;
        let seat = remote
            .map(|i| self.others[i].seat)
            .or(self.local_seat)
            .unwrap_or_default();
        let now = local.player.runtime.resources.now_ms;
        let source = match remote {
            Some(index) => &mut self.others[index].active,
            None => &mut *local,
        };
        if let Some(projectile)=&projectile {
            source.player.use_throw(pvf,projectile,seat,now,remote.is_some())?;
            return Ok(());
        }
        if let Some(s) = summon {
            self.summons.from_item(
                pvf,
                &mut source.player.runtime,
                s,
                packet.identity,
                packet.identity,
                seat,
                self.pvp.as_ref().map(|p| p.team(source.actor_id)).transpose()?.unwrap_or(0).into(),
                now,
            )?;
        }
        if let Some(index) = npc {
            if let Some(i) = remote {
                self.others[i].expected_npc = Some((index, duration));
            } else {
                let packet = npc::make_packet(local, index, now)?;
                self.place_npc(pvf, packet, duration, now)?;
                if !self.others.is_empty() {
                    self.outgoing.push(packet.message());
                }
            }
            return Ok(());
        }
        let Some(rule) = rule else { return Ok(()) };
        source
            .effects
            .use_recovery(&mut source.player, rule, pvf, now)?;
        if let Some(status) = rule.cure.filter(|s| s.party) {
            if remote.is_some() {
                cure(&mut local.player, status, pvf, now)?;
            }
            for (i, m) in self.others.iter_mut().enumerate() {
                if Some(i) != remote {
                    cure(&mut m.active.player, status, pvf, now)?;
                }
            }
            for apc in &mut self.combat.battle.apcs {
                if apc.team == 0 {
                    cure(&mut apc.player, status, pvf, now)?;
                }
            }
        }
        Ok(())
    }
}
