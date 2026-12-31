//! 945CFC → 945D8B。按实际附加区长度交给角色，物件、变长目标和职业专用报文仍由各自入口读取。
use super::PlayerCharacter;
use crate::jobs::{
    fighter::striker_combo,
    gunner,
    mage::{battle_mage::teana, witch::broom},
    priest::monk,
};
use anyhow::Result;
use dnf_protocol::peer::SkillEffectPacket;

/// 取得受体后只交付一次。找不到受体和角色明确拒绝均已识别包型，不能继续读成其他通知。
fn deliver<'a, const N: usize>(
    packet: SkillEffectPacket<N>,
    recipient: impl FnOnce([u16; 2]) -> Option<&'a mut PlayerCharacter>,
    receive: impl FnOnce(&mut PlayerCharacter, SkillEffectPacket<N>) -> Result<bool>,
) -> Result<Option<bool>> {
    let Some(player) = recipient(packet.identity) else {
        return Ok(Some(false));
    };
    receive(player, packet).map(Some)
}

/// B48、B110 共用角色的实际入口。只有未识别的包型返回 None，不能按同名或技能号补齐参数。
pub fn dispatch_character_effect<'a>(
    body: &[u8],
    recipient: impl FnOnce([u16; 2]) -> Option<&'a mut PlayerCharacter>,
) -> Result<Option<bool>> {
    let Ok((header, data)) = SkillEffectPacket::decode_data(body) else {
        return Ok(None);
    };
    let p = match *data {
        [] => {
            return deliver(
                header,
                recipient,
                PlayerCharacter::receive_empty_skill_effect,
            );
        }
        [byte] => {
            return deliver(
                header.with_data([byte]),
                recipient,
                PlayerCharacter::receive_skill_effect,
            );
        }
        [lo, hi] => {
            return deliver(
                header.with_data([lo, hi]),
                recipient,
                PlayerCharacter::receive_word_skill_effect,
            );
        }
        [a, b, c, d] => header.with_data([a, b, c, d]),
        _ => return Ok(None),
    };
    // 原七种四字节通知的消费者继续检查职业、阶段、身份和重复交付。0、43 属于其他受体。
    let receive: fn(&mut PlayerCharacter, SkillEffectPacket<4>) -> Result<bool> =
        match i32::from(p.skill) {
            gunner::LAUNCHER_CANNON => |player, p| Ok(player.receive_cannon_release(p)),
            monk::MACHINE_GUN_JAB => PlayerCharacter::receive_machine_jab,
            broom::BLACK_MANTLE => PlayerCharacter::receive_mantle,
            gunner::NAPALM => PlayerCharacter::receive_napalm_release,
            gunner::ranger_awakening::DESPERADO => PlayerCharacter::receive_desperado_speed,
            striker_combo::BEAT => PlayerCharacter::receive_random_kick,
            teana::TEANA => PlayerCharacter::receive_bellatrix_swing,
            _ => return Ok(None),
        };
    deliver(p, recipient, receive)
}
