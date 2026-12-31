impl Monster {
    /// 只有提交的攻击槽未被动作入口替换才计入周期选招。
    fn record_selected_attack(&mut self, slot: usize) {
        if self.state == State::Attack(slot) {
            self.ai_events.periodic_attack = Some(self.data.skills[slot].index);
        }
    }
}
