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
/// A1340 将绘制队列更新为本帧的对象和图层。新增或换层的对象可指定在同层参照物之前或之后绘制。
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

#[cfg(test)]
include!("draw_order_test.rs");
