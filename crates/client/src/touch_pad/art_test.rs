use super::*;

/// 固定摇球中心，单独测量指示层产生的增亮像素，验证每一档顺时针角度和两圈半径。
#[test]
fn indicator_directions() -> Result<()> {
    let art = Art::load()?;
    let mut idle = Canvas::new(176, 176)?;
    art.stick(&mut idle, [88, 88], 176, None, 255);
    let mut active = Canvas::new(176, 176)?;
    for running in [false, true] {
        for index in 0..32 {
            active.clear(0);
            art.stick(&mut active, [88, 88], 176, Some((index, running, 0.)), 255);
            let (mut x, mut y, mut sum) = (0., 0., 0.);
            for (p, (&new, &old)) in active.pixels.iter().zip(&idle.pixels).enumerate() {
                let w = (new >> 16).saturating_sub(old >> 16) as f32;
                x += w * ((p % 176) as f32 + 0.5 - 88.);
                y += w * ((p / 176) as f32 + 0.5 - 88.);
                sum += w;
            }
            let angle = dnf_game::global::math::Atan2(y, x) - f32::from(index) * TAU / 32.;
            assert!(
                angle.cos() > (TAU / 64.).cos(),
                "index={index} run={running}"
            );
            let radius = x.hypot(y) / sum;
            assert!((radius - if running { 80. } else { 51. }).abs() < 8.);
        }
    }
    Ok(())
}

/// 所有按键的抬起、按下状态逐个通过实际绘制检查，防止职业或状态重复引用同一图层。
#[test]
fn distinct_button_states() -> Result<()> {
    let art = Art::load()?;
    let mut frames = std::collections::HashSet::new();
    for icon in 0..9 {
        for pressed in [false, true] {
            let mut canvas = Canvas::new(92, 92)?;
            art.button(&mut canvas, [46, 46], 92, icon, pressed, 255);
            assert_eq!(canvas.pixels[0], 0);
            assert_ne!(canvas.pixels[46 * 92 + 46], 0);
            assert!(frames.insert(canvas.pixels));
        }
    }
    Ok(())
}

/// 居中界面外的负横坐标只平移一次。切换方向、切换走跑、复位及隐藏时检查局部重绘。
#[test]
fn wide_replay() -> Result<()> {
    let art = Art::load()?;
    let mut mobile = Canvas::new(854, 480)?;
    mobile.mobile_surface = true;
    let mut direct = Canvas::new(854, 480)?;
    for (visible, motion) in [
        (true, None),
        (true, Some((29, false, 81.))),
        (true, Some((29, true, 165.))),
        (true, Some((13, true, 165.))),
        (true, None),
        (false, None),
    ] {
        mobile.begin_frame();
        for (canvas, inset) in [(&mut mobile, 0), (&mut direct, 107)] {
            canvas.clear(0x163547);
            if visible {
                art.stick(canvas, [inset - 10, 320], 176, motion, 255);
                art.button(canvas, [inset + 688, 350], 92, 0, motion.is_some(), 255);
            }
        }
        mobile.finish_frame();
        assert!(mobile.pixels == direct.pixels, "{motion:?}");
    }
    Ok(())
}
