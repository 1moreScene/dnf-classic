impl Numbers {
    /// 回放读取真正送到 Combo.img 的字形和伤害，不能用 HP 差反推白字是否显示。
    pub(crate) fn displayed_hits(&self) -> Vec<(i32, i32)> {
        self.active.iter().map(|(n, _, _)| (n.base(), n.value)).collect()
    }
}
