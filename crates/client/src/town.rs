//! 公共城镇场景加载和绘制；房间使用 TWN → MAP → TIL/ANI，不在页面中拼接专用背景。
use dnf_game::global::animation::{CreateAnimation, IsEnd, ProcAnimation, Rewind};
use dnf_game::global::object::{GetYPos, IsMyControlObject};
mod background;
mod tile_layer;
pub(crate) mod panorama;
pub(crate) mod mobile;
mod cutscene;
#[cfg(test)]
mod background_test;
mod effects;
mod power_statue;
mod disguise;
mod ghost;
mod waiting;
pub(crate) mod draw_order;
pub(crate) use draw_order::Key as DrawKey;
pub(crate) mod presence;
use crate::{actor_view::ActorView, assets::Assets, font::Font, layout, scene::Scene};
use anyhow::{Context, Result, bail, ensure};
use dnf_game::particle_scene::{Particle, ParticleScene, Visual};
use dnf_game::{
    character::input::CharacterInputBindings,
    character::movement::MovementDirection,
    command::CNCommandChecker,
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    passive_object::PassiveObject,
    virtual_character::{CNRDVirtualCharacter, TownMotionState, encode_direction},
    world::CNRDMap,
};
use dnf_protocol::town::AreaState;
use dnf_pvf::{
    town::{Layer, Map, Tile, Town, resolve},
    ui::{Control, Document, Parameters},
};
pub use presence::TownPlayer;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub use dnf_game::world::{VIEW_WIDTH, WORLD_Y_OFFSET};
/// 原 4918C0 的普通图块步距。
pub const TILE_WIDTH: i32 = 224;

/// 已由场景 PTL 推进的独立图像。在下一控件前逐张提交，保留各自的取样、混色与先后顺序。
pub(crate) struct ParticleDraw {
    pub before: usize,
    pub clip: std::sync::Arc<crate::animation::Clip>,
    pub frame: usize,
    pub position: [i32; 2],
    pub offset: [i32; 2],
    pub style: crate::canvas::SpriteStyle,
}

/// 953F3F 通过 ADE260 构造的普通层落点动画。
const MOVE_DESTINATION_MARK: &str = "Common/Etc/Animation/MoveDestinationMark.ani";

/// 普通层按脚底排序后的角色。拾取使用主体位置，描边覆盖该角色整组 LAY。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TownBody {
    pub actor: u16,
    pub body: crate::scene::ControlId,
    pub first: usize,
    pub end: usize,
}

/// 4A2D10 使用脚点投影，避免 ANI 的负缩放或透明帧改变可点范围。
#[derive(Clone, Copy)]
pub(crate) struct NpcTarget {
    pub control: crate::scene::ControlId,
    pub index: Option<u32>,
    pub rect: [i32; 4],
    pub head: i32,
    pub skills: u8,
    pub post_box: bool,
    pub quest_cursor: bool,
    pub mark_rect: Option<[i32; 4]>,
}

impl NpcTarget {
    /// 560890 将 8FACD5 的职业技能表转入 +108，A6BC69 只对头顶区域检查本职业。
    pub fn teaches(self, job: u8, y: i32) -> bool {
        // 4A2DE5 在上边界相等时保留命中，但仍按主体处理。
        self.overhead(y) && job < 7 && self.skills & (1 << job) != 0
    }

    /// 953A28、953A44 分开头顶快捷入口和主体菜单。
    pub fn overhead(self, y: i32) -> bool {
        y > self.rect[1] && y < self.head
    }
}

/// 城镇悬停对象的图层范围。NPC 直接使用自己的 ANI，不参与玩家名单和组队。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TownTarget {
    Player(TownBody),
    Npc(crate::scene::ControlId, crate::cursor::CursorHover),
}

impl TownTarget {
    /// 4A7055 在第一个可见外观层之前绘制整组单色轮廓。
    pub(crate) fn first(self) -> usize {
        match self {
            Self::Player(user) => user.first,
            Self::Npc(id, _) => id.index(),
        }
    }

    /// B20A56 使用城镇时钟，BC6012 将低字节 9B 送到红通道。切换目标不重启周期。
    pub(crate) fn draw_hover(
        self,
        scene: &Scene,
        assets: &mut Assets,
        canvas: &mut crate::canvas::Canvas,
    ) -> Result<()> {
        let phase = crate::animation::triangle_phase(scene.elapsed_ms, 500)?;
        let alpha = 100 + (255 - 100) * phase / 500;
        let (body, end) = match self {
            Self::Player(user) => (user.body, user.end),
            Self::Npc(id, _) => (id, id.index() + 1),
        };
        let opacity = scene.states[body.index()].alpha;
        crate::actor_view::draw_body_outline(
            scene,
            self.first()..end,
            assets,
            canvas,
            [155, 255, 0, (alpha * u64::from(opacity) / 255) as u8],
        )
    }
}

#[derive(Serialize)]
pub struct TownScene {
    pub entry: AreaState,
    pub(crate) agit_origin: Option<[u8; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cutscene: Option<cutscene::TownCutscene>,
    #[serde(skip)]
    entered_town: bool,
    #[serde(flatten)]
    pub world: MapScene,
    #[serde(skip)]
    last_gate: Option<usize>,
    pvp_seats: [Option<u16>; 8],
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    waiting: BTreeMap<u16, waiting::Fighter>,
    #[serde(skip)]
    storage: Option<dnf_pvf::town::StorageNpc>,
    #[serde(skip)]
    residents: Vec<(usize, dnf_pvf::npc::Npc)>,
    pub player: CNRDVirtualCharacter,
    pub motion: TownMotionState,
    #[serde(skip)]
    destination_mark: Option<dnf_game::animation::CNRDAnimation>,
    #[serde(skip)]
    pub(crate) local_level: u8,
    #[serde(skip)]
    pub(crate) local_growth: Option<u8>,
    #[serde(skip)]
    effects: effects::AttachedAnimations,
    #[serde(skip)]
    career: crate::appearance::career::Effects,
    #[serde(skip)]
    ghosts: BTreeMap<u16, ghost::GhostMotion>,
    pub players: BTreeMap<u16, TownPlayer>,
    #[serde(skip)]
    pub(crate) creatures: BTreeMap<u16, crate::creature::Pet>,
    #[serde(skip)]
    pub(crate) balloon: crate::game_ui::MessageBalloon,
    pub party: Option<dnf_protocol::party::Party>,
    #[serde(skip)]
    identities: BTreeMap<u16, (dnf_protocol::Character, dnf_protocol::town::Disguise)>,
    #[serde(skip)]
    disguise_until: Option<u64>,
    #[serde(skip)]
    pub(crate) private: bool,
    #[serde(skip)]
    checker: CNCommandChecker,
    #[serde(skip)]
    input_devices: BindingInputContext,
    #[serde(skip)]
    pub(crate) touch_input: crate::touch_pad::Input,
    #[serde(skip)]
    input_bindings: CharacterInputBindings,
    #[serde(skip)]
    appearances: Option<[crate::appearance::AppearanceMotion; 2]>,
    #[serde(skip)]
    last_tick_ms: u64,
    #[serde(skip)]
    sent_position: Option<([i32; 2], bool)>,
}
impl std::ops::Deref for TownScene {
    type Target = MapScene;
    /// 城镇的共享场景字段仍按原路径提供。
    fn deref(&self) -> &Self::Target {
        &self.world
    }
}
impl std::ops::DerefMut for TownScene {
    /// 修改相机、粒子等共享场景状态。
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.world
    }
}

/// 4A7513、4A771B 的地面图像。与地面附层一同排序，投影不扣对象高度。
pub(crate) struct GroundImage {
    pub position: [i32; 2],
    pub alpha: u8,
    pub name: String,
    pub path: &'static str,
    pub frame: i32,
    pub offset: [i32; 2],
}

impl GroundImage {
    /// 4CE0E2、5014C7、63E85F、6C11D0 共用首帧和固定偏移，不继承主体朝向或比例。
    pub(crate) fn flying_monster_mark(name: String, position: [i32; 2]) -> Self {
        Self {
            position,
            name,
            path: "Monster/FlyingMonsterMark.img",
            frame: 0,
            offset: [-252, -260],
            alpha: 255,
        }
    }
}

