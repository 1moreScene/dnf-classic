//! A5BD20 的本地使用失败消息。这里只消费实际失败事件，悬停和绘制不重复触发。
#[cfg(test)]
#[path = "use_feedback/use_feedback_test.rs"]
mod tests;
use super::GameUi;
use crate::assets::Assets;
use anyhow::{Context, Result};
use dnf_game::{
    character::{player_skill_environment::PlayerSkillOutput, skill_use::SkillUseFailure},
    jobs::player::PlayerCharacter,
};

impl GameUi {
    /// 47DCE0 每次累加后写回单精度，9E89B0 再按百分数截断。
    pub(crate) fn experience_percent(&self, assets: &mut Assets) -> Result<Option<i32>> {
        if self.item_effects.is_empty() {
            return Ok(None);
        }
        let catalog = assets.equipment()?;
        let rate = self
            .item_effects
            .keys()
            .filter_map(|id| {
                catalog
                    .1
                    .stackables
                    .get(id)?
                    .consumable
                    .as_ref()?
                    .experience
            })
            .fold(1f32, |v, e| v + e.rate);
        Ok((rate != 1.).then_some(((f64::from(rate) - 1.) * 100.) as i32))
    }

    /// 535250、48A100 按宠物消耗品的真实槽序查找可用饲料，复用角色物品冷却和锁定表。
    pub(crate) fn creature_feed_slot(&self, assets: &Assets, now: i32) -> Result<Option<u16>> {
        let Some(pet) = self.data.active_creature().filter(|p| p.alive() && !p.no_charge) else {
            return Ok(None);
        };
        let Some(bag) = self.data.inventory.spaces.get(&7) else { return Ok(None) };
        if pet.stomach > dnf_pvf::equipment::CreatureGrowth::load(&assets.pvf)?.feed_threshold {
            return Ok(None);
        }
        let catalog = assets.equipped_catalog()?;
        for (&slot, item) in bag.range(dnf_protocol::inventory::CREATURE_CONSUMABLE_SLOTS) {
            let Some(food) = catalog.1.stackables.get(&item.id).filter(|s| s.kind == "[feed]") else {
                continue;
            };
            if item.additional > 0 && self.data.item_lock(7, slot).is_none()
                && !self.stackable_cool_times.cooling(item.id, food.cool_time, now)
                && catalog.item_info(&assets.pvf, item.id)?.creature_feed()?
                    .is_some_and(|rule| pet.level >= rule.minimum_level)
            {
                return Ok(Some(slot));
            }
        }
        Ok(None)
    }

    /// 437093 到 47FCF0，既接收进城前的同步，也接收场景内的后续通知。
    pub(crate) fn restore_item_cool_times(
        &mut self,
        assets: &mut Assets,
        frame: &dnf_protocol::Frame,
        now: i32,
    ) -> Result<()> {
        use dnf_protocol::inventory::{COOLTIME_ITEM_INFO, cooltime_item_info};
        if (frame.kind, frame.opcode) == (0, dnf_protocol::inventory::EFFECT_ITEM_INFO) {
            let rows = cooltime_item_info(&frame.body)?;
            self.item_effects.clear();
            self.data.creature_feed = None;
            for (id, seconds) in rows {
                if seconds > 0 && let Some(uid) = self.data.active_creature_uid()
                    && assets.equipment()?.1.stackables.get(&id).is_some_and(|s| s.kind == "[feed]")
                    && let Some(rule) = assets.equipment()?.item_info(&assets.pvf, id)?.creature_feed()?
                {
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds as u64);
                    self.data.creature_feed = Some((uid, rule.charge_rate, until));
                    continue;
                }
                if seconds > 0
                    && assets
                        .equipment()?
                        .1
                        .stackables
                        .get(&id)
                        .and_then(|s| dnf_game::inventory::upgrade_potion(id, s)
                            .or_else(|| s.consumable.as_ref()?.persistent_duration()))
                        .is_some()
                {
                    self.item_effects
                        .insert(id, now.wrapping_add(seconds.wrapping_mul(1000)));
                }
            }
            return Ok(());
        }
        if (frame.kind, frame.opcode) != (0, COOLTIME_ITEM_INFO) {
            return Ok(());
        }
        let rows = cooltime_item_info(&frame.body)?;
        let catalog = assets.equipment()?;
        for (id, seconds) in rows {
            if let Some(item) = catalog.1.stackables.get(&id) {
                self.stackable_cool_times
                    .restore(id, item.cool_time, seconds, now);
            }
        }
        Ok(())
    }

    /// 装备缺料沿用技能的 0x357 模板、物品名查询及本地系统类别。
    pub(crate) fn missing_item_notice(&mut self, assets: &Assets, item: u32) -> Result<()> {
        let text = skill_message(assets, SkillUseFailure::MissingItem(item.try_into()?))?;
        self.chatting.system_notice(16, text);
        Ok(())
    }

    /// 4EEAE0..4EEE5E 先通过原词条表取模板，缺料分支还要查 483830 的实际物品名。
    pub(crate) fn skill_notices(&mut self, assets: &Assets, actor: &PlayerCharacter) -> Result<()> {
        for event in &actor.skill_environment.outputs {
            if let PlayerSkillOutput::Failed(reason) = event {
                let text = skill_message(assets, *reason)?;
                self.chatting.system_notice(16, text);
            } else if let PlayerSkillOutput::SummonNotice(key) = event {
                self.chatting.system_notice_color(
                     16, assets.strings.getStr(*key)?.to_owned(), Some(0xff9bc8e6_u32.to_le_bytes()));
            }
        }
        Ok(())
    }
}

/// 4EED82 只有编号零使用金币词条，找不到模板时返回原空串，不拼接编号或英文后备文本。
fn skill_message(assets: &Assets, reason: SkillUseFailure) -> Result<String> {
    let id = match reason {
        SkillUseFailure::LimitCount => 0xe0d,
        SkillUseFailure::CoolTime => 0x355,
        SkillUseFailure::Mp => 0x356,
        SkillUseFailure::MissingItem(_) => 0x357,
        SkillUseFailure::MissingChasers(count) => {
            return Ok(assets.strings.getStr(0xdf5)?.replacen("%d",&count.to_string(),1));
        }
        SkillUseFailure::InventoryTransaction => 0xe0c,
    };
    let template = assets.strings.getStr(id)?;
    let SkillUseFailure::MissingItem(item) = reason else {
        return Ok(template.to_owned());
    };
    let id = item as u32;
    let name = if id == 0 {
        assets.strings.getStr(0x364)?.to_owned()
    } else {
        let catalog = assets.equipped_catalog()?;
        if catalog.1.stackables.contains_key(&id) || catalog.0.contains_key(&id) {
            let fields = catalog.item_info(&assets.pvf, id)?;
            let name = fields
                .field("[name]")
                .and_then(|f| f.text.as_ref())
                .context("missing item name")?;
            assets.script_text(name)?
        } else {
            String::new()
        }
    };
    Ok(template.replacen("%s", &name, 1))
}
