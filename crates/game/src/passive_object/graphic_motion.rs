//! 独立图形登记一次，创建者和接手的物件都能缩短其换动作的剩余时间。
use crate::global::animation::GetAniFrameNumber;
use super::*;
use std::sync::atomic::{AtomicI32, Ordering};

pub(super) struct Motion {
    body: EffectClip,
    layer: Option<EffectClip>,
}

impl Motion {
    /// 主体和附层来自同一组动作，图形实例各持有自己的时钟。
    pub(super) fn load(
        a: &Archive,
        body: &'static str,
        layer: Option<&'static str>,
    ) -> Result<Self> {
        Ok(Self {
            body: EffectClip::load(a, body)?,
            layer: layer.map(|path| EffectClip::load(a, path)).transpose()?,
        })
    }

    /// +104 在主体前方登记第 1 层，缩放和方向继承主体。
    fn attach(&self, fx: &mut WorldAnimation, now: i32) -> Result<()> {
        if let Some(layer) = &self.layer {
            fx.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: layer.path.into(),
                clock: layer.start(now)?,
                layer: 1,
            });
        }
        Ok(())
    }

    /// 51F090 登记独立的地图节点，附层不另行参与排序。
    pub(super) fn start(
        &self,
        now: i32,
        position: [i32; 3],
        right: bool,
    ) -> Result<WorldAnimation> {
        let mut fx = self.body.CreateDrawOnlyObject(now, position, right)?;
        self.attach(&mut fx, now)?;
        Ok(fx)
    }
}

#[derive(Clone)]
pub(super) struct Deadline {
    created: i32,
    elapsed: Arc<AtomicI32>,
}

impl Deadline {
    /// 659FF0、65A040 只接受更早的期限。以创建时刻为基准，避免绝对时钟翻转改变排序。
    pub(super) fn schedule(&self, now: i32, delay: i32) {
        let elapsed = now.wrapping_sub(self.created).saturating_add(delay);
        self.elapsed.fetch_min(elapsed, Ordering::Relaxed);
    }
}

type Overlay = (i16, [u8; 4]);

pub(super) struct NextMotion {
    deadline: Deadline,
    motion: Arc<Motion>,
    warning: Option<(i32, Overlay)>,
    overlay: Option<Overlay>,
    shake: Option<[i32; 2]>,
}

impl WorldAnimation {
    /// 等待换动作的图形在主体末帧驻留，期限由持有句柄的对象指定。
    pub(super) fn schedule_motion(
        &mut self,
        now: i32,
        motion: Arc<Motion>,
        warning: Option<(i32, Overlay)>,
        shake: Option<[i32; 2]>,
    ) -> Deadline {
        let deadline = Deadline {
            created: now,
            elapsed: Arc::new(AtomicI32::new(i32::MAX)),
        };
        self.animation.phase_end = GetAniFrameNumber(&self.animation).checked_sub(1);
        self.next_motion = Some(Box::new(NextMotion {
            deadline: deadline.clone(),
            motion,
            warning,
            shake,
            overlay: None,
        }));
        deadline
    }

    /// 65A5D0 的颜色覆盖只提交给当前主体，附层仍使用原帧颜色。
    pub fn motion_overlay(&self) -> Option<Overlay> {
        self.next_motion.as_ref()?.overlay
    }

    /// +108 卸下旧附层，+FC 换主体，+104 接入新附层。保留地图登记、方向和实例比例。
    pub(super) fn advance_motion(
        &mut self,
        now: i32,
        outputs: &mut Vec<ObjectOutput>,
    ) -> Result<()> {
        let Some(next) = &mut self.next_motion else {
            return Ok(());
        };
        let remaining = next
            .deadline
            .elapsed
            .load(Ordering::Relaxed)
            .saturating_sub(now.wrapping_sub(next.deadline.created));
        if remaining > 0 {
            next.overlay = next
                .warning
                .filter(|&(ms, _)| remaining <= ms)
                .map(|(_, color)| color);
            return Ok(());
        }
        let next = self.next_motion.take().unwrap();
        self.attached.clear();
        self.path = next.motion.body.path;
        self.animation = next.motion.body.start(now)?;
        next.motion.attach(self, now)?;
        if let Some(shake) = next.shake {
            outputs.push((0, self.position, self.right, Command::Shake(shake)));
        }
        Ok(())
    }
}
