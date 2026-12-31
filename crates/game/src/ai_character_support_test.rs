impl Controller {
    /// 测试从冷却表读取每条 KEY 的实际启动时间，包含 select 和导入，不干预脚本选择。
    pub(crate) fn key_use_times(&self) -> &[Option<i32>] {
        &self.started
    }
}
