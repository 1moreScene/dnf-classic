//! 726BF6…7271D0。锁定在角色控制席执行，改装和旧机体的回收仍由 G 系公共对象负责。
use crate::jobs::constants::job;
use crate::global::effects::EndDrawCastGauge;
use crate::global::skill::GetSkillLevel;
use crate::character::movement_control::RateSource;
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getGrowType};
use crate::global::skill::GetIntData;
use crate::global::state::AddSetStatePacketActiveObject;
mod marks;
#[cfg(test)]
#[path = "g0_test.rs"]
mod tests;
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        charge::ChargeTime,
        input::LogicalKey,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CharacterState, PauseKind},
    },
    combat::{is_boss, target_kind::TargetKind},
    jobs::{
        basic,
        gunner::{Actions, GunnerState, ordnance::Ordnance},
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{
        EffectClip, ObjectWorld,
        at_mechanic::{Armament, Payload},
        visibility::FrameBounds,
    },
    skill::SkillModifierChain,
    world::CNRDMap,
};
use anyhow::{Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::collections::BTreeSet;
type Id = [u16; 2];
pub(crate) use crate::jobs::constants::at_gunner::G0;

/// 角色状态 43 仅发送起手与组装，锁定由组装时钟推进。
pub(in crate::jobs) const CAST: i32 = 0;
const ASSEMBLE: i32 = 1;
const LOCK: [&str; 2] = [
    "character/gunner/effect/animation/g0/lockon1.ani",
    "character/gunner/effect/animation/g0/lockon2.ani",
];
const CURSOR: [&str; 2] = [
    "character/gunner/effect/animation/g0/lockoncursor1.ani",
    "character/gunner/effect/animation/g0/lockoncursor2.ani",
];

/// 66ECE3、670C25、67255F 使用同一吸合时长，和 G-0 瞄准起始时间相同。
pub(crate) const G0_ASSEMBLE_MS: i32 = 0x96;

/// 66E166、670BCD、67250A 按原坐标和朝向取得三种机体的吸合终点。
pub(crate) fn g0_destination([x, y, z]: [i32; 3], right: bool) -> [i32; 3] {
    [
        x.wrapping_add(if right { 40 } else { -40 }),
        y,
        z.wrapping_add(86),
    ]
}

/// 66E1C0、66FE70、671CC1 均经 BC7430，末参数为零，即按时间反向取样加速。
pub(crate) fn g0_position(from: [i32; 3], to: [i32; 3], elapsed: i32) -> [i32; 3] {
    std::array::from_fn(|axis| {
        GetAccel(
            from[axis] as f32,
            to[axis] as f32,
            elapsed,
            G0_ASSEMBLE_MS,
            false)
    })
}

/// 66E2AA、6701EE、671B7C 通过 AD7F30 提交白色渐亮覆盖层。主体的透明度保持独立。
pub(crate) fn g0_overlay(elapsed: i32) -> Option<(i16, [u8; 4])> {
    let alpha = GetUniformVelocity(0., 255., elapsed, G0_ASSEMBLE_MS);
    (alpha != 0).then_some((2, [255, 255, 255, alpha as u8]))
}

impl Actions {
    /// 726C34 无此职业输入返回 None，女机械师未设置主件仍需保留缺少机体的按键反馈。
    pub(in crate::jobs) fn g0_input_enabled(&self, r: &CharacterRuntime, w: &ObjectWorld) -> Option<bool> {
        (self.at_mechanic.is_some() && getGrowType(&r.attributes) == job::gunner::MECHANIC)
            .then(|| self.can_start_g0(r, w))
    }

    /// 713B7A 仅在控制席由准备转为锁定时向现有 G 系主件发出一次收拢，随后复位 G-1。
    pub(in crate::jobs) fn start_g0(
        &self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        request: &crate::character::StateRequest,
    ) -> Result<()> {
        if self.at_mechanic.is_some()
            && request.state == state()
            && request.arguments == [ASSEMBLE]
            && IsMyControlObject(r)
        {
            self.assemble_gseries(r, env, w)?;
        }
        Ok(())
    }
}

/// 71A28C 从职业状态号进入 71397A，两个参数阶段共用一个状态。
pub(crate) fn state() -> CharacterState {
    CharacterState::for_job(GunnerState::G0)
}

#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub(crate) id: Id,
    pub(crate) position: [i32; 3],
    pub(crate) bounds: FrameBounds,
    pub(crate) right: bool,
    pub(crate) special: bool,
    pub(crate) priority: i32,
}
impl Target {
    /// 66A0A0 还会检查精英的护甲类别，不能让前置的精英分档遮住 470BD0(18)。
    pub(crate) fn special(kind: TargetKind, categories: &[usize]) -> bool {
        matches!(
            kind,
            TargetKind::Hell | TargetKind::Special | TargetKind::Boss | TargetKind::HumanArmor
        ) || categories.contains(&18)
    }

