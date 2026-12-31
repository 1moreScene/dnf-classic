//! 地下城选择。底图、地下城图像、可点击区域均来自当前 TWN 所指的 WDM 和 DGN。
use crate::global::window::{SetEnableControl, SetVisibleControl};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result};
use dnf_pvf::{
    town::{Dungeon, WorldMap},
    ui::{Control, Parameters, parameters::Button},
};
use serde::Serialize;

/// 9F5DD0、9F5E90、9F5C30 与 9F5CC0 共用的地下城说明窗口。只有当前悬停项可见。
fn dungeon_info(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    index: usize,
    d: &Dungeon,
    [dx, dy, dw, dh]: [i32; 4],
) -> Result<()> {
    const IMAGE: &str = "Interface/DungeonInfo/DungeonInfo.img";
    let name = format!("worldmap-info-{index}");
    let mut lines = Vec::new();
    if let Some([item, count, consume]) = d.required_item
        && item != -1
    {
        let key = Dungeon::entry_item_name(&assets.pvf, item)?;
        let material = assets.script_text(&key)?;
        let text = assets
            .strings
            .getStr(if consume != 0 { 0x835 } else { 0x836 })?
            .replace("%s", &material)
            .replace("%d", &count.to_string());
        for line in layout::lines(font, &text, 245)? {
            lines.push((line, [0, 255, 255, 255]));
        }
        lines.push((String::new(), [255; 4]));
    }
    for line in layout::lines(font, &assets.script_text(&d.explain)?, 245)? {
        lines.push((line, [255; 4]));
    }
    // 99FA70/99FF30 负责摆放时的宽高，98FDE0/98FE10 负责类型二的九块面板尺寸。
    let columns = 20;
    let rows = i32::try_from(lines.len())? + 2;
    let width = (columns + 1) * 12;
    let height = rows * 13 + 12;
    let x = (dx - (width - dw) / 2).clamp(0, 640 - width);
    let y = if dy >= height {
        dy - height
    } else if dy + dh + height <= 480 {
        dy + dh
    } else {
        0
    };
    layout::panel(
        scene,
        assets,
        &name,
        [x, y, columns * 12 + 18, rows * 13 + 18],
        "Interface/Community.img",
        26,
    )?;
    layout::image(
        scene,
        assets,
        &format!("{name}-header"),
        IMAGE,
        0,
        [x, y - 14],
    )?;
    let mut pen = x + 150;
    for (part, value) in d.recommended().into_iter().enumerate() {
        if part > 0 {
            layout::image(
                scene,
                assets,
                &format!("{name}-range"),
                IMAGE,
                11,
                [pen, y + 14],
            )?;
            pen += assets.sprite(IMAGE, 11)?.canvas[0];
        }
        scene.add_control(
            Control::new(
                format!("{name}-number-{part}"),
                [pen, y + 10],
                Parameters::NumberSet(dnf_pvf::ui::parameters::NumberSet {
                    path: IMAGE.into(),
                    first_frame: 0,
                    digits: 2,
                    spacing: 0,
                    alignment: 0,
                    value,
                    zero_pad: false,
                }),
            )?,
            assets,
        )?;
        for digit in value.to_string().bytes() {
            pen += assets.sprite(IMAGE, i32::from(digit - b'0') + 1)?.canvas[0];
        }
    }
    for (i, (line, color)) in lines.into_iter().enumerate() {
        if !line.is_empty() {
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("{name}-text-{i}"),
                &line,
                [x + 6, y + 32 + i32::try_from(i)? * 13],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 245,
                    alignment: 0,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: color,
                },
            )?;
        }
    }
    Ok(())
}

const SELECT: &str = "Interface/SelectDungeon.img";
const WARNING: &str = "Interface/SelectDungeonWarning.img";
// B26150 在经过 1099 毫秒后才轮询选图输入，淡入和交互共用此时钟。
const OPENING_MS: u64 = 1100;
// B22690 和 B25CB0 共用选图计时，结束前十秒才显示剩余秒数。
const TIMEOUT_MS: u64 = 0x765c;
const COUNTDOWN_MS: u64 = 10000;

