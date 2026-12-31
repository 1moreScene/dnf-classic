//! 944F0D、94500B 由已确认的角色或 APC 接收自身物件。None 才能继续检查 KEY 或 STK。
use super::PlayerCharacter;
pub use crate::jobs::priest::crusader::attacks::SPEAR_OF_VICTORY;
use crate::jobs::{gunner, mage};
use crate::passive_object::mechanic_gseries::CORONA_BULLET;
use anyhow::Result;
use dnf_protocol::peer::{
    APC_NETWORK, ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, StationaryObjectPacket,
};

impl PlayerCharacter {
    /// 944F0D 在分派前给有附加区的运动物件保留完整 PTL。跟随念气珠先查第二归属，
    /// 其余必须没有第二归属。魔法师在此仅放行 111h 来源，不能据此推定已找到 APC。
    pub fn accepts_moving_payload(header: &PassiveObjectHeader, body: &[u8]) -> Result<bool> {
        let index = header.index;
        if Self::fighter_following(index, header.owner, header.secondary) {
            return Ok(true);
        }
        if header.secondary != [u16::MAX, 0] {
            return Ok(false);
        }
        // 764543 的胜利之矛有十一字节附加区，6FED30 的手雷和 G 系射击也不能退回直线弹。
        Ok(crate::jobs::swordman::moving_mastery_object(index)
            || u32::from(index) == CORONA_BULLET
            || index == SPEAR_OF_VICTORY
            || Self::fighter_moving(index)
            || Self::napalm_moving(index)
            || Self::grenade_moving(index)
            || (header.owner.is_some_and(|id| id[0] == APC_NETWORK) && mage::moving_spell_object(index))
            || PassiveObjectPacket::<ParticleMovement>::decode_particle(body)?.data.is_empty())
    }

    /// 66F0AA 等专业物件只在认领后取载荷，拒绝的数据不能交由普通 ACT 重试。
    pub fn receive_moving_skill(
        &mut self,
        p: &PassiveObjectPacket<ParticleMovement>,
        seat: u8,
        now: i32,
    ) -> Result<Option<bool>> {
        let accepted = match p.index {
            SPEAR_OF_VICTORY => self.receive_spear_of_victory(p.clone(), seat)?,
            index if mage::moving_spell_object(index) => {
                self.receive_mage_moving(p.clone(), seat, now)?
            }
            index if Self::fighter_moving(index) => self.receive_fighter_moving(p.clone(), seat)?,
            gunner::heavy::STEYR_SHELL => self.receive_steyr_projectile(p.clone(), seat)?,
            index if u32::from(index) == CORONA_BULLET => {
                self.receive_gseries_moving(p.clone(), seat, now)?
            }
            index if Self::napalm_moving(index) => self.receive_napalm(p.clone(), seat, now)?,
            index if Self::grenade_moving(index) => {
                self.receive_grenade_moving(p.clone(), seat, now)?
            }
            _ => return Ok(None),
        };
        Ok(Some(accepted))
    }

    /// 94500B 空附加区在普通技能之前仍须通过各自的第二归属与方向检查。
    pub fn receive_stationary_attack(
        &mut self,
        p: &StationaryObjectPacket<0>,
        seat: u8,
    ) -> Result<Option<bool>> {
        if gunner::gunner_stationary_object(p.index) {
            return self.receive_gunner_stationary(p.clone(), seat).map(Some);
        }
        if Self::fighter_stationary(p.index) {
            return self.receive_fighter_stationary(p.clone(), seat).map(Some);
        }
        Ok(None)
    }
}
