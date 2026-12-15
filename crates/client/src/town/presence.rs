//! 身份、区域视野和移动分别由 USERINFO0、23/24 和 22 驱动。其他玩家不持有本机输入或 HUD。
use super::{Assets, CNRDVirtualCharacter, TownMotionState, TownScene};
use crate::appearance::AppearanceMotion;
use anyhow::{Result, ensure};
use dnf_protocol::{
    Character, Frame, USERINFO,
    player::CurrentCharacterInfo,
    town::{self, AreaState},
};
use serde::Serialize;

#[derive(Serialize)]
pub struct TownPlayer {
    pub character: Character,
    pub player: CNRDVirtualCharacter,
    pub motion: TownMotionState,
    #[serde(skip)]
    pub(crate) balloon: crate::game_ui::MessageBalloon,
    #[serde(skip)]
    pub(super) appearances: [AppearanceMotion; 2],
    #[serde(skip)]
    pub(super) effects: super::effects::AttachedAnimations,
    #[serde(skip)]
    activity: u8,
}

/// 本人和其他职业共用 CHR 的休息、移动声明，实例按 ActorId 分开。
pub(super) fn load_motions(
    assets: &mut Assets,
    character: &Character,
) -> Result<[AppearanceMotion; 2]> {
    Ok([
        AppearanceMotion::load(assets, character, "[rest motion]")?,
        AppearanceMotion::load(assets, character, "[move motion]")?,
    ])
}

/// 新建角色没有穿戴记录，沿用选角职业外观。已有穿戴行按槽覆盖，不改变背包。
pub(crate) fn town_appearance(character: &mut Character) -> Result<()> {
    // 4B9F20 经 460E90 筛选 0..10 和 19；4B1490 跳过 19，-1 表示该槽使用默认外观。
    character
        .appearance
        .retain(|row| row.slot <= 10 && row.item != u32::MAX);
    // 只有空名册使用参考服默认行。部分穿戴的补齐交给按 EQU 类型组合的公共外观入口。
    if character.appearance.is_empty() {
        character.appearance = dnf_protocol::default_appearance(character.job)?;
    }
    character.appearance.sort_by_key(|row| row.slot);
    Ok(())
}

impl TownScene {
    /// 身份只登记外观，已有角色成长时保持物理位置和动作时间轴。
    fn receive_identities(
        &mut self,
        assets: &mut Assets,
        body: &[u8],
        now_ms: u64,
    ) -> Result<bool> {
        let mut changed = false;
        for (id, mut character) in CurrentCharacterInfo::characters(body)? {
            if id == self.entry.actor_id {
                // 37 已经改变 HUD 数值。这里只比较两次身份，选角校正和重复身份不会重播。
                changed |=
                    self.effects
                        .level_up(assets, self.local_level, character.level, now_ms)?;
                self.local_level = character.level;
                continue;
            }
            if self.private {
                continue;
            }
            town_appearance(&mut character)?;
            if let Some(existing) = self.players.get_mut(&id) {
                if matches!(existing.activity, 0 | 7) {
                    changed |= existing.effects.level_up(
                        assets,
                        existing.character.level,
                        character.level,
                        now_ms,
                    )?;
                }
                if existing.character.job != character.job
                    || existing.character.appearance != character.appearance
                {
                    existing.appearances = load_motions(assets, &character)?;
                }
                changed |= existing.character != character;
                existing.character = character;
            } else {
                self.identities.insert(id, character);
            }
        }
        Ok(changed)
    }

