//! 75EC23 按真实受体选择忏悔系数。75F7E7 的命中图形不再生成第二份碰撞。
use crate::global::attack::GetAttackInfoHitDelayRateDamager;
use crate::global::animation::SetfRotateAngle;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData};
use super::*;
use crate::{
    character::damage::DamageRuntime,
    combat::{relation::RelationAppendage, target_kind::TargetKind},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::SkillEffectPacket;
use std::sync::OnceLock;

type Id = [u16; 2];
pub(super) struct Contact {
    until: i32,
    bytes: [u8; 8],
    position: [i32; 3],
    height: i32,
    start: i32,
    marker: Arc<OnceLock<()>>,
    layers: Vec<u64>,
}

/// 77B540 返回同队以及队伍 200…204，其余目标取消原敌对关系，技能不会实际修改队号。
struct Contrition(u16);
impl RelationAppendage for Contrition {
    /// 4FF2C0 的 +68 由弱引用和已确认的 1A 共同确定。
    fn is_active(&self) -> bool {
        true
    }
    /// 77B54A…77B57D 比较双方 +1D0，4F8DF0 再判定特殊队伍。
    fn modify_enemy_relation(&mut self, target: u32, enemy: &mut bool) {
        *enemy = u32::from(self.0) == target || (200..=204).contains(&target);
    }
}
impl DamageRuntime {
    /// 各来源独立持有自己的附加对象。注销任意一个来源都不能撤销其他来源。
    pub(crate) fn contrite(&self) -> bool {
        self.contrition
            .iter()
            .any(|m| m.upgrade().is_some_and(|v| v.get().is_some()))
    }
    /// 4FB700 在基础关系决定之后才遍历附加。机关队的排除仍由具体搜敌入口决定。
    pub fn enemy_relation(&self, team: u16, target: u16, mut enemy: bool) -> bool {
        if self.contrite() {
            crate::combat::relation::apply_enemy_relation_appendages(
                &mut [Some(Contrition(team))],
                target.into(),
                &mut enemy,
            );
        }
        enemy
    }
}

impl PlayerCharacter {
    /// 只在职业已装载冲击动作时向受体查询击退恢复资料。
    pub(crate) fn has_crusader_attack(&self) -> bool {
        self.priest_actions.crusader_attacks.is_some()
    }


    /// 75EC7E 的检查顺序对应 TargetKind。普通目标无静态列修正。
    pub(crate) fn crusader_impact(
        &mut self,
        id: Id,
        pos: [i32; 3],
        height: i32,
        kind: TargetKind,
        grounded_recovery: Option<i32>,
        target: &mut DamageRuntime,
    ) -> Result<()> {
        let Some(a) = &mut self.priest_actions.crusader_attacks else {
            return Ok(());
        };
        let r = &mut self.runtime;
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        match GetState(&r.action).job::<State>() {
            Some(State::BladeOfPureWhite) => {
                let angle = crate::random::interpolate_range(
                    f32::from_bits(0xbe860a92),
                    f32::from_bits(0x3db2b8c2),
                    (r.damage.random_value() % 100) as i32,
                    99,
                ) as f32;
                let scale = (height as f32 / 140.).max(0.5)
                    * crate::random::interpolate_range(
                        0.9,
                        1.1,
                        (r.damage.random_value() % 100) as i32,
                        99,
                    ) as f32;
                let attack = crate::global::attack::GetCurrentAttackInfo(&r.resources.motions);
                let mut follow = false;
                let mut duration = 0;
                if let Some(recovery) = grounded_recovery
                    && crate::combat::hit_reaction::living_character_reaction(attack, false)?
                        == Some(false)
                {
                    duration = target
                        .knockback_motion_for(
                            attack.knuck_back,
                            attack.hit_attack_type == 2,
                            GetAttackInfoHitDelayRateDamager(attack),
                            recovery,
                            r.attributes.hit_stun.integer(),
                        )?
                        .duration_ms;
                }
                // 75F93A、75FA57 先处理 Hit2。只有首层确实加时才把两个动画都挂到受击者。
                for (index, clip) in a
                    .hit
                    .as_ref()
                    .context("missing BladeOfPureWhite hit")?
                    .iter()
                    .rev()
                    .enumerate()
                {
                    let mut v =
                        clip.CreateDrawOnlyObject(now, [pos[0], pos[1], pos[2] + height / 2], right)?;
                    if index == 0 {
                        let extra = duration - v.animation.clip.duration_ms();
                        if extra > 0 {
                            let mut timed = v.animation.clip.as_ref().clone();
                            timed
                                .frames
                                .get_mut(1)
                                .context("missing Hit2 frame 1")?
                                .delay_ms += extra;
                            v.animation.replace_instance_clip(Arc::new(timed));
                            follow = true;
                        }
                    }
                    if follow {
                        v.follow_target = Some(id);
                        v.follow_offset = Some([0, 0, height / 2]);
                    }
                    SetfRotateAngle(&mut v.animation, angle);
                    v.scale = scale;
                    self.objects.effects.push(v);
                }
            }
            Some(State::HammerOfContrition) => {
                let Some(owner) = r.network_identity else {
                    return Ok(());
                };
                if owner == id || a.contacts.get(&id).is_some_and(|v| v.until > now) {
                    return Ok(());
                }
                let s = &r.skills.skills[&crate::jobs::priest::HAMMER_OF_CONTRITION];
                let m = &mut self.skill_environment.modifier;
                let column = match kind {
                    TargetKind::Hell => Some(3),
                    TargetKind::Special => Some(1),
                    TargetKind::Boss => Some(2),
                    TargetKind::Champion => Some(0),
                    TargetKind::HumanArmor => Some(4),
                    TargetKind::Normal => None,
                };
                let factor = column.map_or(100, |i| GetIntData(s, i, Some(m)));
                let chance = GetLevelData(s, 2, s.level, Some(m)).wrapping_mul(factor) / 100;
                if IsMyControlObject(r) && (r.damage.random_value() % 1000) as i32 >= chance {
                    return Ok(());
                }
                let ms = GetLevelData(s, 3, s.level, Some(m)).wrapping_mul(factor) / 100;
                if ms <= 0 {
                    return Ok(());
                }
                let mut bytes = [0; 8];
                bytes[..2].copy_from_slice(&id[0].to_le_bytes());
                bytes[2..4].copy_from_slice(&id[1].to_le_bytes());
                bytes[4..].copy_from_slice(&ms.to_le_bytes());
                let marker = Arc::new(OnceLock::new());
                target.contrition.retain(|m| m.strong_count() > 0);
                target.contrition.push(Arc::downgrade(&marker));
                if IsMyControlObject(r) {
                    let _ = marker.set(());
                    self.objects.contact_messages.push(
                        SkillEffectPacket {
                            identity: owner,
                            skill: PlayerCharacter::CONTRITION_EFFECT,
                            data: bytes,
                        }
                        .message(),
                    );
                }
                a.contacts.insert(
                    id,
                    Contact {
                        until: now.wrapping_add(ms),
                        bytes,
                        position: pos,
                        height,
                        start: now,
                        marker,
                        layers: vec![],
                    },
                );
            }
            _ => {}
        }
        Ok(())
    }
    /// 76127E 从同一次已命中受体读取四字节身份和时长。收到通知的副本不再抽样或重送。
    pub fn receive_contrition(&mut self, p: SkillEffectPacket<8>) -> bool {
        if IsMyControlObject(&self.runtime)
            || p.skill != PlayerCharacter::CONTRITION_EFFECT
            || self.runtime.network_identity != Some(p.identity)
        {
            return false;
        }
        let [a, b, c, d, ..] = p.data;
        let id = [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])];
        self.priest_actions.crusader_attacks
            .as_mut()
            .and_then(|s| s.contacts.get(&id))
            .is_some_and(|v| {
                v.bytes == p.data
                    && v.until > self.runtime.resources.now_ms
                    && v.marker.set(()).is_ok()
            })
    }
}

