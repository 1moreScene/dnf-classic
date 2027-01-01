//! 对照独立状态计时、叠加和原 4BFFB0 的分派。
use super::*;

/// 528010 的两种抗性都只阻挡宿主扣血。扩散仍由控制端定时交付，所有端到期才撤销动画。
#[test]
fn monster_fire_animation_resistance() -> Result<()> {
    let pvf = crate::test_archive()?;
    let base = ActiveStatuses::load(&pvf)?;
    let burn = ActiveStatus::Burn;
    let slot = AttackActiveStatus {
        status: burn as i32,
        level: 10,
        probability: 100.,
        duration: 4000,
        parameters: vec![4000, 100, 1, 3000],
    };
    for (fire, resistance) in [(150, 0), (0, 100), (1500, 1500), (0, 99)] {
        for controlling in [false, true] {
            let mut states = base.empty_like();
            states.set_monster(burn, &slot, Default::default(), 0)?;
            let tick = states.advance_slots(2999, false, controlling, fire, 0, resistance);
            assert_eq!(tick.damage > 0, controlling && fire == 0 && resistance < 100);
            assert!(states.attacks.is_empty() && tick.removed.is_empty());
            let tick = states.advance_slots(3000, false, controlling, fire, 0, resistance);
            assert_eq!(states.get(burn).instances[0].remaining(), 1000);
            assert!(tick.removed.is_empty());
            assert_eq!(states.attacks.len(), usize::from(controlling));
            if controlling {
                assert!(matches!(states.attacks.pop(), Some(StatusAttack::Burn {
                    damage: 100, filter_team: true
                })));
            }
            let tick = states.advance_slots(4000, false, controlling, fire, 0, resistance);
            assert_eq!(tick.removed, [burn]);
            assert!(!states.has(burn) && states.attacks.is_empty());
        }
    }
    Ok(())
}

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
    let pvf = crate::test_archive()?;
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

/// 独立固定 FECD90 的原号、ATK 名称、装备短名与 CHR 抗性顺序。
#[test]
fn active_status_native_table() -> Result<()> {
    use ActiveStatus::*;
    let original = [
        (Slow, "slow"),
        (Freeze, "freeze"),
        (Poison, "poison"),
        (Stun, "stun"),
        (Curse, "curse"),
        (Blind, "blind"),
        (Lightning, "lightning"),
        (Stone, "stone"),
        (Sleep, "sleep"),
        (Burn, "burn"),
        (WeaponBreak, "weapon break"),
        (Bleeding, "bleeding"),
        (Haste, "haste"),
        (Bless, "bless"),
        (Element, "element"),
        (Confuse, "confuse"),
        (Hold, "hold"),
        (ArmorBreak, "armor break"),
    ];
    assert_eq!(ActiveStatus::ALL.len(), original.len());
    assert_eq!(
        ActiveStatus::ALL.map(ActiveStatus::parameter_count),
        [2, 0, 1, 0, 4, 2, 1, 1, 0, 4, 1, 1, 2, 4, 0, 1, 0, 1],
    );
    for (id, (kind, name)) in original.into_iter().enumerate() {
        assert_eq!(kind as usize, id);
        assert_eq!(ActiveStatus::from_id(id as i32)?, kind);
        assert_eq!(kind.name(), format!("[{name}]"));
        assert_eq!(ActiveStatus::from_equipment_name(name), Some(kind));
        let tag = (!matches!(id, 12..=14)).then(|| format!("[{name} resistance]"));
        assert_eq!(kind.resistance_tag(), tag.as_deref());
    }
    assert_eq!(dnf_pvf::active_status::NAMES[18], "[none]");
    for id in [-1, 18, 19, i32::MAX] {
        assert!(ActiveStatus::from_id(id).is_err());
    }
    for name in ["none", "any", "all", "[slow]"] {
        assert_eq!(ActiveStatus::from_equipment_name(name), None);
    }
    Ok(())
}

/// 53A600 的两个查询值与 8D1040 的装备控制分开检查，抽签仍按原有顺序。
#[test]
fn active_status_query_and_control() {
    use dnf_pvf::equipment::ActiveStatusControl;
    assert_eq!(
        ActiveStatus::ANY.map(|k| k as u8),
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 14, 15, 16, 17],
    );
    for kind in ActiveStatus::ALL {
        let has = |k| k == kind;
        assert_eq!(ActiveStatus::ai_matches(kind as i32, has), Some(true));
        assert_eq!(ActiveStatus::ai_matches(18, has), Some(!matches!(kind as u8, 12 | 13)));
        assert_eq!(ActiveStatus::ai_matches(19, has), Some(true));
        assert_eq!(ActiveStatus::ai_matches(20, has), None);
    }
    let mut control = StatusControl::default();
    let row = |status, probability| ActiveStatusControl {
        status,
        probability,
        level: 1,
        duration: 1,
        power: None,
    };
    control.append(&[row(19, 5), row(11, 7), row(18, 9)]);
    for (id, value) in control.probability.into_iter().enumerate() {
        assert_eq!(value, if id == 11 { 7 } else { 5 });
    }
}
