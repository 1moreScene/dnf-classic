//! 772B25 的角色缓存与 51F090 创建的独立图形各持自己的时钟，附层不参与碰撞。
use crate::global::effects::{SetShake, flashScreen};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetObjectTime};
use super::{READY, FIRST, SECOND, THIRD, FINAL, CharacterRuntime, MovementDirection, ObjectWorld, PUNCH, PlayerEffects};
use crate::{
    character::action_effects::FlashScreen,
    jobs::player::EffectAnimation,
    passive_object::{AttachedAnimation, EffectClip},
};
use anyhow::Result;
use dnf_pvf::{Archive, town::Layer};

macro_rules! path {
    ($name:literal) => {
        concat!(
            "character/priest/effect/animation/bigbangpunch/",
            $name,
            ".ani"
        )
    };
}

// 772B40…772E7B 按 +36D4 的原缓存顺序登记，Break3..5 第二组实例有独立位置和时钟。
const PUNCHES: usize = 0;
const EXP: usize = 5;
const START: usize = 11;
const BREAK: usize = 17;
const SUCCESS: usize = 25;
const LAYERS: [(&str, i32, i16, bool); 26] = [
    (path!("punch0"), 1, 0, false),
    (path!("punch1"), 1, 0, false),
    (path!("punch2"), 1, 0, false),
    (path!("punch3"), 1, 0, false),
    (path!("punch4"), 1, 0, false),
    (path!("exp1"), 2, 2, false),
    (path!("exp2"), 2, 0, true),
    (path!("exp3"), 2, 0, true),
    (path!("exp4"), 3, 2, false),
    (path!("exp5"), 3, 0, false),
    (path!("exp6"), 3, 0, false),
    (path!("start1"), -1, 1, false),
    (path!("start2"), -1, 1, false),
    (path!("start3"), -5, 0, true),
    (path!("start4"), -4, 3, true),
    (path!("start5"), -3, 0, true),
    (path!("start6"), -2, 1, false),
    (path!("break1"), 1, 0, true),
    (path!("break2"), 4, 1, true),
    (path!("break3"), 4, 0, false),
    (path!("break4"), 4, 0, false),
    (path!("break5"), 4, 0, false),
    (path!("break3"), 4, 0, false),
    (path!("break4"), 4, 0, false),
    (path!("break5"), 4, 0, false),
    (path!("success"), 10, 3, false),
];
const IMPACTS: [&str; 10] = [
    path!("impact1"),
    path!("impact2"),
    path!("impact3"),
    path!("impact4"),
    path!("impact5"),
    path!("impact6"),
    path!("impact7"),
    path!("impact8"),
    path!("impact9"),
    path!("impact10"),
];

pub(super) struct Visual {
    base: usize,
    impacts: Vec<EffectClip>,
    remain: EffectClip,
    finish: [EffectClip; 2],
    shade: bool,
    impact: bool,
    explosion: bool,
    flash_start: Option<i32>,
}

impl Visual {
    /// 772E20 的翻转写入当前实例和缓存帧，保留 0 类型 ANI 原始值。
    pub(super) fn load(a: &Archive, fx: &mut PlayerEffects, now: i32) -> Result<Self> {
        let base = fx.animations.len();
        let mut layers = Vec::with_capacity(LAYERS.len());
        for (i, (path, layer, flip, ground)) in LAYERS.into_iter().enumerate() {
            let mut animation = EffectClip::load(a, path)?.start(now)?;
            if flip != 0 {
                animation.set_flip_type(flip);
            }
            animation.detach_on_finish = i >= 4;
            layers.push(EffectAnimation {
                layer,
                path: path.into(),
                animation,
                attached: false,
                ground,
                scale: 1.,
                variation: None,
                offset: [0; 2],
                alpha: None,
            });
        }
        let this = Self {
            base,
            impacts: IMPACTS
                .into_iter()
                .map(|path| EffectClip::load(a, path))
                .collect::<Result<_>>()?,
            remain: EffectClip::load(a, path!("remain"))?,
            finish: [
                EffectClip::load(a, path!("exp1"))?,
                EffectClip::load(a, path!("exp4"))?,
            ],
            shade: false,
            impact: false,
            explosion: false,
            flash_start: None,
        };
        fx.animations.extend(layers);
        Ok(this)
    }

