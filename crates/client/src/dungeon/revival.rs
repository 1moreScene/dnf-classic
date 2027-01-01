//! 地下城通知 32 确认各席死亡与复活，命令 44 的应答只确认付款者。
//! 时间与计数按一次挑战保存，不随 RoomCombat 换房重建。
use super::{
    ActiveCharacter, Assets, DungeonScene, Room,
    revival_hud::{RevivalHud, countdown_digit},
};
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::equipment_effects::{EquipmentEvent, EventContext},
    character::input::LogicalKey,
    global::motion::{IsMovablePosCollisionObject, SetCurrentPos, SimpleMoveToNearMovablePos},
    jobs::player::RevivalBlast,
};
use dnf_protocol::{
    Reader,
    dungeon::{MapInfo, USE_COIN},
};

#[derive(Default)]
pub(super) struct Revival {
    pub(super) blast: Option<RevivalBlast>,
    pub(super) wall: i32,
    deaths: [Option<i32>; 8],
    wipe: Option<i32>,
    digit: Option<i32>,
    pending: Option<u16>,
    paid: u32,
    limit_notice: bool,
    notices: Vec<String>,
    hell_pending: bool,
    pub(super) failed: bool,
}

impl Revival {
    /// 主动和随机深渊均由 29 的首房标志确定，封印本身可以在别的房间。
    pub(super) fn new(room: &Room, wall: i32, blast: Option<RevivalBlast>) -> Self {
        Self {
            blast,
            wall,
            hell_pending: matches!(&room.start.info, MapInfo::Create(info) if info.hell_enabled != 0),
            ..Self::default()
        }
    }

    /// 地下城和本地练习共用冲击波，决斗场的复活另走 434D24。
    pub(super) fn blast(&self) -> Result<&RevivalBlast> {
        self.blast.as_ref().context("missing dungeon revival blast")
    }

    /// 4176F7 成功读目标 ActorId，41778A 失败只读错误码，两种结果均结束等待。
    pub(super) fn reply(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let success = r.u8()?;
        ensure!(success <= 1, "invalid USE_COIN result");
        let target = if success == 1 {
            Some(r.u16()?)
        } else {
            r.u8()?;
            None
        };
        r.padding()?;
        if let Some(actor) = self.pending
            && target.is_none_or(|id| id == actor)
        {
            self.pending = None;
            if target.is_some() {
                self.paid = self.paid.saturating_add(1);
            }
        }
        Ok(())
    }

    /// 38 已经确认深渊的最后一波，换房后仍只检查普通和个人用币限制。
    pub(super) fn check_hell_clear(&mut self, battle: &dnf_game::dungeon::battle::Battle) {
        if self.hell_pending && battle.hell_cleared() {
            self.hell_pending = false;
        }
    }

    /// 场景计时以毫秒连续累加，跨越有符号上界时仍按同一时间差计时。
    fn elapsed(&self, start: i32) -> u64 {
        self.wall.wrapping_sub(start).max(0) as u64
    }
}

impl DungeonScene {
    /// 以正式通知和应答的计数供离屏回放区分倒地、死亡确认、付款和站起。
    pub(super) fn inspect_revival(&self) -> serde_json::Value {
        if self.entry.is_arena() {
            return serde_json::Value::Null;
        }
        let r = &self.revival;
        serde_json::json!({
            "sent": self.death_sent, "deaths": &r.deaths[..if self.war.is_some() { 8 } else { 4 }], "pending": r.pending,
            "wipe_ms": r.wipe.map(|at| r.elapsed(at)), "paid": r.paid,
            "revivals": self.revivals, "remaining": self.remaining_coins(),
            "failed": r.failed,
        })
    }

    /// 插图、换房和最后一击的战斗时钟可暂停，复活窗口独立使用会话时间。
    pub(crate) fn revival_time(&mut self, now: i32) {
        self.revival.wall = now;
    }

