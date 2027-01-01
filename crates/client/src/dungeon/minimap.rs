//! A4AFC0 的局部图与 9F6360 的 CNRDDungeonMap 共用已建立的房间和 DGN 图集。
use dnf_game::global::motion::GetUniformVelocity;
use dnf_game::global::object::GetMapIndex;
use super::{ActiveCharacter, Assets, DungeonScene, Scene};
use crate::{
    game_ui::{GameUi, IRDWindow, WindowKind},
    layout,
    scene::ControlId,
};
use anyhow::{Context, Result};
use dnf_game::{
    dungeon::Direction,
    numeric::truncate_i32,
    random::{SeededRandom, interpolate_range},
};
use dnf_protocol::dungeon::MapInfo;
use dnf_pvf::{
    town::dungeon::MazeInfo,
    ui::{Control, Parameters, parameters::Button},
};

const UI: &str = "interface/minimap.img";
const WINDOW: WindowKind = WindowKind::Popup(92);
const STEP: i32 = 18;
const VIEW: [i32; 4] = [546, 34, 74, 74];
const MAP_TOGGLE: [i32; 2] = [605, 23];

/// A4AFC0 在房间图块之后、名称之前绘制地下城标题横幅。
fn title_banner(scene: &mut Scene, assets: &mut Assets) -> Result<ControlId> {
    layout::image(scene, assets, "dungeon-title", UI, 2, [438, 0])
}

/// A41D30 和 9F66EF 都用 MAP 编号乘以迷宫坐标。零图形使用独立的未知房间帧。
fn room_frame(shape: u8, map: u16, [x, y]: [u8; 2], lit: bool) -> i32 {
    if shape == 0 {
        return 120 + i32::from(lit);
    }
    let seed = u32::from(map) * u32::from(x) * u32::from(y);
    let variation = SeededRandom { seed }.next_value() % 4;
    (i32::from(shape) - 1) * 8 + variation as i32 + 4 * i32::from(lit)
}

/// A4B14F 的裁剪框使用屏幕绝对边界，Scene 记录的是相对控件原点的矩形。
fn clipped(scene: &mut Scene, id: ControlId, [x, y]: [i32; 2]) -> Result<()> {
    let [left, top, w, h] = VIEW;
    scene.set_image_clip(id, Some([left - x, top - y, w, h]))
}

/// A4B3D1 和 9F69BE 的叠图与 DGN 帧相差 44。透明时省去整次绘制。
fn tile(
    scene: &mut Scene,
    assets: &mut Assets,
    path: &str,
    frame: i32,
    pos: [i32; 2],
    alpha: u8,
    local: bool,
) -> Result<()> {
    let [x, y] = pos;
    let prefix = if local { "minimap" } else { "dungeon-map" };
    let id = layout::image(
        scene,
        assets,
        &format!("{prefix}-room-{x}-{y}"),
        path,
        frame,
        pos,
    )?;
    if local {
        clipped(scene, id, pos)?;
    }
    if alpha != 0 {
        let id = layout::image(
            scene,
            assets,
            &format!("{prefix}-overlay-{x}-{y}"),
            UI,
            frame + 44,
            pos,
        )?;
        if local {
            clipped(scene, id, pos)?;
        }
        scene.set_alpha(id, alpha)?;
    }
    Ok(())
}

/// 复用 CNButton 的四态帧、命中和松开判定。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frames: [i32; 4],
    pos: [i32; 2],
) -> Result<ControlId> {
    scene.add_control(
        Control::new(
            name,
            pos,
            Parameters::Button(Button {
                path: path.into(),
                frames,
            }),
        )?,
        assets,
    )
}

impl DungeonScene {
    /// 只在通知 28 和 29 都已通过校验后显示本次选中的迷宫。
    fn minimap_data(&self) -> Option<(&MazeInfo, &str)> {
        let info = &self.entry.layout()?.info;
        let script = self.entry.script();
        Some((
            script.mazes.get(usize::from(info.maze_index))?,
            script.minimap_image.as_deref()?,
        ))
    }

