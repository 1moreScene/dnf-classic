impl RoomCombat {
    /// 单人地图用例先站到所有门外，再进入目标矩形，推进到命令提交帧。
    pub(super) fn walk_to_gate(&mut self, gates: &[PathGate], at: [i32; 2]) -> Option<MoveMap> {
        let outside = [i32::MIN; 2];
        self.gate_request(gates, [Some(outside), None, None, None], outside, 0);
        (1..=3).find_map(|now| self.gate_request(gates, [Some(at), None, None, None], at, now))
    }
}
