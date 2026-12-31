//! UI 控件工厂、生命周期和公开操作接口；控件绘制及输入均复用公共机制。
use dnf_game::global::animation::{
    AnimationSetPause, CreateAnimation, GetAniFrameNumber, GetAnimationFrameIndex, IsEnd,
    ProcAnimation, Rewind, SetAnimationCurrentTimeByFrame,
};
#[cfg(test)]
#[path="scene_darksteel_tests.rs"]
mod darksteel_tests;
use crate::{
    animation::{Playback, Player},
    assets::{Assets, normalize},
    canvas::Canvas,
    edit::{EditBuffer, EditSkin},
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
    /// A564 控件只比较当前命中的编号。场景负责可见、启用、模态范围与逆绘制顺序。
    #[allow(non_snake_case)]
    pub(crate) fn IsOver(self, scene: &Scene) -> bool {
        scene.hit().is_some_and(|(index, _)| self.0 == index)
    }

    /// A576 当前拖动捕获可持续到指针移出，不能用悬停或按住状态推断。
    #[allow(non_snake_case)]
    pub(crate) fn IsDrag(self, scene: &Scene) -> bool {
        scene.drag.is_some_and(|(index, _, _)| self.0 == index)
    }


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
#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) enum TextLayout {
    Popup { selected: bool },
    TextBoxBorder { rgba: [u8; 4] },
    DialogTitle,
    DialogBody { line_gap: i32 },
}

/// 带独立箭头的可编辑组合框。各偏移相对于编辑区，行高由行按钮原图决定。
#[derive(Clone, Debug)]
pub(crate) struct ComboSkin {
    /// 独立底图已经包含编辑区时，不再叠加 WindowCommon 编辑框。
    pub edit_border: bool,
    /// 允许列表预填文本在首次点入编辑区时清空。
    pub clear_on_click: bool,
    pub arrow: dnf_pvf::ui::parameters::Button,
    pub arrow_offset: [i32; 2],
    pub row: dnf_pvf::ui::parameters::Button,
    pub list_offset: [i32; 2],
    pub text_offset: [i32; 2],
}

#[derive(Clone, Debug, Serialize)]
pub struct State {
    /// 原生附加的前层绘制提交门，不序列化或继承到无关控件。
    #[serde(skip)]
    pub(crate) draw_gate:Option<dnf_game::action::DrawGate>,
    pub alive: bool,
    pub checked: bool,
    pub tab_selected: Option<bool>,
    pub selection: i32,
    pub disabled: bool,
    pub visible: bool,
    pub position: [i32; 2],
    pub size: Option<[i32; 2]>,
    pub alpha: u8,
    #[serde(skip)]
    pub(crate) alpha_ref: u8,
    #[serde(skip)]
    pub(crate) image_rgb: [u8; 3],
    #[serde(skip)]
    pub(crate) image_transform: Option<([i32;2],[f32;2])>,
    /// 只有屏幕层在绘制时按当前视口展开，地图物件和界面沿用自己的投影。
    #[serde(skip)]
    pub(crate) screen_placement: Option<dnf_game::character::action_effects::ScreenPlacement>,
    // AD79D0 覆写 ANI 颜色的高字节，独立于控件整体透明度。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) animation_alpha: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) animation_rgb: Option<[Option<u8>; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) animation_color: Option<[u8; 4]>,
    /// 5BA2FA 直接调制纹理颜色并使用 LINEARDODGE，保留源像素的明暗。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) animation_dodge: Option<[u8; 4]>,
    /// AD95AE 绘制原帧之后，AD95E5 再按 +12C 的效果和单色值绘制一遍。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) animation_overlay: Option<(i16, [u8; 4])>,
    /// AD5DA0 的单色开关；关闭时第二次绘制沿用原纹理的 RGB。
    #[serde(skip)]
    pub(crate) animation_overlay_monochrome:bool,
    /// 424A53 的紧凑外观字节，仅在有等级的武器层登记。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) weapon_attribute: Option<u8>,
    pub value: i32,
    pub range_max: u32,
    pub scroll: usize,
    pub items: Vec<Item>,
    /// 礼包列表保留独立的行背景、品级色与操作列，普通列表不附带此布局。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) list_layout: Option<Box<crate::controls::package_item_list::PackageItemList>>,
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) text_layout: Option<TextLayout>,
    pub image: Option<SpriteRef>,
    pub editor: Option<EditBuffer>,
    pub edit_skin: Option<EditSkin>,
    #[serde(skip)]
    pub(crate) combo_skin: Option<std::sync::Arc<ComboSkin>>,
    /// 可选用邮件和决斗场的灰色箭头，保留普通组合框原有四态。
    #[serde(skip)]
    pub(crate) grey_disabled_combo: bool,
    /// 长名称的组合框可单独指定展开宽度，折叠时仍按原控件宽度绘制。
    #[serde(skip)]
    pub(crate) expanded_list_width: Option<i32>,
    /// 带新文字的 NPC 命令沿用 Popup 的图标和三态行背景。
    #[serde(skip)]
    pub(crate) command_caption: bool,
    pub animation: Option<Playback>,
    pub time: [i32; 3],
}
#[allow(non_snake_case)]
impl State {
    /// A572 BC9966 读取控件自身的可见位。窗口层次和模态门另由场景判断。
    pub(crate) fn IsVisible(&self) -> bool {
        self.visible
    }

    /// A573 BC9970 取正向启用位，沿用现有序列化的禁用字段。
    pub(crate) fn IsEnable(&self) -> bool {
        !self.disabled
    }

    /// A581 551620 只写可见位。场景先处理页签归属和隐藏时的输入取消。
    fn SetVisible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// A582 BC9520 启用极性在控件内部换算，场景保留禁用时释放焦点的顺序。
    fn SetEnable(&mut self, enabled: bool) {
        self.disabled = !enabled;
    }

    /// A583 BC99C8 读取布局更新后的控件横坐标，不叠加滚动区局部偏移。
    pub(crate) fn GetXPos(&self) -> i32 {
        self.position[0]
    }

