//! 原生对象读取直接创建者的怪物类型与内部角色；登记域由原 MSVC RTTI 生成。
use super::*;
mod factory;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    CNSteelMaster,
    CNClayMaster,
    CNMasterDogri,
}

#[derive(Clone, Copy)]
pub(super) struct Creator {
    pub identity: Identity,
    pub index: u32,
    pub role: u8,
}

/// 6BE570 的动态转换域；不根据怪物编号的数值范围推断继承关系。
pub(crate) fn sunken_rock(index: u32) -> Option<Class> {
    factory::sunken_rock(index)
}

/// 原工厂 RTTI 的 CNAIMonster 转换域，不由是否声明 AI 文件推断对象的继承类型。
pub(crate) fn ai_monster(index: u32) -> bool {
    factory::ai_monster(index)
}

/// 只有最终 +274 仍为 7ACCE0 的对象执行其事件前通知，派生覆盖不按脚本名兼容。
pub(crate) fn ai_hit_event(index: u32) -> bool {
    factory::ai_hit_event(index)
}

/// 7D79B0 是骷髅系最终受击入口，受控、观察与 STUCK 共用同一原虚表。
pub(crate) fn skeleton_hit(index: u32) -> bool {
    factory::skeleton_hit(index)
}

/// 82C2D0 的来源装备由原 CNAdor2 工厂域限定，不以资源路径猜测怪物类型。
pub(crate) fn ador2(index: u32) -> bool {
    factory::ador2(index)
}

/// 由登记的继承表和最终受击入口区分冰波与反击。
pub(crate) use factory::{
    ai_mode_callback, goblin_suicide, spider_jump,
    tau_friendship, tau_guard_friendship, tau_meta_friendship, zealot_friendship, zealot_father, zealot_pope,
    skeleton_jump, base_facing, alert_before_hit, golem_alert, dogri_alert,
    dark_elf_guard, spirit_mode, higher_spirit_mode, skeleton_mode, stone_skeleton, szak_skeleton,
    hide_monster_name, lotus_name, spectress, rolling_spider, araclotho, pope_thunder, light_thunder, ghoul, ghoul_rise, morgan,
    lightning_kinol, vinoshu, tau_beast, hakudo, keraha, dingo, expeller, guard_block, sacrifice_of_drake, starfish, devourer,
    abom, alex, atlas, attached_contact, evil_eye, gero, island_gab, sharedo, goblin_goblin, goliath, hela, hollow_eye, krazy_ivan, naias,
    naias_counter, naias_shisuke, soul_eter, spirit, titan, zombie,
};

impl ObjectWorld {
    /// 4AA360 保存直接来源；怪物注销后不把仍在飞行的物件改认成控制玩家。
    pub(crate) fn install_native_monster(
        &mut self,
        identity: Identity,
        index: u32,
        role: u8,
        present: bool,
    ) {
        self.native_monster = present.then_some(Creator {
            identity,
            index,
            role,
        });
    }
}

impl PassiveObject {
    /// +198 只查询直接父对象；二级 OBJ 或同号的玩家不具有怪物 RTTI。
    pub(super) fn native_monster_creator(&self) -> Option<Creator> {
        self.native_monster
            .filter(|c| self.master == Some(Key::Monster(c.identity)))
    }
}
