//! 慢端尚未运行生成帧时，保留本波已登记怪物的控制端快照。
use dnf_protocol::{
    peer::{MotionPacket, ObjectMessage},
    warroom::Spawn,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(in crate::dungeon) struct Pending {
    // 只有通知 91 的未生成行可用。每行至多一条运动、状态、生命和魔力，按最近的接收顺序排列。
    rows: BTreeMap<u16, Vec<ObjectMessage>>,
}

impl Pending {
    /// 91 替换整个生成表，上一波的控制端数据不能挂到新对象上。
    pub(super) fn begin(&mut self, rows: &[Spawn]) {
        self.rows = rows.iter().map(|row| (row.uid, Vec::new())).collect();
    }

    /// 交接控制权后保留待生成 UID，只移除旧控制端发来的基准。
    pub(super) fn discard_owner(&mut self) {
        for messages in self.rows.values_mut() {
            messages.clear();
        }
    }

    /// 对尚未生成的 211h 地图怪物继续用上一条完整运动解码 04h 增量。
    pub(in crate::dungeon) fn motion(&self, [network, uid]: [u16; 2]) -> Option<MotionPacket> {
        if network != 0x211 {
            return None;
        }
        self.rows.get(&uid)?.iter().find_map(|p| match p {
            ObjectMessage::Motion(value) => Some(*value),
            _ => None,
        })
    }

    /// 只合并绝对状态。离散命中、物件创建和控制权命令仍走即时校验。
    pub(in crate::dungeon) fn defer(&mut self, packet: ObjectMessage) -> Option<ObjectMessage> {
        let [network, uid] = packet.identity();
        if network == 0x211
            && matches!(
                packet,
                ObjectMessage::Motion(_)
                    | ObjectMessage::State(_)
                    | ObjectMessage::Hp(_)
                    | ObjectMessage::Mp(_)
            )
            && let Some(messages) = self.rows.get_mut(&uid)
        {
            messages.retain(|old| std::mem::discriminant(old) != std::mem::discriminant(&packet));
            messages.push(packet);
            return None;
        }
        Some(packet)
    }

    /// 实际生成后交给公共对象处理。38 先到则仅移除该行，禁止生成幽灵怪物。
    pub(in crate::dungeon) fn take(&mut self, uid: u16) -> Vec<ObjectMessage> {
        self.rows.remove(&uid).unwrap_or_default()
    }
}
