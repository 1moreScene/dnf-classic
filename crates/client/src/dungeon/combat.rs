//! 副本帧更新、地面物品、退出房间和结算。所有命令均通过当前频道发送。
use super::*;
use dnf_game::dungeon::battle::death::DeathScene;
use dnf_game::{character::input::LogicalKey, dungeon::Direction};
use dnf_game::{character::movement::MovementDirection, dungeon::battle::Battle};
use dnf_protocol::{Reader, dungeon::*};
use dnf_pvf::ui::{Control, Parameters};
use std::collections::{BTreeMap, BTreeSet};

/// 掉落使用已注册物品的落地图像。未声明时沿用图标，避免每次落地重新遍历两张 LST。
fn item_image(assets: &Assets, index: u32) -> Result<(String, i32)> {
    let catalog = assets.equipped_catalog()?;
    if let Some(item) = catalog.1.stackables.get(&index) {
        let image = item.field_image.as_ref().or(item.icon.as_ref()).context("missing STK image")?;
        return Ok((image.path.clone(), image.frame));
    }
    let fields = catalog.item_info(&assets.pvf, index)?;
    let tag = if fields.field("[field image]").is_some() { "[field image]" } else { "[icon]" };
    let frame = fields.args(tag).get(1).context("missing EQU image")?;
    Ok((fields.value(tag).to_owned(), dnf_pvf::script::integer_value(frame)?))
}

/// 角色层共用 AIC 职业、装扮和当前 EQU，2E 新增的 APC 不再单独绘制待机图。
fn prepare_apc(assets: &mut Assets, actor: &mut dnf_game::dungeon::battle::Apc)
    -> Result<crate::actor_view::ActorView> {
    let profile = &actor.ai.scripts.character.profile;
    let name = assets.optional_script_text(&profile.identity.name)?.unwrap_or_default();
    let character = dnf_protocol::Character {
        slot: actor.info.list_index.into(), name, job: profile.identity.job,
        growth: profile.identity.growth, level: actor.info.monster_level,
        pvp_grade: 0, appearance: actor.appearance(),
    };
    crate::actor_view::ActorView::prepare(assets, &mut actor.player, character)
}

pub(super) struct Drop {
    motion: Option<dnf_game::dungeon::buildings::DropMotion>,
    rotation: f32,
    check_at: Option<i32>,
    item: GroundItem,
    position: [i32; 3],
    image: String,
    frame: i32,
}
pub(super) struct RoomCombat {
    pub(super) pending_damage: Vec<dnf_game::character::equipment_effects::EventContext>,
    pub(super) battle: Battle,
    pub(super) apc_views:Vec<crate::actor_view::ActorView>,
    pub(super) gauge: Option<super::gauge::MonsterGauge>,
    pub(super) deaths: DeathScene,
    pub(super) finale: finale::Finale,
    boss_checks: BTreeSet<u16>,
    pub(super) impacts: crate::hit_layers::HitLayers,
    pub(super) position: [u8; 2],
    ground: BTreeMap<u16, Drop>,
    ground_time: i32,
    locked: bool,
    moving: bool,
    attack_held: bool,
    pub(super) window: Option<result::ResultWindow>,
    pub(super) cleared: bool,
    result: Option<[u8; 7]>,
    pub(super) reward: Option<(u32, u32, u32)>,
    owners: Option<[u8; 4]>,
    claimed: bool,
}

impl Drop {
    /// 4A2164 每次失败后等待一秒。只在被卡住时遍历外围，找到可用位置后停表。
    fn check_ground(&mut self, map: &dnf_game::world::CNRDMap, now: i32) {
        if self.check_at.is_some_and(|at| now.wrapping_sub(at) >= 0) {
            let [x, y, _] = self.position;
            if let Some([a, b]) = map.drop_position([x, y], true) {
                self.position = [a, b, 0];
                self.check_at = None;
            } else {
                self.check_at = Some(now.wrapping_add(1000));
            }
        }
    }

    /// 落地当帧转交给普通地面拾取表，后续不再计算轨迹。
    fn advance(&mut self, now: i32) -> Result<()> {
        if let Some(motion) = &mut self.motion {
            (self.position, self.rotation) = motion.advance(now)?;
            if self.position[2] == 0 {
                self.motion = None;
                self.check_at = Some(now.wrapping_add(1000));
            }
        }
        Ok(())
    }
}

