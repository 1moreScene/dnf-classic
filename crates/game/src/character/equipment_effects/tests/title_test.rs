//! 使用完整称号实例的条件顺序和穿戴槽验证 2D 回放，不剥离同一称号的其他条件。
use super::*;
use crate::character::{equipment::EquipmentRules, state::CharacterState};
use crate::combat::damage::*;
use crate::jobs::player::PlayerCharacter;

/// 根据称号原条件构造一次可命中的事件，同时保留施法和受击不同的目标语义。
fn context(condition: &EquipmentCondition) -> (EquipmentEvent, EventContext) {
    let mut ctx = EventContext {
        mode: 3,
        hp_mp: [(1, 100); 2],
        ..Default::default()
    };
    let mut event = None;
    for test in &condition.tests {
        match test {
            Test::Module(m) if m.iter().any(|s| s == "[pvp]") => ctx.mode = 4,
            Test::Casting(1) => {
                event = Some(EquipmentEvent::UseSkill {
                    job: 0,
                    id: 0,
                    casting: true,
                })
            }
            Test::AttackSuccess(1) => event = Some(EquipmentEvent::AttackSuccess),
            Test::Hit(1) => event = Some(EquipmentEvent::Hit),
            Test::MyState(s) => {
                event = Some(EquipmentEvent::StateChanged);
                ctx.state = Some(match s.as_str() {
                    "dash" => "dash",
                    "down" => "down",
                    _ => panic!("未核对称号状态 {s}"),
                });
            }
            Test::Time(..) => event = Some(EquipmentEvent::Timer),
            Test::StatChange(..) | Test::Cooltime(_) | Test::DisablePvp(_) | Test::Module(_) => {}
            _ => panic!("未核对称号条件 {test:?}"),
        }
    }
    let event = event.unwrap();
    if matches!(event, EquipmentEvent::AttackSuccess | EquipmentEvent::Hit) {
        ctx.target = Some([0x211, 1]);
    }
    (event, ctx)
}

