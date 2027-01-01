#[path = "tests/enchant_test.rs"]
mod enchant;
#[path = "tests/title_test.rs"]
mod title;
use super::*;
use crate::character::active_status::{ActiveStatus, StatusAttack};

/// 还原插值端点、每帧差量与负恢复量，不因帧率和过期重复交付。
#[test]
fn equipment_restore() {
    let mut hp = Restore::new(true, true, 5, 1000, 5000, 10);
    assert_eq!(hp.tick(10), 0);
    assert_eq!(hp.tick(110), 1);
    assert_eq!(hp.tick(110), 0);
    assert_eq!(hp.tick(5009), 48);
    assert_eq!(hp.tick(5011), 1);
    assert_eq!(hp.tick(6010), 0);
    assert_eq!(Restore::new(true, true, -1, 1000, 0, 5).tick(5), -10);
    assert_eq!(Restore::new(false, false, -50, 80, 0, 5).tick(5), -50);
    let mut mp = Restore::new(false, false, 200, 0, 12000, i32::MAX - 999);
    assert_eq!(mp.tick(i32::MIN + 5000), 100);
    assert_eq!(mp.tick(i32::MIN + 11000), 100);
}

/// 461D76、461DE9 的伤害预判独立于提交生命，另核对多个类别和技能列表。
#[test]
fn equipment_predicates() {
    let mut ctx = EventContext::default();
    ctx.record_attack(50, 100, 50, true);
    assert!(ctx.overkill && !ctx.target_died && ctx.critical);
    ctx.record_attack(4, 100, 5, false);
    assert!(!ctx.overkill && ctx.target_died);
    let event = EquipmentEvent::AttackSuccess;
    for (i, &name) in dnf_pvf::monster::MonsterDocument::CATEGORIES
        .iter()
        .enumerate()
    {
        ctx.categories = vec![0, i];
        assert!(ctx.matches(
            &Test::TargetType(name.trim_matches(['[', ']']).into()),
            event
        ));
    }
    ctx.skill = Some((0, 79));
    assert!(ctx.matches(
        &Test::Skill(vec![("swordman".into(), 60), ("swordman".into(), 79)]),
        event
    ));
    assert!(!ctx.matches(&Test::Skill(vec![("fighter".into(), 79)]), event));
    ctx.hp_mp[0] = (30, 100);
    ctx.damage = 10;
    assert!(!ctx.matches(
        &Test::CheckDamage("%".into(), 10),
        EquipmentEvent::CheckDamage
    ));
    ctx.damage = 11;
    assert!(ctx.matches(
        &Test::CheckDamage("%".into(), 10),
        EquipmentEvent::CheckDamage
    ));
}

/// 46CF63 跳过 12、13。D20514 的反伤分派保留元素次序和零元素入口。
#[test]
fn equipment_random_and_thorn() {
    let mut effects = EquipmentEffects::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..1024 {
        seen.insert(effects.random_status());
    }
    assert_eq!(seen.len(), 16);
    assert!(!seen.contains(&ActiveStatus::Bless) && !seen.contains(&ActiveStatus::Haste));
    assert_eq!(StatusAttack::thorn(&[0, 77, 0, 0], 30), [(48069, 23)]);
    assert_eq!(
        StatusAttack::thorn(&[0, 77, 3, 0, 1, 3, 1], 10),
        [(48066, 7), (48065, 7), (48068, 7)]
    );
    assert!(StatusAttack::thorn(&[0, 77, 4, 0, 1, 2, 3, 1], 10).is_empty());
}

