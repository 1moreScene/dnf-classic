//! 仅离屏核验 FILE 124 的像素着色器。此版本没有从画质档位到 g_Unit 的参数绑定。

/// 由调用方提供两组 UV 和线性采样器，保留原版左右、上下差分的取样方向。
fn render_space_distort(
    [u, v]: [f32; 2],
    [x, y]: [f32; 2],
    [dx, dy, power]: [f32; 3],
    target: impl Fn([f32; 2]) -> [f32; 4],
    base: impl Fn([f32; 2]) -> [f32; 4],
) -> [f32; 4] {
    let center = target([u, v]);
    let bottom = target([u, v + dy]);
    let left = target([u - dx, v]);
    let diff = |sample: [f32; 4]| {
        sample
            .into_iter()
            .zip(center)
            .map(|(s, c)| s - c)
            .sum::<f32>()
            * 0.25
            * power
    };
    base([x + diff(left), y + diff(bottom)])
}

/// 在四个纹素中心围成的区域内双线性采样，不对未声明的纹理边界方式作假设。
fn sample(texture: [[f32; 4]; 4], [u, v]: [f32; 2]) -> [f32; 4] {
    let x = 2. * u - 0.5;
    let y = 2. * v - 0.5;
    assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
    std::array::from_fn(|i| {
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        mix(
            mix(texture[0][i], texture[1][i], x),
            mix(texture[2][i], texture[3][i], x),
            y,
        )
    })
}

/// 目标纹理红、绿通道沿 X 增大，Alpha 沿 Y 增大。底图用两轴不同的颜色标识实际取样点。
#[test]
fn sampling() {
    let target = |uv| {
        sample(
            [
                [0.; 4],
                [1., 1., 0., 0.],
                [0., 0., 0., 1.],
                [1., 1., 0., 1.],
            ],
            uv,
        )
    };
    let base = |uv| {
        sample(
            [
                [0., 0., 0., 1.],
                [1., 0., 0., 1.],
                [0., 1., 0., 1.],
                [1.; 4],
            ],
            uv,
        )
    };
    let draw = |power| {
        render_space_distort(
            [0.5, 0.5],
            [0.625, 0.375],
            [0.125, 0.25, power],
            target,
            base,
        )
    };
    assert_eq!(draw(0.), [0.75, 0.25, 0.1875, 1.]);
    // 两个方向的 RGBA 均值差分别为 -1/8、1/8。底图的相邻纹素中心间距是 1/2。
    assert_eq!(draw(1.), [0.5, 0.5, 0.25, 1.]);
    assert_eq!(draw(2.), [0.25, 0.75, 0.1875, 1.]);
    assert_eq!(
        render_space_distort(
            [0.5; 2],
            [0.625, 0.375],
            [0.25, 0.25, 2.],
            |_| [1.; 4],
            base
        ),
        draw(0.)
    );
}
