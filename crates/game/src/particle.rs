//! PTL 的发射时钟和运动块。每个实例只保存随机修正，不复制声明、路径和对象表。
use crate::global::motion::GetUniformVelocity;
use crate::{
    numeric::truncate_i32,
    particle_quality::EffectFrame,
    random::{SeededRandom, interpolate_range},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::particle::{Axis, ParticleDocument};
use std::sync::LazyLock;

/// 102A11C 三轴在地图坐标中的百分比。
pub(crate) const SCALE: [i32; 3] = [100, 29, 100];

#[derive(Clone, Copy, Debug, Default)]
pub struct Variation {
    amplitude: [i32; 3],
    period: i32,
    term: i32,
    life: i32,
}

/// 93D950：先按千分比做有符号整数运算，再计算位移。
fn scaled(value: i32, delta: i32) -> i32 {
    if delta == 0 {
        value
    } else {
        value.wrapping_mul(1000 + delta) / 1000
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spawn {
    pub object: usize,
    pub at: i32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub variation: Variation,
}

impl Spawn {
    /// 93D950 在发送前将直线轴两端按同一个随机数缩放。观察端不重复抽取。
    pub(crate) fn straight_document(&self, base:&ParticleDocument)->Result<ParticleDocument>{
        let mut doc=base.clone();
        for (axis,delta) in doc.axes.iter_mut().zip(self.variation.amplitude) {
            ensure!(axis.kind=="[straight line]", "not a straight burst");
            axis.first=axis.first.map(|x|scaled(x,delta));
        }
        doc.rotation=self.rotation.map(|x|x as i32);
        doc.changing_term=scaled(doc.changing_term,self.variation.term);
        doc.life=doc.life.map(|x|if x==0{0}else{scaled(x,self.variation.life).max(1)});
        Ok(doc)
    }
}

/// 93D950..93DAB0 核对同一次取样可能产生的直线运动块，不能仅验证两个端点各自的范围。
pub(crate) fn accepts_straight(base:&ParticleDocument,m:&dnf_protocol::peer::ParticleMovement)->Result<Option<ParticleDocument>>{
    if !valid_rotation(base,m.rotation){return Ok(None);}
    let width=base.random_range.checked_mul(10).context("particle random range overflow")?;
    let range=-width/2..=width-width/2;
    let mut doc=base.clone();
    for (axis,first) in doc.axes.iter_mut().zip(m.first){
        if axis.kind!="[straight line]" || !range.clone().any(|d|axis.first.map(|x|scaled(x,d))==first){
            return Ok(None);
        }
        axis.first=first;
    }
    if !range.clone().any(|d|scaled(base.changing_term,d)==m.changing_term)
        || !range.clone().any(|d|match base.life{
            Some(x) if x!=0=>scaled(x,d).max(1)==m.life,_=>m.life==0
        }) {return Ok(None);}
    doc.changing_term=m.changing_term;
    doc.life=base.life.map(|_|m.life);
    doc.rotation=m.rotation.map(i32::from);
    Ok((crate::passive_object::moving::movement(&doc,m.position,m.right)?==*m).then_some(doc))
}

pub struct Emitter {
    pub origin_ms: i32,
    elapsed: i32,
    credit: f32,
    previous: Option<[f32; 3]>,
    finished: bool,
    refresh_ms: Option<i32>,
    last_refresh: Option<i32>,
    factor: f32,
}

impl Emitter {
    /// 93D4E0 保留首粒的额度，位置在首次绑定发射器时安装。
    pub fn new(now: i32) -> Self {
        Self {
            origin_ms: now,
            elapsed: 0,
            credit: 1.,
            previous: None,
            finished: false,
            refresh_ms: None,
            last_refresh: None,
            factor: 1.,
        }
    }

    /// 93B2F0、93B340 为每个场景发射器独立抽取一次倍率更新周期。
    pub fn scene(now: i32, random: u32) -> Self {
        Self {
            refresh_ms: Some(1000 + (random % 300) as i32),
            ..Self::new(now)
        }
    }

    /// 456910 → 93D4E0、B2FA60 清除额度和已发射计数，保留构造时抽取的刷新周期。
    pub(crate) fn restart(&mut self, now: i32) {
        *self = Self {
            refresh_ms: self.refresh_ms,
            ..Self::new(now)
        };
    }

    /// 450D40 用绝对位置覆盖声明中心，抵消普通发射入口的局部创建偏移。
    pub(crate) fn origin(doc: &ParticleDocument, point: [i32; 3], right: bool) -> [f32; 3] {
        std::array::from_fn(|i| {
            let offset = doc.creation_pos[i] as f32;
            point[i] as f32 - if i == 0 && !right { -offset } else { offset }
        })
    }

    /// 450DB0 返回已推进时钟的完成位，和本帧实际产生的粒数无关。
    pub fn complete(&self) -> bool {
        self.finished
    }

    /// 93D580 将数量限制换算为最后一次发射时间，时间上限不含右端点。
    pub(crate) fn end(doc: &ParticleDocument, freq: f32) -> i32 {
        let time = doc.max_time.saturating_sub(1).max(0);
        let number = if doc.max_count > 0 {
            truncate_i32(f64::from(doc.max_count - 1) * 1000. / f64::from(freq))
        } else {
            0
        };
        match (time, number) {
            (0, n) => n,
            (t, 0) => t,
            (t, n) => t.min(n),
        }
    }

    /// 93DCE0、450DF0 先缩放本次增量，再累加并保留小数。零档位不推进上次发射时间。
    pub fn advance(
        &mut self,
        doc: &ParticleDocument,
        now: i32,
        position: [f32; 3],
        right: bool,
        quality: usize,
        random: impl FnMut() -> u32,
    ) -> Result<Vec<Spawn>> {
        self.advance_frame(
            doc,
            now,
            position,
            right,
            EffectFrame {
                grade: quality,
                ..Default::default()
            },
            random,
        )
    }

    /// 93BDA0 在原发射时钟上刷新倍率，单次发射额外经过 93DDF9 的档位上限。
    pub fn advance_frame(
        &mut self,
        doc: &ParticleDocument,
        now: i32,
        position: [f32; 3],
        right: bool,
        frame: EffectFrame,
        random: impl FnMut() -> u32,
    ) -> Result<Vec<Spawn>> {
        let mut result = Vec::new();
        self.advance_into(doc, now, position, right, frame, random, &mut result)?;
        Ok(result)
    }

    /// 93BF32 要求先生成整批运动块再抽取素材。一次只处理一个发射器，场景可顺序复用缓冲。
    pub(crate) fn advance_into(
        &mut self,
        doc: &ParticleDocument,
        now: i32,
        position: [f32; 3],
        right: bool,
        frame: EffectFrame,
        mut random: impl FnMut() -> u32,
        result: &mut Vec<Spawn>,
    ) -> Result<()> {
        result.clear();
        let elapsed = now.wrapping_sub(self.origin_ms);
        ensure!(elapsed >= self.elapsed, "particle clock moved backwards");
        ensure!(frame.grade <= 3, "invalid effect quality");
        let freq = doc.frequency.unwrap_or_default();
        if self.finished || freq == 0. || doc.objects.is_empty() {
            self.finished = true;
            return Ok(());
        }
        let center = std::array::from_fn(|k| {
            position[k] + doc.creation_pos[k] as f32 * if k == 0 && !right { -1. } else { 1. }
        });
        let previous = *self.previous.get_or_insert(center);
        if let Some(interval) = self.refresh_ms
            && self
                .last_refresh
                .is_none_or(|last| elapsed.wrapping_sub(last) >= interval)
        {
            self.last_refresh = Some(elapsed);
            self.factor = frame.factor(doc, center, freq);
        }
        let rates = doc.effect_rate.unwrap_or([100; 3]);
        // B2D93D 切到自动后首次调档前索引为 3，+D0 只定义了对象顺序字节。
        let selected = rates
            .get(frame.grade)
            .copied()
            .unwrap_or_else(|| i32::from(doc.order == "[randomize]"));
        if selected == 0 || self.factor == 0. {
            return Ok(());
        }
        let burst = freq == -1.;
        let rate = if burst {
            let cap = if (frame.score - 1.).abs() <= frame.score.abs() * f32::EPSILON {
                2
            } else {
                1
            };
            rates[frame.grade.min(cap)]
        } else {
            selected
        };
        let scale =
            |n: f32| f64::from(rate) * f64::from(self.factor) * f64::from(n) * f64::from(0.01_f32);
        let mut delta = 0;
        if burst {
            self.finished = true;
            self.credit = scale(doc.max_count as f32) as f32;
        } else if elapsed != self.elapsed {
            ensure!(freq > 0. && freq.is_finite(), "invalid particle frequency");
            let end = Self::end(doc, freq);
            self.finished = end != 0 && elapsed >= end;
            let latest = if self.finished { end } else { elapsed };
            delta = latest - self.elapsed;
            self.elapsed = latest;
            let amount = (f64::from(delta) * f64::from(freq) * f64::from(0.001_f32)) as f32;
            self.credit = (f64::from(self.credit) + scale(amount)) as f32;
        }
        let count = truncate_i32(self.credit.into());
        if count <= 0 {
            return Ok(());
        }
        self.credit -= count as f32;
        // 93DF20 长帧补发的年龄随序号单调递增，过期尾部既不采样也不分配缓冲。
        let wanted = match doc.life {
            Some(life) if life > 0 && burst && elapsed >= life => 0,
            Some(life) if life > 0 && delta > life => {
                ((i64::from(life) * i64::from(count) + i64::from(delta) - 1) / i64::from(delta))
                    as usize
            }
            _ => count as usize,
        };
        result.try_reserve(wanted)?;
        for i in 0..count {
            // 93DF20..93DF65：正频率补发按本批序号回推年龄，单批使用生成器已经过的时间。
            let age = if burst {
                elapsed
            } else {
                truncate_i32(f64::from(i) * f64::from(delta) / f64::from(count))
            };
            if doc.life.is_some_and(|life| life != 0 && age >= life) {
                break;
            }
            let mut spawn = sample(doc, center, right, now.wrapping_sub(age), &mut random)?;
            // 93DFB1..93E02E 只覆盖发生位移的轴，其余轴保留随机区域偏移。
            if doc.correct {
                for k in 0..3 {
                    if previous[k] != center[k] {
                        spawn.position[k] =
                            GetUniformVelocity(previous[k], center[k], i + 1, count) as f32;
                    }
                }
            }
            result.push(spawn);
        }
        self.previous = Some(center);
        // 93BF32 在整批运动块产生后才选择素材，顺序模式超过末项时保持末项。
        for (i, spawn) in result.iter_mut().enumerate() {
            spawn.object = if doc.order == "[in order]" {
                i.min(doc.objects.len() - 1)
            } else {
                random() as usize % doc.objects.len()
            };
        }
        Ok(())
    }
}

/// BD3000、93DBBE 构造 0 至 180 度的累计权重，只初始化一次。
static CIRCLE: LazyLock<[u32; 181]> = LazyLock::new(|| {
    let mut sum = 0;
    std::array::from_fn(|i| {
        let sine = crate::global::math::Sin(crate::global::math::ToRadian(i as f64)) as f32;
        sum += (f64::from(sine) * 1000.) as u32;
        sum
    })
});

/// 93D6B0 的闭区间整数偏移，奇数宽度的中心按整数除法取值。
fn offset(width: i32, random: &mut impl FnMut() -> u32) -> i32 {
    if width == 0 {
        0
    } else {
        (random() as i32).wrapping_rem(width.wrapping_add(1)) - width / 2
    }
}

/// 93D89A 与 93D8B0 对查表值乘半径，分别向零截断。
fn circle_offset(direction: u32, radius: usize) -> [i32; 2] {
    let (sin, cos) = crate::global::math::ToRadian(f64::from(direction)).sin_cos();
    [cos, sin].map(|v| truncate_i32(radius as f64 * f64::from(v as f32)))
}

/// 只接受原取样函数能产生的整数角度。对端不重新抽样，也不消耗本机随机序列。
pub(crate) fn valid_rotation(doc: &ParticleDocument, angles: [i16; 3]) -> bool {
    let [x, y, z] = angles.map(i32::from);
    let actual = [
        x.wrapping_sub(doc.rotation[0]),
        y.wrapping_sub(doc.rotation[1]),
    ];
    if doc.range_type == "[circle]" {
        let direction = 90 - z;
        let radius = doc.angle[0] / 2;
        (0..360).contains(&direction)
            && (0..CIRCLE.len() as i32).contains(&radius)
            && (0..=radius as usize).any(|r| circle_offset(direction as u32, r) == actual)
    } else {
        z == doc.rotation[2]
            && actual
                .into_iter()
                .zip(doc.angle)
                .all(|(v, width)| (-width / 2..=width - width / 2).contains(&v))
    }
}

/// 93D680 在复制运动块后按创建区域、角度、运动参数的顺序取样。
fn sample(
    d: &ParticleDocument,
    center: [f32; 3],
    right: bool,
    at: i32,
    random: &mut impl FnMut() -> u32,
) -> Result<Spawn> {
    let area = rotate(
        d.area.map(|v| offset(v.max(0), random) as f32),
        d.area_rotation.map(|v| v as f32),
    );
    let position = std::array::from_fn(|k| {
        let n = (area[k] as i32).wrapping_mul(SCALE[k]) / 100;
        center[k]
            + if k == 0 && !right {
                -(n as f32)
            } else {
                n as f32
            }
    });
    let mut rotation = d.rotation.map(|v| v as f32);
    if d.range_type == "[circle]" {
        let direction = random() % 360;
        rotation[2] = 90. - direction as f32;
        if d.angle[0] != 0 {
            let radius = usize::try_from(d.angle[0] / 2)?;
            ensure!(radius < CIRCLE.len(), "particle angle exceeds circle table");
            let value = SeededRandom { seed: random() }.next_value() % (CIRCLE[radius] + 1);
            let distance = CIRCLE[..radius].partition_point(|v| *v < value);
            for (v, delta) in rotation.iter_mut().zip(circle_offset(direction, distance)) {
                *v += delta as f32;
            }
        }
    } else {
        for (angle, width) in rotation.iter_mut().zip(d.angle) {
            ensure!(width != -1, "invalid rectangle angle width");
            *angle += offset(width, random) as f32;
        }
    }
    let mut variation = Variation::default();
    if d.random_range != 0 {
        let width = d
            .random_range
            .checked_mul(10)
            .ok_or_else(|| anyhow::anyhow!("particle random range overflow"))?;
        let amplitude = offset(width, random);
        variation.period = offset(width, random);
        for (v, axis) in variation.amplitude.iter_mut().zip(&d.axes) {
            *v = match axis.kind.as_str() {
                "[straight line]" => offset(width, random),
                "[sin]" | "[cos]" => amplitude,
                _ => 0,
            };
        }
        variation.term = offset(width, random);
        if d.life.unwrap_or_default() != 0 {
            variation.life = offset(width, random);
        }
    }
    Ok(Spawn {
        at,
        object: 0,
        position,
        rotation,
        variation,
    })
}

/// 93CCC0 与 93D2E7 的平面顺序分别为 ZY、XZ、XY，各平面写回单精度。
fn rotate(point: [f32; 3], angles: [f32; 3]) -> [f32; 3] {
    rotate_vectors([point], angles)[0]
}

/// 同一运动块的位移和速度使用相同角度，每个平面只算一次三角函数，仍逐平面回写单精度。
fn rotate_vectors<const N: usize>(mut points: [[f32; 3]; N], angles: [f32; 3]) -> [[f32; 3]; N] {
    if angles == [0.; 3] {
        return points;
    }
    for (a, b, degrees) in [(2, 1, angles[2]), (0, 2, angles[1]), (0, 1, angles[0])] {
        if degrees % 360. == 0. {
            continue;
        }
        let (s, c) = crate::global::math::ToRadian(f64::from(degrees)).sin_cos();
        for point in &mut points {
            let (x, y) = (f64::from(point[a]), f64::from(point[b]));
            point[a] = (x * c - y * s) as f32;
            point[b] = (x * s + y * c) as f32;
        }
    }
    points
}
/// 676060 用本次 PTL 运动块的两轴角度投影到画面，6765E0 只在枪弹首次更新时安装。
pub(crate) fn screen_rotation(angles:[f32;2])->f32 {
    screen_rotation_offset(angles,0.)
}
/// 64DC88 在 676060 的返回值尚未写回单精度前追加弧度。
pub(crate) fn screen_rotation_offset([yaw,pitch]:[f32;2],offset:f32)->f32 {
    let [x,y,z]=rotate([100.,0.,0.],[yaw,pitch,0.]);
    (crate::global::math::Atan2(f64::from(z)-f64::from(SCALE[1])*f64::from(y)*f64::from(0.01_f32), f64::from(x))+f64::from(offset)) as f32
}

/// 93C910 将变化区间拆成完整段和当前段。直线按平均速度，振荡按平均周期累计相位。
fn displacement(
    axis: &Axis,
    age: i32,
    term: i32,
    change: &str,
    amplitude: i32,
    period: i32,
) -> Result<f32> {
    let straight = match axis.kind.as_str() {
        "[straight line]" => true,
        "[sin]" | "[cos]" => false,
        other => anyhow::bail!("unknown particle movement {other}"),
    };
    let [a, b] = axis.first.map(|v| scaled(v, amplitude));
    let [p, q] = axis.second.map(|v| scaled(v, period));
    let (a, b, p, q) = (f64::from(a), f64::from(b), f64::from(p), f64::from(q));
    let (whole, part, reverse, hold) = match change {
        _ if term == 0 => (0, age, false, false),
        "[keep last value]" if age >= term => (1, age - term, false, true),
        "[ping pong]" => (age / term, age % term, (age / term) % 2 != 0, false),
        _ => (0, age, false, false),
    };
    let f = if term == 0 || hold {
        0.
    } else {
        f64::from(part) / f64::from(term)
    };
    let endpoints = |x: f64, y: f64| {
        let (start, end) = if hold {
            (y, y)
        } else if reverse {
            (y, x)
        } else {
            (x, y)
        };
        (start, start + (end - start) * f)
    };
    let (start, end) = endpoints(a, b);
    let full = f64::from(whole) * f64::from(term);
    let rest = f64::from(part);
    if straight {
        return Ok(
            (((a + b) * 0.5 * full + (start + end) * 0.5 * rest) * f64::from(0.001_f32)) as f32,
        );
    }
    let (begin, finish) = endpoints(p, q);
    let cycles = |time: f64, sum: f64| if sum == 0. { 0. } else { time / (sum * 0.5) };
    let phase = std::f64::consts::TAU * (cycles(full, p + q) + cycles(rest, begin + finish));
    let wave = if axis.kind == "[sin]" {
        crate::global::math::Sin(phase)
    } else {
        crate::global::math::Cos(phase)
    };
    Ok((f64::from(end as f32) * wave) as f32)
}

#[derive(Clone, Debug)]
pub struct ParticleMotion {
    pub spawn: Spawn,
    pub right: bool,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub alpha: f32,
    last_ms: i32,
    paused_ms: i32,
    landed: bool,
}
/// 区分粒子寿命到期与落地消失，后者才会进入对象的地面碰撞回调。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParticleStep {
    Moving,
    Expired,
    Landed,
}
impl ParticleMotion {
    /// 每个运动块以自身的发射时间和原点为基准。
    pub fn new(spawn: Spawn, right: bool) -> Self {
        Self {
            spawn,
            right,
            position: spawn.position,
            velocity: [0.; 3],
            alpha: 1.,
            last_ms: spawn.at,
            paused_ms: 0,
            landed: false,
        }
    }
    /// 将百分比透明度转换为场景控件使用的字节值。
    pub fn opacity(&self) -> u8 {
        (self.alpha.clamp(0., 1.) * 255.).round() as u8
    }

    /// 到达寿命或着地销毁条件后停止显示。
    pub fn advance(&mut self, d: &ParticleDocument, now: i32) -> Result<bool> {
        Ok(self.step(d, now)? == ParticleStep::Moving)
    }

    /// 521B20 → 93CD80 停止 +6C 时钟。保留发射时刻供独立的场景和攻击间隔计时器使用。
    pub(crate) fn advance_frozen(&mut self, duration: i32) {
        self.paused_ms = self.paused_ms.wrapping_add(duration);
        self.last_ms = self.last_ms.wrapping_add(duration);
    }

    /// 93D27D 写入 +9C 的有效运动时间，同时决定 PTL 寿命、位移和消失动作切换。
    pub(crate) fn elapsed_ms(&self, now: i32) -> i32 {
        now.wrapping_sub(self.spawn.at).wrapping_sub(self.paused_ms)
    }

    /// 93D260 按累计年龄重算三轴位置，地面判定在重力位移之后执行。
    pub(crate) fn step(&mut self, d: &ParticleDocument, now: i32) -> Result<ParticleStep> {
        self.step_from(d, now, self.spawn.position)
    }

    /// 93D402 从当前运动块原点叠加局部位移，保留最初发射点及同一份寿命时钟。
    pub(crate) fn step_from(
        &mut self,
        d: &ParticleDocument,
        now: i32,
        origin: [f32; 3],
    ) -> Result<ParticleStep> {
        let age = self.elapsed_ms(now);
        let step = now.wrapping_sub(self.last_ms);
        ensure!(step >= 0 && age >= 0, "particle clock moved backwards");
        self.last_ms = now;
        let v = self.spawn.variation;
        let life = match d.life {
            Some(n) if n != 0 => scaled(n, v.life).max(1),
            _ => 0,
        };
        // 93D2B0 清除存活位后继续采样各轴。ACT 末帧仍需读取本次运动后的坐标。
        let state = if life > 0 && age >= life {
            ParticleStep::Expired
        } else {
            ParticleStep::Moving
        };
        // 93D2D2：停止型在上一帧高度已经为零时不再写入坐标和透明度。
        if d.landing == "[stop]" && self.position[2] == 0. {
            if !self.landed {
                self.alpha = d.transparency.unwrap_or([100; 2])[0] as f32 / 100.;
                self.landed = true;
            }
            return Ok(state);
        }
        let term = scaled(d.changing_term, v.term);
        let (mut point, mut speed) = ([0.; 3], [0.; 3]);
        for (i, axis) in d.axes.iter().enumerate() {
            // 93C910 停止轴的两个值都为零。匀速直线的速度修正与位移乘数相同。
            match axis.kind.as_str() {
                "" | "[stop]" => continue,
                "[straight line]" if term == 0 => {
                    let rate = scaled(axis.first[0], v.amplitude[i]);
                    speed[i] = rate as f32;
                    point[i] = (f64::from(rate.wrapping_mul(age)) * f64::from(0.001_f32)) as f32;
                    continue;
                }
                _ => {}
            }
            point[i] = displacement(axis, age, term, &d.changing_type, v.amplitude[i], v.period)?;
            // 速度供方向及碰撞消费者使用，坐标本身不依赖更新间隔。
            if step > 0 {
                speed[i] = (point[i]
                    - displacement(
                        axis,
                        age - step,
                        term,
                        &d.changing_type,
                        v.amplitude[i],
                        v.period,
                    )?)
                    * 1000.
                    / step as f32;
            }
        }
        let [point, speed] = rotate_vectors([point, speed], self.spawn.rotation);
        self.velocity = speed;
        for i in 0..3 {
            let scale = if i == 0 && !self.right {
                -SCALE[i]
            } else {
                SCALE[i]
            };
            self.position[i] = origin[i]
                + truncate_i32(f64::from(point[i]) * f64::from(scale) * f64::from(0.01_f32)) as f32;
            self.velocity[i] *= scale as f32 / 100.;
        }
        let t = f64::from(age);
        self.position[2] +=
            truncate_i32(f64::from(d.gravity) * t * t * f64::from(-0.0000005_f32)) as f32;
        self.velocity[2] -= d.gravity as f32 * (age as f32 - step as f32 * 0.5) / 1000.;
        if self.position[2] < 0. {
            match d.landing.as_str() {
                "[vanish]" if state == ParticleStep::Expired => return Ok(state),
                "[vanish]" => return Ok(ParticleStep::Landed),
                "[slide]" | "[stop]" => {
                    self.position[2] = 0.;
                    self.velocity[2] = 0.;
                }
                _ => {}
            }
        }
        self.landed = self.position[2] == 0.;
        if self.landed && d.landing == "[slide]" && self.velocity[2] < 0. {
            self.velocity[2] = 0.;
        }
        if self.landed && d.landing == "[stop]" {
            self.velocity = [0.; 3];
        }
        let [start, end] = d.transparency.unwrap_or([100; 2]);
        self.alpha = if life > 0 {
            interpolate_range(start as f32, end as f32, age, life) as f32
        } else {
            start as f32
        } / 100.;
        Ok(state)
    }
}