/// 同一抽取同时控制概率和人型护甲过滤位，决斗场与地下城不能互用修正。
#[test]
fn equipment_modes() -> Result<()> {
    assert_eq!(adjust_duration(7001, 0, 50, true), 3500);
    assert_eq!(adjust_duration(7001, 0, 50, false), 7001);
    assert_eq!(adjust_duration(100000, 75, 50, true), 25000);
    let mut state = EquipmentEffects::default();
    let mut ctx = EventContext {
        target: Some([0x211, 1]),
        ..Default::default()
    };
    let event = EquipmentEvent::AttackSuccess;
    let mut source = EffectSource {
        enchant: None,
        item: 1,
        slot: 9,
        set: None,
        aura: None,
        conditions: vec![EquipmentCondition {
            tests: vec![Test::AttackSuccess(1)],
            effects: vec![Effect::ReduceProbability(
                "[reduce probability to human armor at pvp module]".into(),
                100,
            )],
        }],
    };
    for mode in [3, 4, 6, 9, 10] {
        ctx.mode = mode;
        assert_eq!(
            ctx.matches(&Test::Module(vec!["[pvp]".into()]), event),
            mode == 4
        );
        assert_eq!(ctx.matches(&Test::DisablePvp(1), event), mode == 3);
        state.enter(1, 0, std::slice::from_ref(&source));
        let list = state.trigger([0x111, 1], event, &ctx, 0, &mut BTreeMap::new())?;
        assert_eq!(list[0].packet.arguments[0], i32::from(mode == 4));
        assert!(state.receive(list[0].packet.clone(), mode)?.is_some());
    }
    source.conditions[0].effects = vec![Effect::ReduceProbability(
        "[reduce probability at pvp module]".into(),
        100,
    )];
    ctx.mode = 4;
    state.enter(1, 0, &[source]);
    assert!(
        state
            .trigger([0x111, 1], event, &ctx, 0, &mut BTreeMap::new())?
            .is_empty()
    );
    // A5C6FE 开启时绕过脚本概率修正，关闭后恢复当前已装备物品的原值。
    #[cfg(debug_assertions)]
    for expected in [1, 0] {
        toggle_item_effect_test();
        let list = state.trigger([0x111, 1], event, &ctx, 0, &mut BTreeMap::new())?;
        assert_eq!(list.len(), expected);
    }
    Ok(())
}

/// 受击前生命、伤害检查和当前攻击者的职业、技能不能串用下一击。
#[test]
fn equipment_hit_snapshots() {
    let mut ctx = EventContext {
        damage: 20,
        ..Default::default()
    };
    let who = Test::Attacker("character".into(), -1);
    let event = EquipmentEvent::EventAttackSuccess;
    assert!(!ctx.matches(&who, event));
    ctx.record_character(1, 12);
    assert!(ctx.matches(&who, event));
    assert!(ctx.matches(&Test::Attacker("character".into(), 1), event));
    assert!(!ctx.matches(&Test::Attacker("character".into(), 0), event));
    let skill = Test::Skill(vec![("fighter".into(), 12)]);
    assert!(ctx.matches(&skill, EquipmentEvent::AttackSuccess));
    ctx.record_character(1, -1);
    assert!(!ctx.matches(&skill, EquipmentEvent::AttackSuccess));
    let mut list = ctx.hit_events(25, 5, 100);
    let (event, first) = list.next().unwrap();
    assert_eq!(event.code(), 1);
    let low = Test::StatChange("hp".into(), "<".into(), "%".into(), 20);
    assert!(!first.matches(&low, event));
    let (event, checked) = list.next().unwrap();
    assert_eq!(event.code(), 6);
    assert!(checked.matches(&low, event));
    assert!(checked.matches(&Test::CheckDamage("%".into(), 10), event));
    assert!(list.next().is_none());
    assert_eq!(EventContext::default().hit_events(10, 10, 100).count(), 1);
}

