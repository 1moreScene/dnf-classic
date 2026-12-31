//! 653970 创建的烟气是独立图形。释放时以注册号定位本实例的动画。
use crate::global::animation::{
    AnimationProc, GetAniFrameNumber, GetAnimationFrameIndex, SetAnimationCurrentTimeByFrame,
};
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::particle_scene::ParticleRandom;
const SMALL: [[i32; 2]; 6] = [
    [15, -4],
    [108, -47],
    [142, 7],
    [-91, 31],
    [-173, -5],
    [-78, -38],
];
const BIG: [[i32; 2]; 12] = [
    [40, -26],
    [85, -12],
    [180, -19],
    [113, 7],
    [51, 49],
    [-56, 48],
    [-152, 25],
    [-139, -23],
    [-187, -21],
    [-66, -50],
    [-85, -25],
    [-10, -10],
];
const SIZE: [f32; 12] = [1., 0.6, 1., 0.6, 0.8, 1., 0.6, 0.6, 1., 0.8, 1., 1.];

struct Cloud {
    position: [i32; 3],
    right: bool,
    scale: f32,
    speed: f32,
    start: i32,
    id: Option<u64>,
    big: bool,
    air: usize,
    colors: Option<[[u8; 3]; 3]>,
    effects: [Option<i16>; 3],
    release: Option<i32>,
    air_release: Option<i32>,
    next: i32,
}
impl Cloud {
    /// 652A06 只接受早于已有时刻的底层消退请求，时钟相同或晚于旧值时保持不变。
    fn schedule_bottom(&mut self, next: i32) {
        if self.release.is_none_or(|old| next < old) {
            self.release = Some(next);
        }
    }

    /// 6541E9 小烟按截断结果注销。6549C7、6549E5 的双层时间门在正常延迟下不触发，
    /// 大烟以两层衰减值均为零作为立即释放不可见图形的优化条件。
    fn ended(&self, now: i32) -> bool {
        Self::fade_value(self.release, now) == Some(0)
            && (!self.big || Self::fade_value(self.air_release, now) == Some(0))
    }

