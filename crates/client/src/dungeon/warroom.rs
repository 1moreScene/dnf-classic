//! 战场由 89 建立真实场景，88 切换阶段，90/91 驱动同一个 Battle 的怪物工厂。
use super::*;
use dnf_game::dungeon::warroom::WarRoom;
use dnf_protocol::{
    player::PlayerData,
    warroom::{self as wire, WarRoomInfo},
};
use dnf_pvf::town::dungeon::WarRoomLevel;
use std::collections::BTreeMap;
mod early;

pub(super) struct Battle {
    pub room: WarRoom,
    pub(super) pending: early::Pending,
    level: WarRoomLevel,
    pub attacker: u16,
    started: bool,
    wave: u32,
    /// 命令 95 可能排在最后一只怪物的 42 之后。拒绝只对上报时的那一波生效。
    death_wave: Option<u32>,
    kc: [u32; 8],
    kp: [u32; 8],
    received: bool,
}

impl Battle {
    /// 88 先到仍须等 90，休战或成绩阶段立即停止后续攻击。
    pub(super) fn live(&self) -> bool {
        self.started
            && self.received
            && self.room.info.state == wire::BATTLE_SPAWN
            && self.room.result.is_none()
    }

    /// 休战保留移动与地面物品，战斗中的命中和状态通知不跨波交付。
    pub(super) fn truce(&self) -> bool {
        self.started && self.room.info.state == wire::BATTLE_PAUSE && self.room.result.is_none()
    }

    /// 57B31C..57B350 的分组。自由席按原座位加三，红蓝队分别写 0 和 1。
    fn set_team(&self, active: &mut ActiveCharacter, seat: u8) {
        active.player.runtime.pvp_group =
            dnf_game::dungeon::warroom::seat_group(&self.room.info, seat);
    }

    /// B29127 按网络席位决定出生位置，不按本机优先的面板显示序号。
    fn place(
        &self,
        room: &Room,
        actor: &mut ActiveCharacter,
        seat: u8,
        now: i32,
    ) -> Result<[i32; 2]> {
        let point = self
            .room
            .spawn(room, seat, actor.player.runtime.footprint)?;
        party::place(room, actor, now, point)?;
        self.set_team(actor, seat);
        Ok(point)
    }
}

impl DungeonScene {
    /// 只开放当前阶段会消费的触点。自救由频道死亡确认解锁，90 和 91 都到达后才能打怪。
    pub(crate) fn war_touch_mode(&self, job: u8) -> Option<crate::touch_pad::Mode> {
        use crate::touch_pad::Mode;
        let war = self.war.as_ref()?;
        Some(if self.can_request_self_revival() {
            Mode::Revive(job)
        } else if self.confirmed_death(self.revival_seat()) {
            Mode::Idle
        } else if war.live() {
            Mode::Battle(job)
        } else if war.truce() {
            Mode::Pickup(job)
        } else {
            Mode::Idle
        })
    }

    /// 等待面板和开战检查使用同一张 MAP 的 [player number] 下限。
    pub(crate) fn war_minimum(&self) -> Option<i32> {
        Some(self.war.as_ref()?.room.area.map.player_number?[0])
    }

    /// 共用 MAP 装载、碰撞和装备实例。场景 6 的装载完成由房间管理，跳过普通副本命令 40。
    pub(crate) fn load_war(
        assets: &mut Assets,
        catalog: &MapCatalog,
        local: &mut ActiveCharacter,
        characters: &BTreeMap<u16, Character>,
        data: &PlayerData,
        info: WarRoomInfo,
        level: &WarRoomLevel,
        now: i32,
    ) -> Result<Self> {
        let seat = info.seat(local.actor_id).context("war seat missing")?;
        let room = catalog.war_room(&assets.pvf, info)?;
        let entry = room.entry(&assets.pvf, u32::from(room.info.map))?;
        let details = data.local_details().context("missing local war details")?;
        let visual = crate::characters::equipped_character(
            characters
                .get(&local.actor_id)
                .context("missing local identity")?,
            details,
        )?;
        local.install_war_room(&assets.pvf, &visual, details, data.stats_outdated, level)?;
        let mut d = Self::load(assets, entry, catalog, local, visual, now, 0)?;
        d.entry.release_loading()?;
        d.confirmed_at = Some(0);
        d.world.particle_start = Some(0);
        d.local_seat = Some(seat);
        d.war = Some(Battle {
            room,
            pending: Default::default(),
            level: level.clone(),
            attacker: u16::MAX,
            started: false,
            wave: 0,
            death_wave: None,
            kc: [0; 8],
            kp: [0; 8],
            received: false,
        });
        let w = d.war.as_ref().unwrap();
        let point = w.place(d.entry.room().context("missing war map")?, local, seat, now)?;
        d.world.follow_world(point);
        d.install_war_members(assets, characters, data, now)?;
        Ok(d)
    }

