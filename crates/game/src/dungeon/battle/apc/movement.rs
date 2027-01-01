//! 4CEEA0 → 547660 使用独立目的地时钟。先从脚本设置的对象表选中心，再产生方向键。
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::{GetDirection, GetState};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsValidActiveStatus;
use super::super::ai::Actor;
use super::*;
use crate::character::state::CharacterState;

#[derive(Default)]
pub(in crate::dungeon::battle) struct Route {
    path: super::super::path::Path,
    next: i32,
    roam_until: i32,
    point: Option<[i32; 2]>,
    reverse: bool,
    friend: [i32; 3],
    monster: [i32; 2],
    bounds: [f32; 4],
    evade: i32,
    range: [i32; 2],
    offsets: [i32; 2],
    mode: Option<i32>,
}

/// 547CBB…547E56 四边逐项向中心折半，保留有符号除法的向零截断。
fn roam(
    center: [i32; 2],
    from: [i32; 2],
    right: bool,
    bounds: [f32; 4],
    valid: impl Fn([i32; 2]) -> bool,
    now: i32,
    until: &mut i32,
    mut random: impl FnMut() -> u32,
) -> Option<[i32; 2]> {
    let [mut a, mut b, c, d] = bounds.map(|v| v as i32);
    if right {
        std::mem::swap(&mut a, &mut b);
    }
    let mut offsets = [-a, b, -c, d];
    for (i, offset) in offsets.iter_mut().enumerate() {
        for _ in 0..10 {
            let mut point = center;
            point[i / 2] += *offset;
            if valid(point) {
                break;
            }
            *offset /= 2;
            if *offset == 0 {
                break;
            }
        }
    }
    let lo = [center[0] + offsets[0], center[1] + offsets[2]];
    let hi = [center[0] + offsets[1], center[1] + offsets[3]];
    if (0..2).any(|i| from[i] < lo[i] || from[i] > hi[i]) {
        return Some(std::array::from_fn(|i| (lo[i] + hi[i]) / 2));
    }
    if now.wrapping_sub(*until) < 0 {
        return None;
    }
    *until = now.wrapping_add(500);
    Some(std::array::from_fn(|i| {
        if hi[i] <= lo[i] {
            lo[i]
        } else {
            lo[i] + (random() % (hi[i] - lo[i]) as u32) as i32
        }
    }))
}