    /// A584 BC99D4 读取控件纵坐标，命中时由请求方叠加子区域偏移。
    pub(crate) fn GetYPos(&self) -> i32 {
        self.position[1]
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Action {
    ItemSlot,
    SkillSlot,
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
    WindowBody,
    WindowTitle,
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
    /// 触屏只切换详情，不派发左键抓取或右键使用。
    ItemInspected(crate::game_ui::item_info::ItemAddress),
    /// 底栏触摸和道具快捷键共用角色的可用性判断。
    TouchQuickItem(crate::game_ui::item_info::ItemAddress),
    ItemRightClicked(crate::game_ui::item_info::ItemAddress),
    ShopItem(u16, u32),
    ShopDrop(crate::game_ui::item_info::ItemAddress),
    UpgradeDrop(crate::game_ui::item_info::ItemAddress),
    ItemPicked(crate::game_ui::item_info::ItemAddress),
    ItemDiscarded(crate::game_ui::item_info::ItemAddress),
    EmblemRemoved(u8),
    ItemDropped {
        source: crate::game_ui::item_info::ItemAddress,
        destination: crate::game_ui::item_info::ItemAddress,
    },
    SkillSlotMoved { from: u8, to: Option<u8> },
    SkillCommandToggled {
        slot: u8,
        skill: i32,
    },
    Clicked,
    RightClicked,
    Checked(bool),
    Selection(i32),
    TextChanged(String),
    Submitted(String),
    ValueChanged(i32),
    Focus(bool),
    AnimationFinished,
    AnimationFlag(i16),
    Sound(String),
    WindowActivated {
        raise: bool,
    },
    WindowMoved([i32; 2]),
}
#[derive(Clone, Debug, Serialize)]
pub struct UiEvent {
    pub control: ControlId,
    pub name: String,
    pub kind: EventKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_generation: Option<u64>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<crate::cursor::CursorReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<crate::help::HelpReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_info: Option<crate::game_ui::skill_info::SkillInfoReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_hover: Option<crate::game_ui::item_info::ItemHover>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_info: Option<crate::game_ui::item_info::ItemInfoReport>,
}

pub struct Scene {
    pub(crate) contact_overlays:Vec<([u16;2],[u8;4])>,
    pub(crate) camera_zoom:Option<(usize,crate::canvas::CameraZoom)>,
    pub(crate) gesture: crate::touch_pad::Gesture,
    pub(crate) touch_controls: bool,
    pub(crate) touch_pad: Option<crate::touch_pad::Overlay>,
    pub(crate) contact: Option<crate::touch_pad::Contact>,
    pub(crate) hud_layout: crate::canvas::hud::HudLayout,
    pub audio: crate::audio::SceneAudio,
    pub path: String,
    pub(crate) document: Document,
    pub(crate) specs: Vec<Parameters>,
    pub(crate) states: Vec<State>,
    pub pointer: Option<[i32; 2]>,
    pub(crate) town_bodies: Vec<crate::town::TownBody>,
    pub(crate) spectra: std::collections::BTreeMap<usize, crate::actor_view::Spectrum>,
    pub(crate) town_npcs: Vec<crate::town::NpcTarget>,
    pub(crate) npc_job: u8,
    pub(crate) town_pressed: bool,
    pub(crate) right_pressed: bool,
    pub(crate) town_click: Option<(u16, [i32; 2])>,
    pub(crate) town_destination: Option<[i32; 2]>,
    pub(crate) dismiss_popup: bool,
    pub(crate) cursor: Option<crate::cursor::CNRDCursor>,
    pub(crate) window_focused: bool,
    /// 窗口模式的横幅命中和绘制共用此标记，预览画布默认关闭。
    pub(crate) windowed: bool,
    /// 场景决定是否允许移动原生窗口，独立于用户设置的显示模式。
    pub(crate) allow_window_drag: bool,
    /// 右上角原生标题占用高度，用于避开项目的帧率与延迟。
    pub(crate) hud_title_height: i32,
    /// 右侧固定面板在场景上占用的宽度，频道、帧率和领取入口一起避让。
    pub(crate) hud_right_reserve: i32,
    /// 本场景两个球的损失区间，每段依次保存原色压暗层和白色闪光层。
    pub(crate) gauge_trails: [Vec<[ControlId; 2]>; 2],
    pub(crate) help_texts: Vec<crate::help::HelpText>,
    pub(crate) scroll_regions: std::collections::BTreeMap<usize, [i32; 4]>,
    pub(crate) scroll_thumb_hover:
        std::collections::BTreeMap<usize, dnf_pvf::ui::parameters::SpriteRef>,
    pub(crate) pressed: Option<(usize, usize)>,
    pub(crate) skill_slots: std::collections::BTreeMap<usize, crate::game_ui::quickslot::SkillSlot>,
    pub(crate) bellatrix_commands: Option<crate::game_ui::quickslot::BellatrixCommands>,
    pub(crate) cursor_action: crate::cursor::CursorAction,
    pub(crate) cancelled_action: Option<crate::cursor::CursorAction>,
    pub(crate) store_position: Option<[i32; 2]>,
    pub(crate) learning_previews: std::collections::BTreeMap<usize, crate::game_ui::skill_info::Preview>,
    /// 数字控件跟随所属按钮的悬停状态切换图集，不额外注册鼠标命中。
    pub(crate) number_hover: std::collections::BTreeMap<usize, (ControlId, dnf_pvf::ui::parameters::NumberSet)>,
    pub(crate) items: crate::game_ui::item_info::ItemLayer,
    pub(crate) skill_info: Option<crate::game_ui::skill_info::SkillInfoWindow>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) players: Vec<Option<Player>>,
    game_players: std::collections::BTreeMap<usize, dnf_game::animation::CNRDAnimation>,
    // 同一人物在城镇与窗口各有独立的主体时钟，不能按变动的层序号识别。
    appearance_groups:
        std::collections::BTreeMap<(String, String), (usize, std::ops::Range<usize>)>,
    // 由外部游戏对象持有时钟的画面，重建时不能覆盖为上次渲染帧。
    synced_animations: std::collections::BTreeSet<usize>,
    /// 定帧附层暂时没有对应帧时保存原可见位，下次有效帧恢复该位。
    empty_game_layers: std::collections::BTreeMap<usize,bool>,
    pub(crate) mirrored_animations: std::collections::BTreeSet<usize>,
    pub(crate) focus: Option<ControlId>,
    pub(crate) open_combo: Option<usize>,
    pub(crate) drag: Option<(usize, [i32; 4], i32)>,
    pub(crate) edit_drag: bool,
    pub(crate) events: Vec<UiEvent>,
    pub(crate) elapsed_ms: u64,
    pub(crate) screen_fade: u8,
    /// 51F090 的地图层边界。屏幕特效和过图遮罩分别由各自的时钟驱动。
    pub(crate) map_layer_end: [usize; 7],
    pub(crate) flashes: Vec<(u8, i16, [u8; 4])>,
    pub(crate) mono_layers: Vec<(u8, i32, u8)>,
    /// 54ECF0 普通层开始到覆盖层结束的控件区间，前后各有一次失明绘制。
    pub(crate) foreground: std::ops::Range<usize>,
    pub(crate) blind: Option<[crate::game_ui::BlindMask; 2]>,
    pub(crate) screen_fade_before: Option<ControlId>,
    /// 在指定控件之前覆盖全屏色，保留下层窗口供模态背景绘制。
    pub(crate) modal_tint: Option<(ControlId, [u8; 4])>,
    /// 按公共时钟更新的透明度，记录半周期及是否反向，不为亮度变化重建窗口。
    pub(crate) alpha_cycles: Vec<(ControlId, u64, [u8; 2])>,
    /// 强化机的四个加色控件只在本次场景内有效，换帧后按新窗口重新登记。
    pub(crate) upgrade_lights: Option<[ControlId; 4]>,
    pub(crate) fullscreen_cutscene: bool,
    /// 只有 TWN/DGN 的插图使用宽幅木框。沿用原控件的存活、显隐和透明度。
    pub(crate) area_cutscene: Option<ControlId>,
    // 当前画面本地玩家的主体控件及世界坐标，不能使用最后绘制的角色代替。
    pub(crate) local_body: Option<(ControlId, [i32; 3])>,
    // 静态 TIL 声明位于同一段控件中，共用本帧镜头。
    pub(crate) tile_controls: std::ops::Range<usize>,
    pub(crate) tile_camera: [i32; 2],
    pub(crate) mobile_wide: bool,
    pub(crate) terrain: Option<crate::town::panorama::View>,
    pub(crate) mobile_edges: std::collections::BTreeMap<usize, Vec<i32>>,
    pub(crate) mobile_backgrounds: std::collections::BTreeSet<usize>,
    // 地图按层及 Y 排序绘制，按原始动画序号保存句柄，供主体和附件直接定位。
    pub(crate) map_animations: Vec<Option<ControlId>>,
    /// 61D8C0 取同帧的场景重力，供各列和附层定位。
    pub(crate) map_gravity: dnf_game::passive_object::MapGravity,
    /// MAP 背景与物件附层各自登记一次。重复列沿用同一 ANI 的时间和裁剪。
    pub(crate) background_periods: std::collections::BTreeMap<usize, crate::map_objects::BackgroundRepeat>,
    pub(crate) actor_objects:
        std::collections::BTreeMap<(u16, u32), crate::map_objects::ActorObjectView>,
    pub(crate) sprite_outlines: std::collections::BTreeMap<usize, [u8; 3]>,
    /// BC3060 给正文控件登记按行匹配的文字与颜色。
    pub(crate) dialog_colors: std::collections::BTreeMap<usize, Vec<(String,[u8;4])>>,
    /// 9F80A1 的绘制时偏移只作用于图像，不修改布局或命中区。
    pub(crate) jitter_images: std::collections::BTreeSet<usize>,
    pub(crate) sprite_styles: std::collections::BTreeMap<usize, crate::canvas::SpriteStyle>,
    /// 触屏面板和无图按钮共用控件的层次、透明度、位置及裁剪。
    pub(crate) touch_sprites: std::collections::BTreeMap<usize, crate::assets::Sprite>,
    /// 活动视频和普通图像共用画布、裁剪与纹理生命周期。
    pub(crate) video_frame: Option<(ControlId, crate::assets::Sprite)>,
    /// 人物状态先于 HUD 生成，触屏模式在主界面按优先级和展开状态统一排版。
    pub(crate) touch_statuses: Vec<crate::game_ui::TouchStatus>,
    /// 余次、弹药等 CustomUI 数据只在当前帧等待触屏物品栏确定上沿。
    pub(crate) touch_counted_gauges: Vec<dnf_game::jobs::common::CountedGauge>,
    /// 当前画幅和角色触控方案下需要为摇杆、技能环和按钮留出的圆。
    pub(crate) touch_status_controls: Vec<[i32; 3]>,
    /// 职业读条和库存的控件范围与静止时矩形，待本帧按键和物品栏定位后统一避让。
    pub(crate) touch_skill_groups: Vec<(std::ops::Range<usize>, [i32; 4])>,
    /// 窄屏队伍条、怪物血量和决斗席位按实际占用向下推移状态栏和聊天页签。
    pub(crate) touch_status_top: i32,
    /// 决斗场血条的实际下沿，触控键与倒计时都不能进入已用席位。
    pub(crate) touch_pvp_bottom: i32,
    pub(crate) touch_pvp_counter: Option<[i32; 4]>,
    /// 血条下方通知的垂直中心。顶部放不下时，菜单也排在这一行。
    pub(crate) touch_pvp_toolbar_y: Option<i32>,
    /// 经典席位靠左后，右上角足够放下三个完整触控区才使用这个菜单中心。
    pub(crate) touch_pvp_menu: Option<[i32; 2]>,
    /// 本机参战角色的姓名锚点，包含镜头、保护条避让和震屏偏移。
    pub(crate) touch_head: Option<[i32; 2]>,
    /// 个人生存战的信息页签与正文沿用相同动画位置，公告在它左边折行。
    pub(crate) touch_pvp_info: Option<[i32; 2]>,
    pub(crate) touch_pvp_revival: Option<[i32; 2]>,
    pub(crate) touch_chat_top: i32,
    pub(crate) hit_draws: Vec<crate::hit_layers::HitDraw>,
    pub(crate) map_particles: Vec<crate::town::ParticleDraw>,
    /// 只有可见且存活的参战者登记。三类保护各自触发还需的实际 HP，无对应阶段时留空。
    pub(crate) pvp_protection: std::collections::BTreeMap<u16, [Option<i32>; 3]>,
    pub(crate) shadows: crate::shadow::GroundShadows,
    pub(crate) actor_effects: std::collections::BTreeMap<usize, crate::actor_view::BodyEffects>,
    pub(crate) tab_groups: Vec<crate::tabs::TabGroup>,
    pub(crate) tiled_images: std::collections::BTreeSet<usize>,
    /// 文本行的业务点击区域独立于字形宽度，由窗口在原命中矩形注册。
    pub(crate) activation_rects: std::collections::BTreeMap<usize, [i32; 4]>,
    /// 可点击行的悬停图像随鼠标逐帧判定，受所在窗口和模态范围限制。
    pub(crate) activation_hover: std::collections::BTreeMap<usize, dnf_pvf::ui::parameters::Image>,
    pub(crate) visual_clips: std::collections::BTreeMap<usize, [i32; 4]>,
    pub(crate) modal_start: usize,
    /// 引导窗口只遮挡覆盖处的技能格高亮，实际输入仍受 modal_start 限制。
    pub(crate) tutorial_cover: Option<ControlId>,
    pub(crate) control_windows: Vec<crate::control_windows::ControlWindow>,
    pub(crate) control_window_focus: Option<usize>,
    pub(crate) control_window_drag: Option<(usize, [i32; 2])>,
}

impl Scene {
    /// AD7F30 的末参为 1 时同步到各个附层，当前帧结束后随场景释放。
    pub(crate) fn contact_overlay(&self, target: [u16;2]) -> Option<(i16,[u8;4])> {
        self.contact_overlays.iter().rev().find(|(id,_)| *id == target).map(|(_,color)| (2,*color))
    }

