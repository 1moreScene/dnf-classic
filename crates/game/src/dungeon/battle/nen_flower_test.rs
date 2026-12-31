impl Monster {
    /// 测试只读 +3050，不在测试里给投射物填充伤害或强制指定受体。
    pub(super) fn nen_test_charge(&self) -> i32 {
        self.nen_flower.as_ref().map_or(0, |f| f.charge)
    }
}