/// 城镇和地下城都按 MAP 资源原点装入，不在地下城创建城镇虚拟角色。
#[derive(Serialize)]
pub struct MapScene {
    #[serde(skip)]
    pub(crate) mobile_wide: bool,
    #[serde(skip)]
    mobile_town: mobile::TownEdges,
    #[serde(skip)]
    pub(crate) mobile_edges: std::collections::BTreeMap<usize, Vec<i32>>,
    #[serde(skip)]
    draw_order:std::cell::RefCell<draw_order::Order>,
    #[serde(skip)]
    pub(crate) traps: Option<crate::map_objects::MapTraps>,
    #[serde(skip)]
    pub object_scene: dnf_game::passive_object::visibility::ObjectScene,
    #[serde(skip)]
    pub(crate) shadow_type: dnf_game::character::character_entry::ShadowType,
    pub map_path: String,
    /// 通知 29 的迷宫格，普通城镇和决斗场没有地下城房间坐标。
    #[serde(skip)]
    pub(crate) room_position: Option<[u8; 2]>,
    pub map: Map,
    /// 保留 MAP 原始声明，场景装入时一次性解析绘制路径与滚动层锚点。
    #[serde(skip)]
    map_visuals: Vec<dnf_pvf::town::MapAnimation>,
    #[serde(skip)]
    tile_columns: Vec<tile_layer::TileColumn>,
    pub tiles: Vec<Tile>,
    pub extended_tiles: Vec<Tile>,
    #[serde(skip)]
    particles: dnf_game::particle_scene::ParticleScene,
    #[serde(skip)]
    pub(crate) particle_start: Option<u64>,
    pub camera: [i32; 2],
    // 54C7B2 的绘制视点只持续本帧，下次跟随继续使用未经缩放的死区。
    camera_before_zoom:Option<[i32;2]>,
    pub(crate) camera_zoom:Option<crate::canvas::CameraZoom>,
    pub objects: Vec<crate::map_objects::MapObject>,
    #[serde(skip)]
    pub(crate) collision_map: CNRDMap,
    #[serde(skip)]
    pub(crate) actor_visibility:
        BTreeMap<(u16, u32), dnf_game::passive_object::visibility::Transparency>,
}
impl MapScene {
    /// 通道对象与已合并的通行表由地下城提供，普通地图直接使用图块声明。
    pub(crate) fn load(
        assets: &mut Assets,
        map_path: String,
        map: Map,
        extra: Vec<crate::map_objects::MapObject>,
        collision: Option<CNRDMap>,
    ) -> Result<Self> {
        Self::load_in_scene(assets, map_path, map, extra, collision, Default::default())
    }
    /// 赛事、学校及观察者各自读取场景条件，切换地图时不沿用上张地图的透明度。
    pub fn load_in_scene(
        assets: &mut Assets,
        map_path: String,
        map: Map,
        extra: Vec<crate::map_objects::MapObject>,
        collision: Option<CNRDMap>,
        object_scene: dnf_game::passive_object::visibility::ObjectScene,
    ) -> Result<Self> {
        let load_tiles = |paths: &[String]| {
            paths
                .iter()
                .map(|p| Tile::parse(&assets.pvf.read(&resolve(&map_path, p)?)?))
                .collect::<Result<Vec<_>>>()
        };
        let tiles = load_tiles(&map.tiles)?;
        let extended_tiles = load_tiles(&map.extended_tiles)?;
        let map_visuals = background::resolve_animations(assets, &map_path, &map)?;
        let mut objects = crate::map_objects::MapObject::load_in_scene(
            assets,
            &map.passive_objects,
            object_scene,
        )?;
        // 地下城在建房时已经登记了 MAP 物件。其他入口直接复用本次绘制加载的声明。
        let refresh_events = collision.is_some() && object_scene.event.is_some();
        let mut collision_map = collision.unwrap_or_else(|| CNRDMap {
            original_gate_cells: Default::default(),
            tiles: tiles.iter().map(|t| t.pass_type.clone()).collect(),
            extended_tiles: extended_tiles.iter().map(|t| t.pass_type.clone()).collect(),
            virtual_movable_area: map.virtual_movable_area.clone(),
            passive_objects: objects.iter().filter_map(|o| o.collision.clone()).collect(),
        });
        // 预建的通行表使用普通活动条件，切换活动时以当前筛选后的 MAP 行重新登记。
        if refresh_events {
            collision_map.passive_objects = objects.iter().filter_map(|o| o.collision.clone()).collect();
        }
        collision_map
            .passive_objects
            .extend(extra.iter().filter_map(|o| o.collision.clone()));
        objects.extend(extra);
        let mut world = dnf_game::passive_object::ObjectWorld::default();
        let mut particles = dnf_game::particle_scene::ParticleScene::default();
        let frame = assets.effect_monitor.frame(assets.options.game.0[3]);
        particles.configure(frame, &assets.particle_random);
        for object in &objects {
            for path in &object.particles {
                particles.emit_map_object(
                    &assets.pvf, path, object.position, object.id,
                    &object.declaration.int_data, tiles.len() as i32 * TILE_WIDTH,
                )?;
            }
        }
        particles.advance(&assets.pvf, &mut world, 0)?;
        Ok(Self {
            draw_order:Default::default(),
            traps: objects
                .iter()
                .any(|o| o.dynamic())
                .then(Default::default),
            object_scene,
            shadow_type: dnf_game::character::character_entry::ShadowType::from_map(&map),
            map_path,
            mobile_wide: false,
            mobile_town: Default::default(),
            mobile_edges: Default::default(),
            room_position: None,
            map,
            map_visuals,
            tile_columns: tile_layer::TileColumn::prepare(&tiles, &extended_tiles, &collision_map)?,
            tiles,
            extended_tiles,
            collision_map,
            actor_visibility: Default::default(),
            particles,
            objects,
            particle_start: None,
            camera: [0, 0],
            camera_before_zoom:None,
            camera_zoom:None,
        })
    }
}

impl TownScene {
    /// 从当前 PVF 的 gate 区域装入地图和图块，预先验证本次场景消费者的边界。
    pub fn load(assets: &mut Assets, town_id: u8, actor_id: u16) -> Result<Self> {
        let entry = dnf_game::town::login_entry(&assets.pvf, town_id, actor_id)?;
        Self::enter(assets, entry)
    }
    /// 登录和 AREA_USERS 确认后的过门共用实例安装，网络坐标与通行修正后的角色坐标分开。
    pub fn enter(assets: &mut Assets, entry: AreaState) -> Result<Self> {
        Self::install_area(assets, entry, None)
    }
    /// B213C0 保存原区域，首次安装和已经确认的区域变更共用目标 TWN。
    fn install_area(
        assets: &mut Assets,
        entry: AreaState,
        previous: Option<&Self>,
    ) -> Result<Self> {
        let (path, town) = Town::load_with_path(&assets.pvf, entry.town)?;
        let area = town.area(entry.area)?;
        let (map_path, map) = Map::load(&assets.pvf, area)?;
        let mut world = MapScene::load(assets, map_path, map, Vec::new(), None)?;
        if mobile::active() {
            world.enable_mobile_town(assets)?;
        }
        let map = &world.map;
        let collision_map = &world.collision_map;
        let position = collision_map.town_entry_position(entry.position.map(i32::from));
        let last_gate = dnf_game::town::gate_at(map, position);
        assets.mount("npc-resources.json")?;
        let mut residents = Vec::new();
        let mut storage = None;
        for (index, placement) in map.npcs.iter().enumerate() {
            let npc = dnf_pvf::npc::Npc::load(&assets.pvf, placement.id.try_into()?)?;
            if npc.role("[item storage]") == Some(0) {
                storage = Some(dnf_pvf::town::StorageNpc::from_npc(
                    npc,
                    placement.position,
                )?);
            } else {
                residents.push((index, npc));
            }
        }
        let mut result = Self {
            agit_origin: dnf_game::town::agit_origin(
                previous.map(|old| &old.entry), previous.and_then(|old| old.agit_origin), entry.town,
            ),
            residents,
            storage,
            entered_town: previous.is_some_and(|old| old.entered_town),
            cutscene: cutscene::TownCutscene::on_entry(
                previous,
                entry.town,
                area.is_gate(),
                &path,
                &town,
            )?,
            // 原运动记录构造 5237C0 与重置 5225C0 将 +34 初始朝向设为 1（右）。
            player: CNRDVirtualCharacter::entered(position, MovementDirection::Right)?,
            ghosts: Default::default(),
            destination_mark: None,
            local_level: 0,
            local_growth: None,
            effects: Default::default(),
            career: Default::default(),
            motion: TownMotionState {
                facing: MovementDirection::Right,
                moving: false,
            },
            world,
            players: BTreeMap::new(),
            balloon: Default::default(),
            party: None,
            identities: BTreeMap::new(),
            disguise_until: None,
            private: area.is_gate(),
            // 按键历史属于角色会话。保留相反方向的按下顺序，不能在新地图按键号重新排序。
            checker: match previous {
                Some(old) => old.checker.clone(),
                None => {
                    CNCommandChecker::from_key_index(&assets.pvf.read("skill/rdarkeyindex.dat")?)?
                }
            },
            input_devices: previous
                .map(|old| old.input_devices.clone())
                .unwrap_or_default(),
            touch_input: Default::default(),
            input_bindings: previous.map_or_else(CharacterInputBindings::fixed, |old| {
                old.input_bindings.clone()
            }),
            appearances: None,
            last_tick_ms: 0,
            creatures: BTreeMap::new(),
            sent_position: None,
            entry,
            last_gate,
            pvp_seats: [None; 8],
            waiting: BTreeMap::new(),
        };
        result.follow_world(position);
        Ok(result)
    }
    /// B1E4A0 记住入场时脚下的门；B20920 只分派刚进入的矩形。
    pub fn entered_gate(&mut self) -> Option<[i32; 6]> {
        let next = dnf_game::town::gate_at(&self.map, self.player.position());
        if next == self.last_gate {
            return None;
        }
        self.last_gate = next;
        next.map(|i| self.map.town_movable_area[i])
    }
    /// 地图切换时沿用角色装备和物理按键状态，动作实例与门记录由新区域重新建立。
    pub fn change_area(&mut self, assets: &mut Assets, entry: AreaState) -> Result<()> {
        let mut new = Self::install_area(assets, entry, Some(self))?;
        new.party = self.party;
        new.local_level = self.local_level;
        new.local_growth = self.local_growth;
        new.appearances = self.appearances.take();
        new.effects.costume = self.effects.costume.take();
        new.disguise_until = self.disguise_until;
        if let Some(motions) = &new.appearances {
            new.career = crate::appearance::career::Effects::load(assets, motions[0].career)?;
        }
        new.player.speed_multiplier = self.player.speed_multiplier;
        new.player.facing = self.player.facing;
        new.motion.facing = self.player.facing;
        *self = new;
        Ok(())
    }
    /// 两个动作预先解析并缓存装备层，逐帧位置更新不重新读取 CHR/LAY。
    pub fn prepare_player(
        &mut self,
        assets: &mut Assets,
        character: &dnf_protocol::Character,
    ) -> Result<()> {
        let motions = presence::load_motions(assets, character)?;
        self.career = crate::appearance::career::Effects::load(assets, motions[0].career)?;
        self.appearances = Some(motions);
        Ok(())
    }
    /// 角色移动读取同一账号设置中的四个方向，换键时清掉旧扫描码。
    pub(crate) fn apply_keys(&mut self, map: &dnf_protocol::options::KeyMap) {
        self.clear_input();
        self.input_bindings = CharacterInputBindings::configured(map, false);
    }
    /// 平台提交物理方向键；原扫描码表、设备绑定、历史和相反方向选择由公共输入层消费。
    pub fn key_state(&mut self, key: &str, down: bool) -> bool {
        if self.object_scene.observer {
            return false;
        }
        let Some(index) = dnf_game::input::keyboard_setting(key)
            .map(i32::from)
            .filter(|index| {
                self.input_bindings
                    .keys
                    .iter()
                    .any(|(&logical, binding)| binding.key == *index
                        && (logical <= dnf_game::character::input::LogicalKey::Right as i32
                            || (!self.waiting.is_empty() && logical == dnf_game::character::input::LogicalKey::Jump as i32)))
            })
        else {
            return false;
        };
        self.input_devices.primary.set_key(index, down);
        true
    }
    /// 等待确认与打开选图时冻结位移，恢复时不补算暂停时间。
    pub fn pause(&mut self, now: u64) {
        self.last_tick_ms = now;
        // 4B3037 依据方向而非速度切回静止动作，恢复输入时不能再取暂停前的方向。
        self.player.directions = [MovementDirection::Stopped; 2];
        self.motion = self.player.motion_state();
        self.player.cancel_move_to();
        for axis in &mut self.player.axes {
            axis.velocity = 0.;
        }
    }
    /// 窗口失焦清除平台仍按住的快照，避免缺少松键事件使角色永久移动。
    pub fn clear_input(&mut self) {
        self.touch_input=Default::default();
        self.input_devices.secondary=None;
        self.player.cancel_move_to();
        self.input_devices.primary.current_scan_codes.clear();
        self.input_devices.primary.previous_scan_codes.clear();
    }
    /// 953E67..953FFB 使用释放时的镜头确定落点。搜索失败不改动先前的目标和动画。
    pub(crate) fn move_to_screen_point(
        &mut self,
        point: [i32; 2],
        assets: &mut Assets,
        now_ms: u64,
    ) -> Result<bool> {
        let world = self.ground_position(point);
        let Some(target) = self.collision_map.town_movable_position(world) else {
            return Ok(false);
        };
        // 953F16..953FF6 复用同一落点对象，每次有效释放都从首帧重新播放。
        let mark = if let Some(mark) = &mut self.destination_mark {
            Rewind(mark, now_ms as i32)?;
            mark
        } else {
            assets.mount("town-move-resources.json")?;
            self.destination_mark.insert(CreateAnimation(
                assets.game_animation(MOVE_DESTINATION_MARK)?,
                now_ms as i32,
            )?)
        };
        ProcAnimation(mark, now_ms as i32)?;
        self.player.move_to(target)?;
        Ok(true)
    }

