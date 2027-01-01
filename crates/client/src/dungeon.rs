//! 首房与队友。地图使用公共 MAP 场景，角色继续使用选角时安装的职业执行器。
use dnf_game::jobs::constants::job;
use crate::global::window::SetVisibleControl;
use dnf_game::global::object::{GetDuegonIndex, GetMapIndex, GetObjectTime, GetState, GetYPos, getJob};
mod actor_dispatch;
pub(crate) mod assault_hp;
mod apc;
mod dispatch;
#[cfg(all(test, feature = "probe"))]
mod area_cutscene_test;
#[cfg(test)]
#[path = "dungeon/room_audit_test.rs"]
mod room_audit;
#[cfg(any(test,feature="probe"))]
pub(crate) mod benchmark_room;
#[cfg(feature="probe")]
pub mod live_benchmark;
#[cfg(test)]
mod breakable_test;
#[cfg(test)]
mod object_images_test;
#[cfg(test)]
mod temple_map_test;
#[cfg(test)]
mod jungle_map_test;
#[cfg(test)]
mod purgatory_map_test;
#[cfg(test)]
mod gbl_map_test;
#[cfg(test)]
mod jungle_tree_test;
#[cfg(test)]
mod jungle_effect_test;
#[cfg(test)]
mod underfoot_test;
#[cfg(test)]
mod expeller_test;
#[cfg(test)]
mod statue_test;
#[cfg(test)]
mod spine_lotus_test;
#[cfg(test)]
mod noirpera_test;
#[cfg(test)]
mod noirpera_vapor_test;
#[cfg(test)]
mod noirpera_resident_feedback_test;
#[cfg(test)]
mod noirpera_fire_aura_test;
#[cfg(test)]
mod noirpera_fireball_mark_test;
#[cfg(test)]
mod noirpera_ador_decoy_test;
#[cfg(test)]
mod noirpera_fallen_test;
mod combat;
mod creature;
mod training;
#[cfg(test)]
mod tower_hud_test;
#[cfg(test)]
mod tower_consumables_test;
#[cfg(test)]
mod tower_actor_test;
mod equipment;
mod finale;
mod gauge;
mod hit_labels;
mod monster_name;
pub(crate) mod minimap;
mod score;
mod skill_cutscene;
mod summoner;
mod summoner_support;
#[cfg(test)]
mod meteor_test;
#[cfg(test)]
mod room_fixture_test;
#[cfg(test)]
mod power_dungeon_test;
#[cfg(test)]
mod skill_render_test;
#[cfg(test)]
mod fighter_skill_render_test;
#[cfg(test)]
mod gunner_robot_test;
#[cfg(test)]
#[path = "dungeon/at_launcher_test.rs"]
mod at_launcher;
#[cfg(test)]
mod at_mechanic_test;
#[cfg(test)]
mod at_spitfire_test;
#[cfg(test)]
#[path = "dungeon/at_spitfire_photon_test.rs"]
mod at_spitfire_photon;
#[cfg(test)]
mod mechanic_awakening_test;
#[cfg(test)]
mod mechanic_robots_test;
#[cfg(test)]
mod gunner_mechanic_air_test;
#[cfg(test)]
mod mechanic_party_test;
#[cfg(test)]
mod gunner_mechanic_gseries_test;
#[cfg(test)]
pub(crate) mod wide_effects_test;
#[cfg(test)]
#[path = "dungeon/render_benchmark_test.rs"]
mod render_benchmark;
mod objects;
mod party;
mod warroom;
#[cfg(test)]
mod warroom_test;
mod personal_cast;
mod launcher_satellite;
mod counted_gauge;
mod recovery;
mod revival;
pub(crate) mod revival_hud;
mod npc;
#[cfg(test)]
mod recovery_test;
#[cfg(test)]
#[path = "dungeon/at_ranger_touch_party_test.rs"]
mod at_ranger_touch_party;
#[cfg(test)]
#[path = "dungeon/ranger_awakening_weapon_test.rs"]
mod ranger_awakening_weapon;
#[cfg(test)]
mod item_test;
#[cfg(test)]
mod throw_item_test;
mod party_hit;
pub(crate) mod pvp;
mod pvp_hit;
mod fairy;
mod field_hit;
mod device_hit;
mod result;
pub(crate) use result::ResultWindow;
use crate::{
    active_character::ActiveCharacter, actor_view::ActorView, assets::Assets,
    map_objects::MapObject, scene::Scene, town::MapScene,
};
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::input::CharacterInputBindings,
    dungeon::{DungeonEntry, EntryPhase, MapCatalog, Room},
    input::BindingInputContext,
};
use dnf_protocol::{Character, Frame};
use dnf_pvf::{
    passive_object::{PassiveObjectDocument, relative},
    town::{Layer, MapAnimation, ObjectVisuals, Tile},
};

// 选图场景 0xB26556、0xB22971、0xB229B8、0xB22A1E 的毫秒参数。
const FADE_MS: u64 = 300;
const HOLD_MS: u64 = 1500;
// B18CB3、B18CF9 的换房遮罩独立于首次入场插图。
const ROOM_FADE_MS: u64 = 250;

/// B18730 保存待装入的房间，B18C9F 等待通知 30，B18F2B 开始淡入。
enum RoomTransition {
    FadeOut { frame: Frame, until: u64 },
    Waiting,
    FadeIn(u64),
}

pub(crate) struct DungeonScene {
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    map_start: [i32; 2],
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    rescued: [bool; 2],
    skill_cutscene: skill_cutscene::CNRDSkillCutScene,
    entry: DungeonEntry,
    pub(crate) analysis: crate::game_ui::training::Analysis,
    pvp: Option<pvp::Battle>,
    war: Option<warroom::Battle>,
    combat: combat::RoomCombat,
    saved_objects: std::collections::BTreeMap<[u8;2],crate::map_objects::MapTraps>,
    gate_kills: std::collections::BTreeMap<i32, usize>,
    defeated: result::Defeated,
    ground: std::collections::BTreeMap<[u8; 2], std::collections::BTreeMap<u16, combat::Drop>>,
    pub commands: Vec<(u16, Vec<u8>)>,
    pub world: MapScene,
    loaded_at: u64,
    confirmed_at: Option<u64>,
    transition: Option<RoomTransition>,
    view: ActorView,
    creatures: std::collections::BTreeMap<u16, crate::creature::Pet>,
    impacts: crate::actor_hit::Impacts,
    shake: dnf_game::passive_object::CameraShake,
    pub(crate) status_hud: crate::game_ui::ActiveStatusHud,
    pub(super) materials: equipment::Materials,
    pub(crate) equipment_cool_times: dnf_game::character::equipment::EquipmentCoolTimes,
    equipment_state: Option<(dnf_game::character::state::CharacterState, u64)>,
    equipment_dead: bool,
    npcs: Vec<npc::FieldNpc>,
    summons: dnf_game::character::equipment_effects::summon::Summons,
    summon_effects: summoner::CircleEffects,
    last_object_hit: Option<i32>,
    last_object_stuck: i32,
    local_seat: Option<u8>,
    death_sent: bool,
    revivals: u32,
    revival: revival::Revival,
    /// 保留实际通知 19 的扣蓝值，离屏检查时与随后触发的自然恢复分开。
    skill_mp: Option<i32>,
    report: dnf_protocol::dungeon::PlayResult,
    others: Vec<party::Member>,
    previous: Option<(dnf_protocol::peer::MotionPacket, i32)>,
    pub outgoing: Vec<dnf_protocol::nudp::PeerMessage>,
    #[cfg(test)]
    device_events: std::collections::BTreeSet<(u16,u16)>,
    devices: BindingInputContext,
    pub(crate) touch_input: crate::touch_pad::Input,
}

/// 494CA9 传入关闭状态，622650 读取每项模式与变化值，6223F0 将通道 TIL 合入通行表。
fn pathgates(assets: &mut Assets, room: &mut Room, open: bool) -> Result<Vec<MapObject>> {
    let paths =
        dnf_pvf::appearance::numbered_paths(&assets.pvf.read("passiveobject/passiveobject.lst")?)?;
    let mut result = Vec::new();
    for gate in &room.gates {
        let id = gate.object.try_into()?;
        let (path, doc) = PassiveObjectDocument::load_indexed(&assets.pvf, id, &paths)?;
        let [x, y] = gate.position;
        result.push(pathgate_object(
            assets,
            id,
            path,
            doc,
            [x, y, 0],
            Some((
                gate.direction,
                &mut room.collision,
                open && gate.destination.is_some(),
            )),
        )?);
    }
    Ok(result)
}

/// 610710 → 5EEBB0 → 622650 初始化两类通道对象。只有迷宫通道经 494D12 把 TIL 合入地图。
pub(crate) fn pathgate_object(
    assets: &mut Assets,
    id: u32,
    path: String,
    doc: PassiveObjectDocument,
    position: [i32; 3],
    mut passage: Option<(
        dnf_game::dungeon::Direction,
        &mut dnf_game::world::CNRDMap,
        bool,
    )>,
) -> Result<MapObject> {
    let layer = doc
        .layer
        .as_deref()
        .map(Layer::parse)
        .transpose()?
        .unwrap_or(Layer::Normal);
    let mut animations = Vec::new();
    ensure!(
        doc.int_data.len() == 2 * doc.string_data.len(),
        "incomplete pathgate object {id}"
    );
    for (name, &[mode, variant]) in doc.string_data.iter().zip(doc.int_data.as_chunks::<2>().0) {
        // 空字符串仍然占用一对参数，没有可解析的 ANI 或 TIL 路径。
        if name.is_empty() {
            continue;
        }
        let file = relative(&path, name)?;
        if file.ends_with(".til") {
            let tile = Tile::parse(&assets.pvf.read(&file)?)?;
            if let Some((direction, grid, _)) = passage.as_mut() {
                grid.apply_pathgate(
                    *direction,
                    [position[0], position[1]],
                    [mode, variant],
                    &tile,
                )?;
            }
        } else {
            ensure!(
                file.ends_with(".ani") && (0..=2).contains(&mode),
                "invalid gate attachment"
            );
            if mode
                == if passage.as_ref().is_some_and(|v| v.2) {
                    1
                } else {
                    2
                }
            {
                continue;
            }
            let path = if variant == -1 {
                file
            } else {
                assets.varied_animation(&file, [0, variant.try_into()?], &file)?
            };
            animations.push(MapAnimation {
                path,
                layer,
                position,
            });
        }
    }
    let must_be_destroyed = doc.must_be_destroyed();
    let collision = dnf_game::world::PassiveObjectCollision::from_document(id, position, &doc);
    let declaration = ObjectVisuals {
        layer,
        basic_motion: doc.basic_motion,
        string_data: doc.string_data,
        int_data: doc.int_data,
        name: doc.name,
    };
    Ok(MapObject {
        agit_open: false,
        last_scream: None,
        id,
        path,
        position,
        declaration,
        animations,
        particles: vec![],
        collision,
        // 当前通道只有模式附件，4AB8BE 在没有主体动画时跳过。
        visibility: None,
        observer_alpha: doc.observer_alpha,
        trap: doc.trap,
        team: doc.team.unwrap_or(200),
        map_row: None,
        damageable: false,
        initial_height: 0,
        must_be_destroyed,
    })
}

