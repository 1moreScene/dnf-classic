/// 对照裁剪后每一种短行及非整块行尾，镜像仍以像素为单位。
#[test]
fn packed_additive_rows() {
    for n in 0..=160usize {
        let input: Vec<_> = (0..n).map(|i| (i as u32 * 0x12345) & 0xffffff).collect();
        for mirror in [false, true] {
            let mut actual: Vec<_> = (0..n).map(|i| (i as u32 * 0x28f59) & 0xffffff).collect();
            let mut expected = actual.clone();
            for (i, p) in expected.iter_mut().enumerate() {
                let [b, g, r, _] = input[if mirror { n - 1 - i } else { i }].to_le_bytes();
                super::super::add_rgb(p, [r, g, b]);
            }
            super::add_packed_row(&mut actual, &input, mirror);
            assert_eq!(actual, expected, "{n} {mirror}");
        }
    }
}

/// 普通透明混合与逐点结果逐通道相等，覆盖未对齐起点和所有行尾长度。
#[test]
fn alpha_rows_match_scalar() {
    let source: Vec<_> = (0..=255u8)
        .map(|a| [a.wrapping_mul(37), 255 - a, a / 2, a])
        .collect();
    for opacity in 0..=255 {
        for start in 0..16 {
            let mut expected = vec![0x71be4a; source.len()];
            let mut actual = expected.clone();
            super::scalar::<false>(&mut expected[start..], &source[start..], opacity);
            super::alpha_row(&mut actual[start..], &source[start..], opacity);
            assert_eq!(actual, expected, "{opacity} {start}");
        }
    }
}

/// 雾气裁剪后常只剩几个像素。非整块尾行与先前写入的像素重叠时仍只混色一次。
#[test]
fn clipped_translucent_rows() {
    let source: Vec<_> = (0..=96u8)
        .map(|i| [i, 255 - i, i.wrapping_mul(53), i.wrapping_mul(79)])
        .collect();
    for n in 0..=96 {
        for opacity in [0, 1, 128, 254, 255] {
            let mut actual: Vec<_> = (0..n + 2).map(|i| i as u32 * 0x10509).collect();
            let mut expected = actual.clone();
            super::scalar::<false>(&mut expected[1..1 + n], &source[1..1 + n], opacity);
            super::alpha_row(&mut actual[1..1 + n], &source[1..1 + n], opacity);
            assert_eq!(actual, expected, "{n} {opacity}");
        }
    }
}

/// 穷举源 Alpha 和对象 Alpha，覆盖批量块、非整块行尾、饱和及通道顺序。
#[test]
fn additive_rows_preserve_both_rounding_steps() {
    for alpha in 0..=255 {
        let source: Vec<_> = (0..9)
            .map(|i| [(i * 31) as u8, (255 - i * 17) as u8, (i * 73) as u8, alpha])
            .collect();
        for opacity in 0..=255 {
            let mut expected = vec![0x71be4a; source.len()];
            let mut actual = expected.clone();
            for (dst, &src) in expected.iter_mut().zip(&source) {
                super::add_alpha(dst, src, opacity);
            }
            super::add_alpha_row(&mut actual, &source, opacity);
            assert_eq!(actual, expected, "source alpha {alpha}, opacity {opacity}");
        }
    }
}
