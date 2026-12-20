//! 78584E 的角色命中回调及 780FC0 的延迟攻击对象。
use super::*;
use crate::{attack::AttackInfo, collision::CollisionBox, passive_object::StationaryCreation};
use dnf_protocol::peer::DualSwordHitPacket;

#[derive(Default)]
pub(super) struct Dual {
    object: Option<u32>,
    observed: BTreeMap<([u16; 2], u16), (DualSwordHitPacket, AttackInfo, [i32; 3])>,
}

impl Techniques {
    /// 原 +334C 在对象离场后失效。光剑连击与太刀空中连斩共用同一实例。
    pub(crate) fn dual_contact(
        &mut self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        kind: SwordmanWeapon,
        modifier: &mut SkillModifierChain,
        target: [u16; 2],
        point: [i32; 3],
        contact: CollisionBox,
    ) -> Result<()> {
        // 78592D 只在状态八的普通子状态使用，不影响里鬼和上挑。
        let bleeding = if self.frenzy_combo && r.action.state == Action::NormalAttack {
            let mut v = Values { skills:&r.skills, modifier };
            let level = v.level(76,6) + if v.rank(90)>0 {v.level(90,0)} else {0};
            Some(((v.level(76,5) as f32 * 0.1).to_bits(),level as u16,v.level(76,7),v.level(76,8)))
        } else {None};
        let direction = match (r.action.state, r.action.current_attack_skill, kind) {
            (Action::NormalAttack, _, _) if bleeding.is_some() => *[1,1,2,1]
                .get(r.action.attack_index as usize).context("invalid frenzy combo")?,
            (Action::NormalAttack, 67, LightSword) => *[1, 2, 1]
                .get(r.action.attack_index as usize)
                .context("invalid dual combo")?,
            (Action::JumpAttack, 17, Katana) if self.katana => u8::from(self.airborne != Some(1)),
            (state, 72, _)
                if state.job::<State>() == Some(State::RapidMoveSlash) && self.phase == 1 =>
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
            delay: if bleeding.is_some() {70} else if r.action.current_attack_skill == 72 {
                200
            } else {
                50
            },
            follow_owner: r.action.current_attack_skill == 72,
            center: std::array::from_fn(|i| {
                crate::numeric::truncate_i32(
                    f64::from(contact.origin[i]) + f64::from(contact.size[i]) * 0.5,
                ) as u16
            }),
        };
        let point = if packet.follow_owner {
            r.position()
        } else {
            point
        };
        let count = if packet.follow_owner {
            self.rapid_hits
        } else {
            1
        };
        for i in 1..=count {
            let delay = u16::try_from(i * i32::from(packet.delay))?;
            self.schedule(r, objects, DualSwordHitPacket { delay, ..packet }, point)?;
        }
        Ok(())
    }

    /// 785F2E 同一次冲刺可按静态表数量登记多次命中，间隔为 200 毫秒。
    fn schedule(
        &mut self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        packet: DualSwordHitPacket,
        point: [i32; 3],
    ) -> Result<()> {
        let attack = r.resources.motions.attack.clone();
        if !r.controlling {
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
        let right = r.resources.facing == Direction::Right;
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