    /// 571010(0) 在单人时清零，EACAA0 为 2.25。通知 27 的原值不作本地累积。
    fn minimap_alpha(&self, value: u32) -> u8 {
        if self.others.is_empty() {
            return 0;
        }
        truncate_i32(f64::from(value as i32) * 2.25).clamp(0, 255) as u8
    }

    /// A4B165 和 A4B269 分两遍画底衬与房间，当前格固定在五乘五取样区中心。
    pub(crate) fn draw_minimap(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        active: &ActiveCharacter,
        value: u32,
    ) -> Result<()> {
        let Some((maze, path)) = self.minimap_data() else {
            if self.training() || self.entry.tower_floor().is_some() {
                // 两塔按项目要求沿用单房横幅。第 2 帧含圆框，只保留地图开关上方的标题。
                let first = scene.states.len();
                let title = title_banner(scene, assets)?;
                let width = assets.sprite(UI, 2)?.canvas[0];
                scene.set_image_clip(title, Some([0, 0, width, MAP_TOGGLE[1]]))?;
                scene.align_hud_right_from(first);
            }
            return Ok(());
        };
        let room = self.entry.room().context("missing current dungeon room")?;
        let current = room.start.position;
        let info = &self.entry.layout().context("missing dungeon layout")?.info;
        let hint = current != info.boss_position
            && self
                .combat
                .room_clear
                .unwrap_or_else(|| self.room_clear(active));
        let origin = current.map(i32::from);
        let shape = maze.cell(origin)?;
        let now = (active.player.runtime.damage.clock)();
        let alpha = self.minimap_alpha(value);
        let first = scene.states.len();
        // 触屏圆框内透出场景。第 1、167 帧都是全幅底色，房间底衬和加色光效仍独立绘制。
        if !scene.touch_controls {
            layout::image(scene, assets, "minimap-background", UI, 1, [546, 34])?;
            if alpha != 0 {
                let id = layout::image(
                    scene,
                    assets,
                    "minimap-background-overlay",
                    UI,
                    167,
                    [546, 34],
                )?;
                scene.set_alpha(id, alpha)?;
            }
        }
        let mut cells = Vec::with_capacity(25);
        for dx in -2..=2 {
            for dy in -2..=2 {
                let [cx, cy] = origin;
                let point = [cx + dx, cy + dy];
                let [Ok(x), Ok(y)] = point.map(u8::try_from) else {
                    continue;
                };
                // 48FBD0 取迷宫方向位，即使通道对象编号为 -1 也不改变图形。
                let next = hint
                    && Direction::ALL
                        .into_iter()
                        .any(|dir| dir.open(shape) && dir.neighbor(origin) == point);
                let loaded = self.entry.loaded_room([x, y]);
                if loaded.is_none() && !next {
                    continue;
                }
                let shape = if loaded.is_some() {
                    maze.cell(point)?
                } else {
                    0
                };
                let lit = current == [x, y] || (next && now / 250 % 2 == 0);
                let frame = room_frame(shape, loaded.map_or(0, |r| GetMapIndex(r)), [x, y], lit);
                let pos = [576 + dx * STEP, 58 + dy * STEP];
                let id =
                    layout::image(scene, assets, &format!("minimap-base-{x}-{y}"), UI, 0, pos)?;
                clipped(scene, id, pos)?;
                cells.push(([pos[0] + 2, pos[1] + 2], frame));
            }
        }
        for (pos, frame) in cells {
            tile(scene, assets, path, frame, pos, alpha, true)?;
        }
        if alpha != 0 {
            let id = layout::additive_image(scene, assets, "minimap-glow", UI, 166, [546, 34])?;
            let phase = (now % 1000) as i32;
            let intensity = if alpha > 102 {
                GetUniformVelocity(alpha as f32, (alpha - 102) as f32, (phase - 500).abs(), 500)
                    as u8
            } else {
                alpha
            };
            scene.set_alpha(id, intensity)?;
        }
        title_banner(scene, assets)?;
        layout::image(scene, assets, "minimap-player", UI, 3, [580, 63])?;
        // 8EE720 → 491106 → A4B846。属性次序为火、水、暗、光。
        if let Some(element) = self.world.map.dungeon.elemental_property.as_deref()
            && let Some(&frame) =
                [16, 18, 22, 20].get(dnf_pvf::attack::elemental_property(element) as usize)
        {
            layout::image(scene, assets, "minimap-element-base", UI, 15, [538, 92])?;
            layout::image(scene, assets, "minimap-element", UI, frame, [541, 95])?;
            let id = layout::image(
                scene,
                assets,
                "minimap-element-light",
                UI,
                frame + 1,
                [541, 95],
            )?;
            let t = (now % 800) as i32;
            let intensity = if t <= 400 {
                interpolate_range(50., 255., t, 400)
            } else {
                interpolate_range(255., 50., t, 800)
            };
            scene.set_alpha(id, truncate_i32(intensity) as u8)?;
        }
        let id = button(
            scene,
            assets,
            "dungeon-map-toggle",
            UI,
            [24, 24, 26, 24],
            MAP_TOGGLE,
        )?;
        // 裁剪框相对于图块，移动整组时保持相对值，避免切掉最外一圈房间。
        scene.align_right_from(first);
        if scene.right_offset() != 0 {
            scene.hud_title_height = scene.hud_title_height.max(VIEW[1] + VIEW[3]);
        }
        scene.set_button_audio(id, "CLICK_BUTTON1", None)
    }