    /// 单人以第一席参与，组队保留离队后留下的空位。
    pub(crate) fn revival_seat(&self) -> u8 {
        self.local_seat.unwrap_or_default()
    }

    /// 42B993 → 571010 只统计实际在场的玩家，任意一席复活即撤销团灭计时。
    pub(super) fn refresh_revival(&mut self) {
        if self.entry.is_arena() {
            return;
        }
        let local = self.revival_seat();
        let r = &mut self.revival;
        for (i, time) in r.deaths.iter_mut().enumerate() {
            if i != usize::from(local) && !self.others.iter().any(|m| usize::from(m.seat) == i) {
                *time = None;
            }
        }
        if r.deaths[usize::from(local)].is_some()
            && self
                .others
                .iter()
                .all(|m| r.deaths[usize::from(m.seat)].is_some())
        {
            r.wipe.get_or_insert(r.wall);
        } else {
            r.wipe = None;
            r.digit = None;
        }
    }

    /// 54A3F6 先跟随队长，54A485 再按累计经验选取，平手取较早席位。42C70C 用同字段算经验差。
    pub(super) fn revival_camera_target(&self) -> Option<&ActiveCharacter> {
        if self.entry.is_arena() || !self.confirmed_death(self.revival_seat()) {
            return None;
        }
        let host = self.combat.battle.host_actor();
        self.others
            .iter()
            .filter(|m| !self.confirmed_death(m.seat))
            .max_by_key(|m| {
                (
                    m.active.actor_id == host,
                    m.details.experience,
                    std::cmp::Reverse(m.seat),
                )
            })
            .map(|m| &m.active)
    }

    /// 原 +6DC 由频道通知设置。对等包先送达的零 HP 不能开放扣款。
    pub(super) fn confirmed_death(&self, seat: u8) -> bool {
        self.revival
            .deaths
            .get(usize::from(seat))
            .is_some_and(Option::is_some)
    }

    /// 955146 只在地下城活动时接收队员键，模块十走两塔结算，86A638 标记保护失败。
    fn accepts_coin(&self) -> bool {
        !self.entry.is_arena()
            && self.entry.tower_floor().is_none()
            && self.war.as_ref().is_none_or(|w| w.live())
            && !self.revival.failed
            && !self.combat.cleared
            && self.ready()
            && self.revival.wipe.is_none_or(|start| {
                self.revival.elapsed(start) < self.entry.script().revival_timeout_ms()
            })
    }

    /// DGN 的个人次数归发起者，整队次数来自 32/1，神圣祝福的 32/2 不占次数。
    fn remaining_coins(&self) -> Option<u32> {
        self.entry.script().remaining_coins(
            self.revival.hell_pending,
            self.revivals,
            self.revival.paid,
        )
    }

    /// 团灭超时由频道主动返回区域。以服务器通知为准，无须本机也已经走满十秒。
    pub(crate) fn awaiting_death_return(&self) -> bool {
        self.war.is_none()
            && self.revival.wipe.is_some()
            && self.entry.tower_floor().is_none()
            && !self.combat.cleared
    }

    /// 本人普攻和购买面板共用阵亡资格。零余额与点券另由 94E787 的物品栏检查复核。
    pub(crate) fn can_request_self_revival(&self) -> bool {
        self.accepts_coin()
            && self.confirmed_death(self.revival_seat())
            && self.revival.pending.is_none()
            && self.remaining_coins() != Some(0)
    }

    /// 952A28 读设置项 4 即逻辑攻击键。44F826 从 F9 开始逐席登记，9551CC 排除本人席位。
    pub(crate) fn coin_key(&self, active: &ActiveCharacter, key: &str) -> Option<u8> {
        if self.entry.is_arena() || self.entry.tower_floor().is_some() {
            return None;
        }
        let index = i32::from(dnf_game::input::keyboard_setting(key)?);
        let local = self.revival_seat();
        if self.confirmed_death(local)
            && active
                .player
                .skill_environment
                .bindings
                .keys
                .get(&(LogicalKey::Attack as i32))
                .is_some_and(|k| k.kind == 0 && k.key == index)
        {
            return Some(local);
        }
        // 44F826、955190…955209 只登记 F9 至 F12。八人战场不可向后取到 PrintScreen (93)。
        if !(0x59..=0x5c).contains(&index) {
            return None;
        }
        self.others
            .iter()
            .find(|m| index == 0x59 + i32::from(m.seat) && self.confirmed_death(m.seat))
            .map(|m| m.seat)
    }