/// 对同一 then 的重复 duration、切换目标、人型护甲和全体概率临界值进行独立断言。
#[test]
fn equipment_duration_and_probability() {
    let mut timer = EffectDuration::default();
    assert_eq!(timer.resolve(1500, false), 1500);
    assert_eq!(timer.resolve(3000, false), 1500);
    for mode in [3, 4, 6, 7, 9, 10] {
        let mut timer = EffectDuration::default();
        timer.reduce(
            mode,
            "[reduce duration to human armor at pvp module]",
            50,
            9000,
        );
        let expected = if mode == 4 { 4500 } else { 9000 };
        assert_eq!(timer.resolve(9000, true), expected);
        assert_eq!(timer.resolve(9000, false), expected);
        let mut timer = EffectDuration::default();
        timer.reduce(mode, "[reduce duration at pvp module]", 75, 7001);
        assert_eq!(
            timer.resolve(7001, false),
            if mode == 4 { 1750 } else { 7001 }
        );
    }
    assert_eq!(probability_filter(89, 3, 0, 70), Some(false));
    assert_eq!(probability_filter(90, 3, 0, 70), Some(true));
    assert_eq!(probability_filter(300, 3, 0, 70), None);
    assert_eq!(probability_filter(0, 3, 100, 0), None);
}

/// 逐职业装入技能表，核验真实的临时等级、等级上限、恢复和每个可选技能编号。
#[test]
fn equipment_skill_catalog() -> Result<()> {
    use crate::{
        character::{StateRequest, state::CharacterState},
        jobs::player::PlayerCharacter,
    };
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut actors = BTreeMap::new();
    let mut counts = [0; 2];
    for item in catalog.0.values().filter(|v| (9..=18).contains(&v.slot)) {
        let Some(p) = &item.parameters else { continue };
        for c in std::iter::once(&p.ability)
            .chain(p.set.abilities.values().map(|s| &s.ability))
            .flat_map(|a| &a.conditions)
        {
            for test in &c.tests {
                if let Test::Skill(list) = test {
                    counts[0] += 1;
                    for (job, id) in list {
                        let mut ctx = EventContext::default();
                        let n = JOBS
                            .iter()
                            .position(|s| s.trim_matches(['[', ']']) == job)
                            .unwrap();
                        ctx.record_character(n as i32, *id);
                        assert!(ctx.matches(test, EquipmentEvent::AttackSuccess));
                        ctx.record_character(n as i32, -1);
                        assert!(!ctx.matches(test, EquipmentEvent::AttackSuccess));
                    }
                }
            }
            for e in &c.effects {
                let Effect::SkillLevelup(job, id, amount) = e else {
                    continue;
                };
                counts[1] += 1;
                let n = JOBS
                    .iter()
                    .position(|s| s.trim_matches(['[', ']']) == job)
                    .unwrap() as u8;
                if let std::collections::btree_map::Entry::Vacant(v) = actors.entry(n) {
                    v.insert(PlayerCharacter::load_job(&pvf, n, [0.; 3], 0, 0, 60, 0)?);
                }
                let player = actors.get_mut(&n).unwrap();
                player.install_skills(&pvf, &[[(*id).try_into()?, 1]])?;
                let initial = player.runtime.skills.skills[id].level;
                let max = player.skill_environment.skill_maximum_levels[id];
                player.equipment_skill_level(job, *id, *amount);
                assert_eq!(
                    player.runtime.skills.skills[id].level,
                    (initial + amount).min(max).max(1)
                );
                assert_eq!(player.runtime.skills.skills[id].levels().learned_level, 1);
                player.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 0,
                    sent: false,
                })?;
                assert_eq!(player.runtime.skills.skills[id].level, initial);
                assert!(player.runtime.character.temporary_skill_levels.is_empty());
            }
        }
    }
    assert_eq!(counts, [10, 20]);
    Ok(())
}

