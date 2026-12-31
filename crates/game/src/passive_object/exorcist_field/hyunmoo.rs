//! 6AAD10 选敌、6AB910 命中后抓取，5E3540 将属性投影给本次被抓对象。

const HYUNMOO_APPEAR: u8 = crate::passive_object::state::FIRST_CUSTOM;
const HYUNMOO_IDLE: u8 = 3;
pub(super) const HYUNMOO_POUNCE: u8 = 4;
pub(super) const HYUNMOO_HOLD: u8 = 5;
const HYUNMOO_RELEASE: u8 = 6;
pub(super) const HYUNMOO_LEAVE: u8 = 7;

use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{
    AnimationProc, GetAnimationFrameIndex, GetFrameStartTime, SetAnimationCurrentTimeByFrame,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetZPos, ObjectPosition};
use super::*;
use crate::{
    character::grab::{HoldShake, Suspension},
    interval_timer::IntervalTimer,
};
use std::collections::BTreeSet;

/// 同一帧共享的受体资格与受控物件号，6AAC00 从活动对象的所有附加中查 CNHyunMooHold。
#[derive(Default)]
pub(crate) struct HyunMooTargets {
    pub(crate) allowed: BTreeSet<Identity>,
    pub(crate) fixed: BTreeSet<Identity>,
    pub(crate) monsters: BTreeMap<Identity, crate::world::CollisionFootprint>,
    pub(crate) held: BTreeMap<Identity, Vec<Identity>>,
}

impl HyunMooTargets {
    /// 6AACDD 跳过自己的抓取附加，6AB73D 只比较另一只玄武和自身 +44 的对象号，相同也松开。
    pub(super) fn releases_for_other(&self, target: Identity, source: Identity) -> bool {
        self.held
            .get(&target)
            .and_then(|holders| holders.iter().find(|&&o| o != source))
            .is_some_and(|other| other[1] <= source[1])
    }
}

struct Shake {
    input: HoldShake,
    remaining: i32,
}

pub(super) struct HyunMoo {
    speed: [i32; 2],
    cooldown: i32,
    search: i32,
    rates: [i32; 4],
    escape: [i32; 2],
    hold_ms: i32,
    amounts: [i32; 2],
    target: Option<Identity>,
    failed: Option<Identity>,
    pub(super) held: Option<Identity>,
    next: Option<i32>,
    move_timer: Option<IntervalTimer>,
    previous_scan: i32,
    jumped: bool,
    holding: Option<i32>,
    kind: Option<TargetKind>,
    room: Option<Arc<HyunMooTargets>>,
    shake: Option<Shake>,
    binding: Option<Suspension>,
    blocked: bool,
    moving: bool,
    radius: i32,
}

impl HyunMoo {
    /// 6AA604…6AA79F 按物件附加区本身读速度、时钟、怪物分档、两种防御量。
    pub(super) fn read(
        r: &mut dnf_protocol::Reader<'_>,
        hp: i32,
    ) -> Result<(i32, i32, Mode, ChangeStatus)> {
        let speed = [r.u16()?, r.u16()?].map(i32::from);
        let cooldown = i32::from(r.u16()?);
        let search = i32::from(r.u16()?);
        let rates = [r.u8()?, r.u8()?, r.u8()?, r.u8()?].map(i32::from);
        let escape = [r.u8()?, r.u8()?].map(i32::from);
        let duration = r.u32()? as i32;
        let hold_ms = i32::from(r.u16()?);
        let regen = change(stat::MP_REGEN, false, f32::from(r.u16()?));
        let amounts = [r.u32()? as i32, r.u32()? as i32];
        Ok((
            hp,
            duration,
            Mode::HyunMoo(Self {
                speed,
                cooldown,
                search,
                rates,
                escape,
                hold_ms,
                amounts,
                target: None,
                failed: None,
                held: None,
                next: None,
                move_timer: None,
                previous_scan: 0,
                jumped: false,
                holding: None,
                kind: None,
                room: None,
                shake: None,
                binding: None,
                blocked: false,
                moving: false,
                radius: 0,
            }),
            regen,
        ))
    }

