//! 触控提示跟随角色当前可用动作，落指时固定用途，状态改变不能把旧触点转给新技能。
use dnf_game::global::skill::GetSkill;
use super::{Geometry, Input, Mode, Pad, Scene, TouchPhase, hit, ring};
use dnf_game::jobs::player::{ContextCommand, ContextSkills, PlayerCharacter};
use serde_json::json;
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct Prompt {
    pub id: i32,
    pub icon: Rc<(String, i32)>,
    pub circle: [i32; 3],
    pub since: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Skill(i32),
    Command(usize),
}

#[derive(Clone, Copy)]
struct Press {
    finger: u64,
    start: [i32; 2],
    target: Target,
    fresh: bool,
    released: bool,
}

#[derive(Clone, Copy)]
enum Attack {
    // 一次落指只选择一种动作，已提交的普攻不能再由同一手指触发强制后跳。
    Choosing { start: u64 },
    Normal,
    Swiped,
}

#[derive(Clone, Default)]
pub(super) struct Context {
    pub recovery: Option<Prompt>,
    pub airborne: Option<Prompt>,
    pub back_step: Option<Prompt>,
    pub commands: Option<[(ContextCommand, [i32; 3]); 2]>,
    pub now: u64,
    press: Option<Press>,
    attack: Option<Attack>,
}

/// 显示和命中只用同一个坐标。图标来自已学技能，换位或角色移动时保留提示动画的时钟。
fn update(
    prompt: &mut Option<Prompt>,
    id: Option<i32>,
    circle: [i32; 3],
    player: &PlayerCharacter,
    now: u64,
) {
    let Some(skill) = id.and_then(|id| GetSkill(&player.runtime.skills, id)) else {
        *prompt = None;
        return;
    };
    let Some([icon, _]) = skill.data.icons.as_ref() else {
        *prompt = None;
        return;
    };
    if let Some(previous) = prompt
        && previous.id == skill.index
        && *previous.icon == *icon
    {
        previous.circle = circle;
        return;
    }
    *prompt = Some(Prompt {
        id: skill.index,
        icon: Rc::new(icon.clone()),
        circle,
        since: now,
    });
}

impl Geometry {
    /// 角色昵称和段位上方留出空隙。贴近屏幕边缘或按钮时优先横向找空位。
    fn above_head(&self, [x, y]: [i32; 2], context: &Context) -> [i32; 3] {
        let d = self.size(2).min(self.size(1)) * 4 / 5;
        let radius = d / 2 + 4;
        let left = self.left + radius;
        let right = (self.right - radius).max(left);
        let top = self.label_top() + radius;
        let origin = [
            x.clamp(left, right),
            (y - 28 - radius).clamp(top, (super::editor::BOTTOM - radius).max(top)),
        ];
        let step = radius / 2;
        let mut closest = None;
        // 按横向及向上的距离依次查找，避免遮挡姓名或覆盖摇杆、技能环和独立技能。
        for level in 0..=6 {
            for up in 0..=level {
                for sign in [-1, 1] {
                    let cx = (origin[0] + sign * (level - up) * step).clamp(left, right);
                    let cy = (origin[1] - up * step).max(top);
                    if cy + radius > y && (cx - x).abs() < radius * 2 {
                        continue;
                    }
                    if self
                        .circles
                        .iter()
                        .chain(context.commands.iter().flatten().map(|(_, circle)| circle))
                        .any(|&[u, v, w]| w > 0 && hit([cx, cy], [u, v], d + w + 8))
                    {
                        continue;
                    }
                    let distance = (cx - origin[0]).pow(2) + (cy - origin[1]).pow(2);
                    if closest.is_none_or(|(best, _)| distance < best) {
                        closest = Some((distance, [cx, cy, d]));
                    }
                }
            }
            if closest.is_some() {
                break;
            }
        }
        closest.map_or([origin[0], origin[1], d], |(_, pos)| pos)
    }

    /// 后跳是普攻的下滑提示，不另占触点。底边或邻键空间不足时收进普攻按钮下沿。
    fn back_badge(&self) -> [i32; 3] {
        let [x, y, d] = self.circles[1];
        let badge = d / 3;
        let bottom = super::editor::BOTTOM - badge / 2;
        let mut cy = (y + d / 2 + badge / 2).min(bottom);
        while cy > y + (d - badge) / 2
            && self
                .circles
                .iter()
                .enumerate()
                .any(|(i, &[u, v, w])| i != 1 && w > 0 && hit([x, cy], [u, v], badge + w + 4))
        {
            cy -= 1;
        }
        [x, cy, badge]
    }
}