impl RoomCombat {
    /// 6206C9 使用已分配的实际物品实例。拾取确认和怪物掉落共用 ground。
    fn place_drop(
        &mut self,
        assets: &Assets,
        item: GroundItem,
        motion: dnf_game::dungeon::buildings::DropMotion,
        now: i32,
    ) -> Result<()> {
        let (image, frame) = item_image(assets, item.index)?;
        let mut drop = Drop {
            motion: Some(motion),
            rotation: 0.,
            check_at: None,
            item,
            position: [0; 3],
            image,
            frame,
        };
        drop.advance(now)?;
        self.ground.insert(drop.item.uid, drop);
        Ok(())
    }
    /// 从房间记录准备动画素材及动作实例，不在地图滑动时重建对象。
    pub(super) fn load(
        assets: &mut Assets,
        catalog: &MapCatalog,
        room: &Room,
        reuse: bool,
        now: i32,
    ) -> Result<Self> {
        assets.mount("dungeon-monsters-resources.json")?;
        assets.mount("dungeon-monster-hud.json")?;
        assets.mount("dungeon-summons-resources.json")?;
        assets.mount("equipment-apc-resources.json")?;
        assets.mount("dungeon-deaths-resources.json")?;
        assets.mount("dungeon-finale-resources.json")?;
        let catalog_items = assets.equipment()?;
        let equipment=if !reuse && matches!(&room.start.info,MapInfo::Create(data)|MapInfo::Recreate(data) if data.monsters.iter().any(MapMonster::is_apc)){
            Some(catalog_items)
        }else{None};
        let mut battle=Battle::load_with_equipment(&assets.pvf,catalog,room,reuse,now,equipment.as_deref())?;
        let apc_views = battle.apcs.iter_mut().map(|a| prepare_apc(assets, a)).collect::<Result<_>>()?;
        Ok(Self {
            pending_damage: vec![],
            gauge: None,
            finale: Default::default(),
            boss_checks: Default::default(),
            deaths: DeathScene::load(&assets.pvf)?,
            impacts: Default::default(),
            battle,apc_views,
            position: room.start.position,
            ground: BTreeMap::new(),
            ground_time: now,
            locked: false,
            moving: false,
            attack_held: false,
            window: None,
            cleared: false,
            result: None,
            reward: None,
            owners: None,
            claimed: false,
        })
    }
    /// 计算脚底深度，投射物使用自身当前位置。
    pub(super) fn add_depths(&self, ys: &mut Vec<i32>) {
        ys.extend(self.battle.monsters.iter().map(|m| m.position()[1]));
        ys.extend(
            self.battle
                .monsters
                .iter()
                .flat_map(|m| &m.objects.instances)
                .map(|o| o.position()[1]),
        );
        ys.extend(self.battle.apcs.iter().map(|a|a.player.runtime.position()[1]));
        ys.extend(self.ground.values().map(|d| d.position[1]));
    }
    /// 复用游戏帧时钟，主体、装备和投掷对象都由同一张地图投影。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        font: &mut crate::font::Font,
        index: usize,
    ) -> Result<()> {
        let mut draw = |name: String,
                        path: &str,
                        pos,
                        right: bool,
                        clock: &dnf_game::animation::CNRDAnimation,
                        alpha: u8|
         -> Result<()> {
            let screen = world.screen_position(pos, Layer::Normal);
            let id = scene.add_control(
                Control::new(
                    name,
                    screen,
                    Parameters::Animation {
                        path: path.to_owned(),
                    },
                )?,
                assets,
            )?;
            scene.set_alpha(id, alpha)?;
            let color = self.battle.monsters.get(index)
                .filter(|m| std::ptr::eq(clock, &m.animation)).and_then(|m| m.action_color());
            scene.states[id.index()].animation_color = color.map(|v| v.0);
            scene.sync_game_animation(id, clock, !right, color.map_or(1., |v| v.1))
        };
        if let Some(m) = self.battle.monsters.get(index) {
            if m.visible() {
                for back in [true, false] {
                    if !back {
                        for (n, path) in m.layers().iter().enumerate() {
                            draw(
                                format!("mob-{}-{}-{n}", m.identity()[0], m.identity()[1]),
                                path,
                                m.position(),
                                m.right,
                                &m.animation,
                                m.alpha(),
                            )?;
                        }
                    }
                    // AE3AC0…AE3B73 负层在主体后面。翻面只对 X 偏移取反。
                    for (n, (sub, [dx, dy])) in m.attached.iter().enumerate() {
                        if (sub.layer < 0) != back {
                            continue;
                        }
                        let mut pos = m.position();
                        pos[0] += if m.right { *dx } else { -*dx };
                        pos[1] += *dy;
                        draw(
                            format!("mob-sub-{}-{}-{n}", m.identity()[0], m.identity()[1]),
                            &sub.path,
                            pos,
                            m.right,
                            &sub.clock,
                            m.alpha(),
                        )?;
                    }
                    if let Some(statuses) = &m.statuses {
                        for (n, layer) in statuses
                            .layers()
                            .enumerate()
                            .filter(|(_, l)| l.back == back)
                        {
                            let mut pos = m.position();
                            pos[2] += layer.z;
                            draw(
                                format!("mob-status-{}-{}-{n}", m.identity()[0], m.identity()[1]),
                                &layer.path,
                                pos,
                                m.right,
                                &layer.animation,
                                m.alpha(),
                            )?;
                        }
                    }
                }
            }
            return Ok(());
        }
        let mut i = index - self.battle.monsters.len();
        for m in &self.battle.monsters {
            if let Some(o) = m.objects.instances.get(i) {
                if !o.dead
                    && let Some(clock) = &o.animation
                {
                    draw(
                        format!(
                            "mob-{}-{}-object-{}",
                            m.identity()[0],
                            m.identity()[1],
                            o.id
                        ),
                        o.animation_path(),
                        o.position(),
                        o.motion.right,
                        clock,
                        o.motion.opacity(),
                    )?;
                    for (j, sub) in o.object_layers().iter().enumerate() {
                        draw(
                            format!(
                                "mob-{}-{}-object-{}-layer-{j}",
                                m.identity()[0],
                                m.identity()[1],
                                o.id
                            ),
                            &sub.path,
                            o.position(),
                            o.motion.right,
                            &sub.clock,
                            o.motion.opacity(),
                        )?;
                    }
                    for (dx, tile) in o.laser_segments() {
                        let [x, y, z] = o.position();
                        draw(
                            format!(
                                "mob-{}-{}-object-{}-tile-{dx}",
                                m.identity()[0],
                                m.identity()[1],
                                o.id
                            ),
                            &tile.path,
                            [x + dx, y, z],
                            o.motion.right,
                            &tile.clock,
                            o.motion.opacity(),
                        )?;
                    }
                }
                return Ok(());
            }
            i -= m.objects.instances.len();
        }
        if let Some(a) = self.battle.apcs.get(i) {
            if !a.acknowledged {
                // 创建消息可在两帧之间抵达；下一次战斗更新统一装载角色层。
                let Some(view) = self.apc_views.get(i) else { return Ok(()) };
                view.draw_in_map(scene, assets, world, &a.player, false)?;
                let r = &a.player.runtime;
                if let Some(clock) = a.unsummon_animation() {
                    let screen = world.screen_position(r.position(), Layer::Normal);
                    let id = scene.add_control(
                        Control::new(format!("apc-unsummon-{}", a.identity()[1]), screen,
                            Parameters::Animation { path: dnf_game::dungeon::battle::Apc::UNSUMMON.into() })?,
                        assets,
                    )?;
                    scene.sync_game_animation(id, clock, false, 1.)?;
                }
                let [x, y] = world.screen_position(r.position(), Layer::Normal);
                view.balloon
                    .draw(scene, assets, font, a.identity()[1], [x, y - r.height])?;
            }
            return Ok(());
        }
        i -= self.battle.apcs.len();
        if let Some(d) = self.ground.values().nth(i) {
            let id = crate::layout::image(
                scene,
                assets,
                &format!("drop-{}", d.item.uid),
                &d.image,
                d.frame,
                world.screen_position(d.position, Layer::Normal),
            )?;
            if d.rotation != 0. {
                scene.sprite_styles.entry(id.index()).or_default().rotation = d.rotation;
            }
        }
        Ok(())
    }
    /// 仅输出离屏测试数据，不向游戏画面添加文字。
    pub(super) fn inspect(&self) -> serde_json::Value {
        // 物件行只在离屏快照中采集，单独构造以免扩展整份房间宏。
        let monsters=self.battle.monsters.iter().map(|m| {
            let objects=m.objects.instances.iter().filter(|o|!o.dead)
                .map(|o|(o.local_identity(),o.definition.index,o.position(),o.level)).collect::<Vec<_>>();
            serde_json::json!({
                "uid":m.info.monster_unique_id,"identity":m.identity(),"source":m.source(),"team":m.team(),
                "master":m.master(),"ai_condition":m.ai_condition(),"index":m.info.monster_index,"kind":m.info.monster_type,
                "position":m.position(),"hp":m.hp,"max_hp":m.max_hp(),"level":m.info.monster_level,
                "state":format!("{:?}",m.state),"frame":m.animation.frame,"hostile":m.hostile,
                "confirmed":m.acknowledged,"visible":m.visible(),"alpha":m.alpha(),
                "projectiles":m.objects.instances.len(),"object_rows":objects
            })
        }).collect::<Vec<_>>();
        serde_json::json!({"paid_gold":self.window.as_ref().and_then(|w|w.paid_gold()),"paid_owners":self.window.as_ref().map(|w|w.paid),"card_cost":self.window.as_ref().map(|w|w.reward.cost),"owners":self.owners,"peer_hits":self.battle.received_hits,"object_hits":self.battle.received_object_hits,"result_stage":self.window.as_ref().map(|w|w.stage()),"result_ms":self.window.as_ref().map(|w|w.elapsed),"party_exp":self.window.as_ref().map(|w|w.reward.party),"channel_exp":self.window.as_ref().map(|w|w.reward.channel),"impacts":self.impacts.len(),"open":self.battle.open(),"locked":self.locked,"moving":self.moving,"clear":self.cleared,"result":self.result,"reward":self.reward,"claimed":self.claimed,
        "gauge":self.gauge.as_ref().map(super::gauge::MonsterGauge::inspect),
        "finale_ms":self.finale.elapsed,"death_particles":self.deaths.scene.particles.len(),
        "pieces":self.deaths.scene.particles.iter().filter_map(|p|p.image.as_ref().map(|(path,frame)| (path,frame,p.motion.position))).collect::<Vec<_>>(),
        "ground":self.ground.values().map(|d|(&d.item,d.position)).collect::<Vec<_>>(),
        "monsters":monsters})
    }
}

