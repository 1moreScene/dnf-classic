//! 非战斗触点先确定用途，再交给原有的窗口、滚动条和物品事件。
use crate::{
    cursor::CursorAction,
    font::Font,
    game_ui::item_info::ItemHover,
    scene::{Action, EventKind, Scene},
};
use anyhow::Result;
use crate::window::TouchPhase;

// 移动端触控设计的逻辑像素、停留时间与连续轻点间隔。
const SLOP: i64 = 7;
const HOLD_MS: u64 = 380;
const DOUBLE_MS: u64 = 325;

#[derive(Clone, Default)]
pub(crate) struct Gesture {
    active: Option<Contact>,
    tap: Option<(Subject, u64)>,
    skill: Option<(i32, i32, i32)>,
    learning: Option<Key>,
}

/// 控件序号会随页面重建而变化，使用窗口代际和控件名跟踪原内容区。
#[derive(Clone, PartialEq, Eq)]
struct Key {
    generation: Option<u64>,
    name: String,
}

#[derive(Clone)]
struct Subject {
    owner: Key,
    item: ItemHover,
    quick: bool,
    safe: bool,
}

#[derive(Clone)]
struct Contact {
    start: [i32; 2],
    time: u64,
    hit: Option<Key>,
    subject: Option<Subject>,
    scroll: Option<(Key, i32)>,
    mode: Mode,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Native,
    Pending,
    Scroll,
    Browse,
    Drag,
    Cancelled,
}

impl Scene {
    /// 只在按下或找回捕获时查询控件，不缓存可能失效的序号。
    fn gesture_key(&self, index: usize) -> Key {
        Key {
            generation: self.control_window(index).map(|i| self.control_windows[i].generation),
            name: self.document.controls[index].name.clone(),
        }
    }

    /// 优先使用整块滚动区；独立列表及未登记区的滚动条仍可接收手势。
    fn gesture_scroll(&self, point: [i32; 2]) -> Option<usize> {
        self.scroll_region_at(point).or_else(|| {
            let hit = self.hit_record_at(point)?;
            self.list_config(hit.control).is_some().then_some(hit.control)
        })
    }

    /// 底栏、物品栏及仓库允许浏览；商店选择、邮件附件等仍交给原有处理器。
    fn subject(&self) -> Option<(usize, Subject)> {
        let (index, item, safe) = self.touch_item()?;
        let owner = self.gesture_key(index);
        let a = item.address();
        let quick = owner.generation.is_none() && a.space == 0 && (3..=8).contains(&a.slot);
        if !quick && !owner.name.starts_with("game-window:inventory:")
            && !owner.name.starts_with("game-window:storage:")
        {
            return None;
        }
        Some((index, Subject { owner, item, quick, safe }))
    }

    /// 在停留期内复核物品正文和窗口代际，期间换位、扣减或窗口切换均取消。
    fn same_subject(&self, previous: &Subject) -> Option<usize> {
        let (index, current) = self.subject()?;
        (previous.owner == current.owner && previous.item.same_item(&current.item)).then_some(index)
    }

    /// 使用场景时钟，静止不动时也能进入拖动并显示浮动图标。
    pub(crate) fn tick_gesture(&mut self, font: &mut Font) -> Result<()> {
        let Some(active) = self.gesture.active.as_ref() else { return Ok(()) };
        if active.mode != Mode::Pending || self.elapsed_ms.saturating_sub(active.time) < HOLD_MS {
            return Ok(());
        }
        let Some(subject) = active.subject.as_ref() else { return Ok(()) };
        if subject.item.address().id == 0 || self.cursor_action != CursorAction::Normal {
            return Ok(());
        }
        let drag = !subject.quick && self.same_subject(subject).is_some();
        self.gesture.tap = None;
        self.gesture.active.as_mut().unwrap().mode = if drag { Mode::Drag } else { Mode::Cancelled };
        if drag {
            self.mouse(true, font)?;
        }
        Ok(())
    }