    /// 6AA850 根据受体类别依次选倍率，BC7400 在连按次数增加时缩短拘束，保留松口动画。
    fn duration(&self, escape_count: i32, res: &Resources) -> Result<i32> {
        let rate = match self.kind {
            Some(TargetKind::Hell) => Some(self.rates[3]),
            Some(TargetKind::Special) => Some(self.rates[1]),
            Some(TargetKind::Boss) => Some(self.rates[2]),
            Some(TargetKind::Champion) => Some(self.rates[0]),
            _ => None,
        };
        let total = rate.map_or(self.hold_ms, |rate| self.hold_ms * rate / 100);
        let end = total * self.escape[0] / 100;
        let time = GetUniformVelocity(total as f32, end as f32, escape_count, self.escape[1]);
        let release: i32 = res
            .clip(13)?
            .clip
            .frames
            .iter()
            .take(7)
            .map(|f| f.delay_ms)
            .sum();
        Ok((time - release).max(0))
    }

    /// 5E3554、5E3585 在目标侧按类别一除回场景倍率，4AE378 从当前的装备防御扣除。
    pub(super) fn defense(&mut self, actors: &[AuraActor], out: &mut AuraChanges) {
        if let Some(t) = self.held
            && actors.iter().any(|a| a.identity == t && !a.excluded)
        {
            self.kind = out.targets.get(&t).map(|x| x.0).or_else(|| {
                let &(None, kind) = out.monster_types.get(&t)? else {
                    return None;
                };
                Some(TargetKind::monster(0, kind, false, &[]))
            });
        }
    }

    /// 6AB953 取同一房间活动目标，拒绝同队角色、固定受体以及非角色怪物的网络号。
    fn receiver(&self, o: &PassiveObject, packed: i32) -> Option<Identity> {
        let subject = crate::action::Subject {
            frame: 0,
            me: o.candidate(),
            objects: &o.scene,
            master: o.master,
            hit: None,
            attacker: None,
            removed: None,
        };
        subject.enemies().filter_map(|t| t.network).find(|id| {
            field::packed(*id) == packed
                && self
                    .room
                    .as_ref()
                    .is_none_or(|room| !room.fixed.contains(id))
        })
    }

    /// 6AA3D3 只接受场景当前存在的受体，连续 05h 不可抢占已建立的抓取。
    pub(super) fn accepts(&self, o: &PassiveObject, state: u8, args: &[i32]) -> bool {
        if state == HYUNMOO_HOLD {
            return o.received_state == Some(HYUNMOO_POUNCE)
                && args.len() == 1
                && self.receiver(o, args[0]).is_some();
        }
        args.is_empty()
            && matches!(
                (o.received_state, state),
                (Some(HYUNMOO_APPEAR | HYUNMOO_POUNCE | HYUNMOO_RELEASE), HYUNMOO_IDLE) | (Some(HYUNMOO_IDLE), HYUNMOO_POUNCE) | (Some(HYUNMOO_HOLD), HYUNMOO_RELEASE) | (Some(HYUNMOO_APPEAR..=HYUNMOO_RELEASE), HYUNMOO_LEAVE)
            )
    }

