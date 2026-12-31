// 仅由隔离构建登记。使用实录的怪物输入，真实攻击、归属检查、扣血和死亡仍由战斗推进。
use super::*;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
struct Sample {
    seat: usize,
    position: [i32; 3],
    right: bool,
    state: String,
    frame: i32,
}

type Recording = BTreeMap<i32, BTreeMap<u16, Sample>>;
static TRACK: OnceLock<Recording> = OnceLock::new();

/// 采集器等两席都返回后才推进下一个时刻。首张 Ready 之前保持在零。
fn tick() -> Result<i32> {
    Ok(std::fs::read_to_string(std::env::var("DNF_H_TICK")?)?.parse()?)
}

/// 只给控制权分配器和怪物移动提供外部输入。保留不注入轨迹的原 AI 对照。
pub(super) fn prepare(world: &mut Battle, player: &mut PlayerCharacter, now: i32) -> Result<bool> {
    let ms = tick()?;
    player.runtime.damage.clock = || 0;
    if ms == 40 {
        player.runtime.damage.random.borrow_mut().seed = crate::random::INITIAL_GLOBAL_RANDOM_SEED;
    }
    let Some(path) = std::env::var_os("DNF_H_TRACK") else {
        return Ok(false);
    };
    if TRACK.get().is_none() {
        let input = serde_json::from_slice(&std::fs::read(path)?)?;
        assert!(TRACK.set(input).is_ok());
    }
    let frame = &TRACK.get().unwrap()[&ms];
    for m in &mut world.monsters {
        if m.hp <= 0 || !m.active() {
            continue;
        }
        let sample = &frame[&m.info.monster_unique_id];
        let master = world.roster.members[sample.seat].context("missing H controller")?;
        m.set_master(Some(master), now);
        m.position = sample.position.map(|v| v as f32);
        m.right = sample.right;
    }
    Ok(true)
}

/// 在原本体判交之前恢复存活目标的位置与 ANI。受击后不回写 HP、死亡状态或攻击记录。
pub(super) fn place(m: &mut Monster, now: i32) -> Result<()> {
    let Some(track) = TRACK.get() else {
        return Ok(());
    };
    if !driven(m) {
        return Ok(());
    }
    let sample = &track[&tick()?][&m.info.monster_unique_id];
    m.position = sample.position.map(|v| v as f32);
    m.right = sample.right;
    m.state = match sample.state.as_str() {
        "Waiting" => State::Waiting,
        "Moving" => State::Moving,
        _ => anyhow::bail!("unrecorded H state"),
    };
    m.animation = CNRDAnimation::from_action(m.data.motion(m.state).clip.clone(), now)?;
    m.animation.seek_to_frame(sample.frame, now)?;
    m.animation.advance(now)?;
    assert_eq!(
        GetAnimationFrameIndex(&m.animation).unwrap() as i32,
        sample.frame
    );
    Ok(())
}

/// 当帧碰撞后只跳过实录已经给定的站立和走动决策，伤害、死亡和倒地继续走原入口。
pub(super) fn driven(m: &Monster) -> bool {
    TRACK.get().is_some()
        && m.active()
        && m.hp > 0
        && matches!(m.state, State::Waiting | State::Moving)
}