/// 只在当次 Scene 里有效。重建地图或切换选中项时重新登记各层控件。
struct Layers {
    background: ControlId,
    opening: ControlId,
    countdown: [ControlId; 2],
    content: std::ops::Range<usize>,
    locked: Vec<ControlId>,
    hover: Vec<(usize, ControlId)>,
    info: Vec<std::ops::Range<usize>>,
}

#[derive(Serialize)]
pub struct Selection {
    pub id: i32,
    pub map: WorldMap,
    pub dungeons: Vec<Dungeon>,
    pub selected: Option<usize>,
    pub level: u8,
    pub opened_ms: u64,
    pub submitted: bool,
    #[serde(skip)]
    pub(crate) entry_notices: Vec<String>,
    pub difficulty: u8,
    pub(crate) hell: bool,
    #[serde(skip)]
    ordinary: Vec<Dungeon>,
    #[serde(skip)]
    hell_unlocked: bool,
    #[serde(skip)]
    pub permissions: std::collections::BTreeMap<i32, u8>,
    #[serde(skip)]
    space_down: bool,
    #[serde(skip)]
    space_pressed: bool,
    #[serde(skip)]
    last_second: Option<i32>,
    #[serde(skip)]
    last_hover: Option<usize>,
    #[serde(skip)]
    layers: Option<Layers>,
}

/// B23190 的控件尺寸与裁剪后的像素大小分离，四态均由 Scene 分派。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    position: [i32; 2],
    frames: [i32; 4],
    disabled: bool,
) -> Result<ControlId> {
    let id = scene.add_control(
        Control::new(
            name,
            position,
            Parameters::Button(Button {
                path: SELECT.into(),
                frames,
            }),
        )?,
        assets,
    )?;
    // B2637D 的返回调用 B22660，声音在选图关闭时由 B2261C 统一触发。
    scene.set_button_audio(id, "", None)?;
    SetEnableControl(scene, id, !(disabled))?;
    Ok(id)
}
impl Selection {
    /// B23F40 先按任务条件建立列表，再选中第一个满足等级的项目。
    pub fn load(
        assets: &Assets,
        id: i32,
        level: u8,
        opened_ms: u64,
        quest: impl FnMut(i32) -> bool,
    ) -> Result<Self> {
        let map = WorldMap::load(&assets.pvf, id)?;
        let dungeons = map.visible_dungeons(&assets.pvf, quest)?;
        let selected = dungeons
            .iter()
            .position(|d| d.minimum_required_level <= i32::from(level));
        Ok(Self {
            id,
            map,
            dungeons,
            selected,
            level,
            opened_ms,
            submitted: false,
            entry_notices: Vec::new(),
            difficulty: 0,
            hell: false,
            hell_unlocked: false,
            ordinary: Vec::new(),
            permissions: Default::default(),
            space_down: false,
            space_pressed: false,
            last_second: None,
            last_hover: None,
            layers: None,
        })
    }
    /// 物理空格只登记按下的边沿，按住和系统重复事件不能跨越开场动画自动确认。
    pub fn space(&mut self, down: bool) {
        self.space_pressed |= down && !self.space_down;
        self.space_down = down;
    }

    /// 失焦后不复用按住状态或尚未消费的按下。
    pub fn clear_keys(&mut self) {
        self.space_down = false;
        self.space_pressed = false;
    }

    /// 开场、弹窗及等待期间的空格当帧丢弃，逻辑键和物理键走同一确认入口。
    pub fn take_space(&mut self) -> bool {
        std::mem::take(&mut self.space_pressed)
    }

    /// B22690 在经过 30300 毫秒后才走与返回按钮相同的命令 142。
    pub fn expired(&self, scene: &Scene) -> bool {
        !self.submitted && scene.elapsed_ms.saturating_sub(self.opened_ms) > TIMEOUT_MS
    }