impl Attacks {
    /// 77B590 将 Buff1 第四帧延长到整个有效时间。两份 Buff2 共用素材而各有时钟，后一份错开半个周期。
    pub(super) fn update_contacts(&mut self, w: &mut ObjectWorld, now: i32) -> Result<()> {
        if self.contacts.is_empty() {
            return Ok(());
        }
        for (id, c) in &mut self.contacts {
            if w.action_scene()
                .iter()
                .any(|v| v.network == Some(*id) && !v.alive)
            {
                c.until = now;
            }
            if now >= c.until {
                w.effects.retain(|e| !c.layers.contains(&e.registration));
                continue;
            }
            if !c.layers.is_empty() || c.marker.get().is_none() {
                continue;
            }
            let [body, orb] = self
                .contrition
                .as_ref()
                .context("missing Contrition layers")?;
            let mut main = body.AddDrawOnlyAniFromParent(now, c.position, [0, 0, c.height], true)?;
            main.follow_target = Some(*id);
            let mut original = main.animation.clip.as_ref().clone();
            let extra = (c.until - c.start - original.duration_ms()).max(0);
            original.frames[3].delay_ms += extra;
            main.animation.replace_instance_clip(Arc::new(original));
            c.layers.push(main.registration);
            w.effects.push(main);
            for phase in 0..2 {
                let mut layer = orb.AddDrawOnlyAniFromParent(now, c.position, [0, 0, c.height], true)?;
                layer.follow_target = Some(*id);
                layer
                    .animation
                    .seek_elapsed(phase * layer.animation.clip.duration_ms() / 2, now)?;
                c.layers.push(layer.registration);
                w.effects.push(layer);
            }
        }
        self.contacts.retain(|_, c| now < c.until);
        Ok(())
    }
    /// 旧房间的受体、蓄力、持续施法和道具物件一并退出。
    pub(crate) fn exit_room(&mut self, r: &CharacterRuntime) -> bool {
        self.contacts.clear();
        self.judgement = None;
        BODY.iter()
            .any(|(_, s)| GetState(&r.action).job::<State>() == Some(*s))
            || r.casting.is_some_and(|c| CASTS.contains(&c.skill))
    }
}