impl DungeonScene {
    /// 494893…494A03、495D17 只在建房时计算。换房后重访保留已经消耗的绑定。
    pub(super) fn bind_map_contents(&mut self, local: &ActiveCharacter) -> Result<()> {
        let Some(traps) = &mut self.world.traps else {
            return Ok(());
        };
        if traps.bound {
            return Ok(());
        }
        let room = self.entry.room().context("missing room")?;
        let start = &room.start;
        let mut seats = [None; 4];
        seats[usize::from(self.local_seat.unwrap_or_default())] = Some(local.actor_id);
        for m in &self.others {
            seats[usize::from(m.seat)] = Some(m.active.actor_id);
        }
        let cell = self.entry.script().mazes
            [usize::from(self.entry.layout().context("missing maze")?.info.maze_index)]
        .cell(start.position.map(i32::from))?;
        let seed = start
            .map_random_seed
            .wrapping_add(u32::from(room.map_index))
            .wrapping_add(u32::from(cell))
            .wrapping_add(seats.iter().flatten().count() as u32)
            .wrapping_add(
                seats
                    .into_iter()
                    .map_while(|s| s)
                    .map(u32::from)
                    .sum::<u32>(),
            );
        let offset = self.world.map.passive_objects.len() + room.gates.len();
        let contents = dnf_game::dungeon::buildings::Contents::bind(
            &self.world.map.dungeon.special_passive_objects,
            start,
            seed,
        )?;
        for (i, value) in contents.into_iter().enumerate() {
            traps.contents.insert((i + offset).try_into()?, value);
        }
        // 629930 的 +114 → +94 → +A4 来自 495F6B，+B8 才是基准等级。
        traps.minimum_required_level = self.entry.script().minimum_required_level;
        traps.bound = true;
        Ok(())
    }