    /// 席号取本局名册，不能用积分排序的行号。普通副本仍由本队成员参加。
    pub(super) fn revival_ally(&self, seat: u8, actor: u16) -> bool {
        use dnf_game::dungeon::warroom::seat_group;
        let Some(war) = &self.war else { return true };
        let info = &war.room.info;
        let Some(group) = seat_group(info, self.revival_seat()) else {
            return false;
        };
        info.seat(actor) == Some(seat) && seat_group(info, seat) == Some(group)
    }

    /// 触屏显示和实际扣币共用阵亡、同队和药效判定。
    pub(super) fn revival_target(&self, seat: u8, target: &ActiveCharacter) -> bool {
        let runtime = &target.player.runtime;
        self.confirmed_death(seat)
            && self.accepts_coin()
            && self.revival.pending.is_none()
            && self.revival_ally(seat, target.actor_id)
            && runtime.hp.dead
            && target
                .effects
                .holy_blessing_remaining(runtime.resources.now_ms)
                .is_none()
    }

    /// 键盘、头像与动作键共用 489370 的余额和上限检查。仅零币本人返回购买请求。
    pub(crate) fn request_coin(&mut self, local: &ActiveCharacter, seat: u8, balance: u32) -> bool {
        let own = seat == self.revival_seat();
        let target = if own {
            local
        } else if let Some(member) = self.others.iter().find(|m| m.seat == seat) {
            &member.active
        } else {
            return false;
        };
        if !self.revival_target(seat, target) {
            return false;
        }
        let actor = target.actor_id;
        if self.remaining_coins() == Some(0) {
            self.revival.limit_notice = balance > 0;
            return false;
        }
        if balance == 0 {
            return own;
        }
        self.commands.push((USE_COIN, actor.to_le_bytes().to_vec()));
        self.revival.pending = Some(actor);
        false
    }

    /// A9FF10 只在死亡窗口可见时读取次数，正常帧无需查找 DGN 参数。
    pub(crate) fn revival_hud(&self, ui: &crate::game_ui::GameUi) -> Option<RevivalHud> {
        let r = &self.revival;
        if self.entry.is_arena()
            || self.combat.cleared
            || self.war.as_ref().is_some_and(|w| !w.live())
            || !self.ready()
            || !r.deaths.iter().any(Option::is_some)
        {
            return None;
        }
        let script = self.entry.script();
        let total = script
            .coin_limit(r.hell_pending)
            .or_else(|| script.character_coin_limit());
        let balance = ui.data.inventory.currency(1).unwrap_or_default();
        Some(RevivalHud {
            elapsed: r.deaths.map(|t| t.map(|start| r.elapsed(start))),
            wipe: r.wipe.filter(|_| !r.failed).map(|start| r.elapsed(start)),
            limit: if r.failed {
                Some((0, 0))
            } else {
                self.remaining_coins().zip(total)
            },
            balance,
            purchase: self
                .can_request_self_revival()
                .then(|| ui.countdown_cera())
                .flatten(),
        })
    }