    /// 落点 ANI 独立于行走时钟，走到目标或方向键接管都不会截断它。
    pub(crate) fn advance_destination_mark(&mut self, now_ms: u64) -> Result<bool> {
        let Some(mark) = self.destination_mark.as_mut().filter(|mark| !IsEnd(mark)) else {
            return Ok(false);
        };
        let changed = !ProcAnimation(mark, now_ms as i32)?.is_empty();
        Ok(changed || IsEnd(mark))
    }

    /// 使用连续的会话时钟读取方向，地图和动画时钟可以在过门时归零。
    fn sample_movement(&mut self, session_ms: u64, accepts_input: bool) -> Result<()> {
        self.touch_input.bind(&mut self.input_devices,&self.input_bindings);
        let held = self.input_bindings.pressed_keys(&self.input_devices);
        let empty = BTreeSet::new();
        self.checker.update(
            session_ms as i32,
            if accepts_input { &held } else { &empty },
        )?;
        self.input_devices.primary.finish_frame();
        if !accepts_input {
            self.player.cancel_move_to();
        } else if let Some(stick)=self.touch_input.stick {
            return self.player.update_stick(stick);
        }
        self.player.update_local_input(&self.checker)
    }

    /// 只根据仍然按住的方向初始化新区域的速度和动作，位置使用新门的落点。
    pub(crate) fn resume_movement(
        &mut self,
        now_ms: u64,
        session_ms: u64,
        accepts_input: bool,
    ) -> Result<()> {
        self.last_tick_ms = now_ms;
        self.sample_movement(session_ms, accepts_input)?;
        self.motion = self.player.motion_state();
        Ok(())
    }

    /// 原对象帧序：旧速度物理积分、既有方向选择朝向/动作、新输入更新速度、保存上一帧坐标。
    pub fn advance_player(
        &mut self,
        now_ms: u64,
        session_ms: u64,
        accepts_input: bool,
    ) -> Result<bool> {
        let elapsed = now_ms
            .checked_sub(self.last_tick_ms)
            .context("town clock moved backwards")?;
        let before = (self.player.position(), self.motion);
        self.player
            .advance_physics(i32::try_from(elapsed)?, Some(&self.world.collision_map))?;
        self.motion = self.player.motion_state();
        self.sample_movement(session_ms, accepts_input)?;
        self.player.finish_tick();
        self.last_tick_ms = now_ms;
        self.world.follow_world(self.player.position());
        Ok(before != (self.player.position(), self.motion))
    }
    /// 原 4B2110 只以坐标及当前 ANI 身份决定是否发送；单独方向或速度变化不会触发。
    pub fn pending_position(&self) -> Result<Option<dnf_protocol::town::PositionUpdate>> {
        if self.sent_position == Some((self.player.position(), self.motion.moving)) {
            return Ok(None);
        }
        Ok(Some(dnf_protocol::town::PositionUpdate {
            position: self.player.position().map(|value| value as u16),
            direction: encode_direction(self.player.network_directions())?,
            speed: self.player.network_speed(),
        }))
    }
    /// 命令成功交给会话队列后更新发送缓存，失败不丢失待同步位置。
    pub fn position_submitted(&mut self) {
        self.sent_position = Some((self.player.position(), self.motion.moving));
    }
}
impl MapScene {
    /// 复用 48F8D0 的相机死区，范围由普通图块数量和 4918C0 决定。
    pub fn follow(&mut self, position: [u16; 2]) {
        self.follow_world(position.map(i32::from));
    }
    /// 摄像机使用原整数世界坐标，不能先按网络 u16 截断而把负坐标移到地图另一端。
    pub(crate) fn follow_world(&mut self, position: [i32; 2]) {
        if let Some(base)=self.camera_before_zoom.take(){self.camera=base;}
        self.camera_zoom=None;
        let x = position[0] - self.camera[0];
        if x < 270 {
            self.camera[0] += x - 270;
        } else if x > 369 {
            self.camera[0] += x - 370;
        }
        self.camera[0] = self.camera[0].clamp(
            0,
            (self.tiles.len() as i32 * TILE_WIDTH - VIEW_WIDTH).max(0),
        );
        // 48F8D0 纵向跟随区间 160..240，只有完整的扩展图块行增加相机范围。
        let y = position[1] - self.camera[1];
        self.camera[1] = (self.camera[1] + y - y.clamp(160, 240))
            .clamp(0, self.collision_map.extension_rows() as i32 * 120);
    }
    /// 54C3AB..54C8DB 先求跟随视点，再限幅到地图，越界的差值用于修正放大中心。
    pub(crate) fn apply_zoom(&mut self,frame:dnf_game::jobs::player::ZoomFrame,actor:[i32;3]){
        if frame.scale==1. {return;}
        let [x,y,z]=frame.center;
        let [px,py,pz]=actor;
        let point=[if x == -1 {px}else{x}, if y == -1 || z == -1 {py}else{y}, if y == -1 || z == -1 {pz}else{z}];
        let base=self.camera;
        self.camera_before_zoom=Some(base);
        let mut desired=base;
        if frame.follow {
            let to=[point[0]-VIEW_WIDTH/2,point[1]-point[2]-WORLD_Y_OFFSET];
            let limits=[(self.tiles.len() as i32 * TILE_WIDTH - VIEW_WIDTH).max(0),self.collision_map.extension_rows() as i32*WORLD_Y_OFFSET];
            for i in 0..2 {
                desired[i]=(f64::from(base[i])+f64::from(to[i]-base[i])*frame.progress) as i32;
                self.camera[i]=desired[i].clamp(0,limits[i]);
            }
        }
        let mut center=self.screen_position(point,Layer::Normal);
        let inset=if self.mobile_wide {mobile::inset()} else {0};
        center[0]=(center[0]+desired[0]-self.camera[0]).clamp(-inset,VIEW_WIDTH+inset);
        center[1]=(center[1]+desired[1]-self.camera[1]).clamp(0,455);
        self.camera_zoom=Some(crate::canvas::CameraZoom{center,scale:frame.scale});
    }
    /// A102 51BEA0 使用同一层的滚动率和宽屏偏移反解未缩放的横坐标。
    #[allow(non_snake_case)]
    fn getFieldXPos(&self, x: i32, layer: Layer) -> i32 {
        x - self.screen_position([0; 3], layer)[0]
    }

    /// A103 51BEE0 投影指定高度的原点，抵消层偏移和镜头纵向滚动。
    #[allow(non_snake_case)]
    fn getFieldYPos(&self, y: i32, z: i32, layer: Layer) -> i32 {
        y - self.screen_position([0, 0, z], layer)[1]
    }

    /// 点击先撤销镜头缩放，再按普通层地面高度转换坐标。
    pub fn ground_position(&self, [x, y]: [i32; 2]) -> [i32; 2] {
        let [x,y]=self.camera_zoom.map_or([x,y],|zoom|crate::canvas::CameraZoom{
            center:zoom.center,scale:zoom.scale.recip()}.point([x,y]));
        [self.getFieldXPos(x, Layer::Normal), self.getFieldYPos(y, 0, Layer::Normal)]
    }
    /// 根据公共层比例将世界锚点变为屏幕坐标，Z 继续从纵坐标中扣除。
    pub fn screen_position(&self, position: [i32; 3], layer: Layer) -> [i32; 2] {
        if self.mobile_wide {
            let mut point = self.project_at(position, layer, self.mobile_camera_x());
            point[0] -= mobile::inset();
            return point;
        }
        self.logical_position(position, layer)
    }

