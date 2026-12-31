//! 6E58AC、6DB530、6FCBB0。缓存层、周期附层和屏幕动画分别持有原 ANI 时钟。
use crate::global::animation::{GetFrameStartTime, IsEnd, ProcAnimation, SetfRotateAngle};
use crate::global::object::GetObjectTime;
use super::*;
use crate::{
    character::{
        action_effects::{FlashScreen, ScreenAnimation},
        runtime_resources::ActionOutput,
    },
    passive_object::EffectClip,
};
use dnf_pvf::town::Layer;

const PERIODS: [i32; 4] = [300, 80, 400, 400];

macro_rules! path {
    ($name:literal) => {
        concat!(
            "character/fighter/effect/animation/strongestlowkick/",
            $name,
            ".ani"
        )
    };
}

pub(super) struct Layers {
    base: usize,
    quality: usize,
    charge: Vec<EffectClip>,
    backs: Vec<EffectClip>,
    pub(super) timers: [IntervalTimer; 4],
    slots: [std::collections::VecDeque<usize>; 4],
}

impl Layers {
    /// 6F59BE 的翻转属于各缓存实例。6E58AC 的负层在主体之前，地面两层走地面队列。
    pub(super) fn load(
        pvf: &Archive,
        fx: &mut Vec<EffectAnimation>,
        now: i32,
        first: usize,
    ) -> Result<Self> {
        let base = super::super::strikes::layers(
            pvf,
            fx,
            &[
                path!("stamp1"),
                path!("stamp2"),
                path!("stamp3"),
                path!("ready1"),
                path!("ready2"),
                path!("ready3"),
                path!("ready4"),
                path!("kick"),
            ],
            now,
            first,
        )?;
        let layers = &mut fx[first + base..];
        for (e, n) in layers.iter_mut().zip([-2, -1, 1, 1, -2, 2, -1, 1]) {
            e.layer = n;
        }
        layers[0].ground = true;
        layers[1].ground = true;
        layers[0].animation.set_flip_type(3);
        layers[2].animation.set_flip_type(1);
        // 6E599A、6E59C4 的 +104 第七参为 0，由 6EDB6A 显式撤下。
        layers[5].animation.detach_on_finish = false;
        layers[6].animation.detach_on_finish = false;
        let clips = |paths: &[&'static str]| {
            paths
                .iter()
                .map(|&path| EffectClip::load(pvf, path))
                .collect::<Result<Vec<_>>>()
        };
        Ok(Self {
            base,
            quality: 0,
            charge: clips(&[
                path!("charge1"),
                path!("charge2-1"),
                path!("charge2-2"),
                path!("charge2-3"),
                path!("charge3"),
                path!("charge4"),
            ])?,
            backs: clips(&[path!("back1"), path!("back2"), path!("back3")])?,
            timers: PERIODS.map(|n| IntervalTimer::new(n, -1, true, true)),
            slots: Default::default(),
        })
    }

    /// 6F5C24 画质大于一时增加第一层，终结阶段的踢击附层不限画质。
    pub(super) fn enter(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        stage: i32,
        quality: usize,
    ) -> Result<()> {
        self.quality = quality;
        let b = self.base;
        match stage {
            1 => fx.attach_melee_range(r, 1., [0; 2], b + 3 + usize::from(quality <= 1)..b + 5),
            2 => fx.attach_melee_range(r, 1., [0; 2], b + 7..b + 8),
            _ => Ok(()),
        }
    }

