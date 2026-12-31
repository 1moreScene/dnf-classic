impl Monster {
    /// 记录当前请求和替换状态，便于逐个核对实际命中的攻击槽。
    fn record_attack_entry(&mut self, requested: State, state: State, now: i32) {
        // 7EC904、7EDD57 在 +238 内将提交的原槽改为专用状态，保留实际接受的两端。
        if let State::Attack(i)=requested && state!=requested && self.audit_attack_entries.is_some() {
            self.audit_replaced_entries.entry(self.data.skills[i].index).or_insert_with(||(now,format!("{state:?}")));
        }
        if let State::Attack(i) = state && let Some(log) = &mut self.audit_attack_entries {
            log.entry(self.data.skills[i].index).or_insert(now);
        }
    }
}
