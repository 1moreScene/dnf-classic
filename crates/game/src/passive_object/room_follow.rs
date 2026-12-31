//! 5504B0、550997、550FA9。房间移交先按直接来源选出实例，再按随行方式在新场景放置。
use super::*;

/// 55135C 第二项指向 55100B。其他随行方式在各自的角色、召唤物入口处理。
#[derive(Clone, Copy)]
pub(super) enum RoomFollow {
    CreatorPosition = 2,
}

impl ObjectWorld {
    /// 550997 比较直接来源和随行方式。只有已登记且仍存活的物件参与移交。
    pub(crate) fn prepare_room_followers(&mut self) {
        self.room_followers.clear();
        for o in self
            .instances
            .iter()
            .filter(|o| !o.dead && o.getParent() == self.owner.map(Key::Character))
        {
            o.register_rose_followers(&mut self.room_followers);
        }
    }

    /// 离开副本时不向下次入场移交尚在旧图的实例。
    pub(crate) fn cancel_room_followers(&mut self) {
        self.room_followers.clear();
    }

    /// 551125 调 +BC(200, -1, 3) 搜索合法位置。落点失败仍按 551149 安装原坐标。
    /// 新地图普通实例尚未登记，只有随行物件需要逐个校正。
    pub(crate) fn place_followers(&mut self, map: &crate::world::CNRDMap) {
        for o in &mut self.instances {
            let [x, y, z] = o.position();
            if let Some([a, b]) = crate::global::motion::SimpleMoveToNearMovablePos([x, y], 200, |a, b| {
                o.can_move_to([a, b, z], Some(map), &[], &mut None)
            }) {
                o.motion.position = [a as f32, b as f32, z as f32];
            }
        }
    }

    /// 550C45、550C7F 移交原实例，不重建技能或发出第二次 15。角色物件表在新房间先于普通物件安装，
    /// 后续创建由 allocate_id 同时避开已占本地编号和已发布的网络编号。
    pub(crate) fn reset_with_followers(&mut self, owner: Identity, point: [i32; 2]) {
        if self.room_followers.is_empty() {
            self.reset_for_room();
            return;
        }
        let mut keep = Vec::new();
        let mut published = std::collections::BTreeSet::new();
        for mut o in self.instances.extract_if(.., |o| {
            !o.dead
                && o.getParent() == self.owner.map(Key::Character)
                && self.room_followers.contains_key(&o.id)
        }) {
            match self.room_followers[&o.id] {
                RoomFollow::CreatorPosition => {
                    // 55100B、551034 对定点 OBJ 取新来源 XY，保留原 Z。
                    for (axis, v) in point.into_iter().enumerate() {
                        o.motion.position[axis] = v as f32;
                    }
                }
            }
            o.reset_rose_path();
            o.owner = Some(owner);
            o.master = Some(Key::Character(owner));
            if let Some(id) = o.peer_id
                && self.published.contains(&id)
            {
                published.insert(id);
            }
            keep.push(o);
        }
        self.reset_for_room();
        self.instances = keep;
        self.published = published;
    }
}
