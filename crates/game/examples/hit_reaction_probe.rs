//! Python 受击比较入口；实际运行公共硬直计算和真实角色状态入口。
use anyhow::Result;
use dnf_game::{
    character::{
        action_entry::ActionEntryRequest,
        state::{CharacterState, DamagePhase},
    },
    combat::hit_reaction::{HitRecoveryRule, KnockbackContext},
    jobs::swordman::runtime::SwordmanCharacter,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Query {
    Knockback {
        context: KnockbackContext,
        rule: HitRecoveryRule,
    },
    PauseBoundary {
        archive: String,
        state: CharacterState,
        object_flags: u32,
    },
    Entry {
        archive: String,
        position: [f32; 3],
        old_state: CharacterState,
        old_phase: DamagePhase,
        old_kind: i32,
        seed: u32,
        #[serde(default)]
        tracking: bool,
        #[serde(default)]
        marked: bool,
        #[serde(default)]
        current_attack_skill: Option<i32>,
        #[serde(default)]
        temporary_skill_levels: Vec<dnf_game::character::character_entry::SkillLevelAdjustment>,
        request: ActionEntryRequest,
    },
}
/// 批量调用生产消费者，测试只提供明确的对象、时钟和原状态参数。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let queries: Vec<Query> = serde_json::from_str(&input)?;
    let mut output = Vec::new();
    let mut archives = std::collections::BTreeMap::new();
    for query in queries {
        output.push(match query {
            Query::Knockback {context,rule} => serde_json::to_value(context.motion(rule)?)?,
            Query::PauseBoundary {archive,state,object_flags} => {
                if !archives.contains_key(&archive) { archives.insert(archive.clone(),dnf_pvf::Archive::open(&archive,&Default::default())?); }
                let mut character=SwordmanCharacter::load_initial(&archives[&archive],[474.,234.,0.],0,0)?;
                let actor=&mut character.runtime;
                actor.queue.object_flags=object_flags;
                actor.pause_for_hit(90)?;
                let pause=actor.suspend_hit_pause_for_state()?;
                let entry_paused=actor.movement.pause_kind.native_code();
                actor.restore_hit_pause_after_state(pause,state)?;
                json!({"entry_paused":entry_paused,"paused":actor.hit_pause.is_some(),
                       "motion_paused":actor.resources.motions.getCurrentAnimation().unwrap().1.IsPause()})
            },
            Query::Entry {archive,position,old_state,old_phase,old_kind,seed,tracking,marked,current_attack_skill,temporary_skill_levels,request} => {
                if !archives.contains_key(&archive) { archives.insert(archive.clone(),dnf_pvf::Archive::open(&archive,&Default::default())?); }
                let mut character=SwordmanCharacter::load_initial(&archives[&archive],position,0,0)?;
                let actor=&mut character.runtime;
                actor.action.state=old_state;actor.action.damage_phase=old_phase;actor.damage.kind=dnf_game::character::damage::FallKind::from_native(old_kind);
                actor.action.damage_state_tracking=tracking;actor.action.damage_state_marked=marked;
                actor.action.current_attack_skill=current_attack_skill.unwrap_or(-1);
                actor.action.down_damage_total=123;actor.action.damage_state_started_ms=456;
                actor.character.temporary_skill_levels=temporary_skill_levels;
                actor.resources.outputs.clear();
                actor.damage.random.borrow_mut().seed=seed;actor.damage.clock=||0;
                actor.enter_common_action(request)?;
                json!({"state":actor.action.state.native_code(),"phase":actor.action.damage_phase.native_code(),"kind":actor.damage.kind.native_code(),
                    "speed":actor.damage.horizontal_speed,"saved_lift":actor.damage.saved_lift,"saved_push":actor.damage.saved_push,"facing":actor.resources.facing,
                    "duration_ms":actor.damage.knockback_duration_ms,"velocity":actor.physics.axes.map(|a|a.velocity),"acceleration":actor.physics.axes.map(|a|a.acceleration),
                    "remaining":actor.physics.axes.map(|a|a.acceleration_remaining_ms),"seed":actor.damage.random.borrow().seed,
                    "current_attack_skill":actor.action.current_attack_skill,"marked":actor.action.damage_state_marked,
                    "tracking_elapsed_ms":actor.action.down_damage_total,"tracking_started_ms":actor.action.damage_state_started_ms,
                    "temporary_skill_count":actor.character.temporary_skill_levels.len(),
                    "stopped_sound_groups":actor.resources.outputs.iter().filter_map(|output|match output {
                        dnf_game::character::runtime_resources::ActionOutput::StopSoundGroup(group)=>Some(*group),_=>None
                    }).collect::<Vec<_>>()})
            }
        });
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
