//! 5D02C0 至 5D0750 的增伤、牵引和结束拘束分别计时。每次投网只共享来源动作时钟。
use crate::global::animation::{GetAnimationFrameIndex, GetFrameStartTime};
use crate::global::motion::{GetUniformVelocity, IsMovablePosCollisionObject};
use crate::global::object::GetState;
use crate::global::skill::{GetAttackBonusRate, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsValidActiveStatus;
use super::{ActiveStatus, BrawlerStrikes, Cell, CharacterRuntime, CharacterState, Rc};
use dnf_pvf::equipment::ChangeStatus;
use crate::{
    animation::CNRDAnimation,
    character::StateRequestQueue,
    world::{CNRDMap, PassiveObjectCollision},
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default)]
pub(super) struct Web {
    percent: i32,
    frame: usize,
    elapsed: i32,
    end: i32,
    release: Option<i32>,
    lost: bool,
}
impl Web {
    /// 6F79FC 重新开始施放即分配新的来源，前一次命中的对象仍持有原计时。
    pub(super) fn new(percent: i32) -> Self {
        Self {
            percent,
            ..Self::default()
        }
    }
    /// 5D064C、5D068C 使用角色主体已经结算的速度和停顿。
    pub(super) fn motion(clock: &CNRDAnimation, percent: i32) -> Self {
        Self {
            percent,
            frame: GetAnimationFrameIndex(clock).unwrap_or_default(),
            elapsed: clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms()),
            end: GetFrameStartTime(clock, 8),
            ..Self::default()
        }
    }
    /// 6ECC33 停止牵引，留下 5D0500 的拘束结束时刻。
    pub(super) fn exit(self, now: i32, delay: i32) -> Self {
        Self {
            release: Some(now.wrapping_add(delay)),
            ..self
        }
    }
}

impl BrawlerStrikes {
    /// 5D0310 在动作结束后仍按施放者当前技能和装备计算，最后一个受体撤销后不再取列。
    pub(in crate::jobs::fighter) fn refresh_bonus(
        &mut self,
        r: &CharacterRuntime,
        m: &mut crate::skill::SkillModifierChain,
    ) {
        if self.retired.is_empty() {
            return;
        }
        let mut percent = None;
        self.retired.retain(|source| {
            let Some(web) = source.upgrade() else {
                return false;
            };
            let percent = *percent.get_or_insert_with(|| {
                GetSkill(&r.skills, super::WEB).map_or(0, |s| GetAttackBonusRate(s, 5, Some(m)))
            });
            web.set(Web {
                percent,
                ..web.get()
            });
            true
        });
    }
    /// 弱引用不延长已经移除的受体和独立 0E 状态的生命周期。
    pub(in crate::jobs) fn lose_targets(&mut self) {
        for web in self.retired.drain(..).filter_map(|w| w.upgrade()) {
            web.set(Web {
                lost: true,
                ..web.get()
            });
        }
        if let Some(web) = self.web.take() {
            web.set(Web {
                lost: true,
                ..web.get()
            });
        }
        self.pending = None;
    }
}

impl Drop for BrawlerStrikes {
    /// 来源角色在 05 退出前注销时，不能让最后一帧的牵引留在受体。
    fn drop(&mut self) {
        self.lose_targets();
    }
}

struct Binding {
    source: Rc<Cell<Web>>,
    order: u64,
    start: i32,
    destination: [i32; 2],
    pull: bool,
    // 5D0750 每次都追加。来自同一次动作、同一受体的记录共用退出时间和期限。
    records: usize,
    motion: Option<([i32; 2], i32)>,
    bonus: Option<bool>,
}
#[derive(Default)]
pub(crate) struct Target {
    // 578FA4 读 FD63D8[0]=0。57A020 仅去掉同一指针，独立创建的同类附加按序保留。
    web: Vec<Binding>,
    sting: Vec<(ChangeStatus, i32)>,
    // 当前状态九是否由网维持，独立于未到期、等待再次进入状态九的附加实例。
    web_held: bool,
    release_requested: bool,
}

