//! 945CFC → 945D8B。由同一个战斗实例核实发送席、角色、APC、物件与怪物归属。
use super::{Battle, PlayerCharacter};
use crate::{
    jobs::player::{dispatch_character_effect, dispatch_profession_effect, dispatch_target_effect},
    passive_object::PassiveObject,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{DualSwordHitPacket, SkillEffectPacket, WaveSpinEffect, passive_network};

impl Battle {
    /// 在发送席本人及其仍在场的 APC 中查找受体。退场中的不动明王阵沿用独立的施法检查。
    fn active_effect_actor<'a>(
        &'a mut self,
        sender: u16,
        player: &'a mut PlayerCharacter,
        id: [u16; 2],
    ) -> Option<&'a mut PlayerCharacter> {
        if player.runtime.network_identity == Some(id) {
            return Some(player);
        }
        self.remote_apc(sender, id)
            .filter(|a| !a.unsummoning())
            .map(|a| &mut a.player)
    }

    /// 发送席已由组队入口确认。每类通知只有未认领才会继续分派，拒收和解码失败都须立即返回。
    pub fn receive_remote_skill_effect(
        &mut self,
        sender: u16,
        seat: u8,
        player: &mut PlayerCharacter,
        local: &mut PlayerCharacter,
        body: &[u8],
        shared_target: Option<[i32; 3]>,
        now: i32,
    ) -> Result<bool> {
        let owner = player
            .runtime
            .network_identity
            .context("missing remote identity")?;
        if let Some(accepted) =
            dispatch_profession_effect(body, |id| self.active_effect_actor(sender, player, id))?
        {
            return Ok(accepted);
        }
        if let Some(id) = PlayerCharacter::protection_recipient(body)
            && let Some(target) = self.active_effect_actor(sender, player, id)
            && let Some(accepted) =
                target.receive_protection_event(local, body, |_| shared_target)?
        {
            return Ok(accepted);
        }
        let (h, data) = SkillEffectPacket::decode_data(body)?;
        // 7CF8E2 空战机械自行校验档位及控制权，非机械的空载荷还要继续分派。
        if data.is_empty() && h.identity != owner && self.receive_tempester_angle(sender, h)? {
            return Ok(true);
        }
        // 炮体、式神和设备先于角色。设备专用号没有其他受体。
        const DEVICES: std::ops::RangeInclusive<u8> = 104..=106;
        if h.skill <= 3 || DEVICES.contains(&h.skill) {
            if let Some(ok) = player.receive_object_effect(body, h, data, seat, now, false)? {
                return Ok(ok);
            }
            if let Some(ok) = self.receive_apc_object_effect(sender, body, h, data, now)? {
                return Ok(ok);
            }
            if DEVICES.contains(&h.skill) {
                return Ok(false);
            }
        }
        match (h.skill, data.len()) {
            (Self::DOLL_RECALL, 4) => {
                return Ok(self.receive_doll_recall(sender, h.with_data(data.try_into()?)));
            }
            (PassiveObject::TYPHOON_TARGET, 5) => {
                if let Some(object) = player.objects.instances.iter_mut().find(|o| {
                    o.definition.index == PassiveObject::TYPHOON_SUB
                        && o.network_identity() == Some(h.identity)
                }) {
                    return Ok(object.receive_typhoon(h.with_data(data.try_into()?)));
                }
            }
            (Self::DRAKE_COLUMN, 2) => {
                return Ok(self.receive_drake_points::<2>(sender, &h.with_data(data.try_into()?)));
            }
            (Self::DRAKE_POINTS, 36) => {
                return Ok(self.receive_drake_points::<36>(sender, &h.with_data(data.try_into()?)));
            }
            _ => {}
        }
        if let Some(accepted) = dispatch_target_effect(h, data, body, owner, |id| {
            self.active_effect_actor(sender, player, id)
        })? {
            return Ok(accepted);
        }
        // 74 的八字节忏悔已交付。其余必须按不动明王阵的速度或拘束名单完整解码。
        if h.skill == WaveSpinEffect::SKILL {
            let packet = WaveSpinEffect::decode_body(body)?;
            if packet.identity == owner {
                return player.receive_wave_spin_effect(packet);
            }
            let Some(apc) = self.remote_apc(sender, packet.identity) else {
                return Ok(false);
            };
            return apc.player.receive_wave_spin_effect(packet);
        }
        if let Some(accepted) =
            dispatch_character_effect(body, |id| self.active_effect_actor(sender, player, id))?
        {
            return Ok(accepted);
        }
        let packet = DualSwordHitPacket::decode_body(body)?;
        if packet.identity[0] != passive_network(seat) {
            return Ok(false);
        }
        if self.has_object(packet.identity) {
            return Ok(self.receive_apc_dual(sender, packet));
        }
        Ok(player.receive_dual_hit(packet))
    }
}
