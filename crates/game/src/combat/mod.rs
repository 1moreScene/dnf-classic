//! 公共命中与伤害消费者；职业只提供攻击资料，不另写结算公式。
pub mod attack_power;
pub(crate) mod body_contact;
pub mod character_damage;
pub mod character_hit;
pub(crate) mod target_kind;
pub use target_kind::{
    is_boss, is_champion, is_common_champion, is_mob_champion, is_super_champion, named_monster,
};
pub mod critical;
pub mod damage;
pub mod damage_number;
pub mod damage_motion;
pub mod direct;
pub mod defense;
pub mod defense_response;
pub mod hit_attempt;
pub mod hit_direction;
pub mod hit_dispatch;
pub mod hit_effect;
pub mod hit_history;
pub mod hit_reaction;
pub mod hit_receive;
pub mod targeting;
pub mod independent;
pub mod mp;
pub mod offense;
pub mod peer;
pub mod relation;
pub mod rules;
pub mod stuck_defense;
