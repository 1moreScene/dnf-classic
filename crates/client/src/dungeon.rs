//! 首房与队友。地图使用公共 MAP 场景，角色继续使用选角时安装的职业执行器。
mod combat;
mod equipment;
mod objects;
mod party;
use crate::{
    active_character::ActiveCharacter, actor_view::ActorView, assets::Assets,
    map_objects::MapObject, scene::Scene, town::MapScene,
};
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::input::CharacterInputBindings,
    dungeon::{DungeonEntry, EntryPhase, MapCatalog, Room},
    input::{BindingInputContext, keyboard_index},
};
use dnf_protocol::{Character, Frame, dungeon::FinishLoading};
use dnf_pvf::{
    passive_object::{PassiveObjectDocument, relative},
    town::{Layer, MapAnimation, ObjectVisuals, Tile},
};

// 选图场景 0xB26556、0xB22971、0xB229B8、0xB22A1E 的毫秒参数。
const FADE_MS: u64 = 300;
const HOLD_MS: u64 = 1500;

pub(crate) struct DungeonScene {
    entry: DungeonEntry,
    pub world: MapScene,
    loaded_at: u64,
    confirmed_at: Option<u64>,
    view: ActorView,
    impacts: crate::actor_hit::Impacts,
    shake: dnf_game::passive_object::CameraShake,
    status_hud: crate::game_ui::ActiveStatusHud,
    pub(super) materials: equipment::Materials,
    equipment_state: Option<dnf_game::character::state::CharacterState>,
    equipment_dead: bool,
    summons: dnf_game::character::equipment_effects::summon::Summons,
    last_object_hit: Option<i32>,
    last_object_stuck: i32,
    local_seat: Option<u8>,
    others: Vec<party::Member>,
    previous: Option<(dnf_protocol::peer::MotionPacket, i32)>,
    pub outgoing: Vec<dnf_protocol::nudp::PeerMessage>,
    devices: BindingInputContext,
    bindings: CharacterInputBindings,
}