    /// 释放一次即移出绑定表，掉落、隐藏怪和残留足迹都使用同一 MAP 实例。
    pub(super) fn release_map_contents(&mut self, assets: &Assets, now: i32) -> Result<()> {
        let pvf = &assets.pvf;
        let Some(traps) = &mut self.world.traps else {
            return Ok(());
        };
        let releases = traps.world.take_map_releases();
        for (team, position) in traps.world.take_bells() {
            self.combat.battle.ring_bell(team, position, now);
        }
        for [net, row] in releases {
            if net != dnf_protocol::peer::MAP_OBJECT_NETWORK {
                continue;
            }
            let Some(contents) = traps.contents.remove(&row) else {
                continue;
            };
            let motions = dnf_game::dungeon::buildings::DropMotion::scatter(&contents, row, now);
            for (item, motion) in contents.items.into_iter().zip(motions) {
                self.combat.place_drop(assets, item.ground(), motion, now)?;
            }
            for m in contents.monsters {
                self.combat.battle.release_box_monster(
                    pvf,
                    self.entry.room().context("missing room")?,
                    m,
                    contents.position,
                    now,
                )?;
            }
        }
        self.world.refresh_map_collision();
        Ok(())
    }
    /// 收到 38 后只切换可通行方向的开门附件，地图、角色和非通道物件的时钟保留。
    fn open_gates(&mut self, assets: &mut Assets) -> Result<()> {
        let room = self.entry.current_mut().context("missing room")?;
        let gates = pathgates(assets, room, true)?;
        let start = self
            .world
            .objects
            .len()
            .checked_sub(gates.len())
            .context("missing gates")?;
        for (old, new) in self.world.objects[start..].iter_mut().zip(gates) {
            ensure!(old.id == new.id, "pathgate order changed");
            old.animations = new.animations;
        }
        Ok(())
    }
    /// 通知 29 切图，按返回方向选门和朝向，不重新创建角色或恢复生命。
    pub(crate) fn change_room(
        &mut self,
        assets: &mut Assets,
        maps: &MapCatalog,
        frame: &Frame,
        active: &mut ActiveCharacter,
        data: &mut dnf_protocol::player::PlayerData,
        now: i32,
    ) -> Result<()> {
        let old = self.combat.position;
        let reuse = matches!(StartMap::parse(&frame.body)?.info, MapInfo::Reuse);
        self.entry.notify(&assets.pvf, maps, frame)?;
        let room = self.entry.loading_room()?;
        let mut world = MapScene::load_dungeon(assets, maps, room)?;
        let mut combat = RoomCombat::load(assets, maps, room, reuse, now)?;
        combat.battle.enter_from(&self.combat.battle, now);
        if reuse && let Some(saved)=self.saved_objects.remove(&combat.position) {
            world.objects.retain(|o|!o.dynamic());
            world.collision_map.passive_objects.clear();
            world.collision_map.passive_objects.extend(world.objects.iter().filter_map(|o| o.collision));
            world.traps=Some(saved);
            world.refresh_map_collision();
            room.collision.passive_objects.clone_from(&world.collision_map().passive_objects);
        }
        let gate = room
            .gates
            .iter()
            .find(|g| g.destination == Some(old.map(i32::from)))
            .context("missing return gate")?;
        let departed: Vec<_> = std::iter::once(&*active)
            .chain(self.others.iter().map(|m| &m.active))
            .flat_map(|a| {
                a.player
                    .objects
                    .instances
                    .iter()
                    .map(|o| o.local_identity())
            })
            .chain(self.summons.0.iter().filter_map(|s| s.network))
            .collect();
        let place = |a: &mut ActiveCharacter| -> Result<[i32; 2]> {
            let point = room.spawn_at(a.actor_id, a.player.runtime.footprint, gate.area())?;
            let statuses = &mut a.player.runtime.resources.statuses;
            for &id in &departed {
                statuses.forget(id);
            }
            statuses.attacks.clear();
            for axis in &mut a.player.runtime.physics.axes {
                axis.velocity = 0.;
            }
            a.player.runtime.resources.facing =
                if gate.direction == dnf_game::dungeon::Direction::Left {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
            party::place(room, a, now, point)?;
            Ok(point)
        };
        world.follow_world(place(active)?);
        for m in &mut self.others {
            place(&mut m.active)?;
            m.reset_room();
        }
        self.impacts = Default::default();
        self.shake = Default::default();
        self.summons = Default::default();
        self.npcs.clear();
        self.equipment_state = None;
        self.equipment_dead = active.player.runtime.hp.dead;
        self.last_object_hit = None;
        self.last_object_stuck = -1;
        self.materials.change_room();
        self.ground
            .insert(old, std::mem::take(&mut self.combat.ground));
        combat.ground = self.ground.remove(&combat.position).unwrap_or_default();
        combat.battle.score = std::mem::take(&mut self.combat.battle.score);
        combat.battle.score.spawn(combat.battle.monsters.len()+combat.battle.apcs.iter().filter(|a|a.hostile()).count());
        self.combat = combat;
        if let Some(previous)=self.world.traps.take(){
            self.saved_objects.insert(old,previous);
        }
        self.previous = None;
        self.world = world;
        self.confirmed_at = None;
        self.loaded_at = 0;
        if self.combat.battle.open() {
            self.open_gates(assets)?;
        }
        if !reuse {
            self.consume_room_fatigue(data);
        }
        Ok(())
    }
    /// 同一房间的首次报告和继任控制者共用 42。服务端按 UID 幂等确认。
    fn report_death(commands: &mut Vec<(u16, Vec<u8>)>, uid: u16, killer: u16,
        contributions: Vec<(u16,u16,u32,u16)>) -> Result<()> {
        let cmd = DieMonster {
            uid,
            killer,
            values: Default::default(),
            contributions,
            extra: Default::default(),
            random: rand::random(),
        };
        commands.push((DIE_MONSTER, cmd.body()?));
        Ok(())
    }
    /// 命令 127 的槽表校验由网络发送入口追加。
    fn report_boss(commands: &mut Vec<(u16, Vec<u8>)>, actor: u16, uid: u16) {
        let mut body = actor.to_le_bytes().to_vec();
        body.extend(uid.to_le_bytes());
        commands.push((BOSS_CHECK, body));
    }
    /// 领主控制者在 38 和 127 之间离开时，由当前房主补交本人校验。
    pub(super) fn resume_deaths(&mut self) {
        for m in &self.combat.battle.monsters {
            if m.is_map_monster()
                && m.acknowledged
                && m.info.monster_type == 3
                && m.master().is_none()
            {
                Self::report_boss(
                    &mut self.commands,
                    self.combat.battle.local_actor(),
                    m.info.monster_unique_id,
                );
            }
        }
        // retain_control 已将离线控制者的 APC 交给现任房主，收到过 127 的对象无需重交。
        let c = &mut self.combat;
        for a in &c.battle.apcs {
            let uid = a.info.monster_unique_id;
            if a.hostile() && a.info.role() == 3 && a.acknowledged
                && a.player.runtime.controlling && c.boss_checks.insert(uid)
            {
                Self::report_boss(&mut self.commands, c.battle.local_actor(), uid);
            }
        }
    }
    /// 首次本地击杀只报告对象身份，掉落和开门必须等频道确认。
    pub(super) fn advance_battle(
        &mut self,
        active: &mut ActiveCharacter,
        now: i32,
        held: &BTreeSet<i32>,
        assets: &mut Assets,
    ) -> Result<()> {
        self.attack_apcs(active,now)?;
        let c = &mut self.combat;
        let id = active.actor_id;
        for a in c.battle.apcs.iter_mut().skip(c.apc_views.len()) {
            c.apc_views.push(prepare_apc(assets, a)?);
        }
        let player = &mut active.player;
        let targets = self
            .others
            .iter()
            .map(|m| &m.active.player)
            .collect::<Vec<_>>();
        c.battle.install_attack_targets(self.world.traps.as_ref().map(|t| &t.world));
        let deaths = c
            .battle
            .update(player, self.world.collision_map(), now, &targets)?;
        c.battle.resolve_zealots(&assets.pvf, self.world.collision_map(), player, now)?;
        c.battle.create_apc_objects(&assets.pvf,self.world.collision_map(),player,&targets,now)?;
        for (a,view) in c.battle.apcs.iter_mut().zip(&mut c.apc_views) {
            if !a.acknowledged && !a.unsummoning() {
                if a.apply_pending_equipment(
                    &assets.pvf,
                    assets.equipped_catalog()?,
                    &active.equipment_rules,
                    now,
                )? {
                    let mut character = view.character.clone();
                    character.appearance = a.appearance();
                    view.refresh_appearance(assets, &mut a.player, &character)?;
                }
                if a.player.runtime.controlling {
                    a.install_item_summon(&assets.pvf, &mut self.summons, self.local_seat.unwrap_or_default(), now)?;
                }
                a.player.advance_particles(&assets.pvf)?;
                if let Some(text) = a.take_speech()
                    && let Some(line) = assets.optional_script_text(&text)?
                {
                    view.balloon.show(&line);
                }
            }
        }
        let local = player
            .runtime
            .network_identity
            .context("missing damage viewer")?;
        let mut reports = Vec::new();
        for a in &mut c.battle.apcs {
            let r = &mut a.player.runtime;
            let position = r.position();
            self.impacts.numbers.statuses(
                &mut r.resources.statuses,
                position,
                r.height,
                local,
                false,
                now,
            );
            reports.extend(r.damage.reports.drain(..).map(|p| (p, position)));
        }
        let mut statuses = Vec::new();
        for m in &mut c.battle.monsters {
            let position = m.position();
            reports.extend(m.take_damage_reports().into_iter().map(|p| (p, position)));
            if m.statuses.is_none() {
                continue;
            }
            let height = m.hit_height();
            if let Some(states) = &mut m.statuses {
                for packet in states.outgoing.drain(..) {
                    if !targets.is_empty() {
                        statuses.push(packet.message()?);
                    }
                }
                self.impacts
                    .numbers
                    .statuses(states, position, height, local, false, now);
                states.advance_visuals(
                    &assets.pvf,
                    &mut player.particles,
                    position,
                    height,
                    now,
                )?;
            }
        }
        for &(p, position) in &reports {
            let own = c.battle.damage_owner(p.attacker, player);
            self.impacts.numbers.hit(
                p,
                position,
                own,
                Some(local),
                &mut player.runtime.damage,
                &self.world,
                now,
            );
        }
        c.advance_finale(now);
        for m in &c.battle.monsters {
            if m.needs_boss_check() && c.boss_checks.insert(m.info.monster_unique_id) {
                Self::report_boss(&mut self.commands, id, m.info.monster_unique_id);
            }
        }
        c.update_gauge(assets, now)?;
        for effect in &c.battle.death_effects {
            // 4CBE14 → AD61F0 从主体首帧的 ANI 偏移、IMG 裁剪与缩放求上沿。
            let body = assets.animation(&effect.body)?;
            let height = body
                .frames
                .first()
                .context("monster waiting frame missing")?
                .bounds(assets, 1.)?
                .top;
            c.deaths.emit(effect, height)?;
        }
        c.deaths.advance(now, player.particles.quality)?;
        if !targets.is_empty() {
            let first = self.outgoing.len();
            c.battle.collect_peer(
                player.runtime.network_identity.context("missing actor")?,
                c.position,
                now,
                &mut self.outgoing,
            )?;
            let index = self.outgoing[first..]
                .iter()
                .rposition(|m| m.opcode == dnf_protocol::peer::HIT)
                .map_or(first, |i| first + i + 1);
            self.outgoing.splice(
                index..index,
                statuses
                    .into_iter()
                    .chain(reports.into_iter().map(|(p, _)| p.message())),
            );
            // 69B030 在命中回调中创建物件。先交付父物件的 13，再发子物件的 15。
            self.outgoing.extend(player.objects.take_messages());
        }
        for delta in c.battle.score.pending.drain(..) {
            if !targets.is_empty() {
                self.outgoing.push(delta.message());
            }
        }
        for (m, killer) in deaths {
            let uid = m.monster_unique_id;
            Self::report_death(&mut self.commands, uid, killer, c.battle.death_contributions(uid))?;
            if m.role() == 3 && c.boss_checks.insert(uid) {
                Self::report_boss(&mut self.commands, id, uid);
            }
        }
        c.ground_time = now;
        for d in c.ground.values_mut() {
            d.advance(now)?;
            d.check_ground(self.world.collision_map(), now);
        }
        c.impacts.advance(c.battle.effects.drain(..), assets, now)?;
        let [x, y, _] = player.runtime.position();
        if player.runtime.hp.dead {
            if !self.death_sent && !c.cleared {
                let mut body = (x as u16).to_le_bytes().to_vec();
                body.extend((y as u16).to_le_bytes());
                self.commands.push((DIE_CHARACTER, body));
                self.death_sent = true;
            }
            return Ok(());
        }
        let attack = held.contains(&(LogicalKey::Attack as i32));
        if !std::mem::replace(&mut c.attack_held, attack) && attack {
            let [w, h] = player.runtime.footprint;
            if let Some(d) = c
                .ground
                .values()
                .find(|d| {
                    d.motion.is_none()
                        && (d.position[0] - x).abs() <= w
                        && (d.position[1] - y).abs() <= h
                })
            {
                let request = GetItem {
                    uid: d.item.uid,
                    kind: 0,
                    actor_position: [x as u16, y as u16],
                    item_position: [d.position[0] as u16, d.position[1] as u16],
                    random: rand::random(),
                };
                self.commands.push((GET_ITEM, request.body()));
            }
        }
        let Some(room) = self.entry.room() else {
            return Ok(());
        };
        let gate = room
            .gates
            .iter()
            .find(|g| g.destination.is_some() && g.contains([x, y]));
        if gate.is_none() {
            c.locked = false;
        }
        // 角色落在入口矩形时不会因房间已清空立刻折返。
        if c.battle.open()
            && !c.cleared
            && !c.locked
            && !c.moving
            && !c
                .battle
                .monsters
                .iter()
                .any(|m| m.is_map_monster() && m.hostile && m.info.monster_type == 3)
            && !c.battle.apcs.iter().any(|a|a.hostile()&&a.info.monster_type==8)
            && let Some(dest) = gate.and_then(|g| {
                let key = match g.direction {
                    Direction::Left => LogicalKey::Left,
                    Direction::Right => LogicalKey::Right,
                    Direction::Up => LogicalKey::Up,
                    Direction::Down => LogicalKey::Down,
                };
                g.destination.filter(|_| held.contains(&(key as i32)))
            })
        {
            let cmd = MoveMap {
                position: dest.map(|v| v as u8),
                actor_position: [x as u32, y as u32],
                value_490033: 0,
                values_54: Default::default(),
                values_6c: Default::default(),
                random: rand::random(),
            };
            self.commands.push((MOVE_MAP, cmd.body()));
            c.moving = true;
        }
        Ok(())
    }
    /// 通知 38 包含物品数及领主坐标，通知 31 后提交普通评分，35 后启动通关窗口。
    pub(crate) fn battle_frame(
        &mut self,
        assets: &mut Assets,
        frame: &Frame,
        seat: u8,
    ) -> Result<()> {
        let c = &mut self.combat;
        let mut r = Reader::new(&frame.body);
        match frame.opcode {
            CHANGE_CHARAC_LIVE => {
                let actor = r.u16()?;
                let alive = r.u8()?;
                r.finish()?;
                if alive == 0
                    && let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == actor)
                {
                    m.active.player.runtime.assign_hp(0, true);
                }
            }
            MONSTER_DIED => {
                let death = MonsterDied::parse(&frame.body)?;
                let [x,y,_]=if let Some(a)=c.battle.apcs.iter_mut().find(|a|a.hostile()&&a.info.monster_unique_id==death.uid){
                    if a.acknowledged{return Ok(())}
                    a.acknowledged=true;
                    a.player.runtime.assign_hp(0,true);
                    a.player.runtime.position()
                }else{
                    let m=c.battle.monsters.iter_mut().find(|m|m.is_map_monster()&&m.info.monster_unique_id==death.uid)
                        .context("unknown dead monster")?;
                    if m.acknowledged{return Ok(())}
                    m.confirm_death()?;
                    *self.gate_kills.entry(i32::from(m.info.monster_index)).or_default() += 1;
                    m.drop_origin()
                };
                if let Some(n) = std::num::NonZeroU32::new(death.drops.len().try_into()?) {
                    let [x,y] = self.world.collision_map().drop_position([x,y], false).unwrap_or([x,y]);
                    for item in death.drops {
                        let motion = dnf_game::dungeon::buildings::DropMotion::monster(
                            death.uid, n, &item, [x, y, 0], c.ground_time,
                        );
                        c.place_drop(assets, item, motion, c.ground_time)?;
                    }
                }
                if c.battle.open() {
                    self.open_gates(assets)?;
                }
            }
            ITEM_PICKED => {
                c.ground.remove(&r.u16()?);
            }
            BOSS_CHECK => {
                ensure!(r.u8()? == 1, "boss check rejected");
                let last = r.u8()?;
                ensure!(last <= 1, "invalid last boss flag");
                let uid = r.u16()?;
                r.finish()?;
                c.battle.boss_checked(uid, last == 1)?;
                c.boss_checks.insert(uid);
            }
            DUNGEON_CLEAR if !c.cleared => {
                r.finish()?;
                c.cleared = true;
                self.report = c.battle.score.report(self.others.len() + 1);
                self.commands.push((SET_PLAY_RESULT, self.report.body()));
            }
            PLAY_RESULT => {
                c.result = Some(r.take(7)?.try_into()?);
                r.finish()?;
            }
            CLEAR_REWARD if c.reward.is_none() => {
                let reward = ClearReward::parse(&frame.body)?;
                ensure!(seat < 4, "invalid reward seat");
                reward.total()?;
                let window = result::ResultWindow::new(assets, reward, seat)?;
                c.reward = Some((
                    window.reward.base,
                    window.reward.rank,
                    window.gold(seat).unwrap_or_default(),
                ));
                c.window = Some(window);
            }
            CARD_SELECT_RIGHT_STATE if frame.kind==1 && r.u8()?==1 =>{
                let rights=[r.u16()?,r.u16()?,r.u16()?,r.u16()?];
                r.finish()?;
                if let Some(w)=&mut c.window{w.rights(rights);}
            }
            SELECT_CARD if frame.kind == 1 => {
                if r.u8()? == 1 {
                    let mut owners = [255; 4];
                    let mut paid=[255;4];
                    let mut items:[Vec<(u32,u32)>;4]=Default::default();
                    for i in 0..4{
                        owners[i]=r.u8()?;
                        paid[i]=r.u8()?;
                        ensure!(paid[i]<4||paid[i]==255,"invalid paid card owner");
                        for _ in 0..r.u8()?{items[i].push((r.u32()?,r.u32()?));}
                    }
                    r.finish()?;
                    c.claimed |= owners.contains(&seat);
                    ensure!(
                        owners.iter().all(|&s| s == 255 || s < 4),
                        "invalid card owner"
                    );
                    c.owners = Some(owners);
                    if let Some(w) = &mut c.window {
                        w.confirm(owners);
                        w.confirm_paid(paid,items);
                    }
                }
            }
            MOVE_MAP if frame.kind == 1 => {
                c.moving = false;
                c.locked = true;
            }
            _ => {}
        }
        Ok(())
    }
}
