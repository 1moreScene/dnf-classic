//! 51F090 引用插入与 51C210 普通层稳定排序；节点删除保留其他图形的相邻次序。
use dnf_game::passive_object::{GraphicObject, GraphicReference};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Drop(u16),
    Object(GraphicObject),
    Entry(usize),
}
impl Key {
    /// 场景中的网络对象使用完整的域和实例编号，与引用图形共用身份。
    pub(crate) fn network(id: [u16; 2]) -> Self {
        Self::Object(GraphicObject::Network(id))
    }
}
pub(crate) struct Entry {
    pub key: Key,
    pub layer: u8,
    pub depth: i32,
    pub registration: u64,
    pub reference: Option<GraphicReference>,
}
/// A1340 51E5E0 按场景本帧的实际对象层批量摘除和重挂，保持同层引用和登记顺序。
#[allow(non_snake_case)]
pub(crate) fn ChangeDrawLayer(nodes: &mut Vec<(u8, Key)>, entries: &[Entry]) {
    let present: BTreeSet<_> = entries.iter().map(|e| (e.layer, e.key)).collect();
    nodes.retain(|key| present.contains(key));
    let known: BTreeSet<_> = nodes.iter().copied().collect();
    let mut added: Vec<_> = entries
        .iter()
        .filter(|e| !known.contains(&(e.layer, e.key)))
        .collect();
    added.sort_by_key(|e| e.registration);
    for entry in added {
        if let Some(reference) = entry.reference
            && let Some(at) = nodes
                .iter()
                .position(|&key| key == (entry.layer, Key::Object(reference.object)))
        {
            nodes.insert(
                at + usize::from(!reference.before),
                (entry.layer, entry.key),
            );
        } else {
            nodes.push((entry.layer, entry.key));
        }
    }
}

#[derive(Default)]
pub(super) struct Order {
    nodes: Vec<(u8, Key)>,
    indices: Vec<usize>,
}
impl Order {
    /// 每次先摘已注销节点，再按真实图形创建顺序插入；引用对象不存在时按普通尾插处理。
    pub(super) fn sort(&mut self, entries: &[Entry]) -> Vec<usize> {
        // 同一批唯一节点保持输入顺序时，直接沿上一帧的队列按新纵深稳定排序。
        // 逐个核对层和完整身份，新增、移除、换层或输入重排仍走下方的引用登记。
        if self.indices.len() == entries.len()
            && self.nodes.len() == entries.len()
            && self.indices.iter().zip(&self.nodes).all(|(&i, &key)| {
                (entries[i].layer, entries[i].key) == key
            })
        {
            self.indices.sort_by_key(|&i| (entries[i].layer, entries[i].depth));
            for (key, &i) in self.nodes.iter_mut().zip(&self.indices) {
                *key = (entries[i].layer, entries[i].key);
            }
            return self.indices.clone();
        }
        crate::global::draw::ChangeDrawLayer(&mut self.nodes, entries);
        let positions: BTreeMap<_, _> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, &key)| (key, i))
            .collect();
        let mut sorted: Vec<_> = (0..entries.len()).collect();
        sorted.sort_by_key(|&i| {
            let e = &entries[i];
            (e.layer, e.depth, positions[&(e.layer, e.key)])
        });
        self.nodes = sorted
            .iter()
            .map(|&i| (entries[i].layer, entries[i].key))
            .collect();
        self.indices.clear();
        if positions.len() == entries.len() {
            self.indices.extend_from_slice(&sorted);
        }
        sorted
    }
}

/// 两次命中分别插入目标前后；移动改变纵深，移除目标后仍保留最后稳定次序。
#[cfg(test)]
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
#[cfg(test)]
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
#[cfg(test)]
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
