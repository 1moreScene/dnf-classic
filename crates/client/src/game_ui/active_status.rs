//! A41B46、A422E0 与 A4F9B0 使用本机操控角色，和目标头顶的状态特效各自计时。
mod change;
use crate::{assets::Assets, layout, scene::Scene, town::MapScene};
use anyhow::{Context, Result};
use change::Changes;
use dnf_game::{
    animation::CNRDAnimation,
    character::{active_status::ActiveStatus, runtime::CharacterRuntime},
};
use dnf_pvf::{
    town::Layer,
    ui::{Control, Parameters},
};
use std::cell::RefCell;

#[derive(Default)]
pub(crate) struct ActiveStatusHud {
    /// 47E530 与 480005 共用一枚经验图标，提示值由尚未到期的效果表计算。
    pub(crate) experience: Option<i32>,
    shake: RefCell<Option<Shake>>,
    icons: RefCell<Vec<ChangeStatusIconInfo>>,
}

struct ChangeStatusIconInfo {
    kind: Option<ActiveStatus>,
    frame: i32,
    transition: Option<IconTransition>,
}

struct IconTransition {
    entering: bool,
    started: i32,
    slot: usize,
}

impl ChangeStatusIconInfo {
    // A4FD14 的首格、步长和 A4FA43 的可悬停右界。
    const LEFT: i32 = 85;
    const STEP: i32 = 22;
    const RIGHT: i32 = 0x131;
    const COLUMNS: i32 = (Self::RIGHT - Self::LEFT) / Self::STEP;

    /// 桌面按原悬停范围向上换行，过渡动画与常驻图使用相同的列和行偏移。
    fn offset(index: usize) -> [i32; 2] {
        let slot = index as i32;
        if cfg!(any(target_os = "android", target_os = "ios")) {
            return [slot * Self::STEP, 0];
        }
        [(slot % Self::COLUMNS) * Self::STEP, -(slot / Self::COLUMNS) * Self::STEP]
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
                    let Some(kind) = self.kind else {
                        // 9E89A0 由两次格式化将四个百分号还原为一个。
                        if self.frame == 0x5d
                            && let Some(percent) = experience
                        {
                            let text = assets
                                .strings
                                .getStr(0xa46b)?
                                .replace("%d", &percent.to_string())
                                .replace("%%%%", "%");
                            scene.register_help_at(
                                id,
                                [0, 0, 22, 22],
                                crate::help::HelpAnchor::ActiveStatus,
                                text,
                            )?;
                        } else {
                            let text = changes.help(self.frame, assets)?;
                            if !text.is_empty() {
                                scene.register_help_at(
                                    id,
                                    [0, 0, 22, 22],
                                    crate::help::HelpAnchor::ActiveStatus,
                                    text,
                                )?;
                            }
                        }
                        continue;
                    };
                    let title = assets
                        .strings
                        .get(&0x19f2)
                        .context("missing active status title")?;
                    // 9E886B..9E8972 的冰冻、出血各用独立词条。
                    let label = match kind {
                        ActiveStatus::Freeze => 0xa4,
                        ActiveStatus::Bleeding => 0xae,
                        _ => 0x149d + kind as i32,
                    };
                    let text = assets
                        .strings
                        .get(&label)
                        .context("missing status icon label")?;
                    scene.register_help_at(
                        id,
                        [0, 0, 22, 22],
                        crate::help::HelpAnchor::ActiveStatus,
                        format!("{title} : {text}"),
                    )?;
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
            let keep = entry.update(active, now, index);
            index += usize::from(keep);
            keep
        });
        for (frame, kind) in added {
            let transition = Some(ChangeStatusIconInfo::transition(true, now, icons.len()));
            icons.push(ChangeStatusIconInfo {
                kind,
                frame,
                transition,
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
    ) -> Result<()> {
        let first = scene.states.len();
        for (index, entry) in icons.iter().enumerate() {
            entry.draw(scene, assets, index, now, experience, changes)?;
        }
        if !cfg!(any(target_os = "android", target_os = "ios")) && !icons.is_empty() {
            type Icon = ChangeStatusIconInfo;
            scene.hud_layout.status = [first, scene.states.len()];
            // 动画过渡期间也提前留出最终图标宽度，避免通知按钮来回跳动。
            scene.hud_layout.status_right =
                Icon::LEFT + Icon::STEP * (icons.len() as i32).min(Icon::COLUMNS);
        }
        Ok(())
    }

    /// 重新进入城镇后从角色的剩余效果恢复常驻图标。
    pub(crate) fn town_experience(
        scene: &mut Scene,
        assets: &mut Assets,
        percent: i32,
    ) -> Result<()> {
        assets.mount("active-status-hud-resources.json")?;
        let icon = ChangeStatusIconInfo {
            kind: None,
            frame: 0x5d,
            transition: None,
        };
        Self::draw_icons(scene, assets, &[icon], 0, Some(percent), &Changes::default())
    }

    /// 先截止失明遮罩的世界范围，再绘制物品栏上方图标和两层挣脱提示。
    pub(crate) fn draw<'a>(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &'a CharacterRuntime,
        effects: impl Iterator<Item = &'a dnf_pvf::equipment::ChangeStatus>,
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
            scene.blind = Some([BlindMask::new(ground, power, left), BlindMask::new([x, y], power, left)]);
        }
        let changes = Changes::collect(actor, effects)?;
        let frames = states
            .active()
            .filter_map(|(k, _)| icon(k).map(|frame| (frame, Some(k))))
            .chain(changes.frames.iter().copied().map(|frame| (frame, None)))
            .chain(self.experience.map(|_| (0x5d, None)));
        let mut icons = self.icons.borrow_mut();
        Self::sync_icons(&mut icons, frames, now);
        Self::draw_icons(scene, assets, &icons, now, self.experience, &changes)?;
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
                layers.push((path, CNRDAnimation::new(assets.game_animation(path)?, now)?));
            }
            *shake = Some(Shake {
                position: Shake::anchor([x, y], world.screen_view()),
                layers,
            });
        }
        if let Some(shake) = shake.as_mut() {
            for (layer, (path, clock)) in shake.layers.iter_mut().enumerate() {
                clock.advance(now)?;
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

/// 用真实 IMG 覆盖两排状态和三枚通知，并从实际渲染报告核对缩放后的悬停对象。
#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
#[test]
fn scaled_status_and_notices() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::CNRDBaseInterface};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    assets.mount("active-status-hud-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(854, 480)?;
    canvas.mobile_surface = true;
    let icons: Vec<_> = ActiveStatus::ALL.iter().copied().filter_map(|kind| {
        Some(ChangeStatusIconInfo { kind: Some(kind), frame: icon(kind)?, transition: None })
    }).collect();
    assert!(icons.len() > ChangeStatusIconInfo::COLUMNS as usize);
    let mut scene = Scene::from_document("hud", dnf_pvf::ui::Document {
        encoding: "utf-8-bom", controls: vec![],
    }, &mut assets)?;
    scene.mobile_wide = true;
    ActiveStatusHud::draw_icons(&mut scene, &mut assets, &icons, 0, None, &Changes::default())?;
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
