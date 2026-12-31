impl Monster {
    /// 4BE410 先检查反应和霸体，再由 4C1E82 决定受击动作。只有目标控制端抽取受击序号。
    pub(super) fn react(
        &mut self, attack: &AttackInfo, direction: MovementDirection,
        rigidity: i32, counter: bool, character: bool, now: i32,
    ) -> Result<()> {
        self.react_with_body(None, attack, direction, rigidity, counter, character, now)
    }
}
