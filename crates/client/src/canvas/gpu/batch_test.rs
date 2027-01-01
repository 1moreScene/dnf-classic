/// 旧图仍在使用时允许增长，超过绑定上限或旧图已释放时在原空间重建。
#[test]
fn atlas_compaction() {
    let mut batch = Batch::default();
    let old = Arc::new(vec![[0; 4]; 4]);
    let new = Arc::new(vec![[0; 4]; 2]);
    batch.base = old.len();
    batch.uploads.extend_from_slice(&new);
    batch.offsets.insert(0, (Arc::downgrade(&old), 0));
    batch.offsets.insert(1, (Arc::downgrade(&new), 4));
    assert!(!batch.needs_compaction(4, 8));
    assert!(batch.needs_compaction(4, 4));
    drop(old);
    assert!(batch.needs_compaction(4, 8));
    assert!(!batch.needs_compaction(8, 8));
}

/// 等长指令表在同一位置换图时，前帧的底色不得包含第一条已经改变的指令。
#[test]
fn changing_backdrop() -> Result<()> {
    let mut frame = Frame::new(TILE, TILE);
    let mut canvas = crate::canvas::Canvas::new(TILE, TILE)?;
    let mut batch = Batch::default();
    for (bottom, top, expected) in [(1, 1, 0), (1, 2, 2), (1, 3, 2), (2, 3, 0)] {
        frame.begin();
        frame.push(Operation::Clear(0), None);
        for value in [bottom, top] {
            frame.push(Operation::Rect([0, 0, 8, 8], [value, 0, 0, 120]), None);
        }
        frame.damage(&mut canvas);
        batch.prepare(&frame, TILE, TILE, 0, 1024)?;
        assert_eq!(batch.backdrops[0].count, expected);
        assert_eq!(batch.backdrops[0].restore, top == 3 && bottom == 1);
        frame.commit();
    }
    Ok(())
}

/// 同比例镜像平移后可共用局部列号，展开轴的源图尺寸不同则必须重新取样。
#[test]
fn clipped_sampling_tables() {
    let mut batch = Batch::default();
    let mut command = [[0; 4]; 6];
    command[0] = [0, 0, 20, 20];
    command[1] = [3, 0, 16, 16];
    command[2] = [10, 10, (-8i32) as u32, (-8i32) as u32];
    command[3] = [-1.5f32, 1.25, 0., 1.].map(f32::to_bits);
    command[4][3] = 2 << 8;
    batch.commands.push(command);
    command[0] = [20, 0, 35, 20];
    command[2][0] = 25;
    batch.commands.push(command);
    command[1][3] = 24;
    batch.commands.push(command);
    // 两像素描边沿用相同几何，但取样范围更宽，不能复用缺少上下留边的表。
    command[1][0] = 4;
    command[4][3] |= 2 << 16;
    batch.commands.push(command);
    batch.axes();
    assert_eq!(batch.commands[1][3][0], batch.commands[0][3][0] + 5);
    assert_eq!(batch.commands[1][3][1], batch.commands[0][3][1]);
    assert_ne!(batch.commands[2][3][1], batch.commands[0][3][1]);
    assert_eq!(batch.commands[3][1][0], 6);
    assert_eq!(batch.commands[3][3][0], 3 * 20);
    assert_eq!(batch.commands[3][3][1], 3 * 20 + 19);
    assert_eq!(batch.indices.len(), 3 * 20 + 19 + 24);
}