    /// 控件构建阶段还没有画布，按当前窗口和场景是否留边取得屏幕效果的可见范围。
    pub(crate) fn screen_view(&self) -> crate::town::mobile::ScreenView {
        use crate::town::mobile;
        mobile::ScreenView::new(self.mobile_wide && !self.fullscreen_cutscene, mobile::width())
    }

    /// 左侧预留三枚通知，右侧在触控设置按钮前留出间隔。窄屏可能没有空档。
    pub(crate) fn touch_header_space(&self) -> [i32; 2] {
        let view = self.screen_view();
        [view.left + 364, view.left + view.width - self.hud_right_reserve - 250]
    }

    /// 从旧坐标的右边界到当前可交互区域右边界的距离。
    pub(crate) fn right_offset(&self) -> i32 {
        let view = self.screen_view();
        view.left + view.width - crate::town::VIEW_WIDTH
    }

    /// 左侧控件以视口首列为原点，奇数宽度下两侧的扩展量可能相差一列。
    pub(crate) fn align_left_from(&mut self, first: usize) {
        if self.mobile_wide && !self.fullscreen_cutscene {
            let offset = crate::town::mobile::inset();
            for state in &mut self.states[first..] {
                state.position[0] -= offset;
            }
        }
    }

    /// 一组右侧控件共用原始相对布局，在计算裁剪、文字和命中前整体右移。
    pub(crate) fn align_right_from(&mut self, first: usize) {
        self.shift_group_x(first, self.right_offset());
    }

