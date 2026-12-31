//! CNNightVisionKagel。场景给出开关快照，只有怪物控制席能提交坐标和攻击状态。
use dnf_pvf::equipment::change_status as stat;
use super::*;

impl Monster {
    /// 8497A0、849820 和 848A20 根据当前模式覆盖首槽对物件的概率与朝向。
    pub(super) fn kagel_chasing_switch(&self) -> bool {
        self.info.monster_index == 1100 && self.native_ai_mode.mode == 25
    }

    /// 84A7C0 取第一个 889 的 XY；849EF0 将状态 17 的两个参数交给公共 +648。
    fn chase_chandelier_switch(&mut self, now: i32) -> Result<()> {
        if let Some([x, y, _]) = self.chandelier_switch() {
            self.set_native_ai_destination([x, y], now)?;
            self.native_ai_mode.pending_goal = Some([x, y]);
        }
        Ok(())
    }

    /// 84AAD0 先按亮灭边沿切换台词和移速，再由控制席独立检查原槽零的 +6BC。
    pub(super) fn advance_night_vision(&mut self, controller: bool, now: i32) -> Result<()> {
        let switch = self.lit_chandelier_switch();
        let lit = switch.is_some();
        let changed = self.native_ai_mode.night_vision_lit != lit;
        if changed {
            self.native_ai_mode.night_vision_lit = lit;
            if lit && controller {
                self.chase_chandelier_switch(now)?;
            }
            self.request_speech(24, Some(usize::from(!lit)), false);
            // 46F2F0 / 46F410 只加减 +230 的本次贡献，保留其他属性来源。
            let speed = self.native_multipliers.get(&stat::MOVE_SPEED).copied().unwrap_or(1.);
            self.set_native_attribute_multiplier(stat::MOVE_SPEED, speed + if lit { 0.5 } else { -0.5 });
            if self.state == State::Moving
                && let Some(speed) = self.motion_speed(self.state)
            {
                // 主体已推进到 now。按 ADE170 换算步行进度，定位经过的旧帧不重复触发事件。
                self.animation.setSpeedRate(speed, now)?;
            }
        }
        let Some(target) = switch else { return Ok(()) };
        if !controller || !matches!(self.state, State::Waiting | State::Moving) {
            return Ok(());
        }

        // 5090B4 → 84A940。接令时两轴均被裁掉，先面向开关再请求出招。
        let [x, y, _] = self.position();
        let arriving = self.kagel_chasing_switch() && self.destination_callback_due(now);
        if arriving {
            self.right = x <= target[0];
            // 84A9F4 在派生回调末尾调用 501570，无论是否有亮灯都退出模式 25。
            self.change_native_ai_mode(13, now)?;
        }
        // 889 无 [width]。原 +6BC 用目标尺寸的四分之一扩展外框，不使用伤害框尺寸。
        let reaches = !changed
            && self.sees(target)
            && self.data.attack_kinds.first().is_some_and(|kind| {
                vehicle::attack_area(
                    kind.ranges,
                    [target[0] - x, target[1] - y],
                    [0; 2],
                    self.right,
                    self.data.keep_distance.unwrap_or(0),
                )
            });
        if arriving || reaches {
            let slot = self
                .data
                .attack_slot(0)
                .context("missing CNNightVisionKagel attack")?;
            self.switch(State::Attack(slot), now)?;
        } else if self.native_ai_mode_due(now) && !self.kagel_chasing_switch() {
            // 84AA10 在父类思考后补发目标，已经处于模式 25 时不重复提交。
            self.chase_chandelier_switch(now)?;
        }
        Ok(())
    }
}
