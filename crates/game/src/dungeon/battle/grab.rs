//! 4BC280 的可抓取门和 785410 的释放。持续期间仅停止目标自身动作，已投出的物件保持独立。
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) owner: [u16; 2],
    origin: [i32; 3],
    height: i32,
    speed: [i32; 2],
}
impl Monster {
    /// 与普通角色相同，必须有受击和倒地动作。冻结、死亡和已被抓取的目标不可重复绑定。
    pub(super) fn eligible_for_grab(&self) -> bool {
        self.held.is_none()
            && self.hp > 0
            && !self.acknowledged
            && self.data.down.is_some()
            && self.data.damage[0].is_some()
            && self
                .animation
                .current_frame()
                .is_some_and(|f| matches!(f.damage_type, None | Some(0 | 1)))
            && !self.statuses.as_ref().is_some_and(|s| s.frozen())
    }
    /// 5C5170 按施放者动作时钟定位，控制者在尾段发送带 500、200 的状态四。
    pub(super) fn sync_grab<'a>(
        &mut self,
        actors: impl Iterator<Item = &'a PlayerCharacter>,
        map: &CNRDMap,
        now: i32,
        controller: bool,
    ) -> Result<bool> {
        if self.hp <= 0 || self.acknowledged {
            self.held = None;
            return Ok(false);
        }
        let held = self.held;
        let mut facing = if self.right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let [domain, uid] = self.identity();
        let target = (u32::from(domain) << 16) | u32::from(uid);
        for p in actors {
            let Some(id) = p.runtime.network_identity else {
                continue;
            };
            if held.is_some_and(|g| g.owner != id) {
                continue;
            }
            if held.is_none() && (p.grab_target() != Some(target) || !self.eligible_for_grab()) {
                continue;
            }
            let g = held.unwrap_or_else(|| Held {
                owner: id,
                origin: self.position(),
                height: self.hit_height(),
                speed: p.grab_release_speed(),
            });
            if held.is_some() {
                facing = p.runtime.resources.facing.opposite();
            }
            if let Some(pos) = p.grab_position(self.identity(), g.origin, g.height) {
                self.held = Some(g);
                self.position = pos.map(|v| v as f32);
                self.right = p.runtime.resources.facing == MovementDirection::Left;
                return Ok(true);
            }
        }
        if let Some(g) = self.held.take() {
            self.position = map
                .release_position(self.footprint(), 0, g.origin, 200)
                .map(|v| v as f32);
            if controller {
                self.enter_reaction(State::Damage, vec![facing as i32, 0, 1, g.speed[0], g.speed[1]], now)?;
            }
        }
        Ok(false)
    }
}
