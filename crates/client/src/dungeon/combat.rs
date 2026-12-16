//! 副本帧更新、地面物品、退出房间和结算。所有命令均通过当前频道发送。
use super::*;
use dnf_game::{character::input::LogicalKey, dungeon::Direction};
use dnf_game::{character::movement::MovementDirection, dungeon::battle::Battle};
use dnf_game::{dungeon::battle::death::DeathScene, particle_scene::Visual};
use dnf_protocol::{Reader, dungeon::*};
use dnf_pvf::{
    monster::MonsterDocument,
    ui::{Control, Parameters},
};
use std::collections::{BTreeMap, BTreeSet};

/// 地面物品优先使用 field image，翻牌使用同一份 STK 中的图标。
pub(super) fn item_image(pvf: &dnf_pvf::Archive, index: u32, field: bool) -> Result<(String, i32)> {
    let items = dnf_pvf::appearance::numbered_paths(&pvf.read("stackable/stackable.lst")?)?;
    let path = relative(
        "stackable/stackable.lst",
        items.get(&index).context("unknown STK")?,
    )?;
    let doc = MonsterDocument::parse(&pvf.read(&path)?)?;
    let image = if field {
        doc.get("[field image]")
    } else {
        None
    }
    .or_else(|| doc.get("[icon]"))
    .context("missing item image")?;
    Ok((image.first()?.to_string(), image.integer(1)?))
}

pub(super) struct Drop {
    item: GroundItem,
    position: [i32; 3],
    image: String,
    frame: i32,
}
pub(super) struct RoomCombat {
    pub(super) battle: Battle,
    pub(super) gauge: Option<super::gauge::MonsterGauge>,
    deaths: DeathScene,
    pub(super) finale: finale::Finale,
    boss_checks: BTreeSet<u16>,
    pub(super) impacts: Vec<crate::actor_view::Impact>,
    pub(super) position: [u8; 2],
    ground: BTreeMap<u16, Drop>,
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

impl RoomCombat {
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
        assets.mount("dungeon-deaths-resources.json")?;
        assets.mount("dungeon-finale-resources.json")?;
        Ok(Self {
            gauge: None,
            finale: Default::default(),
            boss_checks: Default::default(),
            deaths: DeathScene::load(&assets.pvf)?,
            impacts: vec![],
            battle: Battle::load(&assets.pvf, catalog, room, reuse, now)?,
            position: room.start.position,
            ground: BTreeMap::new(),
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
        ys.extend(
            self.deaths
                .scene
                .particles
                .iter()
                .map(|p| p.motion.position[1] as i32),
        );
        ys.extend(self.ground.values().map(|d| d.position[1]));
    }
    /// 复用游戏帧时钟，主体、装备和投掷对象都由同一张地图投影。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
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
            scene.sync_game_animation(id, clock, !right, 1.)
        };
        if let Some(m) = self.battle.monsters.get(index) {
            if m.visible() {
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
                        u8::MAX,
                    )?;
                }
                return Ok(());
            }
            i -= m.objects.instances.len();
        }
        if let Some(particle) = self.deaths.scene.particles.get(i) {
            let Visual::Animation(path, clock) = &particle.visual else {
                anyhow::bail!("death effect requires ANI");
            };
            let point = particle.motion.position.map(|v| v as i32);
            let id = scene.add_control(
                Control::new(
                    format!("monster-death-{i}"),
                    world.screen_position(point, Layer::Normal),
                    Parameters::Animation { path: path.clone() },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, clock, false, particle.scale)?;
            scene.players[id.0]
                .as_mut()
                .context("missing death animation")?
                .image_override = particle.image.clone();
            return Ok(());
        }
        i -= self.deaths.scene.particles.len();
        if let Some(d) = self.ground.values().nth(i) {
            crate::layout::image(
                scene,
                assets,
                &format!("drop-{}", d.item.uid),
                &d.image,
                d.frame,
                world.screen_position(d.position, Layer::Normal),
            )?;
        }
        Ok(())
    }
    /// 仅输出离屏测试数据，不向游戏画面添加文字。
    pub(super) fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"owners":self.owners,"peer_hits":self.battle.received_hits,"object_hits":self.battle.received_object_hits,"result_stage":self.window.as_ref().map(|w|w.stage()),"result_ms":self.window.as_ref().map(|w|w.elapsed),"party_exp":self.window.as_ref().map(|w|w.reward.party),"channel_exp":self.window.as_ref().map(|w|w.reward.channel),"impacts":self.impacts.len(),"open":self.battle.open(),"locked":self.locked,"moving":self.moving,"clear":self.cleared,"result":self.result,"reward":self.reward,"claimed":self.claimed,
        "gauge":self.gauge.as_ref().map(super::gauge::MonsterGauge::inspect),
        "finale_ms":self.finale.elapsed,"death_particles":self.deaths.scene.particles.len(),
        "pieces":self.deaths.scene.particles.iter().filter_map(|p|p.image.as_ref().map(|(path,frame)| (path,frame,p.motion.position))).collect::<Vec<_>>(),
        "ground":self.ground.values().map(|d|(&d.item,d.position)).collect::<Vec<_>>(),
        "monsters":self.battle.monsters.iter().map(|m|serde_json::json!({"uid":m.info.monster_unique_id,"identity":m.identity(),"source":m.source(),"team":m.team(),"master":m.master(),"index":m.info.monster_index,"kind":m.info.monster_type,
           "position":m.position(),"hp":m.hp,"max_hp":m.max_hp(),"level":m.info.monster_level,"state":format!("{:?}",m.state),"frame":m.animation.frame,"hostile":m.hostile,"confirmed":m.acknowledged,"visible":m.visible(),"alpha":m.alpha(),"projectiles":m.objects.instances.len()})).collect::<Vec<_>>()})
    }
}

