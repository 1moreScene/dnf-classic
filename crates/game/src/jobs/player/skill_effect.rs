//! 945CFC → 945D8B。按实际附加区长度交给角色，物件、变长目标和职业专用报文仍由各自入口读取。
use super::PlayerCharacter;
use crate::jobs::{
    fighter::striker_combo,
    gunner,
    mage::{battle_mage::teana, witch::broom},
    priest::monk,
};
use anyhow::Result;
use dnf_protocol::peer::{ReadSkillEffect, SkillEffectData, SkillEffectPacket};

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
pub fn dispatch_character_effect<'a, 'b>(
    body: impl ReadSkillEffect<'b>,
    recipient: impl FnOnce([u16; 2]) -> Option<&'a mut PlayerCharacter>,
) -> Result<Option<bool>> {
    let Ok(body) = body.read_skill_effect() else { return Ok(None) };
    let (header, data) = body.parts();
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

use super::Profession;
use crate::jobs::constants;
use dnf_protocol::peer::SkillTargetPacket;

impl PlayerCharacter {
    /// 圣职者的受体可能是第三席 APC，按角色的实际职业识别，不能从技能编号推断。
    pub fn is_priest(&self) -> bool {
        matches!(self.profession, Profession::Priest)
    }
}

/// 945CFC 先按完整角色身份选择受体，再区分同号的圣职者、枪手和变长目标表。
/// 尚未认领的 43 包仍可属于人偶，已认领的名单和射击序号不会转给其他职业。
pub fn dispatch_profession_effect<'a, 'b>(
    body: impl ReadSkillEffect<'b>,
    recipient: impl FnOnce([u16; 2]) -> Option<&'a mut PlayerCharacter>,
) -> Result<Option<bool>> {
    let Ok(body) = body.read_skill_effect() else { return Ok(None) };
    let (h, data) = body.parts();
    use crate::jobs::{
        at_gunner::at_mechanic::G0,
        gunner::mechanic::{commands, robots::EZ8},
    };
    // 1A 只用这一份职业包号范围，短名单和变长目标名单的接收条件仍由各自的职业核实。
    let skill = i32::from(h.skill);
    if !matches!(skill, EZ8 | gunner::ADVANCED | G0)
        && !commands::SKILLS.contains(&skill)
        && !PlayerCharacter::EXORCIST_EFFECTS.contains(&skill)
        && !PlayerCharacter::AREA_BLESSINGS.contains(&skill)
    {
        return Ok(None);
    }
    let actor = recipient(h.identity);
    // 708CAE 的 7 字节锁定通知没有其他受体。错误归属必须拒绝。
    if skill == G0
        && let Ok(bytes) = <&[u8; 7]>::try_from(data)
    {
        return Ok(Some(
            actor.is_some_and(|p| p.receive_g0_mark(h.with_data(*bytes))),
        ));
    }
    let Some(p) = actor else { return Ok(None) };
    match (&p.profession, skill) {
        (Profession::Priest, id) if PlayerCharacter::EXORCIST_EFFECTS.contains(&id) => {
            p.receive_exorcist_effect(body).map(Some)
        }
        (Profession::Priest, id) if PlayerCharacter::AREA_BLESSINGS.contains(&id) => {
            p.receive_priest_blessing(body).map(Some)
        }
        (Profession::Gunner(_), gunner::ADVANCED) => {
            let Ok((_, shots)) = SkillEffectPacket::decode_shot_numbers(body) else {
                return Ok(Some(false));
            };
            Ok(Some(p.receive_advanced_bullet(shots)))
        }
        (Profession::Gunner(_) | Profession::AtGunner(_), id)
            if commands::SKILLS.contains(&id) =>
        {
            let decoded = if id == commands::DETONATION {
                SkillTargetPacket::decode_detonation(body).map(|(q, at)| (q, Some(at)))
            } else {
                SkillTargetPacket::decode_body(body).map(|q| (q, None))
            };
            let Ok((q, at)) = decoded else {
                return Ok(None);
            };
            Ok(Some(p.receive_robot_command(q, at)))
        }
        (Profession::Gunner(_) | Profession::AtGunner(_), EZ8) if data.len() == 2 => p
            .receive_ez8_charge(h.with_data(data.try_into()?))
            .map(Some),
        _ => Ok(None),
    }
}

impl PlayerCharacter {
    /// 忏悔之锤的技能效果报文编号。
    pub(in crate::jobs) const CONTRITION_EFFECT: u8 = constants::priest::HAMMER_OF_CONTRITION as u8;
    /// 炫纹强压的技能效果报文编号。
    pub(in crate::jobs) const CHASER_EFFECT: u8 = constants::mage::CHASERS_EXPLOSION_SKILL as u8;
    /// 驱散魔法的技能效果报文编号。
    pub(in crate::jobs) const DISPEL_EFFECT: u8 = constants::mage::DISPEL as u8;
    /// 暗月降临的技能效果报文编号。
    pub(in crate::jobs) const DARK_MOON_EFFECT: u8 = constants::swordman::DARK_MOON as u8;
}

/// 945D8B 交付由本人或在场 APC 发出的目标、抓取与回复通知。暴走回血只认发送席本人。
pub(crate) fn dispatch_target_effect<'a>(
    body: SkillEffectData<'_>,
    owner: [u16; 2],
    recipient: impl FnOnce([u16; 2]) -> Option<&'a mut PlayerCharacter>,
) -> Result<Option<bool>> {
    let (h, data) = body.parts();
    use crate::jobs::fighter::{
        brawler::TAUNT,
        grappler::strikes::NECK,
        throw::holds::{SPIKE, SPIRE},
    };
    let skill = i32::from(h.skill);
    if matches!(
        h.skill,
        PlayerCharacter::DISPEL_EFFECT | PlayerCharacter::DARK_MOON_EFFECT
    ) || skill == TAUNT
    {
        let targets = SkillTargetPacket::decode_body(body)?;
        let Some(actor) = recipient(h.identity) else {
            return Ok(Some(false));
        };
        return actor.receive_skill_targets(targets).map(Some);
    }
    // 其余 74 号载荷由不动明王阵严格检查，错误长度也不能误交给吸收或回血。
    if h.skill == dnf_protocol::peer::WaveSpinEffect::SKILL && data.len() != 8 {
        return Ok(None);
    }
    match data.len() {
        8 if h.skill == PlayerCharacter::CONTRITION_EFFECT => {
            deliver(h.with_data(data.try_into()?), recipient, |p, packet| {
                Ok(p.receive_contrition(packet))
            })
        }
        5 if matches!(skill, SPIRE | SPIKE) => {
            deliver(h.with_data(data.try_into()?), recipient, |p, packet| {
                Ok(p.receive_fighter_grab(packet))
            })
        }
        10 if h.skill == PlayerCharacter::CHASER_EFFECT => deliver(
            h.with_data(data.try_into()?),
            recipient,
            PlayerCharacter::receive_chaser_effect,
        ),
        10 if skill == NECK => deliver(h.with_data(data.try_into()?), recipient, |p, packet| {
            Ok(p.receive_neck(packet))
        }),
        10 => {
            if h.identity != owner {
                return Ok(Some(false));
            }
            deliver(h.with_data(data.try_into()?), recipient, |p, packet| {
                Ok(p.receive_frenzy_heal(packet))
            })
        }
        6 => deliver(h.with_data(data.try_into()?), recipient, |p, packet| {
            Ok(p.receive_absorption(packet))
        }),
        _ => Ok(None),
    }
}
