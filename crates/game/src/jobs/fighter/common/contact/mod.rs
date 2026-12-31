//! 94500B 的定点创建沿用角色持有的职业执行器。怪物无附加区的同类物件仍由怪物入口处理。
use crate::jobs::player::PlayerCharacter;
use anyhow::Result;
use dnf_protocol::peer::StationaryObjectPacket;

impl PlayerCharacter {
    /// 收到并校验施放者的位置后，仅同步仍在地面准备阶段的起点。
    pub(crate) fn sync_strike_origin(&mut self) {
        if let Some(fighter) = self.profession.fighter_mut() {
            fighter.strikes.sync_earth_origin(&self.runtime);
        }
    }

    /// 6E49C6、6E4A7F 的两个物件分配独立身份，同一落地阶段分别只接受一次。
    pub fn receive_earth_break(
        &mut self,
        packet: StationaryObjectPacket<9>,
        seat: u8,
    ) -> Result<bool> {
        let Some(fighter) = self.profession.fighter_mut() else {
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

impl PlayerCharacter {
    /// +268 在本体回调后执行。折颈排除 STUCK，街霸的三个后续阶段保留原 STUCK 位。
    pub(crate) fn fighter_body_contact(
        &mut self,
        target: &mut (impl crate::combat::body_contact::BodyContactTarget + ?Sized),
        bounds: crate::collision::CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        use crate::combat::target_kind::TargetKind;
        use crate::jobs::fighter::brawler_strikes::Contact;

        if !stuck && self.neck_active() {
            let t = target.body_contact();
            if let Some(id) = t.identity
                && t.hit_enabled
            {
                self.neck_contact(
                    id,
                    t.position,
                    t.height,
                    t.kind,
                    t.fixture,
                    t.hurt(),
                    t.facing,
                    t.damage,
                )?;
            }
        }
        if !self.brawler_striking() {
            return Ok(());
        }
        // 先走真实防御响应，然后再读取当前硬直与受击状态。类别二仍携带伤害百分比。
        let response = target.contact_defense(&self.runtime.resources.motions.attack)?;
        let t = target.body_contact();
        let kind = if t.kind == TargetKind::Champion && t.armor {
            TargetKind::HumanArmor
        } else {
            t.kind
        };
        self.brawler_contact(
            bounds,
            stuck,
            response.damage_percent,
            Some(Contact {
                kind,
                can_pull: !t.fixture,
                accepts: t.hit_enabled && response.permits_contact_reaction(),
                x: t.position[0],
                facing: t.facing,
                damage: t.damage,
            }),
        )
    }
}