    /// B22DF0 的两组坐标对应两种点击矩形，与 640×480 图像裁剪区无关。
    fn rect(&self, index: usize) -> [i32; 4] {
        let active = self.selected == Some(index);
        let [x, y] = self.dungeons[index].worldmap_info[usize::from(active)];
        if active {
            [x, y, 168, 63]
        } else {
            [x, y, 118, 53]
        }
    }
    /// B23520 拒绝等级不足的记录，索引来自本次过滤后的列表。
    pub fn select(&mut self, index: usize) -> bool {
        if self.selected != Some(index)
            && self
                .dungeons
                .get(index)
                .is_some_and(|d| d.minimum_required_level <= i32::from(self.level))
        {
            self.difficulty = 0;
            self.selected = Some(index);
            self.entry_notices.clear();
            return true;
        }
        false
    }
    /// B23060 在账号已开放的难度范围内切换，服端再次校验。
    pub(crate) fn change_difficulty(&mut self, next: bool) -> bool {
        let Some(d) = self.selected.and_then(|i| self.dungeons.get(i)) else {
            return false;
        };
        if !d.tower_maps.is_empty() {return false;}
        let max = self
            .permissions
            .get(&d.id)
            .copied()
            .unwrap_or_default()
            .min(dnf_protocol::dungeon::MAX_DIFFICULTY);
        let old = self.difficulty;
        self.difficulty = if next {
            old.saturating_add(1).min(max)
        } else {
            old.saturating_sub(1)
        };
        old != self.difficulty
    }

    /// 429965..429B7A 由通知 27 判定全队资格，等级差超过八级时不能按下按钮。
    pub(crate) fn apply_hell_selection(
        &mut self,
        notice: &dnf_protocol::town::WorldMapSelection,
        levels: impl Iterator<Item = u8>,
    ) {
        let (lo, hi) = levels.fold((self.level, self.level), |(lo, hi), level| {
            (lo.min(level), hi.max(level))
        });
        self.hell_unlocked = self.map.hell_dungeon == Some(1)
            && !self.map.item_condition.is_empty()
            && notice.hell_enabled
            && notice.missing_seats.is_empty()
            && hi - lo <= 8;
    }

    /// B24400 切换整个选图模式，当前普通地下城没有封印门也可以进入有封印门的列表。
    pub(crate) fn toggle_hell(&mut self) -> bool {
        if self.submitted || !self.hell_unlocked {
            return false;
        }
        let old = self.selected.map(|i| self.dungeons[i].id);
        self.hell = !self.hell;
        self.entry_notices.clear();
        if self.hell {
            self.ordinary = std::mem::take(&mut self.dungeons);
            self.dungeons = self
                .ordinary
                .iter()
                .filter(|d| d.hell_entry)
                .cloned()
                .collect();
        } else {
            self.dungeons = std::mem::take(&mut self.ordinary);
        }
        // B2401F..B241EA 按地下城编号重定位，索引因筛选变化，不能直接沿用。
        self.selected = self.dungeons.iter().position(|d| Some(d.id) == old);
        if self.selected.is_none() {
            self.difficulty = 0;
            self.selected = self
                .dungeons
                .iter()
                .position(|d| d.minimum_required_level <= i32::from(self.level));
        }
        self.last_hover = None;
        true
    }

    /// 开放登记表内已准备好首房资源的普通地下城，保留等级和材料限制。
    pub fn request(&self) -> Option<dnf_protocol::dungeon::SelectDungeon> {
        let dungeon = self.dungeons.get(self.selected?)?;
        let id = u16::try_from(dungeon.id).ok()?;
        ((dungeon.normal_entry || !dungeon.tower_maps.is_empty())
            && (!self.hell || dungeon.hell_entry)
            && dungeon.minimum_required_level <= i32::from(self.level))
        .then_some(dnf_protocol::dungeon::SelectDungeon {
            dungeon_index: id,
            dungeon_difficulty: if dungeon.tower_maps.is_empty() {self.difficulty} else {0},
            mode: self.hell.into(),
        })
    }