    /// +104 在当前角色时刻启动单个缓存层，横向偏移由角色绘制器统一镜像。
    fn attach(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        slot: usize,
        offset: [i32; 2],
    ) -> Result<()> {
        PlayerEffects::start(
            &mut fx.animations[self.base + slot..=self.base + slot],
            r,
            1.,
            0,
            offset,
        )
    }

    /// 772E83…773092 先挂拳影，准备动作另挂六层，末击的 Remain 独立停在起始位置。
    pub(super) fn enter(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        phase: usize,
    ) -> Result<()> {
        self.shade = false;
        self.impact = false;
        self.explosion = false;
        self.flash_start = None;
        self.attach(r, fx, PUNCHES + phase, [0; 2])?;
        if phase == READY {
            for i in START..BREAK {
                self.attach(r, fx, i, [0; 2])?;
            }
        } else if phase == FINAL {
            w.effects.push(self.remain.CreateDrawOnlyObject(
                r.resources.now_ms,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
            )?);
        }
        Ok(())
    }

    /// 76C399 离开状态 50 时才拆除成功提示，其他角色层只跟随本段。
    pub(super) fn leave(&mut self, fx: &mut PlayerEffects, end: bool) {
        for layer in &mut fx.animations[self.base..self.base + SUCCESS + usize::from(end)] {
            layer.attached = false;
        }
        self.flash_start = None;
        fx.body_pass = None;
    }

    /// 76A571…76A5B1 控制端在成功按下的当帧挂接，不把提示再当作一条攻击。
    pub(super) fn success(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        phase: usize,
    ) -> Result<()> {
        self.attach(
            r,
            fx,
            SUCCESS,
            [[-26, -74], [-29, -62], [-32, -62], [14, -74]][phase],
        )
    }

    /// 600F60 原第二参数为零，闪光以整屏为单位，不在镜头外另行裁去。
    fn flash(
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        black: bool,
        alpha: u8,
        spans: [i32; 3],
    ) {
        let (layer, rgba, effect) = if black {
            (Layer::Bottom, [0, 0, 0, alpha], 0)
        } else {
            (Layer::Cover, [255, 255, 255, alpha], 2)
        };
        flashScreen(
            fx,
            false,
            FlashScreen {
                origin: r.position(),
                start: r.resources.now_ms,
                spans,
                rgba,
                effect,
                layer,
            },
        );
    }