    /// 6E58AC 到 6E5956 为同一踩地事件，两个地面层与上层共用前移位置。
    pub(super) fn stamp(&self, r: &CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        for i in self.base..self.base + 2 + usize::from(self.quality > 0) {
            fx.attach_persistent_melee(r, i)?;
            fx.melee_layer_mut(i)
                .context("missing stamp attachment")?
                .offset = [20, 0];
        }
        crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen {
            origin: r.position(),
            start: r.resources.now_ms,
            spans: [0, 150, 100],
            rgba: [0, 100, 255, 255],
            effect: 2,
            layer: Layer::Cover,
        });
        Ok(())
    }

    /// 6E59DE 初始周期来自 DCEE34，B2FA60 首检立即发出各一份。
    pub(super) fn ready(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        fx.attach_melee_range(
            r,
            1.,
            [0; 2],
            self.base + 5..self.base + 6 + usize::from(self.quality > 1),
        )?;
        self.speed(100);
        for timer in &mut self.timers {
            timer.reset();
        }
        r.resources
            .outputs
            .push(ActionOutput::StatusLoop("R_STRONG_LOWKICK_LOOP".into(), 26));
        Ok(())
    }

    /// 6E22A0 用有符号整除重设间隔，不重置当前次数。
    pub(super) fn speed(&mut self, speed: i32) {
        for (timer, period) in self.timers.iter_mut().zip(PERIODS) {
            timer.setParameter(period * 100 / speed, -1, true, true);
        }
    }

    /// 6E58AC、6F5C24、6E599A、6DB85B、6DB8DE 及 6F5CFB 的末参均为 1。
    pub(super) fn sync_speed(&self, r: &CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        for n in self.base..self.base + 8 {
            fx.melee_layer_mut(n)
                .context("missing StrongestLowKick attachment")?
                .inherit_speed(r)?;
        }
        for &n in self.slots.iter().flatten() {
            fx.animations[n].inherit_speed(r)?;
        }
        Ok(())
    }

    /// 6DB530 先恢复准备层第 1 帧，再从各自队首复用已结束的实例。第二类只在新建时抽选图形。
    pub(super) fn emit(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        radius: i32,
        x: i32,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let ready = fx
            .melee_layer_mut(self.base + 5)
            .context("missing ready attachment")?;
        if IsEnd(&ready.animation) {
            let t = GetFrameStartTime(&ready.animation, 1);
            ready.animation.seek_elapsed(t, now)?;
            ProcAnimation(&mut ready.animation, now)?;
            ready.attached = true;
        }
        let scale = radius as f32 * 0.0045454544_f32;
        for (i, timer) in self.timers.iter_mut().enumerate() {
            if !timer.isOnEvent(GetObjectTime(r)) {
                continue;
            }
            let pool = &mut self.slots[i];
            let reuse = pool.front().is_some_and(|&j| !fx.animations[j].attached);
            let slot = if reuse {
                pool.pop_front().unwrap()
            } else {
                let index = match i {
                    0 => 0,
                    1 => 1 + (r.damage.random_value() % 3) as usize,
                    _ => i + 2,
                };
                let clip = &self.charge[index];
                let n = fx.animations.len();
                fx.animations.push(EffectAnimation {
                    variation: None,
                    ground: false,
                    alpha: None,
                    layer: 1,
                    path: clip.path.into(),
                    animation: clip.start(now)?,
                    attached: false,
                    offset: [0; 2],
                    scale: 1.,
                });
                n
            };
            pool.push_back(slot);
            let e = &mut fx.animations[slot];
            let offset = if i < 2 { [x, -25] } else { [-7, -46] };
            PlayerEffects::start(std::slice::from_mut(e), r, 1., 0, offset)?;
            match i {
                0 => {
                    e.animation.set_flip_type(3);
                    e.scale = scale;
                }
                1 => {
                    SetfRotateAngle(
                        &mut e.animation,
                        crate::random::interpolate_range(
                            0.,
                            f32::from_bits(0x40c8f5c3),
                            (r.damage.random_value() % 100) as i32,
                            99,
                        ) as f32,
                    );
                    let rate = crate::random::interpolate_range(
                        scale,
                        scale * 1.5,
                        (r.damage.random_value() % 100) as i32,
                        99,
                    ) as f32;
                    e.animation.setImageRate([rate; 2]);
                }
                2 => SetfRotateAngle(&mut e.animation, timer.count() as f32 * 1.57),
                _ => {
                    e.animation.image_rate =
                        Some([if timer.count() % 2 != 0 { -1. } else { 1. }, 1.])
                }
            }
        }
        Ok(())
    }

    /// 6EDB04 离开动作后撤销原角色挂接，保留可复用的缓存，独立场景动画继续到自身末帧。
    pub(super) fn detach(&self, fx: &mut PlayerEffects) -> Result<()> {
        for n in self.base..self.base + 8 {
            fx.melee_layer_mut(n)
                .context("missing StrongestLowKick attachment")?
                .attached = false;
        }
        for &n in self.slots.iter().flatten() {
            fx.animations[n].attached = false;
        }
        Ok(())
    }

    /// 6FCBB0 两个场景对象共三个 ANI。655190 固定在原视口中心，同一时钟只交给一次公共绘制。
    pub(super) fn impact(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        origin: [i32; 3],
    ) -> Result<()> {
        for (i, clip) in self.backs.iter().enumerate() {
            let mut clock = clip.start(r.resources.now_ms)?;
            if i == 2 {
                clock.set_flip_type(3);
            }
            fx.screen_animations.push(ScreenAnimation {
                path: clip.path,
                clock,
                origin,
                anchor: [320, 240],
                inherit_zoom: i < 2,
                visible: Default::default(),
                layer: if i < 2 { Layer::Bottom } else { Layer::Close },
            });
        }
        Ok(())
    }
}
