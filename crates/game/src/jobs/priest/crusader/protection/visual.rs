//! 5DD690、5DCBE0、5DEED0 的角色前后两趟及 51F090 独立粒子。ANI 始终使用实例时钟。
use crate::global::animation::{
    AnimationProc, GetAnimationFrameIndex, GetFrameStartTime, IsEnd,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::{
    action::Number::Fixed,
    numeric::degree_sin_cos,
    particle_scene::GraphicSource,
    passive_object::{EffectClip, MonsterWarning, ObjectDefinition},
};

/// 原目录与相对地址共同作为素材扫描入口，避免依赖用户本机的解包文件。
macro_rules! clips {
    ($($name:literal),+ $(,)?)=>{[$(concat!("character/priest/effect/animation/",$name,".ani")),+]};
}
const PATHS: [&str; 42] = clips![
    "emblemofsafeguard/buff1",
    "emblemofsafeguard/buff2",
    "emblemofsafeguard/buff3",
    "emblemofsafeguard/buff4",
    "emblemofsafeguard/guard1",
    "emblemofsafeguard/guard2",
    "divinelight/appear",
    "divinelight/stay",
    "divinelight/disappear",
    "divinelight/damage1",
    "divinelight/damage2",
    "divinelight/loop1",
    "divinelight/loop2",
    "divinelight/loop3",
    "healwind/buffappear",
    "healwind/buffstay",
    "healwind/buffdisappear",
    "healwind/buffdamage1",
    "healwind/buffdamage2",
    "healwind/buffloop1",
    "healwind/buffloop2",
    "healwind/buffloop3",
    "fountainoflife/target_angel_r",
    "fountainoflife/target_glow_r",
    "fountainoflife/target_angel_l",
    "fountainoflife/target_glow_l",
    "fountainoflife/h_fly2",
    "fountainoflife/h_fly1",
    "fountainoflife/h_fly3_1",
    "fountainoflife/h_fly3_2",
    "fountainoflife/h_come_angel_down",
    "fountainoflife/h_life",
    "fountainoflife/disappear_glow",
    "fountainoflife/disappear_angel",
    "revengeoflight/buffstart1",
    "revengeoflight/buffstart2",
    "revengeoflight/buffloop",
    "revengeoflight/sparkdiamond",
    "revengeoflight/spark1",
    "revengeoflight/spark2",
    "revengeoflight/spark3",
    "revengeoflight/spark4",
];
const APPEAR: usize = 6;
const WIND_APPEAR: usize = 14;
const TARGET: usize = 22;
const ANGEL: usize = 26;
const DOWN: usize = 30;
const LIFE: usize = 31;
const START: usize = 34;
const SPARKS: [[i32; 2]; 14] = [
    [-7, 117],
    [-28, 99],
    [1, 108],
    [-8, 80],
    [-5, 73],
    [25, 89],
    [-38, 62],
    [-2, 139],
    [7, 73],
    [-28, 27],
    [6, 20],
    [15, 25],
    [-15, -3],
    [19, -10],
];
const DIAMOND: [[i32; 2]; 3] = [[-47, 1], [47, 1], [7, -48]];

pub(super) struct Resources {
    clips: Vec<EffectClip>,
    burst: [Arc<GraphicSource>; 2],
    life: Arc<GraphicSource>,
    pub(super) warning: MonsterWarning,
    pub(super) bolt: Arc<ObjectDefinition>,
}

impl Resources {
    /// 48012 的模式传一，子对象由 24012 OBJ 和 RevengeThunderBolt.atk 初始化。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let mut clips = PATHS
            .iter()
            .map(|path| EffectClip::load(a, path))
            .collect::<Result<Vec<_>>>()?;
        // 5DCDF0 按模式选目录，5DD030…5DD047 只把 +80 出现动画的前三帧双轴展开。
        for slot in [APPEAR, WIND_APPEAR] {
            clips[slot].set_frame_flip_type(0..3, 3)?;
        }
        Ok(Self {
            clips,
            burst: [
                crate::global::particle::CreateParticleCreater(a, "character/priest/effect/particle/divinelight.ptl")?,
                crate::global::particle::CreateParticleCreater(a, "character/priest/effect/particle/healwind.ptl")?,
            ],
            life: crate::global::particle::CreateParticleCreater(
                a,
                "character/priest/effect/particle/fountainoflifeparticle.ptl",
            )?,
            warning: MonsterWarning::load(a, &[Fixed(0), Fixed(0), Fixed(0), Fixed(1)])?,
            bolt: Arc::new(ObjectDefinition::load(a, 24012)?),
        })
    }
}