/// 方形图的两轴几何相同时，单轴展开、另一轴单点和普通缩放各自使用对应的表。
#[test]
fn sampling_modes_on_square_sprite() {
    let mut batch = Batch::default();
    let mut command = [[0; 4]; 6];
    command[0] = [0, 0, 16, 16];
    command[1] = [3, 0, 16, 16];
    command[2] = [8, 8, (-8i32) as u32, (-8i32) as u32];
    command[3] = [1.5f32, 1.5, 0., 1.].map(f32::to_bits);
    command[4][3] = 1 << 8;
    batch.commands.push(command);
    command[4][3] = 0;
    batch.commands.push(command);
    batch.axes();
    let [expanded, point, ..] = batch.commands[0][3];
    let [x, y, ..] = batch.commands[1][3];
    assert_eq!(batch.indices[expanded as usize + 8], 15 << 8);
    assert_eq!(batch.indices[point as usize + 8], 8 << 8);
    assert_eq!(x, y);
    assert_eq!(batch.indices[x as usize + 8], (7 << 8) + 213);
}

/// 旋转矩阵接在变化块索引之后。比较半圈、负倍率、非整数角和描边外一圈的所有像素中心。
#[test]
fn rotated_sample_boundaries() {
    assert_eq!(std::mem::size_of::<Encoded>(), 6 * 16);
    for (position, scale, angle, outline, screen_scale) in [
        ([856, 289], [0.9_f32, 0.35999998], 3.141593_f32, 0u32, false),
        ([294, 340], [-1., 1.], 0.5743048, 1, false),
        ([511, 39], [1.23, -0.88], -1.2357, 2, false),
        ([721, 114], [1., 0.25], 0.05, 0, true),
    ] {
        let mut batch = Batch::default();
        let mut command = [[0; 4]; 6];
        command[0] = [640, 0, 854, 480];
        command[1][0] = if outline != 0 { 4 } else { 3 };
        command[2] = [position[0], position[1], 0, 0];
        command[3] = [scale[0], scale[1], angle, 0.].map(f32::to_bits);
        command[4][3] = (outline << 16) | if screen_scale { SCREEN_SCALE } else { 0 };
        batch.indices.extend([1, 2, 3]);
        batch.commands.push(command);
        batch.axes();
        assert_eq!(batch.command_bytes().len(), 96);
        assert!(!batch.sprites_only());
        assert_eq!(batch.commands[0][1][0], command[1][0] + 5);
        assert_eq!(batch.commands[0][3][0], 3);
        assert_eq!(&batch.indices[..3], &[1, 2, 3]);
        assert_eq!(batch.indices.len(), 3 + 8);
        let data = &batch.indices[3..];
        let (sin, cos) = (-f64::from(angle)).sin_cos();
        let border = outline as i32;
        for y in -border..480 + border {
            for x in 640 - border..854 + border {
                let dx = 2 * (x - position[0] as i32) + 1;
                let dy = 2 * (y - position[1] as i32) + 1;
                let a = f64::from(dx) * 0.5;
                let b = f64::from(dy) * 0.5;
                let [sx, sy] = scale.map(f64::from);
                let expected = if screen_scale {
                    [a / sx * cos + b / sy * sin, -a / sx * sin + b / sy * cos]
                } else {
                    [(a * cos + b * sin) / sx, (-a * sin + b * cos) / sy]
                };
                for (axis, v) in expected.into_iter().enumerate() {
                    let i = axis * 2;
                    let lo = (i32::from(data[i + 4] as i16) * dx
                        + i32::from(data[i + 5] as i16) * dy)
                        >> 16;
                    let carry = (((data[i + 4] as i32) >> 16) * dx
                        + ((data[i + 5] as i32) >> 16) * dy
                        + lo)
                        >> 16;
                    let coord = (data[i] as i32 * dx + data[i + 1] as i32 * dy + carry) >> 14;
                    assert_eq!(coord, v.floor() as i32);
                }
            }
        }
        // 展开轴与超出有符号乘加范围的极端锚点不允许绕回首个可见纹素。
        for (flag, origin) in [(1 << 8, position[0]), (0, i32::MAX as u32)] {
            command[2][0] = origin;
            command[4][3] = flag;
            assert!(!rotated_samples(&mut command, &mut batch.indices, sin, cos));
            assert_eq!(batch.indices.len(), 3 + 8);
        }
    }
}
