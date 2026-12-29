//! 6790A2 和 6760C0 复用 DC0590 的 CNDrawFootprint。投影采样仅属于前景绘制，不增加攻击。
use super::{EffectClip, PassiveObject, WorldAnimation, launcher_bomb::CNDrawFootprint};
use anyhow::{Context, Result};
use std::{cell::RefCell, sync::Arc};

pub(super) struct Trail {
    template: Arc<EffectClip>,
    history: RefCell<CNDrawFootprint>,
}

impl PassiveObject {
    /// 67907D…67913B 每颗子弹独占历史，初始转角由 6790BA 传入。
    pub(crate) fn install_piercing_trail(&mut self, template: Arc<EffectClip>) {
        self.piercing_trail = Some(Box::new(Trail {
            template,
            history: RefCell::new(CNDrawFootprint::new(
                f32::from_bits(0x3f48f5c3),
                self.random,
            )),
        }));
    }

    /// 6760DE 跳过地面遍。6790E5…67913B 的三项是投影间距，最低档仍有采样。
    pub fn draw_piercing_trail(
        &self,
        quality: usize,
        now: i32,
        draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        let Some(tail) = self.piercing_trail.as_deref() else {
            return Ok(());
        };
        let spacing = *[60, 40, 20].get(quality).context("非法特效等级")?;
        tail.history.borrow_mut().draw(
            Some(self.position()),
            spacing,
            now,
            std::slice::from_ref(tail.template.as_ref()),
            draw,
        )
    }
}