    /// 6AA2C0…6AA4FF 的附层按状态逐套切换。返身动作到第七帧才解除目标。
    pub(super) fn state(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        state: u8,
        args: &[i32],
        now: i32,
        start: bool,
        radius: i32,
    ) -> Result<()> {
        let old = o.received_state;
        ensure!(
            start || self.accepts(o, state, args),
            "invalid HyunMoo state"
        );
        self.radius = radius;
        let binding = if state == HYUNMOO_HOLD {
            self.receiver(o, args[0])
        } else {
            None
        };
        // 6AA19F…6AA1B5 离开追踪时停两条水平轴，空中换动作仍由原垂直轴落地。
        if state != HYUNMOO_HOLD {
            o.motion.velocity[..2].fill(0.);
        }
        o.attack_enabled = state == HYUNMOO_POUNCE;
        self.jumped = false;
        self.moving = false;
        match state {
            HYUNMOO_APPEAR => {
                o.enable_native_physics();
                // 6ABB76…6ABB96 在物件实例上装入重力并清 +538。落地仍通知移动碰撞，
                // 4AB36D 跳过销毁，扑空、咬住和松口由各自的动作决定下一状态。
                o.z_acceleration = Some(res.sd.int("hm attack gravity")?);
                o.vanish_on_collision = false;
                res.attach(o, 0, 1, 0, false, 1., now)?;
                // 6ABBAC…6ABBC5 初始化时登记一次进场音，不随待机动画循环。
                o.class_sound("HYUN_IN");
            }
            HYUNMOO_IDLE => {
                if old == Some(HYUNMOO_POUNCE) {
                    self.failed = self.target;
                }
                if old != Some(HYUNMOO_APPEAR) {
                    self.next = Some(now.wrapping_add(self.cooldown));
                }
                self.target = None;
                self.held = None;
                self.holding = None;
                self.move_timer = Some(IntervalTimer::new(
                    res.sd.int("hm set direction term")?,
                    -1,
                    true,
                    true,
                ));
                self.previous_scan = 0;
                res.motion(o, 1, now)?;
                res.attach(o, 2, 1, 0, false, 1., now)?;
            }
            HYUNMOO_POUNCE => {
                res.motion(o, 5, now)?;
                res.attach(o, 6, 1, 0, false, 1., now)?;
                o.history.reset_for_attack();
            }
            HYUNMOO_HOLD => {
                // 6AA41F、4D9A80 从扑咬动作已播放的位置续播，保持尚未落地的运动轴。
                let elapsed = o
                    .animation
                    .as_ref()
                    .map_or(0, |c| c.frame_start_ms + c.frame_elapsed_ms());
                self.held = binding;
                self.shake = None;
                self.binding = None;
                self.blocked = false;
                self.kind = None;
                self.holding = None;
                self.failed = None;
                res.motion(o, 7, now)?;
                res.attach(o, 8, 1, 0, false, 1., now)?;
                if let Some(c) = o.animation.as_mut() {
                    c.sample_elapsed(elapsed, now)?;
                }
                if let Some(layer) = o.attached.last_mut() {
                    layer.clock.sample_elapsed(elapsed, now)?;
                }
            }
            HYUNMOO_RELEASE => {
                // 6AB780 到松口第五帧才停止这组声音，不能随状态五的本体提前退出。
                let group = o.motion_sound_group.take();
                let motion = res.motion(o, 13, now);
                o.motion_sound_group = group;
                motion?;
                res.attach(o, 14, 1, 0, false, 1., now)?;
            }
            HYUNMOO_LEAVE => {
                self.held = None;
                self.target = None;
                o.damage_box_enabled = false;
                res.motion(o, 16, now)?;
                res.attach(o, 17, 1, 0, false, 1., now)?;
                o.class_sound("HYUN_OUT");
            }
            _ => unreachable!(),
        }
        if state == HYUNMOO_APPEAR {
            self.floor(o, res, now)?;
        }
        if state == HYUNMOO_LEAVE {
            res.cycle_ground(o, now, true)?;
        }
        Ok(())
    }

    /// 6AAF9E…6AB011 仅第一张地面动画乘当前半径比例。
    fn floor(&self, o: &mut PassiveObject, res: &Resources, now: i32) -> Result<()> {
        res.attach(o, 18, -2, 0, true, self.radius as f32 * (1. / 224.), now)?;
        res.attach(o, 19, -1, 0, true, 1., now)
    }

    /// +310 和 4BA8B0 允许受击类别一。+30C 的抛投限制不额外用于本抓取。
    fn can_hold(&self, o: &PassiveObject, key: Key, id: Identity) -> bool {
        match &self.room {
            Some(room) => room.allowed.contains(&id) && !room.held.contains_key(&id),
            None => o.hold_targets.iter().any(|h| h.key == key && h.hittable),
        }
    }

