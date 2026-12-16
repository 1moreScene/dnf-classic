//! 对照独立状态计时、叠加和原 4BFFB0 的分派。
use super::*;

/// 构造计时输入，不装载游戏角色或通信会话。
fn instance(started: i32, power: i32) -> StatusInstance {
    StatusInstance {
        level: 1,
        duration: 2000,
        started,
        source: Default::default(),
        parameters: vec![power, power],
        elapsed: 0,
        hits: 0,
        accounted: 0,
        next_bleed: 500,
        next_burn: 0,
        shake: 0,
        shake_requested: 0,
    }
}

/// 已有记录保留原来的有效时间，暂停中追加的记录由恢复点起算。
#[test]
fn independent_timers() {
    let mut slot = CNRDActiveStatus::default();
    assert!(slot.start(ActiveStatus::Poison, instance(0, 1)));
    slot.pause(true, 70);
    assert!(slot.start(ActiveStatus::Poison, instance(110, 2)));
    slot.pause(false, 120);
    assert_eq!(slot.instances[0].started, 50);
    assert_eq!(slot.instances[1].started, 120);
    assert_eq!(slot.level(None), 1);
    assert_eq!(slot.index_of(Some([1, 1])), 2);
    assert!(!slot.set_duration(2, 100, 120));
}

/// 529E01 只刷新强度更大的减速记录，冰冻不覆盖。
#[test]
fn replacement() {
    let mut slot = CNRDActiveStatus::default();
    assert!(slot.start(ActiveStatus::Slow, instance(0, 2)));
    assert!(!slot.start(ActiveStatus::Slow, instance(15, 1)));
    assert!(slot.start(ActiveStatus::Slow, instance(30, 3)));
    assert_eq!(slot.instances.len(), 1);
    assert_eq!(slot.instances[0].started, 30);
    assert_eq!(slot.instances[0].parameters, [3, 3]);
    let mut ice = CNRDActiveStatus::default();
    assert!(ice.start(ActiveStatus::Freeze, instance(10, 1)));
    assert!(!ice.start(ActiveStatus::Freeze, instance(20, 2)));
}

/// 4C0144 的灼伤只缩放两项伤害，混乱保留开关，概率与时长均在攻击副本上处理。
#[test]
fn human_rate() {
    let burn = AttackActiveStatus {
        status: ActiveStatus::Burn as i32,
        probability: 80.,
        level: 5,
        duration: 3000,
        parameters: vec![11, 13, 1, 3000],
    };
    let adjusted = ActiveStatus::Burn.human_attack(&burn, 0.5);
    assert_eq!(adjusted.parameters, [5, 6, 1, 3000]);
    assert_eq!((adjusted.probability, adjusted.duration), (40., 1500));
    assert_eq!(burn.parameters, [11, 13, 1, 3000]);
    let confuse = AttackActiveStatus {
        status: ActiveStatus::Confuse as i32,
        parameters: vec![1],
        ..burn
    };
    assert_eq!(
        ActiveStatus::Confuse.human_attack(&confuse, 0.5).parameters,
        [1]
    );
}

/// Python 传入原 4C0150 和 4BC280 的实际返回值，使用角色与装备的正式入口逐行比较。
#[test]
fn original_hit_matrix() -> Result<()> {
    use crate::{
        attack::AttackInfo,
        character::{grab::Grab, state::DamagePhase},
        jobs::player::PlayerCharacter,
    };
    let Ok(path) = std::env::var("DNF_STATUS_HIT_MATRIX") else {
        return Ok(());
    };
    type HitCase = (u8, i32, i32, i32, i32, Vec<i32>, bool);
    let cases: Vec<HitCase> = serde_json::from_slice(&std::fs::read(path)?)?;
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut player = PlayerCharacter::load_job(&pvf, 1, [0.; 3], 0, 0, 1, 0)?;
    let r = &mut player.runtime;
    r.network_identity = Some([0, 2]);
    let source = ActiveStatusSource::character(r)?;
    for (mask, id, state, phase, reaction, removed, grab) in cases {
        r.clear_active_statuses(false)?;
        r.queue.clear();
        r.resources.statuses.outgoing.clear();
        r.action.state = CharacterState::from_native(state);
        r.action.damage_phase = DamagePhase::from_native(phase);
        let kind = ActiveStatus::from_id(id)?;
        let slot = kind.parameters(&r.resources.statuses.table, 5, r.queue.object_flags);
        assert!(r.set_active_status(kind, 5, 3000, &slot.parameters, source)?);
        assert_eq!(Grab::eligible(r), grab, "{kind:?} mask={mask}");
        let attack = AttackInfo {
            elemental_properties: (0..4).filter(|i| mask & (1 << i) != 0).collect(),
            damage_reaction: reaction,
            ..Default::default()
        };
        r.apply_attack_statuses(&attack, source)?;
        let actual: Vec<_> = r
            .resources
            .statuses
            .outgoing
            .iter()
            .map(|p| i32::from(p.status))
            .collect();
        assert_eq!(
            actual, removed,
            "{kind:?} mask={mask} state={state} phase={phase} reaction={reaction}"
        );
        assert_eq!(r.has_active_status(kind), removed.is_empty());
    }
    Ok(())
}
