/// 完整整数倍交给 Core Animation，其余视口必须按物理尺寸绘制并保留边界。
#[test]
fn metal_texture_extent() {
    let canvas = super::Canvas::desktop().unwrap();
    for size in [[854, 480], [1708, 960], [2562, 1440]] {
        assert_eq!(texture_size(&canvas, size), [854, 480]);
    }
    for size in [
        [1280, 720],
        [1708, 961],
        [2560, 1664],
        [1280, 480],
        [427, 240],
    ] {
        assert_eq!(texture_size(&canvas, size), size);
    }
}
