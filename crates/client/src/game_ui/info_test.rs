impl InfoPage {
    /// 测试只检查真正提交给绘制器的行，避免另建套装状态报告。
    pub(in crate::game_ui) fn lines(&self) -> impl Iterator<Item = (&str, u32)> {
        self.entries.iter().map(|e| (e.text.as_str(), e.color))
    }
}