    /// 66B91D…66BA48 的屏幕投影与当前帧图边。朝左时交换左右边距，只扣一次离地高度。
    fn intersects(&self, cursor: [i32; 3], margin: [i32; 2]) -> bool {
        let [x, y, z] = self.position;
        let [dx, dy] = margin;
        let b = self.bounds;
        let (left, right) = if self.right {
            (b.left, b.right)
        } else {
            (b.right, b.left)
        };
        x - left <= cursor[0] + dx
            && x + right >= cursor[0] - dx
            && y - z - b.top <= cursor[1] + dy
            && y - z + b.bottom >= cursor[1] - dy
    }
}
struct Cursor {
    point: [f32; 2],
    span: [[i32; 2]; 2],
    speed: [i32; 2],
    limits: [u8; 2],
    total: u8,
    term: i32,
    next: Option<i32>,
    previous: i32,
}
impl Cursor {
    /// 669210、726E12 只在光标实际出现时读取 S1…S9，方向取施法者当前方向。
    fn new(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
        age: i32,
    ) -> Result<Self> {
        let skill = &r.skills.skills[&G0];
        let mut s = |i| GetIntData(skill, i, Some(m));
        let [x, y, _] = r.position();
        let sign = if GetDirection(&r.resources) == Direction::Right {
            1
        } else {
            -1
        };
        let forward = x + sign * s(7);
        let backward = x - sign * s(8);
        let depth = s(9) / 2;
        let mut span = [
            [forward.min(backward), forward.max(backward)],
            [y - depth, y + depth],
        ];
        let mut px = (x + sign * 150).max(0);
        if let Some(map) = map {
            let width = map.columns() as i32 * 16;
            px = px.min(width);
            span[0][0] = span[0][0].max(0);
            span[0][1] = span[0][1].min(width - 1);
            span[1][0] = span[1][0].max(-120);
            span[1][1] = span[1][1].min(map.rows() as i32 * 16 - 1);
        }
        ensure!(span.iter().all(|a| a[0] <= a[1]), "invalid G0 cursor range");
        Ok(Self {
            point: [px as f32, (y - 80) as f32],
            span,
            speed: [s(5), s(6)],
            limits: [s(2).try_into()?, s(3).try_into()?],
            total: s(1).try_into()?,
            term: s(4),
            next: None,
            previous: age,
        })
    }
    /// 66C4D3 按两轴独立推进，不改变角色本身的朝向或移动速度。
    fn advance(&mut self, r: &CharacterRuntime, age: i32) -> [i32; 3] {
        let dt = (age - self.previous).max(0);
        self.previous = age;
        for i in 0..2 {
            let dir = match r.resources.input_directions[i] {
                Direction::Left | Direction::Up => -1,
                Direction::Right | Direction::Down => 1,
                _ => 0,
            };
            let [min, max] = self.span[i];
            self.point[i] = (self.point[i] + (dir * self.speed[i]) as f32 * dt as f32 / 1000.)
                .clamp(min as f32, max as f32);
        }
        [self.point[0] as i32, self.point[1] as i32, 0]
    }

