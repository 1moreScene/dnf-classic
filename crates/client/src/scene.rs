//! UI 控件工厂、生命周期和公开操作接口；控件绘制及输入均复用公共机制。
use crate::{
    animation::{Playback, Player},
    assets::{Assets, normalize},
    canvas::Canvas,
    edit::EditBuffer,
    font::Font,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::ui::{
    Control, Document, Parameters,
    parameters::{ListBox, SpriteRef},
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ControlId(pub(crate) usize);
impl ControlId {
    /// 返回当前场景内的稳定序号；销毁后的序号不复用。
    pub fn index(self) -> usize {
        self.0
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub text: String,
    pub value: i64,
    pub enabled: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct State {
    pub alive: bool,
    pub checked: bool,
    pub tab_selected: Option<bool>,
    pub selection: i32,
    pub disabled: bool,
    pub visible: bool,
    pub position: [i32; 2],
    pub size: Option<[i32; 2]>,
    pub alpha: u8,
    pub value: i32,
    pub range_max: u32,
    pub scroll: usize,
    pub items: Vec<Item>,
    pub text: Option<String>,
    pub image: Option<SpriteRef>,
    pub editor: Option<EditBuffer>,
    pub animation: Option<Playback>,
    pub time: [i32; 3],
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Action {
    Activate,
    Check,
    Radio(usize),
    Edit,
    ListRow(usize),
    Combo,
    ScrollUp,
    ScrollDown,
    Thumb,
    Track,
    Disabled,
}
#[derive(Clone, Serialize)]
pub struct Hit {
    pub control: usize,
    pub part: usize,
    pub rect: [i32; 4],
    pub action: Action,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum EventKind {
    Clicked,
    Checked(bool),
    Selection(i32),
    TextChanged(String),
    Submitted(String),
    ValueChanged(i32),
    Focus(bool),
    AnimationFinished,
    AnimationFlag(i16),
    Sound(String),
}
#[derive(Clone, Debug, Serialize)]
pub struct UiEvent {
    pub control: ControlId,
    pub name: String,
    pub kind: EventKind,
}
#[derive(Serialize)]
pub struct Report {
    pub path: String,
    pub controls: usize,
    pub drawn: usize,
    pub pending: Vec<String>,
    pub hits: Vec<Hit>,
    pub states: Vec<State>,
    pub focus: Option<ControlId>,
    pub events: Vec<UiEvent>,
    pub elapsed_ms: u64,
    pub parameters: Vec<Parameters>,
    pub tab_groups: Vec<crate::tabs::TabGroup>,
}

pub struct Scene {
    pub path: String,
    pub(crate) document: Document,
    pub(crate) specs: Vec<Parameters>,
    pub(crate) states: Vec<State>,
    pub pointer: Option<[i32; 2]>,
    pub(crate) pressed: Option<(usize, usize)>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) players: Vec<Option<Player>>,
    pub(crate) focus: Option<ControlId>,
    pub(crate) open_combo: Option<usize>,
    pub(crate) drag: Option<(usize, [i32; 4], i32)>,
    pub(crate) edit_drag: bool,
    pub(crate) events: Vec<UiEvent>,
    pub(crate) elapsed_ms: u64,
    pub(crate) tab_groups: Vec<crate::tabs::TabGroup>,
}

impl Scene {
    /// 读取未改写的原 UI 记录，运行时状态通过专用接口访问。
    pub fn document(&self) -> &Document {
        &self.document
    }
    /// 设置编辑框只读或密码显示，两种标志不改变底层已提交正文。
    pub fn set_edit_mode(&mut self, id: ControlId, read_only: bool, password: bool) -> Result<()> {
        self.id(id.0)?;
        let editor = self.states[id.0]
            .editor
            .as_mut()
            .context("control has no editor")?;
        editor.read_only = read_only;
        editor.password = password;
        Ok(())
    }
    /// 设置图像、数字或动画的 Alpha，保持其他原有颜色通道。
    pub fn set_alpha(&mut self, id: ControlId, alpha: u8) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(
                self.specs[id.0],
                Parameters::Image(_)
                    | Parameters::NumberSet(_)
                    | Parameters::Time(_)
                    | Parameters::Animation { .. }
            ),
            "control has no alpha parameter"
        );
        self.states[id.0].alpha = alpha;
        Ok(())
    }
    /// 直接从完整 PVF 读取 UI，创建全部控件及其各自拥有的播放、编辑和选择状态。
    pub fn new(path: &str, assets: &mut Assets) -> Result<Self> {
        Self::from_document(
            path,
            Document::parse(&assets.pvf.read(&normalize(path))?)?,
            assets,
        )
    }
    /// 从同一记录结构创建程序化 UI，所有控件仍经过原参数映射和公共工厂。
    pub fn from_document(path: &str, document: Document, assets: &mut Assets) -> Result<Self> {
        let controls = document.controls.clone();
        let mut this = Self {
            path: path.into(),
            document: Document {
                encoding: document.encoding,
                controls: Vec::new(),
            },
            specs: Vec::new(),
            states: Vec::new(),
            pointer: None,
            pressed: None,
            hits: Vec::new(),
            players: Vec::new(),
            focus: None,
            open_combo: None,
            drag: None,
            edit_drag: false,
            events: Vec::new(),
            elapsed_ms: 0,
            tab_groups: Vec::new(),
        };
        for control in controls {
            this.add_control(control, assets)?;
        }
        Ok(this)
    }
    /// 创建单个控件并返回稳定句柄，失败时不留下半初始化对象。
    pub fn add_control(&mut self, control: Control, assets: &mut Assets) -> Result<ControlId> {
        let spec = control.parameters()?;
        let mut state = State {
            alive: true,
            checked: false,
            tab_selected: None,
            selection: 0,
            disabled: false,
            visible: control.initially_visible(),
            position: control.position,
            size: None,
            alpha: 255,
            value: 0,
            range_max: 0,
            scroll: 0,
            items: Vec::new(),
            text: None,
            image: None,
            editor: None,
            animation: None,
            time: [0; 3],
        };
        let mut player = None;
        match &spec {
            Parameters::CheckBox { checked, .. } | Parameters::BasicCheckBox { checked } => {
                state.checked = *checked
            }
            Parameters::RadioButton { selection, .. } => state.selection = *selection,
            Parameters::NumberSet(n) => state.value = n.value,
            Parameters::Time(t) => state.value = t.numbers.value,
            Parameters::Animation { path } => {
                let p = Player::new(assets.animation(path)?);
                state.animation = Some(p.state.clone());
                player = Some(p);
            }
            Parameters::EditBox(e) => {
                let text = assets
                    .strings
                    .get(&e.string_id)
                    .with_context(|| format!("native string {} missing", e.string_id))?
                    .clone();
                state.editor = Some(EditBuffer::new(
                    text,
                    e.max_units as usize,
                    e.text_width_limit,
                ));
                state.size = Some(e.size);
            }
            Parameters::VScroll(s) => state.range_max = s.range_max,
            Parameters::BasicListBox(l) => state.selection = l.selection,
            Parameters::BasicComboBox(c) => {
                state.selection = c.list.selection;
                if c.editable {
                    state.editor = Some(EditBuffer::new(
                        String::new(),
                        c.max_units.max(0) as usize,
                        65536,
                    ));
                }
            }
            _ => {}
        }
        let id = ControlId(self.states.len());
        self.document.controls.push(control);
        self.specs.push(spec);
        self.states.push(state);
        self.players.push(player);
        Ok(id)
    }
    /// 按序号取得有效句柄，已经销毁或越界时返回明确错误。
    pub fn id(&self, index: usize) -> Result<ControlId> {
        ensure!(
            self.states.get(index).is_some_and(|s| s.alive),
            "UI control is destroyed or out of range"
        );
        Ok(ControlId(index))
    }
    /// 精确查找控件名称；空名称和重复名称必须由调用方显式使用序号。
    pub fn find(&self, name: &str) -> Result<ControlId> {
        let ids = self.find_all(name);
        ensure!(
            ids.len() == 1,
            "UI name {name:?} matches {} controls",
            ids.len()
        );
        Ok(ids[0])
    }
    /// 返回所有同名的有效控件，不改写空名称或重复名称。
    pub fn find_all(&self, name: &str) -> Vec<ControlId> {
        self.document
            .controls
            .iter()
            .enumerate()
            .filter(|(i, c)| c.name == name && self.states[*i].alive)
            .map(|(i, _)| ControlId(i))
            .collect()
    }
    /// 读取不可变控件状态，避免绕过焦点、事件及输入捕获的生命周期。
    pub fn state(&self, id: ControlId) -> Result<&State> {
        self.id(id.0)?;
        Ok(&self.states[id.0])
    }
    /// 读取具名构造参数，原始参数仍可从 document 取得。
    pub fn parameters(&self, id: ControlId) -> Result<&Parameters> {
        self.id(id.0)?;
        Ok(&self.specs[id.0])
    }
    /// 析构控件持有的播放、编辑和选择状态，不复用销毁后的序号。
    pub fn destroy(&mut self, id: ControlId) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            !self
                .tab_groups
                .iter()
                .any(|g| g.alive && g.tabs.iter().any(|t| t.button == id)),
            "tab header is owned by its group; destroy_tab_group first"
        );
        self.cancel_control_input(id.0);
        self.states[id.0].alive = false;
        self.states[id.0].editor = None;
        self.states[id.0].items.clear();
        self.players[id.0] = None;
        Ok(())
    }
    /// 取消焦点、弹出列表、预编辑及捕获，避免释放事件穿透生命周期。
    pub(crate) fn cancel_control_input(&mut self, index: usize) {
        if self.focus == Some(ControlId(index)) {
            self.set_focus(None);
        }
        if self.pressed.is_some_and(|p| p.0 == index) {
            self.pressed = None;
        }
        if self.drag.is_some_and(|p| p.0 == index) {
            self.drag = None;
        }
        if self.open_combo == Some(index) {
            self.open_combo = None;
        }
    }
    /// 修改可见性；隐藏控件同时退出输入状态。
    pub fn set_visible(&mut self, id: ControlId, value: bool) -> Result<()> {
        self.id(id.0)?;
        if self.set_tab_member_visible(id, value) {
            return Ok(());
        }
        if !value {
            self.cancel_control_input(id.0);
        }
        self.states[id.0].visible = value;
        Ok(())
    }
    /// 修改可用性；禁用控件同时退出输入状态。
    pub fn set_disabled(&mut self, id: ControlId, value: bool) -> Result<()> {
        self.id(id.0)?;
        if value {
            self.cancel_control_input(id.0);
        }
        self.states[id.0].disabled = value;
        Ok(())
    }
    /// 修改位置，子元素及命中区域在下一帧统一更新。
    pub fn set_position(&mut self, id: ControlId, position: [i32; 2]) -> Result<()> {
        self.id(id.0)?;
        self.states[id.0].position = position;
        Ok(())
    }
    /// 修改容器或编辑框尺寸，拒绝负尺寸和无边界分配。
    pub fn set_size(&mut self, id: ControlId, size: [i32; 2]) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            size.iter().all(|v| (0..=4096).contains(v)),
            "UI size outside 0..4096"
        );
        self.states[id.0].size = Some(size);
        Ok(())
    }
    /// 设置标签或编辑框正文，编辑框仍经过公共容量与宽度检查。
    pub fn set_text(&mut self, id: ControlId, text: &str, font: &mut Font) -> Result<()> {
        self.id(id.0)?;
        if let Some(editor) = self.states[id.0].editor.as_mut() {
            let read_only = editor.read_only;
            editor.read_only = false;
            editor.anchor = 0;
            editor.cursor = editor.text.chars().count();
            let result = self.edit_insert(id.0, text, font);
            self.states[id.0]
                .editor
                .as_mut()
                .expect("editor exists")
                .read_only = read_only;
            result?;
        } else {
            ensure!(
                matches!(
                    self.specs[id.0],
                    Parameters::Text(_)
                        | Parameters::BasicButton { .. }
                        | Parameters::TextButton { .. }
                ),
                "control has no text"
            );
            self.states[id.0].text = Some(text.into());
        }
        Ok(())
    }
    /// 更换图片帧，不改变归档中的原始记录。
    pub fn set_image(&mut self, id: ControlId, image: SpriteRef) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::Image(_)),
            "control is not image"
        );
        self.states[id.0].image = Some(image);
        Ok(())
    }
    /// 设置复选框状态并产生一次变更事件。
    pub fn set_checked(&mut self, id: ControlId, value: bool) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(
                self.specs[id.0],
                Parameters::CheckBox { .. } | Parameters::BasicCheckBox { .. }
            ),
            "control is not check box"
        );
        if self.states[id.0].checked != value {
            self.states[id.0].checked = value;
            self.emit(id.0, EventKind::Checked(value));
        }
        Ok(())
    }
    /// 设置单选、列表或组合框选择，允许 -1 清空，禁止越界索引。
    pub fn set_selection(&mut self, id: ControlId, selection: i32) -> Result<()> {
        self.id(id.0)?;
        let count = match &self.specs[id.0] {
            Parameters::RadioButton { options, .. } => options.len(),
            Parameters::BasicListBox(_) | Parameters::BasicComboBox(_) => {
                self.states[id.0].items.len()
            }
            _ => anyhow::bail!("control has no selection"),
        };
        ensure!(
            selection >= -1 && (selection < 0 || (selection as usize) < count),
            "UI selection out of range"
        );
        if selection >= 0 && !self.states[id.0].items.is_empty() {
            ensure!(
                self.states[id.0].items[selection as usize].enabled,
                "UI item is disabled"
            );
        }
        if self.states[id.0].selection != selection {
            self.states[id.0].selection = selection;
            if let Some(text) = self.states[id.0]
                .items
                .get(selection as usize)
                .map(|i| i.text.clone())
                && let Some(editor) = &mut self.states[id.0].editor
            {
                editor.replace(&text);
            }
            self.emit(id.0, EventKind::Selection(selection));
        }
        self.ensure_selection_visible(id.0);
        Ok(())
    }
    /// 替换列表内容，保留业务值和单项可用性，原选择超出范围时清空。
    pub fn set_items(&mut self, id: ControlId, items: Vec<Item>) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(
                self.specs[id.0],
                Parameters::BasicListBox(_) | Parameters::BasicComboBox(_)
            ),
            "control has no items"
        );
        ensure!(items.len() <= 65535, "UI item count exceeds 65535");
        self.states[id.0].items = items;
        self.states[id.0].scroll = 0;
        if self.states[id.0].selection >= self.states[id.0].items.len() as i32 {
            self.set_selection(id, -1)?;
        }
        Ok(())
    }
    /// 设置数字或滚动值；滚动值按最大范围限制。
    pub fn set_value(&mut self, id: ControlId, value: i32) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(
                self.specs[id.0],
                Parameters::NumberSet(_) | Parameters::VScroll(_)
            ),
            "control has no numeric value"
        );
        let value = if matches!(self.specs[id.0], Parameters::VScroll(_)) {
            value
                .max(0)
                .min(self.states[id.0].range_max.min(i32::MAX as u32) as i32)
        } else {
            value
        };
        if self.states[id.0].value != value {
            self.states[id.0].value = value;
            self.emit(id.0, EventKind::ValueChanged(value));
        }
        Ok(())
    }
    /// 修改滚动范围并重新限制当前位置；零范围没有可用箭头与拖动。
    pub fn set_range(&mut self, id: ControlId, maximum: u32) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::VScroll(_)),
            "control is not vscroll"
        );
        self.states[id.0].range_max = maximum;
        self.set_value(id, self.states[id.0].value)
    }
    /// 设置时间显示的三个数字部分；该控件本身没有自行递减的官方更新函数。
    pub fn set_time(&mut self, id: ControlId, parts: [i32; 3]) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::Time(_)),
            "control is not time"
        );
        self.states[id.0].time = parts;
        Ok(())
    }
    /// 控制播放、暂停或重新开始，各控件使用独立播放实例。
    pub fn play_animation(&mut self, id: ControlId, playing: bool, restart: bool) -> Result<()> {
        self.id(id.0)?;
        let p = self.players[id.0]
            .as_mut()
            .context("control is not animation")?;
        if restart {
            p.restart();
        }
        p.state.playing = playing;
        self.states[id.0].animation = Some(p.state.clone());
        Ok(())
    }
    /// 定位动画帧，供业务逻辑及确定性自动化使用。
    pub fn seek_animation(&mut self, id: ControlId, frame: usize) -> Result<()> {
        self.id(id.0)?;
        let p = self.players[id.0]
            .as_mut()
            .context("control is not animation")?;
        p.seek(frame)?;
        self.states[id.0].animation = Some(p.state.clone());
        Ok(())
    }
    /// 推进公共时间，窗口与离屏回放传入同一毫秒增量。
    pub fn advance(&mut self, milliseconds: u64) {
        self.elapsed_ms = self.elapsed_ms.saturating_add(milliseconds);
        for i in 0..self.players.len() {
            if !self.states[i].alive {
                continue;
            }
            let mut emitted = Vec::new();
            if let Some(p) = &mut self.players[i] {
                if !p.started {
                    continue;
                }
                let finished = p.state.finished;
                for index in p.advance(milliseconds) {
                    let f = &p.clip.frames[index];
                    if let Some(flag) = f.flag {
                        emitted.push(EventKind::AnimationFlag(flag));
                    }
                    if let Some(sound) = &f.sound {
                        emitted.push(EventKind::Sound(sound.clone()));
                    }
                }
                if !finished && p.state.finished {
                    emitted.push(EventKind::AnimationFinished);
                }
                self.states[i].animation = Some(p.state.clone());
            }
            for event in emitted {
                self.emit(i, event);
            }
        }
    }
    /// 追加带原名称和句柄的事件，由调用方绑定业务。
    pub(crate) fn emit(&mut self, index: usize, kind: EventKind) {
        self.events.push(UiEvent {
            control: ControlId(index),
            name: self.document.controls[index].name.clone(),
            kind,
        });
    }
    /// 取走事件；控件不会自行发送联机消息。
    pub fn drain_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.events)
    }
    /// 取得列表配置，组合框复用相同的选择和滚动机制。
    pub(crate) fn list_config(&self, index: usize) -> Option<&ListBox> {
        match &self.specs[index] {
            Parameters::BasicListBox(c) => Some(c),
            Parameters::BasicComboBox(c) => Some(&c.list),
            _ => None,
        }
    }
    /// 统一计算实际可见行数，使调整列表高度后的绘制、滚轮和选择保持一致。
    pub(crate) fn visible_rows(&self, index: usize) -> usize {
        let config = self.list_config(index).expect("list config");
        let count = self.states[index].items.len().max(1);
        if matches!(self.specs[index], Parameters::BasicListBox(_))
            && let Some(size) = self.states[index].size
        {
            return (size[1].max(0) as usize / 16).min(count).max(1);
        }
        if config.rows > 0 {
            (config.rows as usize).min(count)
        } else {
            count
        }
    }
    /// 保持当前选中项在可见行范围内。
    pub(crate) fn ensure_selection_visible(&mut self, index: usize) {
        if self.list_config(index).is_none() {
            return;
        }
        let rows = self.visible_rows(index);
        if rows > 0 && self.states[index].selection >= 0 {
            let n = self.states[index].selection as usize;
            if n < self.states[index].scroll {
                self.states[index].scroll = n;
            } else if n >= self.states[index].scroll + rows {
                self.states[index].scroll = n + 1 - rows;
            }
        }
    }
    /// 使用共享路径生成画面、命中区域、状态与事件报告。
    pub fn render(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<Report> {
        self.draw_controls(assets, font, canvas)
    }
}
