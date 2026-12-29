//! 在真实技能环和独立快捷键上重放多点手势。只有输入设备在这里构造，技能允许条件仍由角色刷新。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

pub(crate) struct Fingers {
    pad: Pad,
    pub(crate) stick: Option<StickDirection>,
    keys: BindingInputContext,
    direct: bool,
    group: usize,
    layout: Layout,
}

impl Fingers {
    /// 两侧朝向使用不同的触控布局，检查直按与划动两条路径。
    pub(crate) fn new(direct: bool) -> Self {
        Self::for_job(direct, 2)
    }

    /// 按实际角色职业选择触屏布局，沿用同一套手势和按键采样。
    pub(crate) fn for_job(direct: bool, job: u8) -> Self {
        let mut layout = layout(Mode::Battle(job));
        layout.center = [112, 368];
        let mut pad = Pad::default();
        pad.layout(Some(layout));
        Self {
            pad,
            stick: None,
            keys: Default::default(),
            direct,
            group: if direct { ring::WHEELS } else { 2 },
            layout,
        }
    }

    /// 与战斗场景相同的技能、库存与禁用原因，指向实际可操作的快捷栏。
    pub(crate) fn sync(&mut self, p: &mut PlayerCharacter, id: i32) {
        let slot = dnf_protocol::skill::QUICK_SLOTS[if self.direct { 0 } else { 8 }];
        let entries = &mut p.runtime.skill_input.entries;
        let current = entries.iter().position(|v| *v == Some(id)).unwrap();
        entries.swap(current, slot.into());
        let mut geometry = [[0; 3]; ring::GROUPS];
        geometry[self.group] = [300, 220, 100];
        self.pad
            .rings
            .sync(p, true, std::array::from_fn(|i| i as u8), geometry);
    }

    /// 用不同触点分别保留技能、摇杆、攻击三者的所有权。
    pub(crate) fn skill(&mut self, down: bool, cancel: bool) {
        if down {
            assert!(self.pad.event(7, Started, Some([300, 220])));
            if !self.direct {
                assert!(self.pad.event(7, Moved, Some([300, 185])));
            }
        } else {
            let end = if self.direct { [300, 220] } else { [300, 185] };
            assert!(self.pad.event(
                7,
                if cancel { Cancelled } else { Ended },
                (!cancel).then_some(end)
            ));
        }
    }

    /// 角色只能收到触控系统实际采样到的方向和按键。
    pub(crate) fn sample(
        &mut self,
        p: &PlayerCharacter,
        stick: Option<i32>,
        attack: Option<bool>,
    ) -> &mut BindingInputContext {
        if let Some(delta) = stick {
            let center = self.layout.center;
            if delta == 0 {
                assert!(self.pad.event(8, Ended, None));
            } else {
                assert!(self.pad.event(8, Started, Some(center)));
                assert!(
                    self.pad
                        .event(8, Moved, Some([center[0] + delta, center[1]]))
                );
            }
        }
        if let Some(down) = attack {
            assert!(self.pad.event(
                9,
                if down { Started } else { Ended },
                Some(self.layout.buttons[0])
            ));
        }
        let mut input = self.pad.sample();
        self.stick = input.stick;
        input.bind(&mut self.keys, &p.skill_environment.bindings);
        &mut self.keys
    }
}
