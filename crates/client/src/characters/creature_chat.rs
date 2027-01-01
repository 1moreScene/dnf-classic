//! 4272F2 的宠物发言与 131 脚本台词共用发言气泡，玩家聊天仍然走独立通知 12。
use super::*;
use crate::{creature::Pet, town::TownScene};
use dnf_protocol::chat::{CREATURE_MESSAGE, CREATURE_SEND_MESSAGE, Chat};

/// A594C0 先按场景选择城镇对象或战斗对象，再由角色编号查找当前宠物。
pub(super) fn pet<'a>(
    town: &'a mut Option<TownScene>,
    dungeon: &'a mut Option<DungeonScene>,
    owner: u16,
) -> Option<&'a mut Pet> {
    if let Some(room) = dungeon {
        room.chat_pet(owner)
    } else {
        town.as_mut()?.creatures.get_mut(&owner)
    }
}

impl CharacterFlow {
    /// 888280、8881A0 只推进本机出战实例的呐喊。换装、离开对象和死亡时不再发送。
    pub(super) fn update_creature_message(&mut self, assets: &Assets, now: u64) -> Result<()> {
        let Some(owner) = self.game_ui.data.actor_id else {
            return Ok(());
        };
        let Some([item, uid]) = crate::creature::local(&self.game_ui.data) else {
            return Ok(());
        };
        if let Some(pet) = pet(&mut self.town, &mut self.dungeon, owner)
            && pet.item() == item
            && pet.owns_shout(uid)
            && let Some(body) = pet.advance_shout(assets, &mut self.game_ui.chatting, owner, now)?
            && let Some(network) = &self.network
        {
            network
                .requests
                .send(Request::Chat(CREATURE_SEND_MESSAGE, body))
                .context("network worker stopped")?;
        }
        Ok(())
    }

    /// 4274E9、A62B17。126 进入频道历史和宠物气泡，131 只显示宠物气泡。
    pub(super) fn receive_creature_message(
        &mut self,
        assets: &Assets,
        frame: &Frame,
        local: u16,
    ) -> Result<()> {
        let Ok(chat) = Chat::parse(&frame.body) else {
            return Ok(());
        };
        if chat.text.is_empty() {
            return Ok(());
        }
        let owner = chat.actor_id;
        let Some(pet) = pet(&mut self.town, &mut self.dungeon, owner) else {
            return Ok(());
        };
        pet.say(&chat.text);
        self.dirty = true;
        if frame.opcode != CREATURE_MESSAGE {
            return Ok(());
        }
        let actor = if owner == local {
            self.state
                .selected
                .and_then(|i| self.state.characters.get(i))
        } else {
            self.party.characters.get(&owner)
        };
        let Some(actor) = actor else { return Ok(()) };
        let name = if let Some(name) = assets.title_overrides.visible_pet_name(owner, pet.item())
            && name != assets.strings.getStr(0x26f)?
        {
            name.to_owned()
        } else if let Some(name) = pet.info.name.as_ref() {
            assets.script_text(name)?
        } else {
            return Ok(());
        };
        let speaker = format!("{}{} {}", actor.name, assets.strings.getStr(0x8d6)?, name);
        self.game_ui.chatting.creature_message(chat, speaker);
        Ok(())
    }
}