impl Pad {
    /// 仅在本机有控制权的战斗画面显示动态按键，编辑界面始终保留原始布局。
    pub(crate) fn sync_context(
        &mut self,
        scene: &Scene,
        player: &mut PlayerCharacter,
        extended: bool,
    ) {
        let Some(head) = scene.touch_head.filter(|_| {
            !self.blocked
                && !self.editing()
                && self
                    .layout
                    .is_some_and(|l| matches!(l.mode, Mode::Battle(_)))
        }) else {
            self.context = Context::default();
            return;
        };
        let skills = player.context_skills(extended);
        self.context
            .sync(player, skills, &self.geo, head, scene.elapsed_ms);
    }
}

impl Context {
    /// 视口或编辑布局变化时丢弃旧圆心，旧触点不能转交给重新排布的按钮。
    pub(super) fn reset_commands(&mut self) {
        self.commands = None;
        if self
            .press
            .is_some_and(|p| matches!(p.target, Target::Command(_)))
        {
            self.press = None;
        }
    }

    /// 只有状态机实际接受的技能才有提示，已进入受身蹲伏的手指可继续保持原键。
    pub(super) fn sync(
        &mut self,
        player: &PlayerCharacter,
        skills: ContextSkills,
        geo: &Geometry,
        head: [i32; 2],
        now: u64,
    ) {
        self.now = now;
        self.commands = skills.commands.and_then(|commands| {
            let circles = self
                .commands
                .map(|pair| pair.map(|(_, circle)| circle))
                .or_else(|| geo.command_circles())?;
            Some(std::array::from_fn(|i| (commands[i], circles[i])))
        });
        let recovery = if skills.recovery.is_some() {
            geo.above_head(head, self)
        } else {
            [0; 3]
        };
        update(&mut self.recovery, skills.recovery, recovery, player, now);
        update(
            &mut self.airborne,
            skills.airborne,
            geo.circles[2],
            player,
            now,
        );
        update(
            &mut self.back_step,
            skills.back_step,
            geo.back_badge(),
            player,
            now,
        );
        if self.press.is_some_and(|p| match p.target {
            Target::Skill(id) => {
                ![skills.recovery, skills.airborne, skills.back_step].contains(&Some(id))
            }
            Target::Command(i) => self.commands.is_none_or(|pair| !pair[i].0.enabled),
        }) {
            self.press = None;
        }
    }

    /// 普通窗口按起点撤销捕获，系统模态与编辑器清空所有等待释放的技能。
    pub(super) fn restrict(&mut self, blocked: bool, covered: &impl Fn([i32; 2]) -> bool) {
        if blocked {
            *self = Self::default();
        } else if self.press.is_some_and(|p| covered(p.start)) {
            self.press = None;
        }
    }

    /// 图标按下只接收一个手指。采样前的完整轻点仅保留一帧，跨帧按住不重发按下沿。
    pub(super) fn event(&mut self, id: u64, phase: TouchPhase, point: Option<[i32; 2]>) -> bool {
        if let Some(press) = self
            .press
            .as_mut()
            .filter(|p| !p.released && p.finger == id)
        {
            if phase == TouchPhase::Cancelled || phase == TouchPhase::Ended && !press.fresh {
                self.press = None;
            } else if phase == TouchPhase::Ended {
                press.released = true;
            }
            return true;
        }
        let (TouchPhase::Started, Some(start)) = (phase, point) else {
            return false;
        };
        let skills = [&self.recovery, &self.airborne]
            .into_iter()
            .flatten()
            .map(|p| (p.circle, Some(Target::Skill(p.id))));
        let commands = self
            .commands
            .iter()
            .flatten()
            .enumerate()
            .map(|(i, (cmd, circle))| (*circle, cmd.enabled.then_some(Target::Command(i))));
        for ([x, y, d], target) in skills.chain(commands) {
            if hit(start, [x, y], d) {
                // 灰显图标仍占住自己的区域，不得把点按传给后面的房间或在冷却结束后补发。
                let Some(target) = target else { return true };
                self.press.get_or_insert(Press {
                    finger: id,
                    start,
                    target,
                    fresh: true,
                    released: false,
                });
                return true;
            }
        }
        false
    }

