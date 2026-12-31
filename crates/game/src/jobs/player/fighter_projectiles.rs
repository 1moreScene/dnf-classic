//! 15h 的两个来源均要求本地已登记的来源角色、原席位网络域及尚未使用的物件号。
use crate::global::object::IsMyControlObject;
use super::PlayerCharacter;
#[cfg(test)]
mod tests;
use crate::jobs::fighter::nen_aura::{NEN_GUARD, SPIRAL_NEN};
use crate::jobs::fighter::projectiles::{ENERGY_BALL, THROW_SAND};
use crate::jobs::fighter::strongest::STAMP;
use anyhow::Result;
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};

impl PlayerCharacter {
    /// 6E1884、650CD7 取当前活动龙头的实时位置。移除后由相机保存最后一帧供回程使用。
    pub fn lightning_dragon_position(&self) -> Option<[i32; 3]> {
        self.fighter.as_ref()?;
        self.objects
            .instances
            .iter()
            .find(|o| !o.dead && o.definition.index == 21041)
            .map(|o| o.position())
    }
    /// 6D9B50 在公共准备段自动出手之前采样本次施法的全组按键。额外消费只在控制端发生一次。
    pub(super) fn advance_nen_attack(
        &mut self,
        held: &std::collections::BTreeSet<i32>,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        use crate::character::{
            skill_control::{PlayerSkillControl, PlayerSkillInput},
            skill_use::SkillUseOptions,
        };
        let Some(f) = self.fighter.as_mut() else {
            return Ok(());
        };
        let nen = &mut f.projectiles.nen;
        let r = &mut self.runtime;
        let mut down = false;
        if nen.check_input(r) {
            let ready = r.casting.is_some_and(|c| c.getThrowChargeTime() >= 0);
            let mut overstrain = None;
            let mut check=|skills:&crate::skill::SkillCollection,id,env:&mut crate::character::player_skill_environment::PlayerSkillEnvironment| {
                overstrain=crate::jobs::fighter::brawler::overstrain(skills,id,env,&mut r.damage);
                overstrain.is_none()
            };
            let mut input = PlayerSkillControl {
                after_use: Some(&mut check),
                input: &mut r.skill_input,
                skills: &mut r.skills,
                checker: &r.checker,
                usage: &mut self.usage,
                environment: &mut self.skill_environment,
            };
            down = nen.keys.held(&input, held, &r.resources);
            if down
                && ready
                && input.use_skill(
                    78,
                    SkillUseOptions {
                        show_alerts: false,
                        ..SkillUseOptions::STANDARD
                    },
                )?
            {
                nen.begin_charge(r, &mut self.effects, &mut self.skill_environment.modifier)?;
            }
            if let Some(level) = overstrain {
                return crate::jobs::fighter::brawler::stun(self, level);
            }
        }
        nen.advance_charge(r, &mut self.effects, down)?;
        nen.advance_dragon(
            r,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            map,
            self.particles.quality,
        )
    }

    /// 4F8E50 本地已经回调过 78。发布时仅取出本帧的零字节技能通知。
    pub(crate) fn take_nen_effect(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<0>> {
        self.fighter.as_mut()?.projectiles.nen.notice.take()
    }

    /// 945D8B 验证来源后调用 6E25AB。观察端不消耗、不读本地按键。
    pub fn receive_nen_effect(
        &mut self,
        p: dnf_protocol::peer::SkillEffectPacket<0>,
    ) -> Result<bool> {
        if IsMyControlObject(&self.runtime)
            || Some(p.identity) != self.runtime.network_identity
            || i32::from(p.skill) != crate::jobs::fighter::nen_attack::NEN_CANNON
        {
            return Ok(false);
        }
        let Some(f) = self.fighter.as_mut() else {
            return Ok(false);
        };
        f.projectiles.nen.begin_charge(
            &mut self.runtime,
            &mut self.effects,
            &mut self.skill_environment.modifier,
        )
    }

    /// 944CEE 根据 OBJ 号确定附加数据宽度。龙身、龙尾绑定龙头，其余对象直接绑定角色。
    pub fn receive_nen_object(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let h = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        let owner = if matches!(h.index, 21042 | 21043) {
            if h.owner.is_none()
                || !self
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.peer_id == h.owner && !o.dead && o.definition.index == 21041)
            {
                return Ok(false);
            }
            self.runtime.network_identity
        } else {
            h.owner
        };
        if h.moving
            || h.secondary != [u16::MAX, 0]
            || !self.accepts_fighter_projectile(owner, h.identity, seat)
        {
            return Ok(false);
        }
        let Some(f) = self.fighter.as_mut() else {
            return Ok(false);
        };
        let (p, data) = match h.index {
            21005 => stationary_data::<0>(body)?,
            21006 | 21042 | 21043 => stationary_data::<10>(body)?,
            21041 => stationary_data::<9>(body)?,
            _ => return Ok(false),
        };
        f.projectiles.nen.spawn(
            &mut self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
            Some(&data),
            self.particles.quality as usize,
        )
    }
    /// 4FA610 的对象走完整运动块，不能按无附加参数的直线子弹解析。
    pub fn fighter_moving(index: u16) -> bool {
        matches!(
            index,
            ENERGY_BALL | SPIRAL_NEN | 21020 | crate::jobs::fighter::brawler_venom::JUNK_OBJECT
        )
    }

