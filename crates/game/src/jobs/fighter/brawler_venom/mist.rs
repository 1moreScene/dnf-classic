//! 6E3BDD 和 652AD0。十条抛撒动画、范围判定、十五个独立爆炸分别登记。
use crate::global::animation::{GetCurrentFrameIndex, ProcAnimation, Rewind, SetfRotateAngle};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use super::*;
use crate::{
    character::{action_effects::FlashScreen, equipment_effects::object_in_range},
    interval_timer::IntervalTimer,
    passive_object::HitGroup,
    random::interpolate_range,
};

mod smoke;
use smoke::Smoke;
const SOURCE: [[i32; 3]; 10] = [
    [-50, 0, -60],
    [-40, 5, -65],
    [-27, -10, -70],
    [-10, 7, -70],
    [0, 10, -70],
    [15, 3, -70],
    [33, -1, -70],
    [41, 5, -65],
    [52, -7, -60],
    [65, 0, -55],
];
const DEST: [[i32; 2]; 10] = [
    [-130, -15],
    [-90, 15],
    [-70, -48],
    [-10, 35],
    [10, -10],
    [100, -20],
    [95, 37],
    [120, -49],
    [180, 18],
    [240, -15],
];
const BLASTS: [[i32; 3]; 15] = [
    [240, -4, 72],
    [173, -42, 62],
    [184, 33, 73],
    [109, -54, 68],
    [108, 46, 74],
    [45, -55, 72],
    [41, 65, 63],
    [0, 10, 77],
    [-38, -62, 63],
    [-42, 52, 69],
    [-109, -41, 71],
    [-108, 32, 65],
    [-175, 0, 60],
    [-180, 51, 73],
    [-240, 2, 65],
];
const SCALE: [u16; 15] = [
    107, 150, 130, 143, 132, 144, 121, 105, 133, 142, 128, 108, 145, 123, 143,
];

struct Drop {
    registration: u64,
    start: i32,
    duration: i32,
    scale: f32,
    from: [i32; 3],
    to: [i32; 3],
    sound: bool,
    right: bool,
}
struct Burst {
    at: i32,
    position: [i32; 3],
    size: u16,
}

#[derive(Clone)]
pub(crate) struct Field {
    pub(crate) source: [u16; 2],
    pub(crate) position: [i32; 3],
    radius: i32,
    height: i32,
    pub(crate) poison: AttackActiveStatus,
    targets: std::rc::Rc<std::cell::RefCell<std::collections::BTreeSet<[u16; 2]>>>,
}
impl Field {
    /// 652A90 的 Z 上界和 +8 地面距离均含边界。
    pub(crate) fn contains(&self, position: [i32; 3]) -> bool {
        position[2] <= self.height && object_in_range(self.position, position, self.radius)
    }

    /// 6534ED 登记位于雾内的敌方。653509 只有先前在内的对象离开时才传入真值。
    pub(crate) fn scan(&self, target: [u16; 2], position: [i32; 3]) -> Option<bool> {
        let mut targets = self.targets.borrow_mut();
        if self.contains(position) {
            targets.insert(target);
            Some(false)
        } else {
            targets.remove(&target).then_some(true)
        }
    }
}

struct Area {
    id: u32,
    start: i32,
    duration: i32,
    right: bool,
    field: Field,
    damage: i32,
    trigger: IntervalTimer,
    detonated: Option<i32>,
    pending: Vec<Burst>,
    hits: HitGroup,
    visible: bool,
    looping: bool,
    fade: bool,
}

pub(super) struct Mist {
    pub(super) layer: usize,
    pub(super) notice: Option<SkillEffectPacket<0>>,
    area_def: Arc<ObjectDefinition>,
    blast_def: Arc<ObjectDefinition>,
    offset: i32,
    air: EffectClip,
    land: EffectClip,
    drops: Vec<Drop>,
    smoke: Smoke,
    active: Option<Area>,
    fired: bool,
    created: bool,
    pub(super) pulse: std::cell::Cell<Option<Field>>,
}

