//! 练习对手使用 APC 的唯一活动实例。频道名册仍只包含创建者。
use super::*;
use dnf_game::dungeon::battle::{Apc, Battle as Actors};
use dnf_protocol::nudp::IncomingDelay;
use dnf_game::combat::character_hit::QueuedHit;

pub(in crate::dungeon) struct Practice {
    pub(in crate::dungeon) ai: bool,
    pub(in crate::dungeon) delay_ms: u32,
    pub(in crate::dungeon) incoming: IncomingDelay<QueuedHit>,
    paused_at: Option<u64>,
    paused_ms: u64,
}

impl DungeonScene {
    /// B1D5EE 先按选定的 AIC 建立一号席，再按两组 [pvp practice start area] 各自播种。
    pub(crate) fn install_practice(
        &mut self,
        assets: &mut Assets,
        maps: &MapCatalog,
        active: &mut ActiveCharacter,
        index: u32,
        ai: bool,
        now: i32,
    ) -> Result<()> {
        let p = self.pvp.as_mut().context("missing PVP practice room")?;
        ensure!(
            p.info.practice() && self.others.is_empty(),
            "invalid practice roster"
        );
        let room = self.entry.room().context("missing PVP map")?;
        let areas = self
            .world
            .map
            .practice_areas()
            .context("missing PVP practice start area")?;
        let point = room.practice_spawn(
            Actors::practice_spawn_seed(active.actor_id, false),
            active.player.runtime.footprint,
            areas[..4].try_into()?,
            0,
        )?;
        party::place(room, active, now, point)?;
        active.player.runtime.resources.facing =
            if point[0] < room.collision.columns() as i32 * crate::town::TILE_WIDTH / 2 {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
        self.world.follow_world(point);
        self.combat.battle.install_practice_apc(
            &assets.pvf,
            maps,
            &active.catalog,
            &active.equipment_rules,
            room,
            index,
            areas[4..].try_into()?,
            false,
            now,
        )?;
        self.combat.prepare_apc_views(assets)?;
        // B1D44E、B1D497、B1D501 经过换场遮罩进入阶段 8，练习没有比赛期限。
        p.start = now.wrapping_add(ENTER_MS);
        p.practice = Some(Practice {
            ai,
            delay_ms: 0,
            incoming: Default::default(),
            paused_at: None,
            paused_ms: 0,
        });
        p.install_participation(active, now)?;
        Ok(())
    }

    /// B1B7D0 直接复位本图对象，只有 B1D3F0 换场才重新播放遮罩。
    pub(crate) fn resume_practice(&mut self, active: &mut ActiveCharacter, now: i32) -> Result<()> {
        let p = self.pvp.as_mut().context("missing PVP room")?;
        ensure!(p.practice.is_some(), "not a practice round");
        p.start = now;
        p.opening.age = 0;
        p.install_participation(active, now)
    }

    /// 只读当前练习对象对应的同一行绘制资料。召唤人偶和普通副本 APC 不占决斗席。
    pub(crate) fn practice_fighter(&self) -> Option<(&Apc, &ActorView)> {
        self.pvp.as_ref()?.practice.as_ref()?;
        self.combat
            .battle
            .apcs
            .iter()
            .zip(&self.combat.apc_views)
            .find(|(actor, _)| actor.is_practice_opponent())
    }

    /// 展开期间冻结战斗及尚未交付的接触，折回时只扣除这一段时间。
    pub(crate) fn practice_pause(&mut self, wall: u64, paused: bool) {
        let Some(s) = self.pvp.as_mut().and_then(|p| p.practice.as_mut()) else {
            return;
        };
        if paused {
            s.paused_at.get_or_insert(wall);
        } else if let Some(at) = s.paused_at.take() {
            s.paused_ms += wall.saturating_sub(at);
        }
    }

    /// 角色的绝对时刻和本图经过时间各自减去同一段训练菜单停留时间。
    pub(crate) fn practice_clock(&self, time: u64) -> u64 {
        let paused = self
            .pvp
            .as_ref()
            .and_then(|p| p.practice.as_ref())
            .map_or(0, |s| s.paused_ms);
        time.saturating_sub(paused)
    }

    /// 设置只属于本机练习的双方，不改变服务器房间、频道延迟或别的 APC。
    pub(crate) fn practice_settings(
        &mut self,
        active: &mut ActiveCharacter,
        enabled: [bool; 5],
        delay: u32,
    ) -> Result<()> {
        let practice = self
            .pvp
            .as_mut()
            .and_then(|p| p.practice.as_mut())
            .context("not practicing")?;
        let apc = self
            .combat
            .battle
            .practice_apc_mut()
            .context("missing practice opponent")?;
        active.player.runtime.set_pvp_protection(enabled)?;
        apc.player.runtime.set_pvp_protection(enabled)?;
        practice.delay_ms = delay;
        Ok(())
    }

    /// 重开读取实际地图编号，随机战场的复位不重新抽签。
    pub(crate) fn practice_round(&self) -> Option<(PvpRoomInfo, u16, u32, bool)> {
        let p = self.pvp.as_ref()?;
        let s = p.practice.as_ref()?;
        let apc = self.combat.battle.practice_apc()?;
        Some((
            p.info.clone(),
            dnf_game::global::object::GetMapIndex(self.entry.room()?),
            apc.info.monster_index.into(),
            s.ai,
        ))
    }

    /// 本地练习在死亡动作上报点重新开始，不上报胜负，也不扣复活币。
    pub(crate) fn practice_defeated(&self, active: &ActiveCharacter) -> bool {
        self.pvp.as_ref().is_some_and(|p| p.practice.is_some())
            && (active.player.runtime.death_report_due()
                || self
                    .combat
                    .battle
                    .practice_apc()
                    .is_some_and(|a| a.acknowledged || a.player.runtime.death_report_due()))
    }

    /// 离屏回放核对实际受体开关、站位与队列，不在游戏画面增加调试文字。
    pub(super) fn inspect_practice(&self, active: &ActiveCharacter) -> Option<serde_json::Value> {
        let s = self.pvp.as_ref()?.practice.as_ref()?;
        let (a, view) = self.practice_fighter()?;
        let r = &a.player.runtime;
        Some(serde_json::json!({
            "id":a.info.monster_index, "name":view.character.name, "ai":s.ai,
            "paused":s.paused_at.is_some(), "time":active.player.runtime.resources.now_ms,
            "delay_ms":s.delay_ms, "pending":s.incoming.len(),
            "protection":active.player.runtime.pvp_protection(), "opponent_protection":r.pvp_protection(),
            "position":active.player.runtime.position(), "opponent_position":r.position(),
            "opponent_hp":r.hp.value, "opponent_max_hp":r.attributes.integer("[hp max]").ok(),
            "opponent_state":r.action.state.native_code()
        }))
    }
}
