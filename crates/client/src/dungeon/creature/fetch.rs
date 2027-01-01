//! 884F10 的地面目标由本机选择。取消、换房和模态选择复用房间现有的拾取门。
use super::*;
use crate::audio::SceneAudio;

impl DungeonScene {
    /// 88498B..8849CC 的坐标仅用于这次 46 请求，角色的实际位置、移动和输入不改变。
    pub(super) fn fetch_drop(
        &mut self,
        assets: &mut Assets,
        active: &ActiveCharacter,
        level: u8,
        audio: &mut SceneAudio,
        now: i32,
    ) -> Result<()> {
        let owner = active.actor_id;
        let waiting = self.choosing_loot();
        let pet = self
            .creatures
            .get_mut(&owner)
            .context("missing collecting creature")?;
        pet.level = level;
        // 46 的命令回复不含地面编号。以实际地面表撤销各自的记录，不拦截角色手动拾取。
        pet.fetch.sent.retain(|&uid| self.combat.creature_drop(uid).is_some());
        let r = &active.player.runtime;
        if !IsMyControlObject(r) || r.hp.dead || waiting || self.combat.moving {
            if pet.fetch.target.take().is_some() {
                pet.start(assets, 0, now)?;
            }
            return Ok(());
        }
        let state = if let Some(uid) = pet.fetch.target {
            let Some(target) = self.combat.creature_drop(uid) else {
                pet.fetch.target = None;
                pet.start(assets, 0, now)?;
                return Ok(());
            };
            if !pet.fetch.chase(&pet.info, &mut pet.follow, target, now)? {
                return Ok(());
            }
            pet.fetch.target = None;
            pet.fetch.last_scan = now;
            // 同帧玩家已经执行普通拾取时只保留玩家的请求。
            if self.combat.loot.selected == Some(uid)
                && GetState(&r.action) == dnf_game::character::state::CharacterState::PickUp
            {
                pet.start(assets, 0, now)?;
                return Ok(());
            }
            self.combat.begin_pickup(uid, target, &mut self.commands)?;
            pet.fetch.sent.insert(uid);
            5
        } else {
            if pet.casting() {
                return Ok(());
            }
            if pet
                .fetch
                .select(
                    now,
                    &pet.info,
                    level,
                    pet.follow.position(),
                    self.world.collision_map(),
                    self.combat.creature_drops(owner),
                )
                .is_none()
            {
                return Ok(());
            }
            4
        };
        if !self.others.is_empty() {
            self.outgoing.push(
                ObjectMessage::State(SetStatePacket {
                    network_id: CREATURE_NETWORK,
                    object_id: owner,
                    state,
                    arguments: Vec::new(),
                })
                .message()?,
            );
        }
        pet.start(assets, usize::from(state - 1), now)?;
        pet.advance(owner, audio, now)?;
        Ok(())
    }
}
