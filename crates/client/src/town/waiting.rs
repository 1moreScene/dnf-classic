//! 场景 4 的待机酒馆使用职业角色的三轴物理、公共按键与对等动作。
use dnf_game::global::animation::{CreateAnimation, GetCurrentAnimation, IsEnd, ProcAnimation};
use dnf_game::global::object::GetDirection;
use super::*;
use crate::active_character::ActiveCharacter;
use dnf_game::{animation::CNRDAnimation, particle::Emitter, particle_scene::GraphicSource};
use std::sync::Arc;
use dnf_protocol::{
    Character,
    nudp::PeerMessage,
    peer::{MOTION, MotionPacket, ObjectMessage, SET_STATE},
    player::PlayerData,
    pvp::{EMPTY, PvpRoomInfo},
};

pub(super) struct Fighter {
    pub(super) active: ActiveCharacter,
    pub(super) view: ActorView,
    pub(super) side: crate::appearance::PvpAppearance,
    equipment: Vec<dnf_protocol::player::EquippedItem>,
    room: u16,
    seat: u8,
    motion: Option<MotionPacket>,
    previous: Option<(MotionPacket, i32)>,
    normalize: Option<LevelNormalize>,
}

const LIBRA: &str = "common/etc/animation/levelnormalizelibra.ani";
const PARTICLE: &str = "common/etc/particle/levelnormalize.ptl";

/// 4ECA67…4ECC9D 每个角色独立拥有时钟、图形对象和粒子发生器。
struct LevelNormalize {
    start: i32,
    libra: CNRDAnimation,
    source: Arc<GraphicSource>,
    emitter: Emitter,
    cues: usize,
}
impl LevelNormalize {
    /// 4ECA91、4ECB6A 通过 PVF 的原路径装载两份资源，首帧从登记时刻开始。
    fn new(assets: &mut Assets, actor: &mut PlayerCharacter, start: i32) -> Result<Self> {
        assets.mount("pvp-normalize-resources.json")?;
        let mut libra = CreateAnimation(assets.game_animation(LIBRA)?, start)?;
        ProcAnimation(&mut libra, start)?;
        Ok(Self {
            start,
            libra,
            source: GraphicSource::load(&assets.pvf, PARTICLE)?,
            emitter: actor.particles.emitter(start),
            cues: 0,
        })
    }

    /// 4ECBC3 按角色计时器播放两次提示，2340 毫秒停发并使用 850 号词条。
    fn advance(
        &mut self,
        actor: &mut PlayerCharacter,
        now: i32,
        audio: &mut crate::audio::SceneAudio,
    ) -> Result<bool> {
        ProcAnimation(&mut self.libra, now)?;
        let elapsed = now.wrapping_sub(self.start);
        const CUES: [(i32, &str); 2] = [(300, "LEVELING_OFF"), (1920, "LEVELING_FLASH")];
        while let Some(&(time, sound)) = CUES.get(self.cues) {
            if elapsed < time {
                break;
            }
            audio.play(sound);
            self.cues += 1;
        }
        if elapsed < 0x924 && !self.emitter.complete() {
            actor.particles.emit_following(
                &self.source,
                &mut self.emitter,
                actor.runtime.position(),
                now,
                None,
            )?;
        }
        Ok(elapsed >= 0x924)
    }
}