    /// 顶部状态区贴可用场景右侧，固定面板本身仍贴整幅画面右边。
    pub(crate) fn align_hud_right_from(&mut self, first: usize) {
        self.shift_group_x(first, self.right_offset() - self.hud_right_reserve);
    }

    /// 控件绘制和点击命中均使用移动后的状态坐标。
    fn shift_group_x(&mut self, first: usize, shift: i32) {
        if shift != 0 {
            for state in &mut self.states[first..] {
                state.position[0] += shift;
            }
        }
    }

    /// 为场景安装同一指针所有者，窗口业务只提供原管理器的常驻槽条件。
    pub fn set_cursor(&mut self, cursor: crate::cursor::CNRDCursor) {
        self.cursor = Some(cursor);
    }
    /// 指针在有效游戏视口内且窗口有焦点时接管系统指针，空闲隐藏不交还系统箭头。
    pub fn cursor_owns_pointer(&self) -> bool {
        (self.cursor.is_some() || self.fullscreen_cutscene)
            && self.window_focused
            && crate::global::window::IsMousePtInWindowRect(self.pointer)
    }
    /// 页面切换仍保留平台指针位置与焦点；仅同一场景的指针对象续接按键和空闲状态。
    pub fn inherit_pointer_input(&mut self, previous: &Self) {
        if self.touch_controls && self.path == previous.path && previous.window_focused
            && self.fullscreen_cutscene == previous.fullscreen_cutscene
            && (self.modal_start == 0) == (previous.modal_start == 0)
            && self.cursor_action == previous.cursor_action
        {
            self.gesture.clone_from(&previous.gesture);
        }
        self.pointer = previous.pointer;
        self.contact = previous.contact;
        self.window_focused = previous.window_focused;
        self.right_pressed = previous.right_pressed
            && !previous.fullscreen_cutscene
            && self.path == previous.path
            && self.modal_start == 0
            && previous.modal_start == 0;
        self.town_pressed = previous.town_pressed
            && self.path == previous.path
            && self.modal_start == 0
            && previous.modal_start == 0;
        if self.path == previous.path
            && let (Some(cursor), Some(previous)) = (&mut self.cursor, &previous.cursor)
        {
            cursor.inherit(previous);
        }
    }
    /// 当前编辑控件拥有文字输入，页面热键必须先尊重编辑和输入法所有权。
    pub fn is_editing(&self) -> bool {
        self.focus
            .and_then(|id| self.states[id.0].editor.as_ref())
            .is_some()
    }
    /// 将后续注册的控件设为当前模态输入范围，保留底层绘制和业务禁用状态。
    pub fn begin_modal(&mut self) {
        self.cancel_item_drag();
        self.modal_start = self.document.controls.len();
        self.cursor_action = Default::default();
        self.cancelled_action = None;
        self.store_position = None;
        self.tutorial_cover = None;
        self.right_pressed = false;
        self.town_pressed = false;
        self.town_click = None;
        self.town_destination = None;
        self.set_focus(None);
        self.pressed = None;
        self.drag = None;
        self.edit_drag = false;
        self.open_combo = None;
        self.control_window_drag = None;
        self.control_window_focus = None;
    }
    /// 判断当前编辑对象是否仍在输入法预编辑中，供页面快捷键共同遵循。
    pub fn is_composing(&self) -> bool {
        self.focus
            .and_then(|id| self.states[id.0].editor.as_ref())
            .is_some_and(|e| !e.preedit.is_empty())
    }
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
    /// 让编辑框按完整 UTF-8 字节校验，常规 UI 编辑框仍沿用 UTF-16 容量。
    pub(crate) fn require_exact_utf8(&mut self, id: ControlId) -> Result<()> {
        self.id(id.0)?;
        self.states[id.0]
            .editor
            .as_mut()
            .context("control has no editor")?
            .exact_utf8 = true;
        Ok(())
    }
    /// 设置原 CNEdit 的正文颜色，未指定时继续采用公共编辑框默认颜色。
    pub fn set_edit_color(&mut self, id: ControlId, rgba: [u8; 4]) -> Result<()> {
        self.id(id.0)?;
        self.states[id.0]
            .editor
            .as_mut()
            .context("control has no editor")?
            .color = Some(rgba);
        Ok(())
    }
    /// 保留原皮肤宽度和 UTF-16 容量，允许正文随光标水平滚动。
    pub fn set_edit_scrollable(&mut self, id: ControlId) -> Result<()> {
        self.id(id.0)?;
        self.states[id.0]
            .editor
            .as_mut()
            .context("control has no editor")?
            .pixel_limit = 65536;
        Ok(())
    }
    /// 为代码创建的普通编辑框设置原 CNEdit 三段皮肤，不改写 PVF 的单图背景声明。
    pub fn set_edit_skin(
        &mut self,
        id: ControlId,
        skin: Option<EditSkin>,
        assets: &mut Assets,
    ) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::EditBox(_)),
            "control is not a standalone edit box"
        );
        if let Some(skin) = &skin {
            ensure!(
                skin.frames.iter().all(|frame| *frame >= 0),
                "negative edit skin frame"
            );
            for frame in skin.frames {
                let sprite = assets.sprite(&skin.path, frame)?;
                ensure!(
                    sprite.width > 0 && sprite.height > 0,
                    "empty edit skin frame"
                );
            }
        }
        self.states[id.0].edit_skin = skin;
        Ok(())
    }
    /// 设置图像、数字或动画的 Alpha，保持其他原有颜色通道。
    pub fn set_alpha(&mut self, id: ControlId, alpha: u8) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(
                self.specs[id.0],
                Parameters::Image(_)
                    | Parameters::Button(_)
                    | Parameters::TextButton { .. }
                    | Parameters::NumberSet(_)
                    | Parameters::Time(_)
                    | Parameters::Animation { .. }
            ),
            "control has no alpha parameter"
        );
        self.states[id.0].alpha = alpha;
        Ok(())
    }
    /// 独立 UI 预览允许使用整幅宽屏，游戏内页面仍按各自背景和地图决定可见范围。
    pub fn enable_wide_preview(&mut self) {
        self.mobile_wide = true;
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
            audio: Default::default(),
            path: path.into(),
            document: Document {
                encoding: document.encoding,
                controls: Vec::new(),
            },
            specs: Vec::new(),
            states: Vec::new(),
            pointer: None,
            contact: None,
            hud_layout: Default::default(),
            gesture: Default::default(),
            touch_controls: assets.touch_controls,
            touch_pad: None,
            town_bodies: Vec::new(),
            spectra: Default::default(),
            town_npcs: Vec::new(),
            npc_job: u8::MAX,
            town_pressed: false,
            right_pressed: false,
            town_click: None,
            town_destination: None,
            dismiss_popup: false,
            cursor: None,
            window_focused: true,
            windowed: false,
            allow_window_drag: true,
            hud_title_height: 0,
            hud_right_reserve: 0,
            gauge_trails: Default::default(),
            help_texts: Vec::new(),
            scroll_regions: Default::default(),
            scroll_thumb_hover: Default::default(),
            pressed: None,
            skill_slots: Default::default(),
            bellatrix_commands: None,
            cursor_action: Default::default(),
            cancelled_action: None,
            store_position: None,
            learning_previews: Default::default(),
            number_hover: Default::default(),
            items: Default::default(),
            skill_info: None,
            hits: Vec::new(),
            players: Vec::new(),
            focus: None,
            open_combo: None,
            drag: None,
            edit_drag: false,
            events: Vec::new(),
            elapsed_ms: 0,
            screen_fade: 0,
            map_layer_end: [0; 7],
            flashes: Vec::new(),
            mono_layers: Vec::new(),
            screen_fade_before: None,
            modal_tint: None,
            alpha_cycles: Vec::new(),
            upgrade_lights: None,
            fullscreen_cutscene: false,
            area_cutscene: None,
            local_body: None,
            foreground: 0..0,
            blind: None,
            tile_controls: 0..0,
            tile_camera: [0; 2],
            mobile_wide: false,
            terrain: None,
            mobile_edges: Default::default(),
            mobile_backgrounds: Default::default(),
            map_animations: vec![],
            actor_objects: Default::default(),
            dialog_colors: Default::default(),
            jitter_images: Default::default(),
            sprite_styles: Default::default(),
            touch_sprites: Default::default(),
            video_frame: None,
            touch_statuses: Default::default(),
            touch_counted_gauges: Default::default(),
            touch_status_controls: Default::default(),
            touch_skill_groups: Default::default(),
            touch_status_top: 79,
            touch_pvp_bottom: 0,
            touch_pvp_counter: None,
            touch_pvp_toolbar_y: None,
            touch_pvp_menu: None,
            touch_head: None,
            touch_pvp_info: None,
            touch_pvp_revival: None,
            touch_chat_top: 98,
            sprite_outlines: Default::default(),
            hit_draws: Vec::new(),
            contact_overlays:Vec::new(),
            camera_zoom:None,
            map_particles: Vec::new(),
            pvp_protection: Default::default(),
            shadows: Default::default(),
            actor_effects: Default::default(),
            game_players: Default::default(),
            appearance_groups: Default::default(),
            synced_animations: Default::default(),
            empty_game_layers: Default::default(),
            mirrored_animations: Default::default(),
            tab_groups: Vec::new(),
            tiled_images: Default::default(),
            background_periods: Default::default(),
            map_gravity: Default::default(),
            activation_rects: Default::default(),
            activation_hover: Default::default(),
            visual_clips: Default::default(),
            modal_start: 0,
            tutorial_cover: None,
            control_windows: Vec::new(),
            control_window_focus: None,
            control_window_drag: None,
        };
        for control in controls {
            this.add_control(control, assets)?;
        }
        Ok(this)
    }
    /// 创建单个控件并返回稳定句柄，失败时不留下半初始化对象。
    pub fn add_control(&mut self, control: Control, assets: &mut Assets) -> Result<ControlId> {
        let spec = control.parameters()?;
        self.add_prepared(control, spec, assets)
    }

    /// 静态图块可复用已解析参数，控件状态与普通入口完全相同。
    pub(crate) fn add_prepared(
        &mut self, control: Control, spec: Parameters, assets: &mut Assets,
    ) -> Result<ControlId> {
        let mut state = State {
            draw_gate:None,
            alive: true,
            checked: false,
            tab_selected: None,
            selection: 0,
            disabled: false,
            visible: control.initially_visible(),
            position: control.position,
            size: None,
            alpha: 255,
            alpha_ref: 0,
            image_rgb: [255; 3],
            image_transform: None,
            screen_placement: None,
            animation_alpha: None,
            animation_rgb: None,
            animation_color: None,
            animation_dodge: None,
            animation_overlay: None,
            animation_overlay_monochrome:true,
            weapon_attribute: None,
            value: 0,
            range_max: 0,
            scroll: 0,
            items: Vec::new(),
            text: None,
            text_layout: None,
            list_layout: None,
            image: None,
            editor: None,
            edit_skin: None,
            combo_skin: None,
            grey_disabled_combo: false,
            expanded_list_width: None,
            command_caption: false,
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
        self.states[id.0].animation = None;
        self.players[id.0] = None;
        self.game_players.remove(&id.0);
        self.synced_animations.remove(&id.0);
        self.mirrored_animations.remove(&id.0);
        self.tiled_images.remove(&id.0);
        self.background_periods.remove(&id.0);
        self.visual_clips.remove(&id.0);
        Ok(())
    }
    /// 取消焦点、弹出列表、预编辑及捕获，避免释放事件穿透生命周期。
    pub(crate) fn cancel_control_input(&mut self, index: usize) {
        self.audio.cancel_hover(index);
        if self.focus == Some(ControlId(index)) {
            self.set_focus(None);
            self.edit_drag = false;
        }
        if self.pressed.is_some_and(|p| p.0 == index) {
            self.pressed = None;
        }
        if ControlId(index).IsDrag(self) {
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
        self.states[id.0].SetVisible(value);
        Ok(())
    }
    /// 修改可用性；禁用控件同时退出输入状态。
    pub fn set_disabled(&mut self, id: ControlId, value: bool) -> Result<()> {
        self.id(id.0)?;
        if value {
            self.cancel_control_input(id.0);
        }
        self.states[id.0].SetEnable(!value);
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
    /// 将代码创建的图像作为有界平铺区域使用，复用原 IMG 像素和裁剪规则。
    pub fn set_image_tiling(&mut self, id: ControlId, size: [i32; 2]) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::Image(_)),
            "tiling requires an image"
        );
        self.set_size(id, size)?;
        self.tiled_images.insert(id.0);
        Ok(())
    }
    /// 程序化文字控件保存自己的绘制参数，不改变 PVF 的九整数结构或下一控件的字体。
    pub(crate) fn set_text_layout(&mut self, id: ControlId, layout: TextLayout) -> Result<()> {
        ensure!(
            matches!(self.parameters(id)?, Parameters::Text(_)),
            "expected label"
        );
        self.states[id.0].text_layout = Some(layout);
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
                        | Parameters::BasicComboBox(_)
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

    /// BCBC60 在指定锚点缩放静态图，与 ANI 共用像素采样和裁剪。
    pub(crate) fn set_image_scale(
        &mut self,
        id: ControlId,
        anchor: [i32; 2],
        scale: [f32; 2],
    ) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::Image(_)),
            "expected image"
        );
        self.states[id.0].image_transform = Some((anchor, scale));
        Ok(())
    }

    /// 原公共渲染器的矩形裁剪投影；区域相对控件原点，HUD、冷却和其他图像共用。
    pub fn set_image_clip(&mut self, id: ControlId, clip: Option<[i32; 4]>) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(self.specs[id.0], Parameters::Image(_)),
            "control is not an image"
        );
        self.set_clip(id, clip)
    }
    /// 图片与动画共用相对控件原点的窗口裁剪，移动父窗口时边界跟随同一个控件位置。
    pub fn set_clip(&mut self, id: ControlId, clip: Option<[i32; 4]>) -> Result<()> {
        self.id(id.0)?;
        ensure!(
            matches!(
                self.specs[id.0],
                Parameters::Image(_) | Parameters::Animation { .. }
            ),
            "control has no visual clip consumer"
        );
        if let Some(rect) = clip {
            ensure!(rect[2] >= 0 && rect[3] >= 0, "negative image clipping size");
            self.visual_clips.insert(id.0, rect);
        } else {
            self.visual_clips.remove(&id.0);
        }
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
        self.states[id.0].list_layout = None;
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
        if let Some(clock) = self.game_players.get_mut(&id.0) {
            let finished = !restart && IsEnd(clock);
            if restart {
                Rewind(clock, self.elapsed_ms as i32)?;
            }
            let entered = AnimationSetPause(clock, !playing, self.elapsed_ms as i32)?;
            let newly_finished = !finished && IsEnd(clock);
            return self.apply_game_animation(id.0, entered, newly_finished);
        }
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
        if let Some(clock) = self.game_players.get_mut(&id.0) {
            ensure!(frame < clock.clip.frames.len(), "ANI seek out of range");
            let mut entered = SetAnimationCurrentTimeByFrame(
                clock,
                i32::try_from(frame)?,
                self.elapsed_ms as i32,
            )?;
            // 原定位后由当前帧检查选择实际帧；暂停中的定位可能已经完成这次选择。
            entered.extend(ProcAnimation(clock, self.elapsed_ms as i32)?);
            let newly_finished = IsEnd(clock);
            return self.apply_game_animation(id.0, entered, newly_finished);
        }
        let p = self.players[id.0]
            .as_mut()
            .context("control is not animation")?;
        p.seek(frame)?;
        self.states[id.0].animation = Some(p.state.clone());
        Ok(())
    }
    /// 将角色 ANI 绑定到已通过原机器码对照的游戏时钟，所有附加层保留独立循环状态。
    pub fn use_game_animation(
        &mut self,
        id: ControlId,
        assets: &mut Assets,
        mirrored: bool,
    ) -> Result<()> {
        self.id(id.0)?;
        let Parameters::Animation { path } = &self.specs[id.0] else {
            anyhow::bail!("control is not animation");
        };
        let clock = CreateAnimation(assets.game_animation(path)?, self.elapsed_ms as i32)?;
        self.synced_animations.remove(&id.0);
        self.game_players.insert(id.0, clock);
        if mirrored {
            self.mirrored_animations.insert(id.0);
        } else {
            self.mirrored_animations.remove(&id.0);
        }
        self.advance_game_animations()
    }
    /// 城镇的穿戴层有自己的游戏时钟，外部同步的装备层共用主体时刻。
    pub(crate) fn has_game_clock(&self, index: usize) -> bool {
        self.game_players.contains_key(&index)
    }

    /// ADE170 对一组角色图层设定同一播放速度，保留时间轴和局部循环状态。
    pub(crate) fn set_game_speed(&mut self, id: ControlId, percent: f32) -> Result<()> {
        let clock = self.game_players.get_mut(&id.0).context("missing game animation")?;
        let entered = clock.setSpeedRate(percent, self.elapsed_ms as i32)?;
        self.apply_game_animation(id.0, entered, false)
    }

    /// 4A7231 → AD9230 递归读取常驻层的当前缓存。4DBD90 仅同步共有帧的延迟，
    /// 超出短层的部分由其自身时钟处理，非循环动画停在末帧。定帧残影仍走 AD8BD0。
    pub(crate) fn sync_equipment_layer(
        &mut self,
        id: ControlId,
        assets: &mut Assets,
        clock: &dnf_game::animation::CNRDAnimation,
        mirrored: bool,
        scale: f32,
    ) -> Result<()> {
        self.id(id.0)?;
        let player = self.players[id.0].as_ref().context("control is not animation")?;
        let count = player.clip.frames.len();
        if count == 0 || count == GetAniFrameNumber(clock) {
            return self.sync_game_layer(id, clock, mirrored, scale);
        }
        let Parameters::Animation { path } = &self.specs[id.0] else {
            anyhow::bail!("control is not animation");
        };
        let layer = clock.sample_equipment_layer(assets.game_animation(path)?)?;
        self.sync_game_animation(id, &layer, mirrored, scale)
    }

    /// AD8030/AD8BD0 的定帧附层越界时不画本层，其余层仍消费同一个主体帧号。
    pub(crate) fn sync_game_layer(
        &mut self,
        id: ControlId,
        clock: &dnf_game::animation::CNRDAnimation,
        mirrored: bool,
        scale: f32,
    ) -> Result<()> {
        self.id(id.0)?;
        let player = self.players[id.0]
            .as_ref()
            .context("control is not animation")?;
        if player
            .clip
            .frames
            .get(GetAnimationFrameIndex(clock).unwrap_or(0))
            .is_none()
        {
            self.empty_game_layers
                .entry(id.0)
                .or_insert(self.states[id.0].IsVisible());
            self.states[id.0].SetVisible(false);
            self.game_players.remove(&id.0);
            self.synced_animations.insert(id.0);
            return Ok(());
        }
        self.sync_game_animation(id,clock,mirrored,scale)
    }

    /// 绘制实际角色持有的时钟；不会另建一个会自行推进的 UI 动作实例。
    pub fn sync_game_animation(
        &mut self,
        id: ControlId,
        clock: &dnf_game::animation::CNRDAnimation,
        mirrored: bool,
        scale: f32,
    ) -> Result<()> {
        self.id(id.0)?;
        let player = self.players[id.0]
            .as_mut()
            .context("control is not animation")?;
        ensure!(scale.is_finite(), "nonfinite animation scale");
        player.apply_game_frame(clock)?;
        if let Some(rgb)=clock.rgb_override {
            self.states[id.0].animation_rgb=Some(rgb.map(Some));
        }
        if let Some(visible)=self.empty_game_layers.remove(&id.0) {
            self.states[id.0].SetVisible(visible);
        }
        self.states[id.0].animation = Some(player.state.clone());
        self.game_players.remove(&id.0);
        self.synced_animations.insert(id.0);
        if mirrored {
            self.mirrored_animations.insert(id.0);
        } else {
            self.mirrored_animations.remove(&id.0);
        }
        player.visual_scale = scale;
        Ok(())
    }
    /// 推进、暂停和定位共用同一游戏帧消费者，保留实际进入帧的声音、标志及结束通知。
    fn apply_game_animation(
        &mut self,
        index: usize,
        entered: Vec<usize>,
        newly_finished: bool,
    ) -> Result<()> {
        let clock = self
            .game_players
            .get(&index)
            .context("game animation missing")?;
        let player = self.players[index]
            .as_mut()
            .context("game visual missing")?;
        player.apply_game_frame(clock)?;
        self.states[index].animation = Some(player.state.clone());
        let events: Vec<_> = entered
            .into_iter()
            .flat_map(|frame| {
                let frame = &player.clip.frames[frame];
                frame
                    .flag
                    .map(EventKind::AnimationFlag)
                    .into_iter()
                    .chain(frame.sound.clone().map(EventKind::Sound))
            })
            .collect();
        for event in events {
            self.emit(index, event);
        }
        if newly_finished {
            self.emit(index, EventKind::AnimationFinished);
        }
        Ok(())
    }
    /// 公共游戏帧消费者同时更新图像与帧通知，不借用控件播放器的循环截断策略。
    fn advance_game_animations(&mut self) -> Result<()> {
        let ids: Vec<_> = self.game_players.keys().copied().collect();
        for index in ids {
            if !self.states[index].alive {
                continue;
            }
            let clock = self
                .game_players
                .get_mut(&index)
                .expect("game animation registered");
            let finished = IsEnd(clock);
            let entered = ProcAnimation(clock, self.elapsed_ms as i32)?;
            let newly_finished = !finished && IsEnd(clock);
            self.apply_game_animation(index, entered, newly_finished)?;
        }
        Ok(())
    }
    /// 公共控制器读取同一个场景时钟，粒子和界面无需另建可能偏移的计时起点。
    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    /// 推进公共时间，窗口与离屏回放传入同一毫秒增量。
    pub fn advance(&mut self, milliseconds: u64) {
        self.elapsed_ms = self.elapsed_ms.saturating_add(milliseconds);
        for i in 0..self.players.len() {
            if !self.states[i].alive {
                continue;
            }
            if self.game_players.contains_key(&i) {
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
        if let EventKind::Sound(tag) = &kind {
            self.audio.play(tag);
        }
        let window_generation = self
            .control_window(index)
            .map(|window| self.control_windows[window].generation);
        self.events.push(UiEvent {
            control: ControlId(index),
            name: self.document.controls[index].name.clone(),
            kind,
            window_generation,
        });
    }
    /// 取走事件；控件不会自行发送联机消息。
    pub fn drain_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.events)
    }
    /// 记录一个外观实例的主体与整组图层，包含主体之前的负优先级武器层。
    pub(crate) fn register_appearance(
        &mut self,
        name: &str,
        motion: &str,
        body: usize,
        layers: std::ops::Range<usize>,
    ) {
        self.appearance_groups
            .insert((name.into(), motion.into()), (body, layers));
    }
    /// 程序化页面重排时保留同名同路径动画的时间轴，新装备层跟随原主体的动作进度。
    pub fn inherit_animations(&mut self, previous: &Self) -> Result<()> {
        for trail in self.spectra.values_mut() {
            trail.inherit(previous);
        }
        self.elapsed_ms = previous.elapsed_ms;
        // 旧动画按绘制顺序消费。地图层通常同序，逆序存放后每次只需匹配并弹出末项。
        // 重排时仍从最早的可用实例开始，重复名称、重复路径都不能复用同一个时钟。
        let mut available: Vec<_> = previous
            .players
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(i, player)| {
                (player.is_some()
                    && previous.states[i].alive
                    && !previous.synced_animations.contains(&i))
                .then_some(i)
            })
            .collect();
        for index in 0..self.states.len() {
            let Parameters::Animation { path } = &self.specs[index] else {
                continue;
            };
            if !self.states[index].alive || self.synced_animations.contains(&index) {
                continue;
            }
            let name = &self.document.controls[index].name;
            let game_clock = self.game_players.contains_key(&index);
            let old = available.iter().rposition(|&at| {
                previous.document.controls[at].name == *name
                    && matches!(
                        &previous.specs[at],
                        Parameters::Animation { path: old_path } if old_path == path
                    )
                    && previous.game_players.contains_key(&at) == game_clock
            });
            if let Some(slot) = old {
                let old = available.remove(slot);
                self.players[index] = previous.players[old].clone();
                self.states[index].animation = previous.states[old].animation.clone();
                if let Some(clock) = previous.game_players.get(&old) {
                    self.game_players.insert(index, clock.clone());
                }
            } else if let Some(clock) = self.game_players.get_mut(&index) {
                // 换装会增删图层或改变层序。只继承同一实例同一动作的时间，切换动作从零开始。
                let body = self
                    .appearance_groups
                    .iter()
                    .find(|(_, (_, layers))| layers.contains(&index))
                    .and_then(|(key, _)| previous.appearance_groups.get(key))
                    .and_then(|(id, _)| previous.game_players.get(id));
                let now = self.elapsed_ms as i32;
                Rewind(clock, now)?;
                if let Some(body) = body {
                    let elapsed = body.frame_start_ms.wrapping_add(body.frame_elapsed_ms());
                    clock.seek_elapsed(elapsed, now)?;
                    ProcAnimation(clock, now)?;
                    // 立即更新本次绘制，跳过定位途中已经过去的音效和帧通知。
                    self.apply_game_animation(index, Vec::new(), false)?;
                }
            }
        }
        Ok(())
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
            let rows = if self.states[index].list_layout.is_some() {
                crate::controls::package_item_list::rows_in(size[1])
            } else {
                size[1].max(0) as usize / 16
            };
            return rows.min(count).max(1);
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
        self.render_scene(assets, font, canvas, true)
    }

    /// 实时窗口沿用完整绘制与命中登记，仅省略导出报告所需的整页状态快照。
    pub(crate) fn render_frame(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<Report> {
        self.render_scene(assets, font, canvas, false)
    }

    /// 离屏整帧与已有外层帧共用宽屏原点，避免省略报告时漏掉坐标平移或嵌套录制。
    fn render_scene(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        snapshot: bool,
    ) -> Result<Report> {
        // 完整游戏场景统一使用宽屏。独立小图块和控件纹理不受此限制。
        #[cfg(test)]
        assert!(
            canvas.height < crate::town::mobile::HEIGHT as usize || canvas.width * 3 > canvas.height * 4,
            "场景测试必须使用宽屏，当前为 {}×{}", canvas.width, canvas.height
        );
        font.begin_frame();
        self.advance_game_animations()?;
        let record = canvas.mobile_surface && !canvas.recording;
        if record {
            canvas.begin_frame();
        }
        let report = self.draw_controls(assets, font, canvas, snapshot);
        canvas.camera_zoom=None;
        if record {
            canvas.finish_frame();
        }
        report
    }
}

