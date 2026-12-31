impl CommonSkills {
    /// 78AF1A、4770B0 直接附加一个限时能力变化，不经过施法准备和头顶图标。
    pub(crate) fn timed_change(&mut self, skill: i32, now: i32, duration: i32, change: ChangeStatus) {
        self.timed_changes(skill, now, duration, vec![change]);
    }
}