// 决斗场直接装入 MAP，不能依赖本次会话曾进过地下城。物件和职业动画会跨包取图。
const SHARED_MAP_RESOURCES: &[&str] = &[
    "dungeon-resources.json",
    "minimap-resources.json",
    "dungeon-maps-resources.json",
    "dungeon-breakable-resources.json",
    "dungeon-mechanism-resources.json",
    "dungeon-vehicle-resources.json",
    "dungeon-tombstone-resources.json",
    "dungeon-fairy-text.json",
    "dungeon-sealed-resources.json",
    // 元素黑洞持续层和女机械 G-0 导弹落地层复用死亡动作图集。
    "dungeon-death-actions-resources.json",
    // 精灵的发光装备、斩击、碎冰、破片与怪物及地图物件共用。
    "dungeon-event-resources.json",
    "dungeon-underfoot-resources.json",
    "dungeon-gbl-resources.json",
    "dungeon-special-rooms-resources.json",
    // 静态物件与怪物动作共用图集，建场景早于 RoomCombat 装载。
    "dungeon-monster-objects-resources.json",
    // 地图工厂、销毁派生物、临时装备及附层在创建场景和战斗对象时均可能取图。
    "dungeon-object-layers-resources.json",
    "dungeon-monster-sources-resources.json",
    "dungeon-starfish-resources.json",
    "dungeon-devices-resources.json",
    // 两塔的 DTclose 和 DTfar 动画与决斗场共用 deadtowerback.img。
    "dungeon-pvp-resources.json",
];

const MAP_RESOURCES: &[&str] = &[
    "dungeon-minimap-resources.json",
    "dungeon-room-edges-resources.json",
    "dungeon-entry-resources.json",
    "dungeon-noirpera-apc-resources.json",
    "mage-resources.json",
    "elementalist-resources.json",
    "witch-resources.json",
    "battle-mage-resources.json",
    "summoner-resources.json",
    // 水属性献祭的 6BC673 使用鬼剑士冰刃的三个公共 PTL，直接复用其 IMG。
    "asurawave-resources.json",
    "dungeon-screaming-cave-resources.json",
    "dungeon-fortress-resources.json",
    "dungeon-charnak-resources.json",
    "dungeon-antberr-resources.json",
];

const BATTLE_RESOURCES: &[&str] = &[
    // 地下城 A9FF10 与决斗场共用 interface/countdown.img。
    "pvp-match-resources.json",
    // 触屏复活队友时用 A533DF 原席号图，角色重名或省略时仍可区分。
    "pvp-bar-resources.json",
    // +6AC 的余次、斗志等表盘由所有战斗场景绘制，与队中是否有魔道学者无关。
    "counted-gauge-resources.json",
    "active-status-resources.json",
    "weakness-resources.json",
    "appendage-resources.json",
    "active-status-hud-resources.json",
    "equipment-effect-resources.json",
    "recovery-resources.json",
    "fortune-resources.json",
    // 狂龙之吼的 48001 与升级共用 Blast1、Blast2，首房也需要挂载。
    "town-level-up-resources.json",
    "item-summon-resources.json",
    "npc-resources.json",
    "equipment-warning-resources.json",
    "equipment-attack-resources.json",
    "equipment-buff-resources.json",
    "equipment-object-resources.json",
    "character-action-resources.json",
];

impl MapScene {
    /// 地下城及独立练习地图共用战斗场景的资源清单。
    fn mount_dungeon(assets: &mut Assets) -> Result<()> {
        for &name in SHARED_MAP_RESOURCES.iter().chain(MAP_RESOURCES) {
            assets.mount(name)?;
        }
        Ok(())
    }

    /// 以实际 MAP 和通道生成地下城场景，离屏逐图检查也走此入口。
    pub fn load_dungeon(
        assets: &mut Assets,
        catalog: &MapCatalog,
        room: &mut Room,
    ) -> Result<Self> {
        Self::load_room(assets, catalog, room, Default::default())
    }

    /// 首房和换层先由 DungeonEntry 验证通知 155，再把本层编号交给地图物件构造。
    fn load_entry(assets: &mut Assets, catalog: &MapCatalog, entry: &mut DungeonEntry) -> Result<Self> {
        let context = dnf_game::passive_object::visibility::ObjectScene {
            tower_floor: entry.tower_floor().map(|(floor, _)| floor),
            ..Default::default()
        };
        Self::load_room(assets, catalog, entry.loading_room()?, context)
    }

    /// 普通行和特殊行共享同一次建房的场景条件。
    fn load_room(
        assets: &mut Assets,
        catalog: &MapCatalog,
        room: &mut Room,
        context: dnf_game::passive_object::visibility::ObjectScene,
    ) -> Result<Self> {
        Self::mount_dungeon(assets)?;
        let registered = catalog
            .maps
            .get(&GetMapIndex(room))
            .context("missing registered room")?;
        // 493C1B 延续普通行和通道之后的网络编号。通道留在绘制表末尾供开门时替换。
        let gates = pathgates(assets, room, false)?;
        let map = &registered.map;
        let first = map.passive_objects.len() + gates.len();
        let mut objects = Vec::new();
        let rows = &map.dungeon.special_passive_objects;
        // 封印房的 OBJ 复用职业及升级动画的图像，离屏加载和未升级的角色也要能直接进入。
        if rows.iter().any(|row| row.contents.iter().any(|c| {
            matches!(c, dnf_pvf::town::dungeon_map::SpecialObjectContent::HellParty(_))
        })) {
            for name in ["bloodskills", "wavehop", "vanekhazan", "town-level-up"] {
                assets.mount(&format!("{name}-resources.json"))?;
            }
        }
        if !rows.is_empty() {
            let paths = dnf_pvf::appearance::numbered_paths(
                &assets.pvf.read("passiveobject/passiveobject.lst")?,
            )?;
            for (index, row) in rows.iter().enumerate() {
                let id = u32::try_from(row.index)?;
                if !paths.contains_key(&id) {
                    continue;
                }
                let (path, doc) = PassiveObjectDocument::load_indexed(&assets.pvf, id, &paths)?;
                // 493BFA…493C4A 先登记物件、设置坐标，再检查内容表。静态障碍物不需要耐久。
                if !context.admits(&doc) {
                    continue;
                }
                let [x, y, z] = row.position;
                let mut object = MapObject::create(assets, id, path, doc, [row.index, x, y, z], context)?;
                object.map_row = Some((first + index).try_into()?);
                objects.push(object);
            }
        }
        objects.extend(gates);
        let mut scene = Self::load_in_scene(
            assets,
            registered.path.clone(),
            registered.map.clone(),
            objects,
            Some(room.collision.clone()),
            context,
        )?;
        if crate::town::mobile::active() {
            scene.enable_mobile_view(assets)?;
        }
        scene.room_position = Some(room.start.position);
        room.shadow_type = scene.shadow_type;
        room.collision
            .passive_objects
            .clone_from(&scene.collision_map().passive_objects);
        Ok(scene)
    }
}

/// 438ED0 在有难度名称时才拼接分隔符。项目只在提供选档的副本显示本地化难度。
fn dungeon_title(name: &str, difficulty: Option<u8>) -> Result<String> {
    let Some(difficulty) = difficulty else {
        return Ok(name.to_owned());
    };
    let label = ["普通", "冒险", "勇者", "王者"]
        .get(usize::from(difficulty))
        .context("invalid dungeon difficulty")?;
    Ok(format!("{name} - {label}"))
}

impl DungeonScene {
    /// 51D8C0 先发送各碰撞体的命中，再收集目标状态与销毁。创建消息已在判交前入队。
    fn attack_map_objects(&mut self, active: &mut ActiveCharacter, now: i32) -> Result<()> {
        if let Some(traps) = &mut self.world.traps {
            let mut hits = Vec::new();
            self.combat.battle.attack_map_objects(
                &mut active.player,
                &mut traps.world,
                &mut hits,
            )?;
            for m in &mut self.others {
                self.combat.battle.attack_map_objects(
                    &mut m.active.player,
                    &mut traps.world,
                    &mut hits,
                )?;
            }
            self.combat.battle.attack_room_traps(
                &mut active.player,
                &mut traps.world,
                &mut hits,
                now,
            )?;
            if self.pvp.is_none() {
                self.combat.battle.attack_map_devices(
                    &mut active.player,
                    self.others.iter_mut().map(|m| &mut m.active.player.objects),
                    &mut traps.world,
                    &mut hits,
                )?;
            }
            self.combat
                .battle
                .attack_room_grass(&mut traps.world, now)?;
            if self.combat.battle.is_host() {
                traps.world.route_map_children(
                    self.local_seat.unwrap_or_default(),
                    &mut active.player.objects,
                );
            }
            if !self.others.is_empty() {
                for hit in hits {
                    self.outgoing
                        .push(dnf_protocol::peer::ObjectMessage::Hit(hit).message()?);
                }
            }
            self.collect_objects(active)?;
        }
        Ok(())
    }

