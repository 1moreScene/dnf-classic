impl Program {
    /// 保留已编译触发器、受体、行为组和换招次序。供逐槽核查使用，区分自身换招和命令其他对象。
    pub(crate) fn attack_edges(&self) -> Vec<serde_json::Value> {
        let mut edges = Vec::new();
        for (t, trigger) in self.triggers.iter().enumerate() {
            for step in &trigger.steps {
                let Step::Behavior(selector, choices) = step else {continue};
                for &b in choices {
                    let Some(row) = self.behaviors.get(b) else {continue};
                    for (offset, command) in row.iter().enumerate() {
                        if !matches!(command, Command::AttackAction(..) | Command::Message(_) | Command::ChangeActionFile(..) | Command::Trigger(..)
                            | Command::SetAction(ActionTarget::Custom(_))
                            | Command::AtEnd(ActionTarget::Custom(_))
                            | Command::SelectCustom(_) | Command::RandomCustom(_)) {continue;}
                        edges.push(serde_json::json!({
                            "trigger":t, "behavior":b, "offset":offset,
                            "event":format!("{:?}",trigger.event), "frames":trigger.frames,
                            "limit":trigger.limit, "disabled":trigger.disabled,
                            "tests":format!("{:?}", trigger.tests), "steps":format!("{:?}", trigger.steps),
                            "selector":format!("{selector:?}"), "command":format!("{command:?}")
                        }));
                    }
                }
            }
        }
        edges
    }

    /// AEB490 允许以无 ATK 的动作收招。只保留本体能切到的攻击下标，忽略命令其他对象的切招。
    pub(crate) fn attack_successor(&self, index: usize) -> bool {
        self.triggers.iter().flat_map(|t| &t.steps).any(|step| {
            let Step::Behavior(Selector::Me, choices) = step else {
                return false;
            };
            choices
                .iter()
                .filter_map(|&i| self.behaviors.get(i))
                .flatten()
                .any(|c| matches!(c, Command::AttackAction(n, _) if n.contains(index as i32)))
        })
    }
}
