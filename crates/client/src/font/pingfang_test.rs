/// 用本机苹方核对原崩溃字符、中英文、数字、空格、缺字与上下方向，覆盖逻辑和物理字号。
#[test]
fn pingfang_system_glyphs() {
    for size in [12., 14., 17., 33., 38.5, 46.75] {
        let font = PingFang::new(size).expect("未匹配到苹方-简");
        assert!(font.baseline(size as i32) > 0);
        for ch in "因账号密码林纳斯，简体中文ABC123".chars() {
            let glyph = font.glyph(ch).unwrap();
            let image = glyph.image.as_ref().unwrap();
            assert!(glyph.advance > 0 && image.data.iter().any(|&alpha| alpha != 0));
            assert!(glyph.sprite(true).is_some());
        }
        let space = font.glyph(' ').unwrap();
        assert!(space.advance > 0 && space.image.is_none());
        assert!(font.glyph('\u{10ffff}').is_none());
        let image = font.glyph('L').unwrap().image.unwrap();
        let rows: Vec<_> = image
            .data
            .chunks_exact(image.placement.width as usize)
            .map(|row| row.iter().map(|&v| u32::from(v)).sum::<u32>())
            .collect();
        let half = rows.len() / 2;
        assert!(rows[..half].iter().max() < rows[half..].iter().max());
    }
}