    /// B29070 按同房成员的身份及穿戴装配角色。既有席位仅刷新分组，不重置状态或冷却。
    fn install_war_members(
        &mut self,
        assets: &mut Assets,
        characters: &BTreeMap<u16, Character>,
        data: &PlayerData,
        now: i32,
    ) -> Result<()> {
        let w = self.war.as_ref().context("missing war module")?;
        self.combat.battle.install_war_control(&w.room.info, now)?;
        for (i, id) in w.room.info.members().into_iter().enumerate() {
            let Some(id) = id else { continue };
            let seat = i as u8;
            if Some(seat) == self.local_seat {
                continue;
            }
            if let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == id) {
                member.seat = seat;
                self.war
                    .as_ref()
                    .unwrap()
                    .set_team(&mut member.active, seat);
                continue;
            }
            self.install_remote(assets, id, seat, characters, data, now)?;
            let member = self
                .others
                .last_mut()
                .context("missing remote war member")?;
            let w = self.war.as_ref().unwrap();
            member.active.install_war_room(
                &assets.pvf,
                &member.view.character,
                &member.details,
                false,
                &w.level,
            )?;
            w.place(
                self.entry.room().context("missing war map")?,
                &mut member.active,
                seat,
                now,
            )?;
        }
        self.refresh_peer_state();
        Ok(())
    }

    /// 原房号、档位及 MAP 绑定整个场次。离席清理状态来源和循环音效，保留原来的网络空位。
    pub(crate) fn sync_war(
        &mut self,
        assets: &mut Assets,
        local: &mut ActiveCharacter,
        characters: &BTreeMap<u16, Character>,
        data: &PlayerData,
        info: WarRoomInfo,
        now: i32,
        audio: &mut crate::audio::SceneAudio,
    ) -> Result<()> {
        let w = self.war.as_mut().context("not a war scene")?;
        let old = &w.room.info;
        ensure!(
            (old.room, old.map, old.level_separation)
                == (info.room, info.map, info.level_separation),
            "war room changed"
        );
        let changed = old.seats != info.seats;
        if changed
            && old.members().into_iter().flatten().next()
                != info.members().into_iter().flatten().next()
        {
            w.pending.discard_owner();
        }
        let phase_changed = old.state != info.state;
        let resume = old.state == wire::BATTLE_PAUSE && info.state == wire::BATTLE_SPAWN;
        // B29632 在阶段 3 自增。88、91 分帧到达时不能继续取上一波的剩余行。
        if phase_changed && info.state == wire::BATTLE_SPAWN {
            w.wave += 1;
            w.received = false;
        }
        let truce = phase_changed && matches!(info.state, wire::BATTLE_PAUSE | wire::RESULT);
        let seat = info.seat(local.actor_id).context("missing local seat")?;
        w.room.info = info;
        self.local_seat = Some(seat);
        w.set_team(local, seat);
        let members = w.room.info.members();
        if truce {
            w.pending = Default::default();
            // B287CA、B2885B 经 B28320 清场。保留场景、角色、复活记录和本场累计值。
            self.clear_hostile_targets(audio);
            self.devices = Default::default();
            self.touch_input = Default::default();
        }
        if changed {
            self.retain_scene_members(audio, Some(local), |id| members.contains(&Some(id)));
            self.install_war_members(assets, characters, data, now)?;
        }
        if resume {
            let w = self.war.as_ref().context("missing war room")?;
            let map = self.entry.room().context("missing war map")?;
            // B29436 只在休战结束后重置落点，B279D0 对所有在场角色发消息 1。
            for (i, actor) in std::iter::once((seat, &mut *local))
                .chain(self.others.iter_mut().map(|m| (m.seat, &mut m.active)))
            {
                if actor.player.runtime.pvp_group == Some(2) {
                    continue;
                }
                let point = w.room.resume_spawn(
                    map,
                    i,
                    actor.player.runtime.footprint,
                    w.wave - 1,
                    w.kp[usize::from(i)],
                )?;
                party::place(map, actor, now, point)?;
                actor.effects.buffs.apply("unbreakable", now, 3000);
                actor
                    .effects
                    .buffs
                    .sync(&mut actor.player, &assets.pvf, now)?;
                if i == seat {
                    self.world.follow_world(point);
                }
            }
            self.start_actor_clocks(local, now)?;
        }
        Ok(())
    }

    /// 90 与 91 之间不创建虚拟怪物，也不从本机抽第二份模板或位置。
    pub(crate) fn war_notification(
        &mut self,
        frame: &Frame,
        now: i32,
        local: &mut ActiveCharacter,
    ) -> Result<()> {
        let w = self.war.as_mut().context("missing war battle")?;
        w.room.notify(frame, now)?;
        if frame.opcode == 91 {
            w.pending.begin(&w.room.spawn);
            w.received = true;
        }
        if frame.opcode == 90 {
            w.started = true;
            w.attacker = u16::MAX;
            self.devices = Default::default();
            self.touch_input = Default::default();
            // B292E5…B29431 仅首波恢复技能起始冷却，保留待机区落点。
            self.start_actor_clocks(local, now)?;
            local.player.pvp_start_cool_times(now)?;
            for member in &mut self.others {
                member.active.player.pvp_start_cool_times(now)?;
            }
        }
        Ok(())
    }

    /// 休战仍使用公共输入、碰撞及 46 拾取链。只采样方向和已有掉落的拾取键。
    pub(super) fn war_truce(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &Assets,
        now: i32,
        elapsed: u64,
        input: bool,
        audio: &mut crate::audio::SceneAudio,
    ) -> Result<()> {
        use dnf_game::character::input::LogicalKey;
        let actor = &mut local.player;
        let map = self.world.collision_map();
        let pickup = self.combat.before_input(&mut actor.runtime, map, now)?;
        let bindings = &mut actor.skill_environment.bindings;
        self.touch_input.bind(&mut self.devices, bindings);
        let shortcuts = std::mem::replace(&mut bindings.shortcuts, [-1; 12]);
        let enabled = input && !actor.runtime.hp.dead;
        let mut held = bindings.sample(&mut self.devices, &mut actor.runtime, enabled);
        bindings.shortcuts = shortcuts;
        held.retain(|&key| {
            (LogicalKey::Up as i32..=LogicalKey::Right as i32).contains(&key)
                || (pickup.is_some() && key == LogicalKey::Attack as i32)
        });
        actor
            .runtime
            .set_stick(self.touch_input.stick.filter(|_| !held.is_empty()));
        actor.update(now, &held, Some(map))?;
        actor.runtime.pickup_target = None;
        if let Some(uid) = pickup
            && GetState(&actor.runtime.action) == dnf_game::character::state::CharacterState::PickUp
        {
            self.combat
                .begin_pickup(uid, actor.runtime.position(), &mut self.commands)?;
        }
        for member in &mut self.others {
            member
                .active
                .player
                .update(now, &Default::default(), Some(map))?;
        }
        let [x, y, _] = actor.runtime.position();
        self.world.follow_world([x, y]);
        self.collect_motion(local, now)?;
        for tag in self.combat.loot.sounds.drain(..) {
            audio.play(tag);
        }
        self.world.advance_particles(assets, elapsed)?;
        Ok(())
    }

    /// 待机与结算保持角色动作和地图动画，不触发攻击、开门或普通地下城的通关流程。
    pub(super) fn war_wait(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &mut Assets,
        now: i32,
        elapsed: u64,
    ) -> Result<()> {
        for actor in std::iter::once(local).chain(self.others.iter_mut().map(|m| &mut m.active)) {
            let runtime = &mut actor.player.runtime;
            runtime.resources.now_ms = now;
            dnf_game::global::animation::CurrentAnimationProc(&mut runtime.resources.motions, now)?;
        }
        self.world.advance_particles(assets, elapsed)?;
        Ok(())
    }

    /// 4DEA32 只发最后攻击者的实际席号。同一死亡在本波被拒后，等下一波实战再确认上报条件。
    pub(super) fn report_war_death(&mut self, local: &ActiveCharacter) -> Result<()> {
        let w = self.war.as_mut().context("missing war battle")?;
        if w.live()
            && !self.death_sent
            && w.death_wave != Some(w.wave)
            && local.player.runtime.death_report_due()
        {
            let attacker = w.room.info.seat(w.attacker).unwrap_or(wire::OPEN);
            let f = wire::Command::Die(attacker).frame()?;
            self.commands.push((f.opcode, f.body));
            self.death_sent = true;
            w.death_wave = Some(w.wave);
        }
        Ok(())
    }

    /// 1/95 失败不确认阵亡、不开复活窗。0/95 已确认的死亡只能由复活通知解除。
    pub(crate) fn reject_war_death(&mut self) {
        if self.war.as_ref().is_some_and(|w| w.death_wave.is_some())
            && !self.confirmed_death(self.revival_seat())
        {
            self.death_sent = false;
        }
    }

    /// 通知 95 的席位由战场名册还原为 ActorId，死亡确认与用币回执仍分别消费。
    pub(crate) fn war_life(
        &mut self,
        assets: &Assets,
        local: &mut ActiveCharacter,
        actor: u16,
        live: u8,
        coin: u8,
        now: i32,
    ) -> Result<()> {
        ensure!(live <= 1 && coin <= 1, "invalid war life");
        self.revival_time(now);
        // 未用币的复活走神圣祝福分支，不增加整场复活币计数。
        let state = if live == 1 && coin == 0 { 2 } else { live };
        self.change_life(assets, local, actor, state)?;
        if actor == local.actor_id {
            let w = self.war.as_mut().context("missing war battle")?;
            w.death_wave = None;
            if live == 1 {
                w.attacker = u16::MAX;
            }
        }
        Ok(())
    }

    /// 433521、42F078 均向两个 DWORD 数组累加，保留 4→3 重抽落点使用的 +80 值。
    pub(crate) fn add_war_points(&mut self, seat: u8, points: u16) {
        if let Some(w) = &mut self.war {
            let i = usize::from(seat);
            w.kc[i] = w.kc[i].wrapping_add(u32::from(points));
            w.kp[i] = w.kp[i].wrapping_add(u32::from(points));
        }
    }

    /// 计分栏、排名与续战落点共用本场记录；离开房间时随场景回收。
    pub(crate) fn war_points(&self) -> Option<([u32; 8], [u32; 8])> {
        self.war.as_ref().map(|w| (w.kc, w.kp))
    }

    /// 1902 的每波进度同 38 记账，个人积分 94 及阵亡 95 不影响进度。
    pub(crate) fn war_kills(&self) -> Option<(u32, u32, Option<u32>)> {
        Some(self.war.as_ref()?.room.kill_progress(self.revival.wall))
    }

    /// A44582 直接读取模块内的当前波与总波数，满场后暂停生成不改变波次。
    pub(crate) fn war_progress(&self) -> Option<(u32, u32)> {
        let w = self.war.as_ref()?;
        Some((w.wave, w.room.rules.spawn_step_max))
    }

    /// 离屏回放记录真正安装的模块、席位和剩余怪物，和房间表解码结果区分。
    pub(super) fn inspect_war(&self) -> Option<serde_json::Value> {
        let w = self.war.as_ref()?;
        Some(
            serde_json::json!({"room":w.room.info.room,"state":w.room.info.state,
            "members":w.room.info.members(),"local":self.local_seat,"live":w.live(),
            "wave":w.wave,"map":w.room.info.map,"dungeon":w.room.dungeon,"limit":w.room.limit,
            "sequence":w.room.spawn.len(),"finish_point":w.room.result.map(|v|v.finish_point)}),
        )
    }
}