    /// 9F63DB 固定右边界 627，最少三列，最上行专供标题。窄迷宫左侧空一格。
    fn map_rect(&self) -> Option<[i32; 4]> {
        let [columns, rows] = self.minimap_data()?.0.size;
        let width = columns.max(3) * STEP;
        Some([627 - width, 30, width, (rows + 1) * STEP])
    }

    /// 9F6360 的图框、标题、已知房间、领主与关闭按钮。每次换房都重新查询入口缓存。
    pub(crate) fn draw_dungeon_map(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        value: u32,
        window: &IRDWindow,
        focused: bool,
    ) -> Result<()> {
        let Some((maze, path)) = self.minimap_data() else {
            return Ok(());
        };
        let mut rect = self.map_rect().context("missing dungeon map size")?;
        // 迷宫窗口不允许拖动。每帧以当前画布为准，窗口命中、标题和关闭按钮使用同一个矩形。
        let border = assets.sprite(UI, 30)?.canvas[0];
        if scene.right_offset() != 0 {
            // 展开地图放到圆形地图左侧，留出一格容纳圆框和属性图标。
            rect[0] = VIEW[0] - STEP - border + scene.right_offset() - rect[2];
        }
        let cap = assets.sprite(UI, 28)?.canvas[1];
        if scene.touch_controls {
            // 图框、关闭按钮及窗口命中一起避开导航、组队条和正在显示的怪物血量。
            rect[1] = scene.touch_status_top + cap;
        }
        let [left, top, w, h] = rect;
        let [columns, rows] = maze.size;
        let first = ControlId(scene.document().controls.len());
        layout::panel(
            scene,
            assets,
            "game-window:dungeon-map:frame",
            [left - border, top - cap, w + 2 * border, h + 2 * cap],
            UI,
            27,
        )?;
        for i in 0..w / STEP {
            let frame = if i == 0 {
                38
            } else if i == w / STEP - 1 {
                40
            } else {
                39
            };
            let id = layout::image(
                scene,
                assets,
                &format!("dungeon-map-header-{i}"),
                UI,
                frame,
                [left + STEP * i, top],
            )?;
            scene.set_alpha(id, 75)?;
        }
        let width = assets.sprite(UI, 36)?.canvas[0];
        layout::image(
            scene,
            assets,
            "dungeon-map-title",
            UI,
            36,
            [left + (w - width) / 2 - 3, top + 3],
        )?;
        let room = self.entry.room().context("missing current dungeon room")?;
        let info = &self.entry.layout().context("missing dungeon layout")?.info;
        let current = room.start.position;
        let alpha = self.minimap_alpha(value);
        let hell = match &room.start.info {
            MapInfo::Create(data) | MapInfo::Recreate(data) => data.hell_enabled != 0,
            MapInfo::Reuse => false,
        };
        let offset = i32::from(columns < 3);
        for y in 0..rows {
            for x in 0..columns {
                let point = [x.try_into()?, y.try_into()?];
                let pos = [left + (x + offset) * STEP, top + (y + 1) * STEP];
                let [px, py] = pos;
                let boss = point == info.boss_position && point != current;
                let seal = hell && point == info.seal_door_position && point != current;
                if boss || seal {
                    // 9F683F、9F6A23 连续两次调用 9F6100，半透明边缘也要叠加。
                    if boss {
                        layout::image(scene, assets, "dungeon-map-boss-base", path, 120, pos)?;
                        if alpha != 0 {
                            let id = layout::image(
                                scene,
                                assets,
                                "dungeon-map-boss-overlay",
                                UI,
                                165,
                                pos,
                            )?;
                            scene.set_alpha(id, alpha)?;
                        }
                        layout::image(
                            scene,
                            assets,
                            "dungeon-map-boss-first",
                            UI,
                            37,
                            [px + 1, py + 2],
                        )?;
                    }
                    tile(scene, assets, path, 120, pos, alpha, false)?;
                    if boss {
                        layout::image(scene, assets, "dungeon-map-boss", UI, 37, [px + 1, py + 2])?;
                    } else if let Some((frame, dx)) = match room.start.dungeon_flags {
                        1 => Some((169, -1)),
                        2 => Some((43, 0)),
                        3 => Some((168, 2)),
                        _ => None,
                    } {
                        layout::image(
                            scene,
                            assets,
                            "dungeon-map-seal",
                            UI,
                            frame,
                            [px + dx, py + 2],
                        )?;
                    }
                } else if let Some(loaded) = self.entry.loaded_room(point) {
                    let frame = room_frame(
                        maze.cell([x, y])?,
                        GetMapIndex(loaded),
                        point,
                        point == current,
                    );
                    tile(scene, assets, path, frame, pos, alpha, false)?;
                    if point == current {
                        layout::image(
                            scene,
                            assets,
                            "dungeon-map-player",
                            UI,
                            3,
                            [px + 6, py + 4],
                        )?;
                    }
                }
            }
        }
        button(
            scene,
            assets,
            "game-window:dungeon-map:close",
            "interface/community.img",
            [23, 24, 25, 23],
            [left + w - 16, top + 2],
        )?;
        scene.register_window(
            first,
            window.handle.generation,
            rect,
            [left, top, 0, 0],
            focused,
        )
    }
}

impl GameUi {
    /// 9F6090 在结算窗口启动后拒绝创建。入口与重新进入时均使用工厂的 92 号实例。
    pub(crate) fn open_dungeon_map(&mut self, room: &DungeonScene) -> Result<()> {
        if room.combat.window.is_none()
            && let Some([x, y, _, _]) = room.map_rect()
        {
            self.manager.open(WINDOW, [x, y])?;
        }
        Ok(())
    }

    /// 9F6050 只关闭本次实例，回城与出现结算时也从统一窗口池卸载。
    pub(crate) fn close_dungeon_map(&mut self) -> Result<()> {
        if let Some(handle) = self.manager.find(WINDOW) {
            self.manager.close(handle)?;
            self.manager.proc();
        }
        Ok(())
    }

    /// A47B2B 和 A47B3F 只有切换入口写入 11610A0，关闭按钮不改下次进图偏好。
    pub(crate) fn toggle_dungeon_map(&mut self, room: &DungeonScene) -> Result<()> {
        self.reopen_dungeon_map = self.manager.find(WINDOW).is_none();
        if self.reopen_dungeon_map {
            self.open_dungeon_map(room)
        } else {
            self.close_dungeon_map()
        }
    }
}

#[cfg(test)]
include!("minimap_test.rs");
