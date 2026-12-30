//! 公共角色输入、移动与状态请求机制；不把当前创建界面开放的职业视为公共实现边界。
pub mod action_effects;
pub(crate) mod super_armor;

/// 57A640 在同一附加列表尾部插入。分表存储时仅比较同一受体的挂接次序，同帧重挂也排到末尾。
pub(crate) fn appendage_order() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
/// 4C5C50 只关心同一受体的登记顺序。合并有序挂接表，保持每份附加的多行相邻，不在帧循环分配。
pub(crate) fn merge_status_changes<'a>(
    left: impl Iterator<Item = (u64, &'a [dnf_pvf::equipment::ChangeStatus])>,
    right: impl Iterator<Item = (u64, &'a [dnf_pvf::equipment::ChangeStatus])>,
) -> impl Iterator<Item = (u64, &'a [dnf_pvf::equipment::ChangeStatus])> {
    let mut left = left.peekable();
    let mut right = right.peekable();
    std::iter::from_fn(move || match (left.peek(), right.peek()) {
        (Some(a), Some(b)) if a.0 < b.0 => left.next(),
        (_, Some(_)) => right.next(),
        _ => left.next(),
    })
}
pub mod action_entry;
pub mod actions;
pub mod active_status;
pub mod attribute_record;
pub mod attributes;
pub mod avatar;
pub mod avatar_effect;
pub mod casting;
pub mod change_weapon_color;
pub mod temporary_equipment;
pub(crate) mod repeat_input;
mod target_cursor;
pub(crate) mod charge;
pub mod character_entry;
pub mod damage;
pub mod death;
pub mod fire_bomb;
pub mod flame_aura;
pub mod native_aura;
pub mod equipment;
pub mod equipment_attack;
pub mod equipment_effects;
pub mod equipment_sets;
pub(crate) mod mastery;
pub mod experience;
pub mod grab;
pub mod ground_motion;
pub mod hit;
pub mod hp;
pub mod input;
pub mod item_cool_time;
pub mod recovery;
mod fortune;
pub mod lifecycle;
pub mod motion_player;
pub mod movement;
pub mod movement_control;
pub mod player_skill_environment;
pub(crate) mod pull;
pub(crate) mod landing;
pub mod regeneration;
pub mod runtime;
pub mod runtime_regeneration;
pub mod runtime_resources;
pub mod skill_availability;
pub mod skill_control;
pub mod skill_use;
pub mod state;
pub mod weapon;
mod state_requests;
pub use state_requests::{StateRequest, StateRequestQueue};
