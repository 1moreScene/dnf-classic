//! 7111A2 → 72A510 的角色附加对象。5D1E80 只写入六条武器轨迹，没有攻击框和对象编号。
use crate::global::animation::{
    GetCurrentAnimation, GetFrameStartTime, ProcAnimation, Rewind, SetfRotateAngle,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::GetDirection;
use super::*;
use crate::animation::CNRDAnimation;

const GUN: &str = "character/gunner/effect/animation/desperado/gun.ani";

/// 5D2F90 的 0x24 字节记录。三轴中仅 Z 使用加减速曲线，未开启插值的点用作隐藏界线。
#[derive(Clone, Copy, Default)]
struct Key {
    time: i32,
    alpha: i32,
    position: [i32; 3],
    curve: Option<bool>,
    tween: bool,
    red: bool,
}
impl Key {
    /// 5D1C30 删除已到期节点，若两个节点同毫秒则在此时切到最后一个。
    fn sample(path: &[Self], now: i32) -> Option<Self> {
        let n = path.partition_point(|k| k.time <= now);
        let mut k = *path.get(n.checked_sub(1)?)?;
        if let Some(next) = path.get(n).filter(|_| k.tween) {
            let (elapsed, total) = (now - k.time, next.time - k.time);
            k.alpha = GetUniformVelocity(k.alpha as f32, next.alpha as f32, elapsed, total);
            for (i, out) in k.position.iter_mut().enumerate() {
                let (a, b) = (*out as f32, next.position[i] as f32);
                *out = truncate_i32(
                    if i == 2
                        && let Some(slow) = k.curve
                    {
                        interpolate_curve(a, b, elapsed, total, slow)
                    } else {
                        interpolate_range(a, b, elapsed, total)
                    },
                );
            }
        }
        (k.alpha != 0).then_some(k)
    }

    /// 5D1F…5D28 所有可见节点均从完全不透明开始，只有标记的两条轨迹附加红色。
    fn point(time: i32, position: [i32; 3], curve: Option<bool>) -> Self {
        Self {
            time,
            position,
            alpha: 255,
            curve,
            tween: true,
            red: false,
        }
    }
    /// 同一毫秒的末节点将透明度清零，之后即使 ANI 停在最后一帧也不再绘制。
    fn end(time: i32) -> Self {
        Self {
            time,
            ..Default::default()
        }
    }
}

#[derive(Default)]
struct Track {
    period: i32,
    points: Vec<Key>,
}

pub(super) struct Guns {
    tracks: [Track; 6],
    animation: CNRDAnimation,
}

impl Guns {
    /// 5D1B90 和 5D1B40 共用一份原 ANI，独立于身体时钟且只替换它的首帧图像。
    pub(super) fn load(a: &Archive, now: i32) -> Result<Self> {
        Ok(Self {
            tracks: Default::default(),
            animation: EffectClip::load(a, GUN)?.start(now)?,
        })
    }

    /// 5D1E80 在每一段 33 的入口重新抽取自转周期。AD6F00 从这一段已安装攻速的主体累计帧时长。
    pub(super) fn start(&mut self, part: usize, r: &mut CharacterRuntime) -> Result<()> {
        let (_, body) =
            GetCurrentAnimation(&r.resources.motions).context("missing Desperado motion")?;
        Rewind(&mut self.animation, r.resources.now_ms)?;
        ProcAnimation(&mut self.animation, r.resources.now_ms)?;
        self.build(
            part,
            |f| GetFrameStartTime(body, f),
            || r.damage.random_value(),
        );
        Ok(())
    }

    /// D484E4…D48513 的坐标为附加对象自带的相对位置。射击弹体与 SKL 均不参与这些图形点。
    fn build(&mut self, part: usize, frame: impl Fn(i32) -> i32, mut random: impl FnMut() -> u32) {
        for t in &mut self.tracks {
            t.points.clear();
            t.period = GetUniformVelocity(150., 250., (random() % 99) as i32, 100);
        }
        let high = [500, 480, 470, 490];
        if part == 0 {
            let (a, b) = (frame(1), frame(6));
            for (i, t) in self.tracks.iter_mut().enumerate() {
                let (x, y) = ([47, 55, 30, 88, 102, 33][i], [-2, 2, 0, -1, 3, 2][i]);
                t.points.extend([
                    Key::end(0),
                    Key::point(a, [30, 0, 75], Some(true)),
                    Key::point(
                        a + (b - a) / 3,
                        [30 + (x - 30) / 3, y / 3, 100 + (random() % 30) as i32],
                        Some(false),
                    ),
                    Key::point(b, [x, y, 0], Some(true)),
                ]);
                if i < 2 {
                    t.points.extend([
                        Key::point(frame(8), [x, 0, [117, 105][i]], None),
                        Key::end(frame(8)),
                    ]);
                } else {
                    t.points.extend([
                        Key {
                            position: [x, y, high[i - 2]],
                            ..Key::end(frame(10))
                        },
                        Key::end(frame(10)),
                    ]);
                }
            }
        } else if matches!(part, 1 | 2) {
            let a = frame(1);
            for (i, t) in self.tracks[..2].iter_mut().enumerate() {
                let x = [44, 49][i];
                t.points.extend([
                    Key::end(0),
                    Key {
                        red: true,
                        ..Key::point(a, [x, 0, 106 + i as i32], Some(false))
                    },
                    Key {
                        red: true,
                        ..Key::point(a + 300, [x, [3, -2][i], 0], None)
                    },
                    Key::end(a + 300),
                ]);
                t.period = GetUniformVelocity(500., 700., (random() % 99) as i32, 100);
            }
            let b = frame(3);
            if part == 1 {
                for (i, t) in self.tracks[2..].iter_mut().enumerate() {
                    let x = [64, -74, 70, -40][i];
                    t.points.extend([
                        Key::point(0, [x, 0, high[i]], Some(false)),
                        Key::point(b, [x, 0, [98, 104, 100, 102][i]], Some(true)),
                    ]);
                    if i < 2 {
                        t.points.push(Key::end(b));
                    } else {
                        t.points.extend([
                            Key {
                                position: [x, 0, high[i]],
                                ..Key::end(frame(8))
                            },
                            Key::end(frame(8)),
                        ]);
                    }
                }
            } else {
                let c = frame(13);
                for (i, t) in self.tracks[2..4].iter_mut().enumerate() {
                    let x = [87, -45][i];
                    t.points.extend([
                        Key::point(0, [x, 0, high[i]], Some(false)),
                        Key::point(b, [x, 0, [53, 86][i]], Some(true)),
                        Key::point(
                            seven_tenths(b, c),
                            [x, 0, 297 + (random() % 15) as i32],
                            Some(true),
                        ),
                        Key::point(c, [0, 0, 267], None),
                        Key::end(c),
                    ]);
                }
            }
        }
    }
    /// 710DD0 的通行检查在地图就绪时完成，第三段的落点和中间点同用 +38C8。
    pub(super) fn destination(&mut self, distance: i32) {
        for track in &mut self.tracks[2..4] {
            let p = &mut track.points;
            p[2].position[0] = seven_tenths(p[1].position[0], distance);
            p[3].position[0] = distance;
        }
    }
}

/// 5D27A6 与 5D27CE 先以 x87 扩展精度乘单精度 D20510，最后由 C5C294 向零截断。
fn seven_tenths(a: i32, b: i32) -> i32 {
    truncate_i32(f64::from(a) + f64::from(b - a) * f64::from(0.7f32))
}

impl PlayerCharacter {
    /// 5D19D0 → 5D1B0D 从进入动作时的三轴原点投影，仅 X 随面向改变，旋转和贴图不镜像。
    pub fn desperado_guns(
        &self,
        behind: bool,
    ) -> impl Iterator<Item = (usize, [i32; 3], &'static str, CNRDAnimation, bool)> + '_ {
        let now = ChargeTime::elapsed(&self.runtime.resources);
        let sign = if GetDirection(&self.runtime.resources) == MovementDirection::Right {
            1
        } else {
            -1
        };
        self.gunner_actions.desperado
            .iter()
            .filter(|s| matches!(s.stage, Stage::Ready(_)))
            .flat_map(move |s| {
                s.guns.tracks.iter().enumerate().filter_map(move |(i, t)| {
                    let key = Key::sample(&t.points, now)?;
                    let [x, y, z] = key.position;
                    if (y < 0) != behind {
                        return None;
                    }
                    let [a, b, c] = s.origin;
                    let mut clock = s.guns.animation.clone();
                    SetfRotateAngle(
                        &mut clock,
                        interpolate_range(0., 6.28, now % t.period, t.period) as f32,
                    );
                    clock.alpha_override = Some(key.alpha as u8);
                    Some((i, [a + sign * x, b + y, c + z], GUN, clock, key.red))
                })
            })
    }
}

/// 对照 tests/test_gunner_ranger_awakening.py 原指令内存样本，包含 Z 曲线在 375 前的截断。
#[test]
fn gunner_ranger_awakening_gun_tracks() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut guns = Guns::load(&a, 0)?;
    let sample = |guns: &Guns, i: usize, t| {
        Key::sample(&guns.tracks[i].points, t).map(|k| (k.alpha, k.position, k.red))
    };
    guns.build(0, |i| 100 * i, || 13);
    assert_eq!(guns.tracks[0].period, 163);
    assert_eq!(sample(&guns, 0, 99), None);
    assert_eq!(sample(&guns, 0, 266), Some((255, [35, 0, 113], false)));
    assert_eq!(sample(&guns, 0, 600), Some((255, [47, -2, 0], false)));
    assert_eq!(sample(&guns, 0, 800), None);
    assert_eq!(sample(&guns, 2, 800), Some((127, [30, 0, 374], false)));
    guns.build(1, |i| 100 * i, || 13);
    assert_eq!(guns.tracks[0].period, 526);
    assert_eq!(sample(&guns, 3, 0), Some((255, [-74, 0, 480], false)));
    assert_eq!(sample(&guns, 0, 100), Some((255, [44, 0, 106], true)));
    assert_eq!(sample(&guns, 3, 300), None);
    guns.build(2, |i| 100 * i, || 13);
    guns.destination(77);
    assert_eq!(sample(&guns, 2, 999), Some((255, [80, 0, 310], false)));
    assert_eq!(sample(&guns, 3, 999), Some((255, [40, 0, 310], false)));
    assert_eq!(sample(&guns, 2, 1300), None);
    Ok(())
}
