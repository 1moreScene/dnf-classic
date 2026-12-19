//! CNRDNewNPCDialogWindow 的教学按键图，与正文和头像共用发言窗坐标。
use crate::{assets::Assets, layout, scene::Scene};
use anyhow::Result;
use dnf_pvf::ui::parameters::SpriteRef;

const KEYS: &str = "interface/tutorial02/tutorialimage.img";

/// A0D773、A0DB36 只在对应提示出现时建立图层。冲刺 ANI 直接使用父帧和 ALS 中的相对位置。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    module: u8,
    [x, y]: [i32; 2],
) -> Result<()> {
    if !matches!(module, 5..=8 | 33) {
        return Ok(());
    }
    assets.mount("tutorial-keys-resources.json")?;
    if module == 33 {
        return layout::layered_animation(
            scene,
            assets,
            "npc-dialog:dash",
            "ui/tutorial/dashbuttonleft1.ani",
            [x + 187, y + 103],
        );
    }
    let (base, top, dx, dy) = match module {
        5 => (7, 79, 0, 0),
        6 => (0, 95, 37, 4),
        7 => (0, 95, 70, 4),
        _ => (0, 95, 4, 4),
    };
    layout::image(
        scene,
        assets,
        "npc-dialog:keys",
        KEYS,
        base,
        [x + 187, y + top],
    )?;
    layout::image(
        scene,
        assets,
        "npc-dialog:key",
        KEYS,
        frame(module, 0),
        [x + 187 + dx, y + top + dy],
    )?;
    Ok(())
}

/// A0D1C0 方向每两秒切换，A0D000、A0DB87、A0DC18 按一秒周期显示动作按键。
fn frame(module: u8, elapsed: u64) -> i32 {
    let pressed = elapsed % 1000 >= 500;
    if module == 5 {
        8 + ((elapsed / 2000) % 4) as i32 + if pressed { 4 } else { 0 }
    } else {
        let key = match module {
            6 => 2,
            7 => 3,
            _ => 1,
        };
        key + if pressed { 3 } else { 0 }
    }
}

/// 使用本段发言的时间，切换提示时重新开始。
pub(super) fn update(scene: &mut Scene, module: u8, elapsed: u64) -> Result<()> {
    if matches!(module, 5..=8) {
        scene.set_image(
            scene.find("npc-dialog:key")?,
            SpriteRef {
                path: KEYS.into(),
                frame: frame(module, elapsed),
            },
        )?;
    }
    Ok(())
}
