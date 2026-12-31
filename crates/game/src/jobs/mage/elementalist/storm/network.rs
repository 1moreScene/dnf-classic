//! 4FAA40 → 6CBE89 的预警和真实落雷分两次发布。其余对象按 4FA8F0 复用施法者朝向。
use crate::jobs::constants::mage as skill_id;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetSkillLevel};
use super::*;

/// 根据原有输入域验证压缩后的百分比和附加区确实来自同一次蓄力，不信任对端传入的伤害。
fn valid_data(
    r: &CharacterRuntime,
    skill: i32,
    bonus: i32,
    data: &[u8],
    modifier: &mut SkillModifierChain,
) -> Result<bool> {
    if GetSkillLevel(&r.skills, skill) <= 0 {
        return Ok(false);
    }
    let mut low = 0;
    let mut high = if skill == skill_id::WALL_OF_ICE { 0 } else { 1000 };
    while low <= high {
        let fraction = (low + high) / 2;
        let (expected, bytes) = parameters(r, skill, fraction, modifier)?;
        if expected == bonus && data == bytes {
            return Ok(true);
        }
        let larger = if expected != bonus {
            expected > bonus
        } else if skill == skill_id::ICE_FIELD && data.len() == 8 && bytes[4..6] != data[4..6] {
            u16::from_le_bytes(bytes[4..6].try_into()?) > u16::from_le_bytes(data[4..6].try_into()?)
        } else {
            fraction >= 1000
        };
        if larger {
            high = fraction - 1;
        } else {
            low = fraction + 1;
        }
    }
    Ok(false)
}

impl Spells {
    /// 角色和 APC 共用来源与席位核验。23020 只能从已确认的 48012 后继进入。
    pub(in crate::jobs::mage) fn receive_storm<const N: usize>(
        &self,
        skill: i32,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if !matches!((skill, N), (skill_id::WALL_OF_ICE, 20) | (skill_id::ICE_FIELD, 8))
            || !p.direction.horizontal()
            || IsMyControlObject(r)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
            || !valid_data(r, skill, p.parameter, &p.data, modifier)?
        {
            return Ok(false);
        }
        Self::stationary(
            &self.templates[&skill],
            r,
            world,
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            modifier,
            Some(p.identity),
        )?;
        Ok(true)
    }
}

impl Storm {
    /// 74FB7D: 只有满蓄附加十字节。预警坐标、子对象坐标、方向、速度和攻击参数逐项复核。
    pub(in crate::jobs) fn receive_warning<const N: usize>(
        &self,
        r: &CharacterRuntime,
        spells: &Spells,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        let Some(warning) = self.warning.as_ref() else {
            return Ok(false);
        };
        let Some(t) = spells.templates.get(&skill_id::THUNDER_STRIKE) else {
            return Ok(false);
        };
        if !matches!(N, 24 | 34)
            || p.index != crate::jobs::mage::spells::WARNING
            || p.parameter != 2
            || !p.direction.horizontal()
            || p.position[2] != 0
            || IsMyControlObject(r)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let bonus = i32::from_le_bytes(p.data[2..6].try_into()?);
        let speed = GetIntData(&r.skills.skills[&skill_id::THUNDER_STRIKE], 7, Some(modifier));
        let data = &p.data[24..];
        let header = WarningData {
            index: 23020,
            level: bonus,
            position: p.position,
            direction: 4,
            speed: speed.try_into()?,
        };
        if header.with_additional_data(None, data) != p.data
            || !valid_data(r, skill_id::THUNDER_STRIKE, bonus, data, modifier)?
        {
            return Ok(false);
        }
        let [x, y, z] = p.position.map(i32::from);
        warning.install_directed(
            world,
            r.network_identity,
            r.network_identity.map(crate::action::Key::Character),
            [x, y],
            [x, y, z],
            p.direction.initial_right(),
            t.definition.clone(),
            None,
            bonus,
            data.to_vec(),
            r.resources.now_ms,
            Some(p.identity),
            4,
            speed,
        )?;
        Ok(true)
    }
}
