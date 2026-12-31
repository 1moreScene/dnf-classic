//! 有序列表可能有多个同层节点，层号与向量下标分别处理。
use super::*;

/// 撤下所有同号节点，保留相邻不同层以及它们的原顺序。
#[test]
fn remove_by_signed_layer() -> Result<()> {
    let mut layers = Vec::new();
    for layer in [-4, -2, -2, 0, 1] {
        layers.push(AttachedAnimation {
            offset: [0; 2],
            scale: 1.,
            ground: false,
            path: String::new(),
            clock: CNRDAnimation::from_action(Arc::new(AnimationClip {
                frames: Vec::new(),
                looping: false,
            }), 0)?,
            layer,
        });
    }
    assert!(AttachedAnimation::getLayerAnimation(&layers, 2).is_none());
    let first = AttachedAnimation::layer_animation_mut(&mut layers, -2).unwrap();
    first.setCurrentRotate(0.5);
    let selected = AttachedAnimation::getLayerAnimation(&layers, -2).unwrap();
    assert!(std::ptr::eq(selected, &layers[1].clock));
    assert_eq!(selected.rotation, 0.5);
    assert_eq!(layers[2].clock.rotation, 0.);
    AttachedAnimation::removeLayerAnimation(&mut layers, 2);
    assert_eq!(layers.len(), 5);
    AttachedAnimation::removeLayerAnimation(&mut layers, -2);
    assert_eq!(layers.iter().map(|node| node.layer).collect::<Vec<_>>(), [-4, 0, 1]);
    Ok(())
}

/// 两个同名同层剪辑的时钟各自独立，重排、移除和越界都不能改用其他槽。
#[test]
fn custom_animation_uses_declaration_index() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let path = "passiveobject/character/swordman/animation/outragebreak/bloodexp1_none.ani";
    let ani = Animation::parse_for_playback(&archive.read(path)?)?;
    let mut clips = Vec::new();
    let mut nodes = Vec::new();
    for ground in [true, false] {
        let clip = AttachedClip {
            clip: Arc::new(AnimationClip::from_animation(&ani)?),
            path: path.to_owned(), frame: 0, layer: 2,
        };
        clip.addCustomAnimation(&mut nodes, 0, ground)?;
        clips.push(clip);
    }
    nodes.swap(0, 1);
    assert!(!nodes[0].ground && nodes[1].ground);
    let second = AttachedClip::getCustomAnimation(&clips, &nodes, 1).unwrap();
    assert!(std::ptr::eq(second, &nodes[0].clock));
    assert!(AttachedClip::getCustomAnimation(&clips, &nodes, usize::MAX).is_none());
    nodes.remove(0);
    assert!(AttachedClip::getCustomAnimation(&clips, &nodes, 1).is_none());
    assert!(AttachedClip::getCustomAnimation(&clips, &nodes, 0).is_some());
    Ok(())
}
