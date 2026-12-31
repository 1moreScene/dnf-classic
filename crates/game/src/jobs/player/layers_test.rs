//! 角色附层的所有权和闪屏终点分开验证。
use super::*;

/// 缓存的同号图层独立解除。保留时钟和资源，已解除的层不继续推进。
#[test]
fn cached_layer_removal() -> Result<()> {
    let mut layer = EffectAnimation {
        variation: None,
        ground: false,
        alpha: None,
        layer: -1,
        path: String::new(),
        animation: CNRDAnimation::from_action(std::sync::Arc::new(crate::animation::AnimationClip {
            frames: Vec::new(),
            looping: false,
        }), 10)?,
        attached: true,
        offset: [0; 2],
        scale: 1.,
    };
    let other = layer.clone();
    layer.removeLayerAnimation();
    layer.removeLayerAnimation();
    layer.advance_attached(20, |_| panic!("detached sound"))?;
    assert!(!layer.attached && other.attached);
    assert_eq!(layer.animation.elapsed_time(), 0);
    assert!(std::sync::Arc::ptr_eq(&layer.animation.clip, &other.animation.clip));
    Ok(())
}

/// 从上升、保持或下降段请求淡出，保持已开始消退的实例终点。
#[test]
fn flash_fade_does_not_extend_lifetime() {
    use crate::character::action_effects::FlashScreen;
    for (now, end) in [(12, 17), (16, 21), (20, 25), (23, 25)] {
        let mut flash = FlashScreen::from_act([0; 3], 10, [5, 5, 5, 255, 1, 2, 3]);
        flash.fadeOut(now);
        flash.fadeOut(now + 1);
        assert_eq!(flash.sample(end - 1), Some([1, 2, 3, 51]));
        assert_eq!(flash.sample(end), None);
    }
}
