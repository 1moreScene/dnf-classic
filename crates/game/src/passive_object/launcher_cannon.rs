//! 6003B0 的 22238。未满蓄使用自身判交，满蓄 +268、+288、+194 共用一次 600460。
use crate::global::animation::SetfRotateAngle;
use super::*;
use dnf_protocol::peer::StationaryObjectPacket;

pub(super) struct Ball {
    life: i32,
    scale: u16,
    bonus: i32,
    owner: Option<Identity>,
    explosion: Option<Arc<ObjectDefinition>>,
    explode: bool,
}

/// 60049C、6004C3 落地消息只有缩放和攻击加成两个短整数。
fn data(scale: u16, bonus: i32) -> [u8; 4] {
    let [a, b] = scale.to_le_bytes();
    let [c, d] = (bonus as i16).to_le_bytes();
    [a, b, c, d]
}

impl PassiveObject {
    /// 6003B0 的加农炮弹，15h 的 WORD 在对象工厂内扩为 DWORD。
    pub(crate) const CANNON_BALL: u16 = 22238;


    /// 6005B0 读取本次等级插值后保存的攻击加成。满蓄颗粒只负责触发，威力写到 22239。
    pub(crate) fn install_cannon(
        &mut self,
        now: i32,
        life: i32,
        scale: u16,
        bonus: i32,
        full: Option<(&EffectClip, Arc<ObjectDefinition>)>,
        owner: Option<Identity>,
    ) -> Result<()> {
        let explosion = if let Some((clip, blast)) = full {
            self.play_effect_motion(clip, now)?;
            Some(blast)
        } else {
            self.attack.as_mut().context("CannonBall ATK")?.damage_bonus = bonus;
            if let Some(clock) = &mut self.animation {
                let [yaw, pitch, _] = self.motion.spawn.rotation;
                SetfRotateAngle(clock, crate::particle::screen_rotation([yaw, pitch]));
            }
            self.scale_motion(f32::from(scale) * 0.01)?;
            None
        };
        self.sub_weapon = Some(Box::new(heavy::Bullet::Cannon(Ball {
            life,
            scale,
            bonus,
            owner,
            explosion,
            explode: false,
        })));
        Ok(())
    }
    /// 600550、600580 在普通命中或墙面处理之前尝试引爆，未满蓄仍执行原弹的贯穿判定。
    pub(super) fn cannon_contact(&mut self) -> bool {
        let Some(heavy::Bullet::Cannon(b)) = self.sub_weapon.as_deref_mut() else {
            return false;
        };
        if b.explosion.is_none() {
            return false;
        }
        b.explode = true;
        self.attack_enabled = false;
        self.motion.velocity = [0.; 3];
        self.particle = None;
        true
    }
}

impl ObjectWorld {
    /// 600430 在物理更新后检查生命期，在移除原弹之前发布 15。观察端等 15、17。
    pub(super) fn advance_cannon(&mut self, now: i32) -> Result<()> {
        let mut children = Vec::new();
        for o in &mut self.instances {
            if o.definition.index != u32::from(PassiveObject::CANNON_BALL) || o.remote {
                continue;
            }
            let pos = o.position();
            let Some(heavy::Bullet::Cannon(b)) = o.sub_weapon.as_deref_mut() else {
                continue;
            };
            if !b.explode && now.wrapping_sub(o.motion.spawn.at) < b.life {
                continue;
            }
            if let Some(def) = b.explosion.take() {
                let p = StationaryObjectPacket {
                    index: 22239,
                    parameter: 0,
                    owner: b.owner,
                    identity: [u16::MAX, 0],
                    position: pos.map(|x| x as i16),
                    direction: o.motion.right.into(),
                    data: [],
                };
                children.push((def, p, data(b.scale, b.bonus)));
            }
            if !o.dead {
                o.destroy()?;
            }
        }
        for (def, p, bytes) in children {
            if self.permits_creation(p.owner.map(Key::Character), def.index) {
                crate::global::projectile::SendCreatePassiveObjectPacketPos(self, def, p, bytes.to_vec(), now, true)?;
            }
        }
        Ok(())
    }
    /// 94500B 用发射时保存的两项资料核验，不从接收端位置或当前技能等级推断。
    pub(crate) fn receive_cannon_blast(
        &mut self,
        p: StationaryObjectPacket<4>,
        now: i32,
    ) -> Result<bool> {
        if p.parameter != 0
            || self
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        for o in &mut self.instances {
            if o.definition.index != u32::from(PassiveObject::CANNON_BALL) || !o.remote || p.direction != o.motion.right.into() {
                continue;
            }
            let Some(heavy::Bullet::Cannon(b)) = o.sub_weapon.as_deref_mut() else {
                continue;
            };
            if b.owner != p.owner || data(b.scale, b.bonus) != p.data {
                continue;
            }
            let Some(def) = b.explosion.take() else {
                continue;
            };
            let head = StationaryObjectPacket {
                index: p.index,
                owner: p.owner,
                identity: p.identity,
                position: p.position,
                parameter: p.parameter,
                direction: p.direction,
                data: [],
            };
            crate::global::projectile::SendCreatePassiveObjectPacketPos(self, def, head, p.data.to_vec(), now, false)?;
            return Ok(true);
        }
        Ok(false)
    }
}
