impl Target {
    /// 5D0310 按 32 位有符号乘法、除法计算增量。同一击未激活的增伤不反作用于自身。
    pub(super) fn damage(&self, value: i32) -> i32 {
        self.adjust_damage(value, std::iter::empty())
    }

    /// 回放单次 5D06E8 受阻，不改变此前已登记的状态九和增伤。
    pub(super) fn stop_pull(&mut self) {
        for b in &mut self.web {
            b.pull = false;
        }
    }

    /// 无地图的原指令样本沿用相同的受体循环。
    pub(super) fn advance(
        &mut self,
        now: i32,
        position: [i32; 3],
        alive: bool,
        fall: bool,
        held: bool,
        bound: bool,
    ) -> Option<[i32; 2]> {
        self.advance_checked(now, position, alive, fall, held, bound, |_| true)
    }
}
