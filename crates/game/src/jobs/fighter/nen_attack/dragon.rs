//! D782E4 的方向状态与采样队列、D7867C 的分节创建、跟随和结束。
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentFrameIndex, SetfRotateAngle};
use crate::global::input::IsEnterCommand;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::{action_entry::CommonActionState, runtime_resources::ActionOutput},
    world::CNRDMap,
};
use std::collections::VecDeque;

const HEAD: u16 = 21041;
const BODY: u16 = 21042;
const TAIL: u16 = 21043;
const GAP: i32 = 70;
const FADE: i32 = 500;
struct Part {
    id: u32,
    hits: IntervalTimer,
    rotations: Vec<f32>,
}
#[derive(Clone, Copy)]
struct Sample {
    at: i32,
    xyz: [i32; 3],
    direction: u8,
}
struct Flight {
    head: Part,
    parts: Vec<Part>,
    body_hits: Arc<std::sync::Mutex<crate::combat::hit_history::HitHistory>>,
    history: VecDeque<Sample>,
    velocity: [i32; 2],
    heading: u8,
    steering: IntervalTimer,
    emission: IntervalTimer,
    limit: i32,
    first_tick: Option<i32>,
    last: i32,
    expired: bool,
}
pub(super) struct Dragon {
    definitions: Vec<Arc<ObjectDefinition>>,
    motions: Vec<Vec<AttachedClip>>,
    emitted: bool,
    flight: Option<Flight>,
}

/// 65052B 竖直方向在龙头朝左和朝右时取不同的运动、动画序号。
fn requested(heading: u8, axis: [Direction; 2]) -> u8 {
    use Direction::*;
    let left = (3..=7).contains(&heading);
    match axis {
        [Right, Stopped] => 0,
        [Right, Up] => 1,
        [Stopped, Up] => {
            if left {
                3
            } else {
                2
            }
        }
        [Left, Up] => 4,
        [Left, Stopped] => 5,
        [Left, Down] => 6,
        [Stopped, Down] => {
            if left {
                7
            } else {
                8
            }
        }
        [Right, Down] => 9,
        _ => heading,
    }
}

/// 650610 搜索 DBCA48 处十二行圆周排列，从最短路径取下一格，等长时保留先匹配的行。
fn turn(heading: u8, target: u8) -> u8 {
    if heading == target {
        return heading;
    }
    let mut best = (12, heading);
    for base in [0, 2, 3, 5, 7, 8] {
        for step in [1, 9] {
            let at = (heading + 10 - base) * step % 10;
            let to = (target + 10 - base) * step % 10;
            if to > at && to - at < best.0 {
                best = (to - at, (heading + step) % 10);
            }
        }
    }
    best.1
}

/// 原 6504C0 对十个当前朝向及九种键组合逐项执行，覆盖两个方向同样近的转向选择。
#[test]
fn fighter_nen_attack_dragon_turns() -> Result<()> {
    let rows: Vec<[u8; 4]> = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/nen-dragon.json"
    ))?;
    assert_eq!(rows.len(), 90);
    let axes = [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
        Direction::Stopped,
    ];
    for [heading, x, y, result] in rows {
        let target = requested(heading, [axes[x as usize], axes[y as usize]]);
        assert_eq!(turn(heading, target), result, "{heading} {x} {y}");
    }
    Ok(())
}

/// 650789..650881 水平、斜行、纵向各用一组静态速度，之后按方向设符号。
fn velocity(s: &crate::skill::CNRDSkill, m: &mut SkillModifierChain, heading: u8) -> [i32; 2] {
    let col = match heading {
        0 | 5 => 2,
        1 | 4 | 6 | 9 => 4,
        _ => 6,
    };
    let mut speed = [GetIntData(s, col, Some(m)), GetIntData(s, col + 1, Some(m))];
    if (3..=7).contains(&heading) {
        speed[0] = -speed[0];
    }
    if (1..=4).contains(&heading) {
        speed[1] = -speed[1];
    }
    speed
}

impl Flight {
    /// 650030 每 70 ms 至多记录一个实际位置，64FF20 回收尾节不再读取的旧采样。
    fn push(&mut self, now: Sample) {
        if self.history.back().is_none_or(|p| now.at - p.at >= GAP) {
            self.history.push_back(now);
        }
        let oldest = now.at - self.parts.len() as i32 * GAP;
        while self
            .history
            .get(self.parts.len())
            .is_some_and(|s| s.at < oldest)
        {
            self.history.pop_front();
        }
    }
    /// 64FC90 在包围目标时刻的两个整数位置之间插值，最后一段以龙头本帧的实际位置封口。
    fn sample(&self, at: i32, now: Sample) -> Option<Sample> {
        let first = self.history.front()?;
        if at < first.at {
            // 64FCF8 仅有一条时走 BC7400 左端点。多条时若未找到区间，64FD4A 跳过本节写入。
            return (self.history.len() == 1).then_some(*first);
        }
        let mut prior = *first;
        for &next in self.history.iter().skip(1).chain(std::iter::once(&now)) {
            if at == next.at {
                return Some(next);
            }
            if at < next.at {
                let xyz = std::array::from_fn(|i| {
                    GetUniformVelocity(
                        prior.xyz[i] as f32,
                        next.xyz[i] as f32,
                        at - prior.at,
                        next.at - prior.at)
                });
                return Some(Sample {
                    at,
                    xyz,
                    direction: prior.direction,
                });
            }
            prior = next;
        }
        Some(now)
    }
}

