//! 23067，D879AC+194 先等攻击动作完整结束，+238 的状态五才拆除装置。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use super::*;
use crate::character::active_status::{ActiveStatus, ActiveStatuses};

/// DC6B10 的延迟与 DC6AC8 的坐标按原存储顺序配对。第零组控制 +170，不能按时间排序。
pub(super) const FIRE: &[(i32, i32, i32, i32)] = &[
    (160, 20, 5, 20),
    (0, -20, 5, 90),
    (80, 0, 5, 170),
    (50, 120, 5, 70),
    (120, 280, 5, 140),
    (0, 400, 5, 100),
];

impl PassiveObject {
    /// 69EAA0 先排除 STUCK，再对活动受体查询 +434(16)，不要求束缚来自本次觉醒。
    pub(crate) fn pluto_releases(&self, stuck: bool, statuses: &ActiveStatuses) -> bool {
        self.definition.index == FUSION_END && !stuck && statuses.has(ActiveStatus::Hold)
    }

    /// 69EAE1 的 +428(16,0,0,0,0,0,0) 由怪物控制席走公共异常解除与 0E 通知。
    pub(crate) fn release_pluto_monster(
        &self,
        statuses: &mut ActiveStatuses,
        id: Identity,
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        if self.pluto_releases(stuck, statuses) {
            statuses.request_monster_status(
                id,
                ActiveStatus::Hold,
                &AttackActiveStatus {
                    status: ActiveStatus::Hold as i32,
                    ..Default::default()
                },
                Default::default(),
                now,
            )?;
        }
        Ok(())
    }

    /// 69EBB3 等待 SD，69EC55 仅提交一次角色事件，状态四不受 735A10 结束施法的影响。
    pub(super) fn advance_pluto(
        &mut self,
        s: &mut Device,
        d: &DeviceDefinition,
        now: i32,
        elapsed: i32,
    ) -> Result<()> {
        if s.phase == FUSION_OPERATING {
            if !s.warning && elapsed >= s.duration - 1000 {
                self.class_sound("FCRAFT_PLUTO_PUNCH_READY");
                s.warning = true;
            }
            if elapsed >= s.duration {
                s.phase = PLUTO_PUNCH;
                s.start = now;
                self.machine_motion(
                    d,
                    Some(2),
                    &[(3, -4), (4, -3), (5, -2), (6, -1), (7, 1)],
                    now,
                )?;
                // 69F02E 仅第 7 槽的 +104 第七参为一。其余四张即使自身结束仍保留末帧。
                for a in &mut self.attached {
                    a.clock.detach_on_finish = a.layer == 1;
                }
                // 69F056 调 4084F0 调整声源，不改变 ANI 帧延迟、攻击框或本体坐标。
                self.sound_offset_x = 300;
                self.attack_enabled = true;
            }
        } else if s.phase == PLUTO_PUNCH {
            self.attached
                .retain(|a| !a.clock.detach_on_finish || !IsEnd(&a.clock));
            if !s.signalled
                && self
                    .animation
                    .as_ref()
                    .is_some_and(|a| GetAnimationFrameIndex(a) >= Some(2))
            {
                s.signalled = true;
                s.event = Some(FUSION_END);
            }
            if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                self.pluto_exit(s, now)?;
            }
        }
        Ok(())
    }

    /// 69EB38、69EB3D 排除已出拳或已解体。角色提前中断仅让出现和待机中的装置转五。
    pub(crate) fn finish_pluto(&mut self, now: i32) -> Result<()> {
        if self.definition.index != FUSION_END || self.dead {
            return Ok(());
        }
        let Some(mut s) = self.mage_device.take() else {
            return Ok(());
        };
        let result = if matches!(s.phase, DEVICE_START | FUSION_OPERATING) {
            self.pluto_exit(&mut s, now)
        } else {
            Ok(())
        };
        self.mage_device = Some(s);
        result
    }

    /// 69F06E…69F1B4 三份 +884 先由 +28 写世界坐标，再经 520160 放入场景；声音和震屏只执行一次。
    fn pluto_exit(&mut self, s: &mut Device, now: i32) -> Result<()> {
        s.phase = PLUTO_END;
        s.start = now;
        self.attack_enabled = false;
        self.install_motion(String::new(), None, now)?;
        let [x, y, z] = self.position();
        let sign = if self.motion.right { 1 } else { -1 };
        for (i, (dx, dz)) in [(0, 100), (375, 80), (166, 88)].into_iter().enumerate() {
            let path = format!(
                "passiveobject/character/mage/particle/plutopunchdestroy{}.ptl",
                i + 1
            );
            self.outputs.push((
                self.id,
                [x + sign * dx, y, z + dz],
                self.motion.right,
                Command::ParticleAt(path),
            ));
        }
        self.class_sound("FCRAFT_FIN");
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Shake([15, 200]),
        ));
        Ok(())
    }
}

#[cfg(test)]
include!("pluto_test.rs");