impl DungeonScene {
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
        now: i32,
    ) -> Result<()> {
        let old = self.combat.position;
        let reuse = matches!(StartMap::parse(&frame.body)?.info, MapInfo::Reuse);
        self.entry.notify(&assets.pvf, maps, frame)?;
        let room = self.entry.loading_room()?;
        let mut world = MapScene::load_dungeon(assets, maps, room)?;
        let mut combat = RoomCombat::load(assets, maps, room, reuse, now)?;
        combat.battle.enter_from(&self.combat.battle, now);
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
        self.equipment_state = None;
        self.equipment_dead = active.player.runtime.hp.dead;
        self.last_object_hit = None;
        self.last_object_stuck = -1;
        self.materials.change_room();
        self.ground
            .insert(old, std::mem::take(&mut self.combat.ground));
        combat.ground = self.ground.remove(&combat.position).unwrap_or_default();
        combat.battle.score = std::mem::take(&mut self.combat.battle.score);
        combat.battle.score.spawn(combat.battle.monsters.len());
        self.combat = combat;
        self.previous = None;
        self.world = world;
        self.confirmed_at = None;
        self.loaded_at = 0;
        if self.combat.battle.open() {
            self.open_gates(assets)?;
        }
        Ok(())
    }
    /// 同一房间的首次报告和继任控制者共用 42。服务端按 UID 幂等确认。
    fn report_death(commands: &mut Vec<(u16, Vec<u8>)>, uid: u16, killer: u16) -> Result<()> {
        let cmd = DieMonster {
            uid,
            killer,
            values: Default::default(),
            contributions: vec![],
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
    }
    /// 首次本地击杀只报告对象身份，掉落和开门必须等频道确认。
    pub(super) fn advance_battle(
        &mut self,
        active: &mut ActiveCharacter,
        now: i32,
        held: &BTreeSet<i32>,
        assets: &mut Assets,
    ) -> Result<()> {
        let c = &mut self.combat;
        let id = active.actor_id;
        let player = &mut active.player;
        let targets = self
            .others
            .iter()
            .map(|m| &m.active.player)
            .collect::<Vec<_>>();
        let deaths = c
            .battle
            .update(player, self.world.collision_map(), now, &targets)?;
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
        // 对应选项页 effect rate 的低、中、高。自动档使用当前场景粒子档位。
        let quality = match assets.options.game.0[3] {
            value @ 0..=2 => value as usize,
            _ => player.particles.quality,
        };
        c.deaths.advance(now, quality)?;
        if !targets.is_empty() {
            c.battle.collect_peer(
                player.runtime.network_identity.context("missing actor")?,
                c.position,
                now,
                &mut self.outgoing,
            )?;
        }
        for delta in c.battle.score.pending.drain(..) {
            if !targets.is_empty() {
                self.outgoing.push(delta.message());
            }
        }
        for (m, killer) in deaths {
            let uid = m.monster_unique_id;
            Self::report_death(&mut self.commands, uid, killer)?;
            if m.monster_type == 3 && c.boss_checks.insert(uid) {
                Self::report_boss(&mut self.commands, id, uid);
            }
        }
        crate::actor_view::Impact::advance(
            &mut c.impacts,
            c.battle.effects.drain(..),
            assets,
            now,
        )?;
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
                .find(|d| (d.position[0] - x).abs() <= w && (d.position[1] - y).abs() <= h)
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
                let m = c
                    .battle
                    .monsters
                    .iter_mut()
                    .find(|m| m.is_map_monster() && m.info.monster_unique_id == death.uid)
                    .context("unknown dead monster")?;
                if m.acknowledged {
                    return Ok(());
                }
                m.confirm_death()?;
                if !death.drops.is_empty() {
                    for item in death.drops {
                        let (image, frame) = item_image(&assets.pvf, item.index, true)?;
                        let [x, y, _] = m.position();
                        c.ground.insert(
                            item.uid,
                            Drop {
                                item,
                                position: [x, y, 0],
                                image,
                                frame,
                            },
                        );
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
            SELECT_CARD if frame.kind == 1 => {
                if r.u8()? == 1 {
                    let mut owners = [255; 4];
                    for owner in &mut owners {
                        *owner = r.u8()?;
                        r.u8()?;
                        let n = r.u8()?;
                        r.take(8 * usize::from(n))?;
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