/// 逐条构造满足原声明的输入，走正式条件分派和序列化。该检查不代替副本实战。
#[test]
fn equipment_catalog_conditions() -> Result<()> {
    use EquipmentEvent as E;
    use dnf_pvf::monster::MonsterDocument;
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut totals = [0usize; 8];
    let job = |name: &str| {
        JOBS.iter()
            .position(|s| s.trim_matches(['[', ']']) == name)
            .unwrap() as u8
    };
    let seed = (0..1_000_000)
        .find(|&s| probability_draw(s, 0) == 0)
        .unwrap();
    for (&id, item) in &catalog.0 {
        if !(9..=18).contains(&item.slot) {
            continue;
        }
        let Some(params) = &item.parameters else {
            continue;
        };
        totals[0] += 1;
        for ability in std::iter::once(&params.ability)
            .chain(params.set.abilities.values().map(|set| &set.ability))
        {
            for c in &ability.conditions {
                totals[1] += 1;
                let mut ctx = EventContext {
                    target: Some([0x211, 1]),
                    damage: 100,
                    mode: 3,
                    hp_mp: [(1, 100); 2],
                    ..Default::default()
                };
                let mut event = E::StateChanged;
                for test in &c.tests {
                    match test {
                        Test::AttackSuccess(_) => event = E::AttackSuccess,
                        Test::EventAttackSuccess(_) => event = E::EventAttackSuccess,
                        Test::Hit(_) => event = E::Hit,
                        Test::CheckDamage(..) => event = E::CheckDamage,
                        Test::MyDeath(_) => event = E::Death,
                        Test::Time(..) => event = E::Timer,
                        Test::Casting(_) => {
                            ctx.target = None;
                            event = E::UseSkill {
                                job: 0,
                                id: 0,
                                casting: true,
                            };
                        }
                        Test::UseSkill(name, i) => {
                            event = E::UseSkill {
                                job: job(name),
                                id: *i,
                                casting: true,
                            }
                        }
                        Test::EventUseSkill(name, i) => {
                            event = E::EventUseSkill {
                                job: job(name),
                                id: *i,
                            }
                        }
                        Test::TargetDeath(_) => {
                            ctx.target_died = true;
                            event = E::AttackSuccess;
                        }
                        Test::Overkill(_) => {
                            ctx.overkill = true;
                            event = E::AttackSuccess;
                        }
                        Test::TargetType(name) => ctx.categories.push(
                            MonsterDocument::CATEGORIES
                                .iter()
                                .position(|s| s.trim_matches(['[', ']']) == name)
                                .unwrap(),
                        ),
                        Test::Attacker(..) => ctx.attacker = Some(("character", 0)),
                        Test::Skill(list) => ctx.skill = Some((job(&list[0].0), list[0].1)),
                        Test::MyState(name) => {
                            ctx.state = [
                                "stand",
                                "attack",
                                "jump attack",
                                "dash",
                                "dash attack",
                                "down",
                            ]
                            .into_iter()
                            .find(|s| *s == name)
                        }
                        Test::Element(name) => ctx
                            .elements
                            .push(dnf_pvf::equipment::condition_element(name)),
                        Test::AttackCondition(_) => {
                            ctx.back_attack = true;
                            ctx.counter = true;
                            ctx.critical = true;
                        }
                        Test::AttackType(name) => ctx.magical = Some(name == "magical"),
                        Test::MyActiveStatus(name) => ctx
                            .my_statuses
                            .push(ActiveStatus::from_equipment_name(name).unwrap()),
                        Test::TargetActiveStatus(name) => ctx
                            .target_statuses
                            .push(ActiveStatus::from_equipment_name(name).unwrap()),
                        Test::Distance(name) => {
                            ctx.distance = Some(if name == "near" { 149 } else { 150 })
                        }
                        Test::Module(names) if names.iter().any(|s| s == "[pvp]") => ctx.mode = 4,
                        Test::StatChange(_, op, ..) if op == ">" => ctx.hp_mp[0].0 = 99,
                        Test::Unknown(_) => panic!("未识别条件 {id}"),
                        _ => {}
                    }
                }
                let mut state = EquipmentEffects::default();
                state.enter(
                    seed,
                    0,
                    &[EffectSource {
                        enchant: None,
                        item: id,
                        slot: item.slot,
                        set: None,
                        aura: None,
                        conditions: vec![c.clone()],
                    }],
                );
                let mut inventory = BTreeMap::new();
                for effect in &c.effects {
                    if let Effect::ConsumeItem(item, _) = effect {
                        inventory.insert(*item, u32::MAX);
                    }
                }
                let rows = state.trigger([0x111, 1], event, &ctx, 120000, &mut inventory)?;
                assert_eq!(rows.len(), 1, "{id} {c:?}");
                let packet = EquipmentEffectPacket::decode_body(&rows[0].packet.message()?.body)?;
                let restored = state.receive(packet, ctx.mode)?.unwrap();
                let mut enemy = false;
                for (e, duration) in restored.timed_effects() {
                    match e {
                        Effect::Target(name, _) => enemy = name == "enemy",
                        Effect::ActiveStatus(name, _, args) if enemy => {
                            totals[2] += 1;
                            if name != "any" {
                                let kind = ActiveStatus::ALL
                                    .into_iter()
                                    .find(|k| k.name().trim_matches(['[', ']']) == name)
                                    .unwrap();
                                assert_eq!(args.len(), kind.parameter_count());
                            }
                        }
                        Effect::AddAbsoluteDamage(_, unit, amount) => {
                            totals[3] += 1;
                            let expected = if unit == "%" {
                                ctx.damage * amount / 100
                            } else {
                                *amount
                            };
                            assert_eq!(
                                restored.absolute_damage(unit, *amount),
                                Some(expected),
                                "{id}"
                            );
                            assert_eq!(restored.absolute_damage("?", *amount), None);
                        }
                        Effect::ReduceDuration(tag, rate) => {
                            totals[4] += 1;
                            for (mode, human) in [(3, true), (4, false), (4, true)] {
                                let mut timer = EffectDuration::default();
                                timer.reduce(mode, tag, *rate, duration);
                                let expected =
                                    if mode == 4 && (human || !tag.contains("human armor")) {
                                        duration * (100 - rate) / 100
                                    } else {
                                        duration
                                    };
                                assert_eq!(timer.resolve(duration, human), expected, "{id}");
                            }
                        }
                        Effect::ReduceProbability(tag, rate) => {
                            totals[5] += 1;
                            let human = tag.contains("human armor");
                            let chance = c
                                .effects
                                .iter()
                                .find_map(|e| match e {
                                    Effect::Probability(p) => Some(*p),
                                    _ => None,
                                })
                                .unwrap_or(100);
                            let boundary = chance * (100 - rate);
                            let filtered = |draw| {
                                if human {
                                    probability_filter(draw, chance, 0, *rate)
                                } else {
                                    probability_filter(draw, chance, *rate, 0)
                                }
                            };
                            if boundary > 0 {
                                assert_eq!(filtered(boundary - 1), Some(false), "{id}");
                            }
                            assert_eq!(filtered(boundary), human.then_some(true), "{id}");
                            assert_eq!(filtered(chance * 100), None);
                        }
                        Effect::Restore(stat, unit, amount, ms) => {
                            totals[6] += 1;
                            let percent = unit == "%";
                            let mut resource = Restore::new(
                                stat.eq_ignore_ascii_case("hp"),
                                percent,
                                *amount,
                                1000,
                                *ms,
                                0,
                            );
                            let total = if percent { amount * 10 } else { *amount };
                            assert_eq!(resource.tick(ms / 2) + resource.tick(*ms), total, "{id}");
                            assert_eq!(resource.tick(ms + 1), 0);
                        }
                        Effect::Thorn(percent) => {
                            totals[7] += 1;
                            let hits = StatusAttack::thorn(&restored.packet.arguments, *percent);
                            let expected =
                                (f64::from(ctx.damage) * f64::from(*percent) * f64::from(0.01_f32))
                                    as i32;
                            assert_eq!(hits, [(48069, expected)], "{id}");
                        }
                        Effect::Unknown(_) => panic!("未识别效果 {id}"),
                        _ => {}
                    }
                }
            }
        }
    }
    assert_eq!(totals, [11696, 1282, 467, 279, 154, 58, 38, 12]);
    Ok(())
}