    /// 66D140 对候选取剩余量较小的一项。66BA4C 优先锁定次数少者，同优先级由后遇到者替换。
    fn select(
        &mut self,
        age: i32,
        held: bool,
        origin: [i32; 3],
        range: [i32; 2],
        targets: &[Target],
        locks: &mut Vec<Id>,
    ) -> Option<(Target, u8, u8)> {
        if !held {
            self.next = None;
            return None;
        }
        if self.next.is_some_and(|deadline| age < deadline) {
            return None;
        }
        let left = usize::from(self.total).saturating_sub(locks.len());
        let selected = targets
            .iter()
            .filter(|t| t.intersects(origin, range))
            .filter_map(|t| {
                let count = locks.iter().filter(|&&k| k == t.id).count();
                let limit = self.limits[usize::from(t.special)];
                let n = left.min(usize::from(limit).saturating_sub(count));
                (n != 0).then_some((t, n, limit, count))
            })
            .max_by_key(|(t, _, _, count)| (std::cmp::Reverse(*count), t.priority));
        let Some((&t, n, limit, _)) = selected else {
            self.next = Some(age + 50);
            return None;
        };
        self.next = Some(age + self.term);
        locks.extend(std::iter::repeat_n(t.id, n));
        Some((t, n as u8, limit))
    }
}

