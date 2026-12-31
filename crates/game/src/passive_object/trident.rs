//! CNSuccubusTrident、CNLaunchJOL 在控制端完成瞄准后安装原 PTL，09h 传完整 103 字节运动块。
use crate::global::animation::IsEnd;
use super::*;
use dnf_protocol::peer::SetParticlePacket;

impl PassiveObject {
    /// 69B7A0 与 6D0B30 共用 4E43F0 与 09h。南瓜弹先播完起手。
    fn aimed_template(&self) -> Option<&Arc<ParticleDocument>> {
        match &self.definition.class {
            factory::Class::CNSuccubusTrident(template) => Some(template),
            factory::Class::LaunchJol { .. } => self.jol.as_ref().map(|spec| &spec.path),
            _ => None,
        }
    }

    /// 6D0B30 使用 ANI 第零帧首个攻击框的三边乘 1.5；不是贴图裁剪尺寸。
    fn projectile_aim_size(&self) -> Result<[i32; 3]> {
        // 69B881 取 ETC 0 的首框，起手 ANI 没有攻击框。
        let clip = match &self.definition.class {
            factory::Class::LaunchJol { moving, .. } => &moving.clip,
            _ => {
                &self
                    .animation
                    .as_ref()
                    .context("missing projectile ANI")?
                    .clip
            }
        };
        let frame = clip
            .frames
            .first()
            .context("missing aimed projectile frame")?;
        let bounds = frame
            .attack_boxes
            .first()
            .context("missing aimed projectile attack box")?;
        Ok(std::array::from_fn(|i| {
            let size = bounds[3 + i] as f32 * self.jol.as_ref().map_or(1., |spec| spec.scale);
            crate::numeric::truncate_i32(f64::from(size) * 1.5)
        }))
    }

    /// 6D0B30 只在尚无运动器且由本端控制时克隆一次；原帧和附层均继续自己的时钟。
    fn initialize_aimed_projectile(
        &mut self,
        targets: &[AimTarget],
        source_right: bool,
        source_present: bool,
        now: i32,
    ) -> Result<()> {
        let Some(template) = self.aimed_template() else {
            return Ok(());
        };
        if self.dead
            || self.particle.is_some()
            || self.remote && self.peer_id.is_some()
            || self.jol.is_some() && !self.animation.as_ref().is_some_and(|a| IsEnd(a))
        {
            return Ok(());
        }
        let mut doc = template.as_ref().clone();
        let delta = if source_present
            && (self.native_monster_creator().is_some()
                || self.jol.as_ref().is_some_and(|spec| spec.mage))
        {
            crate::global::projectile::FindShootingTarget(
                targets,
                &AimCone {
                    origin: self.position(),
                    right: source_right,
                    base: [doc.rotation[0], doc.rotation[1]],
                    limits: self.jol.as_ref().map_or([15, 0], |s| s.limits),
                    range: if self.jol.is_some() {
                        doc.axes[0].first[0] * doc.life.unwrap_or_default() / 1000
                    } else {
                        doc.axes[0].first[0]
                    },
                    size: self.projectile_aim_size()?,
                },
            )
            .1
        } else {
            [0; 2]
        };
        for (angle, change) in doc.rotation.iter_mut().zip(delta) {
            *angle += change;
        }
        let motion = moving::movement(&doc, self.position(), self.motion.right)?;
        if let Some(identity) = self.peer_id {
            self.messages.push(
                SetParticlePacket {
                    identity,
                    motion: Some((motion.raw_block(), 0)),
                }
                .message(),
            );
        }
        self.motion = moving::initial_motion(&motion, now);
        self.particle = Some(Arc::new(doc));
        Ok(())
    }

    /// 09h 只准改变瞄准范围内的两轴角度。地面、雕像与三叉戟的俯仰角保持不变。
    pub(super) fn receive_aimed_particle(
        &mut self,
        p: &SetParticlePacket,
        now: i32,
    ) -> Result<bool> {
        let Some(template) = self.aimed_template() else {
            return Ok(false);
        };
        let Some((bytes, 0)) = &p.motion else {
            return Ok(false);
        };
        if !self.remote || self.dead || self.particle.is_some() || self.peer_id != Some(p.identity)
        {
            return Ok(false);
        }
        let mut doc = template.as_ref().clone();
        let limits = self.jol.as_ref().map_or([15, 0], |s| s.limits);
        for (i, limit) in limits.into_iter().enumerate() {
            let at = 76 + i * 4;
            let angle = i32::from_le_bytes(bytes[at..at + 4].try_into()?);
            if doc.rotation[i].abs_diff(angle) > limit as u32 {
                return Ok(false);
            }
            doc.rotation[i] = angle;
        }
        let motion = moving::movement(&doc, self.position(), self.motion.right)?;
        if motion.raw_block() != *bytes {
            return Ok(false);
        }
        self.motion = moving::initial_motion(&motion, now);
        self.particle = Some(Arc::new(doc));
        Ok(true)
    }
}

impl ObjectWorld {
    /// 起手 ANI 在本次推进中可能刚好结束，提前取同帧的有效敌人。
    pub(crate) fn has_mage_projectile(&self) -> bool {
        self.instances.iter().any(|o| {
            !o.dead
                && o.native_controls()
                && (o.frost_target_scan() || o.particle.is_none() && o.jol.as_ref().is_some_and(|s| s.mage))
        })
    }
    /// 有运动器的物件不会重复扫描目标或再次发送 09。
    pub(crate) fn has_pending_aim(&self) -> bool {
        self.instances.iter().any(|o| {
            o.frost_relaunch_pending()
                || !o.dead
                    && o.particle.is_none()
                    && (!o.remote || o.peer_id.is_none())
                    && o.aimed_template().is_some()
                    && (o.jol.is_none() || o.animation.as_ref().is_some_and(|a| IsEnd(a)))
        })
    }
    /// 瞄准候选来自实际怪物场景，控制席与接收席共用同一对象类、模板和运动消费者。
    pub(crate) fn initialize_aimed_projectiles(
        &mut self,
        targets: &[AimTarget],
        source_right: bool,
        source_present: bool,
        now: i32,
    ) -> Result<()> {
        for o in &mut self.instances {
            if o.frost_relaunch_pending() {o.frost_relaunch(targets,now)?;}
            o.initialize_aimed_projectile(targets, source_right, source_present, now)?;
        }
        Ok(())
    }
}