impl Route {
    /// 5454F0 搜索条件的默认半径来自 461C4000。
    pub(in crate::dungeon::battle) fn new(now: i32) -> Self {
        let mut route = Self {
            next: now,
            roam_until: now,
            ..Default::default()
        };
        route.reset();
        route
    }
    /// 新的目的地脚本不能沿用上一轮选中的友方编号。
    pub(in crate::dungeon::battle) fn reset(&mut self) {
        self.friend = [0; 3];
        self.monster[0] = 0;
        self.bounds = [f32::from_bits(0x461c4000); 4];
    }
    /// 545540、545560 将编号、敌我关系和选区保存在角色实例中。
    pub(in crate::dungeon::battle) fn parameter(&mut self, op: Operation) -> bool {
        match op {
            Operation::SetFriendCharacter(n) => self.friend[0] = n,
            Operation::SetFriendMonster(n) => self.friend[1] = n,
            Operation::SetFriendObject(n) => self.friend[2] = n,
            Operation::SetTargetMonster(n, team) => self.monster = [n, team],
            Operation::SetBound(area) => self.bounds = area.0,
            _ => return false,
        }
        true
    }
    /// 546520 在选中 10 时重新抽取两轴的距离。11 的偏移在上一轮已是 11 时更新。
    pub(in crate::dungeon::battle) fn select(
        &mut self,
        n: i32,
        mut random: impl FnMut() -> u32,
        range: Option<[i32; 4]>,
    ) {
        let [_, _, dx, dy] = range.unwrap_or_default();
        if n == 10 {
            self.range = std::array::from_fn(|_| (random() % 50) as i32 + 50);
        } else if self.mode == Some(11) {
            self.offsets = [dx, dy].map(|span| {
                if span <= 0 {
                    return 0;
                }
                let delta = (random() % span as u32) as i32;
                if random() % 2 == 1 { delta } else { -delta }
            });
        }
        self.mode = Some(n);
    }
    /// 546CE0…5471B3 搜索相同队伍、指定编号的最近对象。目标怪物另有三种队伍条件。
    fn find(
        &self,
        mode: i32,
        team: i32,
        from: [i32; 3],
        scene: &[(Option<[u16; 2]>, Actor)],
    ) -> Option<Actor> {
        scene
            .iter()
            .map(|v| v.1)
            .filter(|a| {
                a.alive
                    && match mode {
                        5 | 7 => a.team == team && a.kind == 1 && a.index == self.friend[0],
                        8 => a.team == team && a.kind == 3 && a.index == self.friend[2],
                        13 => {
                            a.team == team && matches!(a.kind, 2 | 5) && a.index == self.friend[1]
                        }
                        6 | 9 => {
                            matches!(a.kind, 2 | 5)
                                && a.index == self.monster[0]
                                && match self.monster[1] {
                                    -1 => a.team != team && a.team != 200,
                                    0 => a.team == 200,
                                    1 => a.team == team,
                                    _ => false,
                                }
                        }
                        _ => false,
                    }
            })
            .min_by_key(|a| crate::global::motion::GetDistanceObject(from, a.position, false))
    }
    /// 547885 的 +3F4 取 1 向左、2 向右。反向 400 可通行时清除记忆，本次仍按原方向跑。
    fn avoid(
        &mut self,
        [x, y]: [i32; 2],
        tx: i32,
        valid: impl Fn([i32; 2]) -> bool,
    ) -> (i32, bool) {
        let dx = (tx - x).abs();
        if dx > 400 {
            return (x, false);
        }
        if self.evade != 0 {
            let sign = self.evade;
            if valid([x - sign * 400, y]) {
                self.evade = 0;
            }
            return (x + sign * 400, true);
        }
        let left = valid([x - 20, y]);
        if !left || !valid([x + 20, y]) {
            if dx >= 200 {
                return (x, false);
            }
            self.evade = if left { -1 } else { 1 };
            return (x + self.evade * 400, true);
        }
        (if tx > x { x - 400 } else { x + 400 }, true)
    }
    /// 547660 共用的十四种落点计算。输入快照不保留活动对象引用。
    pub(in crate::dungeon::battle) fn calculate(
        &mut self,
        mode: i32,
        foot: crate::world::CollisionFootprint,
        facing: bool,
        target: Option<([i32; 3], i32, bool)>,
        source: Option<[u16; 2]>,
        scene: &[(Option<[u16; 2]>, Actor)],
        map: &CNRDMap,
        floating: i32,
        keep: i32,
        range: Option<[i32; 4]>,
        now: i32,
        confused: bool,
        run_mode: &mut bool,
        mut random: impl FnMut() -> u32,
    ) {
        let from = foot.position;
        let team = foot.team;
        let here = [from[0], from[1]];
        self.point = None;
        self.reverse = false;
        let other = self.find(mode, team, from, scene);
        let (to, width, right) = match mode {
            4 => (from, foot.width, facing),
            5..=9 | 13 => {
                let Some(center) = other else { return };
                (center.position, center.width, center.right)
            }
            // 54772C 按直接召唤来源的身份查找，缺失时不追随房主。
            12 => {
                let Some((_, center)) = scene
                    .iter()
                    .find(|(id, a)| source.is_some() && *id == source && a.alive)
                else {
                    return;
                };
                (center.position, center.width, center.right)
            }
            _ => {
                let Some(target) = target else { return };
                target
            }
        };
        let valid = |[x, y]: [i32; 2]| {
            IsMovablePosCollisionObject(
                map,
                &crate::world::CollisionFootprint {
                    position: [x, y, 0],
                    ..foot
                },
                floating,
                &[],
            )
        };
        let [x, y, _] = to;
        let sign = if from[0] < x { -1 } else { 1 };
        let point = match mode {
            0 | 5 | 6 | 12 | 13 => {
                let point = [x + sign * (width / 2), y];
                // 547C61…547CAA 仅直接来源具备 21h 时，在半宽落点附近以步长 3 搜索。
                if source.is_some() && scene.iter().any(|(id, a)| *id == source && a.kind == 3) {
                    crate::global::motion::SimpleMoveToNearMovablePos(point, 100, |x, y| valid([x, y])).unwrap_or(point)
                } else {
                    point
                }
            }
            1 => [x + sign * keep, y],
            2 => {
                // 547870…54787F 先保存自身 Y，退避与原地等待都只计算 X。
                let (retreat_x, run) = self.avoid(here, x, valid);
                *run_mode |= run;
                [retreat_x, here[1]]
            }
            3 | 4 | 7..=9 => {
                let Some(point) = roam(
                    [x, y],
                    here,
                    right,
                    self.bounds,
                    valid,
                    now,
                    &mut self.roam_until,
                    &mut random,
                ) else {
                    return;
                };
                point
            }
            10 => {
                let [dx, dy] = self.range;
                let offset = if (x - from[0]).abs() < dx {
                    0
                } else if (y - from[1]).abs() >= dy {
                    from[1] - y
                } else {
                    let delta = if from[1] < y { -dy } else { dy };
                    if valid([from[0], y + delta]) {
                        delta
                    } else {
                        -delta
                    }
                };
                [x, y + offset]
            }
            11 => {
                // 5473AE 清零扰动，5477CF 和 547822 在第一次选中 11 就叠加基准距离。
                let [dx, dy, ..] = range.unwrap_or_default();
                [x + sign * (dx + self.offsets[0]), y + dy + self.offsets[1]]
            }
            _ => here,
        };
        if point.contains(&-1) {
            return;
        }
        self.reverse = confused && random() as i32 % 100 < 60;
        self.point = Some(point);
    }