enum Stage {
    Idle,
    Cast,
    Preparing,
    Lock(Cursor),
    Transform(i32),
    Recover(i32),
}
pub(crate) struct AtMechanic {
    stage: Stage,
    lock: [EffectClip; 2],
    cursor: [EffectClip; 2],
    margin: [i32; 2],
    timeout: i32,
    locks: Vec<Id>,
    pub(crate) marks: marks::Marks,
    pub(crate) targets: Vec<Target>,
    weapon: Armament,
    waiting: bool,
}
impl AtMechanic {
    /// 女枪专属 CHR 的 62/63 保持原槽，锁定容差来自客户端的 gunner.sd。
    pub(crate) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        for i in [62, 63] {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        Ok(Self {
            stage: Stage::Idle,
            lock: [EffectClip::load(a, LOCK[0])?, EffectClip::load(a, LOCK[1])?],
            cursor: [
                EffectClip::load(a, CURSOR[0])?,
                EffectClip::load(a, CURSOR[1])?,
            ],
            margin: [
                sd.int("g0 lock on cursor x range")?,
                sd.int("g0 lock on cursor y range")?,
            ],
            timeout: 0,
            locks: vec![],
            marks: marks::Marks::load(a)?,
            targets: vec![],
            weapon: Armament::load(a)?,
            waiting: false,
        })
    }
    /// 71397A 先检查本次施法阶段，重发 05 不能多次清空 79 的冷却或再次收拢。
    pub(crate) fn accepts(&self, args: &[i32]) -> bool {
        matches!((&self.stage, args), (Stage::Idle, [CAST]) | (Stage::Cast, [ASSEMBLE]))
    }
    /// 只有锁定阶段需要本帧敌方图像的几何信息。
    pub(crate) fn aiming(&self) -> bool {
        matches!(self.stage, Stage::Preparing | Stage::Lock(_))
    }
    /// 726C34 缺少 G 系时不经 +78C，不开始冷却也不扣晶体。
    pub(crate) fn process(
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        active: bool,
    ) -> Result<bool> {
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || !matches!(c.state, CharacterState::Standing | CharacterState::Running)
            || input.match_skill(G0)?.is_none()
        {
            return Ok(false);
        }
        if !active {
            // 726C4C 的 4DB750 排除 APC，B2EB90 取原词条，复用 16 类系统消息。
            if input
                .environment
                .network_identity
                .is_none_or(|id| id[0] == 0x111)
            {
                input.environment.outputs.push(
                    crate::character::player_skill_environment::PlayerSkillOutput::SummonNotice(
                        0x2b03,
                    ),
                );
            }
            return Ok(false);
        }
        basic::request_matched_skill(input, queue, G0, state(), &[CAST])
    }
    /// 71397A…713C17 的施法段与锁定段。原施法倍率和读条复用召唤动作公共入口。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(
            crate::global::object::getJob(env) == job::AT_GUNNER
                && crate::global::object::getGrowType(&r.attributes) == job::gunner::MECHANIC
                && !r.hp.dead
                && GetSkillLevel(&r.skills, G0) > 0,
            "invalid G0 owner"
        );
        match e.arguments.as_slice() {
            [CAST] if matches!(self.stage, Stage::Idle) => {
                Ordnance::begin(r, env, e, G0, 62)?;
                self.stage = Stage::Cast;
                self.locks.clear();
            }
            [ASSEMBLE] if matches!(self.stage, Stage::Cast) => {
                basic::begin_extra(r, 63, None)?;
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                basic::directions(r, [Direction::Stopped; 2])?;
                r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::finish_motion(r, e)?;
                EndDrawCastGauge(r);
                for (n, clip) in self.lock.iter().enumerate() {
                    fx.push_state_layer(state(), EffectAnimation {
                        variation: None,
                        ground: false,
                        alpha: None,
                        layer: n as i32 + 1,
                        path: clip.path.into(),
                        animation: clip.start(r.resources.now_ms)?,
                        attached: true,
                        offset: [0; 2],
                        scale: 1.,
                    });
                }
                self.timeout =
                    GetIntData(&r.skills.skills[&G0], 0, Some(&mut env.modifier)) + G0_ASSEMBLE_MS;
                self.stage = Stage::Preparing;
                self.waiting = !IsMyControlObject(r);
            }
            _ => anyhow::bail!("invalid G0 state sequence"),
        }
        Ok(())
    }
    /// 70C92D、6FE145 卸下角色层与光标，已独立创建的 OBJ 留给物件管理器。
    fn detach(&self, fx: &mut PlayerEffects, w: &mut ObjectWorld) {
        fx.remove_state_layers(state());
        Self::clear_cursor(w);
    }
    /// 6FD460 只回收当前角色创建的光标。
    fn clear_cursor(w: &mut ObjectWorld) {
        w.effects.retain(|e| !CURSOR.contains(&e.path));
    }
    /// 同状态 0→1 保留施法序列。受击、换房或死亡不能留下待交付物件。
    pub(crate) fn leave(&mut self, fx: &mut PlayerEffects, w: &mut ObjectWorld, reset: bool) {
        self.detach(fx, w);
        self.stage = Stage::Idle;
        self.waiting = false;

        self.locks.clear();
        self.targets.clear();
        if reset {
            self.marks.reset();
        }
    }
    /// 6FF859 锁定时镜头使用光标坐标。其他阶段交回公共逻辑。
    pub(crate) fn camera(&self) -> Option<[i32; 3]> {
        if let Stage::Lock(c) = &self.stage {
            Some([c.point[0] as i32, c.point[1] as i32, 0])
        } else {
            None
        }
    }
    /// 726D1C…7271CA 只由控制席在各个期限产生下一次请求，收到 15 的副本不自行推演锁定。
    pub(crate) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        held: &BTreeSet<i32>,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        self.marks.advance(r, w, fx)?;
        if !IsMyControlObject(r)
            || r.hp.dead
            || GetState(&r.action) != state()
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
        {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let age = ChargeTime::elapsed(&r.resources);
        let commands =
            crate::character::actions::CommonCommandMatches::from_checker(&r.checker, &r.bindings);
        match &mut self.stage {
            Stage::Cast
                if r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|s| s.finished) =>
            {
                AddSetStatePacketActiveObject(&mut r.queue, state(), vec![ASSEMBLE], 0, true);
            }
            Stage::Preparing if age >= G0_ASSEMBLE_MS => {
                let cursor = Cursor::new(r, m, map, age)?;
                for clip in &self.cursor {
                    w.effects.push(clip.CreateDrawOnlyObject(
                        now,
                        [cursor.point[0] as i32, cursor.point[1] as i32, 0],
                        true,
                    )?);
                }
                self.stage = Stage::Lock(cursor);
            }
            Stage::Lock(c) => {
                let origin = c.advance(r, age);
                let attack = held.contains(&(LogicalKey::Attack as i32));
                for e in &mut w.effects {
                    if CURSOR.contains(&e.path) {
                        e.position = origin;
                    }
                }
                self.locks
                    .retain(|id| self.targets.iter().any(|t| t.id == *id));
                if let Some((t, n, limit)) = c.select(
                    age,
                    attack,
                    origin,
                    self.margin,
                    &self.targets,
                    &mut self.locks,
                ) {
                    self.marks.send(r, t.id, t.special, n, limit)?;
                }
                if commands.jump || age >= self.timeout || self.locks.len() >= usize::from(c.total)
                {
                    Self::clear_cursor(w);
                    self.stage = Stage::Transform(age + 200);
                }
            }
            Stage::Transform(deadline) if age >= *deadline => {
                let data = Payload::read(r, m)?;
                self.weapon.spawn(r, w, data, &self.locks, None, now)?;
                self.detach(fx, w);
                r.resources.play("FG_G0_CHANGE");
                self.stage = Stage::Recover(age + GetIntData(&r.skills.skills[&G0], 10, Some(m)));
            }
            Stage::Recover(deadline) if age >= *deadline => {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            _ => {}
        }
        Ok(())
    }
    /// 94500B 校验技能来源、组合身份、攻击列与一次性创建资格。
    pub(crate) fn receive<const N: usize>(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r) || p.owner.is_none() || p.owner != r.network_identity {
            return Ok(false);
        }
        if p.index != crate::passive_object::at_mechanic::BODY {
            return self.weapon.receive_child(w, p, now);
        }
        if !self.waiting || GetState(&r.action) != state() || r.hp.dead {
            return Ok(false);
        }
        let data = Payload::read(r, m)?;
        if !data.matches(r, &p) {
            return Ok(false);
        }
        let locks = self
            .marks
            .targets()
            .flat_map(|(id, n)| std::iter::repeat_n(id, usize::from(n)))
            .collect::<Vec<_>>();
        self.weapon
            .spawn(r, w, data, &locks, Some(p.identity), now)?;
        self.waiting = false;
        self.detach(fx, w);
        r.resources.play("FG_G0_CHANGE");
        Ok(true)
    }
}
impl PlayerCharacter {
    /// 66B7D0 由施法控制席请求本帧可见主体的图边，未施放时不读取额外图像。
    pub fn needs_aim_bounds(&self) -> bool {
        IsMyControlObject(&self.runtime) && self.gunner_actions.at_mechanic.as_ref().is_some_and(|a| a.aiming())
    }
}

impl AtMechanic {
    /// 只在锁定期间读取敌对玩家的外形。角色没有 MOB 的地狱怪物和稀有标记。
    pub(crate) fn g0_player_targets<'a>(
        &mut self,
        enemies: impl Iterator<Item = &'a CharacterRuntime>,
    ) {
        self.targets.clear();
        self.targets
            .extend(enemies.filter_map(|r| Target::character(r, None)));
    }
}
impl Target {
    /// 4F1C63…4F1CB1 给角色和 APC 登记人型护甲，66A0DE 先检查 APC 的领主类型。
    pub(crate) fn character(r: &CharacterRuntime, apc_type: Option<u8>) -> Option<Self> {
        if r.hp.dead {
            return None;
        }
        let bounds = r.resources.motions.current_bounds()?;
        let kind = if apc_type.is_some_and(is_boss) {
            TargetKind::Boss
        } else {
            TargetKind::HumanArmor
        };
        Some(Self {
            id: r.network_identity?,
            position: r.position(),
            right: GetDirection(&r.resources) == Direction::Right,
            bounds,
            special: Self::special(kind, &[]),
            priority: r.hp.value,
        })
    }
}