/// 64F6D0、64F7D0 只在最后五百毫秒覆盖 ANI 透明度。
fn opacity(remaining: i32) -> f32 {
    if remaining >= FADE {
        1.
    } else {
        (150 * remaining.max(0) / FADE) as f32 / 255.
    }
}
/// 64FC31 与 650B97 使用对象自己的时钟和 B2FAA0 间隔，不能按动作帧重复重置命中。
fn timer(interval: i32) -> IntervalTimer {
    let mut t = IntervalTimer::new(interval, -1, false, false);
    t.resetInstant(0);
    t
}
impl Dragon {
    /// 切换房间时丢弃旧龙头引用及所有节的采样、碰撞归属。
    pub(super) fn reset_room(&mut self) {
        self.flight = None;
        self.emitted = false;
    }
    /// 21041 和 21043 以原数组作十向动作，21042 的三个槽为雷光附层。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let mut definitions = Vec::new();
        let mut motions = Vec::new();
        for index in [HEAD, BODY, TAIL] {
            let def = ObjectDefinition::load(a, index.into())?;
            let clips = (0..def.document.motions.len())
                .map(|i| def.fighter_motion(a, i, 1))
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                clips.len() == if index == BODY { 3 } else { 10 },
                "invalid LightningDragon motion count"
            );
            definitions.push(Arc::new(def));
            motions.push(clips);
        }
        Ok(Self {
            definitions,
            motions,
            emitted: false,
            flight: None,
        })
    }
    /// 6F5691 原状态 60 装 CHR 扩展动作 78，清两轴，按施放速度启动三层与循环音。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        fx: &mut PlayerEffects,
        first: usize,
    ) -> Result<()> {
        ensure!(
            req.arguments.is_empty() && r.skills.skills.get(&90).is_some_and(|s| s.level > 0),
            "invalid LightningDragon"
        );
        basic::begin_extra(r, 78, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([4; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, req)?;
        fx.attach_melee_range(r, 1., [0; 2], first..first + 3)?;
        r.resources.play("NEN_DRAGONATK_START");
        r.resources
            .outputs
            .push(ActionOutput::StatusLoop("NEN_DRAGONATK_LOOP".into(), 25));
        self.emitted = false;
        Ok(())
    }
    /// 650D08..650D54 只注销该龙头和实际登记的节。远端等待各自的 17。
    pub(super) fn leave(&mut self, w: &mut ObjectWorld) -> Result<()> {
        self.emitted = false;
        if let Some(f) = self.flight.take() {
            for (index, p) in std::iter::once(f.head).chain(f.parts).enumerate() {
                if let Some(o) = w.instances.iter_mut().find(|o| {
                    o.id == p.id
                        && !o.dead
                        && if index == 0 {
                            o.definition.index == 21041
                        } else {
                            matches!(o.definition.index, 21042 | 21043)
                        }
                }) && o.native_controls()
                {
                    o.destroy()?;
                }
            }
        }
        Ok(())
    }

    /// 6E571A、650A0D 用独立攻击力组装头和后续节不同的字节流。子节的直接父对象为龙头。
    pub(super) fn spawn(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        received: Option<&[u8]>,
        quality: usize,
    ) -> Result<bool> {
        let Some(skill) = GetSkill(&r.skills, 90).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        let lv = |i, m: &mut SkillModifierChain| GetLevelData(skill, i, skill.level, Some(m));
        let head = p.index == HEAD;
        if p.parameter != 0 || !p.direction.initial_right() || !p.direction.horizontal() {
            return Ok(false);
        }
        let master = if head {
            if self.flight.is_some() {
                return Ok(false);
            }
            r.network_identity.map(Key::Character)
        } else {
            let Some(f) = &self.flight else {
                return Ok(false);
            };
            let last = f.emission.getEventMaxCount();
            let slot = f.parts.len() as i32 + 1;
            if slot > last || (slot == last) != (p.index == TAIL) {
                return Ok(false);
            }
            let Some(o) = w
                .instances
                .iter()
                .find(|o| o.id == f.head.id && !o.dead && o.peer_id == p.owner)
            else {
                return Ok(false);
            };
            Some(w.local_key(o.id))
        };
        if !w.permits_creation(master, p.index.into()) {
            return Ok(false);
        }
        let n = usize::from(p.index - HEAD);
        let damage = GetPower(skill, n as i32, Some(m)) as u16;
        let scale = lv(4, m) as u16;
        let duration = self.flight.as_ref().map_or_else(|| lv(3, m), |f| f.limit) as u16;
        let interval = GetIntData(skill, 10, Some(m)) as u16;
        let mut data = damage.to_le_bytes().to_vec();
        if head {
            data.extend(duration.to_le_bytes());
        }
        data.extend(scale.to_le_bytes());
        data.extend(interval.to_le_bytes());
        if !head {
            data.push(u8::from(
                self.flight.as_ref().is_some_and(|f| f.parts.is_empty()),
            ));
            data.extend(duration.to_le_bytes());
        }
        data.push(u8::from(GetIntData(skill, 11, Some(m)) != 0));
        if received.is_some_and(|bytes| bytes != data) {
            return Ok(false);
        }
        let now = r.resources.now_ms;
        let xyz = p.position.map(i32::from);
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.definitions[n].clone(),
                level: 0,
                master,
            },
            xyz,
            true,
            now,
            received.map(|_| (p.identity[0], Some(p.identity[1]))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing LightningDragon")?;
        o.attack
            .as_mut()
            .context("missing LightningDragon attack")?
            .damage = f32::from(damage);
        o.scale_motion(f32::from(scale) * 0.01)?;
        let mut part = Part {
            id,
            hits: timer(i32::from(interval)),
            rotations: Vec::new(),
        };
        if head {
            let heading = if GetDirection(&r.resources) == Direction::Left {
                5
            } else {
                0
            };
            o.fighter_heading(&self.motions[0][heading as usize], now)?;
            let mut emission = IntervalTimer::new(0, GetIntData(skill, 9, Some(m)), false, false);
            emission.resetInstant(0);
            self.flight = Some(Flight {
                head: part,
                parts: Vec::new(),
                body_hits: Default::default(),
                history: VecDeque::new(),
                velocity: velocity(skill, m, heading),
                heading,
                steering: timer(GetIntData(skill, 8, Some(m))),
                emission,
                limit: i32::from(duration),
                first_tick: None,
                last: 0,
                expired: false,
            });
        } else if let Some(f) = &mut self.flight {
            if p.index == BODY {
                // 64F7B0 的 +1D4 指向带首节标志的龙身，头部和尾部各自独立。
                o.bind_collision_history(f.body_hits.clone());
                part.rotations = o.dragon_thunder(&self.motions[1], now, quality)?;
            }
            f.parts.push(part);
        }
        if received.is_none() && p.owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(p, data)));
        }
        Ok(true)
    }
}
impl NenAttack {
    /// 6E56C4 由控制端创建龙头，650930 依次创建后续节。时限和取消请求走公共角色队列。
    pub(in crate::jobs) fn advance_dragon(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
        quality: usize,
    ) -> Result<()> {
        let d = &mut self.dragon;
        if GetState(&r.action).job::<FighterState>() != Some(FighterState::LightningDragon) {
            if d.flight.is_some() {
                d.leave(w)?;
            }
            return Ok(());
        }
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let Some(skill) = GetSkill(&r.skills, 90).filter(|s| s.level > 0) else {
            return d.leave(w);
        };
        let limit = GetLevelData(skill, 3, skill.level, Some(m));
        let mut xyz = r.position();
        xyz[2] += 60;
        // 6EBD6B 读取 +1E28，即本次状态起点，不能拿角色进入场景后的累计时间判断超时。
        if IsMyControlObject(r)
            && (crate::character::charge::ChargeTime::elapsed(&r.resources) >= limit + 1000
                // 6EBDAD 调 B472E0，对 +2308 只接受已经启用且匹配值为 1 的公共跳跃指令。
                || (d.emitted && IsEnterCommand(&r.checker.commands[r.bindings.jump])))
        {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
            return Ok(());
        }
        if !d.emitted
            && r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|a| a.finished || GetCurrentFrameIndex(&a) >= 4)
        {
            d.emitted = true;
            r.resources.play("FT_NEN_DRAGON");
            r.resources.play("NEN_DRAGONATK_SHOT");
            if IsMyControlObject(r) {
                d.spawn(
                    r,
                    w,
                    m,
                    StationaryObjectPacket {
                        owner: r.network_identity,
                        identity: [u16::MAX, 0],
                        index: HEAD,
                        parameter: 0,
                        direction: true.into(),
                        position: xyz.map(|v| v as i16),
                        data: [],
                    },
                    None,
                    quality,
                )?;
                return Ok(());
            }
        }
        let Some(f) = &mut d.flight else {
            return Ok(());
        };
        let Some(o) = w
            .instances
            .iter_mut()
            .find(|o| o.id == f.head.id && !o.dead && o.definition.index == 21041)
        else {
            d.leave(w)?;
            if IsMyControlObject(r) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            return Ok(());
        };
        let now = r.resources.now_ms;
        let age = o.motion.elapsed_ms(now);
        let step = (age - f.last).max(0);
        f.last = age;
        for axis in 0..2 {
            let mut motion = crate::physics::MotionAxis {
                position: o.motion.position[axis],
                velocity: f.velocity[axis] as f32,
                acceleration: 0,
                acceleration_remaining_ms: -1,
            };
            let mut at = o.position();
            if let Some(map) = map {
                motion.advance(
                    step,
                    Some(&mut |v| {
                        at[axis] = v;
                        crate::global::motion::IsinMapArea(map, [at[0], at[1]])
                    }),
                )?;
            } else {
                motion.advance(step, None)?;
            }
            o.motion.position[axis] = motion.position;
        }
        let point = o.position();
        let start = *f.first_tick.get_or_insert(age);
        // 650C23 调 +8(主人,0) → 408580 → 4A6CE0，按场景纵深倍率先截断 Y 差。
        if IsMyControlObject(r)
            && age > start
            && !f.expired
            && crate::global::motion::GetDistanceObject(point, xyz, false)
                > GetIntData(skill, 0, Some(m))
        {
            f.expired = true;
            f.limit = age + FADE;
        }
        if age - start >= f.limit && IsMyControlObject(r) {
            // 650CD7 需在退出动作时读取头的最后坐标，不能在公共退出回调前销毁。
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
            return Ok(());
        }
        let next = if IsMyControlObject(r) {
            if f.steering.isOnEvent(age) {
                let target = requested(f.heading, r.resources.input_directions);
                if target != f.heading {
                    let direction = turn(f.heading, target);
                    o.dragon_turn(direction)?;
                    Some(direction)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            o.take_dragon_turn()
        };
        if let Some(direction) = next {
            r.resources.play("NEN_DRAGONATK");
            f.heading = direction;
            f.velocity = velocity(skill, m, direction);
            o.fighter_heading(&d.motions[0][direction as usize], now)?;
        }
        if f.head.hits.isOnEvent(age) {
            o.history.reset_for_attack();
        }
        o.motion.alpha = opacity(f.limit - age);
        let owner = o.peer_id;
        let current = Sample {
            at: age,
            xyz: point,
            direction: f.heading,
        };
        // 650B8F 完成创建和登记后，650BBB 才开始本帧的采样、回收、分节坐标更新。
        if IsMyControlObject(r) && f.emission.isOnEvent(age) {
            let index = if f.emission.count() == f.emission.getEventMaxCount() {
                TAIL
            } else {
                BODY
            };
            d.spawn(
                r,
                w,
                m,
                StationaryObjectPacket {
                    owner,
                    identity: [u16::MAX, 0],
                    index,
                    parameter: 0,
                    direction: true.into(),
                    position: xyz.map(|v| v as i16),
                    data: [],
                },
                None,
                quality,
            )?;
        }
        let f = d
            .flight
            .as_mut()
            .context("missing LightningDragon flight")?;
        f.push(current);
        for (i, p) in f.parts.iter().enumerate() {
            let Some(segment) = w
                .instances
                .iter_mut()
                .find(|o| o.id == p.id && !o.dead && matches!(o.definition.index, 21042 | 21043))
            else {
                continue;
            };
            if let Some(sample) = f.sample(age - (i as i32 + 1) * GAP, current) {
                segment.motion.position = sample.xyz.map(|v| v as f32);
                if segment.definition.index == 21043 {
                    segment.fighter_heading(&d.motions[2][sample.direction as usize], now)?;
                }
            }
            segment.motion.alpha = opacity(f.limit - segment.motion.elapsed_ms(now));
            if let Some(layer) = segment.attached.first_mut()
                && let Some(v) =
                    GetAnimationFrameIndex(&layer.clock).and_then(|i| p.rotations.get(i))
            {
                SetfRotateAngle(&mut layer.clock, *v);
            }
        }
        for (index, p) in f.parts.iter_mut().enumerate() {
            if let Some(segment) = w.instances.iter_mut().find(|o| o.id == p.id && !o.dead)
                && (index == 0 || segment.definition.index == 21043)
                && p.hits.isOnEvent(segment.motion.elapsed_ms(now))
            {
                segment.with_collision_history_mut(|h| h.reset_for_attack());
            }
        }
        Ok(())
    }
}