    /// AA04E6 只在团灭数字变化时播放一次。到期等待频道统一送回城镇。
    pub(super) fn tick_revival(
        &mut self,
        assets: &Assets,
        audio: &mut crate::audio::SceneAudio,
        ui: &mut crate::game_ui::GameUi,
    ) -> Result<()> {
        for text in self.revival.notices.drain(..) {
            ui.chatting
                .system_notice_color(0x10, text, Some(0xff9bc8e6u32.to_le_bytes()));
        }
        if std::mem::take(&mut self.revival.limit_notice) {
            ui.chatting.system_notice_color(
                0x1e,
                assets.strings.getStr(0xbc7)?.to_owned(),
                Some(0xff9bc8e6u32.to_le_bytes()),
            );
        }
        if let Some(start) = self.revival.wipe
            && self.accepts_coin()
        {
            let digit = countdown_digit(self.revival.elapsed(start));
            if self.revival.digit.replace(digit) != Some(digit) {
                audio.play("COUNT_DOWN");
            }
        }
        Ok(())
    }

    /// 42B42E 按 ActorId 找实际席位。站起前由 42B6E0…42B7CE 在观察对象周围搜索可通行点。
    pub(super) fn change_life(
        &mut self,
        assets: &Assets,
        local: &mut ActiveCharacter,
        actor: u16,
        state: u8,
    ) -> Result<()> {
        ensure!(state <= 2, "invalid character life state");
        if self.entry.is_arena() {
            return Ok(());
        }
        let own = actor == local.actor_id;
        let seat = if own {
            self.revival_seat()
        } else if let Some(m) = self.others.iter().find(|m| m.active.actor_id == actor) {
            m.seat
        } else {
            return Ok(());
        };
        if self.confirmed_death(seat) == (state == 0) {
            return Ok(());
        }
        let focus = if self.confirmed_death(self.revival_seat()) {
            self.revival_camera_target()
        } else {
            Some(&*local)
        }
        .map(|member| member.player.runtime.position());
        let (target, name) = if own {
            self.death_sent = state == 0;
            self.status_hud.reset_life();
            (&mut *local, &self.view.character.name)
        } else {
            let member = self.others.iter_mut().find(|m| m.seat == seat).unwrap();
            member.motion = None;
            (&mut member.active, &member.name)
        };
        let runtime = &mut target.player.runtime;
        if state == 0 {
            target.effects.clear_holy_blessing();
            runtime.assign_hp(0, true);
            self.revival.deaths[usize::from(seat)] = Some(self.revival.wall);
        } else {
            let map = self.world.collision_map();
            let foot = runtime.collision_footprint();
            // 42B744 无在场观察对象时取被救者本身，43A280 将 Y 限制在普通与扩展图块总高度内。
            let origin = match focus {
                Some([x, y, _]) => [x, y],
                None => {
                    let [x, y, _] = runtime.position();
                    [x, y.min(map.rows() as i32 * 12)]
                }
            };
            let [x, y] = SimpleMoveToNearMovablePos(origin, 0x280, |x, y| {
                let foot = dnf_game::world::CollisionFootprint {
                    position: [x, y, 0],
                    ..foot
                };
                IsMovablePosCollisionObject(map, &foot, runtime.floating_height, &[])
            })
            .unwrap_or(origin);
            SetCurrentPos(&mut runtime.physics, [x, y, 0]);
            target.revive_in_dungeon(
                &assets.pvf,
                self.revival.blast()?,
                seat,
                if state == 2 { 3 } else { 1 },
            )?;
            target
                .projection
                .enter_dungeon(&mut target.player, &self.entry)?;
            self.revival.deaths[usize::from(seat)] = None;
            if state == 1 {
                self.revivals = self.revivals.saturating_add(1);
            }
        }
        let text = assets
            .strings
            .getStr(if state == 0 { 0x288 } else { 0x287 })?
            .replacen("%s", name, 1);
        self.revival.notices.push(text);
        self.refresh_revival();
        if own && state != 0 {
            // 42B850…42B885 → 46C030 → 463FC9。只由本机对前十九槽再检查一次事件 9。
            let now = local.player.runtime.resources.now_ms;
            self.event(
                local,
                &assets.pvf,
                EquipmentEvent::Timer,
                EventContext {
                    slot_count: Some(0x13),
                    ..Default::default()
                },
                now,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "revival_test.rs"]
mod tests;
