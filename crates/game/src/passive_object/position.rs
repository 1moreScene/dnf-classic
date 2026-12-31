//! 位移碰撞的 ACT 入口及当前动画帧的受力对象记录。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use crate::world::{CNRDMap, CollisionFootprint};
impl PassiveObject {
    /// 43D898 默认关闭 +539 的地图中心限制。显式限制边界及配置墙面碰撞的投射物保留边界检查。
    pub(super) fn bounded_by_map(&self) -> bool {
        self.bounded || self.collision.is_some()
    }

    /// 49061F..4906D3 的中心边界开关独立于足迹检查和 +538 的碰撞销毁开关。
    pub(super) fn footprint(&self) -> CollisionFootprint {
        let [width, depth] = self.width.unwrap_or_default();
        CollisionFootprint {
            position: self.position(),
            width,
            depth,
            team: self.candidate().team.unwrap_or(200),
            bounded_by_map: self.bounded_by_map(),
        }
    }
    /// 4F91C9 的受击门独立于 4FA04B 的攻击门。
    pub fn damage_boxes(&self) -> &[[i32; 6]] {
        if !self.damage_box_enabled || self.dead || self.stopping() {
            return &[];
        }
        if self.wall_hp().is_some() {return &self.body_boxes;}
        self.animation
            .as_ref()
            .and_then(|a| a.current_frame())
            .map_or(&[], |f| f.damage_boxes.as_slice())
    }
    /// AE73A0 只查当前动作，不触发其他动作里的同号事件。
    pub(super) fn has_move_collision(&self) -> bool {
        self.definition
            .action(self.action)
            .and_then(|a| a.program.as_ref())
            .is_some_and(Program::checks_movement)
    }
    /// 4AB360 先通知动作，再由调用方处理原对象的碰撞销毁。
    pub fn move_collision(&mut self, now: i32) -> Result<()> {
        if !self.dead && self.additional.extruder.is_some() {return self.stop_extruder(now);}
        if !self.dead && self.has_move_collision() {
            self.event(Event::MoveCollision(None), now)?;
        }
        if !self.dead && matches!(self.definition.class, factory::Class::KallaShadow(_)) {
            self.kalla_explosion(now)?;
        }
        Ok(())
    }
    /// AE3FC0 在整个动作期间维护状态九，不随强制坐标的帧结束而释放。
    pub fn holds(&self, target: Key) -> bool {
        !self.dead && self.held.contains(&target)
    }

    /// AEFB8F 只允许 IRDActiveObject 作为参照。普通 OBJ 可以是 MOVE ME 的移动方。
    pub(super) fn bind_position(&mut self, target: Candidate, spec: crate::action::ForcePosition) {
        if !target.alive || matches!(target.kind, Kind::Passive(_)) {
            return;
        }
        let frame = self
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a));
        self.force_positions
            .push((frame, spec.bind(target.key, &mut self.random)));
    }
    /// ADA300 换帧清理，AE78F2 在本次触发器处理结束后更新坐标。
    pub(super) fn advance_force(&mut self, map: Option<&CNRDMap>, bodies: &[MovementBody]) {
        self.held
            .retain(|key| self.scene.iter().any(|c| c.key == *key && c.alive));
        if self.force_positions.is_empty() || self.dead {
            return;
        }
        let me = self.candidate();
        let (frame, elapsed, duration) = self.animation.as_ref().map_or((None, 0, 0), |a| {
            (
                GetAnimationFrameIndex(a),
                a.frame_elapsed_ms(),
                a.frame_end_ms.wrapping_sub(a.frame_start_ms),
            )
        });
        for (f, binding) in std::mem::take(&mut self.force_positions) {
            if frame != f {
                continue;
            }
            let Some(&target) = self
                .scene
                .iter()
                .find(|a| a.key == binding.target && a.alive)
            else {
                continue;
            };
            let mut dest = binding.position(me, target, elapsed, duration);
            if binding.move_me {
                if !self.can_move_to(dest, map, bodies, &mut None) {
                    dest[..2].copy_from_slice(&me.position[..2]);
                }
                self.motion.position = dest.map(|v| v as f32);
            } else {
                self.outputs.push((
                    self.id,
                    me.position,
                    me.right,
                    Command::Directed(target, Box::new(Command::ForcedPosition(dest))),
                ));
            }
            self.force_positions.push((frame, binding));
        }
    }
}