/// 494CA9 传入关闭状态，622650 读取每项模式与变化值，6223F0 将通道 TIL 合入通行表。
fn pathgates(assets: &mut Assets, room: &mut Room) -> Result<Vec<MapObject>> {
    let paths =
        dnf_pvf::appearance::numbered_paths(&assets.pvf.read("passiveobject/passiveobject.lst")?)?;
    let mut result = Vec::new();
    for gate in &room.gates {
        let id = gate.object.try_into()?;
        let (path, doc) = PassiveObjectDocument::load_indexed(&assets.pvf, id, &paths)?;
        let layer = doc
            .layer
            .as_deref()
            .map(Layer::parse)
            .transpose()?
            .unwrap_or(Layer::Normal);
        let [x, y] = gate.position;
        let position = [x, y, 0];
        let mut animations = Vec::new();
        ensure!(
            doc.int_data.len() == 2 * doc.string_data.len(),
            "incomplete pathgate object {id}"
        );
        for (name, &[mode, variant]) in doc.string_data.iter().zip(doc.int_data.as_chunks::<2>().0)
        {
            let file = relative(&path, name)?;
            if file.ends_with(".til") {
                let tile = Tile::parse(&assets.pvf.read(&file)?)?;
                room.collision.apply_pathgate(
                    gate.direction,
                    gate.position,
                    [mode, variant],
                    &tile,
                )?;
            } else {
                ensure!(
                    file.ends_with(".ani") && (0..=2).contains(&mode),
                    "invalid gate attachment"
                );
                if mode == 2 {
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
        result.push(MapObject {
            id,
            path,
            position,
            declaration,
            animations,
            particles: vec![],
            collision,
            // 当前通道只有模式附件，4AB8BE 在没有主体动画时跳过。
            visibility: None,
        });
    }
    Ok(result)
}

impl DungeonScene {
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
        assets.mount("dungeon-resources.json")?;
        assets.mount("active-status-resources.json")?;
        assets.mount("appendage-resources.json")?;
        assets.mount("active-status-hud-resources.json")?;
        assets.mount("equipment-effect-resources.json")?;
        assets.mount("equipment-warning-resources.json")?;
        assets.mount("equipment-buff-resources.json")?;
        assets.mount("equipment-object-resources.json")?;
        assets.mount("character-action-resources.json")?;
        let room = entry.loading_room()?;
        let registered = catalog
            .maps
            .get(&room.map_index)
            .context("missing registered room")?;
        let objects = pathgates(assets, room)?;
        let mut world = MapScene::load(
            assets,
            registered.path.clone(),
            registered.map.clone(),
            objects,
            Some(room.collision.clone()),
        )?;
        world.follow_world(party::spawn(room, active, now)?);
        let view = ActorView::prepare(assets, &mut active.player, character)?;
        Ok(Self {
            entry,
            loaded_at,
            confirmed_at: None,
            world,
            view,
            impacts: Default::default(),
            shake: Default::default(),
            last_object_hit: None,
            last_object_stuck: -1,
            status_hud: Default::default(),
            materials: Default::default(),
            equipment_state: None,
            equipment_dead: false,
            summons: Default::default(),
            local_seat: None,
            others: Vec::new(),
            previous: None,
            outgoing: Vec::new(),
            devices: BindingInputContext::default(),
            bindings: CharacterInputBindings::fixed(),
        })
    }

    /// B264FE…B2667D 在完成地图和角色装入之后等待一秒，再提交加载值。
    pub fn needs_confirmation(&self, now: u64) -> bool {
        self.entry.phase() == EntryPhase::Loading && now.saturating_sub(self.loaded_at) >= 1000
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

    /// 同一份请求先推进本地加载阶段，随后交给认证连接写出。
    pub fn finish(&mut self, request: FinishLoading) -> Result<FinishLoading> {
        self.entry.finish_loading(&request.body())
    }

    /// 仅在首房成功加载后消费服务端确认。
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
    pub fn key_state(&mut self, key: &str, down: bool) -> bool {
        let Some(index) = keyboard_index(key) else {
            return false;
        };
        if !dnf_game::skill::slots::SHORTCUT_KEYS.contains(&index)
            && !self
                .bindings
                .keys
                .values()
                .any(|k| k.kind == 0 && k.key == index)
        {
            return false;
        }
        self.devices.primary.set_key(index, down && self.ready());
        true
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
    ) -> Result<()> {
        self.collect_status(active)?;
        self.update_auras(active, &assets.pvf, now)?;
        let actor = &mut active.player;
        let held = self
            .bindings
            .sample(&mut self.devices, &mut actor.runtime, input);
        actor.update(now, &held, Some(self.world.collision_map()))?;
        self.collect_actions(active)?;
        self.equipment_skills(active, &assets.pvf, now)?;
        active.player.apply_local_notifications()?;
        self.collect_objects(active)?;
        for member in &mut self.others {
            let player = &mut member.active.player;
            player.update(now, &Default::default(), Some(self.world.collision_map()))?;
            player.advance_particles(&assets.pvf)?;
        }
        self.apply_object_actions(active, &assets.pvf, now)?;
        self.collect_motion(active, now)?;
        self.attack_members(active, &assets.pvf)?;
        self.status_attacks(active, &assets.pvf)?;
        self.impacts.advance(assets, now)?;
        active.player.advance_particles(&assets.pvf)?;
        self.shake.consume(&mut active.player.objects.outputs, now);
        for member in &mut self.others {
            self.shake
                .consume(&mut member.active.player.objects.outputs, now);
        }
        self.shake.advance(now);
        let actor = &mut active.player;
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
        ys.extend(self.summons.0.iter().map(|s| s.position[1]));
        let mut scene = self
            .world
            .scene_with_objects(assets, &ys, |scene, assets, index| {
                if index > self.others.len() {
                    return self.draw_summon(scene, assets, index - self.others.len() - 1);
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
        self.impacts.draw(&mut scene, assets, &self.world)?;
        // 地图和角色共用屏幕偏移，HUD 与地图通行、角色坐标保持原值。
        let [dx, dy] = self.shake.offset;
        for state in &mut scene.states {
            state.position[0] = state.position[0].wrapping_add(dx);
            state.position[1] = state.position[1].wrapping_add(dy);
        }
        self.status_hud
            .draw(&mut scene, assets, &self.world, &actor.runtime)?;
        scene.audio.listener = x;
        Ok(scene)
    }

    /// 离屏验证导出实际会话和动作状态，不给游戏窗口添加文字。
    pub fn inspect(&self, active: &ActiveCharacter) -> serde_json::Value {
        let r = &active.player.runtime;
        let room = self.entry.room();
        serde_json::json!({"others":self.member_states(),"phase":self.entry.phase(),"map_path":self.world.map_path,"camera":self.world.camera,
          "map_index":room.map(|v|v.map_index),"start":room.map(|v|&v.start),"gates":room.map(|v|&v.gates),
          "objects":self.world.objects,"position":r.position(),"footprint":r.footprint,
          "summons":self.summons.0.iter().map(|s|serde_json::json!({
              "owner":s.owner,"network":s.network,"index":s.index,"level":s.level,"position":s.position,"waiting":s.waiting.is_some()
          })).collect::<Vec<_>>(),
          "equipment_changes":active.effects.changes,
          "statuses":r.resources.statuses.active().map(|(k,s)|(k.name(),&s.instances)).collect::<std::collections::BTreeMap<_,_>>(),
          "hp":r.hp.value,"passive_objects":active.player.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
          "mp":active.player.usage.mp.value,"z_skill":active.player.z_skill(),
          "z_cooling":r.skills.skills.get(&active.player.z_skill()).is_some_and(|v|v.is_in_cool_time(r.resources.now_ms)),
          "state":format!("{:?}",r.action.state),"motion":r.resources.motions.current_path(),
          "jump_mode":r.action.jump_mode.native_code(),
          "frame":r.resources.motions.motion_snapshot().map(|s|s.frame),"facing":r.resources.facing,
          "velocity":r.physics.axes.map(|a|a.velocity),"attack_boxes":r.resources.motions.current_attack_boxes()})
    }
}