    /// 保留画幅的场景使用原相机坐标，宽屏场景通过 screen_position 取实际投影。
    pub(crate) fn logical_position(&self, position: [i32; 3], layer: Layer) -> [i32; 2] {
        self.project_at(position, layer, self.camera[0])
    }

    /// 背景的各层滚动率只乘相机世界坐标，不乘 UI 留边尺寸。
    fn project_at(&self, position: [i32; 3], layer: Layer, camera_x: i32) -> [i32; 2] {
        let rate = match layer {
            Layer::Distantback => self.map.scroll[0],
            Layer::Middleback => self.map.scroll[1],
            Layer::Close => self.map.scroll[2],
            _ => 100,
        };
        [
            crate::global::draw::GetScreenXPos(position[0], camera_x, rate),
            crate::global::draw::GetScreenYPos(position[1], position[2], self.camera[1], WORLD_Y_OFFSET),
        ]
    }
    /// 4A6E70将独立图形的负层、主体和非负层作为同一节点绘制，深度偏移不移动贴图。
    pub(crate) fn draw_world_animation(&self,scene:&mut Scene,assets:&mut Assets,fx:&dnf_game::passive_object::WorldAnimation,name:&str)->Result<()> {
        let screen=self.screen_position(fx.position,fx.map_layer());
        let mut layers:Vec<_>=fx.attached.iter().collect();layers.sort_by_key(|a|a.layer);
        for (index,layer) in layers.iter().enumerate().filter(|(_,a)|a.layer<0) {
            let [dx,dy]=layer.offset;
            let id=scene.add_control(Control::new(format!("{name}-layer-{index}"),[screen[0]+if fx.right{dx}else{-dx},screen[1]+dy],Parameters::Animation{path:layer.path.clone()})?,assets)?;
            scene.sync_game_animation(id,&layer.clock,!fx.right,fx.scale*layer.scale)?;scene.states[id.index()].animation_alpha=fx.alpha;
        }
        // ADDDB0(1) 的空主体只参与时钟和排序，负层、非负层仍分别绘制。
        if !fx.path.is_empty() {
            let id=scene.add_control(Control::new(name.to_owned(),screen,Parameters::Animation{path:fx.path.to_owned()})?,assets)?;
            scene.sync_game_animation(id,&fx.animation,!fx.right,fx.scale)?;scene.states[id.index()].animation_alpha=fx.alpha;
            scene.states[id.index()].animation_overlay=fx.motion_overlay();
            if let Some(clip)=fx.world_clip.as_deref() {
                // 49DE20、49DE50、51BE50 只投影已指定的边。549050 的右端由实际画布决定。
                let view=self.screen_view();
                let x=|v| self.screen_position([v,0,0],fx.map_layer())[0].clamp(view.left,view.left+view.width);
                let y=|[v,z]:[i32;2]| self.screen_position([0,v,z],fx.map_layer())[1].clamp(0,mobile::HEIGHT);
                let left=clip.left.map_or(view.left,x);
                let top=clip.top.map_or(0,y);
                let right=clip.right.map_or(view.left+view.width,x);
                let bottom=clip.bottom.map_or(mobile::HEIGHT,y);
                scene.set_clip(id,Some([left-screen[0],top-screen[1],(right-left).max(0),(bottom-top).max(0)]))?;
            }
            scene.states[id.index()].draw_gate=fx.draw_gate.clone();
        }
        for (index,layer) in layers.iter().enumerate().filter(|(_,a)|a.layer>=0) {
            let [dx,dy]=layer.offset;
            let id=scene.add_control(Control::new(format!("{name}-layer-{index}"),[screen[0]+if fx.right{dx}else{-dx},screen[1]+dy],Parameters::Animation{path:layer.path.clone()})?,assets)?;
            scene.sync_game_animation(id,&layer.clock,!fx.right,fx.scale*layer.scale)?;scene.states[id.index()].animation_alpha=fx.alpha;
        }
        Ok(())
    }
    /// 4910B0 用首帧画布宽乘缩放定义周期。每条声明只创建一个播放实例，绘制时再展开各列。
    fn backgrounds(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        order: u8,
        below: bool,
    ) -> Result<()> {
        for (index, bg) in self.map.background_animations.iter().enumerate() {
            if bg.layer.draw_order() != order || bg.below != below {
                continue;
            }
            let path = resolve(&self.map_path, &bg.path)?;
            let clip = assets.animation(&path)?;
            let frame = &clip.frames[0];
            let (image, number) = frame.image.as_ref().context("background without image")?;
            let width = (assets.sprite(image, *number)?.canvas[0] as f32 * frame.scale[0]) as i32;
            ensure!(width > 0, "invalid background animation width");
            let origin = self.screen_position([0, 0, WORLD_Y_OFFSET], bg.layer);
            let id = scene.add_control(
                Control::new(
                    format!("map-background-{index}"),
                    origin,
                    Parameters::Animation { path },
                )?,
                assets,
            )?;
            scene.background_periods.insert(id.index(), crate::map_objects::BackgroundRepeat::Viewport(width));
        }
        Ok(())
    }
    /// 93B513..93B577 复用绘制时的各层投影，所有发射器读取本帧相同的地图位置。
    pub(crate) fn particle_frame(
        &self,
        assets: &Assets,
        now: u64,
    ) -> dnf_game::particle_quality::EffectFrame {
        let mut frame = assets.effect_monitor.frame(assets.options.game.0[3]);
        let view = self.screen_view();
        frame.view_width = view.width;
        frame.origins = Some(
            [
                Layer::Normal,
                Layer::Distantback,
                Layer::Middleback,
                Layer::Close,
            ]
            .map(|layer| {
                let [x, y] = self.screen_position([0; 3], layer);
                [x - view.left, y]
            }),
        );
        frame.room_start = self
            .particle_start
            .is_some_and(|at| now.saturating_sub(at) < 1000);
        frame
    }

    /// 场景 PTL 由公共粒子时钟推进；每次更新只保留当前区域的生成器和粒子。
    pub fn advance_particles(&mut self, assets: &Assets, now: u64) -> Result<bool> {
        if self.particles.particles.is_empty() && !self.objects.iter().any(|o| !o.particles.is_empty()) {
            return Ok(false);
        }
        self.particles
            .configure(self.particle_frame(assets, now), &assets.particle_random);
        let previous = !self.particles.particles.is_empty();
        self.particles
            .advance(&assets.pvf, &mut Default::default(), now as i32)?;
        Ok(previous || !self.particles.particles.is_empty())
    }
    /// 以原层次和稳定声明顺序创建独立 ANI 实例；被动对象只接入已核对的初始外观。
    pub fn scene(&self, assets: &mut Assets) -> Result<Scene> {
        self.build(assets, None, |_, _| Ok(()))
    }
}
impl TownScene {
    /// 城镇每个可见角色持有自己的发射时钟，离开视野时释放，已生成的粒子由地图回收。
    pub fn advance_particles(&mut self, assets: &Assets, now: u64) -> Result<bool> {
        let frame = self.world.particle_frame(assets, now);
        let particles = &mut self.world.particles;
        particles.configure(frame, &assets.particle_random);
        let mut changed = false;
        for (effect, attached, player, motion) in std::iter::once((&mut self.career, &mut self.effects, &self.player, self.motion))
            .chain(self.players.values_mut().map(|p| (&mut p.career, &mut p.effects, &p.player, p.motion)))
        {
            let [x, y] = player.position();
            changed |= attached.emit_change(particles, now, [x, y, 0])?;
            if attached.costume.is_some() {
                continue;
            }
            changed |= effect.advance(
                particles,
                now as i32,
                [x, y, 0],
                motion.facing == MovementDirection::Left,
                !motion.moving,
                player.directions[0],
            )?;
        }
        Ok(self.world.advance_particles(assets, now)? || changed)
    }

    /// 将服务端所选角色加入普通物件层；角色与地图对象共用世界坐标和纵坐标排序。
    pub fn scene_with_character(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        character: &dnf_protocol::Character,
    ) -> Result<Scene> {
        self.scene_with_inventory(assets, font, character, None, |_| false)
    }

    /// 金库与玩家使用相同的普通层纵坐标排序和镜头投影。只在收到本人仓库列表后显示。
    pub(crate) fn scene_with_inventory(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        character: &dnf_protocol::Character,
        capacity: Option<u16>,
        shop_open: impl Fn(u16) -> bool,
    ) -> Result<Scene> {
        self.scene_with_stores(assets, font, character, capacity, shop_open, None, None)
    }