    /// 6AAE24…6AAF2D 先按距离过滤，再按最大 HP、重选和上次扑空的加减项排序。
    fn select(
        &self,
        o: &PassiveObject,
        res: &Resources,
        reference_hp: Option<i32>,
    ) -> Result<Option<Identity>> {
        let me = o.candidate();
        let subject = crate::action::Subject {
            frame: 0,
            me,
            objects: &o.scene,
            master: o.master,
            hit: None,
            attacker: None,
            removed: None,
        };
        let hp_bonus = res.sd.int("hm hp max distance bonus")?;
        let repeat = res.sd.int("hm retarget distance bonus")?;
        let fail = res.sd.int("hm fail target distance penalty")?;
        let mut best = None;
        for c in subject.enemies() {
            let Some(id) = c.network else { continue };
            let mut score = crate::global::motion::GetDistanceObject(me.position, c.position, false);
            if score > self.search || !self.can_hold(o, c.key, id) {
                continue;
            }
            if let (Some(hp), Some(reference)) = (c.max, reference_hp.filter(|v| *v > 0)) {
                score -= hp.wrapping_mul(hp_bonus) / reference;
            }
            if Some(id) == self.target {
                score -= repeat;
            }
            if Some(id) == self.failed {
                score += fail;
            }
            if best.is_none_or(|(old, _)| score < old) {
                best = Some((score, id));
            }
        }
        Ok(best.map(|v| v.1))
    }

    /// 6A9E4B…6A9F60 取两轴所需时间较大者重算速度，避免斜向移动超出原上限。
    fn chase(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        parent: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let [x, y, _] = o.position();
        let goal = o
            .scene
            .iter()
            .find(|t| self.target.is_some() && t.network == self.target && t.alive);
        let (dx, dy) = if let Some(t) = goal {
            let d = t.position[0] - x;
            o.motion.right = d >= 0;
            (
                d.signum() * (d.abs() - res.sd.int("hm chase target offset")?).max(0),
                t.position[1] - y,
            )
        } else {
            let offset = res.sd.int("hm chase parent offset")?;
            let facing = o
                .scene
                .iter()
                .find(|c| Some(c.key) == o.master)
                .is_some_and(|c| c.right);
            let dest = [
                parent[0] + if facing { offset } else { -offset },
                parent[1],
                0,
            ];
            if crate::global::motion::GetDistanceObject(o.position(), dest, false) <= res.sd.int("hm parent stop distnace")? {
                (0, 0)
            } else {
                (dest[0] - x, dest[1] - y)
            }
        };
        let duration = [dx, dy]
            .into_iter()
            .zip(self.speed)
            .filter(|(_, s)| *s > 0)
            .map(|(v, s)| v.abs() * 1000 / s)
            .max()
            .unwrap_or(0);
        for (i, d) in [dx, dy].into_iter().enumerate() {
            o.motion.velocity[i] = if duration > 0 && self.speed[i] > 0 {
                d as f32 * 1000. / duration as f32
            } else {
                0.
            };
        }
        if dx != 0 {
            o.motion.right = dx > 0;
        }
        self.walk(o, res, now)
    }

    /// 6AB0FF 根据实际运动轴决定待机与追踪，观察席使用 04h 收到的速度。
    fn walk(&mut self, o: &mut PassiveObject, res: &Resources, now: i32) -> Result<()> {
        let moving = o.motion.velocity[..2].iter().any(|v| *v != 0.);
        if self.moving != moving {
            self.moving = moving;
            let motion = if self.moving { 3 } else { 1 };
            res.motion(o, motion, now)?;
            res.attach(o, motion + 1, 1, 0, false, 1., now)?;
        }
        Ok(())
    }

    /// 6AB333、6AB7EE 用剩余的动作帧时长发起一次跳跃。速度由公共运动轴按重力积分。
    fn jump(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        elapsed: i32,
        release: bool,
    ) -> Result<()> {
        let clock = o.animation.as_ref().context("missing HyunMoo animation")?;
        let end = GetFrameStartTime(clock, if release { 10 } else { 4 });
        let span = end - elapsed;
        if span <= 0 {
            return Ok(());
        }
        // 观察席可能刚收到静止时的零加速度，起跳仍从同版 SD 取重力。
        let g = res.sd.int("hm attack gravity")?;
        o.z_acceleration = Some(g);
        let distance = res.sd.int(if release {
            "hm hold end move distance"
        } else {
            "hm attack move distnace"
        })?;
        o.motion.velocity[0] =
            (if o.motion.right { distance } else { -distance }) as f32 * 1000. / span as f32;
        o.motion.velocity[2] = -(g as f32) * (span / 2) as f32 / 1000.;
        if !release {
            o.class_sound("HYUN_JUMP");
        }
        self.jumped = true;
        Ok(())
    }