    /// 没有可用后跳时，普攻仍在落指当帧送出。
    pub(super) fn start_attack(&mut self) -> bool {
        self.attack = self
            .back_step
            .as_ref()
            .map(|_| Attack::Choosing { start: self.now });
        self.attack.is_none()
    }

    /// 移动和抬手都能确认下滑。只有尚未出招的触点可以选择后跳。
    pub(super) fn attack_event(
        &mut self,
        id: u64,
        phase: TouchPhase,
        start: [i32; 2],
        point: Option<[i32; 2]>,
        size: i32,
    ) -> bool {
        let Some(attack) = self.attack else {
            return false;
        };
        if phase == TouchPhase::Cancelled {
            if matches!(attack, Attack::Swiped) && self.press.is_some_and(|p| p.finger == id) {
                self.press = None;
            }
            self.attack = None;
            return false;
        }
        if matches!(attack, Attack::Choosing { .. })
            && point.is_some_and(|p| ring::sector(start, p, size, None) == Some(2))
        {
            // 若等待期间后跳失效，也不能把已识别的下滑补发成普攻。
            self.attack = Some(Attack::Swiped);
            if let Some(prompt) = &self.back_step {
                self.press = Some(Press {
                    finger: id,
                    start,
                    target: Target::Skill(prompt.id),
                    fresh: true,
                    released: true,
                });
            }
        }
        phase == TouchPhase::Ended && matches!(self.attack.take(), Some(Attack::Choosing { .. }))
    }

    /// 布局失效或窗口盖住起点时，关闭下滑识别和短按等待。
    pub(super) fn clear_attack(&mut self) {
        self.attack = None;
    }

    /// 保留原有技能优先顺序。后跳和普攻互斥，取消后不把滑动变成普通点按。
    pub(super) fn sample(&mut self, input: &mut Input) {
        // 首次移动可能晚于数次采样。沿用技能环的选择时间，轻点则在抬手时立即确认。
        if let Some(Attack::Choosing { start }) = self.attack
            && self.now.saturating_sub(start) >= ring::HOLD_MS as u64
        {
            self.attack = Some(Attack::Normal);
        }
        if matches!(self.attack, Some(Attack::Choosing { .. } | Attack::Swiped)) {
            input.buttons[0] = false;
        }
        let Some(p) = self.press.as_mut() else {
            return;
        };
        let fresh = std::mem::take(&mut p.fresh);
        match p.target {
            Target::Skill(id) => input.context = (Some(id), fresh),
            Target::Command(i) if fresh => input.command = self.commands.map(|pair| pair[i].0),
            Target::Command(_) => {}
        }
        if p.released {
            self.press = None;
        }
    }

    /// 使用实际捕获的技能来切换按下图，不从跳跃键是否还被按住推断。
    pub(super) fn pressed(&self, prompt: &Prompt) -> bool {
        self.press
            .is_some_and(|p| p.target == Target::Skill(prompt.id) && !p.released)
    }

    /// 派生指令按图标索引区分按压，不把技能编号当成指令句柄。
    pub(super) fn command_pressed(&self, i: usize) -> bool {
        self.press
            .is_some_and(|p| p.target == Target::Command(i) && !p.released)
    }

    /// 离屏回放只记录当前提示与实际投影，不输出系统触点编号。
    pub(super) fn inspect(&self) -> serde_json::Value {
        let button = |prompt: &Option<Prompt>| {
            prompt.as_ref().map(|p| {
                json!({
                    "id":p.id, "geometry":p.circle, "pressed":self.pressed(p)
                })
            })
        };
        let commands = self.commands.map(|pair| {
            std::array::from_fn::<_, 2, _>(|i| {
                let (cmd, circle) = pair[i];
                json!({"frame":cmd.frame, "enabled":cmd.enabled, "geometry":circle,
                "pressed":self.command_pressed(i), "remaining_ms":cmd.remaining_ms})
            })
        });
        json!({"recovery":button(&self.recovery),"airborne":button(&self.airborne),
            "back_step":button(&self.back_step),"commands":commands})
    }
}

impl Input {
    /// 在物理键位仲裁之后传入触点，不写入角色快捷槽。失焦、禁用或松开时清除持续状态。
    pub(crate) fn apply_context(&mut self, player: &mut PlayerCharacter, enabled: bool) {
        let (held, pressed) = &mut self.context;
        let fresh = std::mem::take(pressed);
        player.context_input(if enabled { *held } else { None }, enabled && fresh);
        if let Some(command) = self.command.take().filter(|_| enabled) {
            player.context_command(command);
        }
    }
}
