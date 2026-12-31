impl Training {
    /// 离屏检查覆盖全部真实下拉项及其模型，而非另建测试用怪物表。
    pub(crate) fn target_rows(&self) -> Vec<(u16, u8, String)> {
        self.targets
            .iter()
            .map(|t| (t.id, t.kind, t.name.clone()))
            .collect()
    }
}
