//! 格斗家物件的 15h 接收。公共房间保留来源登记，职业在创建前检查网络域和物件参数。
use super::{
    Fighter,
    brawler::BLOOD_OBJECT,
    brawler_venom::{AREA, BLAST, JUNK_OBJECT, VENOM},
    nen_attack::{
        FIELD, ROAR,
        dragon::{BODY, HEAD, TAIL},
    },
    nen_aura::{NEN_GUARD, SPIRAL_NEN},
    projectiles::{ENERGY_BALL, THROW_SAND},
    strongest::STAMP,
    throw::holds::BODY_OBJECT,
};
use crate::{
    character::runtime::CharacterRuntime, global::object::IsMyControlObject,
    passive_object::ObjectWorld, skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, StationaryObjectPacket,
    passive_network,
};

/// 51CC50 按二元组区分来源和物件，拒绝冲突、重复创建与反向发送。
fn accepts(
    r: &CharacterRuntime,
    world: &ObjectWorld,
    owner: Option<[u16; 2]>,
    id: [u16; 2],
    seat: u8,
) -> bool {
    !IsMyControlObject(r)
        && owner.is_some()
        && owner == r.network_identity
        && id[0] == passive_network(seat)
        && id[1] != u16::MAX
        && Some(id) != owner
        && !world.instances.iter().any(|o| o.peer_id == Some(id))
}

impl Fighter {
    /// 6E1884、650CD7 仅当前活动龙头提供镜头位置，返回时由相机保留最后采样。
    pub(in crate::jobs) fn lightning_dragon_position(
        &self,
        world: &ObjectWorld,
    ) -> Option<[i32; 3]> {
        world
            .instances
            .iter()
            .find(|o| !o.dead && o.definition.index == u32::from(HEAD))
            .map(|o| o.position())
    }

    /// 4FA610 的对象走完整运动块，不能按无附加参数的直线子弹解析。
    pub(in crate::jobs) fn moving(index: u16) -> bool {
        matches!(index, ENERGY_BALL | SPIRAL_NEN | BLOOD_OBJECT | JUNK_OBJECT)
    }

    /// 4FA3A0 的抛沙、念气罩和踏地物件走相同零字节附加数据入口。
    pub(in crate::jobs) fn stationary(index: u16) -> bool {
        matches!(index, THROW_SAND | NEN_GUARD | STAMP)
    }

    /// 944CEE 龙身、龙尾使用房间已登记的龙头，其余对象直接检查施放者。
    pub(in crate::jobs) fn receive_nen_object(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
        quality: usize,
    ) -> Result<bool> {
        let owner = if matches!(h.index, BODY | TAIL) {
            if h.owner.is_none()
                || !world.instances.iter().any(|o| {
                    o.peer_id == h.owner && !o.dead && o.definition.index == u32::from(HEAD)
                })
            {
                return Ok(false);
            }
            r.network_identity
        } else {
            h.owner
        };
        if h.moving || h.secondary != [u16::MAX, 0] || !accepts(r, world, owner, h.identity, seat) {
            return Ok(false);
        }
        let (packet, data) = match h.index {
            ROAR => stationary_data::<0>(body)?,
            FIELD | BODY | TAIL => stationary_data::<10>(body)?,
            HEAD => stationary_data::<9>(body)?,
            _ => return Ok(false),
        };
        self.projectiles
            .nen
            .spawn(r, world, m, packet, Some(&data), quality)
    }

    /// 93B820 先复核全批的网络号及归属，再检查粒子数据和受击者。
    pub(in crate::jobs) fn receive_fighter_burst(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        batch: Vec<PassiveObjectPacket<ParticleMovement>>,
        seat: u8,
    ) -> Result<bool> {
        let mut seen = std::collections::BTreeSet::new();
        if batch.iter().any(|p| {
            p.index != BLOOD_OBJECT
                || !seen.insert(p.identity)
                || !accepts(r, world, Some(p.owner), p.identity, seat)
        }) {
            return Ok(false);
        }
        self.blood.receive_blood(r, m, world, batch)
    }

