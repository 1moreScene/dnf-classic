impl Monster {
    /// 回归读取实际初始化后的三个原字段，不由测试再次执行技能列换算。
    pub(super) fn doll_parameters(&self)->Option<[i32;3]> {
        self.doll.configuration.as_ref().map(|c|[c.lifetime,c.radius,c.defense])
    }
}