/// 加载并实装全部第十槽装备。条件序号必须能用对方的完整穿戴还原，卸下后拒绝重放。
#[test]
fn title_effects_catalog() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let mut totals = [0; 8];
    let mut native = Vec::new();
    for (&id, item) in catalog.0.iter().filter(|(_, item)| item.slot == 10) {
        let ability = &item.parameters.as_ref().unwrap().ability;
        let gear = rules.test_gear(&pvf, &catalog, 0, &[id])?;
        let mut attributes = player.runtime.attributes.clone();
        gear.apply(&mut attributes)?;
        assert_eq!(gear.modifiers[10].item_index, Some(id));
        assert_eq!(
            gear.common.room_speed,
            ability.room_speed.unwrap_or_default(),
            "{id}"
        );
        assert_eq!(
            gear.common.skills.len(),
            ability.skill_levelup.len(),
            "{id}"
        );
        for (entry, (owner, skill, level)) in gear.common.skills.iter().zip(&ability.skill_levelup)
        {
            let job = JOBS
                .iter()
                .position(|&j| j == owner)
                .map_or(dnf_pvf::job::COMMON, |i| i as i32);
            assert_eq!(
                (entry.job, entry.skill, entry.amount),
                (job, *skill, *level),
                "{id}"
            );
        }
        let sources = &gear.effects;
        let mut remote = EquipmentEffects::default();
        remote.install(sources);
        assert_eq!(
            remote.auras.first().map(|a| &a.aura),
            ability.item_aura.as_ref(),
            "{id}"
        );
        totals[0] += 1;
        totals[1] += gear.common.skills.len();
        totals[2] += remote.auras.len();
        totals[3] += usize::from(!ability.conditions.is_empty());
        if ability.conditions.is_empty() && sources.iter().any(|s| !s.conditions.is_empty()) {
            native.push(id);
        }
        for (index, condition) in ability.conditions.iter().enumerate() {
            let (event, ctx) = context(condition);
            let seed = (0..100000)
                .find(|&s| probability_draw(s, index as u32) < 100)
                .unwrap();
            let mut local = EquipmentEffects::default();
            local.enter(seed, 0, sources);
            let rows = local.trigger([0x111, 1], event, &ctx, 40000, &mut BTreeMap::new())?;
            let row = rows
                .iter()
                .find(|r| usize::from(r.packet.condition) == index)
                .unwrap_or_else(|| panic!("称号 {id} 的第 {index} 项未触发"));
            let packet = EquipmentEffectPacket::decode_body(&row.packet.message()?.body)?;
            assert_eq!(packet.slot, 10);
            assert_eq!(packet.source, 0);
            let received = remote.receive(packet.clone(), ctx.mode)?.unwrap();
            assert_eq!(received.native_item(), Some(id));
            assert_eq!(
                serde_json::to_value(&received.effects)?,
                serde_json::to_value(&condition.effects)?
            );
            for (effect, duration) in received.timed_effects() {
                match effect {
                    Effect::Stat(_) | Effect::AuraActive(_) => {
                        let mut state = EquipmentEffects::default();
                        state.apply_change(effect, duration, 0);
                        assert_eq!(state.changes.len() + state.auras.len(), 1, "{id}");
                        let mut field = StatusProjection::default();
                        let before = serde_json::to_value(&attributes)?;
                        let change = match effect {
                            Effect::Stat(s) => s,
                            Effect::AuraActive(a) => &a.change,
                            _ => unreachable!(),
                        };
                        field.sync(&mut attributes, vec![change.clone()])?;
                        assert_ne!(
                            serde_json::to_value(&attributes)?,
                            before,
                            "{id} {change:?}"
                        );
                        field.sync(&mut attributes, Vec::new())?;
                        assert_eq!(serde_json::to_value(&attributes)?, before, "{id}");
                        state.change_room(1, duration - 1);
                        assert_eq!(state.changes.len() + state.auras.len(), 1);
                        state.change_room(2, duration);
                        assert!(state.changes.is_empty() && state.auras.is_empty());
                        totals[5] += 1;
                    }
                    Effect::Buff(name) => assert!(buff::EquipmentBuffs::supports(name)),
                    Effect::Unknown(_) => panic!("未识别称号效果 {id} {effect:?}"),
                    Effect::PassiveObject(objects) => totals[6] += objects.len(),
                    Effect::SummonApc(..) | Effect::SummonMonster(..) => totals[7] += 1,
                    _ => {}
                }
            }
            local.install(&[]);
            assert!(!local.still_equipped(row));
            assert!(local.receive(packet, ctx.mode)?.is_none());
            totals[4] += 1;
        }
    }
    assert_eq!(totals, [201, 201, 5, 87, 149, 140, 4, 7]);
    assert_eq!(native, [26030, 26031, 26033]);
    Ok(())
}

/// 另三件原生称号只在指定怪物或前冲攻击命中时改动本次伤害副本。
#[test]
fn title_effects_native_attack() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let r = &mut player.runtime;
    let a = &r.attributes;
    let hit = DamageCalculationInput {
        attack: crate::attack::AttackInfo {
            damage: 1000.,
            ..Default::default()
        },
        attacker: AttackerDamageProperties::initial_character(a, 0x111, a.level)?,
        defender: DefenderDamageProperties::initial_character(a, 0x111, a.level)?,
        event: DamageEvent::initial_character(0, 100, false, false),
        rules: DamageRules::load(&pvf)?,
    };
    for id in [26057, 26070, 26080, 26001] {
        let gear = rules.test_gear(&pvf, &catalog, 0, &[27040, id])?;
        assert!(gear.weapon_physical > 0);
        gear.install_attacks(&mut r.resources);
        for state in [CharacterState::DashAttack, CharacterState::NormalAttack] {
            r.action.state = state;
            for index in [249, 250, 251, 252, 253, 254, 3002] {
                let mut current = hit.clone();
                r.apply_equipment_hit(&mut current, [0; 3], true, false, Some((index, &[], 0)));
                let shark = matches!(id, 26070 | 26080) && state == CharacterState::DashAttack;
                let whale = id == 26057 && matches!(index, 250..=253 | 3002);
                let attack = if whale {
                    (gear.weapon_physical * 30 / 100) as f32
                } else {
                    0.
                };
                assert_eq!(
                    current.attacker.weapon_attack[0],
                    hit.attacker.weapon_attack[0] + attack
                );
                assert_eq!(
                    current.attacker.damage_multiplier,
                    hit.attacker.damage_multiplier * if shark { 1.1 } else { 1. }
                );
            }
        }
    }
    Ok(())
}