impl Target {
    /// 仅有牵引或硬直变化的受体需要查询本帧坐标、异常槽和动作状态。
    pub(crate) fn active(&self) -> bool {
        !self.web.is_empty() || !self.sting.is_empty()
    }
    /// 6FB0F0、6FB1F0 在同一受体安装独立的增伤和牵引。固定物只禁止后者。
    pub(super) fn attach_web(
        &mut self,
        source: Rc<Cell<Web>>,
        destination: [i32; 2],
        start: i32,
        pull: bool,
    ) {
        self.web.push(Binding {
            source,
            order: crate::character::appendage_order(),
            start,
            destination,
            pull,
            records: 0,
            motion: None,
            bonus: Some(false),
        });
    }
    /// 6FC440 安装 34 号百分比变化，不回写角色装备或怪物模板。
    pub(super) fn attach_sting(&mut self, change: i32, duration: i32, now: i32) {
        let row = crate::global::status::CreateChangeStatus(34, true, change as f32);
        self.sting.push((row, now.wrapping_add(duration)));
    }
    /// 6E1290 经 DCFEFC 的 +50 调 5B5FC0。每针独立，来源是攻击者，不借受体的技能名。
    pub(crate) fn status_changes(&self, now: i32) -> impl Iterator<Item = (&ChangeStatus, i32)> {
        self.sting.iter().filter_map(move |(change, end)| {
            let left = end.wrapping_sub(now);
            (left > 0).then_some((change, left))
        })
    }
    /// 6FC4B0 在进入状态四时移除。
    pub(crate) fn fall(&mut self) {
        self.sting.clear();
    }
    /// 5B0A80 的百分比与现有的 +260 相加，再由硬直消费者乘基值，装备和状态只截断一次。
    pub(crate) fn recovery_bonus(&self) -> f32 {
        self.sting
            .iter()
            .fold(0., |v, (change, _)| v + change.value * 0.01)
    }
    /// 5D0310 按 32 位有符号乘法、除法计算增量。同一击未激活的增伤不反作用于自身。
    #[cfg(test)]
    pub(super) fn damage(&self, value: i32) -> i32 {
        self.adjust_damage(value, std::iter::empty())
    }
    /// 4C5DB0 只遍历一次附加表。按挂接序号合并 5CC270 和 5D0310，无需临时排序或分配。
    pub(crate) fn adjust_damage(
        &self,
        value: i32,
        reductions: impl Iterator<Item = (u64, i32)>,
    ) -> i32 {
        self.adjust_damage_with(value, reductions, |_, v| v)
    }
    /// 4C5DB0 保持每项附加的先后顺序，插入其他 +30 消费者时也只遍历一次。
    pub(crate) fn adjust_damage_with(
        &self,
        mut value: i32,
        reductions: impl Iterator<Item = (u64, i32)>,
        mut before: impl FnMut(u64, i32) -> i32,
    ) -> i32 {
        use crate::jobs::common::reduce_damage;
        let mut reductions = reductions.peekable();
        // 4C1C82 → 4C5DB0 循序传递同一伤害指针，各阶段单独截断。
        for web in &self.web {
            let clock = web.source.get();
            if !clock.lost && web.bonus == Some(true) {
                while let Some((order, percent)) =
                    reductions.next_if(|&(order, _)| order < web.order)
                {
                    value = reduce_damage(before(order, value), percent);
                }
                value = before(web.order, value);
                value = value.wrapping_add(value.wrapping_mul(clock.percent) / 100);
            }
        }
        for (order, percent) in reductions {
            value = reduce_damage(before(order, value), percent);
        }
        before(u64::MAX, value)
    }
    /// 5D05E7 的状态九与 5D0500 联动。
    pub(crate) fn held(&self) -> bool {
        self.web_held
    }
    /// 5D0500 只消费一次。即使随后附加表已空，也不能把本次恢复用于别的拘束。
    pub(crate) fn take_release_request(&mut self) -> bool {
        std::mem::take(&mut self.release_requested)
    }
    /// 5D05E7、5D0549 复用 4FC5B0 队列。观察端计算相同的位移和期限，由受体控制者发出 05。
    fn request_state(&mut self, queue: &mut StateRequestQueue, down: bool, controlling: bool) {
        let release = self.take_release_request();
        if self.held() && !down {
            AddSetStatePacketActiveObject(queue, CharacterState::Down, vec![], 3, controlling);
        } else if down && release {
            AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, controlling);
        }
    }
    /// 回放单次 5D06E8 受阻，不改变此前已登记的状态九和增伤。
    #[cfg(test)]
    pub(super) fn stop_pull(&mut self) {
        for b in &mut self.web {
            b.pull = false;
        }
    }
    /// 无地图的原指令样本沿用相同的受体循环。
    #[cfg(test)]
    pub(super) fn advance(
        &mut self,
        now: i32,
        position: [i32; 3],
        alive: bool,
        fall: bool,
        held: bool,
        bound: bool,
    ) -> Option<[i32; 2]> {
        self.advance_checked(now, position, alive, fall, held, bound, |_| true)
    }
    /// 5D06E8 只结束当前受阻的牵引。其余来源从上一项已经写入的位置继续。
    pub(crate) fn advance_checked(
        &mut self,
        now: i32,
        mut position: [i32; 3],
        alive: bool,
        fall: bool,
        held: bool,
        bound: bool,
        mut passable: impl FnMut([i32; 2]) -> bool,
    ) -> Option<[i32; 2]> {
        if !alive {
            *self = Self::default();
            return None;
        }
        self.sting
            .retain(|&(_, end)| !fall && now.wrapping_sub(end) < 0);
        self.release_requested = false;
        let mut requested = false;
        let mut remaining = false;
        let mut moved = None;
        self.web.retain_mut(|b| {
            let clock = b.source.get();
            // 6ECC33 的定时对象在 579780 清来源后继续运行。5D053C 未见 9 时不会消费到期记录。
            if let Some(end) = clock.release {
                b.pull = false;
                if b.records != 0 && held && now.wrapping_sub(end) >= 0 {
                    b.records = 0;
                    self.release_requested = true;
                }
            } else if clock.lost {
                return false;
            }
            if clock.lost {
                b.bonus = None;
            }
            // 5D05E7..5D0606 排队后才追加。观察者与同帧其他来源也读尚未应用 05 的状态。
            if b.pull && bound && !held {
                requested = true;
                b.records += 1;
            }
            remaining |= b.records != 0;
            if let Some(point) = b.advance(now, position, bound) {
                if passable(point) {
                    position[..2].copy_from_slice(&point);
                    moved = Some(point);
                } else {
                    b.pull = false;
                }
            }
            b.pull || b.records != 0 || b.bonus.is_some()
        });
        // 同一帧的多个 +2A0(9) 或 +2A0(0) 均无参数且同优先级，4FC5B0 只留下最后一项。
        if held && self.web_held && !remaining {
            self.release_requested = true;
        }
        self.web_held = requested || (held && self.web_held && !self.release_requested);
        moved
    }
}
impl Binding {
    /// 5D0480 等待 0E 束缚最多 500 毫秒。5D0570 另取帧七、八之间的动作时钟。
    fn advance(&mut self, now: i32, position: [i32; 3], bound: bool) -> Option<[i32; 2]> {
        let b = self;
        let clock = b.source.get();
        b.bonus = match b.bonus {
            Some(false) if now.wrapping_sub(b.start) < 500 => Some(bound),
            Some(true) if bound => Some(true),
            _ => None,
        };
        if !b.pull {
            return None;
        }
        if let Some((origin, t)) = b.motion {
            let point = std::array::from_fn(|i| {
                GetUniformVelocity(
                    origin[i] as f32,
                    b.destination[i] as f32,
                    clock.elapsed - t,
                    clock.end - t)
            });
            if clock.elapsed >= clock.end {
                b.pull = false;
            }
            Some(point)
        } else {
            if bound && clock.frame >= 7 {
                b.motion = Some(([position[0], position[1]], clock.elapsed));
            }
            None
        }
    }
}
impl CharacterRuntime {
    /// 5D06E2 以受体通行信息检查一次 XY，只有目标的控制端发送拘束和恢复。
    pub(crate) fn advance_brawler_target(
        &mut self,
        now: i32,
        map: Option<&CNRDMap>,
        objects: &[PassiveObjectCollision],
    ) {
        if !self.damage.brawler.active() {
            return;
        }
        let down = GetState(&self.action) == CharacterState::Down;
        let bound = IsValidActiveStatus(self, ActiveStatus::Hold);
        let mut foot = self.collision_footprint();
        if let Some([x, y]) = self.damage.brawler.advance_checked(
            now,
            self.position(),
            !self.hp.dead,
            GetState(&self.action) == CharacterState::Damage,
            down,
            bound,
            |[x, y]| {
                foot.position = [x, y, 0];
                map.is_none_or(|map| IsMovablePosCollisionObject(map, &foot, self.floating_height, objects))
            },
        ) {
            self.physics.axes[0].position = x as f32;
            self.physics.axes[1].position = y as f32;
        }
        self.damage
            .brawler
            .request_state(&mut self.queue, down, self.controlling);
    }
}
