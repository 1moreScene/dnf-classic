/// 两次命中分别插入目标前后；移动改变纵深，移除目标后仍保留最后稳定次序。
#[test]
fn noirpera_apc_graphic_reference_order() {
    let target = GraphicObject::Network([0x111, 11]);
    let make = |key, depth, registration, reference| Entry {
        key,
        layer: 0,
        depth,
        registration,
        reference,
    };
    let mut entries = vec![
        make(Key::Entry(0), 300, 0, None),
        make(Key::Object(target), 300, 0, None),
    ];
    let mut order = Order::default();
    assert_eq!(order.sort(&entries), [0, 1]);
    for (id, before) in [(1, true), (2, false), (3, true), (4, false)] {
        entries.push(make(
            Key::Object(GraphicObject::Animation(id)),
            300,
            id,
            Some(GraphicReference {
                object: target,
                before,
            }),
        ));
    }
    assert_eq!(order.sort(&entries), [0, 2, 4, 1, 5, 3]);
    entries[1].depth = 350;
    assert_eq!(order.sort(&entries), [0, 2, 4, 5, 3, 1]);
    entries[1].depth = 300;
    assert_eq!(order.sort(&entries), [0, 2, 4, 5, 3, 1]);
    entries.remove(1);
    assert_eq!(order.sort(&entries), [0, 1, 3, 4, 2]);
}

/// 落地后再进入普通层时排在同深度角色之后，拾取前一件物品不改变后一件的队列位置。
#[test]
fn dungeon_loot_scene_layer_reentry_and_pickup() {
    use dnf_pvf::town::Layer;
    let body = Key::Object(GraphicObject::Network([0x111, 11]));
    let make = |key, layer: Layer, depth| Entry {
        key,
        layer: layer.draw_order(),
        depth,
        registration: 0,
        reference: None,
    };
    let mut order = Order::default();
    let mut entries = vec![
        make(body, Layer::Normal, 300),
        make(Key::Drop(1), Layer::Normal, 301),
        make(Key::Drop(2), Layer::Bottom, 0),
    ];
    assert_eq!(order.sort(&entries), [2, 0, 1]);
    entries[2] = make(Key::Drop(2), Layer::Normal, 300);
    assert_eq!(order.sort(&entries), [0, 2, 1]);
    entries[2].depth = 299;
    assert_eq!(order.sort(&entries), [2, 0, 1]);
    entries.remove(1);
    entries[1].depth = 300;
    assert_eq!(order.sort(&entries), [1, 0]);
}

/// 旧队列只可用于身份与层次完全相同的一组。逐帧与强制重新登记检查的结果比较。
#[test]
fn draw_order_same_count() {
    let mut entries: Vec<_> = (0..40)
        .map(|i| Entry {
            key: Key::Entry(i),
            layer: 0,
            depth: i as i32,
            registration: i as u64,
            reference: None,
        })
        .collect();
    let mut order = Order::default();
    let mut reference = Order::default();
    for frame in 0..8 {
        match frame {
            1 => entries.reverse(),
            2 => entries[1].layer = 1,
            3 => entries[1].key = Key::Drop(5),
            4 => entries[1].layer = 0,
            5 => entries.iter_mut().for_each(|e| e.depth = 10),
            6 => entries[0].depth = 0,
            7 => entries.clear(),
            _ => {}
        }
        reference.indices.clear();
        assert_eq!(order.sort(&entries), reference.sort(&entries));
    }
}