    /// 56E250 查询不到身份则不生成对象。两条入场路径都先用当前地图修正脚底。
    fn install_user(
        &mut self,
        assets: &mut Assets,
        row: AreaState,
        snapshot: bool,
    ) -> Result<bool> {
        let id = row.actor_id;
        if id == self.entry.actor_id {
            // 组队取消选图时 23 重新给出门口坐标，随后的 24 必须对照这次确认。
            // 进图前的区域 255 只表示离场，不能覆盖选图仍需读取的城镇入口。
            if (row.town, row.area) == (self.entry.town, self.entry.area) {
                self.entry = row;
            }
            return Ok(false);
        }
        if (row.town, row.area) != (self.entry.town, self.entry.area) {
            return Ok(self.remove_user(id));
        }
        let position = self
            .collision_map
            .town_entry_position(row.position.map(i32::from));
        let mut player = if snapshot {
            CNRDVirtualCharacter::from_area_user(position, row.direction)?
        } else {
            CNRDVirtualCharacter::from_user_area(position, row.direction)?
        };
        let motion = player.motion_state();
        if let Some(existing) = self.players.get_mut(&id) {
            existing.player = player;
            existing.motion = motion;
        } else if let Some(character) = self.identities.remove(&id) {
            let appearances = load_motions(assets, &character)?;
            self.players.insert(
                id,
                TownPlayer {
                    character,
                    player,
                    motion,
                    appearances,
                    balloon: Default::default(),
                    effects: Default::default(),
                    activity: 0,
                },
            );
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// 离开区域或连接结束时同时清掉未入场身份，迟到的移动不能重新创建对象。
    fn remove_user(&mut self, id: u16) -> bool {
        self.identities.remove(&id);
        self.players.remove(&id).is_some()
    }

    /// 同步入场期间缓存的帧与空闲期间的异步帧按原顺序进入同一个消费者。
    pub fn receive(&mut self, assets: &mut Assets, frame: &Frame, now_ms: u64) -> Result<bool> {
        if frame.kind != 0 {
            return Ok(false);
        }
        match frame.opcode {
            USERINFO if frame.body.first() == Some(&0) => {
                self.receive_identities(assets, &frame.body, now_ms)
            }
            _ if self.private && frame.opcode != town::AREA_USERS => Ok(false),
            town::AREA_USERS => {
                let rows = town::area_users(&frame.body, &self.entry)?;
                ensure!(
                    !self.private || rows.is_empty(),
                    "private gate contains other players"
                );
                let mut old = std::mem::take(&mut self.players);
                let mut changed = !old.is_empty();
                for row in rows {
                    if let Some(user) = old.remove(&row.actor_id) {
                        self.players.insert(row.actor_id, user);
                    }
                    changed |= self.install_user(assets, row, true)?;
                }
                self.identities.clear();
                Ok(changed)
            }
            town::USER_AREA => self.install_user(assets, AreaState::parse(&frame.body)?, false),
            town::USER_MOVE => {
                let movement = town::MoveNotification::parse(&frame.body)?;
                if let Some(user) = self.players.get_mut(&movement.actor_id) {
                    let update = movement.update;
                    user.player.receive_position(
                        update.position.map(i32::from),
                        update.direction,
                        update.speed,
                    )?;
                }
                // 位置和动作在远端对象推进时一起比较，收包不触发整张地图重建。
                Ok(false)
            }
            town::CITRIS_NOTIFICATION_6 => {
                Ok(self.remove_user(u16::from_le_bytes(frame.body.as_slice().try_into()?)))
            }
            town::USER_STATE => {
                let mut changed = false;
                for (id, activity) in town::user_states(&frame.body)? {
                    // 42572B..425767 在城镇模式仅保留普通及三种仍可见的活动状态。
                    if !matches!(activity, 0 | 5 | 6 | 7) {
                        changed |= self.remove_user(id);
                    } else if let Some(user) = self.players.get_mut(&id) {
                        user.activity = activity;
                    }
                }
                Ok(changed)
            }
            _ => Ok(false),
        }
    }

    /// 他人使用同一张通行图和独立移动记录，不能驱动本机镜头、传送门或位置上报。
    pub fn advance_players(&mut self, scene: &mut crate::scene::Scene) -> Result<bool> {
        let now_ms = scene.elapsed_ms;
        let elapsed = i32::try_from(
            now_ms
                .checked_sub(self.last_tick_ms)
                .ok_or_else(|| anyhow::anyhow!("town clock moved backwards"))?,
        )?;
        let mut changed = self.effects.advance(scene)?;
        for user in self.players.values_mut() {
            changed |= user.effects.advance(scene)?;
            let before = (user.player.position(), user.motion);
            user.motion = user
                .player
                .advance_remote(elapsed, &self.world.collision_map)?;
            changed |= before != (user.player.position(), user.motion);
        }
        Ok(changed)
    }
}