    /// 窗口探针在同一战斗时刻驱动已加载的怪物，不修改角色、布怪或召唤结果。
    #[cfg(all(feature = "probe", not(feature = "packaged")))]
    pub(crate) fn probe_attacks(&mut self, index: u16, slot: usize, now: i32) -> Result<()> {
        let mut count = 0;
        for monster in &mut self.combat.battle.monsters {
            if monster.info.monster_index == index && monster.hp > 0 && !monster.acknowledged {
                monster.probe_attack(slot, now)?;
                count += 1;
            }
        }
        eprintln!("probe_attack={index},{slot},{count},{now}");
        Ok(())
    }
    /// 频道已处理常驻行，剩余敌人须由当前房间的实际控制者确认死亡。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(crate) fn gm_clear_enemies(&mut self) -> Result<()> {
        self.combat.battle.gm_clear_enemies()
    }

    /// 当前地下城的任务和评价共用同一份分数。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(crate) fn lock_score(&mut self, style: bool, value: u8) {
        self.combat.battle.score.lock_score(style, value);
    }

    /// 42A451..42A464 → 56D750。普通新房本地推进显示，回城通知 36 再覆盖快照。
    pub(crate) fn consume_room_fatigue(&self, data: &mut dnf_protocol::player::PlayerData) {
        if !self.entry.is_arena() && !self.entry.is_tutorial() && self.entry.script().uses_fatigue()
            && let Some(fatigue) = &mut data.fatigue
        {
            fatigue.used = fatigue.used.saturating_add(1).min(fatigue.maximum);
        }
    }

    /// A4B5AF 从本次进入的 DGN 取得标题。换房后保留地下城名称。
    pub(crate) fn title(&self, assets: &Assets) -> Result<String> {
        if self.training() {
            return Ok(crate::game_ui::training::TITLE.to_owned());
        }
        if self.entry.is_arena(){
            return Ok(assets.strings.getStr(42021)?.to_owned());
        }
        let name = assets.script_text(
            self.entry
                .script()
                .name
                .as_ref()
                .context("missing dungeon name")?,
        )?;
        dungeon_title(&name, self.entry.selected_difficulty())
    }

    /// 首次加载先完成地图、通道、通行、角色装备和动作的安装，再允许发送命令 40。
    pub fn load(
        assets: &mut Assets,
        entry: DungeonEntry,
        catalog: &MapCatalog,
        active: &mut ActiveCharacter,
        character: Character,
        now: i32,
        loaded_at: u64,
    ) -> Result<Self> {
        Self::load_battle(assets,entry,catalog,active,character,now,loaded_at,None)
    }
    /// 两类地图共用战斗对象和角色动作，只有地下城创建迷宫通道。
    fn load_battle(assets:&mut Assets,mut entry:DungeonEntry,catalog:&MapCatalog,active:&mut ActiveCharacter,
        character:Character,now:i32,loaded_at:u64,arena:Option<(Option<pvp::Battle>,MapScene)>)->Result<Self>{
        for &name in BATTLE_RESOURCES {
            assets.mount(name)?;
        }
        let skill_cutscene = skill_cutscene::CNRDSkillCutScene::load(assets)?;
        let (pvp,mut world)=if let Some((battle,world))=arena{
            (battle,world)
        }else{
            (None,MapScene::load_entry(assets,catalog,&mut entry)?)
        };
        let room=entry.room().context("missing battle room")?;
        let mut combat = combat::RoomCombat::load(assets, catalog, room, false, now)?;
        combat.impacts.preload(assets)?;
        assets.mount("passive-special-resources.json")?;
        combat.battle.install_control(active.actor_id, None, now);
        if let Some(p) = &pvp {
            combat.battle.install_pvp_control(&p.info)?;
        }
        if entry.tower_floor().is_some() {
            active.player.install_tower_skills(&assets.pvf,
                &dnf_pvf::parameter::TowerEqualization::load(&assets.pvf, entry.script())?,
                &active.bonuses.common.skills)?;
        } else if !entry.is_arena() && let Some(table) = &entry.script().revision_table {
            active.player.install_dungeon_revision(table)?;
        }
        let blast = pvp.is_none().then(|| assets.revival_blast()).transpose()?;
        let revival = revival::Revival::new(room, now, blast);
        let map_start = party::spawn(room, active, now)?;
        active.projection.enter_dungeon(&mut active.player, &entry)?;
        world.follow_world(map_start);
        let view = ActorView::prepare(assets, &mut active.player, character)?;
        let npcs = npc::map_npcs(&assets.pvf, &world, now)?;
        Ok(Self {
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            map_start,
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            rescued: [false; 2],
            skill_cutscene,
            entry,
            analysis: Default::default(),
            pvp,
            war: None,
            combat,
            commands: Vec::new(),
            ground: Default::default(),
            saved_objects: Default::default(),
            gate_kills: Default::default(),
            defeated: Default::default(),
            loaded_at,
            confirmed_at: None,
            transition: None,
            world,
            view,
            creatures: Default::default(),
            impacts: Default::default(),
            shake: Default::default(),
            last_object_hit: None,
            last_object_stuck: -1,
            status_hud: Default::default(),
            materials: Default::default(),
            equipment_cool_times: Default::default(),
            equipment_state: None,
            equipment_dead: false,
            npcs,
            summons: Default::default(),
            summon_effects: Default::default(),
            local_seat: None,
            death_sent: false,
            revivals: 0,
            revival,
            skill_mp: None,
            report: Default::default(),
            others: Vec::new(),
            previous: None,
            outgoing: Vec::new(),
            #[cfg(test)]
            device_events: Default::default(),
            devices: BindingInputContext::default(),
            touch_input: Default::default(),
        })
    }

    /// B264FE…B2667D 在完成地图和角色装入之后等待一秒，再提交加载值。
    pub fn needs_confirmation(&self, now: u64, changing_room: bool) -> bool {
        self.entry.phase() == EntryPhase::Loading
            && (changing_room || now.saturating_sub(self.loaded_at) >= 1000)
    }

    /// 4960D2…4960EC 从本次通知 28 对应的 DGN 取得路径和帧，B22940 在原点绘制。
    pub fn install_cutscene(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        let (path, frame) = self
            .entry
            .script()
            .cutscene_image
            .as_ref()
            .context("missing dungeon cutscene image")?;
        scene.begin_modal();
        crate::layout::area_cutscene(scene, assets, "dungeon-cutscene", path, *frame)?;
        Ok(())
    }

    /// B26556 和 B22920 分别推进选图退出、插图淡入、停留、淡出，使用同一屏幕遮罩。
    pub fn update_cutscene(&self, scene: &mut Scene) -> Result<()> {
        let elapsed = self
            .confirmed_at
            .map_or(0, |start| scene.elapsed_ms.saturating_sub(start));
        let id = scene.find("dungeon-cutscene")?;
        SetVisibleControl(scene, id, elapsed >= FADE_MS)?;
        let fade_in = |ms: u64| (ms * 255 / FADE_MS) as u8;
        scene.screen_fade = if elapsed < FADE_MS {
            fade_in(elapsed)
        } else if elapsed < 2 * FADE_MS {
            fade_in(2 * FADE_MS - elapsed)
        } else if elapsed < 2 * FADE_MS + HOLD_MS {
            0
        } else {
            fade_in((elapsed - 2 * FADE_MS - HOLD_MS).min(FADE_MS))
        };
        Ok(())
    }

    /// B25F66 在最后一个黑场置状态四，随后才由 B265D3 切入房间。
    pub fn cutscene_finished(&self, now: u64) -> bool {
        self.confirmed_at
            .is_some_and(|at| now.saturating_sub(at) >= 3 * FADE_MS + HOLD_MS)
    }

    /// 29 先遮住旧房间，仍在首房插图时没有旧战斗画面需要淡出。
    pub(crate) fn begin_room_change(&mut self, frame: Frame, now: u64, intro: bool) -> Result<()> {
        ensure!(self.ready(), "unexpected room transition");
        let until = if intro { now } else { now.saturating_add(ROOM_FADE_MS) };
        self.transition = Some(RoomTransition::FadeOut { frame, until });
        Ok(())
    }

    /// B18BF2 在遮罩完全不透明后才装入下一张地图并提交 40。
    pub(crate) fn take_next_room(&mut self, now: u64) -> Option<Frame> {
        if let Some(RoomTransition::FadeOut { until, .. }) = self.transition
            && now >= until
            && let Some(RoomTransition::FadeOut { frame, .. }) =
                self.transition.replace(RoomTransition::Waiting)
        {
            return Some(frame);
        }
        None
    }

    /// 94FCC7 绘制公共遮罩。状态二没有本地超时，必须收到 30 才能透出新地图。
    pub(crate) fn update_room_fade(&mut self, scene: &mut Scene) {
        if let Some(alpha) = self.pvp_fade() {
            scene.screen_fade = alpha;
            scene.screen_fade_before = None;
            return;
        }
        let covered = match self.transition {
            Some(RoomTransition::FadeOut { until, .. }) => {
                ROOM_FADE_MS.saturating_sub(until.saturating_sub(scene.elapsed_ms))
            }
            Some(RoomTransition::Waiting) => ROOM_FADE_MS,
            Some(RoomTransition::FadeIn(start)) => {
                let left = ROOM_FADE_MS.saturating_sub(scene.elapsed_ms.saturating_sub(start));
                if left == 0 {
                    self.transition = None;
                }
                left
            }
            None => return,
        };
        scene.screen_fade = (covered * 255 / ROOM_FADE_MS) as u8;
        scene.screen_fade_before = None;
    }

    /// 通知 30 到达之前禁止积累移动和技能输入。
    pub fn ready(&self) -> bool {
        self.entry.phase() == EntryPhase::Ready
            && matches!(self.transition, None | Some(RoomTransition::FadeIn(_)))
    }

    /// 945A54 的任务计数各端都需要。4ABBB4 另由控制端上报当前迷宫要求破坏的物件。
    pub(crate) fn destroyed_buildings(&mut self) -> Option<(u16,u8,Vec<u32>)> {
        use dnf_protocol::dungeon::{DIE_MONSTER, DestroyPassiveObject, MOVE_MAP};
        let objects = &mut self.world.traps.as_mut()?.world.destroyed_map_objects;
        if self.war.is_some() { objects.clear(); return None; }
        if objects.is_empty() { return None }
        let objects = std::mem::take(objects);
        let dungeon = GetDuegonIndex(&self.entry)?;
        if self.entry.destruction_clear() == Some(false) {
            // 同帧碰到房门时必须先交付本房的销毁，避免频道用下一房的 MAP 核验。
            let mut at = self.commands.iter().position(|(op, _)| *op == MOVE_MAP)
                .unwrap_or(self.commands.len());
            for index in objects.iter().filter_map(|&i| u16::try_from(i).ok()) {
                if self.entry.record_destruction(index) && self.combat.battle.is_host() {
                    let cmd = DestroyPassiveObject { index, random: dnf_game::random::next_15_bits(&mut rand::random()) as u16 };
                    self.commands.insert(at, (DIE_MONSTER, cmd.body()));
                    at += 1;
                }
            }
        }
        Some((dungeon, self.entry.difficulty(), objects))
    }

    /// 554736 读取本房间的地图编号。清场只依据已确认的存活表，不能用地下城编号代替。
    pub(crate) fn cleared_map(&self) -> Option<(u32, Vec<u32>)> {
        if self.war.is_some() || !self.ready() || !self.combat.battle.open() {
            return None;
        }
        // 553C10..553D42 只计算状态码 0..11 且当前 HP 为正的模板。
        let living = self
            .combat
            .battle
            .apcs
            .iter()
            .filter(|a| {
                let r = &a.player.runtime;
                !a.acknowledged
                    && r.hp.value > 0
                    && (0..=11).contains(&GetState(&r.action).native_code())
            })
            .map(|a| u32::from(a.info.monster_index))
            .collect();
        Some((self.entry.room()?.map_index.into(), living))
    }

    /// 房间存续期间沿用原角色执行器，穿脱只刷新外观与附加碰撞层。
    pub(crate) fn refresh_appearance(
        &mut self,
        assets: &mut Assets,
        active: &mut ActiveCharacter,
        character: &Character,
    ) -> Result<()> {
        self.view.refresh_appearance(assets, &mut active.player, character)
    }

    /// 本地加载完成后等待频道通知 30，防止重复排入命令 40。
    pub fn await_finish(&mut self) -> Result<()> {
        self.entry.await_finish()
    }

    /// 房间加载后消费服务端确认。
    pub fn confirm(
        &mut self,
        assets: &Assets,
        maps: &MapCatalog,
        frame: &Frame,
        now: u64,
    ) -> Result<()> {
        self.entry.notify(&assets.pvf, maps, frame)?;
        self.confirmed_at = Some(now);
        // 42B2FD、B26735 的一秒计时要和粒子使用同一地图时钟。首房收到 30 时
        // 插图仍使用选图场景的时间，交接后地图从零开始。换房时已装入新地图。
        self.world.particle_start = Some(if matches!(self.transition, Some(RoomTransition::Waiting)) {
            self.transition = Some(RoomTransition::FadeIn(now));
            now
        } else {
            0
        });
        Ok(())
    }

    /// 与角色公共指令历史共享扫描码映射，松键即使在打开面板时也会处理。
    pub fn key_state(&mut self, bindings: &CharacterInputBindings, key: &str, down: bool) -> bool {
        let Some(index) = dnf_game::input::keyboard_setting(key).map(i32::from) else {
            return false;
        };
        if !bindings.shortcuts.contains(&index)
            && !bindings
                .keys
                .values()
                .any(|k| k.kind == 0 && k.key == index)
        {
            return false;
        }
        self.devices.primary.set_key(index, down && self.ready());
        true
    }

    /// 同一房间的计分音效沿用 0x821F 循环组，离开后也要关闭声音。
    pub fn rolling_score(&self) -> bool {
        self.combat
            .window
            .as_ref()
            .is_some_and(result::ResultWindow::rolling)
    }

    /// 失焦清除按下和上一帧快照，重新聚焦不补发攻击。
    pub fn focus(&mut self, focused: bool) {
        if !focused {
            self.touch_input=Default::default();
            self.devices.secondary=None;
        }
        self.devices.primary.focus(focused);
    }

    /// B25FF3 只有场景 3 才按胜方势力检查事件 44，决斗场、突袭与练习场不使用。
    pub(crate) fn allows_power_war_bonus(&self) -> bool {
        !self.entry.is_arena() && self.pvp.is_none() && self.war.is_none()
    }

    /// 教学房在战斗清场后继续对话，不发普通首领结算。
    pub(crate) fn tutorial(&self) -> bool {
        self.entry.is_tutorial()
    }

    /// 54FD76 检查 211h 对象，等待频道确认最后一次击杀后再切换到救援对话。
    pub(crate) fn tutorial_clear(&self) -> bool {
        self.tutorial() && self.combat.battle.monsters.iter().all(|m| !m.hostile || m.acknowledged)
    }

    /// 战斗待机和小地图出口提示共用世界 +12C 的敌对目标判断。
    fn room_clear(&self, active: &ActiveCharacter) -> bool {
        // 51C2F9 检查敌对对象，51F2A0 在新敌人进入时恢复战斗站姿。门仍由频道确认。
        !self
            .combat
            .battle
            .monsters
            .iter()
            .any(|m| m.hostile && m.hp > 0)
            && !self.combat.battle.apcs.iter().any(|a|a.hostile()&&!a.acknowledged&&!a.player.runtime.hp.dead)
            && !self.world.objects.iter().any(|o| o.must_be_destroyed)
            // 51C3A3…51C3C3 检查仍在场的被动对象。末动作使用独立的空声明。
            && !std::iter::once(&active.player.objects)
                .chain(self.others.iter().map(|member| &member.active.player.objects))
                .chain(self.world.traps.iter().map(|traps| &traps.world))
                .flat_map(|world| &world.instances)
                .any(|o| !o.dead && o.definition.document.must_be_destroyed())
    }

    /// 每帧从真实角色读取物理、状态、ANI、技能和资源，公共角色更新中已经包含 HP/MP 更新。
    pub fn update(
        &mut self,
        assets: &mut Assets,
        active: &mut ActiveCharacter,
        now: i32,
        elapsed: u64,
        input: bool,
        audio: &mut crate::audio::SceneAudio,
        ui: &mut crate::game_ui::GameUi,
    ) -> Result<()> {
        // 战斗时钟只驱动场景对象，频道心跳、比赛期限、开场和结算仍按实际时间计算。
        let wall = now;
        self.revival_time(wall);
        if self.war.as_ref().is_none_or(|w| w.live()) {
            self.tick_revival(assets, audio, ui)?;
        }
        let (now, delay) = self.combat.finale.update(wall);
        if let Some(w) = &mut self.war {
            if w.truce() {
                return self.war_truce(active, assets, now, elapsed, input, audio);
            }
            if !w.live() {
                // 88 的待机、锁房、休战与成绩阶段不生成战斗指令。
                return self.war_wait(active, assets, now, elapsed);
            }
            let battle = &mut self.combat.battle;
            if w.room.spawn_next(&assets.pvf, battle, now)? {
                let uid = battle.monsters.last().context("missing war spawn")?.info.monster_unique_id;
                let sender = battle.host_actor();
                for message in w.pending.take(uid) {
                    battle.receive_scene_object(sender, message, self.world.collision_map(), Some(now))?;
                }
            }
        }
        let input=if let Some(p)=&mut self.pvp{
            if p.finished {
                if p.update_result(wall,self.local_seat) {
                    self.commands.push(dnf_protocol::pvp::Command::End.body()?);
                }
            } else {
                let age=p.update_clock(wall, &self.combat.finale, audio, &mut active.player)?;
                if let Some(practice) = &p.practice
                    && let Some(apc) = self.combat.battle.practice_apc_mut() {
                    apc.player.runtime.regeneration_scene.pvp_elapsed_ms = Some(age);
                    apc.set_practice_ai(practice.ai && p.live(active.actor_id));
                }
                for a in std::iter::once(&mut *active).chain(self.others.iter_mut().map(|m|&mut m.active)){
                    a.player.runtime.regeneration_scene.pvp_elapsed_ms=Some(age);
                }
            }
            // 比赛结束仅锁定命中和比分。角色继续播放动作、落地、移动及同步。
            input && !active.player.runtime.hp.dead && p.can_control(active.actor_id)
        }else{input && !active.player.runtime.hp.dead};
        let opening = self.tower_dialogue(ui, assets, elapsed)?;
        let input = input && !opening;
        let mut result_npcs = None;
        if let Some(w) = &mut self.combat.tower_window && w.update(wall, audio) {
            // ACCC73 只在开启菜单时向系统聊天发一次邀请函不足的提示。
            ui.chatting.system_notice_color(16, assets.strings.getStr(7513)?.to_owned(), Some(0xff9bc8e6u32.to_le_bytes()));
        }
        if let Some(w) = &mut self.combat.window {
            let previous = w.elapsed;
            let automatic=w.update(wall);
            w.commands(previous,&mut self.commands);
            if let Some(cmd) = automatic {
                self.commands.push(cmd);
            }
            w.audio(previous, self.report.grade, audio);
            // AA79EC 的第八项在淡出开始时执行一次。跨越整个淡出的大帧保留已过时间。
            if previous < w.fade_at() && w.elapsed >= w.fade_at() {
                result_npcs = Some(w.elapsed - w.fade_at());
            }
        }
        let elapsed = elapsed.saturating_sub(delay);
        if let Some(age) = result_npcs {
            self.place_result_npcs(&assets.pvf, active, now.wrapping_sub(age))?;
        }
        self.advance_npcs(now)?;
        self.collect_status(active)?;
        let frame = self.world.particle_frame(assets, elapsed);
        let random = &assets.particle_random;
        if let Some(traps) = &mut self.world.traps {
            traps.particles.configure(frame, random);
        }
        self.combat.deaths.scene.configure(frame, random);
        if !self.entry.is_arena(){self.bind_map_contents(active)?;}
        self.update_auras(active, &assets.pvf, now)?;
        if let Some(traps) = &mut self.world.traps {
            for o in &mut traps.world.instances {
                while let Some(message) = o.take_field_notice() {
                    let key = dnf_pvf::character::TextValue::reference(message)?;
                    let text = assets.script_text(&key)?;
                    ui.chatting.system_notice_color(0x1f, text, Some(0xff9bc8e6_u32.to_le_bytes()));
                }
            }
        }
        let actor = &mut active.player;
        actor.runtime.damage.random = random.state.clone();
        actor.particles.configure(
            dnf_game::particle_quality::EffectFrame {
                local_owner: true,
                ..frame
            },
            random,
        );
        let pickup = self.combat.before_input(&mut actor.runtime, self.world.collision_map(), now)?;
        let input = input && !self.choosing_loot();
        self.touch_input.bind(&mut self.devices,&actor.skill_environment.bindings);
        let held =
            actor
                .skill_environment
                .bindings
                .sample(&mut self.devices, &mut actor.runtime, input);
        self.touch_input.apply_context(actor, input && self.devices.primary.window_active);
        actor.runtime.set_stick(self.touch_input.stick.filter(|_|input && !held.is_empty()));
        // 66B91D 两端共用实际主体的当前帧，锁定结束后不再触碰图像缓存。
        if actor.needs_aim_bounds() {
            if let Some(p) = &self.pvp && p.practice.is_none() {
                for member in &mut self.others {
                    let id = member.active.actor_id;
                    if p.info.enemies(active.actor_id, id) && p.hittable(id, now) {
                        member.view.measure_current_body(assets, &mut member.active.player)?;
                    }
                }
            } else {
                for (view, apc) in self.combat.apc_views.iter().zip(&mut self.combat.battle.apcs) {
                    if !apc.acknowledged {
                        view.measure_current_body(assets, &mut apc.player)?;
                    }
                }
            }
        }
        // 74E802 使用本帧可命中的敌对角色，不把观察席、擂台替补和保护中的角色传给索敌。
        if let Some(p) = &self.pvp {
            actor.set_aim_targets(self.others.iter().filter_map(|member| {
                let id = member.active.actor_id;
                (p.info.enemies(active.actor_id, id) && p.hittable(id, now))
                    .then_some(&member.active.player.runtime)
            }).chain(self.combat.battle.practice_apc()
                .filter(|a| p.live(active.actor_id) && !a.player.runtime.hp.dead)
                .map(|a| &a.player.runtime)));
        } else {
            actor.set_projectile_targets(&self.combat.battle);
        }
        self.combat.battle.refresh_summon_counts(actor, &self.summons);
        actor.skill_camera_origin(self.world.camera);
        actor.update(now, &held, Some(self.world.collision_map()))?;
        let presses = actor.runtime.checker.take_attack_presses();
        if self.entry.tower_floor().is_some() {
            self.combat.battle.score.record_room_attacks(active.actor_id, presses);
        }
        actor.runtime.pickup_target = None;
        self.materials.reserve_skill(&mut actor.skill_environment.inventory)?;
        ui.skill_notices(assets, actor)?;
        for output in &actor.skill_environment.outputs {
            use dnf_game::character::player_skill_environment::PlayerSkillOutput;
            if let PlayerSkillOutput::Channel(report) = *output {
                self.commands.push((dnf_protocol::skill::USE_SKILL, report.body()));
            } else if let PlayerSkillOutput::OutOfRange(id) = *output
                && let Some(member) = self.others.iter()
                    .find(|m| m.active.player.runtime.network_identity == Some(id))
            {
                // 4ED85B..4ED889 原编号词条、队员名、类别和颜色交给系统消息。
                let text = assets.strings.getStr(0xe02)?.replacen("%s", &member.view.character.name, 1);
                ui.chatting.system_notice_color(16, text, Some(0xff9bc8e6_u32.to_le_bytes()));
            }
        }
        self.advance_creatures(assets, active, ui, audio, now)?;
        self.equipment_skills(active, &assets.pvf, now)?;
        let remote = !self.others.is_empty();
        if let Some(value) = active
            .player
            .apply_before_collisions(remote.then_some(&mut self.outgoing))?
        {
            self.skill_mp = Some(value);
        }
        // 投掷人偶落地的 16h 必须排在物件自身的 17h 前面，碰撞前先发布已有物件。
        let team = self.pvp.as_ref().map(|p|p.team(active.actor_id)).transpose()?.unwrap_or_else(|| active.player.runtime.pvp_group.unwrap_or(0));
        self.combat.battle.deliver_player_dolls(&assets.pvf,self.world.collision_map(),&mut active.player,now,&mut self.outgoing)?;
        self.collect_objects(active)?;
        self.collect_motion(active, now)?;
        // 角色测量时可能向图像缓存装入帧，测量完成后再取同一个粒子随机源。
        let random = &assets.particle_random;
        for member in &mut self.others {
            let player = &mut member.active.player;
            player.runtime.damage.random = random.state.clone();
            player.particles.configure(frame, random);
            self.combat.battle.refresh_summon_counts(player,&self.summons);
            player.update(now, &Default::default(), Some(self.world.collision_map()))?;
            let member_team = player.runtime.pvp_group.filter(|_| self.war.is_some()).unwrap_or(team);
            self.combat.battle.deliver_skill_circles(&assets.pvf,player,&mut self.summons,
                member.seat,member_team,now,std::iter::empty())?;
            member.view.advance_career(player, now)?;
            player.advance_particles(&assets.pvf)?;
        }
        // 虎袭冲刺只在换段后取一次受体帧，须早于场景物件、玩家、APC 和怪物判交。
        if active.player.needs_smasher_dash_boxes()
            || self.others.iter().any(|m| m.active.player.needs_smasher_dash_boxes())
            || self.combat.battle.apcs.iter().any(|a| a.player.needs_smasher_dash_boxes())
        {
            let players = std::iter::once(&mut active.player)
                .chain(self.others.iter_mut().map(|m| &mut m.active.player));
            self.combat.battle.prepare_smasher_dashes(players)?;
        }
        self.apply_object_actions(active, &assets.pvf, now)?;
        self.attack_map_objects(active, now)?;
        self.release_map_contents(assets,now)?;
        self.measure_dual_targets(assets, active, now)?;
        self.attack_members(active, &assets.pvf)?;
        self.controlled_marks(active, &assets.pvf)?;
        self.status_attacks(active, &assets.pvf)?;
        active.player.runtime.release_dead_hold();
        let local_id = active
            .player
            .runtime
            .network_identity
            .context("missing local actor")?;
        let net = self.local_seat.map(dnf_protocol::peer::passive_network);
        if let Some(traps) = &mut self.world.traps {
            for number in traps.world.take_damage_numbers(local_id) {
                self.impacts.numbers.insert(number, now);
            }
        }
        for player in std::iter::once(&mut active.player)
            .chain(self.others.iter_mut().map(|m| &mut m.active.player))
        {
            for number in player.objects.take_damage_numbers(local_id) {
                self.impacts.numbers.insert(number, now);
            }
            self.impacts
                .numbers
                .actor(&mut player.runtime, local_id, net, &self.world, now);
        }
        let start = self.outgoing.len();
        // 教学窗口显示期间继续更新角色、技能和场景，关闭教学后再驱动敌人和双方命中。
        if let Some(pvp) = &self.pvp {
            // 复用同一战斗对象表与 04、05、06、0E、13、14、17。无召唤物时沿用角色更新。
            if !pvp.finished && (pvp.practice.is_some() || self.combat.battle.has_summon_work_for(&active.player)) {
                self.advance_battle(active, now, assets)?;
            }
        }else if !opening && !(self.tutorial() && ui.npc_dialog.is_some()) {
            self.advance_battle(active, now, assets)?;
        }
        self.native_contacts(active, &assets.pvf)?;
        // 51D8C0 的所有受体都已按旧动作处理 13，再由 51E1F9 回放唯一的 05。
        for player in std::iter::once(&mut active.player)
            .chain(self.combat.battle.apcs.iter_mut().map(|a| &mut a.player))
        {
            for o in &mut player.objects.instances {
                o.finish_dual_characters(now);
            }
        }
        active.player.apply_state_notification(remote.then_some(&mut self.outgoing))?;
        if self.pvp.is_some() {
            self.pvp_reports(active, wall)?;
        }
        // 7776F9 在本机 05 出手回放时才再次核对 HP。判交前已经排空上一批技能通知。
        ui.skill_notices(assets, &active.player)?;
        if active.player.runtime.has_party_effect() {
            let sender = active.actor_id;
            self.deliver_party_effects(active, sender)?;
        }
        // 05 的本地回放在技能通知之后进入动作，立即提交该次装备事件。
        self.equipment_state_changed(active, &assets.pvf, now)?;
        // 公共指令先入队，只有成功安装拾取主体后才发 46。
        if let Some(uid) = pickup
            && GetState(&active.player.runtime.action)
                == dnf_game::character::state::CharacterState::PickUp
        {
            self.combat.begin_pickup(uid, active.player.runtime.position(), &mut self.commands)?;
        }
        self.combat.battle.deliver_skill_circles(&assets.pvf,&mut active.player,&mut self.summons,
            self.local_seat.unwrap_or_default(),team,now,self.others.iter().map(|m|&m.active.player.objects)
                .chain(self.world.traps.iter().map(|t|&t.world)))?;
        // 本帧命中和状态入口创建的物件仍在本帧登记，避免跨帧到期时尚无网络身份。
        if remote && active.player.objects.pending_creations() {
            self.collect_objects(active)?;
        }
        let r = &mut active.player.runtime;
        if remote {
            self.outgoing
                .extend(r.damage.reports.iter().map(|p| p.message()));
        }
        self.impacts
            .numbers
            .actor(r, local_id, net, &self.world, now);

        self.dispatch_equipment_hits(active, &assets.pvf, start)?;
        self.monster_status_hits(active, &assets.pvf)?;
        self.materials.notify_missing(ui, assets)?;
        if self.pvp.as_ref().is_some_and(|p|p.practice.is_none()) {
            self.advance_pvp_finale(active, wall);
        }
        self.impacts.advance(assets, now)?;
        self.pickup_notices(assets, active.actor_id, ui)?;
        for tag in self.combat.loot.sounds.drain(..) {
            audio.play(tag);
        }
        if std::mem::take(&mut self.combat.finale.sound) {
            audio.play("R_STAGE_FINALE");
        }
        let clear = self.war.is_none() && self.pvp.is_none() && self.room_clear(active);
        self.combat.room_clear = Some(clear);
        let viewer = active.player.runtime.position();
        for actor in std::iter::once(&mut active.player)
            .chain(self.others.iter_mut().map(|m| &mut m.active.player))
        {
            actor.runtime.refresh_room_motion(clear)?;
            if job::is_gunner(getJob(&actor.skill_environment)){
                self.summon_effects.extend_flashes(actor.objects.instances.iter_mut().filter_map(|o|
                    o.take_spitfire_flash(viewer,now,|p,margin|self.world.in_view_with_margin(p,margin))));
            }
        }
        let actor = &mut active.player;
        // 本帧状态与装备回调结束后再取提示，避免同一条消息因局部重绘重复提交。
        for (kind, id, color) in actor.runtime.resources.local_notices.drain(..) {
            let text = assets.strings.getStr(id)?.to_owned();
            ui.chatting.system_notice_color(kind, text, Some(color.to_le_bytes()));
        }
        // 86A3B6、86A4B6、86A54F 与 869E04 均经 A5D3F0，只有 1054h 带百分比。
        for (id,percent) in self.combat.battle.take_cold_notices() {
            match id {
                0x1055 => ui.open_mission_alarm(elapsed,0)?,
                0x1056 => ui.open_mission_alarm(elapsed,1)?,
                _=>{}
            }
            let template=assets.strings.getStr(id)?;
            let text=if let Some(value)=percent {template.replacen("%d%%",&format!("{value}%"),1)}else{template.to_owned()};
            ui.chatting.announce(text,0xff00fafa_u32.to_le_bytes());
        }
        // 8235CF、8236CF 按怪物原名替换编号 879 的参数，颜色与类别由 A5BD20 的调用者提供。
        for name in self.combat.battle.take_power_down_notices() {
            let text = assets.strings.getStr(0x36f)?.replacen("%s", &assets.script_text(&name)?, 1);
            ui.chatting.system_notice_color(16, text, Some(0xff0061ff_u32.to_le_bytes()));
        }
        actor.objects.publish_removals(&mut self.outgoing)?;
        self.view.advance_career(actor, now)?;
        self.summon_effects.update(&mut self.summons, &self.world, actor, &assets.pvf, audio, now)?;
        actor.advance_particles(&assets.pvf)?;
        let in_view = |p| crate::global::draw::IsInScreenCollisionObject(&self.world, p);
        self.shake.consume_world(&mut actor.objects, now, in_view);
        for member in &mut self.others {
            self.shake.consume_world(&mut member.active.player.objects, now, in_view);
            member.active.player.observe_object_zoom(&mut actor.effects, now, in_view);
        }
        for a in &mut self.combat.battle.apcs {
            if !a.acknowledged && !a.unsummoning() {
                self.shake.consume_world(&mut a.player.objects, now, in_view);
                a.player.observe_object_zoom(&mut actor.effects, now, in_view);
            }
        }
        if let Some(traps) = &mut self.world.traps {
            if !traps.world.outputs.is_empty() {
                traps.particles.advance(&assets.pvf, &mut traps.world, now)?;
            }
            self.shake.consume(&mut traps.world.outputs, now);
            for (id,x,group,tag) in traps.world.take_vine_audio() {
                audio.object_sound_group(id,x,group,tag);
            }
            for (id,position,_,command) in traps.world.outputs.drain(..) {
                audio.map_object(None,id,position[0],command);
            }
        }
        let mut spirit_count = 0;
        let spirit_audio = self.combat.battle.take_fighting_spirit_audio();
        for m in &mut self.combat.battle.monsters{
            if !m.acknowledged && m.info.monster_index == 60019 {
                spirit_count += 1;
            }
            let id=m.identity();
            let x=m.position()[0];
            if let Some((group, tag, delay_ms)) = m.take_entry_sound() {
                audio.delayed_object_sound(id, x, group, tag, delay_ms);
            }
            actor.particles.advance_monster_particles(&assets.pvf, &mut m.objects, &mut m.object_particles, now)?;
            self.shake.consume(&mut m.objects.outputs, now);
            for change in m.vehicle_audio(){audio.vehicle(id,x,change);}
            for (uid,pos,_,command) in m.objects.outputs.extract_if(..,|v|matches!(v.3,dnf_game::action::Command::MotionSound(..))) {
                if let dnf_game::action::Command::MotionSound(group,tag)=command {
                    audio.passive_sound(crate::audio::SceneAudio::apc_owner(id),uid,pos[0],group,tag);
                }
            }
            for (uid,position,_,cmd) in m.objects.outputs.extract_if(..,|v|matches!(&v.3,dnf_game::action::Command::Sound(_)|dnf_game::action::Command::StopSound)){
                audio.map_object(Some(id),uid,position[0],cmd);
            }
        }
        audio.room_loop(19, self.combat.battle.robot_alert());
        // 7CC8E0 遍历 211h 同模板对象。7CCB60 注销时才摘除，死亡动作期间仍在表中。
        audio.fighting_spirit(&assets.pvf, spirit_count, &spirit_audio)?;
        for (identity, tag) in self.combat.battle.take_boss_appear_audio() {
            audio.boss_appear(identity, tag);
        }
        for (identity,x,group,sound) in self.combat.battle.take_object_audio() {
            audio.object_sound_group(identity,x,group,sound);
        }
        self.shake.advance(now);
        self.world.advance_particles(assets, elapsed)?;
        let [x, y, _] = actor.camera_position();
        let camera = self.pvp_camera_target().or_else(|| self.revival_camera_target()).map(|target| {
            let [x, y, _] = target.player.camera_position();
            [x, y]
        });
        self.world.follow_world(camera.unwrap_or([x,y]));
        if camera.is_none() && let Some(frame)=actor.effects.zoom_frame(now) {
            self.world.apply_zoom(frame,actor.runtime.position());
        }
        Ok(())
    }

    /// A628E2 只访问本房间实际生成的角色，未加载的异区队友不挂起气泡。
    pub(crate) fn chat_actor(
        &mut self,
        local: u16,
        actor: u16,
    ) -> Option<(&mut crate::game_ui::MessageBalloon, &Character)> {
        if actor == local {
            return Some((&mut self.view.balloon, &self.view.character));
        }
        self.others
            .iter_mut()
            .find(|m| m.active.actor_id == actor)
            .map(|m| (&mut m.view.balloon, &m.view.character))
    }

    /// 809185 在入图构造时记录本角色接取任务的状态。
    pub(crate) fn set_lord_quest(&mut self, active: bool) {
        self.combat.battle.set_lord_quest(active);
    }

    /// 4A8B85 随对象更新所有计时器，不能在首个到期对象处提前退出。
    pub fn update_balloons(&mut self, now: u64) -> bool {
        let mut changed = self.view.balloon.update(now);
        self.combat.monster_balloons.retain(|id,balloon|{
            changed|=balloon.update(now);
            !balloon.empty() && self.combat.battle.monsters.iter().any(|m|m.identity()==*id && !m.acknowledged)
        });
        for view in &mut self.combat.apc_views {
            changed |= view.balloon.update(now);
        }
        for member in &mut self.others {
            changed |= member.view.balloon.update(now);
        }
        changed
    }

    /// 物件与角色按脚底纵坐标排序，装备和技能动画直接读取角色动作时钟。
    pub fn scene(
        &self,
        assets: &mut Assets,
        font: &mut crate::font::Font,
        active: &ActiveCharacter,
    ) -> Result<Scene> {
        let actor = &active.player;
        let [x, y, _] = actor.runtime.position();
        let mut ys: Vec<_> = self
            .others
            .iter()
            .map(|m| GetYPos(&m.active.player.runtime))
            .collect();
        ys.push(y);
        ys.extend(self.summons.0.iter().map(|s| s.position[1]));
        ys.extend(self.npcs.iter().map(|n| n.position[1]));
        let mut identities: Vec<_> = self.others.iter()
            .map(|m| m.active.player.runtime.network_identity.map(crate::town::DrawKey::network))
            .collect();
        identities.push(actor.runtime.network_identity.map(crate::town::DrawKey::network));
        identities.resize(ys.len(), None);
        // add_depths 在全部怪物主体后连续登记其物件。51F171 按每件 OBJ 的 +C4 选层。
        let object_start = ys.len() + self.combat.battle.monsters.len();
        let (ground, monster_objects) = self.combat.add_depths(&mut ys, &mut identities);
        let ground_start = ys.len() - ground.len();
        let pet_start = ys.len();
        let pets: Vec<_> = self.creatures.iter().collect();
        ys.extend(pets.iter().map(|(_, pet)| pet.follow.position()[1]));
        identities.resize(ys.len(), None);
        let mut sides = [None; 8];
        if let Some(battle) = &self.pvp {
            for seat in &battle.info.seats.changes {
                if !battle.observes(seat.actor) {
                    sides[usize::from(seat.seat)] = Some(crate::appearance::PvpAppearance::new(
                        &battle.info, active.actor_id, seat.actor,
                    )?);
                }
            }
        }
        let circles = self.others.iter().filter_map(|m| {
            sides[usize::from(m.seat)].and_then(|side| side.circle(&m.active.player))
        }).chain(self.combat.battle.monsters.iter().flat_map(|m| {
            // 5013A0 在背面批次使用召唤参数和控制席区分脚标，与悬浮标志的开关相互独立。
            let summon = m.summon_mark(active.actor_id, actor.runtime.pvp_group.unwrap_or(0)).map(|frame| {
                let [x,y,_] = m.position();
                crate::town::GroundImage {
                    name: format!("summon-mark-{}-{}",m.identity()[0],m.identity()[1]),
                    path: "Monster/SummonMonsterMark.img", frame, position: [x,y], offset: [-35,-12], alpha: 255,
                }
            });
            // 5014C7 与 6C11D0 共用地面批次，投影只取 XY，物件与主体分别判定。
            let body = m.shows_flying_monster_mark().then(|| {
                let [x,y,_] = m.position();
                crate::town::GroundImage::flying_monster_mark(
                    format!("flying-monster-mark-body-{}-{}",m.identity()[0],m.identity()[1]),[x,y])
            });
            summon.into_iter().chain(body).chain(m.objects.instances.iter().filter(|o|
                o.definition.map_layer == Layer::Normal && o.shows_flying_monster_mark()).map(move |o| {
                let [x,y,_]=o.position();
                crate::town::GroundImage::flying_monster_mark(
                    format!("flying-monster-mark-mob-{}-{}-{}",m.identity()[0],m.identity()[1],o.id),[x,y])
            }))
        }));
        let actors = self.others.iter().map(|m| (&m.view, &m.active.player))
            .chain(std::iter::once((&self.view, actor)))
            .chain(self.combat.apc_views.iter().zip(&self.combat.battle.apcs)
                .filter(|(_, a)| !a.acknowledged)
                .map(|(view, a)| (view, &a.player)));
        let groups = self
            .others
            .iter()
            .map(|m| &m.active)
            .chain(std::iter::once(active))
            .map(|owner| {
                (
                    format!("action-test-particle-{}", owner.actor_id),
                    &owner.player.particles,
                )
            })
            // APC与角色使用相同图形PTL消费者，直接物件主体绘制不会代替其ParticleScene。
            .chain(self.combat.battle.apcs.iter().filter(|a|!a.acknowledged).map(|a|(
                format!("apc-particle-{}-{}",a.identity()[0],a.identity()[1]),&a.player.particles)))
            .chain(std::iter::once((
                "monster-death".to_owned(),
                &self.combat.deaths.scene,
            )));
        let mut overhead = Vec::new();
        let mut scene =
            self.world
                .scene_with_graphics(assets, &ys, |index| {
                    if index >= pet_start {
                        pets[index - pet_start].1.info.layer.unwrap_or(Layer::Normal)
                    } else if index >= ground_start {
                        ground[index - ground_start].layer()
                    } else if (object_start..object_start + monster_objects.len()).contains(&index) {
                        monster_objects[index - object_start].1.definition.map_layer
                    } else {
                        Layer::Normal
                    }
                }, |index| identities[index], actors, circles, groups,
                self.combat.battle.monsters.iter().flat_map(|m|m.objects.effects.iter().filter(|e|e.independent)
                    .chain(m.objects.instances.iter().filter(|o|!o.dead).flat_map(|o|&o.scene_effects)))
                    .chain(self.combat.battle.draw_change_graphics()),
                monster_objects.iter().copied(),
                |scene, assets, index| {
                    if index >= pet_start {
                        let (&actor, pet) = pets[index - pet_start];
                        return pet.draw(scene, assets, &self.world, actor, font);
                    }
                    if index >= ground_start {
                        return ground[index - ground_start].draw(scene, assets, &self.world, self.combat.loot.selected);
                    }
                    if index > self.others.len() {
                        let index = index - self.others.len() - 1;
                        if index < self.summons.0.len() {
                            return self.draw_summon(scene, assets, index);
                        }
                        if let Some(npc)=self.npcs.get(index-self.summons.0.len()) {
                            return npc.draw(scene,assets,&self.world,&self.entry,font);
                        }
                        return self.combat.draw(
                            scene,
                            assets,
                            &self.world,
                            font,
                            index - self.summons.0.len() - self.npcs.len(),
                            active.player.runtime.pvp_group.unwrap_or(0),
                            &monster_objects,
                        );
                    }
                    let (view, owner, local) = if let Some(m) = self.others.get(index) {
                        (&m.view, &m.active, false)
                    } else {
                        (&self.view, active, true)
                    };
                    // 42B517、42B9F0 撤下已阵亡角色，保留独立的场景动画与被动对象。
                    let seat = self.others.get(index).map(|m| m.seat).unwrap_or_else(|| self.revival_seat());
                    let observer = self.pvp.as_ref().is_some_and(|p| p.observes(owner.actor_id))
                        || self.confirmed_death(seat);
                    if observer {
                        view.draw_map_animations(scene, assets, &self.world, &owner.player)?;
                    } else {
                        view.draw_in_map(scene, assets, &self.world, &owner.player, local)?;
                        self.combat.draw_dogri(scene,assets,&self.world,owner)?;
                    }
                    for o in &owner.player.objects.instances {
                        self.draw_object_hint(scene, assets, font, owner.actor_id, o)?;
                    }
                    if observer { return Ok(()); }
                    // 4C057C 战斗角色类型为 0x11，按三轴投影跟随跳跃，没有虚拟角色姓名偏移。
                    let runtime = &owner.player.runtime;
                    let [x, y] = self
                        .world
                        .screen_position(runtime.position(), Layer::Normal);
                    let head = [x, y - runtime.height];
                    // 4E6D43..4E6D91：普通玩家按自身坐标和用户资料调用公共昵称绘制。
                    let label = match sides[usize::from(seat)] {
                        Some(side) => side.label(&owner.player),
                        None => Some(crate::appearance::PlayerLabel::Level(runtime.level.into())),
                    };
                    if let Some(label) = label {
                        // 决斗场扩展。与昵称共用可见性和投影，按本机与远端各自消费的 14h 绘制。
                        if self.pvp.is_some() && !runtime.hp.dead {
                            let [air, down] = runtime.pvp_protection_progress()?;
                            overhead.push(pvp::Overhead {
                                head, view, actor_id: owner.actor_id, runtime, label,
                                progress: [air, down, runtime.pvp_standing_protection_progress()?],
                            });
                            return self.draw_pickups(scene, assets, owner, seat);
                        }
                        crate::appearance::draw_player_name(
                            scene, assets, font, &format!("actor-{}", owner.actor_id), head,
                            owner.actor_id, &view.character, label, self.local_seat.is_some(),
                        )?;
                    } else {
                        crate::appearance::title::retain_equipment(
                            scene, &view.character, &format!("actor-{}", owner.actor_id),
                        );
                    }
                    self.combat.draw_gate_direction(scene, assets, seat, head, GetObjectTime(runtime))?;
                    view.balloon.draw(scene, assets, font, owner.actor_id, head)?;
                    self.draw_pickups(scene, assets, owner, seat)
                })?;
        for o in self.world.traps.iter().flat_map(|t| &t.world.instances)
            .chain(monster_objects.iter().map(|&(_, o)| o))
        {
            self.draw_object_hint(&mut scene, assets, font, o.local_identity()[0], o)?;
        }
        scene.audio.select_bgm(7,self.combat.battle.darksteel_music_active().then_some("M_HELLMONSTER"));
        self.summon_effects.draw_flashes(&mut scene, actor.runtime.resources.now_ms);
        for apc in self.combat.battle.apcs.iter().filter(|a| !a.acknowledged) {
            scene.audio.fighter(crate::audio::SceneAudio::apc_owner(apc.identity()));
        }
        self.draw_dice(&mut scene,assets,active)?;
        self.combat.impacts.draw(&mut scene, &self.world);
        self.draw_radar(&mut scene, assets, font, active, false)?;
        let knight_flash=self.combat.battle.monsters.iter().map(|m|m.knight_flash()).max().unwrap_or(0);
        if knight_flash!=0 {scene.flashes.push((Layer::Cover.draw_order(),0,[255,255,255,knight_flash]));}
        self.impacts.draw(&mut scene, assets, &self.world)?;
        self.draw_hit_labels(&mut scene, assets, active)?;
        self.draw_drop_names(&mut scene, assets, font)?;
        if let Some((apc, view)) = self.practice_fighter()
            && !apc.player.effects.camouflaged && !apc.player.runtime.hp.dead {
            let runtime = &apc.player.runtime;
            let [x, y] = self.world.screen_position(runtime.position(), Layer::Normal);
            let [air, down] = runtime.pvp_protection_progress()?;
            overhead.push(pvp::Overhead {
                head: [x, y - runtime.height], view, actor_id: apc.identity()[1], runtime,
                label: crate::appearance::PlayerLabel::Team(runtime.level.into(), apc.team.try_into()?),
                progress: [air, down, runtime.pvp_standing_protection_progress()?],
            });
        }
        pvp::draw_protection(&mut scene, assets, font, &mut overhead)?;
        // 地图和角色共用屏幕偏移，HUD 与地图通行、角色坐标保持原值。
        let [dx, dy] = self.shake.offset;
        if scene.touch_controls && !actor.runtime.hp.dead
            && self.pvp.as_ref().is_none_or(|p| p.can_control(active.actor_id))
        {
            let [x, y] = overhead.iter().find(|row| row.actor_id == active.actor_id)
                .map(|row| row.head).unwrap_or_else(|| {
                    let [x, y] = self.world.screen_position(actor.runtime.position(), Layer::Normal);
                    [x, y - actor.runtime.height]
                });
            let head=[x+dx,y+dy];
            scene.touch_head = Some(self.world.camera_zoom.map_or(head,|zoom|zoom.point(head)));
        }
        for batch in &mut scene.hit_draws {
            batch.offset = [dx, dy];
        }
        // 同一批地图粒子的首张走普通控件，其余按提交顺序绘制，二者共用相机偏移。
        for particle in &mut scene.map_particles {
            particle.position[0] += dx;
            particle.position[1] += dy;
        }
        for state in &mut scene.states {
            if state.screen_placement.is_some() {
                continue;
            }
            state.position[0] = state.position[0].wrapping_add(dx);
            state.position[1] = state.position[1].wrapping_add(dy);
        }
        let now = actor.runtime.resources.now_ms;
        use dnf_game::character::equipment_effects::StatusIconSource;
        let fields = self.combat.battle.aura_status_changes(actor.runtime.network_identity, now);
        // 632080 使用受体上次扫描的池子。决斗场按席位，地下城地图和海星残液按角色取同一份接触记录。
        let swamp = self.world.traps.iter().flat_map(|traps| {
            self.pvp.as_ref().filter(|_| traps.field_movement)
                .and_then(|p| p.field.get(usize::from(self.local_seat.unwrap_or_default())))
                .into_iter().chain(traps.egg_fields.get(&active.actor_id))
        }).flat_map(|contact| contact.status_changes()).map(|change| (change, 0));
        let changes = active.effects.status_icons(now)
            .chain(active.projection.status_icons(now))
            .chain(fields.chain(swamp).map(|(change, left)| (StatusIconSource::Change(change), left)));
        scene.camera_zoom=self.world.camera_zoom.map(|zoom|(scene.states.len(),zoom));
        self.status_hud.draw(&mut scene, assets, &self.world, &actor.runtime, changes)?;
        // 两次失明投影附着于地面与角色，随地图震动。固定屏幕层和状态栏不受影响。
        if let Some(masks) = &mut scene.blind {
            for mask in masks {
                mask.origin[0] += dx;
                mask.origin[1] += dy;
            }
        }
        self.draw_radar(&mut scene, assets, font, active, true)?;
        self.draw_personal_cast(&mut scene,assets,active)?;
        if !self.status_hud.hidden {
            counted_gauge::draw(&mut scene, assets, actor.counted_gauges())?;
        }
        #[cfg(not(mobile_platform))]
        {
            // 只在迷宫有去向的下门附近改变桌面底栏的合成，不修改房间与相机。
            scene.hud_layout.near_exit = self.entry.room().is_some_and(|room|
                self.pvp.is_none() && crate::canvas::hud::HudLayout::approaching(&room.gates, [x, y]));
        }
        scene.audio.listener = x;
        Ok(scene)
    }

    /// 离屏组队核对使用已经分配的网络号和实际物件状态，不将本机下标作为对端身份。
    fn passive_object_states(p: &dnf_game::jobs::player::PlayerCharacter) -> Vec<(u32, [u16; 2], Option<u8>, bool)> {
        p.objects.instances.iter().filter(|o| !o.dead).filter_map(|o| {
            Some((o.definition.index, o.network_identity()?, o.received_state, o.attack_enabled))
        }).collect()
    }

    /// 按本端实际属性弹记录网络号和位置，供两客户端比较同一发的装弹和落点。
    fn elemental_bullets(p: &dnf_game::jobs::player::PlayerCharacter) -> Vec<([u16; 2], [i32; 3])> {
        p.objects.instances.iter().filter(|o| !o.dead && o.elemental_bullet())
            .filter_map(|o| Some((o.network_identity()?, o.position()))).collect()
    }

    /// 离屏验证导出实际会话和动作状态，不给游戏窗口添加文字。
    pub fn inspect(&self, active: &ActiveCharacter) -> serde_json::Value {
        let r = &active.player.runtime;
        let room = self.entry.room();
        let mut snapshot = serde_json::json!({"skill_mp":self.skill_mp,"mp_pending":active.player.usage.mp.synchronization_started_ms!=-1,"play_result":self.report,"level":r.level,"max_hp":r.attributes.integer("[hp max]").ok(),"controller":self.combat.battle.is_host(),"others":self.member_states(),"battle":self.combat.inspect(),"hp":r.hp.value,"boss":self.entry.layout().map(|l|l.info.boss_position),"phase":self.entry.phase(),"map_path":self.world.map_path,"camera":self.world.camera,
          "map_index":room.map(|v|v.map_index),"start":room.map(|v|&v.start),"gates":room.map(|v|&v.gates),
          "device_states":self.world.traps.iter().flat_map(|t|&t.world.instances).filter(|o|!o.dead && matches!(o.definition.index,240|818|1026|1015|8496|1036..=1047)).map(|o|(o.local_identity(),o.definition.index,o.hp,o.animation_path(),o.damage_box_enabled,o.attached.len())).collect::<Vec<_>>(),
          "map_passives":self.world.traps.iter().flat_map(|t|&t.world.instances).filter(|o|!o.dead).map(|o|(o.local_identity(),o.definition.index)).collect::<Vec<_>>(),
          "detached_animations":std::iter::once(active).chain(self.others.iter().map(|m|&m.active)).flat_map(|a|&a.player.objects.map_animations).map(|(_,a,_)|&a.path).collect::<Vec<_>>(),
          "gate_keepers":self.world.traps.iter().flat_map(|t|&t.world.instances)
              .filter(|o|!o.dead && dnf_game::passive_object::breakable::gate_keeper(o.definition.index))
              .map(|o|(o.local_identity(),o.definition.index,o.pass_type.is_none())).collect::<Vec<_>>(),
          "objects":self.world.objects,"position":r.position(),"footprint":r.footprint,
          "summons":self.summons.0.iter().map(|s|serde_json::json!({
              "owner":s.owner,"network":s.network,"index":s.index,"level":s.level,"position":s.position,"waiting":s.waiting.is_some()
          })).collect::<Vec<_>>(),
          "apcs":self.combat.battle.apcs.iter().enumerate().map(|(index,a)|serde_json::json!({
              "identity":a.identity(),"index":a.info.monster_index,"master":a.master,
              "controlling":a.player.runtime.controlling,"position":a.player.runtime.position(),
              "hp":a.player.runtime.hp.value,"max_hp":a.player.runtime.attributes.integer("[hp max]").ok(),
              "equipment":a.appearance().iter().map(|e|(e.slot,e.item)).collect::<Vec<_>>(),
              "quick_equipment":a.quick_equipment(),
              "appearance_synced":self.combat.apc_views.get(index).is_some_and(|v|v.character.appearance==a.appearance()),
              "confirmed":a.acknowledged,
              "statuses":a.player.runtime.resources.statuses.active().map(|(k,s)|(k.name(),&s.instances)).collect::<std::collections::BTreeMap<_,_>>()
          })).collect::<Vec<_>>(),
          "equipment_changes":active.effects.changes,
          "equipment_cool_times":self.equipment_cool_times,
          "appearance":self.view.character.appearance,
          "statuses":r.resources.statuses.active().map(|(k,s)|(k.name(),&s.instances)).collect::<std::collections::BTreeMap<_,_>>(),
          "passive_objects":active.player.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
          "mp":active.player.usage.mp.value,"z_skill":active.player.z_skill(),
          "z_cooling":r.skills.skills.get(&active.player.z_skill()).is_some_and(|v|v.isInCoolTime(r.resources.now_ms)),
          "state":format!("{:?}",r.action.state),"motion":r.resources.motions.current_path(),
          "jump_mode":r.action.jump_mode.native_code(),
          "frame":r.resources.motions.motion_snapshot().map(|s|s.frame),"facing":r.resources.facing,
          "velocity":r.physics.axes.map(|a|a.velocity),"attack_boxes":r.resources.motions.current_attack_boxes()});
        // 房间快照分开追加，避免整张离屏报告超过 json! 的宏展开递归上限。
        snapshot["warroom"] = serde_json::json!(self.inspect_war());
        snapshot["pvp"] = serde_json::json!(self.inspect_pvp(active));
        snapshot["revival"] = self.inspect_revival();
        if self.training() {
            snapshot["training"]=serde_json::json!(self.analysis);
            snapshot["training"]["bonuses"]=serde_json::json!(active.projection.training_bonuses());
        }
        // 离屏检查直接读取角色采样使用的设备快照和快捷栏，不以连发计时器代替实际输入。
        snapshot["keyboard"] = serde_json::json!({
            "scan_codes": self.devices.primary.current_scan_codes,
            "shortcuts_pressed": r.skill_input.shortcuts_pressed,
            "extended_pressed": r.skill_input.extended_shortcuts_pressed,
        });
        snapshot["status_layers"] = serde_json::json!(r.resources.statuses.layers().map(|layer|layer.path.as_str()).collect::<Vec<_>>());
        snapshot["field_npcs"] = serde_json::json!(self.npcs.iter().map(|npc| (npc.uid, npc.position, npc.end)).collect::<Vec<_>>());
        snapshot["passive_object_states"] = serde_json::json!(Self::passive_object_states(&active.player));
        snapshot["loaded_bullets"] = serde_json::json!(active.player.loaded_bullets());
        snapshot["elemental_bullets"] = serde_json::json!(Self::elemental_bullets(&active.player));
        snapshot["local_seat"] = serde_json::json!(self.local_seat);
        snapshot["gate_countdown"] = serde_json::json!(self.combat.gate_countdown(r.resources.now_ms));
        snapshot["experience_percent"] = serde_json::json!(self.status_hud.experience);
        snapshot["worn"] = self.view.inspect_equipment(&active.player);
        snapshot["combo"] = serde_json::json!(self.combat.battle.score.combo_counts());
        snapshot["live_score"] = serde_json::json!(self.combat.battle.score.report(self.others.len() + 1));
        #[cfg(test)]
        self.append_fixture_snapshot(&mut snapshot, r);
        snapshot
    }
}

#[cfg(test)]
include!("dungeon_test.rs");
