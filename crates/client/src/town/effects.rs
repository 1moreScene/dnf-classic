//! 51F090 按父对象前后插入普通层。521B70、522D96 以其坐标为原点跟随。
use crate::{
    assets::Assets,
    scene::{ControlId, Scene},
};
use anyhow::Result;
use dnf_game::animation::CNRDAnimation;
use dnf_pvf::ui::{Control, Parameters};
use std::cell::Cell;

struct AttachedAnimation {
    path: &'static str,
    behind: bool,
    clock: CNRDAnimation,
    control: Cell<Option<ControlId>>,
}

#[derive(Default)]
pub(super) struct AttachedAnimations(Vec<AttachedAnimation>);

impl AttachedAnimations {
    /// 424E7C..424EBA 只比较已有对象的前后等级，一次跨级也只调用一次 4B9740。
    pub(super) fn level_up(
        &mut self,
        assets: &mut Assets,
        old: u8,
        new: u8,
        now_ms: u64,
    ) -> Result<bool> {
        if old == 0 || new <= old {
            return Ok(false);
        }
        assets.mount("town-level-up-resources.json")?;
        // 51F1C5 在父对象前插入 Blast1，后插入的 Blast2 位于父对象与 LevelUp 之间。
        for (path, behind) in [
            ("Common/CommonEffect/Animation/Blast1.ani", true),
            ("Common/CommonEffect/Animation/Blast2.ani", false),
            ("Common/CommonEffect/Animation/LevelUp.ani", false),
        ] {
            let mut clock = CNRDAnimation::new(assets.game_animation(path)?, now_ms as i32)?;
            clock.advance(now_ms as i32)?;
            self.0.push(AttachedAnimation {
                path,
                behind,
                clock,
                control: Cell::new(None),
            });
        }
        Ok(true)
    }

    /// 原对象独立计时。直接同步已有控件的帧内插值，只有对象结束才需要重排场景。
    pub(super) fn advance(&mut self, scene: &mut Scene) -> Result<bool> {
        let mut ended = false;
        for effect in &mut self.0 {
            effect.clock.advance(scene.elapsed_ms as i32)?;
            if effect.clock.finished {
                ended = true;
            } else if let Some(id) = effect.control.get() {
                scene.sync_game_animation(id, &effect.clock, false, 1.)?;
            }
        }
        if ended {
            self.0.retain(|effect| !effect.clock.finished);
        }
        Ok(ended)
    }

    /// 重建时只更新场景控件和脚底坐标。动画时钟随角色保留，离场随角色释放。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        prefix: &str,
        position: [i32; 2],
        behind: bool,
    ) -> Result<()> {
        for (index, effect) in self
            .0
            .iter()
            .enumerate()
            .filter(|(_, effect)| effect.behind == behind)
        {
            let id = scene.add_control(
                Control::new(
                    format!("{prefix}-effect-{index}"),
                    position,
                    Parameters::Animation {
                        path: effect.path.into(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.clock, false, 1.)?;
            effect.control.set(Some(id));
        }
        Ok(())
    }
}
