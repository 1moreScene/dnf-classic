pub(crate) use tests::spitfire::Fingers;

pub(crate) use tests::at_spitfire_support::Support;

impl Layout {
    /// 离屏渲染用例也使用首次启动的默认布局。
    fn new(scene: &Scene, mode: Mode) -> Self {
        Self::placed(mode, &Settings::default().project(scene))
    }
}