    /// 7ABC24 在没有有效落点时跳过移动请求，不能把原地等待和取点失败混为一谈。
    pub(in crate::dungeon::battle) fn has_destination(&self) -> bool {
        self.point.is_some()
    }

    /// 54807C 只翻转移动方向，原目标和定时器不变。
    pub(in crate::dungeon::battle) fn destination(&self, from: [i32; 3]) -> [i32; 3] {
        let Some([x, y]) = self.point else {
            return from;
        };
        if self.reverse {
            [2 * from[0] - x, 2 * from[1] - y, from[2]]
        } else {
            [x, y, from[2]]
        }
    }

    /// 545A60 与 4D10DF 即便 KEY 正在执行也推进到期时钟，只有空闲时重算落点。
    pub(super) fn advance(
        &mut self,
        p: &mut PlayerCharacter,
        t: Option<Target<'_>>,
        source: Option<[u16; 2]>,
        map: &CNRDMap,
        now: i32,
        ai: &mut Controller,
        team: i32,
        scene: &[(Option<[u16; 2]>, Actor)],
        devices: &mut crate::input::BindingInputContext,
    ) {
        let r = &mut p.runtime;
        let from = r.position();
        let here = [from[0], from[1]];
        let due = now.wrapping_sub(self.next) >= 0;
        if due {
            self.next = now.wrapping_add(ai.scripts.character.pattern.destination_term);
        }
        if ai.playing() {
            self.point = None;
            return;
        }
        if due {
            self.point = None;
            let Some(mode) = self.mode else { return };
            let mut foot = r.collision_footprint();
            foot.team = team;
            let mut run = false;
            self.calculate(
                mode,
                foot,
                GetDirection(&r.resources) == MovementDirection::Right,
                t.map(|t| (t.position(), t.width(), t.right())),
                source,
                scene,
                map,
                r.floating_height,
                ai.scripts.character.pattern.keep_distance,
                ai.scripts.character.profile.keep_range,
                now,
                IsValidActiveStatus(r, ActiveStatus::Confuse),
                &mut run,
                || r.damage.random_value(),
            );
            if run {
                ai.movement = Some(1);
            }
            if self.point.is_none() {
                return;
            }
        }
        let Some(point) = self.point else { return };
        let run = ai.movement == Some(1);
        let threshold = if run { 10 } else { 5 };
        let direction = if (0..2).all(|i| (point[i] - here[i]).abs() <= threshold) {
            [0; 2]
        } else {
            self.path.direction(map, here, point, r.floating_height > 0)
        };
        let mut moving = false;
        for (axis, delta) in direction.into_iter().enumerate() {
            if delta != 0 {
                devices.primary.set_key(
                    (axis as i32) * 2 + i32::from((delta > 0) ^ self.reverse),
                    true,
                );
                moving = true;
            }
        }
        if !moving {
            ai.movement = Some(0);
        }
        let next = if run && moving {
            CharacterState::Running
        } else {
            CharacterState::Standing
        };
        if matches!(
            GetState(&r.action),
            CharacterState::Standing | CharacterState::Running
        ) && GetState(&r.action) != next
            && r.queue.pending.is_none()
        {
            AddSetStatePacketActiveObject(&mut r.queue, next, vec![], 0, r.controlling);
        }
    }
}