    /// 6AA9B0 已按原版计数器分过组，不能再按本地按键数重复换算。
    pub(super) fn escape_count(&self) -> i32 {
        self.shake
            .as_ref()
            .map_or(0, |s| self.escape[1] + 1 - s.remaining)
    }

    /// 5E23C0 → AD89C0 以被抓对象的投影点及玄武主体帧绘制 ETC 11、15，不生成新命中。
    fn receiver_layer(
        &self,
        o: &mut PassiveObject,
        res: &Resources,
        state: u8,
        now: i32,
    ) -> Result<()> {
        let index = if state == HYUNMOO_RELEASE { 15 } else { 11 };
        let clip = res.clip(index)?;
        let Some(id) = self.held.filter(|_| self.holding.is_some()) else {
            o.attached.retain(|a| a.path != clip.path);
            return Ok(());
        };
        let Some(point) = self.binding.map(|b| b.position).or_else(|| {
            o.scene
                .iter()
                .find(|c| c.network == Some(id))
                .map(|c| c.position)
        }) else {
            return Ok(());
        };
        if !o.attached.iter().any(|a| a.path == clip.path) {
            res.attach(o, index, -1, 0, false, 1., now)?;
        }
        let pos = o.position();
        let Some(layer) = o.attached.iter_mut().find(|a| a.path == clip.path) else {
            return Ok(());
        };
        layer.clock.detach_on_finish = false;
        layer.offset = [
            (point[0] - pos[0]) * if o.motion.right { 1 } else { -1 },
            point[1] + 1 - pos[1] + pos[2] - point[2],
        ];
        if let Some(frame) = o.animation.as_ref().and_then(|a| GetAnimationFrameIndex(a))
            && GetAnimationFrameIndex(&layer.clock) != Some(frame)
        {
            SetAnimationCurrentTimeByFrame(&mut layer.clock, frame as i32, now)?;
            AnimationProc(&mut layer.clock, now)?;
        }
        Ok(())
    }

