//! 78584E 的角色命中回调及 780FC0 的延迟攻击对象。
use crate::jobs::constants::swordman as skill_id;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use super::*;
use crate::{attack::AttackInfo, collision::CollisionBox, passive_object::StationaryCreation};
use dnf_protocol::peer::DualSwordHitPacket;

#[derive(Default)]
pub(super) struct Dual {
    object: Option<u32>,
    observed: BTreeMap<([u16; 2], u16), (DualSwordHitPacket, AttackInfo, [i32; 3])>,
}

impl crate::jobs::swordman::Swordman {
    /// 原 +334C 在对象离场后失效。光剑连击与太刀空中连斩共用同一实例。
    pub(crate) fn dual_contact(
        &mut self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        target: [u16; 2],
        point: [i32; 3],
        contact: CollisionBox,
    ) -> Result<()> {
        // 78585E 普攻重入后仍按 +333C 核对，不能用上一次的技能通知冒充里鬼。
        if GetState(&r.action) == Action::NormalAttack
            && self.attack_state != SwordmanAttackState::WeaponCombo && !self.techniques.frenzy_combo
        {
            return Ok(());
        }
        let kind = self.job.input_state.weapon_kind;
        // 78592D 只在状态八的普通子状态使用，不影响里鬼和上挑。
        let bleeding = if self.techniques.frenzy_combo && GetState(&r.action) == Action::NormalAttack {
            let mut v = Values { skills:&r.skills, modifier };
            let level = v.level(skill_id::FRENZY,6) + if v.rank(skill_id::BLEEDING_MASTERY)>0 {v.level(skill_id::BLEEDING_MASTERY,0)} else {0};
            Some(((v.level(skill_id::FRENZY,5) as f32 * 0.1).to_bits(),level as u16,v.level(skill_id::FRENZY,7),v.level(skill_id::FRENZY,8)))
        } else {None};
        let direction = match (GetState(&r.action), r.action.getCurrentSkillIndex(), kind) {
            (Action::NormalAttack, _, _) if bleeding.is_some() => *[1,1,2,1]
                .get(r.action.getAttackIndex() as usize).context("invalid frenzy combo")?,
            (Action::NormalAttack, skill_id::WEAPON_COMBO, LightSword) => *[1, 2, 1]
                .get(r.action.getAttackIndex() as usize)
                .context("invalid dual combo")?,
            (Action::JumpAttack, super::AIR_CHAIN_SLASH, Katana) if self.techniques.katana => u8::from(self.techniques.airborne != Some(1)),
            (state, skill_id::RAPID_MOVE_SLASH, _)
                if state.job::<State>() == Some(State::RapidMoveSlash) && self.techniques.phase == rapid::MOVE =>
            {
                r.resources.motions.attack.attack_direction as u8
            }
            _ => return Ok(()),
        };
        let packet = DualSwordHitPacket {
            identity: [0; 2],
            target,
            direction,
            bleeding,
            delay: if bleeding.is_some() {70} else if r.action.getCurrentSkillIndex() == skill_id::RAPID_MOVE_SLASH {
                200
            } else {
                50
            },
            follow_owner: r.action.getCurrentSkillIndex() == skill_id::RAPID_MOVE_SLASH,
            center: contact.center().map(|v| v as u16),
        };
        let point = if packet.follow_owner {
            r.position()
        } else {
            point
        };
        let count = if packet.follow_owner {
            self.techniques.rapid_hits
        } else {
            1
        };
        for i in 1..=count {
            let delay = u16::try_from(i * i32::from(packet.delay))?;
            self.techniques.schedule(r, objects, DualSwordHitPacket { delay, ..packet }, point)?;
        }
        Ok(())
    }
}

impl Techniques {
    /// 785F2E 同一次冲刺可按静态表数量登记多次命中，间隔为 200 毫秒。
    fn schedule(
        &mut self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        packet: DualSwordHitPacket,
        point: [i32; 3],
    ) -> Result<()> {
        let attack = r.resources.motions.attack.clone();
        if !IsMyControlObject(r) {
            // 本项目的首击 13 先于下一轮 15、1A 交付，保存这一击的副本来校验归属和参数。
            self.dual
                .observed
                .insert((packet.target, packet.delay), (packet, attack, point));
            return Ok(());
        }
        if let Some(id) = self.dual.object
            && let Some(o) = objects
                .instances
                .iter_mut()
                .find(|o| o.id == id && o.definition.index == 20029 && !o.dead)
        {
            o.schedule_dual(packet, attack, point, r.resources.now_ms, true);
            return Ok(());
        }
        let def = self
            .objects
            .get(&20029)
            .context("missing dual object")?
            .clone();
        let pos = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        let id =
            objects.create_at_level(def, pos.map(|v| v as f32), right, r.resources.now_ms, 0)?;
        self.dual.object = Some(id);
        let o = objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing dual instance")?;
        if let Some(owner) = r.network_identity {
            o.stationary_creation = Some(Box::new(StationaryCreation::Empty(
                StationaryObjectPacket {
                    identity: o.local_identity(),
                    owner: Some(owner),
                    index: 20029,
                    parameter: 0,
                    data: [],
                    direction: if right {
                        ObjectDirection::Right
                    } else {
                        ObjectDirection::Left
                    },
                    position: pos.map(|v| v as i16),
                },
                [u16::MAX, 0],
            )));
        }
        o.schedule_dual(packet, attack, point, r.resources.now_ms, true);
        Ok(())
    }

    /// 945D66 核对目标、攻击者席位和已观察到的原命中，拒绝重复、错配和孤立事件。
    pub(crate) fn receive_dual(
        &mut self,
        objects: &mut ObjectWorld,
        p: DualSwordHitPacket,
        now: i32,
    ) -> bool {
        let Some(o) = objects
            .instances
            .iter_mut()
            .find(|o| o.peer_id == Some(p.identity) && !o.dead && o.definition.index == 20029)
        else {
            return false;
        };
        let Some((expected, _, _)) = self.dual.observed.get(&(p.target, p.delay)) else {
            return false;
        };
        if (DualSwordHitPacket {
            identity: p.identity,
            ..*expected
        }) != p
        {
            return false;
        }
        let Some((_, attack, point)) = self.dual.observed.remove(&(p.target, p.delay)) else {
            return false;
        };
        o.schedule_dual(p, attack, point, now, false);
        true
    }
}