    /// 点击只打开详情。底栏短按、同件双击、选孔暂放分别沿用现有事件。
    fn gesture_tap(&mut self, subject: &Subject) {
        let last = self.gesture.tap.take();
        let Some(owner) = self.same_subject(subject) else { return };
        let source = subject.item.address();
        if source.id == 0 { return }
        if subject.quick {
            self.emit(owner, EventKind::TouchQuickItem(source));
            self.pointer = None;
        } else if let Some(destination) = self.items.touch_hole {
            if source.space == 0 {
                self.emit(owner, EventKind::ItemDropped { source, destination });
            }
        } else if subject.safe && last.is_some_and(|(other, at)| {
            self.elapsed_ms.saturating_sub(at) <= DOUBLE_MS
                && other.owner == subject.owner && other.item.same_item(&subject.item)
        }) {
            self.emit(owner, EventKind::ItemRightClicked(source));
        } else {
            if self.items.touch_bag == Some(owner) {
                self.emit(owner, EventKind::ItemInspected(source));
            }
            self.gesture.tap = Some((subject.clone(), self.elapsed_ms));
        }
    }

    /// 未决手势只判定一次方向；锁定后滑出内容区也不会转交其他窗口。
    fn gesture_move(&mut self, active: &mut Contact, point: [i32; 2], font: &mut Font) -> Result<()> {
        let dx = i64::from(point[0]) - i64::from(active.start[0]);
        let dy = i64::from(point[1]) - i64::from(active.start[1]);
        if active.mode == Mode::Pending && dx.abs().max(dy.abs()) > SLOP {
            self.gesture.tap = None;
            active.mode = if dx.abs() * 100 > dy.abs() * 135 {
                if self.cursor_action == CursorAction::Normal && self.items.touch_hole.is_none()
                    && active.subject.as_ref().is_some_and(|s| !s.quick)
                { Mode::Browse } else { Mode::Cancelled }
            } else if active.scroll.is_some() {
                Mode::Scroll
            } else {
                Mode::Cancelled
            };
        }
        match active.mode {
            Mode::Scroll => {
                let (key, start) = active.scroll.as_ref().unwrap();
                if let Some(index) = self.gesture_scroll(active.start)
                    && self.gesture_key(index) == *key
                {
                    let step = if key.name.ends_with("-scroll") && key.name.starts_with("inventory:")
                        && key.name != "inventory:detail-scroll" { 30 } else { 16 };
                    let rows = 1 + (dy.abs() - SLOP - 1).max(0) / step;
                    self.scroll_to(index, start.saturating_sub((dy.signum() * rows) as i32))?;
                } else {
                    active.mode = Mode::Cancelled;
                }
            }
            Mode::Browse => {
                self.pointer_move(Some(point), font)?;
                if let Some((owner, current)) = self.subject()
                    && Some(owner) == self.items.touch_bag
                    && current.item.address().id != 0
                    && active.subject.as_ref().is_some_and(|s| s.owner == current.owner
                        && !s.item.same_item(&current.item))
                {
                    self.emit(owner, EventKind::ItemInspected(current.item.address()));
                    active.subject = Some(current);
                }
            }
            Mode::Native => {
                let point = self.contact.as_mut().map_or(point, |contact| contact.point(point));
                self.pointer_move(Some(point), font)?;
            }
            Mode::Drag => self.pointer_move(Some(point), font)?,
            _ => {}
        }
        Ok(())
    }
}

