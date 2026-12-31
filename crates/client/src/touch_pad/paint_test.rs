/// 同一份触控叠层在选项改键后立即换字，键框、第一技能和其他控件不变。
#[test]
fn second_key_rebinding() -> Result<()> {
    use super::{Layout, Mode, Pad};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_options()?;
    let mut font = Font::new(assets.font()?)?;
    let mut pad = Pad::default();
    pad.layout(Some(Layout::placed(Mode::Battle(0), &pad.geo)));
    let overlay = pad.overlay()?.unwrap();
    let mut first = Canvas::new(854, 480)?;
    assets.options.keys.0[7] = 13;
    assert_eq!(second_key(&assets)?, "空格");
    overlay.draw(&mut first, &mut assets, &mut font)?;
    let mut second = Canvas::new(854, 480)?;
    assets.options.keys.0[7] = 55;
    assert_eq!(second_key(&assets)?, "A");
    overlay.draw(&mut second, &mut assets, &mut font)?;
    let [x, y, d] = pad.geo.circles[editor::BUFF];
    let mut changed = 0;
    for (i, (a, b)) in first.pixels.iter().zip(&second.pixels).enumerate() {
        if a != b {
            assert!(super::hit([(i % 854) as i32, (i / 854) as i32], [x, y], d));
            changed += 1;
        }
    }
    assert!(changed > 0);
    Ok(())
}