/// 同一次碰撞逐项比较 441A70 下的远程减伤、骨戒对人型护甲和裂创的直接生命请求。
#[test]
fn equipment_pvp_damage() -> Result<()> {
    use super::{
        damage::{TargetRequest, target_request},
        specific::Specific,
    };
    use crate::combat::damage::*;
    use crate::jobs::player::PlayerCharacter;
    let pvf = crate::test_archive()?;
    let mut player = PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let r = &mut player.runtime;
    let a = &r.attributes;
    let hit = DamageCalculationInput {
        attack: crate::attack::AttackInfo {
            damage: 1000.,
            damage_reaction: 1,
            ..Default::default()
        },
        attacker: AttackerDamageProperties::initial_character(a, 0x111, a.level)?,
        defender: DefenderDamageProperties::initial_character(a, 0x111, a.level)?,
        event: DamageEvent::initial_character(0, 100, false, false),
        rules: DamageRules::load(&pvf)?,
    };
    let mut worn = [0; 23];
    worn[12] = 14059;
    worn[9] = 27063;
    worn[18] = 24081;
    let selected = Specific::new(&worn, &[], Some(worn[9]), 100, 40, 0);
    r.resources.equipment_damage.specific = selected;
    for (mode, human, ratio, extra) in [
        (3, true, 0.7, 50),
        (4, true, 0.9, 25),
        (4, false, 0.9, 50),
        (10, true, 0.7, 50),
    ] {
        r.resources.statuses.mode = mode;
        let mut h = hit.clone();
        h.event.counter_attack = true;
        h.event.target_rate_categories[0] = human;
        selected.defend(r, &mut h, false, false);
        assert_eq!(h.attacker.damage_multiplier, hit.attacker.damage_multiplier);
        selected.defend(r, &mut h, true, false);
        assert_eq!(
            h.attacker.damage_multiplier,
            hit.attacker.damage_multiplier * ratio
        );
        r.apply_equipment_hit(&mut h, [0; 3], true, false, None);
        let mut value = r.attributes.weapon_attack[0];
        value.add_base(extra);
        assert_eq!(h.attacker.weapon_attack[0], value.integer() as f32);
        assert!(matches!(
            target_request(27651, 0, 1234, || 1),
            Some(TargetRequest::Hp(987))
        ));
        assert!(target_request(27651, 0, 1234, || 2).is_none());
        r.apply_equipment_hit(&mut h, [0; 3], false, true, Some((1, &[7], 0)));
        assert_eq!(
            h.attacker.damage_multiplier,
            hit.attacker.damage_multiplier * ratio * 2.5
        );
    }
    Ok(())
}