    /// 654185 和 6547B6 用线性插值把原始 255 降到 0，空中烟再乘当前帧本身的透明度。
    fn fade_value(start: Option<i32>, now: i32) -> Option<u8> {
        let age = now.wrapping_sub(start?);
        (age >= 0).then(|| GetUniformVelocity(255., 0., age, 1000) as u8)
    }
}
pub(super) struct Smoke {
    clips: [EffectClip; 4],
    clouds: Vec<Cloud>,
    flash: Option<(i32, [i32; 3])>,
    end_flash: bool,
    pub(super) random: ParticleRandom,
}
impl Smoke {
    /// 653FE0 和 654240 两个构造器选择主动画及独立空中附层。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self {
            clips: [
                EffectClip::load(
                    pvf,
                    "passiveobject/character/fighter/animation/poisonmist/smallsmoke.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "passiveobject/character/fighter/animation/poisonmist/bigsmokebottom.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "passiveobject/character/fighter/animation/poisonmist/bigsmokeair1.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "passiveobject/character/fighter/animation/poisonmist/bigsmokeair2.ani",
                )?,
            ],
            clouds: vec![],
            flash: None,
            end_flash: false,
            random: Default::default(),
        })
    }

    /// DBCF44、DBCF78 由范围倍率和面向展开，最低画质省略第一组小烟。
    pub(super) fn begin(
        &mut self,
        r: &mut CharacterRuntime,
        field: &Field,
        right: bool,
        quality: usize,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let [x, y, z] = field.position;
        let ratio = field.radius as f32 * (1. / 230.);
        for (big, points) in [(false, SMALL.as_slice()), (true, BIG.as_slice())] {
            if !big && quality == 0 {
                continue;
            }
            for (i, &[dx, dy]) in points.iter().enumerate() {
                let dx = truncate_i32(f64::from(dx) * f64::from(ratio));
                let position = [
                    x + if right { dx } else { -dx },
                    y + truncate_i32(f64::from(dy) * f64::from(ratio)),
                    z,
                ];
                let start = now.wrapping_add((self.random.next_value() % 1500) as i32);
                // 6543AA、654413、6544A3 的 AD8080 分别改写三份 ANI。每份先抽蓝色再抽红色。
                let colors = big.then(|| {
                    std::array::from_fn(|_| {
                        let mut channel = || {
                            GetUniformVelocity(
                                150.,
                                255.,
                                (self.random.next_value() % 100) as i32,
                                99) as u8
                        };
                        let blue = channel();
                        [channel(), 255, blue]
                    })
                });
                let speed = interpolate_range(
                    if big { 60. } else { 70. },
                    100.,
                    (self.random.next_value() % 100) as i32,
                    99,
                );
                // 6545E6、654624、654664 各自按一次随机数选择是否清除 GRAPHIC EFFECT。
                let effects = std::array::from_fn(|_| {
                    (big && self.random.next_value() % 2 == 0).then_some(0)
                });
                self.clouds.push(Cloud {
                    position,
                    right: self.random.next_value() % 2 != 0,
                    colors,
                    effects,
                    scale: if big { SIZE[i] } else { 1. },
                    speed: speed as f32,
                    start,
                    id: None,
                    big,
                    air: self.random.next_value() as usize % 2,
                    release: None,
                    air_release: None,
                    next: start.wrapping_add(
                        10 * GetUniformVelocity(
                            70.,
                            130.,
                            (self.random.next_value() % 100) as i32,
                            99),
                    ),
                });
            }
        }
        self.flash = Some((now, field.position));
        self.end_flash = false;
        Ok(())
    }

    /// 652930 立即清小烟登记。6529B0(0) 保留大烟登记，之后若提前引爆还可缩短等待。
    pub(super) fn fade_bottom(&mut self, now: i32) {
        for c in &mut self.clouds {
            if c.release.is_none() || (c.big && c.air_release.is_none()) {
                c.schedule_bottom(now.wrapping_add((self.random.next_value() % 500) as i32));
            }
        }
    }

    /// 6529B0(1) 设定空中层后清大烟登记。652A50 将屏幕层定位至第 2 帧。
    pub(super) fn fade_air(&mut self, now: i32) {
        self.end_flash = true;
        for c in &mut self.clouds {
            if c.big && c.air_release.is_none() {
                c.air_release = Some(now.wrapping_add((self.random.next_value() % 500) as i32));
            }
        }
    }

    /// 653284 和 6537EF 的引爆、注销按底层再空中层的顺序同时安排退场。
    pub(super) fn fade_all(&mut self, now: i32) {
        self.fade_bottom(now);
        self.fade_air(now);
    }

    /// 654123、6548A5 各自使用独立计时器。空中两层交替发射，已发出的动画保留至自然结束。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if let Some((start, origin)) = self.flash {
            if self.end_flash {
                if let Some(f) = fx.flashes.iter_mut().find(|f| {
                    f.start == start && f.origin == origin && f.spans == [1000, 60000, 1000]
                }) {
                    f.spans[1] = (now.wrapping_sub(start) - 1000).max(0);
                    f.spans[0] = now.wrapping_sub(start).min(1000);
                }
                self.flash = None;
            } else if !fx
                .flashes
                .iter()
                .any(|f| f.start == start && f.origin == origin && f.spans == [1000, 60000, 1000])
            {
                crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen::from_act(
                    origin,
                    start,
                    [1000, 60000, 1000, 40, 255, 0, 255],
                ));
            }
        }
        for c in &mut self.clouds {
            if now.wrapping_sub(c.start) < 0 {
                continue;
            }
            if c.ended(now) {
                w.effects.retain(|a| Some(a.registration) != c.id);
                continue;
            }
            if c.id.is_none() {
                let mut e = self.clips[usize::from(c.big)].CreateDrawOnlyObject(now, c.position, c.right)?;
                e.scale = c.scale;
                e.animation.setSpeedRate(c.speed, now)?;
                e.animation.rgb_override = c.colors.map(|rgb| rgb[0]);
                e.animation.graphic_effect = c.effects[0];
                // 6540E0、6547EB 在主体结束时定位回指定帧，场景不能先按普通 ANI 注销。
                e.animation.phase_end = GetAniFrameNumber(&e.animation).checked_sub(1);
                c.id = Some(e.registration);
                w.effects.push(e);
            }
            let Some(e) = w.effects.iter_mut().find(|e| Some(e.registration) == c.id) else {
                continue;
            };
            let a = &mut e.animation;
            AnimationProc(a, now)?;
            if GetAnimationFrameIndex(a) == a.phase_end
                && a.frame_elapsed_ms() >= a.frame_end_ms - a.frame_start_ms
            {
                SetAnimationCurrentTimeByFrame(a, if c.big { 1 } else { 4 }, now)?;
                AnimationProc(a, now)?;
            }
            a.alpha_override = Cloud::fade_value(c.release, now).or_else(|| {
                let age = now.wrapping_sub(c.start);
                (c.big && age <= 500).then(|| GetUniformVelocity(0., 255., age, 500) as u8)
            });
            if c.big && now.wrapping_sub(c.next) >= 0 {
                // 65490C 先撤下相同编号，再以 +104 的层 1 和纵向随机偏移挂载。
                c.air ^= 1;
                let clip = &self.clips[2 + c.air];
                e.attached.retain(|layer| layer.path != clip.path);
                let mut clock = clip.start(now)?;
                clock.rgb_override = c.colors.map(|rgb| rgb[1 + c.air]);
                clock.graphic_effect = c.effects[1 + c.air];
                e.attached.push(crate::passive_object::AttachedAnimation {
                    layer: 1,
                    clock,
                    offset: [0, -((self.random.next_value() % 60) as i32)],
                    // 65453F、654564、65458B 以相同倍率设置三份 ANI。绘制器已乘主体倍率。
                    scale: 1.,
                    path: clip.path.into(),
                    ground: false,
                });
                c.next = now.wrapping_add(
                    20 * GetUniformVelocity(70., 130., (self.random.next_value() % 100) as i32, 99),
                );
            }
            for layer in &mut e.attached {
                layer.clock.alpha_rate = Cloud::fade_value(c.air_release, now);
            }
        }
        self.clouds.retain(|c| !c.ended(now));
        Ok(())
    }

    /// 房间销毁时一起释放尚未激活的节点。
    pub(super) fn clear(&mut self) {
        self.clouds.clear();
        self.flash = None;
    }
}