impl Fighter {
    /// 4ECAFF…4ECB3F 将天平挂在角色 Z 加高度的位置，PTL 各实例使用自己的世界坐标。
    pub(super) fn draw_effects(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        head: [i32; 2],
    ) -> Result<()> {
        let actor = self.active.actor_id;
        for (i, p) in self.active.player.particles.particles.iter().enumerate() {
            world.draw_particle(
                scene,
                assets,
                format!("waiting-particle-{actor}-{i}"),
                p,
                p.layer()?,
            )?;
        }
        if let Some(effect) = &self.normalize
            && !IsEnd(&effect.libra)
        {
            let id = scene.add_control(
                Control::new(
                    format!("pvp-libra-{actor}"),
                    head,
                    Parameters::Animation { path: LIBRA.into() },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.libra, false, 1.)?;
        }
        Ok(())
    }
}

impl Serialize for Fighter {
    /// 回放只读取物理和状态，不复制职业对象及其资源。
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let r = &self.active.player.runtime;
        let motion =
            GetCurrentAnimation(&r.resources.motions).map(|(key, _)| format!("{:?}", key.action));
        serde_json::json!({
            "position": r.position(), "state": format!("{:?}", r.action.state),
            "seat": self.seat, "motion": motion, "hp": r.hp.value,
            "shadow_type": format!("{:?}", r.resources.surface.shadow_type),
            "worn": self.view.inspect_equipment(&self.active.player),
            "max_hp": r.attributes.integer("[hp max]").ok(), "stats": r.attributes.primary_stats().ok(),
            "libra": self.normalize.as_ref().and_then(|n| n.libra.frame),
            "particles": self.active.player.particles.particles.len(),
            "cues": self.normalize.as_ref().map(|n| n.cues)
        }).serialize(s)
    }
}

impl TownScene {
    /// 名册和资料异步到达。保留同席对象，避免准备或换队时回到出生点。
    pub(crate) fn prepare_waiting(
        &mut self,
        assets: &mut Assets,
        room: &PvpRoomInfo,
        local: &Character,
        data: &PlayerData,
        now: i32,
        normalized: &mut BTreeSet<u16>,
    ) -> Result<()> {
        // 4DF210 的观察者保留座位和最后坐标，不再参加场景更新或接收动作。
        let count = self.waiting.len();
        let local_id = self.entry.actor_id;
        let was_present = self.waiting.contains_key(&local_id);
        self.waiting.retain(|id, f| {
            f.room == room.state.room && room.seats.changes.get(usize::from(f.seat))
                .is_some_and(|s| s.actor == *id && !s.observer())
        });
        if was_present && !self.waiting.contains_key(&local_id) {
            self.clear_input();
        }
        for s in &room.seats.changes {
            let id = s.actor;
            if id == EMPTY || s.observer() {
                continue;
            }
            let mine = id == self.entry.actor_id;
            let (who, point) = if mine {
                (local, self.player.position())
            } else if let Some(p) = self.players.get(&id) {
                (&p.character, p.player.position())
            } else {
                continue;
            };
            let side = crate::appearance::PvpAppearance::new(room, local_id, id)?;
            let Some(details) = data.details.iter().find(|d| d.actor_id == id) else {
                continue;
            };
            let alive = if mine {
                data.active_creature().is_some_and(|record| record.alive())
            } else {
                assets.title_overrides.creature_alive(details)
            };
            if let Some(f) = self.waiting.get_mut(&id) {
                f.side = side;
                // 待机角色独立于本机 HUD 和战场角色，原地更新武器表、装备属性和技能。
                if f.equipment != details.equipment || f.active.creature_alive != alive {
                    f.active.creature_alive = alive;
                    f.active.install_details(&assets.pvf, who, details, true)?;
                    f.equipment.clone_from(&details.equipment);
                }
                f.view
                    .refresh_appearance(assets, &mut f.active.player, who)?;
                continue;
            }
            assets.mount("character-action-resources.json")?;
            let mut character = who.clone();
            character.slot = id;
            let mut active = ActiveCharacter::from_assets_with_creature(
                assets, &character, details, false, now, alive,
            )?;
            active.install_pvp(&assets.pvf, &character, details, mine && data.stats_outdated)?;
            let actor = &mut active.player;
            actor.runtime.controlling = mine;
            actor.runtime.physics.locally_controlled = mine;
            actor.skill_environment.controlling = mine;
            // 待机酒馆直接加载 MAP，没有地下城和对战地图编号。
            actor.runtime.resources.surface.shadow_type = self.world.shadow_type;
            actor.place_in_scene(u32::from(id) * u32::from(s.seat), now, point)?;
            let view = ActorView::prepare(assets, actor, character)?;
            actor.runtime.refresh_room_motion(true)?;
            let normalize = if normalized.insert(id) {
                Some(LevelNormalize::new(assets, actor, now)?)
            } else {
                None
            };
            self.waiting.insert(
                id,
                Fighter {
                    equipment: details.equipment.clone(),
                    side,
                    normalize,
                    active,
                    view,
                    room: room.state.room,
                    seat: s.seat,
                    motion: None,
                    previous: None,
                },
            );
        }
        if self.waiting.len() != count
            && let Some(f) = self.waiting.get_mut(&self.entry.actor_id)
        {
            f.previous = None;
        }
        Ok(())
    }

