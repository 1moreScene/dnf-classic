//! 67E940 的准星外盖、装填条、剩余子弹和抛壳。与 22245 的主体共用所在层和投影。
use dnf_game::global::motion::GetUniformVelocity;
use super::*;
use dnf_game::passive_object::{AttachedAnimation, SnipingHud};

const MASK: &str = "common/etc/monolayer.img";
const FRAME: &str = "character/gunner/effect/nielsniping/scope_frame.img";
const BAR: &str = "character/gunner/effect/nielsniping/gauge_bar.img";
const FILL: &str = "character/gunner/effect/nielsniping/gauge.img";
const BULLET: &str = "character/gunner/effect/nielsniping/bullet.img";

/// 67E9D2…67EBA1 围绕准星的四个可见区各提交一次原始缩放调用，横向向实际视口边缘展开。
fn masks(
    scene: &mut Scene,
    assets: &mut Assets,
    [x, y]: [i32; 2],
    hud: &SnipingHud<'_>,
) -> Result<()> {
    let view = scene.screen_view();
    let right = view.left + view.width;
    let mut submit = |name: &str, path: &str, position, scale| -> Result<()> {
        let id = layout::image(scene, assets, name, path, 0, position)?;
        scene.set_image_scale(id, [0; 2], scale)?;
        scene.set_alpha(id, hud.alpha)
    };
    if y > 202 {
        let n = (y - 202) / 40 + 1;
        submit(
            "sniping-top",
            MASK,
            [x - 202, y - 201 - 40 * n],
            [10.1, n as f32],
        )?;
    }
    if y + 202 < 480 {
        let n = (480 - y - 202) / 40 + 1;
        submit("sniping-bottom", MASK, [x - 202, y + 201], [10.1, n as f32])?;
    }
    if x - 202 > view.left {
        let n = (x - 202 - view.left) / 40 + 1;
        submit(
            "sniping-left",
            MASK,
            [x - 202 - 40 * n, -20],
            [n as f32, 13.],
        )?;
    }
    if x + 202 < right {
        if hud.appearing {
            submit("sniping-right", FRAME, [x + 201, -30], [2., 7.])?;
        } else {
            let n = (right - x - 196) / 40 + 1;
            submit("sniping-right", MASK, [x + 201, -20], [n as f32, 13.])?;
        }
    }
    Ok(())
}

/// 67E5E0 的 BCBD10 以 154 为水平镜像锚点。两边框之间的条块按 BC7400 裁到当帧终点。
fn gauge(
    scene: &mut Scene,
    assets: &mut Assets,
    [y, elapsed, duration]: [i32; 3],
    alpha: u8,
) -> Result<()> {
    let first = scene.states.len();
    let width = GetUniformVelocity(0., 299., elapsed, duration);
    for frame in 0..=1 {
        let id = layout::image(
            scene,
            assets,
            &format!("sniping-bar-{frame}"),
            BAR,
            frame,
            [166, y],
        )?;
        scene.set_image_scale(id, [154, 0], [1.; 2])?;
        scene.sprite_styles.insert(
            id.index(),
            SpriteStyle {
                flip: 1,
                rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                ..Default::default()
            },
        );
        if frame == 0 {
            for i in (0..width).step_by(4) {
                let id = layout::image(
                    scene,
                    assets,
                    &format!("sniping-fill-{i}"),
                    FILL,
                    0,
                    [171 + i, y + 5],
                )?;
                scene.set_alpha(id, alpha)?;
                if width - i < 4 {
                    scene.set_image_clip(id, Some([0, 0, width - i, 480]))?;
                }
            }
        }
    }
    if scene.touch_controls {
        let [w, h] = assets.sprite(BAR, 0)?.canvas;
        scene.register_touch_skill_group(first, [166, 415, 2 * w, h]);
    }
    Ok(())
}

/// 67E730 在已消耗的位置使用第 2 帧，然后以最后一枚为基准分别放置 ETC 2 与 ETC 1。
fn bullets(scene: &mut Scene, assets: &mut Assets, hud: &SnipingHud<'_>, alpha: u8) -> Result<()> {
    let first = scene.states.len();
    let [count, total] = hud.bullets;
    for i in 0..total {
        let id = layout::image(
            scene,
            assets,
            &format!("sniping-bullet-{i}"),
            BULLET,
            if i < count { 2 } else { 0 },
            [560, 200 + i * 20],
        )?;
        scene.set_alpha(id, alpha)?;
    }
    let mut layer = |name: &str, clip: &AttachedAnimation, x, dy| -> Result<()> {
        let id = scene.add_control(
            Control::new(
                name.to_owned(),
                [x, 200 + 20 * count - 12 + dy],
                Parameters::Animation {
                    path: clip.path.clone(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, &clip.clock, false, clip.scale)
    };
    if let Some(effect) = hud.flash {
        layer("sniping-flash", effect, 568, 0)?;
    }
    if let Some((shell, dy)) = hud.shell {
        layer("sniping-shell", shell, 584, dy)?;
    }
    if scene.touch_controls && total > 0 {
        let [w, h] = assets.sprite(BULLET, 0)?.canvas;
        scene.register_touch_skill_group(first, [560, 200, w, h + 20 * (total - 1)]);
    }
    Ok(())
}

/// 51BE50 和 51BE10 分别按当前地图投影判断遮挡。表盘与子弹各自降半透明。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    position: [i32; 2],
    hud: SnipingHud<'_>,
) -> Result<()> {
    masks(scene, assets, position, &hud)?;
    let [x, y] = position;
    gauge(
        scene,
        assets,
        hud.gauge,
        if y > 320 { hud.alpha / 2 } else { hud.alpha },
    )?;
    bullets(
        scene,
        assets,
        &hud,
        if x > 460 { hud.alpha / 2 } else { hud.alpha },
    )
}

#[cfg(test)]
include!("at_spitfire_hud_test.rs");
