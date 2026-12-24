//! CNSuccubusTrident 在首次控制端更新后安装原 PTL，09h 传完整 103 字节运动块。
use super::*;
use dnf_protocol::peer::SetParticlePacket;

impl PassiveObject {
    /// 6D0B30 使用 ANI 第零帧首个攻击框的三边乘 1.5；不是贴图裁剪尺寸。
    fn trident_aim_size(&self) -> Result<[i32; 3]> {
        let frame = self
            .animation
            .as_ref()
            .context("missing trident ANI")?
            .clip
            .frames
            .first()
            .context("missing trident frame")?;
        let bounds = frame
            .attack_boxes
            .first()
            .context("missing trident attack box")?;
        Ok(std::array::from_fn(|i| {
            crate::numeric::truncate_i32(f64::from(bounds[3 + i] as f32) * 1.5)
        }))
    }

    /// 6D0B30 只在尚无运动器且由本端控制时克隆一次；原帧和附层均继续自己的时钟。
    fn initialize_trident(
        &mut self,
        targets: &[AimTarget],
        source_right: bool,
        source_present: bool,
        now: i32,
    ) -> Result<()> {
        let factory::Class::CNSuccubusTrident(template) = &self.definition.class else {
            return Ok(());
        };
        if self.dead || self.particle.is_some() || self.remote && self.peer_id.is_some() {
            return Ok(());
        }
        let mut doc = template.as_ref().clone();
        let delta = if source_present && self.native_monster_creator().is_some() {
            aim(
                targets,
                &AimCone {
                    origin: self.position(),
                    right: source_right,
                    base: [doc.rotation[0], doc.rotation[1]],
                    limits: [15, 0],
                    range: doc.axes[0].first[0],
                    size: self.trident_aim_size()?,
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

    /// 接收原 09h：只允许声明模板和 ±15 度水平辅助，其他 99 字节逐项复算，不窄化原字段。
    pub(super) fn receive_trident_particle(
        &mut self,
        p: &SetParticlePacket,
        now: i32,
    ) -> Result<bool> {
        let factory::Class::CNSuccubusTrident(template) = &self.definition.class else {
            return Ok(false);
        };
        let Some((bytes, 0)) = &p.motion else {
            return Ok(false);
        };
        if !self.remote || self.dead || self.particle.is_some() || self.peer_id != Some(p.identity)
        {
            return Ok(false);
        }
        let yaw = i32::from_le_bytes(bytes[76..80].try_into()?);
        if !(template.rotation[0] - 15..=template.rotation[0] + 15).contains(&yaw) {
            return Ok(false);
        }
        let mut doc = template.as_ref().clone();
        doc.rotation[0] = yaw;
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
    /// 有运动器的物件不会重复扫描目标或再次发送 09。
    pub(crate) fn has_uninitialized_trident(&self) -> bool {
        self.instances.iter().any(|o| {
            !o.dead
                && o.particle.is_none()
                && (!o.remote || o.peer_id.is_none())
                && matches!(o.definition.class, factory::Class::CNSuccubusTrident(_))
        })
    }
    /// 瞄准候选来自实际怪物场景，控制席与接收席共用同一对象类、模板和运动消费者。
    pub(crate) fn initialize_tridents(
        &mut self,
        targets: &[AimTarget],
        source_right: bool,
        source_present: bool,
        now: i32,
    ) -> Result<()> {
        for o in &mut self.instances {
            o.initialize_trident(targets, source_right, source_present, now)?;
        }
        Ok(())
    }
}