    /// 93B820 角色受击发射，先复核全批的网络号及归属，单独的 15h 也走相同入口。
    pub fn receive_fighter_burst(
        &mut self,
        batch: Vec<PassiveObjectPacket<ParticleMovement>>,
        seat: u8,
    ) -> Result<bool> {
        let mut seen = std::collections::BTreeSet::new();
        if batch.iter().any(|p| {
            p.index != 21020
                || !seen.insert(p.identity)
                || !self.accepts_fighter_projectile(Some(p.owner), p.identity, seat)
        }) {
            return Ok(false);
        }
        crate::jobs::fighter::brawler::receive_blood(self, batch)
    }

    /// 944CEE 以原 OBJ 编号区分十八字节范围、二字节爆炸及零字节毒雷。
    pub fn receive_venom_object(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        use crate::jobs::fighter::brawler_venom::{AREA, BLAST, VENOM};
        let h = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        if h.moving
            || h.secondary != [u16::MAX, 0]
            || !self.accepts_fighter_projectile(h.owner, h.identity, seat)
        {
            return Ok(false);
        }
        let Some(f) = self.fighter.as_mut() else {
            return Ok(false);
        };
        let (p, data) = match h.index {
            AREA => stationary_data::<18>(body)?,
            BLAST => stationary_data::<2>(body)?,
            VENOM => stationary_data::<0>(body)?,
            _ => return Ok(false),
        };
        f.venom.receive(
            &mut self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
            &data,
        )
    }

    /// 4FA3A0 的抛沙不带附加数据，创建参数为真实学习等级。
    pub fn fighter_stationary(index: u16) -> bool {
        matches!(index, THROW_SAND | NEN_GUARD | STAMP)
    }

    /// 51CC50 按二元组区分来源和物件，拒绝冲突、重复创建与反向发送。
    fn accepts_fighter_projectile(&self, owner: Option<[u16; 2]>, id: [u16; 2], seat: u8) -> bool {
        !IsMyControlObject(&self.runtime)
            && owner.is_some()
            && owner == self.runtime.network_identity
            && id[0] == passive_network(seat)
            && id[1] != u16::MAX
            && Some(id) != owner
            && !self.objects.instances.iter().any(|o| o.peer_id == Some(id))
    }

    /// 原 94500B 从当前来源安装同一份念气波字节，不重新模拟出手。
    pub fn receive_fighter_moving(
        &mut self,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        if p.index == 21020 {
            return self.receive_fighter_burst(vec![p], seat);
        }
        if !Self::fighter_moving(p.index)
            || !self.accepts_fighter_projectile(Some(p.owner), p.identity, seat)
        {
            return Ok(false);
        }
        if p.index == crate::jobs::fighter::brawler_venom::JUNK_OBJECT {
            let Some(f) = self.fighter.as_mut() else {
                return Ok(false);
            };
            return f.venom.receive_moving(
                &self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                p,
            );
        }
        if p.index == SPIRAL_NEN {
            let Some(f) = &mut self.fighter else {
                return Ok(false);
            };
            return f.aura.receive_spiral(
                &mut self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                p,
            );
        }
        let Some(f) = &mut self.fighter else {
            return Ok(false);
        };
        f.projectiles.receive_energy(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
        )
    }

    /// 玩家和 APC 均走 656DB0 的同一来源绑定，使用观察端已有的技能修正。
    pub fn receive_fighter_stationary(
        &mut self,
        p: StationaryObjectPacket<0>,
        seat: u8,
    ) -> Result<bool> {
        if !Self::fighter_stationary(p.index)
            || !self.accepts_fighter_projectile(p.owner, p.identity, seat)
        {
            return Ok(false);
        }
        if p.index == STAMP {
            let Some(f) = &mut self.fighter else {
                return Ok(false);
            };
            return f
                .strongest
                .receive_stamp(&self.runtime, &mut self.objects, p);
        }
        if p.index == NEN_GUARD {
            let Some(f) = &mut self.fighter else {
                return Ok(false);
            };
            return f.aura.spawn_guard(
                &mut self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                p,
            );
        }
        let Some(f) = &self.fighter else {
            return Ok(false);
        };
        f.projectiles.spawn_sand(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            p,
            true,
        )
    }
}

/// 4FA3A0 将固定头部与对象特有数据分别交给注册器和角色回调。
fn stationary_data<const N: usize>(body: &[u8]) -> Result<(StationaryObjectPacket<0>, Vec<u8>)> {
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
