//! 6E5EFB…6E61C8 背摔落地后的雷霆背摔。冲击波和落雷分别提交 15h，后者保留直接接触。
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetLevelData, GetPower, GetSkill, GetSkillLevel};
use super::*;
use crate::{
    character::player_skill_environment::PlayerSkillEnvironment, combat::mp::MpState,
    passive_object::CNTemporaryHitData,
};

use crate::jobs::constants::fighter::THUNDER_SUPLEX as SKILL;
pub(super) const OBJECT: u16 = 21011;

/// 6E602D 仅概率乘以十分之一，技能等级、时长及感电伤害按浮点逐项写入。
fn parameters(
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    world: &ObjectWorld,
) -> (i32, [f32; 4]) {
    let s = &r.skills.skills[&SKILL];
    let mut values =
        std::array::from_fn(|i| GetLevelData(s, i as i32 + 1, s.level, Some(modifier)) as f32);
    values[0] *= 0.1;
    let fixed = GetPower(s, 0, Some(modifier));
    (
        super::super::nen_aura::spiral_bonus(world, r, modifier, SKILL, fixed),
        values,
    )
}

/// 6E5F94…6E6004 接触以目标脚下为原点，仅高度非零。首字节控制是否存在十八字节目标。
fn payload(key: u32, position: [i32; 3], values: [f32; 4]) -> (CNTemporaryHitData, [u8; 35]) {
    let [x, y, z] = position;
    let hit = CNTemporaryHitData {
        target: Grab::target_identity(key as i32),
        contact: CollisionBox::from_bounds([x, y, z, 0, 0, 30]),
        reaction: true,
    };
    let mut bytes = [0; 35];
    bytes[0] = 1;
    bytes[1..19].copy_from_slice(&hit.encode());
    for (chunk, v) in bytes[19..].chunks_exact_mut(4).zip(values) {
        chunk.copy_from_slice(&v.to_le_bytes());
    }
    (hit, bytes)
}

impl Suplex {
    /// 6BF0E0 把指定目标交公共命中，继续使用落雷的动画框、抖动、雷声和销毁时钟。
    fn spawn_thunder(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<35>,
        contact: &CNTemporaryHitData,
        values: [f32; 4],
    ) -> Result<()> {
        let binding = (!IsMyControlObject(r)).then_some((p.identity[0], Some(p.identity[1])));
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.thunder.clone(),
                level: p.parameter,
                master: p.owner.map(crate::action::Key::Character),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            r.resources.now_ms,
            binding,
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNThunderBolt")?;
        o.bind_initial_contact(contact, IsMyControlObject(r));
        let slot = &mut o
            .attack
            .as_mut()
            .context("missing ThunderBolt ATK")?
            .active_status[0];
        slot.probability = values[0];
        slot.level = values[1] as i32;
        slot.duration = values[2] as i32;
        slot.parameters = vec![values[3] as i32];
        if IsMyControlObject(r) && p.owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner: p.owner,
                    identity: p.identity,
                    index: p.index,
                    parameter: p.parameter,
                    direction: p.direction,
                    position: p.position,
                    data: [],
                },
                p.data.to_vec(),
            )));
        }
        self.thunder_issued = true;
        Ok(())
    }

    /// 6E5F0D、6E619F 两次调用 5631F0，以当前装备和释放者实际 MP 独立结算落雷。
    pub(super) fn strike_thunder(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        mp: &mut MpState,
        world: &mut ObjectWorld,
        key: u32,
        right: bool,
    ) -> Result<()> {
        let Some(s) = GetSkill(&r.skills, SKILL).filter(|s| s.level > 0) else {
            return Ok(());
        };
        if self.thunder_issued
            || !IsMyControlObject(r)
            || mp.value < s.mp_cost(-1, Some(&mut env.owner()))?
        {
            return Ok(());
        }
        let Some(position) = self.follow(r, key, 0) else {
            return Ok(());
        };
        let (damage, values) = parameters(r, &mut env.modifier, world);
        let (contact, data) = payload(key, position, values);
        let p = StationaryObjectPacket {
            owner: r.network_identity,
            identity: [u16::MAX; 2],
            index: OBJECT,
            parameter: damage,
            direction: right.into(),
            position: position.map(|v| v as i16),
            data,
        };
        self.spawn_thunder(r, world, p, &contact, values)?;
        let cost = s.mp_cost(-1, Some(&mut env.owner()))?;
        mp.sendSetMpPacket(mp.value - cost, true, env)?;
        Ok(())
    }

    /// 15h 在同次背摔的冲击波之后消费一次，核对受体、位置、四列感电和当前环绕加成。
    pub(super) fn receive_thunder<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        let Phase::Held {
            target: Some(key),
            spawned: true,
            facing,
            ..
        } = self.phase
        else {
            return Ok(false);
        };
        if self.thunder_issued
            || IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || GetSkillLevel(&r.skills, SKILL) <= 0
            || !p.direction.horizontal()
            || p.direction.initial_right() != (facing == MovementDirection::Right)
        {
            return Ok(false);
        }
        let (damage, values) = parameters(r, modifier, world);
        let (hit, data) = payload(key, p.position.map(i32::from), values);
        if damage != p.parameter || data.as_slice() != p.data.as_slice() {
            return Ok(false);
        }
        self.spawn_thunder(
            r,
            world,
            StationaryObjectPacket {
                owner: p.owner,
                identity: p.identity,
                index: p.index,
                parameter: p.parameter,
                direction: p.direction,
                position: p.position,
                data,
            },
            &hit,
            values,
        )?;
        Ok(true)
    }
}