/// 大地之灵项链只在本机跳跃空中响应登记键，显式重力不叠乘。
#[test]
fn equipment_jump_gravity() -> Result<()> {
    use crate::character::{
        input::LogicalKey,
        state::{CharacterState, GravityMode, JumpPhase},
    };
    let pvf = crate::test_archive()?;
    let mut p =
        crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [120., 180., 100.], 0, 0, 60, 0)?;
    let r = &mut p.runtime;
    r.controlling = true;
    r.physics.owner_attached = true;
    r.physics.locally_controlled = true;
    r.action.state = CharacterState::Jump;
    r.action.jump_phase = JumpPhase::Airborne;
    r.action.jump_attack_limit = 1;
    r.refresh_availability(&crate::jobs::swordman::CNSwordman::new())?;
    r.action.gravity_mode = GravityMode::WeightAdjusted;
    r.set_map_gravity(0)?;
    let g = r.resources.attributes.gravity.acceleration(false)?;
    r.resources.worn_ids[16] = 20138;
    r.physics.synchronization_needed = 0;
    let keys = std::collections::BTreeSet::from([LogicalKey::Buff as i32]);
    for now in [10, 20] {
        r.resources.now_ms = now;
        r.process_common_commands(&keys, None, false, false)?;
        assert_eq!(r.action.gravity_mode, GravityMode::Explicit);
        assert_eq!(r.physics.axes[2].acceleration, g * 3);
        assert_ne!(r.physics.synchronization_needed, 0);
    }
    Ok(())
}

