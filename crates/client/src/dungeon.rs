//! 首房与队友。地图使用公共 MAP 场景，角色继续使用选角时安装的职业执行器。
mod combat;
mod finale;
mod gauge;
mod party;
mod result;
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

pub(crate) struct DungeonScene {
    entry: DungeonEntry,
    combat: combat::RoomCombat,
    ground: std::collections::BTreeMap<[u8; 2], std::collections::BTreeMap<u16, combat::Drop>>,
    pub commands: Vec<(u16, Vec<u8>)>,
    pub world: MapScene,
    loaded_at: u64,
    confirmed_at: Option<u64>,
    view: ActorView,
    local_seat: Option<u8>,
    death_sent: bool,
    /// 保留实际通知 19 的扣蓝值，离屏检查时与随后触发的自然恢复分开。
    skill_mp: Option<i32>,
    report: dnf_protocol::dungeon::PlayResult,
    others: Vec<party::Member>,
    previous: Option<(dnf_protocol::peer::MotionPacket, i32)>,
    pub outgoing: Vec<dnf_protocol::nudp::PeerMessage>,
    devices: BindingInputContext,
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
    let collision = dnf_game::world::PassiveObjectCollision::from_document(position, &doc);
    let declaration = ObjectVisuals {
        layer,
        basic_motion: doc.basic_motion,
        string_data: doc.string_data,
        int_data: doc.int_data,
        name: doc.name,
    };
    Ok(MapObject {
        id,
        path,
        position,
        declaration,
        animations,
        particles: vec![],
        collision,
        // 当前通道只有模式附件，4AB8BE 在没有主体动画时跳过。
        visibility: None,
    })
}

impl MapScene {
    /// 以实际 MAP 和通道生成地下城场景，离屏逐图检查也走此入口。
    pub fn load_dungeon(
        assets: &mut Assets,
        catalog: &MapCatalog,
        room: &mut Room,
    ) -> Result<Self> {
        assets.mount("dungeon-resources.json")?;
        assets.mount("minimap-resources.json")?;
        assets.mount("dungeon-maps-resources.json")?;
        let registered = catalog
            .maps
            .get(&room.map_index)
            .context("missing registered room")?;
        let objects = pathgates(assets, room, false)?;
        Self::load(
            assets,
            registered.path.clone(),
            registered.map.clone(),
            objects,
            Some(room.collision.clone()),
        )
    }
}

/// 438ED0 用同一分隔符拼接名称和难度。按指定的国服译名，普通难度也显示尾缀。
fn dungeon_title(name: &str, difficulty: u8) -> Result<String> {
    let label = ["普通", "冒险", "勇者", "王者"]
        .get(usize::from(difficulty))
        .context("invalid dungeon difficulty")?;
    Ok(format!("{name} - {label}"))
}

/// 核对通知 28 的难度编号顺序，非法值不能当作普通难度。
#[test]
fn localized_dungeon_titles() {
    for (level, label) in ["普通", "冒险", "勇者", "王者"].iter().enumerate() {
        assert_eq!(
            dungeon_title("洛兰", level as u8).unwrap(),
            format!("洛兰 - {label}")
        );
    }
    assert!(dungeon_title("洛兰", 4).is_err());
}

impl DungeonScene {
    /// A4B5AF 从本次进入的 DGN 取得标题。换房后保留地下城名称。
    pub(crate) fn title(&self, assets: &Assets) -> Result<String> {
        let name = assets.script_text(
            self.entry
                .script()
                .name
                .as_ref()
                .context("missing dungeon name")?,
        )?;
        dungeon_title(&name, self.entry.difficulty())
    }