    /// 6AB01D…6AB900 追踪、扑咬、持续拘束、松口和注销分别读取自己的时钟。
    pub(super) fn advance(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        state: u8,
        phase_at: i32,
        now: i32,
        parent: [i32; 3],
        alive: bool,
        expired: bool,
        finished: bool,
        reference_hp: Option<i32>,
    ) -> Result<Option<(u8, Vec<i32>)>> {
        if state != HYUNMOO_LEAVE {
            res.cycle_ground(o, now, false)?;
        }
        if state == HYUNMOO_IDLE && o.remote {
            self.walk(o, res, now)?;
            return Ok(None);
        }
        let elapsed = now.wrapping_sub(phase_at);
        let frame = o
            .animation
            .as_ref()
            .and_then(|a| GetAnimationFrameIndex(a))
            .unwrap_or(0);
        // 6AB3C2、6AB873 的两次跳跃在落地时均停止水平位移，不能滑到整段动画结束。
        if matches!(state, HYUNMOO_POUNCE | HYUNMOO_RELEASE) && self.jumped && GetZPos(o) == 0 && o.motion.velocity[2] <= 0. {
            o.motion.velocity[0] = 0.;
        }
        let exists = |id: Option<Identity>| {
            id.is_some() && o.scene.iter().any(|c| c.network == id && c.alive)
        };
        // 6A9FC0 被抓对象已从场景移除时立即清除绑定，不等松口帧。
        if self.held.is_some() && !exists(self.held) {
            self.held = None;
            self.binding = None;
            self.shake = None;
        }
        let next = match state {
            HYUNMOO_APPEAR if finished => Some(HYUNMOO_IDLE),
            HYUNMOO_IDLE if expired || !alive => Some(HYUNMOO_LEAVE),
            HYUNMOO_IDLE => {
                let timer = self.move_timer.as_mut().context("missing HyunMoo timer")?;
                if timer.isOnEvent(now) {
                    let count = timer.count();
                    if !exists(self.target)
                        || count - self.previous_scan >= res.sd.int("hm set target term")?
                    {
                        self.target = if self.next.is_none_or(|n| now >= n) {
                            self.select(o, res, reference_hp)?
                        } else {
                            None
                        };
                        self.previous_scan = count;
                    }
                    self.chase(o, res, parent, now)?;
                }
                if let Some(t) = self
                    .target
                    .and_then(|id| o.scene.iter().find(|t| t.network == Some(id) && t.alive))
                    && t.getXDistance(o)
                        <= res.sd.int("hm attack target x range")?
                    && t.getYDistance(o)
                        <= res.sd.int("hm attack target y range")?
                {
                    Some(HYUNMOO_POUNCE)
                } else {
                    None
                }
            }
            HYUNMOO_POUNCE if finished => Some(HYUNMOO_IDLE),
            HYUNMOO_POUNCE => {
                if !self.jumped && frame >= 1 {
                    self.jump(o, res, elapsed, false)?;
                }
                None
            }
            HYUNMOO_HOLD if !exists(self.held)
                || o.hp.is_some_and(|v| v <= 0)
                || self.held.is_some_and(|target| {
                    self.room.as_ref().is_some_and(|room| {
                        room.fixed.contains(&target)
                            || room.releases_for_other(target, o.local_identity())
                    })
                }) =>
            {
                Some(HYUNMOO_RELEASE)
            }
            HYUNMOO_HOLD => {
                if self.holding.is_none() && finished {
                    o.motion.velocity[0] = 0.;
                    res.motion(o, 9, now)?;
                    res.attach(o, 10, 1, 0, false, 1., now)?;
                    o.attached.last_mut().unwrap().clock.detach_on_finish = false;
                    res.attach(o, 12, 2, 0, false, 1., now)?;

                    o.class_sound("HYUN_LOCK");
                    self.holding = Some(now);
                } else if self.holding.is_some() && frame >= 2 && o.motion_sound_group.is_none() {
                    o.play_motion_sound(10000, "HYUN_LOCK_LOOP");
                }
                // 6AA050 结束后只续播主体和 ETC 10 的第六帧之后部分。
                if finished && self.holding.is_some_and(|t| t != now) {
                    let primary = res.clip(10)?;
                    if let Some(c) = o.animation.as_mut() {
                        SetAnimationCurrentTimeByFrame(c, 6, now)?;
                        AnimationProc(c, now)?;
                    }
                    if let Some(layer) = o.attached.iter_mut().find(|a| a.path == primary.path) {
                        SetAnimationCurrentTimeByFrame(&mut layer.clock, 6, now)?;
                        AnimationProc(&mut layer.clock, now)?;
                    }
                }
                let escapes = self.escape_count();
                if let Some(start) = self.holding
                    && now.wrapping_sub(start) >= self.duration(escapes, res)?
                {
                    Some(HYUNMOO_RELEASE)
                } else {
                    None
                }
            }
            HYUNMOO_RELEASE if finished => Some(HYUNMOO_IDLE),
            HYUNMOO_RELEASE => {
                if frame >= 5 {
                    o.stop_motion_sound();
                }
                if frame >= 7 && !self.jumped {
                    self.held = None;
                    self.jump(o, res, elapsed, true)?;
                }
                None
            }
            HYUNMOO_LEAVE if finished => {
                o.destroy()?;
                None
            }
            _ => None,
        };
        if matches!(state, HYUNMOO_HOLD | HYUNMOO_RELEASE) {
            self.receiver_layer(o, res, state, now)?;
        }
        Ok(next.map(|n| (n, vec![])))
    }
}

impl PassiveObject {
    /// 5E3540 直接修改受体的两项防御，不向 578F40 增加能力图标行。
    pub(crate) fn collect_hyunmoo_defense(
        &self,
        out: &mut Vec<(Identity, ChangeStatus)>,
        scene: &AuraChanges,
    ) {
        if self.dead {
            return;
        }
        let Some(Field {
            mode: Mode::HyunMoo(h),
            ..
        }) = self.additional.priest_field.as_deref()
        else {
            return;
        };
        let Some(target) = h.held else { return };
        for (kind, amount) in [5, 32].into_iter().zip(h.amounts) {
            let value =
                crate::numeric::truncate_i32(f64::from(amount as f32) / scene.scaling(target, 1));
            out.push((target, change(kind, false, -(value as f32))));
        }
    }
}

