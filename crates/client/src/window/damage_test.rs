use super::*;

/// 独立完整物理取样与变化矩形复制逐点一致；覆盖非整数缩小、整数放大和外部背景失效。
#[test]
fn physical_regions_match_complete_frames() {
    let mut canvas = Canvas::new(73, 51).unwrap();
    for size in [[73, 51], [146, 102], [230, 173], [31, 29], [8, 5]] {
        canvas.clear(0x153b79);
        let mut pixels = vec![0; size[0] as usize * size[1] as usize];
        canvas.present(&mut pixels, size[0] as usize, size[1] as usize);
        let mut reference = pixels.clone();
        for i in 0..40 {
            let rect = [i % 71, (i * 7) % 49, 2, 2];
            canvas.rect(rect[0], rect[1], 2, 2, [(i * 23) as u8, 178, 91, 171]);
            canvas.present(&mut pixels, size[0] as usize, size[1] as usize);
            let mut regions = Vec::new();
            transform(&canvas, size, &[rect], &mut regions);
            // 模拟客户区外部失效，验证游戏内容未变时也会修复系统要求的区域。
            reference[0] = !pixels[0];
            append(&mut regions, size, [-1, -1, 2, 2]);
            verify(&mut reference, &pixels, size, Some(&regions));
        }
    }
}