    /// 使用 4E8140 的方向、双击奔跑和跳跃。待机不执行攻击、拾取及技能命中，不提交城镇坐标。
    pub(crate) fn advance_waiting(
        &mut self,
        assets: &Assets,
        elapsed: u64,
        now: i32,
        input: bool,
        audio: &mut crate::audio::SceneAudio,
        packets: &mut Vec<PeerMessage>,
        ui: &mut crate::game_ui::GameUi,
    ) -> Result<()> {
        self.touch_input.bind(&mut self.input_devices,&self.input_bindings);
        let mut held = self.input_bindings.pressed_keys(&self.input_devices);
        self.input_devices.primary.finish_frame();
        if !input {
            held.clear();
        }
        let empty = BTreeSet::new();
        // 观察者仍需收到场上角色的位置，即使房间只有一名参战者。
        let network = self.pvp_seats.iter().flatten().nth(1).is_some();
        for (&id, f) in &mut self.waiting {
            let mine = id == self.entry.actor_id;
            let actor = &mut f.active.player;
            if mine && !input {
                actor.runtime.checker.clear();
            }
            if mine {
                actor.runtime.set_stick(self.touch_input.stick.filter(|_|input));
            }
            actor.update(
                now,
                if mine { &held } else { &empty },
                Some(self.world.collision_map()),
            )?;
            // 4ED149 只在决斗阶段零使用 Rest。公共站立判定保留走、跑、跳及职业动作。
            actor.runtime.refresh_room_motion(true)?;
            actor.apply_notifications((mine && network).then_some(&mut *packets))?;
            f.view.advance_career(actor, now)?;
            if let Some(effect) = &mut f.normalize && effect.advance(actor, now, audio)? {
                f.normalize = None;
                let message = assets.strings.getStr(850)?.replace("%s", &f.view.character.name);
                ui.chatting.system_notice_color(23, message, Some(0xff9bc8e6_u32.to_le_bytes()));
            }
            actor.advance_particles(&assets.pvf)?;
            audio.actor(id.into(), actor);
            let r = &actor.runtime;
            let target = if mine {
                &mut self.player
            } else if let Some(p) = self.players.get_mut(&id) {
                &mut p.player
            } else {
                continue;
            };
            target.axes.copy_from_slice(&r.physics.axes[..2]);
            target.facing = GetDirection(&r.resources);
            if mine && network {
                f.active.motion_packet(f.room.to_le_bytes())?.collect(
                    &mut f.previous,
                    now,
                    packets,
                );
            }
        }
        self.last_tick_ms = elapsed;
        self.world.follow_world(self.player.position());
        Ok(())
    }

    /// 仅允许本房间其他席位更新自己的运动、站立、奔跑和跳跃，不在待机图接受战斗事件。
    pub(crate) fn receive_waiting(&mut self, sender: u16, msg: &PeerMessage) -> Result<bool> {
        use dnf_game::character::state::CharacterState;
        if sender == self.entry.actor_id
            || !matches!((msg.kind, msg.opcode), (1, MOTION) | (2, SET_STATE))
        {
            return Ok(false);
        }
        let Some(f) = self.waiting.get_mut(&sender) else {
            return Ok(false);
        };
        let actor = &mut f.active.player;
        let owner = actor
            .runtime
            .network_identity
            .context("missing waiting character")?;
        let Some(packet) = ObjectMessage::decode(msg, f.room.to_le_bytes(), owner, |_| f.motion)?
        else {
            return Ok(false);
        };
        if packet.identity() != owner {
            return Ok(false);
        }
        if let ObjectMessage::State(p) = &packet
            && !matches!(
                CharacterState::from_native(p.state.into()),
                CharacterState::Standing | CharacterState::Running | CharacterState::Jump
            )
        {
            return Ok(false);
        }
        actor.receive_object(packet, f.seat, self.world.collision_map(), &mut f.motion)
    }
}