    /// B24750 按普通、悬停、不可选和选中分别取地下城图集的帧。
    pub fn build(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        scene.begin_modal();
        let (path, frame) = &self.map.map_image;
        let background = layout::image(scene, assets, "worldmap-background", path, *frame, [0, 0])?;
        if self.hell {
            // 440656、B24821..B248A9 的底图与五个独立的 Hellfire 实例。
            assets.mount("worldmap-hell-resources.json")?;
            layout::image(
                scene,
                assets,
                "worldmap-hell-background",
                "Interface/SelectDungeonHell.img",
                0,
                [0, 0],
            )?;
            for i in 0..5 {
                let id = scene.add_control(
                    Control::new(
                        format!("worldmap-hell-fire-{i}"),
                        [-29 + 127 * i, 413],
                        Parameters::Animation {
                            path: "worldmap/animation/hellfire.ani".into(),
                        },
                    )?,
                    assets,
                )?;
                // B23399..B233AD 先累加前 i 帧延迟，再定位到相应帧。
                scene.seek_animation(id, i as usize)?;
            }
        }
        let opening = layout::image(scene, assets, "worldmap-opening", SELECT, 16, [0, 0])?;
        let start = scene.document().controls.len();
        let mut hover = Vec::new();
        let mut dim = Vec::new();
        button(
            scene,
            assets,
            "worldmap-start",
            [417, 371],
            [17, 18, 18, 17],
            self.submitted || self.request().is_none(),
        )?;
        button(
            scene,
            assets,
            "worldmap-back",
            [417, 404],
            [20, 21, 21, 20],
            self.submitted,
        )?;
        if self.map.hell_dungeon == Some(1) {
            let toggle = button(
                scene,
                assets,
                "worldmap-hell",
                [474, 335],
                if self.hell {
                    [27, 28, 28, 27]
                } else {
                    [25, 26, 26, 29]
                },
                self.submitted || !self.hell_unlocked,
            )?;
            // B2332C..B23348 的点击区域独立于按钮帧的裁剪范围。
            scene.set_size(toggle, [139, 35])?;
        }
        for (i, d) in self.dungeons.iter().enumerate() {
            if self.selected == Some(i) {
                continue;
            }
            let [x, y] = d.worldmap_info[0];
            let locked = d.minimum_required_level > i32::from(self.level);
            if !locked {
                hover.push((
                    i,
                    layout::additive_image(
                        scene,
                        assets,
                        &format!("worldmap-hover-{i}"),
                        &d.image,
                        3,
                        [0, 0],
                    )?,
                ));
            }
            let icon = layout::image(
                scene,
                assets,
                &format!("worldmap-map-{i}"),
                &d.image,
                if locked { 4 } else { 2 },
                [0, 0],
            )?;
            let warning = layout::image(
                scene,
                assets,
                &format!("worldmap-warning-{i}"),
                WARNING,
                if locked { 7 } else { 6 },
                [x, y - 9],
            )?;
            if locked {
                dim.extend([icon, warning]);
            }
        }
        if let Some(i) = self.selected {
            let d = &self.dungeons[i];
            let [x, y] = d.worldmap_info[1];
            layout::additive_image(
                scene,
                assets,
                "worldmap-selected-light",
                &d.image,
                1,
                [0, 0],
            )?;
            layout::image(scene, assets, "worldmap-selected", &d.image, 0, [0, 0])?;
            // B25396..B253DA：普通难度无遮罩，其余难度从当前地下城图集取帧。
            if self.difficulty != 0 {
                layout::image(
                    scene,
                    assets,
                    "worldmap-difficulty",
                    &d.image,
                    4 + i32::from(self.difficulty),
                    [x, y],
                )?;
            }
            // B25479..B25495：常规标题固定用第 0 帧，提示图中的数字不表示难度。
            layout::image(scene, assets, "worldmap-heading", WARNING, 0, [x, y - 12])?;
            // B254AE..B254E9 在常规标题上方叠加深渊标志。
            if self.hell {
                layout::image(
                    scene,
                    assets,
                    "worldmap-hell-heading",
                    WARNING,
                    12,
                    [x, y - 22],
                )?;
            }
            // B07940 排除塔。B23060 只启用未到边界的按钮。
            if !(11000..=11999).contains(&d.id) {
                button(
                    scene,
                    assets,
                    "worldmap-prev",
                    [x + 61, y + 65],
                    [10, 11, 12, 23],
                    self.difficulty == 0,
                )?;
                button(
                    scene,
                    assets,
                    "worldmap-next",
                    [x + 84, y + 65],
                    [13, 14, 15, 24],
                    self.difficulty
                        >= self
                            .permissions
                            .get(&d.id)
                            .copied()
                            .unwrap_or_default()
                            .min(dnf_protocol::dungeon::MAX_DIFFICULTY),
                )?;
            }
        }
        let content = start..scene.document().controls.len();
        let mut info = Vec::new();
        for (i, d) in self.dungeons.iter().enumerate() {
            let first = scene.document().controls.len();
            dungeon_info(scene, assets, font, i, d, self.rect(i))?;
            info.push(first..scene.document().controls.len());
        }
        // B25D30 与 B25DA1 均从 +60 取同一帧。裁剪偏移已包含右上角坐标。
        let countdown = [
            layout::image(scene, assets, "worldmap-countdown", SELECT, 0, [0, 0])?,
            layout::additive_image(scene, assets, "worldmap-countdown-light", SELECT, 0, [0, 0])?,
        ];
        self.layers = Some(Layers {
            countdown,
            background,
            opening,
            content,
            info,
            locked: dim,
            hover,
        });
        // 反向注册使前面的 WDM 记录在重叠区域优先，视觉仍按原顺序绘制。
        for i in (0..self.dungeons.len()).rev() {
            let [x, y, w, h] = self.rect(i);
            let name = format!("worldmap-dungeon-{i}");
            let d = &self.dungeons[i];
            let id = scene.add_control(
                Control::new(
                    &name,
                    [x, y],
                    Parameters::Button(Button {
                        path: d.image.clone(),
                        frames: [-1; 4],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(id, [w, h])?;
            // B2392F…B2394F 提交后冻结选图操作并清除说明窗口。
            SetEnableControl(scene, id, !(self.submitted))?;
            // B262EE 在 B23520 返回后播放，等级限制由 select 判定，不能提前吞掉命中。
            scene.set_button_audio(id, "", None)?;
        }
        Ok(())
    }
    /// B26150 逐帧查询原选图矩形，鼠标停在地图上等候开场结束时也能产生一次移入。
    fn hovered(&self, scene: &Scene) -> Option<usize> {
        let point = scene.pointer?;
        if !self.accepts_input(scene) {
            return None;
        }
        (0..self.dungeons.len()).find(|&i| crate::input::contains(self.rect(i), point))
    }
    /// 选图业务的按钮、键盘和移入声音统一在开场结束后生效。
    pub(crate) fn accepts_input(&self, scene: &Scene) -> bool {
        !self.submitted
            && scene.window_focused
            && scene.elapsed_ms.saturating_sub(self.opened_ms) >= OPENING_MS
    }
    /// 按地下城序号记录移入，页面重建时控件序号改变不会重新播放。
    pub(crate) fn update_hover(&mut self, scene: &mut Scene) {
        let hovered = self.hovered(scene);
        if hovered != self.last_hover && hovered.is_some() && hovered != self.selected {
            scene.audio.play("MOUSE_OVER");
        }
        self.last_hover = hovered;
    }
    /// B24750 的底图与选项分阶段淡入。控件重建不重置选图开始时钟。
    pub fn update(&mut self, scene: &mut Scene) -> Result<()> {
        let time = scene.elapsed_ms.saturating_sub(self.opened_ms);
        let fade = |ms: u64| (ms.min(300) * 255 / 300) as u8;
        let alpha = fade(time.saturating_sub(OPENING_MS));
        let hovered = self.hovered(scene);
        let layers = self.layers.as_ref().context("worldmap not built")?;
        let remaining = TIMEOUT_MS.saturating_sub(time);
        let counting = !self.submitted && (1..COUNTDOWN_MS).contains(&remaining);
        let second = (remaining / 1000) as i32;
        if counting && self.last_second != Some(second) {
            scene.audio.play("MAP_COUNTDOWN");
            self.last_second = Some(second);
        }
        let flash = u64::from(alpha) * (250_u64.saturating_sub(999 - remaining % 1000)) / 250;
        for (id, opacity) in layers.countdown.into_iter().zip([alpha, flash as u8]) {
            SetVisibleControl(scene, id, counting)?;
            if counting {
                scene.set_image(
                    id,
                    dnf_pvf::ui::parameters::SpriteRef {
                        path: SELECT.into(),
                        frame: second,
                    },
                )?;
                scene.set_alpha(id, opacity)?;
            }
        }
        scene.set_alpha(layers.background, fade(time))?;
        scene.set_alpha(
            layers.opening,
            if time < OPENING_MS {
                fade(time)
            } else {
                255 - alpha
            },
        )?;
        for i in layers.content.clone() {
            scene.set_alpha(scene.id(i)?, alpha)?;
        }
        for &id in &layers.locked {
            scene.set_alpha(id, (u16::from(alpha) * 2 / 3) as u8)?;
        }
        for (i, controls) in layers.info.iter().enumerate() {
            let visible = hovered == Some(i) && alpha > 0;
            for index in controls.clone() {
                SetVisibleControl(scene, scene.id(index)?, visible)?;
            }
        }
        for &(i, id) in &layers.hover {
            scene.set_alpha(id, if hovered == Some(i) { alpha } else { 0 })?;
        }
        Ok(())
    }
}

/// 通知 27 逐席判定，切换模式时按编号保留同一个地下城和难度。
#[test]
fn hellparty_selection_limits() -> Result<()> {
    use dnf_protocol::town::WorldMapSelection;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut map = Selection::load(&assets, 1, 60, 0, |_| true)?;
    for seat in [0u16, 3, u16::MAX] {
        let [lo, hi] = seat.to_le_bytes();
        let body = [19, 0, 0, 0, 1, 1, lo, hi];
        let notice = WorldMapSelection::parse(&body)?;
        assert_eq!(notice.body()?, body);
        map.apply_hell_selection(&notice, [60, 52].into_iter());
        assert!(!map.toggle_hell());
    }
    let notice = WorldMapSelection::parse(&[19, 0, 0, 0, 1, 0])?;
    map.apply_hell_selection(&notice, [58, 51].into_iter());
    assert!(!map.toggle_hell());
    map.apply_hell_selection(&notice, [58, 52].into_iter());
    assert!(map.toggle_hell());
    assert_eq!(map.request().unwrap().mode, 1);
    map.difficulty = 2;
    map.submitted = true;
    assert!(!map.toggle_hell());
    map.submitted = false;
    assert!(map.toggle_hell());
    let request = map.request().unwrap();
    assert_eq!(
        (
            request.dungeon_index,
            request.dungeon_difficulty,
            request.mode
        ),
        (1500, 2, 0)
    );
    let mut locked = Selection::load(&assets, 1, 60, 0, |_| false)?;
    locked.apply_hell_selection(&notice, std::iter::empty());
    assert!(locked.toggle_hell());
    assert!(locked.request().is_none());
    assert!(locked.toggle_hell());
    assert!(locked.request().is_some());
    Ok(())
}

/// 13 号选图使用真实任务筛选和 DGN 登记，三个异界分组不能共享难度和入场份额。
#[test]
fn status_icon_dimension_entry() -> Result<()> {
    use dnf_game::dungeon::DungeonEntry;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut map = Selection::load(&assets, 13, 60, 0, |quest| quest == 5155)?;
    for (group, id) in [(1, 62), (2, 63), (3, 64)] {
        let index = map.dungeons.iter().position(|d| d.id == i32::from(id)).unwrap();
        map.select(index);
        let request = map.request().context("异界地下城缺少可用入口")?;
        assert_eq!(request.dungeon_index, id);
        let dungeon = DungeonEntry::select(&assets.pvf, &map.map, 60, request)?;
        assert_eq!(dungeon.script().dimension_dungeon(), Some((group, 3)));
        assert_eq!(dungeon.script().necessary_party(), Some(4));
        let mut player = dnf_game::jobs::player::PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 0)?;
        let mut projection = dnf_game::character::equipment_effects::StatusProjection::default();
        projection.enter_dungeon(&mut player, &dungeon)?;
        let rate = dungeon.script().exorcism().unwrap().multiplier(0, 0);
        assert_eq!(player.runtime.attributes.exorcism_multiplier, Some(rate));
    }
    let locked = Selection::load(&assets, 13, 60, 0, |_| false)?;
    assert!(locked.dungeons.iter().all(|d| d.id != 64));
    let low = Selection::load(&assets, 13, 59, 0, |_| true)?;
    assert!(low.request().is_none());
    Ok(())
}
