use super::*;
use dnf_game::dungeon::{Direction, PathGate};

/// 封墙、其他方向与离开入口均恢复；判断不借用摄像机坐标。
#[test]
fn only_a_real_lower_exit() {
    let mut g = PathGate {
        direction: Direction::Down,
        object: 619,
        position: [596, 479],
        destination: Some([1, 1]),
    };
    let close = |gate: &PathGate, p| HudLayout::approaching(std::slice::from_ref(gate), p);
    assert!(close(&g, [597, 473]));
    assert!(close(&g, [596, 390]));
    assert!(!close(&g, [596, 310]));
    assert!(!close(&g, [666, 469]));
    g.destination = None;
    assert!(!close(&g, [596, 479]));
    g.destination = Some([1, 1]);
    g.direction = Direction::Up;
    assert!(!close(&g, [596, 479]));
}

/// 检验缩放中心、相邻格的共享边以及两层叠加仍为一次半透明。
#[test]
fn group_blend_and_projection() -> Result<()> {
    let mut out = Canvas::new(854, 480)?;
    out.mobile_surface = true;
    for (pct, near) in [
        (50, false),
        (50, true),
        (100, true),
        (125, true),
        (125, false),
        (100, false),
    ] {
        let layout = HudLayout {
            percent: pct,
            status: [1, 3],
            first: 5,
            end: 8,
            near_exit: near,
            ..Default::default()
        };
        for i in 0..=8 {
            assert_eq!(layout.contains(i), matches!(i, 1 | 2 | 5..=7));
        }
        let [l, t, w, h] = layout.rect([0, 416, 640, 64]);
        assert_eq!(2 * l + w, 640);
        assert_eq!(t + h, 480);
        assert_eq!(layout.rect([0, 416, 320, 64])[2] + l, 320);
        out.begin_frame();
        out.clear(0x0000ff);
        if let Some(mut layer) = out.take_hud(layout, false)? {
            layer.canvas.rect(0, 416, 640, 64, [255, 0, 0, 255]);
            layer.canvas.rect(0, 416, 640, 64, [0, 255, 0, 255]);
            out.present_hud(layer, layout, false);
        } else {
            assert!(!near && pct == 100);
            out.rect(0, 416, 640, 64, [0, 255, 0, 255]);
        }
        out.finish_frame();
        let left = (l + 107) as usize;
        let k = t as usize * out.width + left;
        assert_eq!(out.pixels[k - 1], 255);
        assert_eq!(out.pixels[k], if near { 0x00807f } else { 0x00ff00 });
        assert_eq!(out.pixels[k + w as usize], 255);
    }
    Ok(())
}