/// 地图与 HUD 重排时，同名同路径的多份动画按原次序分别继承，外部同步和已销毁实例不参与。
#[cfg(test)]
#[test]
fn inherit_reordered_animation_instances() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let path = crate::dungeon::pvp::COUNT_PATH;
    let build = |assets: &mut Assets, names: &[&str]| -> Result<Scene> {
        let controls = names
            .iter()
            .map(|&name| Control::new(name, [0, 0], Parameters::Animation { path: path.into() }))
            .collect::<Result<Vec<_>>>()?;
        Scene::from_document(
            "test",
            Document {
                encoding: "utf-8-bom",
                controls,
            },
            assets,
        )
    };
    let mut old = build(&mut assets, &["a", "a", "b", "a", "a", "a"])?;
    for i in 0..6 {
        old.seek_animation(ControlId(i), i + 1)?;
    }
    old.destroy(ControlId(0))?;
    old.use_game_animation(ControlId(1), &mut assets, false)?;
    let clock = CreateAnimation(assets.game_animation(path)?, 0)?;
    old.sync_game_animation(ControlId(4), &clock, false, 1.)?;
    let mut next = build(&mut assets, &["b", "a", "a", "a", "a"])?;
    next.sync_game_animation(ControlId(1), &clock, false, 1.)?;
    next.inherit_animations(&old)?;
    let frames: Vec<_> = next
        .players
        .iter()
        .flatten()
        .map(|p| p.state.frame)
        .collect();
    assert_eq!(frames, [3, 0, 4, 6, 0]);
    Ok(())
}