    /// 跟随对象和开店后替换的摊位动画使用原场景普通层排序。文字和鼠标命中仍归界面层。
    pub(crate) fn scene_with_stores(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        character: &dnf_protocol::Character,
        capacity: Option<u16>,
        shop_open: impl Fn(u16) -> bool,
        stores: Option<&crate::game_ui::private_store::Stores>,
        war: Option<&dnf_protocol::guild::power::PowerWar>,
    ) -> Result<Scene> {
        let others: Vec<_> = self.players.values().collect();
        let mut world_y: Vec<_> = others
            .iter()
            .map(|user| user.player.position()[1])
            .collect();
        // 同一落点时本人最后画，保留自身光圈和姓名；镜头始终由本人控制。
        world_y.push(self.player.position()[1]);
        let first_pet = world_y.len();
        let pets: Vec<_> = self.creatures.iter().collect();
        world_y.extend(pets.iter().map(|(_, pet)| pet.follow.position()[1]));
        let mark_index = world_y.len();
        let [x, y] = self.player.target;
        let marker = self.destination_mark.as_ref().filter(|mark| !IsEnd(mark));
        if marker.is_some() {
            world_y.push(y);
        }
        let storage = self.storage.as_ref().zip(capacity);
        let storage_index = world_y.len();
        if let Some((npc, _)) = storage {
            world_y.push(npc.position[1]);
        }
        let store_start = world_y.len();
        let objects = stores.map(|s| s.town_objects(self)).unwrap_or_default();
        world_y.extend(objects.iter().map(|(_, p)| p[1]));
        let resident_start = world_y.len();
        world_y.extend(
            self.residents
                .iter()
                .map(|(i, _)| self.map.npcs[*i].position[1]),
        );
        let fighters = self.waiting.values().map(|f| (&f.view, &f.active.player));
        let mut circles = Vec::new();
        for user in &others {
            self.ground_images(&mut circles, Some(user));
        }
        self.ground_images(&mut circles, None);
        let mut scene = self.scene_with_layers(assets, &world_y, |_| Layer::Normal, |_|None, fighters, circles, [], |scene, assets, index| {
            if (first_pet..mark_index).contains(&index) {
                let (&actor, pet) = pets[index - first_pet];
                return pet.draw(scene, assets, &self.world, actor, font);
            }
            if (store_start..resident_start).contains(&index) && let Some(stores) = stores {
                let (actor, [x, y]) = objects[index - store_start];
                let p = self.screen_position([x, y, 0], Layer::Normal);
                return stores.draw_town_object(scene, assets, actor, p);
            }
            if index >= resident_start {
                let (i, npc) = &self.residents[index - resident_start];
                let placement = &self.map.npcs[*i];
                let position = self.screen_position(placement.position, Layer::Normal);
                let name = format!("town:npc:{i}");
                let id = scene.add_control(
                    Control::new(
                        &name,
                        position,
                        Parameters::Animation {
                            path: npc.animation.clone(),
                        },
                    )?,
                    assets,
                )?;
                let left = placement.direction == "[left]";
                if left {
                    scene.mirrored_animations.insert(id.index());
                }
                if let Some(place)=npc.role("[powerwar statue]") {
                    let Some(war)=war else {return Ok(())};
                    if !power_statue::draw(scene,assets,font,npc,position,place.try_into()?,war)? {
                        return Ok(());
                    }
                }
                return scene.register_npc(assets, font, id, placement.id.try_into()?, npc, &name);
            }
            if index == storage_index
                && let Some((npc, capacity)) = storage
            {
                let tier = dnf_game::inventory::cargo_tier(capacity).unwrap_or(0);
                let path = if tier == 7 { &npc.diamond } else { &npc.normal };
                let [x, y] = self.screen_position(npc.position, Layer::Normal);
                let clip = assets.animation(path)?;
                let number = if tier == 7 { 0 } else { usize::from(tier) };
                let bounds = clip
                    .frames
                    .get(number)
                    .context("missing storage frame")?
                    .bounds(assets, 1.)?;
                let id = scene.add_control(
                    Control::new(
                        format!("town:storage:{tier}"),
                        [x, y],
                        Parameters::Animation { path: path.clone() },
                    )?,
                    assets,
                )?;
                if tier != 7 {
                    scene.seek_animation(id, number)?;
                    scene.play_animation(id, false, false)?;
                }
                scene.mirrored_animations.insert(id.index());
                scene.town_npcs.push(NpcTarget {
                    control: id,
                    index: None,
                    rect: [x - 100, y - 100, 200, 110],
                    head: y - bounds.top - 13,
                    skills: 0,
                    post_box: false,
                    quest_cursor: false,
                    mark_rect: None,
                });
                let label = crate::game_ui::storage::name(assets, tier)?.to_owned();
                let width = font.width(&label)?;
                crate::layout::styled_text(
                    scene,
                    assets,
                    font,
                    "town:storage-name",
                    &label,
                    [x - width / 2, y - bounds.top - 15],
                    dnf_pvf::ui::TextStyle {
                        string_id: 0,
                        width: width.try_into()?,
                        alignment: 1,
                        bold: false,
                        outline: true,
                        line_limit: 1,
                        rgba: [230, 200, 155, 255],
                    },
                )?;
                return Ok(());
            }
            if index == mark_index
                && let Some(mark) = marker
            {
                let id = scene.add_control(
                    Control::new(
                        "town-move-destination",
                        self.screen_position([x, y, 0], Layer::Normal),
                        Parameters::Animation {
                            path: MOVE_DESTINATION_MARK.into(),
                        },
                    )?,
                    assets,
                )?;
                return scene.sync_game_animation(id, mark, false, 1.);
            }
            self.add_character(scene, assets, font, character, others.get(index).copied(), &shop_open)
        })?;
        scene.audio.listener = self.player.position()[0];
        if self.object_scene.room.is_none() {
            let tag = dnf_game::town::walking_loop(self.entry.town, self.entry.area);
            if self.motion.moving {
                scene.audio.town_step(self.entry.actor_id, tag, scene.audio.listener);
            }
            for (&id, player) in &self.players {
                if player.motion.moving {
                    scene.audio.town_step(id, tag, player.player.position()[0]);
                }
            }
        } else {
            for &id in self.waiting.keys() {
                scene.audio.fighter(id.into());
            }
        }
        Ok(scene)
    }
}
impl MapScene {
    /// 活动对象沿用地图层次和纵坐标排序；动作状态与绘制资源由对象所有者提供。
    pub fn scene_with_object(
        &self,
        assets: &mut Assets,
        world_y: i32,
        draw: impl FnMut(&mut Scene, &mut Assets) -> Result<()>,
    ) -> Result<Scene> {
        self.build(assets, Some(world_y), draw)
    }
    /// 活动对象与城镇对象使用同一张实际地图的可通行资料。
    pub fn collision_map(&self) -> &CNRDMap {
        &self.collision_map
    }
    /// 共用纯地图和实际入场绘制，角色各装备层连续绘制并整体参与普通层排序。
    fn build(
        &self,
        assets: &mut Assets,
        player_y: Option<i32>,
        mut draw: impl FnMut(&mut Scene, &mut Assets) -> Result<()>,
    ) -> Result<Scene> {
        self.scene_with_objects(
            assets,
            &player_y.into_iter().collect::<Vec<_>>(),
            |scene, assets, _| draw(scene, assets),
        )
    }
    /// 多个活动对象分别按地面 Y 插入普通物件层；离地高度不会改变地面遮挡顺序。
    pub fn scene_with_objects(
        &self,
        assets: &mut Assets,
        world_y: &[i32],
        draw: impl FnMut(&mut Scene, &mut Assets, usize) -> Result<()>,
    ) -> Result<Scene> {
        self.scene_with_layers(assets, world_y, |_| Layer::Normal, |_|None, [], [], [], draw)
    }

    /// 连续的同源地图粒子借用首个控件的不可变 ANI。时钟、位置、朝向和透明度仍逐粒子读取。
    /// 有局部裁剪的帧交回完整控件路径，保留控件裁剪和帧内裁剪的相交顺序。
    fn append_map_particle(
        &self,
        scene: &mut Scene,
        p: &Particle,
        clock: &dnf_game::animation::CNRDAnimation,
        layer: Layer,
    ) -> Result<bool> {
        let Some(Some(first)) = scene.players.last() else {
            return Ok(false);
        };
        ensure!(p.scale.is_finite(), "nonfinite animation scale");
        let mut player = crate::animation::Player::new(first.clip.clone());
        player.apply_game_frame(clock)?;
        player.visual_scale = p.scale;
        let (frame, image) = player.drawing_frame(!p.motion.right);
        if frame.clip.is_some() {
            return Ok(false);
        }
        let style = frame.sprite_style(p.motion.opacity(), 0);
        if image.is_some() {
            scene.map_particles.push(ParticleDraw {
                before: scene.states.len(),
                position: self.screen_position(
                    p.motion.position.map(dnf_game::physics::round_coordinate),
                    layer,
                ),
                offset: frame.position,
                // 列队条件排除了替换图，保留不可变 ANI 和当前帧号即可借用 IMG 路径。
                clip: player.clip,
                frame: player.state.frame,
                style,
            });
        }
        Ok(true)
    }

    /// ANI 和 IMG 共用粒子图层、世界坐标及透明度，替换图像只作用于当前 ANI。
    pub(crate) fn draw_particle(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        name: String,
        p: &Particle,
        layer: Layer,
    ) -> Result<()> {
        let pos = self.screen_position(
            p.motion.position.map(dnf_game::physics::round_coordinate),
            layer,
        );
        // 6428CC、64DC54 只创建一份运动实例。负层在主体前提交，旋转与透明度仍取该粒子。
        let draw_overlay=|scene:&mut Scene,assets:&mut Assets|->Result<()>{
            if let Some((path,clock,image))=p.overlay.as_deref(){
                let layer=scene.add_control(Control::new(format!("{name}-layer"),pos,Parameters::Animation{path:path.clone()})?,assets)?;
                scene.sync_game_animation(layer,clock,!p.motion.right,p.scale)?;
                if let Some((_, frame)) = &p.image {
                    scene.players[layer.0].as_mut().context("missing particle layer")?.image_override=Some((image.clone(),*frame));
                }
                scene.set_alpha(layer,p.motion.opacity())?;
            }
            Ok(())
        };
        if p.overlay_order<0 {draw_overlay(scene,assets)?;}
        let id = match &p.visual {
            Visual::Empty => return Ok(()),
            Visual::Image(path, frame) => layout::image(scene, assets, &name, path, *frame, pos)?,
            Visual::Animation(path, clock) => {
                let id = scene.add_control(
                    Control::new(name.clone(), pos, Parameters::Animation { path: path.to_string() })?,
                    assets,
                )?;
                scene.sync_game_animation(id, clock, !p.motion.right, p.scale)?;
                if p.image.is_some() {
                    scene.players[id.0]
                        .as_mut()
                        .context("missing particle animation")?
                        .image_override = p.image.clone();
                }
                id
            }
        };
        if p.overlay_order>=0 {draw_overlay(scene,assets)?;}
        scene.set_alpha(id, p.motion.opacity())
    }

