//! 按职业表划分技能编号。跨职业技能同号时由调用者显式选择对应的表。
//! 技能私有列号、动画帧和物件协议不在此处声明。
pub mod at_gunner;
pub mod common;
pub mod fighter;
pub mod gunner;
pub use dnf_pvf::job;
pub mod mage;
pub mod priest;
pub mod swordman;

// 数据表与独立协议库各有边界，协议区间不能随角色技能表的扩展而静默改变。
const _: () = assert!(dnf_protocol::PLAYABLE_JOB_COUNT as usize == job::JOBS.len());
const _: () = assert!(dnf_protocol::skill::GUILD_SKILL_FIRST as i32 == common::GUILD_STATUS_UP);
const _: () = assert!(dnf_protocol::peer::heal_wind::SKILL as i32 == priest::HEAL_WIND);
const _: () = assert!(dnf_protocol::peer::SkillTargetPacket::DETONATION as i32 == gunner::DETONATION);
const _: () = assert!(dnf_protocol::peer::WaveSpinEffect::SKILL as i32 == swordman::WAVE_SPIN_AREA);
const _: () = assert!(dnf_protocol::peer::WaveSpinEffect::SKILL as i32 == priest::HAMMER_OF_CONTRITION);