/// 652930、6529B0 与 6541E9 检查先启动底层、随后引爆并重复注销时的登记寿命。
#[test]
fn fighter_brawler_venom_smoke_release() -> Result<()> {
    let pvf = super::super::tests::archive()?;
    let mut p = super::super::tests::actor(&pvf, false)?;
    let mut smoke = Smoke::load(&pvf)?;
    smoke.random.clock = || 0;
    let field = Field {
        source: [0x111, 7],
        position: p.runtime.position(),
        radius: crate::global::skill::GetIntData(&p.runtime.skills.skills[&MIST], 0, None) / 2,
        height: crate::global::skill::GetIntData(&p.runtime.skills.skills[&MIST], 1, None),
        poison: Default::default(),
        targets: Default::default(),
    };
    smoke.begin(&mut p.runtime, &field, true, 2)?;
    p.runtime.resources.now_ms = 5000;
    smoke.advance(&mut p.runtime, &mut p.objects, &mut p.effects)?;
    assert_eq!(p.objects.effects.len(), SMALL.len() + BIG.len());
    smoke.fade_bottom(5000);
    let small = smoke.clouds[0].release.unwrap();
    let big = &mut smoke.clouds[SMALL.len()];
    assert!(big.air_release.is_none());
    big.release = Some(5499);
    big.schedule_bottom(5025);
    big.schedule_bottom(5048);
    assert_eq!(big.release, Some(5025));
    smoke.fade_all(5100);
    let seed = smoke.random.state.borrow().seed;
    smoke.fade_all(5200);
    assert_eq!(smoke.random.state.borrow().seed, seed);
    assert_eq!(smoke.clouds[0].release, Some(small));
    let big = &smoke.clouds[SMALL.len()];
    assert_eq!(big.release, Some(5025));
    let air = big.air_release.unwrap();
    assert_eq!(Cloud::fade_value(Some(air), air + 996), Some(1));
    assert!(!big.ended(air + 996));
    assert!(big.ended(air + 997));
    let id = smoke.clouds[0].id.unwrap();
    for (now, registered) in [(small + 996, true), (small + 997, false), (6600, false)] {
        p.runtime.resources.now_ms = now;
        smoke.advance(&mut p.runtime, &mut p.objects, &mut p.effects)?;
        assert_eq!(
            p.objects.effects.iter().any(|e| e.registration == id),
            registered
        );
    }
    assert!(smoke.clouds.is_empty() && p.objects.effects.is_empty());
    Ok(())
}
