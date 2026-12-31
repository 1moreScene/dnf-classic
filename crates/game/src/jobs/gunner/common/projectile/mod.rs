//! 枪手 15h 分派使用已有动作、射击阶段和物件工厂，拒绝的通知不占用新的物件号。
use super::{Actions, Gunner};
use crate::{
    character::runtime::CharacterRuntime,
    global::object::IsMyControlObject,
    passive_object::{ObjectFactory, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_protocol::peer::PassiveObjectPacket;

/// 94500B 普通定点物件。聚焦喷火器的第二归属由定点解码入口单独核验。
pub fn gunner_stationary_object(index:u16)->bool {
    matches!(index, super::launcher_laser::BEAM | super::heavy::FLAME_OBJECT
        | super::heavy::BOOST_OBJECT | super::punisher::SHOCK)
}

/// 94500B 两种空中机械的本体与召唤物使用不同的创建消息。
pub fn mechanic_air_object(index:u16)->bool {
    matches!(index, super::mechanic::air::DROP | super::mechanic::air::FACTORY)
}

/// 66F0AA 的子弹单独走 PTL，主件、旋翼及无人机才走定点创建。
pub fn gseries_stationary_object(index:u16)->bool {
    use crate::passive_object::mechanic_gseries::*;
    matches!(u32::from(index), CORONA_MANAGER | THUNDER_MANAGER | ROTOR | RAPTOR_MANAGER | DRONE)
}

impl Actions {
    /// 94500B 普通定点创建共用身份校验，载荷由实际职业和当前动作解释。
    pub(in crate::jobs) fn receive_gunner_stationary(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: dnf_protocol::peer::StationaryObjectPacket<0>,
        seat: u8,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || p.owner != r.network_identity
            || p.owner.is_none()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat)
            || p.identity[1] == u16::MAX
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        if p.index == super::punisher::SHOCK
            && let Some(t) = &mut self.punisher
        {
            return t.receive_shock(r, m, w, p);
        }
        if matches!(
            p.index,
            super::launcher_laser::BEAM | super::heavy::FLAME_OBJECT | super::heavy::BOOST_OBJECT
        ) && let Some(h) = &mut self.heavy
        {
            return h.receive_flame(r, m, w, &p, seat);
        }
        Ok(false)
    }

    /// 只有本次技能批准的枪口能够越出地图，觉醒走射仍受原阶段限制。
    pub(in crate::jobs) fn permits_area_emission(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        map: &crate::world::CNRDMap,
        p: &PassiveObjectPacket,
    ) -> Result<bool> {
        if IsMyControlObject(r) || r.network_identity != Some(p.owner) || !gun.supports(p.index) {
            return Ok(false);
        }
        if let Some(dance) = &self.random_shoot
            && dance.active()
        {
            return dance.permits_origin(r, m, map, p.motion.position);
        }
        let walking = self.ranger_rapid.as_ref().and_then(|s| s.walking_skill(r));
        if walking == Some(super::ranger_awakening::DESPERADO)
            && !self.desperado.as_ref().is_some_and(|s| s.can_repeat())
        {
            return Ok(false);
        }
        Ok(gun.permits_muzzle_origin(r, map, p, walking.is_some()))
    }

    /// 15h 先按踏射、乱射、觉醒、移动射击交给当前动作；剩余模板依次交给枪械、重火器和公共工厂。
    pub(in crate::jobs) fn receive_projectile(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: Option<&Gunner>,
        p: PassiveObjectPacket,
    ) -> Result<Option<PassiveObjectPacket>> {
        if let Some(gun) = gun
            && gun.supports(p.index)
        {
            if let Some(t) = &mut self.punisher
                && t.shot_target().is_some()
            {
                t.receive_bullet(r, w, m, gun, p)?;
                return Ok(None);
            }
            if let Some(dance) = &mut self.random_shoot
                && dance.active()
            {
                dance.receive(r, w, m, gun, p)?;
                return Ok(None);
            }
            if let Some(s) = &mut self.desperado
                && s.receive(r, w, m, gun, &p)?
            {
                return Ok(None);
            }
            if let Some(rapid) = &mut self.ranger_rapid
                && rapid.receive(r, w, m, gun, &p)?
            {
                return Ok(None);
            }
            gun.receive(r, w, m, p)?;
            return Ok(None);
        }
        if let Some(heavy) = &self.heavy
            && heavy.supports(p.index)
        {
            heavy.receive(r, w, m, p)?;
            return Ok(None);
        }
        Ok(Some(p))
    }

    /// 走射独占本次扫描；其余依次按 G-0、加农炮、反坦克炮的动作判断读取目标。
    pub(in crate::jobs) fn set_projectile_targets(
        &mut self,
        r: &CharacterRuntime,
        gun: Option<&mut Gunner>,
        battle: &crate::dungeon::battle::Battle,
    ) -> bool {
        if self.ranger_rapid.as_ref().is_some_and(|v| v.walking()) {
            let targets = battle.projectile_targets(r);
            if let Some(gun) = gun {
                gun.rapid.targets = targets;
            }
            return true;
        }
        if let Some(a) = &mut self.at_mechanic
            && a.aiming()
        {
            let targets = battle.g0_targets(r);
            a.targets = targets;
        }
        if let Some(g) = gun
            && g.aiming_cannon()
        {
            let targets = battle.projectile_targets(r);
            g.cannon.targets = targets;
        }
        if let Some(h) = &mut self.heavy
            && h.steyr_aim()
        {
            let targets = battle.projectile_targets(r);
            h.steyr.targets = targets;
        }

        false
    }

    /// 敌对角色的迭代器只允许本次优先级最高的动作消费，未接管时交还公共入口。
    pub(in crate::jobs) fn set_aim_targets<'a>(
        &mut self,
        gun: Option<&mut Gunner>,
        enemies: &mut impl Iterator<Item = &'a CharacterRuntime>,
    ) -> bool {
        if self.ranger_rapid.as_ref().is_some_and(|v| v.walking())
            && let Some(gun) = gun
        {
            gun.rapid.targets.clear();
            gun.rapid
                .targets
                .extend(enemies.filter_map(crate::passive_object::AimTarget::character));
            return true;
        }
        if let Some(a) = &mut self.at_mechanic
            && a.aiming()
        {
            a.g0_player_targets(enemies);
            return true;
        }
        if let Some(g) = gun
            && g.aiming_cannon()
        {
            g.cannon.targets.clear();
            g.cannon
                .targets
                .extend(enemies.filter_map(crate::passive_object::AimTarget::character));
            return true;
        }
        if let Some(h) = &mut self.heavy {
            h.steyr.targets.clear();
            if h.steyr_aim() {
                h.steyr
                    .targets
                    .extend(enemies.filter_map(crate::passive_object::AimTarget::character));
            }
            return true;
        }

        false
    }
}