    /// 51E5E0 按实例当前层归队。51C210 仅在普通层按脚底 Y 稳定排序，其他层保留提交顺序。
    pub(crate) fn scene_with_layers<'a>(
        &'a self,
        assets: &mut Assets,
        world_y: &[i32],
        layer_for: impl Fn(usize) -> Layer,
        identity_for: impl Fn(usize) -> Option<[u16;2]>,
        actors: impl IntoIterator<Item = (&'a ActorView, &'a PlayerCharacter)>,
        circles: impl IntoIterator<Item = GroundImage>,
        groups: impl IntoIterator<Item = (String, &'a ParticleScene)>,
        draw: impl FnMut(&mut Scene, &mut Assets, usize) -> Result<()>,
    ) -> Result<Scene> {
        self.scene_with_graphics(assets,world_y,layer_for,|i| identity_for(i).map(DrawKey::network),actors,circles,groups,[],[],draw)
    }

    /// 角色与怪物世界的独立图形共用51F090注册、引用关系和脚底纵深，不能并入主体动画。
    pub(crate) fn scene_with_graphics<'a>(
        &'a self,
        assets: &mut Assets,
        world_y: &[i32],
        layer_for: impl Fn(usize) -> Layer,
        identity_for: impl Fn(usize) -> Option<DrawKey>,
        actors: impl IntoIterator<Item = (&'a ActorView, &'a PlayerCharacter)>,
        circles: impl IntoIterator<Item = GroundImage>,
        groups: impl IntoIterator<Item = (String, &'a ParticleScene)>,
        graphics: impl IntoIterator<Item = &'a dnf_game::passive_object::WorldAnimation>,
        monster_objects: impl IntoIterator<Item = ([u16; 2], &'a PassiveObject)>,
        mut draw: impl FnMut(&mut Scene, &mut Assets, usize) -> Result<()>,
    ) -> Result<Scene> {
        let mut entries = Vec::with_capacity(world_y.len());
        let mut submit = |index, layer: Layer, y, identity:Option<DrawKey>, registration, reference| {
            let depth = if layer == Layer::Normal { y } else { 0 };
            // 按场景索引连续登记。排序结果直接指向本次登记表，无须再复制层和深度。
            debug_assert_eq!(index, entries.len());
            entries.push(draw_order::Entry {
                key:identity.unwrap_or(DrawKey::Entry(index)),
                layer:layer.draw_order(),depth,registration,reference,
            });
        };
        for (index, &y) in world_y.iter().enumerate() {
            submit(index, layer_for(index), y, identity_for(index),0,None);
        }
        // 角色生成的 OBJ 有独立的地图层和脚底坐标，地面附层与主体共用实例。
        let mut passive = Vec::new();
        enum Ground<'a> {
            Image(GroundImage),
            Attachment(&'a ActorView, &'a PlayerCharacter, usize),
            Object(&'a ActorView, &'a PlayerCharacter, &'a PassiveObject),
            MonsterObject([u16; 2], &'a PassiveObject),
        }
        let mut ground: Vec<_> = circles.into_iter()
            .map(|image| (image.position[1], Ground::Image(image)))
            .collect();
        // 6D1C29 的地面动画在普通物件之前进入地面队列，复用原物件的时钟和脚点。
        for (id, object) in monster_objects {
            if !object.dead && object.definition.map_layer == Layer::Normal
                && object.object_layers().iter().any(|a| a.ground) {
                ground.push((GetYPos(object), Ground::MonsterObject(id, object)));
            }
        }
        let mut independent:Vec<_> = graphics.into_iter().collect();
        let mut flying = Vec::new();
        let mut viewer=None;
        let mut screen_layers=Vec::new();
        let mut screen_animations=Vec::new();
        let mut contact_overlays=Vec::new();
        let mut bottom_flash = false;
        for (view, actor) in actors {
            bottom_flash |= actor.effects.visible_flashes(|_| false).any(|f| f.layer == Layer::Bottom);
            contact_overlays.extend(actor.body_contact_overlays());
            // 5D34A0 按 Mark3 的原帧插值读取透明度，FF0000FF 的低字节为红。
            for (target, layer) in actor.g0_mark_flashes() {
                let mut visual = crate::animation::Player::new(assets.animation(layer.path)?);
                visual.apply_game_frame(&layer.animation)?;
                contact_overlays.push((target, [255, 0, 0, visual.visual().rgba[3]]));
            }
            independent.extend(actor.g0_mark_layers());
            if viewer.is_none() && IsMyControlObject(&actor.runtime) {
                viewer=Some(actor.runtime.network_identity.unwrap_or_default());
            }
            for layer in actor.skill_map_layers() {
                screen_layers.push((layer,actor.runtime.resources.now_ms));
            }
            screen_animations.extend(actor.effects.screen_animations.iter()
                .filter(|a| *a.visible.get_or_init(||crate::global::draw::IsInScreenCollisionObject(self, a.origin))));
            independent.extend(actor.objects.effects.iter().filter(|a| a.independent));
            for range in &actor.effects.flying_objects {
                flying.push(&actor.effects.flying[range.clone()]);
            }
            for (slot, fx) in actor.effects.animations.iter().enumerate() {
                if fx.attached && fx.ground {
                    ground.push((
                        GetYPos(&actor.runtime),
                        Ground::Attachment(view, actor, slot),
                    ));
                }
            }
            for object in actor.objects.instances.iter().filter(|o| !o.dead) {
                let layer = object.definition.map_layer;
                submit(world_y.len() + passive.len(), layer, object.drawing_y(),object.network_identity().map(DrawKey::network),0,None);
                independent.extend(object.scene_effects.iter());
                if layer == Layer::Normal && object.attached.iter().any(|a| a.ground) {
                    ground.push((GetYPos(object), Ground::Object(view, actor, object)));
                }
                if layer == Layer::Normal && object.shows_flying_monster_mark() {
                    let [x, y, _] = object.position();
                    let name = format!("flying-monster-mark-{}-{}", view.character.slot, object.id);
                    ground.push((y, Ground::Image(GroundImage::flying_monster_mark(name, [x, y]))));
                }
                passive.push((view, actor, object, layer));
            }
        }
        // 51F090 的纯图形对象按各自的 Y 排序，独立于创建者和攻击物件。
        let first = world_y.len() + passive.len();
        for (i, effect) in independent.iter().enumerate() {
            submit(first + i, effect.map_layer(), effect.position[1].wrapping_add(effect.depth_offset),Some(DrawKey::Object(dnf_game::passive_object::GraphicObject::Animation(effect.registration))),effect.registration,effect.reference);
        }
        // 786DA0、63A370 只登记头部，尾层保留组内绘制顺序和自己的坐标。
        let first_flying = first + independent.len();
        for (i, group) in flying.iter().enumerate() {
            submit(first_flying + i, Layer::Normal, group[0].0.position[1],None,0,None);
        }
        let mut draw = |scene: &mut Scene, assets: &mut Assets, index: usize| {
            if index >= first_flying {
                for (layer, (fx, opacity)) in flying[index - first_flying].iter().enumerate() {
                    let id = scene.add_control(Control::new(format!("flying-{index}-{layer}"),
                        self.screen_position(fx.position, Layer::Normal),
                        Parameters::Animation { path: fx.path.clone() })?, assets)?;
                    scene.sync_game_animation(id, &fx.animation, fx.mirrored, 1.)?;
                    scene.states[id.index()].animation_alpha = Some(*opacity);
                }
                return Ok(());
            }
            if index >= first {
                let fx = independent[index-first];
                self.draw_world_animation(scene,assets,fx,&format!("independent-{index}"))?;
                return Ok(());
            }
            if index < world_y.len() {
                return draw(scene, assets, index);
            }
            let (view, actor, object, layer) = passive[index - world_y.len()];
            view.draw_object(scene, assets, self, actor, object, layer, false)
        };
        let objects = self.draw_order.borrow_mut().sort(&entries);
        let mut next_object = 0;
        let mut scene = Scene::from_document(
            &self.map_path,
            Document {
                encoding: "utf-8-bom",
                controls: Vec::new(),
            },
            assets,
        )?;
        scene.contact_overlays=contact_overlays;
        scene.mobile_wide = self.mobile_wide;
        self.install_terrain(&mut scene);
        scene.audio.map.path.clone_from(&self.map_path);
        scene.audio.map.room = self.room_position;
        scene.audio.stage.clone_from(&self.map.sounds);
        // 只收集本帧的层次、位置和借用的路径。动态物件换动作时仍读取当前实例。
        let mut visuals: Vec<_> = self
            .map_visuals
            .iter()
            .map(|a| (a.layer, a.position, a.path.as_str()))
            .chain(
                self.objects
                    .iter()
                    .flat_map(|object| object.animations.iter())
                    .map(|a| (a.layer, a.position, a.path.as_str())),
            )
            .collect();
        let first_trap = visuals.len();
        let mut clocks = Vec::new();
        if let Some(traps) = &self.traps {
            for (position, animation, _) in &traps.world.map_animations {
                visuals.push((Layer::Normal, *position, animation.path.as_str()));
                clocks.push((&animation.clock,false,1.,None));
            }
            for object in traps.world.instances.iter().filter(|o|!o.dead) {
                let layer = object.definition.map_layer;
                // 624FFF → 51F090 单独登记到 cover 层，遮住普通层角色，保留其后的界面。
                if let Some((cover, alpha)) = object.map_cover() {
                    visuals.push((Layer::Cover, object.position(), cover.path.as_str()));
                    clocks.push((&cover.clock, !object.motion.right, cover.scale, Some(alpha)));
                }
                let mut layers = object
                    .attached
                    .iter()
                    .map(|s| (s.layer, s.path.as_str(), &s.clock))
                    .collect::<Vec<_>>();
                if let Some(clock) = &object.animation {
                    layers.push((0, object.animation_path(), clock));
                }
                layers.sort_by_key(|s| s.0);
                for (order, path, clock) in layers {
                    visuals.push((layer, object.map_layer_position(order), path));
                    let scale = if object.animation.as_ref().is_some_and(|a| std::ptr::eq(a,clock)) {
                        object.body_scale()
                    } else {
                        object.layer_scale(order)
                    };
                    clocks.push((clock, !object.motion.right, scale,
                        self.object_scene.observer_alpha(object.definition.document.observer_alpha)));
                }
            }
        }
        scene.map_animations.resize(visuals.len(), None);
        let mut animations: Vec<_> = visuals
            .iter()
            .enumerate()
            .map(|(i, &(layer, position, _))| (layer, position[1], i, None))
            .collect();
        // 角色和怪物的粒子需要按名字单独索引。地图发射器只在同层连续的 ANI 之间共享控件。
        let groups = groups.into_iter().collect::<Vec<_>>();
        for (prefix, group, map) in std::iter::once(("town-particle", &self.particles, true))
            .chain(
                self.traps
                    .iter()
                    .map(|t| ("map-trap", &t.particles, true)),
            )
            .chain(groups.iter().map(|(prefix, group)| (prefix.as_str(), *group, false)))
        {
            for (i, p) in group.particles.iter().enumerate() {
                animations.push((
                    p.layer()?,
                    dnf_game::physics::round_coordinate(p.motion.position[1]),
                    i,
                    Some((prefix, p, map)),
                ));
            }
        }
        animations.sort_by_key(|(layer, y, _, _)| {
            (
                layer.draw_order(),
                if *layer == Layer::Normal { *y } else { 0 },
            )
        });
        let mut animations = animations.into_iter().peekable();
        for order in 0..7 {
            // 54EE64 在 bottom 结束、normal 开始之前提交第一层失明遮罩。
            if order == Layer::Normal.draw_order() {
                scene.foreground.start = scene.states.len();
            }
            self.backgrounds(&mut scene, assets, order, true)?;
            // 491680 在 closeback 的物件之前绘制普通图块；图块没有物件的 +120 偏移。
            if order == Layer::Closeback.draw_order() {
                self.install_tiles(&mut scene, assets)?;
            }
            // 51C5E5..51C629 对普通层先遍历 +1C，再按原顺序遍历 +18。
            if order == Layer::Normal.draw_order() {
                scene.shadows.begin(self.shadow_type, scene.states.len());
                ground.sort_by_key(|(y, _)| *y);
                for &(y, ref item) in &ground {
                    match item {
                        Ground::Image(image) => {
                            let [sx, sy] = self.screen_position([image.position[0], y, 0], Layer::Normal);
                            let [dx, dy] = image.offset;
                            let id = layout::additive_image(&mut scene, assets, &image.name, image.path,
                                image.frame, [sx + dx, sy + dy])?;
                            scene.set_alpha(id, image.alpha)?;
                        }
                        Ground::Attachment(view, actor, slot) => {
                            let [x, _, _] = actor.runtime.position();
                            let at = self.screen_position([x, y, 0], Layer::Normal);
                            view.draw_attachment(&mut scene, assets, actor, *slot, at)?;
                        }
                        Ground::Object(view, actor, object) => {
                            view.draw_object(&mut scene, assets, self, actor, object, Layer::Normal, true)?;
                        }
                        Ground::MonsterObject([net, uid], object) => {
                            let [x, _, _] = object.position();
                            let at = self.screen_position([x, y, 0], Layer::Normal);
                            let layers = object.object_layers();
                            for (j, sub) in layers.iter().chain(object.ground_overlay()).enumerate().filter(|(_, a)| a.ground) {
                                let name = format!("mob-{net}-{uid}-object-{}-layer-{j}", object.id);
                                let id = scene.add_control(Control::new(name, at,
                                    Parameters::Animation { path: sub.path.clone() })?, assets)?;
                                scene.set_alpha(id, object.motion.opacity())?;
                                scene.sync_game_animation(id, &sub.clock, !object.motion.right,
                                    sub.scale * object.layer_scale(sub.layer))?;
                            }
                        }
                    }
                    scene.shadows.after_ground(y, scene.states.len());
                }
            }
            let mut previous_motion = None;
            while let Some((layer, y, index, particle)) =
                animations.next_if(|a| a.0.draw_order() == order)
            {
                while layer == Layer::Normal
                    && objects
                        .get(next_object)
                        .is_some_and(|&i| entries[i].layer == order && y > entries[i].depth)
                {
                    draw(&mut scene, assets, objects[next_object])?;
                    next_object += 1;
                }
                if let Some((prefix, p, map)) = particle {
                    // 5201A7 的图形粒子经 51F1F0 尾插。底层不按 Y 重排，地图批次先于战斗特效。
                    if bottom_flash && layer == Layer::Bottom && !map {
                        scene.bottom_particles.push((p.motion.spawn.at, scene.states.len()));
                    }
                    if map && p.image.is_none() && p.overlay.is_none()
                        && let Visual::Animation(path, clock) = &p.visual
                    {
                        if previous_motion == Some((scene.states.len(), path))
                            && self.append_map_particle(&mut scene, p, clock, layer)?
                        {
                            continue;
                        }
                        previous_motion = Some((scene.states.len() + 1, path));
                    } else {
                        previous_motion = None;
                    }
                    self.draw_particle(&mut scene, assets, format!("{prefix}-{index}"), p, layer)?;
                    continue;
                }
                previous_motion = None;
                let (layer, position, path) = visuals[index];
                let id = scene.add_control(
                    Control::new(
                        format!("map-animation-{index}"),
                        self.screen_position(position, layer),
                        Parameters::Animation { path: path.into() },
                    )?,
                    assets,
                )?;
                if self.mobile_wide && index < self.map_visuals.len()
                    && layer == Layer::Closeback && self.tiles.len() as i32 * TILE_WIDTH < mobile::width()
                    && self.tiles.iter().all(|t| t.images.iter().all(|(path, _)| path.is_empty()))
                {
                    scene.mobile_backgrounds.insert(id.index());
                }
                if self.mobile_wide && self.tiles.len() as i32 * TILE_WIDTH < mobile::width() {
                    if let Some(dx) = self.mobile_edges.get(&index) {
                        scene.mobile_edges.insert(id.index(), dx.clone());
                    }
                    // 门占边列时，外墙有独立的纵向锚点。仅生成绘制控件，不登记门、机关或碰撞。
                    if let Some((source, anchor)) = self.mobile_town.gate_wall && index == source {
                        scene.add_control(
                            Control::new(
                                format!("map-outer-wall-{index}"),
                                self.screen_position(anchor, layer),
                                Parameters::Animation { path: path.into() },
                            )?,
                            assets,
                        )?;
                    }
                }
                if index >= first_trap {
                    let (clock, mirrored, scale, alpha) = clocks[index - first_trap];
                    scene.sync_game_animation(id, clock, mirrored, scale)?;
                    if let Some(alpha) = alpha {
                        scene.states[id.index()].animation_alpha = Some(alpha);
                    }
                }
                scene.map_animations[index] = Some(id);
            }
            while let Some(&index) = objects.get(next_object) {
                if entries[index].layer != order {
                    break;
                }
                draw(&mut scene, assets, index)?;
                next_object += 1;
            }
            // 655190 在指定地图层直接提交屏幕锚点。实例携带翻转、帧率与本次命中时间。
            for (i,a) in screen_animations.iter().enumerate().filter(|(_,a)|a.layer.draw_order()==order) {
                let id=scene.add_control(Control::new(format!("screen-animation-{i}"),a.anchor,
                    Parameters::Animation{path:a.path.to_owned()})?,assets)?;
                // 655246 只在最前层临时把 FD1768 设为 1，其余层在同一锚点继承缩放。
                let scale=if a.inherit_zoom {self.camera_zoom.map_or(1.,|zoom|zoom.scale)}else{1.};
                scene.sync_game_animation(id,&a.clock,false,scale)?;
                scene.states[id.index()].screen_placement =
                    Some(dnf_game::character::action_effects::ScreenPlacement::Point);
            }
            // 5C9B30 复用同层实例，649BB8 使用屏幕原点。同层多个施法者只显示一层。
            if let Some(viewer)=viewer
                && let Some((layer,alpha))=screen_layers.iter()
                    .filter(|(layer,_)|layer.layer.draw_order()==order)
                    .map(|(layer,now)|(*layer,layer.alpha(viewer,*now)))
                    .max_by_key(|(_,alpha)|*alpha)
                && alpha!=0 {
                let id=scene.add_control(Control::new(format!("map-skill-layer-{order}"),[0,0],
                    Parameters::Animation{path:layer.path.to_owned()})?,assets)?;
                scene.sync_game_animation(id,&layer.clock,false,1.)?;
                scene.states[id.index()].screen_placement =
                    Some(dnf_game::character::action_effects::ScreenPlacement::Fill);
                scene.states[id.index()].animation_alpha=Some(alpha);
            }
            self.backgrounds(&mut scene, assets, order, false)?;
            scene.map_layer_end[usize::from(order)] = scene.states.len();
        }
        // 54EF74 在 cover 的上方背景画完后提交第二层。
        scene.foreground.end = scene.states.len();
        // 与 update_object_alpha 使用同一组原始序号。每层只有一个控件，重复列不新增对象或时钟。
        let mut offset = self.map_visuals.len();
        for object in &self.objects {
            let end = offset + object.animations.len();
            if let Some(repeat) = object.background_repeat(self.tiles.len()) {
                for id in scene.map_animations[offset..end].iter().flatten() {
                    scene.background_periods.insert(id.index(), repeat);
                }
            }
            offset = end;
        }
        Ok(scene)
    }
}
impl TownScene {
    /// 4B1160 → 4A7513 → 4B2880 先画队伍和本人光圈，再画阴影。关闭阴影不关闭光圈。
    fn ground_images(&self, images: &mut Vec<GroundImage>, other: Option<&TownPlayer>) {
        let actor = other.map_or(self.entry.actor_id, |user| user.character.slot);
        if !self.character_in_scene(actor) {
            return;
        }
        let position = other.map_or_else(|| self.player.position(), |user| user.player.position());
        if let Some(fighter) = self.waiting.get(&actor) {
            images.extend(fighter.side.circle(&fighter.active.player));
        }
        // 4B6E91、4B28CB 按当前队长选择 Base 99 或 100。
        if let Some(party) = self.party.filter(|p| p.seat(actor).is_some()) {
            images.push(GroundImage {
                position,
                alpha: 255,
                name: if other.is_none() { "town-player-party".into() } else { format!("town-player-{actor}-party") },
                path: "interface/base.img",
                frame: if party.host() == actor { 99 } else { 100 },
                offset: [-63, -21],
            });
        }
        if other.is_none() {
            images.push(GroundImage {
                position,
                alpha: 150,
                name: "town-player-circle".into(),
                path: "interface/base.img",
                frame: 101,
                offset: [-63, -21],
            });
        }
    }

    /// 入场位置来自已经确认的 TWN/USER_AREA，不使用选角页的预览锚点。
    fn add_character(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        local: &dnf_protocol::Character,
        other: Option<&TownPlayer>,
        shop_open: &impl Fn(u16) -> bool,
    ) -> Result<()> {
        let (character, player, motion, appearances, prefix) = if let Some(user) = other {
            (
                &user.character,
                &user.player,
                user.motion,
                Some(&user.appearances),
                format!("town-player-{}", user.character.slot),
            )
        } else {
            (
                local,
                &self.player,
                self.motion,
                self.appearances.as_ref(),
                "town-player".to_owned(),
            )
        };
        let [x, y] = player.position();
        let position = self.screen_position([x, y, 0], Layer::Normal);
        let actor = other.map_or(self.entry.actor_id, |user| user.character.slot);
        // B1C133 观察席不加入酒馆世界。未安装的角色也不能落回城镇外观、光圈和鼠标命中。
        if !self.character_in_scene(actor) {
            return Ok(());
        }
        let effects = other.map_or(&self.effects, |user| &user.effects);
        effects.draw(scene, assets, &prefix, position, true)?;
        let party = self.party.filter(|p| p.seat(actor).is_some());
        if let Some(fighter) = self.waiting.get(&actor) {
            let runtime = &fighter.active.player.runtime;
            let body = fighter.view.draw_in_map_body(scene, assets, &self.world, &fighter.active.player, other.is_none(), false)?;
            scene.town_bodies.push(body);
            let [sx, sy] = self.screen_position(runtime.position(), Layer::Normal);
            let head = [sx, sy - runtime.height];
            fighter.draw_effects(scene, assets, &self.world, head)?;
            if let Some(label) = fighter.side.label(&fighter.active.player) {
                crate::appearance::draw_player_name(scene, assets, font, &prefix, head,
                    actor, character, label, true)?;
            } else {
                crate::appearance::title::retain_equipment(scene, character, &prefix);
            }
            let balloon = other.map_or(&self.balloon, |user| &user.balloon);
            return balloon.draw(scene, assets, font, actor, head);
        }
        let career = other.map_or(&self.career, |user| &user.career);
        let appearances = effects.costume.as_ref().map(|c| &c.motions).or(appearances);
        let left = motion.facing == MovementDirection::Left;
        let ghost = self.ghosts.get(&actor);
        if ghost.is_none() && effects.costume.is_none() {
            career.draw(scene, assets, &prefix, position, left, true)?;
        }
        let height = if let Some(ghost) = ghost {
            ghost.draw(scene, assets, &prefix, position, left)?;
            appearances.context("幽灵缺少原角色姓名高度")?[0].caption_height
        } else if let Some(appearances) = appearances {
            let appearance = &appearances[usize::from(motion.moving)];
            crate::appearance::title::draw_balloon(
                scene, assets, character, &prefix, position, appearance.caption_height, left,
                player.axes[0].velocity, Some(actor),
            )?;
            let start = scene.document().controls.len();
            let height = appearance.add(
                scene,
                assets,
                character,
                position,
                true,
                motion.facing == MovementDirection::Left,
            )?;
            scene.shadows.register(start..start + appearance.layers.len(), appearance.body_layer, position, [x, y, 0]);
            let body = scene.id(start + appearance.body_layer)?;
            if let Some(trail) = crate::actor_view::Spectrum::new(appearance, start, [x, y, 0], Some(actor)) {
                scene.spectra.insert(start + appearance.layers.len() - 1, trail);
            }
            scene.town_bodies.push(TownBody {
                actor,
                body,
                first: start,
                end: start + appearance.layers.len(),
            });
            if other.is_none() {
                scene.local_body = Some((body, [x, y, 0]));
            }
            height
        } else {
            let rest = crate::appearance::AppearanceMotion::load(assets, character, "[rest motion]")?;
            crate::appearance::title::draw_balloon(
                scene, assets, character, &prefix, position, rest.caption_height, left,
                player.axes[0].velocity, Some(actor),
            )?;
            let start = scene.states.len();
            let height = rest.add(scene, assets, character, position, false, left)?;
            scene.shadows.register(start..scene.states.len(), rest.body_layer, position, [x, y, 0]);
            height
        };
        if ghost.is_none() && effects.costume.is_none() {
            career.draw(scene, assets, &prefix, position, left, false)?;
        }
        effects.draw(scene, assets, &prefix, position, false)?;
        let name_start = scene.states.len();
        let reserve = crate::appearance::draw_player_name(
            scene,
            assets,
            font,
            &prefix,
            [position[0], position[1] - height],
            actor, character, crate::appearance::PlayerLabel::Level(character.level.into()),
            party.is_some(),
        )?;
        // 4B6B8E..4B6BDB 个人商店和分解商店在营业时不画姓名和称号。保留称号时钟及聊天需要的留高。
        if shop_open(actor) {
            for index in name_start..scene.states.len() {
                scene.set_visible(scene.id(index)?, false)?;
            }
        }
        // 4B65D9 虚拟角色带 0x12，539BFC 按 +1B0 的称号实例选择预留高度。高度取休息动作首帧。
        let caption = appearances.map_or(height, |v| v[0].caption_height);
        let balloon = other.map_or(&self.balloon, |user| &user.balloon);
        balloon.draw_with_reserve(
            scene,
            assets,
            font,
            actor,
            [position[0], position[1] - caption], reserve,
        )
    }
    /// 酒馆按实际在场的职业角色绘制，成员名单还包含未加载完毕和正在观战的角色。
    fn character_in_scene(&self, actor: u16) -> bool {
        self.object_scene.room.is_none() || self.waiting.contains_key(&actor)
    }

    /// 4B2931 → 4A2510：自身光圈 Alpha 在 150 与 255 之间每 400ms 往返。
    pub fn update_character(&self, scene: &mut Scene) -> Result<()> {
        if !self.character_in_scene(self.entry.actor_id) {
            return Ok(());
        }
        let phase = crate::animation::triangle_phase(scene.elapsed_ms, 400)?;
        let alpha = 150 + 105 * phase / 400;
        scene.set_alpha(scene.find("town-player-circle")?, alpha as u8)
    }
}

/// 场景离屏验证和普通窗口共用加载器，不依赖测试伪造的选角成功消息。
pub fn run_cli(args: &[String]) -> Result<()> {
    use std::path::PathBuf;
    let mut root = PathBuf::from("dnf-client");
    let mut town = None;
    let mut area = None;
    let mut position = None;
    let mut elapsed = 0;
    let mut screenshot = None;
    let mut inspect = false;
    let mut at = 0;
    while at < args.len() {
        match args[at].as_str() {
            "--town" => {}
            "--inspect" => inspect = true,
            "--area" | "--position" | "--assets" | "--town-id" | "--elapsed" | "--screenshot" => {
                let value = args.get(at + 1).context("missing town option value")?;
                match args[at].as_str() {
                    "--assets" => root = value.into(),
                    "--town-id" => town = Some(value.parse()?),
                    "--area" => area = Some(value.parse()?),
                    "--position" => {
                        let (x, y) = value.split_once(',').context("expected x,y")?;
                        position = Some([x.parse()?, y.parse()?]);
                    }
                    "--elapsed" => elapsed = value.parse()?,
                    _ => screenshot = Some(PathBuf::from(value)),
                };
                at += 1;
            }
            other => bail!("unknown town option {other}"),
        }
        at += 1;
    }
    let mut assets = Assets::open(&root)?;
    assets.mount("town-resources.json")?;
    assets.mount("town-object-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    if town.is_some() || area.is_some() {
        assets.mount("town-area-resources.json")?;
    }
    let town = town.unwrap_or(1);
    let mut canvas = crate::canvas::Canvas::desktop()?;
    let mut world = if let Some(area) = area {
        let declaration = Town::load(&assets.pvf, town)?;
        let (_, map) = Map::load(&assets.pvf, declaration.area(area)?)?;
        let [x, y, w, h] = *map
            .virtual_movable_area
            .first()
            .context("no virtual area")?;
        let position = match position {
            Some(p) => p,
            None => [(x + w / 2).try_into()?, (y + h / 2).try_into()?],
        };
        TownScene::enter(
            &mut assets,
            AreaState {
                actor_id: 1,
                town,
                area,
                position,
                direction: 5,
            },
        )?
    } else {
        ensure!(position.is_none(), "--position requires --area");
        let entry = dnf_game::town::gate_entry(&assets.pvf, town, 1)?;
        TownScene::enter(&mut assets, entry)?
    };
    world.advance_particles(&assets, elapsed)?;
    let mut scene = world.scene(&mut assets)?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    scene.advance(elapsed);
    if inspect || screenshot.is_some() {
        let report = scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(path) = screenshot {
            canvas.save(&path)?;
        }
        serde_json::to_writer_pretty(
            std::io::stdout(),
            &serde_json::json!({"town":world,"ui":report}),
        )?;
    } else {
        crate::window::open_controlled(assets, font, scene, canvas, false, None, None)?;
    }
    Ok(())
}