/// 角色和怪物共用破招加成。numbers.py 的原指令夹具以物攻 103、力量 43 逐槽核对。
#[test]
fn phase11_counter_equipment() -> Result<()> {
    use super::specific::Specific;
    use crate::combat::damage::*;
    let pvf = crate::test_archive()?;
    let mut player = crate::jobs::player::PlayerCharacter::load_job(&pvf, 1, [0.; 3], 0, 0, 60, 0)?;
    let r = &mut player.runtime;
    r.resources.statuses.mode = 3;
    let a = &r.attributes;
    let mut hit = DamageCalculationInput {
        attack: crate::attack::AttackInfo {
            damage: 1000.,
            damage_reaction: 1,
            ..Default::default()
        },
        attacker: AttackerDamageProperties::initial_character(a, 0x111, a.level)?,
        defender: DefenderDamageProperties::initial_character(a, 0x111, a.level)?,
        event: DamageEvent::initial_character(0, 100, false, true),
        rules: DamageRules::load(&pvf)?,
    };
    hit.event.counter_attack = true;
    hit.event.target_rate_categories[0] = false;
    let suit = [SetAbilitySelection {
        item: 11253,
        slot: 11,
        part_set: None,
        count: 0,
    }];
    for (weapon, ring, coat, full, body, human, mode, expected) in [
        (30227, 0, 0, false, true, false, 3, [20, 8]),
        (27063, 24081, 0, false, true, false, 3, [51, 21]),
        (30227, 24081, 0, false, true, false, 3, [81, 33]),
        (30227, 24081, 11253, false, true, false, 3, [81, 33]),
        (30227, 24081, 11253, true, true, false, 3, [142, 58]),
        (30227, 24081, 0, false, true, true, 4, [50, 20]),
        (30227, 24081, 11253, true, true, true, 4, [111, 45]),
        (30227, 24081, 0, false, false, false, 3, [0, 0]),
        (30227, 24081, 11253, true, false, false, 3, [0, 0]),
        (27063, 0, 11253, true, true, false, 3, [51, 21]),
    ] {
        let mut worn = [0; 23];
        worn[9] = weapon;
        worn[11] = coat;
        worn[18] = ring;
        r.resources.statuses.mode = mode;
        r.resources.equipment_damage.specific =
            Specific::new(&worn, if full { &suit } else { &[] }, Some(weapon), 103, 43, 1);
        for target in [None, Some((1, &[][..], 0))] {
            for counter in [false, true] {
                let mut h = hit.clone();
                h.event.counter_attack = counter;
                h.event.target_rate_categories[0] = human;
                r.apply_equipment_hit(&mut h, [0; 3], body, !body, target);
                let increments = [
                    h.attacker.weapon_attack[0] - hit.attacker.weapon_attack[0],
                    h.attacker.strength - hit.attacker.strength,
                ];
                assert_eq!(
                    increments,
                    if counter {
                        expected.map(|x| x as f32)
                    } else {
                        [0.; 2]
                    }
                );
            }
        }
    }
    // 两个各自截断的增量不能在倍率之后分开做差。
    let mut stat = r.attributes.weapon_attack[0];
    stat.base = 1;
    stat.multiplier = 1.5;
    assert_eq!(stat.combat_delta(81), 122.);
    Ok(())
}
