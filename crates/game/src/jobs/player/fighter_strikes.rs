//! 94500B 的定点创建沿用角色持有的职业执行器。怪物无附加区的同类物件仍由怪物入口处理。
use super::PlayerCharacter;
use anyhow::Result;
use dnf_protocol::peer::StationaryObjectPacket;

impl PlayerCharacter {
    /// 收到并校验施放者的位置后，仅同步仍在地面准备阶段的起点。
    pub(crate) fn sync_strike_origin(&mut self) {
        if let Some(fighter) = &mut self.fighter {
            fighter.strikes.sync_earth_origin(&self.runtime);
        }
    }

    /// 6E49C6、6E4A7F 的两个物件分配独立身份，同一落地阶段分别只接受一次。
    pub fn receive_earth_break(
        &mut self,
        packet: StationaryObjectPacket<9>,
        seat: u8,
    ) -> Result<bool> {
        let Some(fighter) = &mut self.fighter else {
            return Ok(false);
        };
        fighter.strikes.receive(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            packet,
            seat,
        )
    }
}
