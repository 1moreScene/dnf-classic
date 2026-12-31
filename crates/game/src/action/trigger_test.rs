impl TriggerOverrides {
    /// 仅供分支回放提供进入动作前的开关，越界的动作和触发器仍由 enabled 拒绝。
    pub(crate) fn probe_attack(&mut self, slot: usize, trigger: usize, on: bool) {
        self.switches.insert((TriggerAction::Attack(slot), trigger), on);
    }
}

impl FrameTriggers {
    /// 仅在测试中以单帧驱动不含时钟和高度条件的动作。
    pub(crate) fn enter(
        &self,
        changes: &mut TriggerOverrides,
        facing: &mut dnf_pvf::monster::additional::Facing,
        current: TriggerAction,
        frame: usize,
    ) {
        self.dispatch(
            changes,
            facing,
            current,
            Event::Frame(frame),
            frame as i32,
            0,
            0,
            0.,
        );
    }
}