    /// 944CEE 以原 OBJ 编号区分十八字节范围、二字节爆炸及零字节毒雷。
    pub(in crate::jobs) fn receive_venom_object(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
    ) -> Result<bool> {
        if h.moving || h.secondary != [u16::MAX, 0] || !accepts(r, world, h.owner, h.identity, seat)
        {
            return Ok(false);
        }
        let (packet, data) = match h.index {
            AREA => stationary_data::<18>(body)?,
            BLAST => stationary_data::<2>(body)?,
            VENOM => stationary_data::<0>(body)?,
            _ => return Ok(false),
        };
        self.venom.receive(r, world, m, packet, &data)
    }

    /// 94500B 按当前来源消费运动块，不重新模拟出手。单独的猛毒之血仍复用批量检查。
    pub(in crate::jobs) fn receive_fighter_moving(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        if p.index == BLOOD_OBJECT {
            return self.receive_fighter_burst(r, world, m, vec![p], seat);
        }
        if !accepts(r, world, Some(p.owner), p.identity, seat) {
            return Ok(false);
        }
        match p.index {
            JUNK_OBJECT => self.venom.receive_moving(r, world, m, p),
            SPIRAL_NEN => self.aura.receive_spiral(r, world, m, p),
            ENERGY_BALL => self.projectiles.receive_energy(r, world, m, p),
            _ => Ok(false),
        }
    }

    /// 玩家和 APC 均走 656DB0 的同一来源绑定，使用观察端已有的技能修正。
    pub(in crate::jobs) fn receive_fighter_stationary(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        seat: u8,
    ) -> Result<bool> {
        if !accepts(r, world, p.owner, p.identity, seat) {
            return Ok(false);
        }
        match p.index {
            STAMP => self.strongest.receive_stamp(r, world, p),
            NEN_GUARD => self.aura.spawn_guard(r, world, m, p),
            THROW_SAND => self.projectiles.spawn_sand(r, world, m, p, true),
            _ => Ok(false),
        }
    }

    /// 公共入口已经确认发送席和编号。野蛮冲撞验证本次身体伤害后才核销目标。
    pub(in crate::jobs) fn receive_skill_object<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        match p.index {
            BODY_OBJECT if N == 4 => {
                if IsMyControlObject(r)
                    || r.hp.dead
                    || p.owner.is_none()
                    || p.owner != r.network_identity
                    || p.direction != dnf_protocol::peer::ObjectDirection::Neutral
                {
                    return Ok(false);
                }
                let key = p.parameter as u32;
                let Some(&damage) = self.grappler.bodies.get(&key) else {
                    return Ok(false);
                };
                if p.data.as_slice() != damage.to_le_bytes() {
                    return Ok(false);
                }
                self.suplex
                    .holds
                    .tackle_body(r, world, key, damage, Some(p.identity))?;
                self.grappler.bodies.remove(&key);
                Ok(true)
            }
            super::brawler_strikes::BRICK_SUB => self.brawler_strikes.receive(r, world, p),
            super::nen_flower::BLAST => self.flower.receive(r, m, world, p),
            _ => self.suplex.receive(r, m, world, p),
        }
    }
}

/// 4FA3A0 将固定头部与对象特有数据分别交给注册器和角色回调。
pub(in crate::jobs) fn stationary_data<const N: usize>(
    body: &[u8],
) -> Result<(StationaryObjectPacket<0>, Vec<u8>)> {
    let StationaryObjectPacket {
        owner,
        identity,
        index,
        parameter,
        direction,
        position,
        data,
    } = StationaryObjectPacket::<N>::decode_body(body)?;
    Ok((
        StationaryObjectPacket {
            owner,
            identity,
            index,
            parameter,
            direction,
            position,
            data: [],
        },
        data.to_vec(),
    ))
}