    /// 765122、765332、765572、765BC5 以第 1 层挂接到独立图形，主体时钟决定整组寿命。
    fn group(
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        position: [i32; 3],
        main: &EffectClip,
        layers: &[EffectClip],
        flip: i16,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let mut effect = main.CreateDrawOnlyObject(
            now,
            position,
            GetDirection(&r.resources) == MovementDirection::Right,
        )?;
        if flip != 0 {
            effect.animation.set_flip_type(flip);
        }
        for clip in layers {
            let mut clock = clip.start(now)?;
            if flip != 0 {
                clock.set_flip_type(flip);
            }
            effect.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: clip.path.into(),
                clock,
                layer: 1,
            });
        }
        w.effects.push(effect);
        Ok(())
    }

    /// 764F61 的落点由朝向与当前三轴位置求得，第四拳的爆炸和镜头各自读取不同的 X 偏移。
    fn position(r: &CharacterRuntime, x: i32, z: i32) -> [i32; 3] {
        let [px, py, pz] = r.position();
        [
            px + if GetDirection(&r.resources) == MovementDirection::Right {
                x
            } else {
                -x
            },
            py,
            pz + z,
        ]
    }

    /// 764F3C 本机玩家才有震屏、镜头和 Impact。全部成功时附加第二组独立图形。
    fn impact(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        phase: usize,
        enhanced: [bool; 4],
    ) -> Result<()> {
        if let Some(shake) = r.skills.skills[&PUNCH].shake_screen(-1) {
            SetShake(w, r.position(), shake);
        }
        if phase == READY || !enhanced[phase - 1] {
            Self::flash(r, fx, false, 120, [0, 0, 160]);
            return Ok(());
        }
        let [x, z] = [[123, 64], [117, 67], [76, 0], [150, 73]][phase - 1];
        let position = Self::position(r, x, z);
        let clips = &self.impacts;
        if phase == FINAL && enhanced.iter().all(|&s| s) {
            Self::flash(r, fx, true, 255, [0, 560, 160]);
            Self::group(r, w, position, &clips[6], &clips[7..10], 0)?;
            Self::group(r, w, position, &clips[5], &clips[2..4], 3)?;
            fx.zoom(r.resources.now_ms, 1.4, 80, 720, position, [true; 3]);
        } else {
            Self::flash(r, fx, false, 150, [0, 0, 240]);
            Self::group(r, w, position, &clips[4], &clips[0..2], 3)?;
            fx.zoom(r.resources.now_ms, 1.2, 50, 200, position, [true; 3]);
            self.flash_start = Some(GetObjectTime(r));
        }
        Ok(())
    }

    /// 76579A 前两拳共用翻转的 Exp1、Exp4，第三拳的六份碎片仅修改实例横向偏移。
    fn explosion(
        &self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        phase: usize,
    ) -> Result<()> {
        match phase {
            FIRST | SECOND => {
                let offset = if phase == FIRST { [123, -64] } else { [117, -67] };
                for layer in [EXP, EXP + 3] {
                    self.attach(r, fx, layer, offset)?;
                }
            }
            THIRD => {
                for layer in [EXP + 1, EXP + 2, EXP + 4, EXP + 5, BREAK, BREAK + 1] {
                    self.attach(r, fx, layer, [76, 0])?;
                }
                for layer in BREAK + 2..SUCCESS {
                    let dx = (r.damage.random_value() % 400) as i32 - 150;
                    self.attach(r, fx, layer, [76 + dx, 0])?;
                }
            }
            FINAL => Self::group(
                r,
                w,
                Self::position(r, 115, 73),
                &self.finish[0],
                &self.finish[1..],
                2,
            )?,
            _ => {}
        }
        Ok(())
    }

    /// 764EEC、7656C5 分开锁存屏幕与动作事件，掉帧后仍各执行一次。75A7F9 的黑色重绘最后 150ms 淡出。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        phase: usize,
        enhanced: [bool; 4],
        frame: i32,
        local: bool,
    ) -> Result<()> {
        if local && !self.impact && frame >= [6, 1, 0, 1, 0][phase] {
            self.impact = true;
            self.impact(r, fx, w, phase, enhanced)?;
        }
        if local && phase == READY && !self.shade && frame >= 5 {
            self.shade = true;
            Self::flash(r, fx, true, 120, [0, 80, 0]);
        }
        if phase != READY && !self.explosion && frame >= [1, 0, 1, 2][phase - 1] {
            self.explosion = true;
            self.explosion(r, fx, w, phase)?;
        }
        if let Some(start) = self.flash_start {
            let elapsed = GetObjectTime(r).wrapping_sub(start);
            if elapsed >= 300 {
                self.flash_start = None;
                fx.body_pass = None;
            } else {
                let alpha = GetUniformVelocity(255., 0., elapsed - 150, 150) as u8;
                fx.body_pass = Some((self.base + phase, [0, 0, 0, alpha]));
            }
        }
        for layer in &mut fx.animations[self.base..=self.base + SUCCESS] {
            layer.inherit_speed(r)?;
        }
        Ok(())
    }
}
