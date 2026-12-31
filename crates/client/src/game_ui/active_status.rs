//! A41B46、A422E0 与 A4F9B0 使用本机操控角色，和目标头顶的状态特效各自计时。
use dnf_game::global::animation::{CreateAnimation, ProcAnimation};
mod change;
mod touch;
use crate::{assets::Assets, layout, scene::Scene, town::MapScene};
#[cfg(all(test, not(mobile_platform)))]
use anyhow::Context;
use anyhow::Result;
use change::Changes;
use dnf_game::{
    animation::CNRDAnimation,
    character::{
        active_status::ActiveStatus, equipment_effects::StatusIconSource, runtime::CharacterRuntime,
    },
};
use dnf_pvf::{
    town::Layer,
    ui::{Control, Parameters},
};
use std::cell::RefCell;

/// 触屏端在 HUD 阶段统一摆放状态。消息来自当前状态实例，不保留跨场景的计时副本。
pub(crate) struct TouchStatus {
    frame: i32,
    abnormal: bool,
    alpha: u8,
    message: String,
}

#[cfg(test)]
impl TouchStatus {
    /// 离屏测试读取实际交给触屏状态栏的原图集帧号，与桌面的前景层对照。
    pub(crate) fn icon_frame(&self) -> i32 {
        self.frame
    }
}

#[derive(Default)]
pub(crate) struct ActiveStatusHud {
    /// 47E530 与 480005 共用一枚经验图标，提示值由尚未到期的效果表计算。
    pub(crate) experience: Option<i32>,
    /// 隐藏底栏时仍更新失明、挣脱和状态时钟。
    pub(crate) hidden: bool,
    shake: RefCell<Option<Shake>>,
    icons: RefCell<Vec<ChangeStatusIconInfo>>,
}

pub(crate) struct ChangeStatusIconInfo {
    kind: Option<ActiveStatus>,
    frame: i32,
    transition: Option<IconTransition>,
    /// A4FA88 比较的是当前提示的截止时刻，与效果本身的期限无关。
    notify_until: Option<i32>,
}

struct IconTransition {
    entering: bool,
    started: i32,
    slot: usize,
}

impl ChangeStatusIconInfo {
    /// 状态名和属性行沿用原提示词条，触屏点击时补充可追溯的来源及剩余时间。
    fn message(
        &self,
        assets: &Assets,
        experience: Option<i32>,
        changes: &Changes,
    ) -> Result<String> {
        if let Some(kind) = self.kind {
            // 9E886B..9E8972 的冰冻、出血各用独立词条。
            let label = match kind {
                ActiveStatus::Freeze => 0xa4,
                ActiveStatus::Bleeding => 0xae,
                _ => 0x149d + kind as i32,
            };
            return Ok(format!(
                "{} : {}",
                assets.strings.getStr(0x19f2)?,
                assets.strings.getStr(label)?
            ));
        }
        if self.frame == 0x5d
            && let Some(percent) = experience
        {
            // 9E89A0 由两次格式化将四个百分号还原为一个。
            return Ok(assets
                .strings
                .getStr(0xa46b)?
                .replace("%d", &percent.to_string())
                .replace("%%%%", "%"));
        }
        // 9E8AF1、9E8B01 的独立效果不从 CNChangeStatus 取数值。
        if let Some(label) = match self.frame {
            0x5f => Some(0xac74),
            0x60 => Some(0xac75),
            _ => None,
        } {
            return Ok(assets.strings.getStr(label)?.to_owned());
        }
        changes.help(self.frame, assets)
    }

    // A4FD14 的首格、步长和 A4FA43 的可悬停右界。
    const LEFT: i32 = 85;
    const STEP: i32 = 22;
    const RIGHT: i32 = 0x131;
    const COLUMNS: i32 = (Self::RIGHT - Self::LEFT) / Self::STEP;

    /// 桌面按原悬停范围向上换行，过渡动画与常驻图使用相同的列和行偏移。
    fn offset(index: usize) -> [i32; 2] {
        let slot = index as i32;
        if cfg!(mobile_platform) {
            return [slot * Self::STEP, 0];
        }
        [
            (slot % Self::COLUMNS) * Self::STEP,
            -(slot / Self::COLUMNS) * Self::STEP,
        ]
    }

