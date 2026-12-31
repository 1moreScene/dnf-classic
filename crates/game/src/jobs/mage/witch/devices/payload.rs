//! 4FA3A0 的构造参数和附加区分别传递。每次创建都从当前技能表读取。
use crate::jobs::constants::mage as skill_id;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use super::*;
use crate::jobs::mage::spells::Spells;
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

/// 85 至 88 的等级列在学会后才覆盖无亲和的初始值。
pub(super) fn affinity(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    id: i32,
    col: i32,
    default: i32,
) -> i32 {
    GetSkill(&r.skills, id)
        .filter(|s| s.level > 0)
        .map_or(default, |s| GetLevelData(s, col, s.level, Some(m)))
}

/// 74BC31、753397、74BDF0、74CB5E 和 72EB47 产生的数据由本机对象及观察席共用。
pub(super) fn parameters(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    index: u16,
    grade: i32,
) -> Result<(i32, Vec<u8>)> {
    ensure!((0..=2).contains(&grade), "invalid experiment grade");
    let id = match index {
        ANTI_GRAVITY_STARTER | 23050 => skill_id::ANTI_GRAVITY_STARTER,
        23051..=23053 => skill_id::MEGA_DRILL,
        FLUORE_COLLIDER | 23055 => skill_id::FLUORE_COLLIDER,
        HEATING_FURNACE | 23057 | 23061 => skill_id::HEATING_FURNACE,
        FLUORE_RASA..=FUSION_END => skill_id::FUSION_CRAFT,
        _ => anyhow::bail!("unknown device"),
    };
    let s = GetSkill(&r.skills, id)
        .filter(|v| v.level > 0)
        .context("device skill missing")?;
    let l = |i, m: &mut SkillModifierChain| GetLevelData(s, i, s.level, Some(m));
    let a = |i, m: &mut SkillModifierChain| GetIntData(s, i, Some(m));
    let mut data = vec![];
    let param = match index {
        ANTI_GRAVITY_STARTER => {
            data.extend((affinity(r, m, skill_id::FRIENDLY_BLACK_CAT, 14, 100) as u16).to_le_bytes());
            grade
        }
        23050 => {
            data.extend(180u16.to_le_bytes());
            GetPower(s, 3, Some(m))
        }
        23051 => {
            data.extend(150u16.to_le_bytes());
            GetPower(s, 5, Some(m))
        }
        MEGA_DRILL => {
            data.extend(GetPower(s, 4, Some(m)).to_le_bytes());
            data.extend(l(0, m).wrapping_add(affinity(r, m, skill_id::FRIENDLY_JACK_FROST, 8, 0)).to_le_bytes());
            grade
        }
        23053 => GetPower(s, 4, Some(m)),
        FLUORE_COLLIDER => {
            data.extend(l(0, m).to_le_bytes());
            for value in [
                a(6, m),
                a(7, m),
                a(8, m).wrapping_add(affinity(r, m, skill_id::FRIENDLY_FLUORESCENT, 12, 0)) / 2,
                a(9, m),
                a(10, m).wrapping_add(affinity(r, m, skill_id::FRIENDLY_FLUORESCENT, 13, 0)),
                a(11, m).wrapping_add(affinity(r, m, skill_id::FRIENDLY_FLUORESCENT, 14, 0)),
                a(12, m) / 2,
                a(13, m),
            ] {
                data.extend((value as u16).to_le_bytes());
            }
            data.push(a(15, m) as u8);
            data.extend(l(1, m).to_le_bytes());
            data.extend(GetPower(s, 2 + grade, Some(m)).to_le_bytes());
            data.extend(GetPower(s, 5, Some(m)).to_le_bytes());
            if grade == 2 {
                data.extend(((f64::from(l(6, m)) * f64::from(0.1_f32)) as f32).to_le_bytes());
                data.push(l(7, m) as u8);
                data.extend(l(8, m).to_le_bytes());
                data.extend(l(9, m).to_le_bytes());
            }
            grade
        }
        23055 => {
            data.extend(150u16.to_le_bytes());
            GetPower(s, 5, Some(m))
        }
        HEATING_FURNACE => {
            data.push(grade as u8);
            data.extend(
                l(0, m)
                    .wrapping_add(affinity(r, m, skill_id::FRIENDLY_JOL, 13, 0))
                    .to_le_bytes(),
            );
            data.extend((GetPower(s, 6, Some(m)) as u16).to_le_bytes());
            data.push(a(14, m) as u8);
            grade
        }
        23057 | 23061 => {
            data.extend((a(13, m) as u16).to_le_bytes());
            GetPower(s, if grade == 2 { 5 } else { 1 }, Some(m))
        }
        FLUORE_RASA => {
            for col in [1, 2] {
                data.extend((a(col, m) as u16).to_le_bytes());
            }
            data.extend(((f64::from(l(1, m)) * f64::from(0.1_f32)) as f32).to_le_bytes());
            data.extend((l(2, m) as u16).to_le_bytes());
            data.extend(l(3, m).to_le_bytes());
            GetPower(s, 0, Some(m))
        }
        LANTERN_FACTORY | FROST_SPIN_MACHINE => {
            let col = if index == LANTERN_FACTORY { 3 } else { 7 };
            data.extend((a(col + 1, m) as u16).to_le_bytes());
            a(col, m)
        }
        23064 => anyhow::bail!("LanternRunner explosion requires a monster owner"),
        FROST_SPIN => {
            data.push(grade as u8);
            GetPower(s, 6, Some(m))
        }
        FUSION_END => GetPower(s, 7, Some(m)),
        _ => unreachable!(),
    };
    Ok((param, data))
}

impl Devices {
    /// 4FA3A0 只在控制席创建。接收席保留同一个模板并等待 15h。
    pub(super) fn create(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        index: u16,
        pos: [i32; 3],
        right: bool,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let Some(t) = self.templates.get(&index) else {
            anyhow::bail!("missing device template {index}")
        };
        let (param, data) = parameters(r, m, index, self.grade)?;
        Spells::stationary(t, r, w, param, pos, right.into(), &data, m, None)
    }

    /// 94500B 按类型校验完整长度、施放者、控制席、技能等级及已传达的档位，拒收重复身份。
    pub(in crate::jobs) fn receive<const N: usize>(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if (23057..=23061).contains(&p.index) {
            return self.furnace_receive(r, m, w, p, seat);
        }
        let Some(t) = self.templates.get(&p.index) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.owner == Some(p.identity)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || !w.permits_creation(
                p.owner.map(crate::action::Key::Character),
                u32::from(p.index),
            )
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        if matches!(p.index, ANTI_GRAVITY_STARTER | MEGA_DRILL | FLUORE_COLLIDER | HEATING_FURNACE) && self.grade != p.parameter {
            return Ok(false);
        }
        let Ok((param, data)) = parameters(r, m, p.index, self.grade) else {
            return Ok(false);
        };
        if param != p.parameter || data.as_slice() != p.data {
            return Ok(false);
        }
        Spells::stationary(
            t,
            r,
            w,
            param,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            m,
            Some(p.identity),
        )?;
        Ok(true)
    }
}
