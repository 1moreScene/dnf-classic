//! 5F1EF0 → D5B494。无头骷髅的头骨保留同一对象号，受击和撞墙只替换 PTL。
use super::*;
use dnf_protocol::peer::SetParticlePacket;

impl PassiveObject {
    /// 原生类同时是投掷物与受击目标，没有耐久条。
    pub(crate) fn is_skeleton_head(&self) -> bool {
        matches!(
            self.definition.class,
            factory::Class::CNHeadlessSkeletonHead
        )
    }

    /// 6CA943 清空后写入直线轴、重力和俯仰角；6CA730 碰墙分支复制当前 PTL。
    fn head_trajectory(&self, angle: i32, wall: bool) -> Result<(ParticleDocument, bool)> {
        if wall {
            let mut doc = self
                .particle
                .as_deref()
                .context("missing head PTL")?
                .clone();
            // 6CA7C1 写入 -24h，运动块从 -70h 起，偏移 4Ch。
            doc.rotation[0] = angle;
            Ok((doc, self.motion.right))
        } else {
            let mut doc = ParticleDocument::default();
            for axis in &mut doc.axes[..2] {
                axis.kind = "[straight line]".into();
            }
            doc.axes[0].first = [600; 2];
            doc.gravity = 1000;
            doc.rotation[1] = angle;
            doc.landing = "[stop]".into();
            Ok((doc, true))
        }
    }

    /// 6CA730、6CA8D0 各发送一次 09，接收端重建全部字段，不接受额外加速或改写寿命。
    fn restart_head(
        &mut self,
        position: [i32; 3],
        angle: i32,
        wall: bool,
        now: i32,
        received: Option<&[u8; 103]>,
    ) -> Result<bool> {
        let (doc, right) = self.head_trajectory(angle, wall)?;
        let motion = super::moving::movement(&doc, position, right)?;
        let bytes = motion.raw_block();
        if received.is_some_and(|p| *p != bytes) {
            return Ok(false);
        }
        if received.is_none()
            && let Some(identity) = self.peer_id
        {
            self.messages.push(
                SetParticlePacket {
                    identity,
                    motion: Some((bytes, 0)),
                }
                .message(),
            );
        }
        self.attack_enabled = true;
        self.head_impacts = self.head_impacts.saturating_add(1);
        self.install_particle_motion(Arc::new(doc), &motion, 0, now)?;
        Ok(true)
    }

    /// 6CA8D0 在父类受击通知后取角色的方向，空中按原计数限制，地面由 6CA6D0 清计数。
    pub(crate) fn strike_head(&mut self, source_x: i32, now: i32) -> Result<()> {
        if self.remote || self.dead || self.head_impacts >= 3 {
            return Ok(());
        }
        let [x, y, z] = self.position();
        let angle = if z == 0 {
            let n = (crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
                % 20) as i32;
            if x < source_x { 160 - n } else { 20 + n }
        } else if x < source_x {
            180
        } else {
            0
        };
        crate::random::next_time_random(None, &mut self.random, &mut || now as u32);
        let Some([x, y]) = self.head_origin.unwrap_or(Some([x, y])) else {
            self.head_impacts += 1;
            return Ok(());
        };
        self.restart_head([x, y, z + 1], angle, false, now, None)?;
        Ok(())
    }

    /// 6CA7F6、6CAA42 均以地面足迹搜索起点。13 回调不带地图，保留本次物理更新的合法起点。
    pub(super) fn head_origin(
        &self,
        map: &crate::world::CNRDMap,
        bodies: &[MovementBody],
    ) -> Option<[i32; 2]> {
        let [x, y, _] = self.position();
        crate::world::CNRDMap::find_position([x, y], 100, |a, b| {
            self.can_move_to([a, b, 0], Some(map), bodies, &mut None)
        })
    }

    /// 6CA730 在当前位置不可站立时按 +BC 搜索一百像素内的合法落点。
    pub(super) fn bounce_head(
        &mut self,
        map: &crate::world::CNRDMap,
        bodies: &[MovementBody],
        now: i32,
    ) -> Result<()> {
        let z = self.position()[2];
        let Some([x, y]) = self.head_origin(map, bodies) else {
            return Ok(());
        };
        let angle = 175
            + (crate::random::next_time_random(None, &mut self.random, &mut || now as u32) % 30)
                as i32;
        self.restart_head([x, y, z], angle, true, now, None)?;
        Ok(())
    }

    /// 943511 以登记对象为接收者，验证施力和碰墙分支各自的原点、角度与完整运动块。
    pub(super) fn receive_head_motion(
        &mut self,
        p: &SetParticlePacket,
        map: &crate::world::CNRDMap,
        bodies: &[MovementBody],
        now: i32,
    ) -> Result<bool> {
        let Some((b, 0)) = &p.motion else {
            return Ok(false);
        };
        let value = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let angle = value(80);
        let [x, y, z] = self.position();
        let pos = [value(0), value(4), value(8)];
        let origin = self.head_origin.unwrap_or(Some([x, y]));
        if pos[2] == z + 1
            && origin == Some([pos[0], pos[1]])
            && self.head_impacts < 3
            && (if z == 0 {
                matches!(angle,20..=39|141..=160)
            } else {
                matches!(angle, 0 | 180)
            })
        {
            return self.restart_head(pos, angle, false, now, Some(b));
        }
        let angle = value(76);
        if !(175..=204).contains(&angle)
            || pos[2] != z
            || self.can_move_to(self.position(), Some(map), bodies, &mut None)
            || self.head_origin(map, bodies) != Some([pos[0], pos[1]])
        {
            return Ok(false);
        }
        self.restart_head(pos, angle, true, now, Some(b))
    }
}
