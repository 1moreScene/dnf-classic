//! 884C80、884D30、884F10 的亚米拾取。物品分配仍由角色的 GET_ITEM 提交和频道确认。
use super::*;
use crate::world::{CNRDMap, CollisionFootprint};
use std::collections::BTreeSet;

pub struct Fetch {
    pub target: Option<u16>,
    /// 本房已提交或打开过选择窗的掉落。频道确认前可以继续找下一件，不能覆盖上一件。
    pub sent: BTreeSet<u16>,
    pub last_scan: i32,
    previous: i32,
}
impl Fetch {
    /// 新实例和换房从当前时钟开始，上一房的地面编号不能跨房引用。
    pub fn new(now: i32) -> Self {
        Self {
            target: None,
            sent: BTreeSet::new(),
            last_scan: now,
            previous: now,
        }
    }

    /// 884D54..884D84 以学习等级取两档视野，沿用 884F87 的 200 毫秒扫描间隔。
    pub fn select(
        &mut self,
        now: i32,
        info: &CreatureSkillInfo,
        level: u8,
        at: [i32; 3],
        map: &CNRDMap,
        drops: impl Iterator<Item = (u16, [i32; 3])>,
    ) -> Option<u16> {
        if now.wrapping_sub(self.last_scan) < 200 {
            return None;
        }
        self.last_scan = now;
        let range = *info
            .integers
            .get(usize::from(i32::from(level) >= info.learn))?;
        let mut best = range;
        let mut found = None;
        for (uid, to) in drops {
            if self.sent.contains(&uid) {
                continue;
            }
            let distance = crate::global::motion::GetDistanceObject(at, to, false);
            if distance < best && reachable(info, map, at, to) {
                best = distance;
                found = Some(uid);
            }
        }
        self.target = found;
        self.previous = now;
        found
    }

    /// 8848B7..8848D1 先下降，8850ED..885114 到达主动画中点后一帧抬起。
    pub fn pickup_motion(
        &mut self,
        info: &CreatureSkillInfo,
        follow: &mut Follow,
        up: bool,
        now: i32,
    ) -> Result<()> {
        let dz = *info
            .integers
            .get(2)
            .context("missing CRE pickup velocity")? as f32;
        let dt = now.wrapping_sub(follow.previous);
        follow.axes[0].velocity = 0.;
        follow.axes[1].velocity = 0.;
        let axis = &mut follow.axes[2];
        axis.advance(dt, None)?;
        axis.position = axis.position.max(0.);
        axis.velocity = if up { dz } else { -dz };
        follow.previous = now;
        Ok(())
    }

    /// 885065..8850AF 由 E80D7C、E80D78、E80D74 和 CRE 第四个整数确定速度上限。
    pub fn chase(
        &mut self,
        info: &CreatureSkillInfo,
        follow: &mut Follow,
        to: [i32; 3],
        now: i32,
    ) -> Result<bool> {
        let unit = *info.integers.get(3).context("missing CRE fetch speed")?;
        ensure!(unit > 0, "invalid CRE fetch speed");
        let dt = now.wrapping_sub(self.previous);
        self.previous = now;
        ensure!(dt >= 0, "creature fetch clock reversed");
        let start = follow.position();
        if to[0] != start[0] {
            follow.right = to[0] > start[0];
        }
        // 885051 从 +1F0 取得本体浮空高度。到达物品前不提前降落。
        let target = [to[0], to[1], info.floating_height];
        follow.chase_with_limits(
            target,
            false,
            [60000., 40000., 20000.].map(|v| v / unit as f32),
        );
        for (axis, goal) in follow.axes.iter_mut().zip(target) {
            let delta = goal as f32 - axis.position;
            axis.advance(dt, None)?;
            if delta == 0. || (goal as f32 - axis.position) * delta <= 0. {
                axis.position = goal as f32;
                axis.velocity = 0.;
            }
        }
        let foot = footprint(info, follow.position());
        Ok(foot.overlaps(&CollisionFootprint {
            position: to,
            width: 48,
            depth: 36,
            ..foot
        }))
    }
}

/// 宠物脚点由 CRE 的 [width] 指定，两轴不使用主人的装备或体型。
fn footprint(info: &CreatureSkillInfo, position: [i32; 3]) -> CollisionFootprint {
    CollisionFootprint {
        position,
        width: info.width[0],
        depth: info.width[1],
        team: 0,
        bounded_by_map: true,
    }
}

/// 884A80、884B22、884B4E 以横纵较长边为步数逐点查 MAP，通过不了的目标不进入追踪状态。
fn reachable(info: &CreatureSkillInfo, map: &CNRDMap, from: [i32; 3], to: [i32; 3]) -> bool {
    let steps = (from[0] - to[0]).abs().max((from[1] - to[1]).abs());
    (0..=steps).all(|i| {
        let coord = |k: usize| {
            if steps == 0 {
                from[k]
            } else {
                GetUniformVelocity(from[k] as f32, to[k] as f32, i, steps)
            }
        };
        map.can_place(&footprint(info, [coord(0), coord(1), 0]))
    })
}