    /// 首次加载先完成地图、通道、通行、角色装备和动作的安装，再允许发送命令 40。
    pub fn load(
        assets: &mut Assets,
        mut entry: DungeonEntry,
        catalog: &MapCatalog,
        active: &mut ActiveCharacter,
        character: Character,
        now: i32,
        loaded_at: u64,
    ) -> Result<Self> {
        assets.mount("character-action-resources.json")?;
        let room = entry.loading_room()?;
        let mut world = MapScene::load_dungeon(assets, catalog, room)?;
        let mut combat = combat::RoomCombat::load(assets, catalog, room, false, now)?;
        combat.battle.install_control(active.actor_id, None, now);
        world.follow_world(party::spawn(room, active, now)?);
        let view = ActorView::prepare(assets, &mut active.player, character)?;
        Ok(Self {
            entry,
            combat,
            commands: Vec::new(),
            ground: Default::default(),
            loaded_at,
            confirmed_at: None,
            world,
            view,
            local_seat: None,
            death_sent: false,
            skill_mp: None,
            report: Default::default(),
            others: Vec::new(),
            previous: None,
            outgoing: Vec::new(),
            devices: BindingInputContext::default(),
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
        crate::layout::image(scene, assets, "dungeon-cutscene", path, *frame, [0, 0])?;
        Ok(())
    }

    /// B26556 和 B22920 分别推进选图退出、插图淡入、停留、淡出，使用同一屏幕遮罩。
    pub fn update_cutscene(&self, scene: &mut Scene) -> Result<()> {
        let elapsed = self
            .confirmed_at
            .map_or(0, |start| scene.elapsed_ms.saturating_sub(start));
        let id = scene.find("dungeon-cutscene")?;
        scene.set_visible(id, elapsed >= FADE_MS)?;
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

    /// 通知 30 到达之前禁止积累移动和技能输入。
    pub fn ready(&self) -> bool {
        self.entry.phase() == EntryPhase::Ready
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
        self.devices.primary.focus(focused);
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
    ) -> Result<()> {
        if let Some(w) = &mut self.combat.window {
            let previous = w.elapsed;
            if let Some(cmd) = w.update(now) {
                self.commands.push(cmd);
            }
            w.audio(previous, self.report.grade, audio);
        }
        let (now, delay) = self.combat.finale.update(now);
        let elapsed = elapsed.saturating_sub(delay);
        self.collect_status(active)?;
        let actor = &mut active.player;
        let held =
            actor
                .skill_environment
                .bindings
                .sample(&mut self.devices, &mut actor.runtime, input);
        actor.update(now, &held, Some(self.world.collision_map()))?;
        let remote = !self.others.is_empty();
        if let Some(value) = actor.apply_notifications(remote.then_some(&mut self.outgoing))? {
            self.skill_mp = Some(value);
        }
        if remote && let Some(seat) = self.local_seat {
            actor.objects.publish_creations(seat, &mut self.outgoing)?;
        }
        self.collect_motion(active, now)?;
        for member in &mut self.others {
            let player = &mut member.active.player;
            player.update(now, &Default::default(), Some(self.world.collision_map()))?;
            player.advance_particles(&assets.pvf)?;
        }
        self.advance_battle(active, now, &held, assets)?;
        if std::mem::take(&mut self.combat.finale.sound) {
            audio.play("R_STAGE_FINALE");
        }
        // 51C2F9 检查敌对对象，51F2A0 在新敌人进入时恢复战斗站姿。门仍由频道确认。
        let clear = !self
            .combat
            .battle
            .monsters
            .iter()
            .any(|m| m.hostile && m.hp > 0);
        for actor in std::iter::once(&mut active.player)
            .chain(self.others.iter_mut().map(|m| &mut m.active.player))
        {
            actor.runtime.refresh_room_motion(clear)?;
        }
        let actor = &mut active.player;
        actor.objects.publish_removals(&mut self.outgoing)?;
        actor.advance_particles(&assets.pvf)?;
        self.world.advance_particles(assets, elapsed)?;
        let [x, y, _] = actor.runtime.position();
        self.world.follow_world([x, y]);
        Ok(())
    }

    /// A628E2 只访问本房间实际生成的角色，未加载的异区队友不挂起气泡。
    pub fn balloon(
        &mut self,
        local: u16,
        actor: u16,
    ) -> Option<&mut crate::game_ui::MessageBalloon> {
        if actor == local {
            return Some(&mut self.view.balloon);
        }
        self.others
            .iter_mut()
            .find(|m| m.active.actor_id == actor)
            .map(|m| &mut m.view.balloon)
    }

    /// 4A8B85 随对象更新所有计时器，不能在首个到期对象处提前退出。
    pub fn update_balloons(&mut self, now: u64) -> bool {
        let mut changed = self.view.balloon.update(now);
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
            .map(|m| m.active.player.runtime.position()[1])
            .collect();
        ys.push(y);
        self.combat.add_depths(&mut ys);
        let mut scene = self
            .world
            .scene_with_objects(assets, &ys, |scene, assets, index| {
                if index > self.others.len() {
                    return self.combat.draw(
                        scene,
                        assets,
                        &self.world,
                        index - self.others.len() - 1,
                    );
                }
                let (view, owner, local) = if let Some(m) = self.others.get(index) {
                    (&m.view, &m.active, false)
                } else {
                    (&self.view, active, true)
                };
                view.draw(scene, assets, &self.world, &owner.player, local)?;
                // 4C057C 战斗角色类型为 0x11，按三轴投影跟随跳跃，没有虚拟角色姓名偏移。
                let runtime = &owner.player.runtime;
                let [x, y] = self
                    .world
                    .screen_position(runtime.position(), Layer::Normal);
                view.balloon
                    .draw(scene, assets, font, owner.actor_id, [x, y - runtime.height])
            })?;
        for (i, impact) in self.combat.impacts.iter().enumerate() {
            impact.draw(&mut scene, assets, &self.world, format!("dungeon-hit-{i}"))?;
        }
        scene.audio.listener = x;
        Ok(scene)
    }

    /// 离屏验证导出实际会话和动作状态，不给游戏窗口添加文字。
    pub fn inspect(&self, active: &ActiveCharacter) -> serde_json::Value {
        let r = &active.player.runtime;
        let room = self.entry.room();
        serde_json::json!({"skill_mp":self.skill_mp,"mp_pending":active.player.usage.mp.synchronization_started_ms!=-1,"play_result":self.report,"level":r.level,"max_hp":r.attributes.integer("[hp max]").ok(),"controller":self.combat.battle.is_host(),"others":self.member_states(),"battle":self.combat.inspect(),"hp":r.hp.value,"boss":self.entry.layout().map(|l|l.info.boss_position),"phase":self.entry.phase(),"map_path":self.world.map_path,"camera":self.world.camera,
          "map_index":room.map(|v|v.map_index),"start":room.map(|v|&v.start),"gates":room.map(|v|&v.gates),
          "objects":self.world.objects,"position":r.position(),"footprint":r.footprint,
          "passive_objects":active.player.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
          "mp":active.player.usage.mp.value,"z_skill":active.player.z_skill(),
          "z_cooling":r.skills.skills.get(&active.player.z_skill()).is_some_and(|v|v.is_in_cool_time(r.resources.now_ms)),
          "state":format!("{:?}",r.action.state),"motion":r.resources.motions.current_path(),
          "jump_mode":r.action.jump_mode.native_code(),
          "frame":r.resources.motions.motion_snapshot().map(|s|s.frame),"facing":r.resources.facing,
          "velocity":r.physics.axes.map(|a|a.velocity),"attack_boxes":r.resources.motions.current_attack_boxes()})
    }
}