/// 4A6CE0 与 C5C294。抛撒按地图纵轴换算，爆炸波传播采用等比例的两轴。
fn distance(a: [i32; 3], b: [i32; 3], equal: bool) -> i32 {
    crate::global::motion::GetDistance([a[0], a[1] - a[2]], [b[0], b[1] - b[2]], equal)
}

/// 6FCD80 只改本实例前两帧时长，AD9BC0 从新时刻启动。
fn delays(a: &mut crate::animation::CNRDAnimation, now: i32, delays: [i32; 2]) -> Result<()> {
    let frames = &mut Arc::make_mut(&mut a.clip).frames;
    for (f, delay) in frames.iter_mut().zip(delays) {
        crate::global::animation::SetFrameDelayTime(f, delay);
    }
    Rewind(a, now)?;
    ProcAnimation(a, now)?;
    Ok(())
}

impl Mist {
    /// 6E3F2F 的偏移来自 fighter.sd。动作不从图像包反查。
    pub(super) fn load(
        pvf: &Archive,
        fx: &mut Vec<EffectAnimation>,
        first: usize,
        now: i32,
    ) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/fighter.sd")?)?;
        Ok(Self {
            layer: super::super::strikes::layers(
                pvf,
                fx,
                &[
                    "character/fighter/effect/animation/poisonmist/start.ani",
                    "character/fighter/effect/animation/poisonmist/explosion.ani",
                ],
                now,
                first,
            )?,
            notice: None,
            area_def: Arc::new(ObjectDefinition::load(pvf, AREA.into())?),
            blast_def: Arc::new(ObjectDefinition::load(pvf, BLAST.into())?),
            offset: sd.int("pm x offset")?,
            air: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/poisonmist/throwair.ani",
            )?,
            land: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/poisonmist/throwland.ani",
            )?,
            smoke: Smoke::load(pvf)?,
            active: None,
            fired: false,
            created: false,
            drops: vec![],
            pulse: Default::default(),
        })
    }

    /// 652AD0 同时检查对象还在场、计时和角色的实时位置。
    pub(super) fn can_detonate(&self, r: &CharacterRuntime, w: &ObjectWorld) -> bool {
        self.active.as_ref().is_some_and(|a| {
            a.detonated.is_none()
                && (1300..=a.duration - 1000).contains(&r.resources.now_ms.wrapping_sub(a.start))
                && a.field.contains(r.position())
                && crate::global::object::IsExistObject(w, a.id)
        })
    }

    /// 6F1B1A 抛撒和 6F1C48 引爆均无状态参数。只有后者重建命中计数。
    pub(super) fn enter(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &ActionEntryRequest,
    ) -> Result<usize> {
        let s = GetSkill(&r.skills, MIST)
            .filter(|s| s.level > 0)
            .context("unlearned PoisonMist")?;
        ensure!(e.arguments.is_empty(), "invalid PoisonMist arguments");
        self.fired = false;
        if e.state.job::<State>() == Some(State::PoisonMist) {
            self.created = false;
            Ok(26)
        } else {
            let a = self.active.as_mut().context("missing PoisonMistArea")?;
            ensure!(a.detonated.is_none(), "duplicate PoisonMist explosion");
            a.hits = HitGroup::limited(GetIntData(s, 2, Some(m)));
            Ok(27)
        }
    }

    /// 6E3C51 仅横纵偏移随范围变化，抛撒高度至少为 30。6FCF33 在投影平面设定飞行时长。
    fn scatter(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == Direction::Right;
        let [x, y, z] = r.position();
        let scale = GetIntData(&r.skills.skills[&MIST], 0, Some(m)) as f32 * (1. / 460.);
        let adjust = |n: i32| truncate_i32(f64::from(n) * f64::from(scale));
        let px = |n: i32| x + if right { adjust(n) } else { -adjust(n) };
        for (i, ([sx, sy, sz], [dx, dy])) in SOURCE.into_iter().zip(DEST).enumerate() {
            let from = [px(sx), y + adjust(sy), (z + sz).max(30)];
            let to = [px(dx), y + adjust(dy), 0];
            let mut a = self.air.CreateDrawOnlyObject(now, from, right)?;
            let duration = (distance(from, to, false) / 2).min(300);
            let tail = duration.min(a.animation.clip.frames[1].delay_ms);
            delays(&mut a.animation, now, [duration - tail, tail])?;
            a.scale =
                interpolate_range(1., 2., (self.smoke.random.next_value() % 100) as i32, 99) as f32;
            SetfRotateAngle(
                &mut a.animation,
                -crate::global::math::Atan2((to[1] - from[1] + from[2]) as f32, (to[0] - from[0]) as f32),
            );
            self.drops.push(Drop {
                registration: a.registration,
                start: now,
                duration,
                from,
                to,
                sound: i == 4,
                scale: a.scale,
                right,
            });
            w.effects.push(a);
        }
        r.resources.play("CLAY_SHOOT");
        Ok(())
    }

    /// 6FD130 飞行图形和落地动画使用不同注册，完成后只保留落地动画。
    fn flight(&mut self, r: &mut CharacterRuntime, w: &mut ObjectWorld) -> Result<()> {
        let now = r.resources.now_ms;
        for d in &self.drops {
            let age = now.wrapping_sub(d.start);
            if age >= d.duration {
                w.effects.retain(|a| a.registration != d.registration);
                let mut land = self.land.CreateDrawOnlyObject(now, d.to, d.right)?;
                land.scale = d.scale;
                let first = land.animation.clip.frames[0].delay_ms;
                let second = land.animation.clip.frames[1].delay_ms + 300 - d.duration
                    + (self.smoke.random.next_value() % 700) as i32;
                delays(&mut land.animation, now, [first, second])?;
                w.effects.push(land);
                if d.sound {
                    r.resources.play("POISON_SWAMP");
                }
            } else if let Some(a) = w
                .effects
                .iter_mut()
                .find(|a| a.registration == d.registration)
            {
                a.position = std::array::from_fn(|k| {
                    GetUniformVelocity(d.from[k] as f32, d.to[k] as f32, age, d.duration)
                });
            }
        }
        self.drops
            .retain(|d| now.wrapping_sub(d.start) < d.duration);
        Ok(())
    }

    /// 6E3F1B 设置 21018 的地面坐标。接收端使用同一 SD 偏移。
    fn position(&self, r: &CharacterRuntime) -> [i32; 3] {
        let [x, y, _] = r.position();
        [
            x + if GetDirection(&r.resources) == Direction::Right {
                self.offset
            } else {
                -self.offset
            },
            y,
            0,
        ]
    }

    /// 6E3DD7 写入三项 WORD 和三项 DWORD，652D70 在两端按同序消费。
    pub(super) fn create(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        received: Option<&[u8]>,
    ) -> Result<bool> {
        if self.created
            || GetState(&r.action).job::<State>() != Some(State::PoisonMist)
            || p.direction.initial_right() != (GetDirection(&r.resources) == Direction::Right)
            || p.position.map(i32::from) != self.position(r)
        {
            return Ok(false);
        }
        let s = &r.skills.skills[&MIST];
        if GetLevelData(s, 1, s.level, Some(m)) != p.parameter {
            return Ok(false);
        }
        let radius = GetIntData(s, 0, Some(m)) / 2;
        let height = GetIntData(s, 1, Some(m));
        let level = GetLevelData(s, 0, s.level, Some(m));
        let duration = GetLevelData(s, 3, s.level, Some(m));
        let base = GetLevelData(s, 4, s.level, Some(m));
        let power = poison_damage(r, m, base);
        let damage = GetPower(s, 2, Some(m));
        let mut bytes = Vec::with_capacity(18);
        for n in [radius, height, level] {
            bytes.extend((n as u16).to_le_bytes());
        }
        for n in [duration, power, damage] {
            bytes.extend(n.to_le_bytes());
        }
        if received.is_some_and(|d| d != bytes) {
            return Ok(false);
        }
        let lifetime = p.parameter + 2300;
        let o = stationary(r, w, &self.area_def, p, bytes, received.is_some())?;
        o.scale_motion(radius as f32 * (1. / 230.))?;
        if let Some(a) = &mut o.animation {
            a.set_flip_type(1);
        }
        let field = Field {
            source: o.local_identity(),
            position: o.position(),
            radius,
            height,
            poison: poison(100., level, duration, power),
            targets: Default::default(),
        };
        self.active = Some(Area {
            id: o.id,
            start: r.resources.now_ms,
            duration: lifetime,
            right: o.motion.right,
            field,
            damage,
            trigger: IntervalTimer::new(100, -1, true, true),
            detonated: None,
            pending: vec![],
            hits: Default::default(),
            visible: false,
            looping: false,
            fade: false,
        });
        self.created = true;
        Ok(true)
    }

    /// 6E2717 以角色面前 36 为传播起点。6532E0 的爆点坐标始终相对 21018，自身不做第二次命中。
    pub(super) fn detonate(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        if GetState(&r.action).job::<State>() != Some(State::PoisonMistExplosion) {
            return Ok(false);
        }
        let Some(a) = self.active.as_mut().filter(|a| a.detonated.is_none()) else {
            return Ok(false);
        };
        let now = r.resources.now_ms;
        let age = now.wrapping_sub(a.start);
        a.detonated = Some(age.min(a.duration - 2500));
        a.hits.observe_departures(w);
        let [x, y, _] = r.position();
        let center = [
            x + if GetDirection(&r.resources) == Direction::Right {
                36
            } else {
                -36
            },
            y,
            0,
        ];
        let [ox, oy, oz] = a.field.position;
        for ([dx, dy, dz], size) in BLASTS.into_iter().zip(SCALE) {
            let px = ox + if a.right { dx } else { -dx };
            let dist = distance(center, [px, oy + dy, 0], true);
            a.pending.push(Burst {
                at: age + truncate_i32(f64::from(dist) * 3.5),
                position: [px, oy + dy, oz + dz],
                size,
            });
        }
        self.smoke.fade_all(now);
        Self::stop(r);
        r.resources.play("POISON_EXPLOSION");
        if let Some(shake) = r.skills.skills[&MIST].shake_screen(-1) {
            w.outputs
                .push((0, a.field.position, a.right, Command::Shake(shake)));
        }
        Ok(true)
    }

    /// 5F75F0 缩放主体、附层和攻击框。每个原表下标恰好消费一次。
    pub(super) fn blast(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        peer: bool,
        quality: usize,
    ) -> Result<bool> {
        let Some(a) = &mut self.active else {
            return Ok(false);
        };
        if p.parameter != a.damage {
            return Ok(false);
        }
        let Some(i) = a
            .pending
            .iter()
            .position(|b| b.position == p.position.map(i32::from) && b.size.to_le_bytes() == data)
        else {
            return Ok(false);
        };
        let o = stationary(r, w, &self.blast_def, p, data.to_vec(), peer)?;
        o.scale_motion(f32::from(a.pending[i].size) * 0.01)?;
        // 5EBB9E 在两份 ANI 上安装同一个角度，只影响图形。5EBBE4 按画质决定附层。
        let angle = interpolate_range(
            0.,
            f32::from_bits(0x40c8f5c3),
            (self.smoke.random.next_value() % 100) as i32,
            99,
        ) as f32;
        if let Some(animation) = &mut o.animation {
            SetfRotateAngle(animation, angle);
        }
        if quality == 0 {
            o.attached.clear();
        }
        for layer in &mut o.attached {
            SetfRotateAngle(&mut layer.clock, angle);
        }
        o.attack
            .as_mut()
            .context("missing PoisonMistExplosion ATK")?
            .damage = a.damage as f32;
        o.bind_group(&a.hits);
        a.pending.remove(i);
        Ok(true)
    }

    /// 6533C9 关闭两组身份不同的环境音。重复关闭不会启动任何新声音。
    fn stop(r: &mut CharacterRuntime) {
        for group in [10000, 10001] {
            r.resources
                .outputs
                .push(ActionOutput::StopSoundGroup(group));
        }
    }

    /// 653D20 的范围查询在 1300ms 后生效，每次检查最多一轮，持续到最后一秒前。
    pub(super) fn advance_area(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        quality: usize,
    ) -> Result<()> {
        self.flight(r, w)?;
        self.smoke.advance(r, w, fx)?;
        let Some(a) = &mut self.active else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let Some(o) = w.instances.iter().find(|o| o.id == a.id && !o.dead) else {
            Self::stop(r);
            self.smoke.fade_all(now);
            self.active = None;
            self.pulse.set(None);
            return Ok(());
        };
        a.field.source = o.local_identity();
        let age = now.wrapping_sub(a.start);
        if age >= 1300 && age <= a.duration - 1000 && a.trigger.isOnEvent(age) {
            self.pulse.set(Some(a.field.clone()));
        }
        if a.detonated.is_none() {
            if !a.visible && age >= 1300 {
                self.smoke.begin(r, &a.field, a.right, quality)?;
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("POISON_OUT".into(), 10001));
                a.visible = true;
            }
            if !a.looping && age >= 5000 {
                r.resources
                    .outputs
                    .push(ActionOutput::StopSoundGroup(10001));
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("POISON_FLOAT_LOOP".into(), 10000));
                a.looping = true;
            }
            if !a.fade && age >= a.duration - 2000 {
                self.smoke.fade_bottom(now);
                Self::stop(r);
                r.resources.play("POISON_DISAPPEAR");
                a.fade = true;
            }
            if age >= a.duration - 1000 {
                self.smoke.fade_air(now);
            }
        }
        if IsMyControlObject(r) {
            while let Some(a) = &self.active
                && let Some(b) = a.pending.iter().find(|b| age >= b.at)
            {
                let right = r.damage.random_value() % 2 != 0;
                let p = packet(r, BLAST, a.damage, b.position, right);
                let bytes = b.size.to_le_bytes();
                ensure!(
                    self.blast(r, w, p, &bytes, false, quality)?,
                    "invalid local PoisonMist explosion"
                );
            }
        }
        if let Some(a) = &self.active
            && a.detonated.map_or(age >= a.duration, |t| {
                age >= t + 1000 && a.pending.is_empty()
            })
        {
            if let Some(o) = w.instances.iter_mut().find(|o| o.id == a.id) {
                o.destroy()?;
            }
            self.active = None;
        }
        Ok(())
    }

    /// 6E3BDD 和 6EC57B 均只消费第 2 帧一次。接收席只播动作，实际生成来自 15 与 1A。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let cast = GetState(&r.action).job::<State>() == Some(State::PoisonMist);
        if !self.fired && GetCurrentFrameIndex(&body) >= 2 {
            self.fired = true;
            if cast {
                self.scatter(r, w, m)?;
                if IsMyControlObject(r) {
                    let s = &r.skills.skills[&MIST];
                    let p = packet(
                        r,
                        AREA,
                        GetLevelData(s, 1, s.level, Some(m)),
                        self.position(r),
                        GetDirection(&r.resources) == Direction::Right,
                    );
                    ensure!(
                        self.create(r, w, m, p, None)?,
                        "invalid local PoisonMist area"
                    );
                }
            } else if IsMyControlObject(r) && self.detonate(r, w)? {
                self.notice = r.network_identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: MIST as u8,
                    data: [],
                });
            }
        }
        if body.finished {
            if cast {
                next(
                    r,
                    CharacterState::Jump,
                    JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
                );
            } else {
                next(r, CharacterState::Standing, vec![]);
            }
        }
        Ok(())
    }

    /// 失去场景所有权后，旧对象和上一帧的命中请求均不可带入新房间。
    pub(super) fn reset(&mut self, r: &mut CharacterRuntime) {
        if self.active.is_some() {
            Self::stop(r);
        }
        self.active = None;
        self.notice = None;
        self.drops.clear();
        self.smoke.clear();
        self.pulse.set(None);
    }
    /// 653410 同队街霸与敌方目标使用相同高度和范围，伪装在最后一秒前解除。
    pub(super) fn field(&self, now: i32) -> Option<&Field> {
        self.active
            .as_ref()
            .filter(|a| (1300..=a.duration - 1000).contains(&now.wrapping_sub(a.start)))
            .map(|a| &a.field)
    }
}
