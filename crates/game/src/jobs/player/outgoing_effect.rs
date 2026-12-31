//! 1Ah 待发通知按原动作的登记次序取走。同帧不同职业的受体通知不能按职业重新排序。
use super::PlayerCharacter;
use dnf_protocol::{nudp::PeerMessage, peer::SkillEffectPacket};

struct Effects<'a>(Option<&'a mut Vec<PeerMessage>>);

impl Effects<'_> {
    /// 变长报文已由技能编码。即使本机没有网络输出也消费队列。
    fn messages(&mut self, messages: impl IntoIterator<Item = PeerMessage>) {
        if let Some(out) = self.0.as_deref_mut() {
            out.extend(messages);
        }
    }

    /// 定宽报文按原签名编码，单机时仅取走待发记录。
    fn packets<const N: usize>(&mut self, packets: impl IntoIterator<Item = SkillEffectPacket<N>>) {
        self.messages(packets.into_iter().map(|packet| packet.message()));
    }
}

impl PlayerCharacter {
    /// 在技能消耗和停顿之前一次性取走本帧所有角色通知。相邻项顺序也是网络顺序。
    pub(crate) fn drain_skill_effects(&mut self, out: Option<&mut Vec<PeerMessage>>) {
        let mut effects = Effects(out);
        effects.packets(self.take_g0_marks());
        effects.messages(self.take_wave_spin_effects());
        effects.packets(self.take_frenzy_heals());
        effects.messages(self.runtime.take_protection_notifications());
        effects.packets(self.take_absorptions());
        effects.packets(self.take_nen_effect());
        effects.packets(self.take_tactical_effect());
        effects.messages(self.take_venom_effects());
        effects.packets(self.take_cannon_release());
        effects.packets(self.take_napalm_release());
        effects.packets(self.take_desperado_speed());
        effects.packets(self.take_machine_jab());
        effects.packets(self.take_random_kick());
        effects.packets(self.gunner_actions.take_mechanic_release());
        effects.messages(self.take_exorcist_effects());
        effects.packets(self.take_mage_effects());
        effects.packets(self.take_chaser_effects());
        effects.messages(self.take_teana_effects());
        effects.messages(self.take_broom_effects());
        effects.messages(self.take_device_effects());
        effects.packets(self.runtime.common_skills.stock_notifications.drain(..));
        effects.messages(self.take_nen_notifications());
        effects.packets(self.take_strongest_speeds());
        effects.packets(self.take_overheat_effect());
        effects.packets(self.gunner_actions.take_rapid_notification());
        effects.packets(self.take_fighting_aura());
        effects.packets(self.take_swordman_effect());
        effects.packets(self.priest_actions.take_driver_notification());
    }
}
