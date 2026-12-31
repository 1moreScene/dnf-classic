impl Registry {
    /// 在首帧出界销毁前捕获真实发射物编号。
    pub(super) fn record_projectile(&mut self, index: u32) {
        self.emitted.push(index);
    }
}