struct Layer {
    slot: usize,
    back: bool,
    flip: Option<bool>,
    visual: Visual,
}

struct ShieldClock {
    first: usize,
    disappear: i32,
    pending: Option<(usize, f32, i32)>,
}
struct AngelClock {
    begin: i32,
    end: i32,
    landing: Option<i32>,
    own: bool,
    landed: Option<i32>,
    down: bool,
    ready: bool,
    flash: u8,
    emitter: Option<crate::particle::Emitter>,
}
#[derive(Default)]
pub(super) struct Layers {
    active: Vec<Layer>,
    shield: Option<ShieldClock>,
    burst: Option<bool>,
    angel: Option<AngelClock>,
    spark_timer: Option<crate::interval_timer::IntervalTimer>,
    diamond: usize,
}

impl Layers {
    /// 创建一次动作，实例级的偏移、旋转和换帧不写回共享资源。
    fn start(&mut self, res: &Resources, slot: usize, now: i32, z: i32, back: bool) -> Result<()> {
        let clip = &res.clips[slot];
        let visual = Visual {
            projected_height: 0.,
            path: clip.path,
            animation: clip.start(now)?,
            icon: None,
            // 5DCC67 对护盾主层、循环和损伤统一向上偏移 46h。
            offset: [
                0,
                0,
                if (APPEAR..TARGET).contains(&slot) {
                    70
                } else {
                    z
                },
            ],
            alpha: None,
        };
        let flip = if (APPEAR..TARGET).contains(&slot) || slot == ANGEL || slot == ANGEL + 1 {
            Some(false)
        } else {
            None
        };
        self.active.push(Layer {
            slot,
            back,
            flip,
            visual,
        });
        Ok(())
    }
    /// 同类重挂只移除该类的旧图层，其他附加的时钟保留。
    fn clear(&mut self, slots: std::ops::Range<usize>) {
        self.active.retain(|v| !slots.contains(&v.slot));
    }
    /// 施放与实际目标分离时由该受体播放目标天使，护盾末段从原消失片段求开始时刻。
    pub(super) fn begin(
        &mut self,
        res: &Resources,
        id: i32,
        now: i32,
        height: i32,
        duration: i32,
        own: bool,
        clock_origin: i32,
    ) -> Result<()> {
        match id {
            EMBLEM => {
                self.clear(0..APPEAR);
                // 5DD637 的 +B4 为 Guard1，5DD671 初始选择该循环层。
                for slot in 0..5 {
                    self.start(
                        res,
                        slot,
                        now,
                        if matches!(slot, 0 | 3 | 4) {
                            height / 2
                        } else {
                            0
                        },
                        slot == 1,
                    )?;
                }
            }
            LIGHT | WIND => {
                self.clear(APPEAR..TARGET);
                self.burst = None;
                let first = if id == LIGHT { APPEAR } else { WIND_APPEAR };
                let len = res.clips[first + 2].start(now)?.clip.duration_ms();
                let disappear = if duration > 0 {
                    now.wrapping_add(duration - len)
                } else {
                    i32::MAX
                };
                self.shield = Some(ShieldClock {
                    first,
                    disappear,
                    pending: None,
                });
                self.start(res, first, now, 0, false)?;
            }
            FOUNTAIN => {
                self.clear(TARGET..START);
                self.angel = Some(AngelClock {
                    begin: clock_origin,
                    end: now.wrapping_add(duration),
                    landing: None,
                    landed: None,
                    own,
                    down: false,
                    ready: false,
                    flash: 0,
                    emitter: None,
                });
                // 5DF0A3 自身目标同样推进全部四个时钟，5DF0B0 仅跳过提交。
                for slot in TARGET..ANGEL {
                    self.start(res, slot, now, 0, false)?;
                }
            }
            REVENGE => {
                self.diamond += 1;
                // 5E00AA…5E00BE 配置 100、-1、0、0。B2FAA0 首次检查建立起点。
                self.spark_timer = Some(crate::interval_timer::IntervalTimer::new(
                    100, -1, false, false,
                ));
                self.clear(START..START + 3);
                for slot in START..START + 2 {
                    self.start(res, slot, now, 0, false)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 5DDE50 只重启 +B8 的 Guard2。5DD7D9 在单次动画完成后恢复原 Guard1。
    pub(super) fn guard(&mut self, res: &Resources, now: i32, height: i32) -> Result<()> {
        self.clear(5..6);
        self.start(res, 5, now, height / 2, false)
    }
    /// 5DD060 命中后播放本模式的两张损伤层。
    pub(super) fn shield_hit(
        &mut self,
        res: &Resources,
        wind: bool,
        now: i32,
        flip: bool,
    ) -> Result<()> {
        let first = if wind { WIND_APPEAR } else { APPEAR };
        self.clear(first + 3..first + 5);
        for slot in first + 3..first + 5 {
            self.start(res, slot, now, 0, false)?;
            self.active.last_mut().unwrap().flip = Some(flip);
        }
        Ok(())
    }
    /// 5DD1E0 停止持续层，最多播放一次消失动画，破碎粒子交给场景时钟。
    pub(super) fn end_shield(
        &mut self,
        res: &Resources,
        wind: bool,
        broken: bool,
        now: i32,
    ) -> Result<()> {
        if let Some(clock) = self.shield.take() {
            self.clear(APPEAR..TARGET);
            self.start(res, clock.first + 2, now, 0, false)?;
        }
        if broken {
            self.burst = Some(wind);
        }
        Ok(())
    }
    /// 5E06CF 将两份启动动画分别返回第 4 帧，触发 5E0300 的三个独立 SparkDiamond。
    pub(super) fn revenge_hit(&mut self, res: &Resources, now: i32) -> Result<()> {
        self.clear(START..START + 3);
        for slot in START..START + 2 {
            self.start(res, slot, now, 0, false)?;
            SetAnimationCurrentTimeByFrame(
                &mut self.active.last_mut().unwrap().visual.animation,
                4,
                now,
            )?;
        }
        self.diamond += 1;
        Ok(())
    }
    /// 5DEB24 恢复等待天使落地后 H_Life 创建，不按任意帧数提前释放无敌。
    pub(super) fn life_ready(&self) -> bool {
        self.angel.as_ref().is_none_or(|a| a.landed.is_some())
    }
    /// 5DE0F0 使用相差半周的两只天使，5DF20C 固定在前景，第二只天使额外偏移 1000 毫秒。
    fn angels(
        &mut self,
        res: &Resources,
        particles: &mut ParticleScene,
        now: i32,
        pos: [i32; 3],
        right: bool,
        stage: Option<LifeStage>,
    ) -> Result<()> {
        let Some(mut a) = self.angel.take() else {
            return Ok(());
        };
        let Some(stage) = stage else {
            self.clear(TARGET..START);
            if !a.down && now >= a.end {
                for dx in [60, -60] {
                    for clip in &res.clips[32..34] {
                        clip.emit(
                            particles,
                            [pos[0] + dx, pos[1], pos[2] + 130],
                            true,
                            None,
                            now,
                        )?;
                    }
                }
            }
            return Ok(());
        };
        if matches!(stage, LifeStage::Recovering(_)) && a.landing.is_none() {
            // 5DEAF0 将阶段直接写一，可中止目标入场。5DEF0E 记录时刻后才检查高度。
            a.landing = Some(now);
            a.down = true;
            self.clear(TARGET..LIFE);
        }
        if self.active.iter().any(|v| v.slot == TARGET) {
            self.angel = Some(a);
            return Ok(());
        }
        self.clear(TARGET..ANGEL);
        if a.ready && a.landed.is_none() {
            // 5DEF90 先切阶段二，下一趟 5DEFA8 才创建 H_Life。
            res.clips[LIFE].emit(particles, pos, right, None, now)?;
            a.landed = Some(now);
        }
        if let Some(start) = a.landed {
            // 5DF123…5DF1B3 同时为主体和装扮写入 FFFF93C4，白色遮罩在 500 毫秒内减至零。
            a.flash = GetUniformVelocity(255., 0., now.wrapping_sub(start), 500) as u8;
        } else {
            let elapsed = a.landing.map_or(0, |t| now.wrapping_sub(t).clamp(0, 1000));
            let fall = if pos[2] <= 0 {
                GetUniformVelocity(0., 130., elapsed, 1000)
            } else {
                0
            };
            if fall == 130 {
                self.clear(ANGEL..LIFE);
                a.ready = true;
            } else {
                let angle = -(now.wrapping_sub(a.begin) % 2000) * 360 / 2000;
                let radius = f64::from(GetUniformVelocity(60., 10., elapsed, 1000));
                let z = 130 - fall;
                let mut offsets = [[0; 3]; 2];
                for (i, offset) in offsets.iter_mut().enumerate() {
                    let (sin, cos) = degree_sin_cos(angle + i as i32 * 180);
                    *offset = [
                        truncate_i32(cos * radius),
                        0,
                        z + truncate_i32(sin * radius * 29. * f64::from(0.01_f32)),
                    ];
                }
                if !self.active.iter().any(|v| (ANGEL..LIFE).contains(&v.slot)) {
                    for i in 0..2 {
                        self.start(res, ANGEL, now, 0, false)?;
                        self.start(res, ANGEL + 1, now, 0, false)?;
                        if a.down {
                            self.start(res, DOWN, now, 0, false)?;
                        }
                        self.start(res, ANGEL + 2 + i, now, 0, false)?;
                    }
                }
                let mut index = 0usize;
                for v in self
                    .active
                    .iter_mut()
                    .filter(|v| (ANGEL..LIFE).contains(&v.slot))
                {
                    if v.slot == ANGEL {
                        index += 1;
                        let phase = (now.wrapping_sub(a.begin) + (index as i32 - 1) * 1000)
                            .rem_euclid(2000);
                        v.visual.animation.seek_elapsed(phase, now)?;
                        // 5DE1DF 定位后，5DF242 在本趟 AD9230 之前立即采样当前帧。
                        AnimationProc(&mut v.visual.animation, now)?;
                    }
                    v.visual.offset = offsets[index.saturating_sub(1).min(1)];
                }
                if !a.down {
                    // 5DF314 的 +0C → 456910 → 93D4E0 每次重置时钟，只交付本次 +5C 产生的粒子。
                    let emitter = a.emitter.get_or_insert_with(|| particles.emitter(now));
                    for [x, _, z] in offsets {
                        emitter.restart(now);
                        particles.emit_following(
                            &res.life,
                            emitter,
                            [pos[0] + x, pos[1] - z, pos[2] - 25],
                            now,
                            None,
                        )?;
                    }
                }
            }
        }
        self.angel = Some(a);
        Ok(())
    }

    /// 5DD3E2 的三种护盾附层只在上一张完成后抽取，5E017E 的电光按 100 毫秒定时器运行。
    pub(super) fn advance(
        &mut self,
        res: &Resources,
        particles: &mut ParticleScene,
        now: i32,
        pos: [i32; 3],
        right: bool,
        stage: Option<LifeStage>,
        emblem: bool,
        shield: bool,
        revenge: bool,
        mut random: impl FnMut() -> u32,
    ) -> Result<()> {
        for row in &mut self.active {
            AnimationProc(&mut row.visual.animation, now)?;
        }
        self.active.retain(|v| !IsEnd(&v.visual.animation));
        if !emblem {
            self.clear(0..APPEAR);
        } else if !self.active.iter().any(|v| v.slot == 0) {
            self.clear(0..4);
        }
        if let Some(wind) = self.burst.take() {
            // 5DD357…5DD383 调一次 +5C 随即释放，原档位为零时不在下一帧补发。
            particles.emit_once(
                &res.burst[usize::from(wind)],
                [pos[0], pos[1], pos[2] + 80],
                right,
                now,
            )?;
        }
        if let Some(mut clock) = self.shield.take() {
            let first = clock.first;
            if !shield || now >= clock.disappear {
                self.shield = Some(clock);
                self.end_shield(res, first == WIND_APPEAR, false, now)?;
            } else {
                if !self
                    .active
                    .iter()
                    .any(|v| v.slot == first || v.slot == first + 1)
                {
                    self.start(res, first + 1, now, 0, false)?;
                }
                let stay = self.active.iter().any(|v| v.slot == first + 1);
                if stay
                    && clock.pending.is_none()
                    && !self
                        .active
                        .iter()
                        .any(|v| (first + 5..first + 8).contains(&v.slot))
                {
                    clock.pending = Some((
                        first + 5 + (random() % 3) as usize,
                        crate::global::math::ToRadian((random() % 360) as f32),
                        now.wrapping_add(100 + (random() % 300) as i32),
                    ));
                }
                if let Some((slot, rotation, _)) = clock.pending.take_if(|v| now >= v.2) {
                    self.start(res, slot, now, 0, false)?;
                    self.active.last_mut().unwrap().visual.animation.rotation = rotation;
                }
                self.shield = Some(clock);
            }
        }
        self.angels(res, particles, now, pos, right, stage)?;
        let dir = if right { 1 } else { -1 };
        for _ in 0..std::mem::take(&mut self.diamond) {
            for [x, y] in DIAMOND {
                res.clips[37].emit(
                    particles,
                    [pos[0] + dir * x, pos[1] + y, pos[2]],
                    right,
                    None,
                    now,
                )?;
            }
        }
        if !revenge {
            self.spark_timer = None;
            self.clear(START..START + 3);
        } else {
            if !self
                .active
                .iter()
                .any(|v| (START..START + 3).contains(&v.slot))
            {
                self.start(res, START + 2, now, 0, false)?;
            }
            if self.spark_timer.as_mut().is_some_and(|t| t.isOnEvent(now)) {
                let spark = &res.clips[38 + (random() % 4) as usize];
                let [x, z] = SPARKS[(random() % 14) as usize];
                spark.emit(
                    particles,
                    [pos[0] + dir * x, pos[1] + 1, pos[2] + z],
                    right,
                    None,
                    now,
                )?;
            }
        }
        Ok(())
    }
}

impl CommonSkills {
    /// 角色和装备两趟绘制之前只借用已启动的附层，离屏仍由游戏时钟回收。
    pub fn protection_visuals(&self, behind: bool) -> impl Iterator<Item = &Visual> {
        self.oriented_protection_visuals(behind, false).map(|v| v.0)
    }

    /// 5DD1BE 按本击的实际方向保存两层防御闪光的翻转，护盾本体和天使前两层固定正向。
    pub fn oriented_protection_visuals(
        &self,
        behind: bool,
        mirrored: bool,
    ) -> impl Iterator<Item = (&Visual, bool)> {
        self.priest_protection.current.iter().flat_map(move |p| {
            let guard_hit = p.layers.active.iter().any(|v| v.slot == 5);
            let appear = p
                .layers
                .active
                .iter()
                .any(|v| matches!(v.slot, APPEAR | WIND_APPEAR));
            p.layers
                .active
                .iter()
                // 5DFA50 为 ret 10h。三个复仇时钟重置但不参与 +14 绘制，仅提交独立火花。
                .filter(move |v| v.slot < START && v.back == behind && !IsEnd(&v.visual.animation))
                .filter(move |v| v.slot != 4 || !guard_hit)
                .filter(move |v| {
                    !(TARGET..ANGEL).contains(&v.slot)
                        || p.layers.angel.as_ref().is_some_and(|a| !a.own)
                })
                .filter(move |v| {
                    !appear
                        || !(APPEAR..TARGET).contains(&v.slot)
                        || matches!(v.slot, APPEAR | WIND_APPEAR)
                })
                .map(move |v| (&v.visual, v.flip.unwrap_or(mirrored)))
        })
    }
    /// 5DDD10 按 Buff1 的帧位置设置角色和装扮的共同附色。
    pub fn protection_overlay(&self) -> Option<(i16, [u8; 4])> {
        let p = self.priest_protection.current.as_ref()?;
        if let Some(a) = p.layers.angel.as_ref().filter(|a| a.flash > 0) {
            return Some((1, [255, 147, 196, a.flash]));
        }
        let clock = &p
            .layers
            .active
            .iter()
            .find(|v| v.slot == 0)?
            .visual
            .animation;
        let alpha = match GetAnimationFrameIndex(clock)? {
            3..=5 => 180,
            6..=8 => {
                let start = GetFrameStartTime(clock, 6);
                let t = clock
                    .frame_start_ms
                    .wrapping_add(clock.frame_elapsed_ms())
                    .wrapping_sub(start);
                GetUniformVelocity(180., 0., t, start + 100)
            }
            _ => return None,
        };
        (alpha > 0).then_some((1, [180, 80, 0, alpha as u8]))
    }
}