    /// 52BB20 记录变化瞬间的槽位，250 毫秒内按 52BC20 的方向移动并改变透明度。
    fn transition(entering: bool, now: i32, index: usize) -> IconTransition {
        IconTransition {
            entering,
            started: now,
            slot: index,
        }
    }

    /// 529701 标记移出，52AE05 在移出中再次收到同一状态时取消移出并直接显示。
    fn update(&mut self, active: bool, now: i32, index: usize) -> bool {
        if let Some(t) = &self.transition {
            if !t.entering && active {
                self.transition = None;
            } else if now.wrapping_sub(t.started) >= 250 {
                if !t.entering {
                    return false;
                }
                self.transition = None;
            }
        }
        if !active && self.transition.as_ref().is_none_or(|t| t.entering) {
            self.transition = Some(Self::transition(false, now, index));
        }
        true
    }

    /// 52BC20 过渡阶段仅绘制前景，A4FD14 常驻阶段依次绘制背景帧和状态帧。
    fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        index: usize,
        now: i32,
        experience: Option<i32>,
        changes: &Changes,
    ) -> Result<()> {
        const IMAGE: &str = "interface/status_icon.img";
        if let Some(t) = &self.transition {
            let elapsed = now.wrapping_sub(t.started).clamp(0, 250);
            let [dx, dy] = Self::offset(t.slot);
            let travel = Self::STEP * elapsed / 250;
            let (y, alpha) = if t.entering {
                (374 + travel, 255 * elapsed / 250)
            } else {
                (396 - travel, 255 * (250 - elapsed) / 250)
            };
            let id = layout::image(
                scene,
                assets,
                &format!("hud:status:{index}:moving"),
                IMAGE,
                self.frame,
                [62 + dx, y + dy],
            )?;
            scene.set_alpha(id, alpha as u8)?;
        } else {
            let [dx, dy] = Self::offset(index);
            let x = Self::LEFT + dx;
            for (layer, frame) in [0, self.frame].into_iter().enumerate() {
                let id = layout::image(
                    scene,
                    assets,
                    &format!("hud:status:{index}:{layer}"),
                    IMAGE,
                    frame,
                    [x, 410 + dy],
                )?;
                // A4FA43 只在物品栏上方的可悬停范围打开 80h 窗口。
                if layer == 1 && x < Self::RIGHT {
                    let text = self.message(assets, experience, changes)?;
                    if !text.is_empty() {
                        scene.register_help_at(
                            id,
                            [0, 0, 22, 22],
                            crate::help::HelpAnchor::ActiveStatus {
                                automatic: self
                                    .notify_until
                                    .is_some_and(|end| end.wrapping_sub(now) > 0),
                            },
                            text,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// 保留 523A20 的单层投影和比例，遮暗效果由画布计算。
#[derive(Clone, Copy)]
pub(crate) struct BlindMask {
    pub origin: [i32; 2],
    pub factor: f32,
}

impl BlindMask {
    /// 523AB8..523B02 插值后先写入单精度，再分别以扩展精度计算坐标并截断。
    fn new([x, y]: [i32; 2], power: i32, left: i32) -> Self {
        let scaled = dnf_game::random::interpolate_range(75., 0., power, 100);
        let factor = (1. + scaled * f64::from(0.01_f32)) as f32;
        // 向零截断须以可见首列为原点。先在居中 UI 坐标截断会在跨过零点时偏一列。
        let origin = [
            (f64::from(x - left) - 245. * f64::from(factor)) as i32 + left,
            (f64::from(y) - 345. * f64::from(factor)) as i32,
        ];
        Self { origin, factor }
    }

    /// 以原 500 像素区域的中心为圆心。内圈覆盖角色脚点，外圈以外全黑。
    /// 空帧不能提供原透明度，圆形范围及平滑过渡为本项目的程序绘制选择。
    pub fn draw(self, canvas: &mut crate::canvas::Canvas) {
        let radius = (250. * self.factor) as i32;
        let inner = ((345. - 250.) * self.factor) as i32;
        let center = self.origin.map(|axis| axis + radius);
        canvas.vignette(center, [inner, radius]);
    }
}

struct Shake {
    position: [i32; 2],
    layers: Vec<(&'static str, CNRDAnimation)>,
}

impl Shake {
    /// A4237D..A423EF 先减去锚点偏移，仅纵坐标达到 370 时避开底部界面。
    fn anchor([x, y]: [i32; 2], view: crate::town::mobile::ScreenView) -> [i32; 2] {
        let top = y - 22;
        [
            (x - 72).clamp(view.left, view.left + view.width - 2 * 72),
            if top >= 370 { top - 180 } else { top },
        ]
    }
}

/// 对照 Python 执行原 A42BD0、A42AF0 得到的完整分派，包括越界和无图标分支。
#[test]
fn breakable_fairy_icon_table() {
    let Ok(rows) = std::env::var("DNF_FAIRY_FRAMES") else {
        return;
    };
    assert_eq!(rows.lines().count(), 52 * 3 + 19);
    for line in rows.lines() {
        let row = line
            .split_whitespace()
            .map(|x| x.parse::<i32>().unwrap())
            .collect::<Vec<_>>();
        match row.as_slice() {
            &[kind, amount, expected] => assert_eq!(
                change::frame(kind, amount).unwrap_or(0x74),
                expected,
                "{line}"
            ),
            &[kind, expected] => assert_eq!(
                ActiveStatus::ALL
                    .get(kind as usize)
                    .copied()
                    .and_then(icon)
                    .unwrap_or(0x74),
                expected,
                "{line}"
            ),
            _ => panic!("{line}"),
        }
    }
}

/// A42AF0 的 74h 是无图标哨兵，不作为 IMG 帧号绘制。
fn icon(kind: ActiveStatus) -> Option<i32> {
    use ActiveStatus::*;
    Some(match kind {
        Freeze => 0x4a,
        Poison => 0x44,
        Stun => 0x49,
        Curse => 0x4f,
        Blind => 0x4e,
        Lightning => 0x47,
        Stone => 0x48,
        Sleep => 0x4b,
        Burn => 0x46,
        WeaponBreak => 0x50,
        Bleeding => 0x45,
        Confuse => 0x4d,
        Hold => 0x4c,
        Slow | Haste | Bless | Element | ArmorBreak => return None,
    })
}

impl ActiveStatusHud {
    /// 42B4F5 → A56990(1) 跳过 5Ah、5Dh，A56D80 → A56AB0 将首个普通图标之后的记录前移一格。
    pub(crate) fn reset_life(&mut self) {
        let icons = self.icons.get_mut();
        if let Some(index) = icons
            .iter()
            .position(|icon| !matches!(icon.frame, 0x5a | 0x5d))
        {
            icons.remove(index);
        }
        *self.shake.get_mut() = None;
    }

    /// A44790、A4BD00 按帧号共用一格，最后一个来源解除才移出。重入沿用原槽。
    fn sync_icons(
        icons: &mut Vec<ChangeStatusIconInfo>,
        frames: impl Iterator<Item = (i32, Option<ActiveStatus>)>,
        now: i32,
    ) {
        // 74h 以下的帧号可以共用一个位集。维护原有插入顺序，不按帧号排序。
        let mut present = 0u128;
        let mut existing = 0u128;
        for entry in icons.iter() {
            existing |= 1u128 << entry.frame;
        }
        let mut added = Vec::new();
        for (frame, kind) in frames {
            let bit = 1u128 << frame;
            if (existing | present) & bit == 0 {
                added.push((frame, kind));
            }
            present |= bit;
        }
        let mut index = 0;
        icons.retain_mut(|entry| {
            let active = present & (1u128 << entry.frame) != 0;
            if !active
                || entry
                    .notify_until
                    .is_some_and(|end| end.wrapping_sub(now) <= 0)
            {
                entry.notify_until = None;
            }
            let keep = entry.update(active, now, index);
            index += usize::from(keep);
            keep
        });
        for (frame, kind) in added {
            // 5B60CA..5B619C、52AC32 与 A562F0 共用原顺序。相继到达时缩短队尾 500 毫秒。
            let previous = icons
                .iter_mut()
                .filter_map(|entry| entry.notify_until.as_mut())
                .max_by_key(|end| end.wrapping_sub(now));
            let start = previous.map_or(now, |end| {
                *end = end.wrapping_sub(500);
                *end
            });
            let transition = Some(ChangeStatusIconInfo::transition(true, now, crate::global::window::getMyBuffInfoCount(&icons)));
            icons.push(ChangeStatusIconInfo {
                kind,
                frame,
                transition,
                notify_until: Some(start.wrapping_add(1000)),
            });
        }
    }

    /// 只将城镇和副本的状态图标提交给同一个底栏合成层。失明和挣脱提示仍跟随角色。
    fn draw_icons(
        scene: &mut Scene,
        assets: &mut Assets,
        icons: &[ChangeStatusIconInfo],
        now: i32,
        experience: Option<i32>,
        changes: &Changes,
        actor: Option<&CharacterRuntime>,
    ) -> Result<()> {
        if scene.touch_controls {
            let mut entries: Vec<_> = icons.iter().collect();
            entries.sort_by_key(|entry| {
                use ActiveStatus::*;
                let blocks = matches!(entry.kind, Some(Freeze | Stone | Stun | Sleep | Hold));
                (!blocks, changes.earliest(entry.frame))
            });
            for entry in entries {
                let alpha = entry.transition.as_ref().map_or(255, |t| {
                    let elapsed = now.wrapping_sub(t.started).clamp(0, 250);
                    let fade = if t.entering { elapsed } else { 250 - elapsed };
                    (fade * 255 / 250) as u8
                });
                let mut message = entry.message(assets, experience, changes)?;
                if let Some(actor) = actor {
                    let duration = changes.duration(entry.frame, actor, assets)?;
                    if !duration.is_empty() {
                        if !message.is_empty() {
                            message.push('\n');
                        }
                        message.push_str(&duration);
                    }
                }
                scene.touch_statuses.push(TouchStatus {
                    frame: entry.frame,
                    abnormal: entry.kind.is_some(),
                    alpha,
                    message,
                });
            }
            return Ok(());
        }
        let first = scene.states.len();
        for (index, entry) in icons.iter().enumerate() {
            entry.draw(scene, assets, index, now, experience, changes)?;
        }
        if !cfg!(mobile_platform) && !icons.is_empty() {
            type Icon = ChangeStatusIconInfo;
            scene.hud_layout.status = [first, scene.states.len()];
            // 动画过渡期间也提前留出最终图标宽度，避免通知按钮来回跳动。
            scene.hud_layout.status_right =
                Icon::LEFT + Icon::STEP * (crate::global::window::getMyBuffInfoCount(&icons) as i32).min(Icon::COLUMNS);
        }
        Ok(())
    }

    /// 城镇按服务器恢复的物品剩余时间和经验效果重建，不把副本场地、异常及技能带回城镇。
    pub(crate) fn town(
        scene: &mut Scene,
        assets: &mut Assets,
        active: Option<&crate::active_character::ActiveCharacter>,
        experience: Option<i32>,
    ) -> Result<()> {
        let actor = active.map(|a| &a.player.runtime);
        let mut changes = if let Some(a) = active {
            let r = &a.player.runtime;
            Changes::collect(
                r,
                a.projection.status_icons(r.resources.now_ms),
                scene.touch_controls,
                false,
            )?
        } else {
            Changes::default()
        };
        if experience.is_some() && !changes.frames.contains(&0x5d) {
            changes.frames.push(0x5d);
        }
        if changes.frames.is_empty() {
            return Ok(());
        }
        assets.mount("active-status-hud-resources.json")?;
        let icons: Vec<_> = changes
            .frames
            .iter()
            .map(|&frame| ChangeStatusIconInfo {
                kind: None,
                frame,
                transition: None,
                notify_until: None,
            })
            .collect();
        Self::draw_icons(scene, assets, &icons, 0, experience, &changes, actor)
    }

    /// 先截止失明遮罩的世界范围，再绘制物品栏上方图标和两层挣脱提示。
    pub(crate) fn draw<'a>(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &'a CharacterRuntime,
        effects: impl Iterator<Item = (StatusIconSource<'a>, i32)>,
    ) -> Result<()> {
        let states = &actor.resources.statuses;
        let now = actor.resources.now_ms;
        let [x, y] = world.screen_position(actor.position(), Layer::Normal);
        if let Some(power) = states.blind_power()
            && scene.local_body.is_some()
        {
            // 523A95..523AB0 调用 49DE50 时两次传入的离地高度系数分别为 0 和 1。
            let [wx, wy, _] = actor.position();
            let ground = world.screen_position([wx, wy, 0], Layer::Normal);
            let left = world.screen_view().left;
            scene.blind = Some([
                BlindMask::new(ground, power, left),
                BlindMask::new([x, y], power, left),
            ]);
        }
        let changes = Changes::collect(actor, effects, scene.touch_controls, true)?;
        let frames = states
            .active()
            .filter_map(|(k, _)| icon(k).map(|frame| (frame, Some(k))))
            .chain(changes.frames.iter().copied().map(|frame| (frame, None)))
            .chain(self.experience.map(|_| (0x5d, None)));
        let mut icons = self.icons.borrow_mut();
        if actor.hp.dead {
            // A57500 清除能力说明。等待期间让已消耗或到期的来源退出，不把刚注销的图标重新登记。
            let active = frames.fold(0u128, |mask, (frame, _)| mask | (1u128 << frame));
            icons.retain_mut(|entry| {
                active & (1u128 << entry.frame) != 0 && entry.update(true, now, 0)
            });
            if !self.hidden {
                Self::draw_icons(
                    scene,
                    assets,
                    &icons,
                    now,
                    self.experience,
                    &Changes::default(),
                    None,
                )?;
            }
            return Ok(());
        }
        Self::sync_icons(&mut icons, frames, now);
        if !self.hidden {
            Self::draw_icons(
                scene,
                assets,
                &icons,
                now,
                self.experience,
                &changes,
                Some(actor),
            )?;
        }
        let mut shake = self.shake.borrow_mut();
        if !states.immobilized() {
            *shake = None;
            return Ok(());
        }
        // A42328 只在从无到有时计算锚点，换状态但仍可挣脱时不重置。
        if shake.is_none() {
            let mut layers = Vec::new();
            for path in [
                "common/etc/animation/shake1.ani",
                "common/etc/animation/shake2.ani",
            ] {
                layers.push((path, CreateAnimation(assets.game_animation(path)?, now)?));
            }
            *shake = Some(Shake {
                position: Shake::anchor([x, y], world.screen_view()),
                layers,
            });
        }
        if let Some(shake) = shake.as_mut() {
            for (layer, (path, clock)) in shake.layers.iter_mut().enumerate() {
                ProcAnimation(clock, now)?;
                let id = scene.add_control(
                    Control::new(
                        format!("hud:shake:{layer}"),
                        shake.position,
                        Parameters::Animation {
                            path: (*path).into(),
                        },
                    )?,
                    assets,
                )?;
                scene.sync_game_animation(id, clock, false, 1.)?;
            }
        }
        Ok(())
    }
}

/// 用同一批状态反复展开、点击和收起，检查控制类异常的优先级、实际贴图和隐藏图标的命中。
#[test]
fn touch_status_overflow() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::CNRDBaseInterface};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let hud = CNRDBaseInterface::default();
    let icons: Vec<_> = ActiveStatus::ALL
        .iter()
        .rev()
        .copied()
        .filter_map(|kind| {
            Some(ChangeStatusIconInfo {
                kind: Some(kind),
                frame: icon(kind)?,
                transition: None,
                notify_until: None,
            })
        })
        .collect();
    for open in [false, true, false] {
        let mut scene = Scene::from_document(
            "hud",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        scene.touch_controls = true;
        ActiveStatusHud::draw_icons(
            &mut scene,
            &mut assets,
            &icons,
            0,
            None,
            &Changes::default(),
            None,
        )?;
        hud.status_page.set(usize::from(open));
        hud.status_detail
            .set(open.then(|| (icon(ActiveStatus::Poison).unwrap(), 0)));
        hud.touch_statuses(&mut scene, &mut assets, &mut font, &Default::default())?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        let frame = icon(ActiveStatus::Freeze).unwrap();
        scene.find(&format!("hud:status-select:{frame}"))?;
        scene.find("hud:status-more")?;
        assert_eq!(scene.find("hud:status:5:1").is_ok(), open);
        assert_eq!(scene.find("hud:status-detail").is_ok(), open);
        let buttons = scene
            .document()
            .controls
            .iter()
            .filter(|control| control.name.starts_with("hud:status-select:"))
            .count();
        assert_eq!(buttons, if open { icons.len() } else { 5 });
    }
    Ok(())
}

/// 用真实 IMG 覆盖两排状态和三枚通知，并从实际渲染报告核对缩放后的悬停对象。
#[cfg(all(test, not(mobile_platform)))]
#[test]
fn scaled_status_and_notices() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::CNRDBaseInterface};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    canvas.mobile_surface = true;
    let icons: Vec<_> = ActiveStatus::ALL
        .iter()
        .copied()
        .filter_map(|kind| {
            Some(ChangeStatusIconInfo {
                kind: Some(kind),
                frame: icon(kind)?,
                transition: None,
                notify_until: None,
            })
        })
        .collect();
    assert!(icons.len() > ChangeStatusIconInfo::COLUMNS as usize);
    let mut scene = Scene::from_document(
        "hud",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.mobile_wide = true;
    ActiveStatusHud::draw_icons(
        &mut scene,
        &mut assets,
        &icons,
        0,
        None,
        &Changes::default(),
        None,
    )?;
    scene.hud_layout.first = scene.states.len();
    let hud = CNRDBaseInterface::default();
    hud.draw_notices(&mut scene, &mut assets, true, Some(19), true)?;
    scene.hud_layout.end = scene.states.len();
    for percent in [50, 100, 125] {
        scene.hud_layout.percent = percent;
        let mut right = 0;
        for (name, x, y, size) in [
            ("hud:status:0:1", 85, 410, 22),
            ("hud:status:10:1", 85, 388, 22),
            ("hud:status:9:1", 283, 410, 22),
            ("hud:mail", 311, 411, 20),
            ("hud:stamina", 331, 411, 20),
            ("hud:quest-complete", 351, 411, 20),
        ] {
            let id = scene.find(name)?;
            assert_eq!(scene.state(id)?.position, [x, y]);
            let [left, top, w, h] = scene.hud_rect(id.index(), [x, y, size, size]);
            if x > 85 {
                assert!(left >= right);
            }
            right = left + w;
            scene.pointer = Some([left + w / 2, top + h / 2]);
            let report = scene.render(&mut assets, &mut font, &mut canvas)?;
            let help = report.help.context("缺少状态或通知提示")?;
            assert_eq!(help.control, id, "{percent}% {name}");
            if size == 22 {
                assert_eq!(help.rect[..2], [left + 10, top - 10]);
            }
        }
    }
    Ok(())
}

/// 登记次序跨越 i32 时钟边界，临近结束的撤销可取消。两次生命通知各移除一个普通图标。
#[test]
fn status_icon_reentry_and_life() {
    let mut hud = ActiveStatusHud::default();
    let now = i32::MAX - 100;
    {
        let icons = hud.icons.get_mut();
        ActiveStatusHud::sync_icons(
            icons,
            [0x5d, 1, 1, 0x3c, 0x60].into_iter().map(|f| (f, None)),
            now,
        );
        assert_eq!(icons.len(), 4);
        assert_eq!(
            icons
                .iter()
                .map(|i| i.notify_until.unwrap().wrapping_sub(now))
                .collect::<Vec<_>>(),
            [500, 1000, 1500, 2500]
        );
        ActiveStatusHud::sync_icons(
            icons,
            [0x5d, 0x3c, 0x60].into_iter().map(|f| (f, None)),
            now.wrapping_add(250),
        );
        assert!(!icons[1].transition.as_ref().unwrap().entering);
        ActiveStatusHud::sync_icons(
            icons,
            [0x60, 0x3c, 1, 0x5d].into_iter().map(|f| (f, None)),
            now.wrapping_add(499),
        );
        assert!(icons[1].transition.is_none());
        assert_eq!(icons[1].frame, 1);
    }
    hud.reset_life();
    assert_eq!(
        hud.icons
            .get_mut()
            .iter()
            .map(|i| i.frame)
            .collect::<Vec<_>>(),
        [0x5d, 0x3c, 0x60]
    );
    hud.reset_life();
    assert_eq!(
        hud.icons
            .get_mut()
            .iter()
            .map(|i| i.frame)
            .collect::<Vec<_>>(),
        [0x5d, 0x60]
    );
    hud.icons.get_mut().clear();
    ActiveStatusHud::sync_icons(
        hud.icons.get_mut(),
        [1, 0x5d].into_iter().map(|f| (f, None)),
        now,
    );
    hud.reset_life();
    assert_eq!(hud.icons.get_mut().len(), 1);
    assert_eq!(hud.icons.get_mut()[0].frame, 0x5d);
}
