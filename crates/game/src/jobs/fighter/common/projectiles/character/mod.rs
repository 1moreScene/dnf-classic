//! 15h 的两个来源均要求本地已登记的来源角色、原席位网络域及尚未使用的物件号。
use super::PlayerCharacter;
use crate::jobs::fighter::Fighter;
#[cfg(test)]
#[path = "character_test.rs"]
mod tests;
use anyhow::Result;
use dnf_protocol::peer::{ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, StationaryObjectPacket};

impl PlayerCharacter {
    /// 由职业返回当前镜头跟随的活动龙头。
    pub fn lightning_dragon_position(&self) -> Option<[i32; 3]> {
        self.profession.fighter()?.lightning_dragon_position(&self.objects)
    }
    /// 6D9B50 在公共准备段自动出手之前采样本次施法的全组按键。额外消费只在控制端发生一次。
    pub(super) fn advance_nen_attack(
        &mut self,
        held: &std::collections::BTreeSet<i32>,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(());
        };
        f.projectiles.nen.onProc_EnergyBall(
            &mut self.runtime, &mut self.usage, &mut self.skill_environment,
            &mut self.effects, &mut self.objects, held, map, self.particles.quality,
        )
    }

    /// 4F8E50 本地已经回调过 78。发布时仅取出本帧的零字节技能通知。
    pub(crate) fn take_nen_effect(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<0>> {
        self.profession.fighter_mut()?.projectiles.nen.notice.take()
    }

    /// 945D8B 验证来源后调用 6E25AB。观察端不消耗、不读本地按键。
    pub fn receive_nen_effect(
        &mut self,
        p: dnf_protocol::peer::SkillEffectPacket<0>,
    ) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(false);
        };
        f.projectiles.nen.onChangeSkillEffect_EnergyBall(
            &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, p,
        )
    }

    /// 944CEE 根据 OBJ 号确定附加数据宽度。龙身、龙尾绑定龙头，其余对象直接绑定角色。
    pub fn receive_nen_object(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let h = PassiveObjectHeader::decode(body)?;
        let Some(f) = self.profession.fighter_mut() else { return Ok(false) };
        f.receive_nen_object(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            h, body, seat, self.particles.quality)
    }

    /// 4FA610 的对象走完整运动块，不能按无附加参数的直线子弹解析。
    pub fn fighter_moving(index: u16) -> bool {
        Fighter::moving(index)
    }

    /// 93B820 角色受击发射，先复核全批的网络号及归属，单独的 15h 也走相同入口。
    pub fn receive_fighter_burst(
        &mut self,
        batch: Vec<PassiveObjectPacket<ParticleMovement>>,
        seat: u8,
    ) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else { return Ok(false) };
        f.receive_fighter_burst(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            batch, seat)
    }

    /// 944CEE 以原 OBJ 编号区分十八字节范围、二字节爆炸及零字节毒雷。
    pub fn receive_venom_object(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let h = PassiveObjectHeader::decode(body)?;
        let Some(f) = self.profession.fighter_mut() else { return Ok(false) };
        f.receive_venom_object(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            h, body, seat)
    }

    /// 4FA3A0 的抛沙不带附加数据，创建参数为真实学习等级。
    pub fn fighter_stationary(index: u16) -> bool {
        Fighter::stationary(index)
    }

    /// 原 94500B 从当前来源安装同一份念气波字节，不重新模拟出手。
    pub fn receive_fighter_moving(
        &mut self,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else { return Ok(false) };
        f.receive_fighter_moving(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            p, seat)
    }

    /// 玩家和 APC 均走 656DB0 的同一来源绑定，使用观察端已有的技能修正。
    pub fn receive_fighter_stationary(
        &mut self,
        p: StationaryObjectPacket<0>,
        seat: u8,
    ) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else { return Ok(false) };
        f.receive_fighter_stationary(&mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            p, seat)
    }
}

#[cfg(test)]
include!("character_support_test.rs");