/// AD8BD0的显式附层帧越界只隐藏该层；真实主体时钟的越界仍报错，防止掩盖错误来源。
#[cfg(test)]
#[test]
fn noirpera_fighter_equipment_missing_layer_frame() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let path = crate::dungeon::pvp::COUNT_PATH;
    let mut scene = Scene::from_document(
        "native-equipment-frame",
        Document {
            encoding: "utf-8-bom",
            controls: vec![Control::new(
                "layer",
                [0, 0],
                Parameters::Animation { path: path.into() },
            )?],
        },
        &mut assets,
    )?;
    let player = scene.players[0].as_mut().unwrap();
    std::sync::Arc::make_mut(&mut player.clip)
        .frames
        .truncate(1);
    let mut clock = CreateAnimation(assets.game_animation(path)?, 0)?;
    clock.frame = Some(1);
    assert!(
        scene
            .sync_game_animation(ControlId(0), &clock, false, 1.)
            .is_err()
    );
    scene.sync_game_layer(ControlId(0), &clock, false, 1.)?;
    assert!(!scene.states[0].visible);
    let mut font=Font::new(assets.font()?)?;
    let mut canvas=Canvas::new(32,32)?;
    scene.render(&mut assets,&mut font,&mut canvas)?;
    let mut blank=Scene::from_document("native-equipment-empty",Document {encoding:"utf-8-bom",controls:vec![]},&mut assets)?;
    let mut baseline=Canvas::new(32,32)?;
    blank.render(&mut assets,&mut font,&mut baseline)?;
    assert_eq!(canvas.pixels,baseline.pixels);
    clock.frame=Some(0);
    scene.sync_game_layer(ControlId(0),&clock,false,1.)?;
    assert!(scene.states[0].visible);
    Ok(())
}

#[cfg(test)]
#[path = "scene_members_test.rs"]
mod members_test;
