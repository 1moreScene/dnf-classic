//! 64A420、64B580、649B10 按地图层共享屏幕动画，进出重叠区域时只绘一次。
use crate::global::animation::{CreateAnimation, ProcAnimation};
use crate::global::motion::GetUniformVelocity;
use super::*;
use dnf_pvf::{ani::Animation, town::Layer};
use std::collections::BTreeMap;

/// 屏幕动画分别按固定点和整幅画面定位，均不随地图相机移动。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenPlacement {
    Point,
    Fill,
}

/// 7A1220 的纯色屏幕层。投影只在创建时判一次，换图层时保留这次判定。
pub struct MonoLayer {
    pub origin: [i32; 3],
    pub layer: Layer,
    pub frame: i32,
    /// 75000D 的额外可见范围，原地全屏层保持零。
    pub margin: [i32; 2],
    fade_in: Option<(i32,i32)>,
    maximum: u8,
    visible: std::cell::OnceCell<bool>,
    fade: Option<(i32, i32, bool)>,
}

impl MonoLayer {
    /// 51F090 登记时先保留固定透明度，实际投影由持有镜头的地图提交。
    pub(crate) fn new(origin: [i32; 3], layer: Layer, frame: i32, maximum: u8) -> Self {
        Self {
            origin,
            layer,
            frame,
            margin:[0;2],
            fade_in:None,
            maximum,
            visible: Default::default(),
            fade: None,
        }
    }

    /// 7562AE 的淡入与结束时淡出分别起算，固定最大值由创建者传入。
    pub(crate) fn fade_in(&mut self,now:i32,duration:i32,margin:[i32;2]) {
        self.margin=margin;
        self.fade_in=Some((now,duration));
    }

    /// 77CEF0 切换图层和帧，从当前时刻重新淡出。后续还要换帧时允许透明对象继续存在。
    pub(crate) fn fade(
        &mut self,
        now: i32,
        duration: i32,
        layer: Layer,
        frame: i32,
        maximum: u8,
        remove: bool,
    ) {
        self.layer = layer;
        self.frame = frame;
        self.maximum = maximum;
        self.fade = Some((now, duration, remove));
    }

    /// 7A13E0 在结束阶段到期后销毁对象，常驻或中途透明均不能提前回收。
    pub(crate) fn expired(&self, now: i32) -> bool {
        self.fade
            .is_some_and(|(start, duration, remove)| remove && now.wrapping_sub(start) >= duration)
    }

    /// 79693A..79694F 只在首次提交时由观察端判断可见性，7A130E..7A1361 按 BC7400 衰减。
    pub fn alpha(&self, visible: impl FnOnce() -> bool, now: i32) -> u8 {
        if !self.visible.get_or_init(visible) {
            return 0;
        }
        let Some((start, duration, _)) = self.fade else {
            if let Some((start, duration)) = self.fade_in {
                return GetUniformVelocity(
                    0.,
                    self.maximum.into(),
                    now.wrapping_sub(start),
                    duration,
                ) as u8;
            }
            return self.maximum;
        };
        GetUniformVelocity(self.maximum.into(), 0., now.wrapping_sub(start), duration) as u8
    }
}

pub struct MapLayerFade {
    pub layer: Layer,
    pub path: &'static str,
    pub clock: CNRDAnimation,
    maximum: u8,
    viewers: BTreeMap<[u16; 2], (bool, i32)>,
}

impl MapLayerFade {
    /// 64A420 创建屏幕层动画。实例不参与攻击判定，不跟随镜头投影。
    pub(crate) fn load(a: &Archive, path: &'static str, layer: Layer, maximum: u8) -> Result<Self> {
        let source = Animation::parse(&a.read(path)?)?;
        let clock = CreateAnimation(Arc::new(AnimationClip::from_animation(&source)?), 0)?;
        Ok(Self {
            path,
            layer,
            maximum,
            clock,
            viewers: BTreeMap::new(),
        })
    }

    /// 64B5C0 中途改变方向须折回剩余时间，避免半透明时进出范围引起跳变。
    pub(crate) fn set_inside(&mut self, viewer: [u16; 2], inside: bool, now: i32) {
        if let Some((current, start)) = self.viewers.get_mut(&viewer) {
            if *current != inside {
                *start = now.wrapping_sub(500 - now.wrapping_sub(*start).clamp(0, 500));
                *current = inside;
            }
        } else if inside {
            self.viewers.insert(viewer, (true, now));
        }
    }

    /// 角色死亡、技能结束或换房时注销当前来源。
    pub(crate) fn close(&mut self, now: i32) {
        for (inside, start) in self.viewers.values_mut() {
            if *inside {
                *start = now.wrapping_sub(500 - now.wrapping_sub(*start).clamp(0, 500));
                *inside = false;
            }
        }
    }

    /// 64B630 最后一个观察者退出后仍推进淡出。
    pub(crate) fn advance(&mut self, now: i32) -> Result<()> {
        self.viewers
            .retain(|_, (inside, start)| *inside || now.wrapping_sub(*start) < 500);
        if !self.viewers.is_empty() {
            ProcAnimation(&mut self.clock, now)?;
        }
        Ok(())
    }

    /// 649B10 只修改当前 ANI 的透明度，层位置固定为屏幕原点。
    pub fn alpha(&self, viewer: [u16; 2], now: i32) -> u8 {
        let Some(&(inside, start)) = self.viewers.get(&viewer) else {
            return 0;
        };
        let t = now.wrapping_sub(start).clamp(0, 500);
        (i32::from(self.maximum) * if inside { t } else { 500 - t } / 500) as u8
    }
}