impl PassiveObject {
    /// 6A9F60 的平面轴没有加速度，起跳时只允许技能表中已登记的重力。
    pub(in crate::passive_object) fn accepts_hyunmoo_gravity(
        &self,
        acceleration: [i32; 3],
    ) -> bool {
        let Some(Field {
            mode: Mode::HyunMoo(_),
            res,
            ..
        }) = self.additional.priest_field.as_deref()
        else {
            return false;
        };
        matches!(acceleration,[0,0,g] if g==0 || res.sd.int("hm attack gravity").ok()==Some(g))
    }

    /// 6AA3D3 挂接后按房间身份查找，死亡或松口后不再参与拘束。
    pub(crate) fn hyunmoo_target(&self) -> Option<Identity> {
        if self.dead {
            return None;
        }
        let Mode::HyunMoo(h) = &self.additional.priest_field.as_ref()?.mode else {
            return None;
        };
        h.held
    }

    /// 6AB953 命中时再查一遍受体身份，避免对同一房间的已拘束对象再次挂接。
    pub(super) fn hyunmoo_can_hold(&self, key: Key, id: Identity) -> bool {
        self.additional
            .priest_field
            .as_ref()
            .is_some_and(|f| matches!(&f.mode,Mode::HyunMoo(h) if h.can_hold(self,key,id)))
    }

    /// 51CF50 → D6FBDC+28C → 6AA9B0 每收到一份受体自己的 21h 计数，交给 +4EC 晃动一次。
    pub(crate) fn update_hyunmoo_targets(
        &mut self,
        targets: &Arc<HyunMooTargets>,
        receiver: Option<&CharacterRuntime>,
        map: &crate::world::CNRDMap,
    ) {
        let Some(Field {
            mode: Mode::HyunMoo(h),
            ..
        }) = self.additional.priest_field.as_deref_mut()
        else {
            return;
        };
        h.room = Some(targets.clone());
        let Some(id) = h.held else { return };
        let receiver = receiver.filter(|r| !r.hp.dead && r.network_identity == Some(id));
        let Some(foot) = receiver
            .map(CharacterRuntime::collision_footprint)
            .or_else(|| targets.monsters.get(&id).copied())
        else {
            return;
        };
        let [x, y, z] = self.motion.position.map(round_coordinate);
        let [tx, ty, tz] = foot.position;
        let facing = if self.motion.right {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        // 5E2220 先沿扑咬方向接近目标，5E228A 在进入持续段后开放 +494。
        let start = h.holding.is_none();
        let binding = h.binding.get_or_insert(Suspension {
            origin: foot.position,
            position: foot.position,
            facing,
            impulse: None,
            shakeable: false,
            protect_target: false,
            attached_at: None,
        });
        binding.facing = facing;
        binding.attached_at = Some([x, y, z]);
        binding.shakeable = !start && receiver.is_some();
        let dest = if start && if self.motion.right { tx > x } else { tx < x } {
            tx
        } else {
            x
        };
        if !h.blocked
            && !map.can_place(&crate::world::CollisionFootprint {
                position: [dest, y - 1, 0],
                ..foot
            })
        {
            h.blocked = true;
        }
        // 5E2340 受体无法移动时保留原位，6AA0D7 转为让玄武跟随受体。
        if h.blocked {
            binding.position = [tx, ty, tz.min(z)];
            self.motion.position[0] = tx as f32;
            self.motion.position[1] = (ty + 1) as f32;
        } else {
            binding.position = [dest, y - 1, tz.min(z)];
        }
        if self.received_state == Some(HYUNMOO_HOLD)
            && binding.shakeable
            && let Some(r) = receiver
        {
            let s = h.shake.get_or_insert_with(|| Shake {
                input: HoldShake::new(r),
                remaining: h.escape[1] + 1,
            });
            self.motion.position[0] +=
                s.input.advance_group(r, map, binding, &mut s.remaining, 1) as f32;
        }
    }

    /// 角色按 21h 晃动，地下城怪物与 APC 也通过状态九接收同一位置和反向朝向。
    pub(crate) fn hyunmoo_hold(&self, id: Identity) -> Option<Option<Suspension>> {
        if self.hyunmoo_target() != Some(id) {
            return None;
        }
        let Mode::HyunMoo(h) = &self.additional.priest_field.as_ref()?.mode else {
            return None;
        };
        Some(h.binding)
    }
}