/// 主触点只由最初接收它的控件释放。系统取消不合成任何点击。
pub(super) fn pointer(
    finger: &mut Option<u64>, scene: &mut Scene, font: &mut Font,
    id: u64, phase: TouchPhase, pos: Option<[i32; 2]>,
) -> Result<bool> {
    if phase == TouchPhase::Started {
        let Some(start) = pos.filter(|_| finger.is_none() && scene.window_focused) else { return Ok(false) };
        if let Some((skill, top)) = scene.touch_skill_region(start) {
            scene.gesture.skill = Some((skill, top, start[1]));
            scene.gesture.tap = None;
            *finger = Some(id);
            return Ok(true);
        }
        scene.pointer_move(Some(start), font)?;
        let subject = scene.subject().map(|(_, s)| s);
        let scroll = scene.gesture_scroll(start).map(|i| (scene.gesture_key(i), scene.scroll_value(i)));
        let hit = scene.hit_record_at(start);
        let learning = hit.as_ref().is_some_and(|h| scene.learning_previews.contains_key(&h.control));
        if !learning {
            scene.gesture.learning = None;
        }
        let native = (subject.is_none() && scroll.is_none() && !learning)
            || hit.as_ref().is_some_and(|h| matches!(h.action, Action::Edit | Action::WindowTitle));
        // 技能和物品格松手后仍依赖指针位置显示说明，不套用普通按钮的抬手清理。
        if native && !hit.as_ref().is_some_and(|h| matches!(h.action, Action::SkillSlot | Action::ItemSlot)) {
            scene.contact = Some(super::Contact::Tap(start));
        }
        if subject.is_none() { scene.gesture.tap = None; }
        let active = Contact {
            start, time: scene.elapsed_ms, hit: hit.map(|h| scene.gesture_key(h.control)),
            subject, scroll, mode: if native { Mode::Native } else { Mode::Pending },
        };
        if native { scene.mouse(true, font)?; }
        scene.gesture.active = Some(active);
        *finger = Some(id);
        return Ok(true);
    }
    if *finger != Some(id) { return Ok(false) }
    if phase != TouchPhase::Moved { *finger = None; }
    if let Some((skill, top, start)) = scene.gesture.skill {
        if phase != TouchPhase::Cancelled && let Some([_,y]) = pos {
            scene.scroll_skill_info(skill, top.saturating_add(start.saturating_sub(y)/13));
        }
        if phase != TouchPhase::Moved {scene.gesture.skill=None;}
        return Ok(true);
    }
    if phase != TouchPhase::Cancelled && pos.is_some() { scene.tick_gesture(font)?; }
    let Some(mut active) = scene.gesture.active.take() else { return Ok(true) };
    let Some(end) = pos.filter(|_| phase != TouchPhase::Cancelled && scene.window_focused) else {
        scene.gesture.tap = None;
        scene.contact = None;
        scene.pointer_move(None, font)?;
        if matches!(active.mode, Mode::Native | Mode::Drag) { scene.mouse(false, font)?; }
        return Ok(true);
    };
    scene.gesture_move(&mut active, end, font)?;
    if phase == TouchPhase::Moved {
        scene.gesture.active = Some(active);
    } else if matches!(active.mode, Mode::Native | Mode::Drag) {
        scene.mouse(false, font)?;
        if scene.contact.is_some() {
            scene.contact = Some(super::Contact::Released);
        }
    } else if active.mode == Mode::Pending {
        scene.pointer_move(Some(end), font)?;
        if let Some(subject) = active.subject.as_ref()
            && scene.cursor_action == CursorAction::Normal
        {
            scene.gesture_tap(subject);
        } else if active.hit == scene.hit_record_at(end).map(|h| scene.gesture_key(h.control))
            && active.subject.as_ref().is_none_or(|s| scene.same_subject(s).is_some())
        {
            // 技能学习行先展示下一级属性，再次点击同一行才进入原确认流程。
            if let Some(hit) = scene.hit_record_at(end)
                && scene.learning_previews.contains_key(&hit.control)
                && active.hit != scene.gesture.learning
            {
                scene.gesture.learning = active.hit;
                return Ok(true);
            }
            scene.gesture.learning = None;
            scene.mouse(true, font)?;
            scene.mouse(false, font)?;
        }
    }
    Ok(true)
}
