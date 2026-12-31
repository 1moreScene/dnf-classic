//! 99348F → 99AAB0 构造 CNRDMissionAlarmWindow。109 的容量为一，A03B70 返回零。
use crate::global::window::{IsPopupWindowOpened, OpenPopupWindow};
use super::*;
use crate::layout;

#[derive(Clone, Debug, Default)]
pub(super) struct CNRDMissionAlarmWindow {
    current: Option<(u64, i32)>,
}

impl CNRDMissionAlarmWindow {
    /// 951242 → A03B40 把第二个参数保存在 +10C。重复打开时重新计时，A03D8C 完成后关闭。
    pub(super) fn open(&mut self, elapsed: u64, index: i32) {
        self.current = Some((elapsed, index));
    }

    /// A03DE3 启用 7000 毫秒时钟。A03B80 的两个 BC7400 分别在首尾一秒改变透明度。
    fn alpha(age: u64) -> Option<u8> {
        let intensity = match age {
            0..=999 => dnf_game::random::interpolate_range(0., 255., age as i32, 1000),
            1000..=5999 => 255.,
            6000..=6999 => dnf_game::random::interpolate_range(255., 0., age as i32 - 6000, 1000),
            _ => return None,
        };
        Some(intensity as u8)
    }

    /// A03C19 的 BB1B10(35) 取 44072B 登记的 Reward，背景最高为 100。每行的奇数帧加法混合先画。
    pub(super) fn draw(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        let Some((start, index)) = self.current else {
            return Ok(());
        };
        let Some(alpha) = Self::alpha(scene.elapsed_ms.saturating_sub(start)) else {
            return Ok(());
        };
        if alpha == 0 {
            return Ok(());
        }
        let id = layout::image(
            scene,
            assets,
            "mission:background",
            "interface/newresult/reward.img",
            34,
            [0, 17],
        )?;
        scene.set_alpha(id, alpha.min(100))?;
        for (name, file, y) in [
            ("title", "interface/mission/missiontitle.img", 95),
            ("comment", "interface/mission/missioncomment.img", 234),
        ] {
            let light = layout::additive_image(
                scene,
                assets,
                &format!("mission:{name}:light"),
                file,
                index * 2 + 1,
                [0, y],
            )?;
            scene.set_alpha(light, alpha)?;
            let normal = layout::image(
                scene,
                assets,
                &format!("mission:{name}"),
                file,
                index * 2,
                [0, y],
            )?;
            scene.set_alpha(normal, alpha)?;
        }
        Ok(())
    }
}
impl GameUi {
    /// 95127B 和 9512A6 仍通过界面管理器登记第四层与焦点，窗口不设置角色操作等待位。
    pub(crate) fn open_mission_alarm(&mut self, elapsed: u64, index: i32) -> Result<()> {
        OpenPopupWindow(&mut self.manager, 109, [0; 2])?;
        self.mission_alarm.open(elapsed, index);
        Ok(())
    }

    /// A03B20 在计时结束后走弹窗公共关闭。离开地下城也应解除仍在计时的实例。
    pub(crate) fn update_mission_alarm(&mut self, elapsed: u64, dungeon: bool) -> Result<bool> {
        let Some((start, _)) = self.mission_alarm.current else {
            return Ok(false);
        };
        if !dungeon
            || elapsed.saturating_sub(start) >= 7000
            || !IsPopupWindowOpened(&self.manager, 109)
        {
            self.manager.close_popup_type(109)?;
            self.mission_alarm.current = None;
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "mission_alarm_test.rs"]
mod tests;
