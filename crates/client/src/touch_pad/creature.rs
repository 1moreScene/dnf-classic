//! 宠物技能触点。只映射逻辑键 7，技能判定、MP 和发包仍在副本控制席。
use super::{Mode, Pad, TouchPhase, hit};

#[derive(Clone, Copy)]
pub(crate) struct CreatureKey {
    pub uid: u32,
    pub species: u32,
    pub ready: bool,
    pub charge: Option<(i32, i32)>,
}

#[derive(Clone, Copy)]
pub(super) struct Button {
    pub key: CreatureKey,
    pub circle: [i32; 3],
    pub finger: Option<u64>,
    start: [i32; 2],
    pending: bool,
}

impl Pad {
    /// 临时指令和受身提示优先。保留相同实例的按住状态，不把旧触点转移给下一只宠物。
    pub(crate) fn sync_creature(&mut self, key: Option<CreatureKey>) {
        let Some(key) = key.filter(|_| {
            !self.blocked
                && !self.editing()
                && self
                    .layout
                    .is_some_and(|l| matches!(l.mode, Mode::Battle(_)))
        }) else {
            self.creature = None;
            return;
        };
        let free = |[x, y, d]: [i32; 3]| {
            self.context
                .commands
                .iter()
                .flatten()
                .map(|(_, c)| *c)
                .chain(self.context.recovery.iter().map(|p| p.circle))
                .all(|[u, v, w]| (x - u).pow(2) + (y - v).pow(2) >= ((w + d) / 2 + 3).pow(2))
        };
        if let Some(b) = &mut self.creature
            && b.key.uid == key.uid
            && b.key.species == key.species
            && free(b.circle)
        {
            b.key = key;
            return;
        }
        self.creature = self.geo.creature_circle(free).map(|circle| Button {
            key,
            circle,
            finger: None,
            start: [0, 0],
            pending: false,
        });
    }
}

impl Button {
    /// 业务窗口覆盖起点时撤销尚未采样的轻点，模态窗口同时撤销长按。
    pub(super) fn restrict(&mut self, blocked: bool, covered: &impl Fn([i32; 2]) -> bool) {
        if (self.pending || self.finger.is_some()) && (blocked || covered(self.start)) {
            self.pending = false;
            self.finger = None;
        }
    }

    /// 短按只保留一个按下沿。未就绪时落指不会在冷却结束后自动触发。
    pub(super) fn event(&mut self, id: u64, phase: TouchPhase, point: Option<[i32; 2]>) -> bool {
        if self.finger == Some(id) {
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.finger = None;
                if phase == TouchPhase::Cancelled {
                    self.pending = false;
                }
            }
            return true;
        }
        let [x, y, d] = self.circle;
        if let (TouchPhase::Started, Some(p)) = (phase, point)
            && hit(p, [x, y], d)
        {
            if self.finger.is_none() {
                self.finger = Some(id);
                self.start = p;
                self.pending = self.key.ready;
            }
            return true;
        }
        false
    }

    /// 消费一次已就绪的按下沿，避免长按跨过下一轮蓄力时重复触发。
    pub(super) fn sample(&mut self) -> bool {
        std::mem::take(&mut self.pending) && self.key.ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch_pad::{Layout, Settings, editor};
    use crate::window::TouchPhase::{Cancelled, Ended, Started};
    use dnf_game::{
        character::input::{CharacterInputBindings, LogicalKey},
        input::BindingInputContext,
    };

    /// 摇杆和宠物键各自捕获，验证短按、按住、系统取消、遮挡、换宠以及账号改键。
    #[test]
    fn creature_touch_and_layout() {
        let mut pad = Pad::default();
        for (width, scale) in [(854, 100), (1043, 135), (1067, 70)] {
            let mut settings = Settings::default();
            settings.controls[2][2] = scale;
            settings.controls[3][2] = scale;
            let left = -(width - 640) / 2;
            pad.geo = settings.positions(left, left + width);
            pad.geo.fit();
            pad.layout(Some(Layout::placed(Mode::Battle(0), &pad.geo)));
            let mut key = CreatureKey {
                uid: 1,
                species: 16,
                ready: true,
                charge: None,
            };
            pad.sync_creature(Some(key));
            let [x, y, d] = pad.creature.unwrap().circle;
            assert!(x - d / 2 >= left && x + d / 2 <= left + width);
            let [l, t, r, b] = editor::ITEM_BOUNDS;
            assert!(!hit([x.clamp(l, r), y.clamp(t, b)], [x, y], d));
            for [cx, cy, cd] in pad.geo.circles {
                assert!(cd <= 0 || !hit([cx, cy], [x, y], d + cd));
            }
            let p = Some([x, y]);
            let [sx, sy] = pad.geo.at(0);
            assert!(pad.event(1, Started, Some([sx + pad.geo.size(0) / 4, sy])));
            assert!(pad.event(2, Started, p));
            assert!(pad.event(2, Ended, p));
            let mut input = pad.sample();
            assert!(input.stick.is_some() && input.creature);
            let mut context = BindingInputContext::default();
            let mut map = dnf_protocol::options::KeyMap::default();
            map.0[8] = 55;
            let mut bindings = CharacterInputBindings::configured(&map, true);
            input.bind(&mut context, &bindings);
            assert!(
                bindings
                    .pressed_keys(&context)
                    .contains(&(LogicalKey::Creature as i32))
            );
            assert!(!pad.sample().creature);
            assert!(pad.event(1, Ended, None));
            assert!(pad.event(2, Started, p));
            assert!(pad.sample().creature);
            assert!(!pad.sample().creature);
            assert!(pad.event(2, Ended, p));
            pad.event(3, Started, p);
            pad.event(3, Cancelled, None);
            assert!(!pad.sample().creature);
            pad.event(4, Started, p);
            pad.restrict(false, |pt| Some(pt) == p);
            assert!(!pad.sample().creature);
            pad.event(5, Started, p);
            key.uid += 1;
            pad.sync_creature(Some(key));
            assert!(!pad.sample().creature);
            key.ready = false;
            pad.sync_creature(Some(key));
            pad.event(6, Started, p);
            key.ready = true;
            pad.sync_creature(Some(key));
            assert!(!pad.sample().creature);
            pad.event(6, Ended, p);
            pad.event(7, Started, p);
            pad.restrict(true, |_| false);
            pad.sync_creature(Some(key));
            assert!(pad.creature.is_none() && !pad.sample().creature);
            pad.layout(None);
        }
    }
}
