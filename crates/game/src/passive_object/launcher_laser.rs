//! 5F3AB0 → D60B14。激光在一个物件上换主体、延伸框并安装多层平铺图形。
use super::*;

/// 67A35C、666100 用 OBJ 的 ETC 原序号读取动画，空槽不能导致后续序号前移。
pub(super) fn motions(
    a: &Archive,
    owner: &str,
    d: &PassiveObjectDocument,
    count: usize,
) -> Result<Arc<[AttachedClip]>> {
    ensure!(
        d.motions.len() >= count,
        "incomplete launcher motions: {owner}"
    );
    d.motions
        .iter()
        .take(count)
        .map(|name| AttachedClip::load(a, owner, name, 0, 0))
        .collect()
}

impl PassiveObject {
    /// 67A35C、666100 的 +FC 先替换主体，之前的附层和判交框不会进入本段。
    pub(super) fn launcher_motion(&mut self, clip: &AttachedClip, now: i32) -> Result<()> {
        self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)
    }

    /// 67A480、6661EF 以主体为锚点，+104 只增加显示层，不创建新的命中对象。
    pub(super) fn launcher_layer(
        &mut self,
        clip: &AttachedClip,
        layer: i32,
        x: i32,
        now: i32,
    ) -> Result<()> {
        let mut a = clip.start(now, 0.)?;
        a.layer = layer;
        a.offset = [x, 0];
        self.attached.push(a);
        Ok(())
    }

    /// 67A338…67A7A2 只改当前主体的第一个攻击框。普通光束从帧 3、满蓄从帧 0 改写右边缘。
    pub(crate) fn start_gunner_laser(&mut self, range: i32, full: bool, now: i32) -> Result<()> {
        let factory::Class::CNGunnerLaser(clips) = &self.definition.class else {
            anyhow::bail!("not CNGunnerLaser")
        };
        let clips = clips.clone();
        let body = if full { 3 } else { 0 };
        self.launcher_motion(&clips[body], now)?;
        let animation = self.animation.as_mut().context("missing LaserFire")?;
        for frame in Arc::make_mut(&mut animation.clip)
            .frames
            .iter_mut()
            .skip(if full { 0 } else { 3 })
        {
            if let Some(bounds) = crate::global::attack::GetAttackBoundRect(frame) {
                bounds[3] = range.wrapping_sub(bounds[0]);
            }
        }
        if full {
            self.launcher_layer(&clips[4], -1, 0, now)?;
            self.launcher_layer(&clips[5], -2, 0, now)?;
        }
        let count = (range - 100) / 100 - 1;
        for i in 0..=count.max(0) {
            let end = i == count.max(0);
            let base = match (full, end) {
                (true, true) => 9,
                (true, false) => 6,
                (false, true) => 2,
                (false, false) => 1,
            };
            let x = if !full && end { count * 100 } else { i * 100 };
            for layer in 0..if full { 3 } else { 1 } {
                self.launcher_layer(&clips[base + layer], -(layer as i32), x, now)?;
            }
        }
        self.class_sound(if full { "G_LASERGUNB" } else { "G_LASERGUNA" });
        Ok(())
    }
}
