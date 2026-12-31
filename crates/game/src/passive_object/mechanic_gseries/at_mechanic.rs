//! G-0 只接管旧 G 系机体。22248 继续按既有 PTL、ATK 及注销消息运行。
use super::*;
use crate::jobs::at_gunner::at_mechanic::{g0_overlay, g0_position};

impl PassiveObject {
    /// 66F249 使用 ETC 0、1，670A38 保留当前 ETC 0 的进度，6724DD 按序号奇偶选择一张 ETC。
    pub(super) fn g0_motion(&mut self, now: i32) -> Result<()> {
        self.attack_enabled = false;
        self.native_hits.clear();
        match self.definition.index {
            CORONA_MANAGER => self.g_motion(&[0, 1], now)?,
            THUNDER_MANAGER | RAPTOR_MANAGER => self.stop_motion_sound(),
            ROTOR => {
                let Class::GSeries(def) = &self.definition.class else {
                    unreachable!()
                };
                if self.animation_path() == def.clips[0].path {
                    self.attached.clear();
                } else {
                    self.g_motion(&[0], now)?;
                }
            }
            DRONE => self.g_motion(&[(self.level & 1) as usize], now)?,
            _ => anyhow::bail!("invalid G-0 assembly object"),
        }
        Ok(())
    }

    /// 670BCD 和 67250A 仅在子件切到状态 8 时保存终点，66E166 则每帧跟随创建者。
    pub(crate) fn g0_retract(&mut self, position: [i32; 3], now: i32) -> Result<()> {
        let s = self
            .additional
            .gseries
            .as_mut()
            .context("missing G-0 assembly data")?;
        let destination = if self.definition.index == CORONA_MANAGER {
            position
        } else {
            *s.g0_end.get_or_insert(position)
        };
        self.motion.position =
            g0_position(s.start, destination, now.wrapping_sub(s.changed)).map(|v| v as f32);
        Ok(())
    }

    /// 66E2AA、6701EE、671B7C 叠画一次主体动画。管理者和只用于绘制的附层没有独立叠画。
    pub fn g0_assembly_overlay(&self, now: i32) -> Option<(i16, [u8; 4])> {
        if !matches!(
            (self.definition.index, self.received_state),
            (CORONA_MANAGER, Some(CORONA_TO_G0)) | (ROTOR | DRONE, Some(TO_G0))
        ) {
            return None;
        }
        g0_overlay(now.wrapping_sub(self.additional.gseries.as_ref()?.changed))
    }
}
