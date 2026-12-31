//! 同版 x86 与本地 PVF 差分，实际控制席输入、通知和观察席回放。
use super::*;
use crate::{
    character::{StateRequest, input::LogicalKey, skill_use::SkillUseEnvironment},
    input::BindingInputContext,
    jobs::{player::PlayerCharacter, priest::CNPriest},
};
use dnf_protocol::peer::ObjectMessage;
const OWNER: [u16; 2] = [0x111, 7];

/// 与角色加载共用 Citris-60 的 Script.pvf。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 由 tests/test_monk_awakening.py 运行本地原版分支生成。
fn original() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monk-awakening.json"
    ))?)?)
}

/// 配置角色、背包、对象身份和实际技能栏。插地位由各测试单独设置。
fn actor(a: &Archive, weapon: usize, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [400., 230., 0.], weapon, 0, 60, 2)?;
    p.install_skills(a, &[[90, 1], [87, 1], [8, 1], [61, 1], [13, 1]])?;
    let slots = &mut p.runtime.skill_input.entries;
    let n = slots
        .iter()
        .position(|&id| id == Some(PUNCH))
        .context("missing punch shortcut")?;
    slots.swap(0, n);
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(OWNER, remote, [].into());
    p.particles.configure(
        crate::particle_quality::EffectFrame {
            local_owner: !remote,
            ..Default::default()
        },
        &Default::default(),
    );
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    Ok(p)
}

/// 以 13 的实际运行时位刷新职业允许表，保留当前装备倍率。
fn placed(p: &mut PlayerCharacter, value: bool) -> Result<()> {
    p.runtime.resources.motions.setCarryWeapon(!value);
    p.runtime.refresh_availability(&CNPriest)
}

/// 使用实际设备按下沿，保留按住、抬起和方向键的上一采样点。
fn step(
    p: &mut PlayerCharacter,
    d: &mut BindingInputContext,
    t: i32,
    key: Option<i32>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for k in b
        .keys
        .values()
        .map(|v| v.key)
        .chain(b.shortcuts.iter().copied())
    {
        d.primary.set_key(k, key == Some(k));
    }
    let held = b.sample(d, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 通过接收状态入口重放单条 05，不直接写阶段变量。
fn enter(p: &mut PlayerCharacter, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state: state(),
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 对照 75C338、76A504、7730CC 原机写回，含早按、失败锁定和末拳部分成功。
#[test]
fn native_branches() -> Result<()> {
    let data = original()?;
    assert_eq!(data["sources"], serde_json::json!(SOURCES));
    assert_eq!(
        data["targets"],
        serde_json::json!(TARGETS.map(|(i, m)| [i, m]).concat())
    );
    for mode in -1..=2 {
        assert_eq!(
            data["modes"][(mode + 1) as usize],
            serde_json::json!([target(mode, false), target(mode, true)])
        );
    }
    for placed in [false, true] {
        let enabled = TARGETS
            .iter()
            .filter_map(|&(id, mode)| target(mode, placed).then_some(id))
            .collect::<Vec<_>>();
        assert_eq!(
            data["enabled"][usize::from(placed)],
            serde_json::json!(enabled)
        );
    }
    for phase in 0..4 {
        for frame in 0..12 {
            let v = match timing(phase, frame) {
                None => 0,
                Some(true) => 1,
                Some(false) => -1,
            };
            assert_eq!(data["timing"][phase][frame as usize], v);
        }
        for mask in 0..16 {
            let flags = std::array::from_fn(|i| mask & (1 << i) != 0);
            assert_eq!(data["columns"][phase][mask], column(phase + 1, flags));
        }
    }
    Ok(())
}

/// 五种装备的技能门、换武器及武器离手。每次 05 只有一份攻击，重播与跳段必须被拒绝。
#[test]
fn weapons_and_pvp() -> Result<()> {
    let a = archive()?;
    let native = original()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for kind in 0..5 {
        let mut p = actor(&a, kind, false)?;
        let pvp = kind % 2 == 1;
        if pvp {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        placed(&mut p, false)?;
        assert!(!p.runtime.skills.skills[&PUNCH].enabled_for_state);
        assert!(enter(&mut p, &[0]).is_err());
        placed(&mut p, true)?;
        assert!(p.runtime.skills.skills[&PUNCH].enabled_for_state);
        let s = &p.runtime.skills.skills[&PUNCH];
        let values = &native[if pvp { "pvp_damage" } else { "damage" }];
        for (rank, row) in values.as_array().unwrap().iter().enumerate() {
            for i in 0..9 {
                assert_eq!(s.level_data(i as i32, rank as i32 + 1, None), row[i]);
            }
        }
        if pvp {
            assert_eq!(s.start_cool_time_ms(-1), native["pvp_start90"][0]);
            assert_eq!(
                p.runtime.skills.skills[&DRY_OUT].start_cool_time_ms(-1),
                native["pvp_start87"][0]
            );
        }
        for i in 0..2 {
            assert_eq!(s.static_data(i as i32, None), native["speed"][i]);
        }
        enter(&mut p, &[0])?;
        assert!(enter(&mut p, &[0]).is_err());
        assert!(enter(&mut p, &[2, 1]).is_err());
        for phase in 1..5 {
            if phase == 2 {
                p.change_weapon(&a, &chr, (kind + 1) % 5)?;
            }
            enter(&mut p, &[phase, 1])?;
            let s = &p.runtime.skills.skills[&PUNCH];
            let expected = s.fixed_damage(
                column(phase as usize, [true; 4]),
                Some(&mut p.skill_environment.modifier),
            );
            assert_eq!(p.runtime.resources.motions.attack.damage, expected as f32);
            assert_eq!(p.runtime.resources.motions.frame_damage_type(), 1);
            assert!(enter(&mut p, &[phase, 1]).is_err());
        }
        p.leave_room_objects(3000)?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(enter(&mut p, &[1, 1]).is_err());
    }
    Ok(())
}

/// 各等级 MP 优惠只应用于目标表。非参与技能以及冷却期间保持原始所有者。
#[test]
fn dryout_mp() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 0, false)?;
    let native = original()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let mut dry = Awakening::default();
    dry.last = Some(8);
    p.runtime.action.state = CharacterState::for_job(PriestState::Smasher);
    // 5631F0 → 566160 → C5C294 实际整数结果。第零列不带被动，后续每列对应 87 的一个有效等级。
    // 五类依次换装再换回空槽的默认类型。两种手持状态均可将虎袭取消成直拳冲击。
    for kind in [0, 1, 2, 3, 4, 0] {
        p.change_weapon(&a, &chr, kind)?;
        let costs = native["weapon_mp"][kind].as_array().unwrap();
        assert_eq!(costs.len(), native["mp"].as_array().unwrap().len() + 1);
        for offhand in [false, true] {
            p.runtime.resources.motions.setCarryWeapon(!offhand);
            for (level, expected) in costs.iter().enumerate() {
                p.runtime.skills.skills.get_mut(&DRY_OUT).unwrap().level = level as i32;
                dry.prepare(&mut p.runtime, &mut p.skill_environment)?;
                let mp = p.skill_environment.mp_cost(&p.runtime.skills.skills[&61])?;
                assert_eq!(
                    *expected, mp,
                    "weapon={kind} offhand={offhand} level={level}"
                );
                if level > 0 {
                    assert_eq!(p.shortcut_status(61, 0).mp, mp);
                }
            }
        }
    }
    let env = &mut p.skill_environment;
    let r = &mut p.runtime;
    for (level, row) in native["mp"].as_array().unwrap().iter().enumerate() {
        r.skills.skills.get_mut(&DRY_OUT).unwrap().level = level as i32 + 1;
        dry.prepare(r, env)?;
        assert_eq!(env.cancel_mp.unwrap().1, row[0]);
        for (i, rate) in [1., 0.82].into_iter().enumerate() {
            let mut owner = env.owner();
            owner.skill_mp_multiplier = f32::from_bits(row[1 + i].as_u64().unwrap() as u32);
            let s = r.skills.skills.get_mut(&61).unwrap();
            s.mp_cost_rate = 1.;
            let expected = s.mp_cost(-1, Some(&mut owner))?;
            s.mp_cost_rate = rate;
            assert_eq!(env.mp_cost(s)?, expected);
            assert_eq!(env.skill_mp_multiplier, 1.);
            assert_eq!(s.mp_cost_rate, rate);
        }
        let excluded = &r.skills.skills[&PUNCH];
        assert_eq!(
            env.mp_cost(excluded)?,
            excluded.mp_cost(-1, Some(&mut env.owner()))?
        );
    }
    env.cancel_mp = Some((&TARGETS, 101));
    assert_eq!(env.mp_cost(&r.skills.skills[&61])?, 0);
    r.skills.skills.get_mut(&DRY_OUT).unwrap().level = 1;
    dry.used(r, env, &mut p.effects, 61, SkillType::Active)?;
    assert!(env.cancel_mp.is_none());
    assert!(r.skills.skills[&DRY_OUT].isInCoolTime(1));
    dry.prepare(r, env)?;
    assert!(!r.skills.skills[&61].enabled_for_state);
    Ok(())
}

/// 实际快捷栏、方向指令、长按、普攻与再按原技能，驱动同一份 19 和连续五个 05。
#[test]
fn punch_pair() -> Result<()> {
    use crate::character::skill_use::SkillShortcut;
    let a = archive()?;
    let native = original()?;
    let map = crate::world::CNRDMap {
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for (kind, command, hold) in [(0, false, false), (1, true, false), (2, false, true)] {
        let mut p = actor(&a, kind, false)?;
        let mut q = actor(&a, kind, true)?;
        placed(&mut p, true)?;
        placed(&mut q, true)?;
        let b = &p.skill_environment.bindings;
        let shortcut = b.shortcuts[0];
        let key = |k: LogicalKey| b.keys[&(k as i32)].key;
        let attack = key(LogicalKey::Attack);
        let up = key(LogicalKey::Up);
        let down = key(LogicalKey::Down);
        let initial = if command {
            vec![up, up, down, down, key(LogicalKey::Skill)]
        } else {
            vec![shortcut]
        };
        let mut input = BindingInputContext::default();
        let mut stages = Vec::new();
        let mut uses = 0;
        let mut mp = None;
        let mut boxes = [false; 5];
        let mut pressed = [false; 4];
        let mut flashes = [false; 5];
        let mut screen = Vec::new();
        let mut first = None;
        for t in (0..=8000).step_by(10) {
            let key = if hold && t >= 10 {
                Some(shortcut)
            } else if p.runtime.action.state == state() {
                let phase = stages.len() - 1;
                let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
                if phase < 4 && !pressed[phase] && timing(phase, frame) == Some(true) {
                    assert!(matches!(
                        p.skill_shortcut(PUNCH).0,
                        SkillShortcut::InputOnly
                    ));
                    pressed[phase] = true;
                    Some(if phase % 2 == 0 { shortcut } else { attack })
                } else {
                    None
                }
            } else if t % 40 == 10 {
                initial.get((t / 40) as usize).copied()
            } else {
                None
            };
            step(&mut p, &mut input, t, key)?;
            if t == 0 {
                first = Some(p.usage.mp.value);
            }
            q.update(t, &Default::default(), None)?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            for msg in out {
                let packet = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?
                    .context("unknown punch message")?;
                match &packet {
                    ObjectMessage::State(s) if s.state == 50 => stages.push(s.arguments.clone()),
                    ObjectMessage::UseSkill(s) => {
                        assert_eq!(i32::from(s.skill), PUNCH);
                        uses += 1;
                    }
                    _ => {}
                }
                assert!(q.receive_object(packet, 1, &map, &mut None)?);
            }
            assert_eq!(p.runtime.action.state, q.runtime.action.state, "{t}");
            if p.runtime.action.state != state() {
                if !stages.is_empty() {
                    break;
                }
                continue;
            }
            let phase = stages.len() - 1;
            mp.get_or_insert(p.usage.mp.value);
            let m = &p.runtime.resources.motions;
            boxes[phase] |= !m.current_attack_boxes().is_empty();
            flashes[phase] |= p.effects.visible_flashes(|_| true).next().is_some();
            for f in p
                .effects
                .visible_flashes(|_| true)
                .filter(|f| f.start == p.runtime.resources.now_ms)
            {
                let [r, g, b, a] = f.rgba;
                screen.push([
                    f.spans[0],
                    f.spans[1],
                    f.spans[2],
                    i32::from(a),
                    i32::from_be_bytes([255, r, g, b]),
                    i32::from(f.effect),
                    f.layer as i32,
                ]);
            }
            assert!(q.effects.visible_flashes(|_| true).next().is_none());
            assert_eq!(m.attack.damage, q.runtime.resources.motions.attack.damage);
            if phase > 0 {
                let index = column(phase, [!hold; 4]) as usize;
                assert_eq!(
                    m.attack.damage,
                    native["damage"][0][index].as_i64().unwrap() as f32,
                    "{stages:?}"
                );
            }
        }
        assert_eq!(uses, 1, "{stages:?}");
        assert_eq!(stages.len(), 5, "{stages:?}");
        assert_eq!(stages[0], vec![0]);
        for phase in 1..5 {
            assert_eq!(stages[phase], vec![phase as i32, i32::from(!hold)]);
        }
        assert_eq!(boxes, [true; 5]);
        assert_eq!(flashes, [true; 5]);
        let expected = if hold {
            [0, 1, 1, 1, 1, 1]
        } else {
            [0, 1, 2, 2, 2, 3]
        };
        assert_eq!(
            serde_json::json!(screen),
            serde_json::json!(expected.map(|i: usize| &native["flashes"][i]))
        );
        assert!(mp.unwrap() < first.unwrap());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.runtime.skills.skills[&PUNCH].isInCoolTime(8000));
        let pay = p
            .skill_environment
            .inventory
            .take_request()
            .context("no debit")?;
        assert_eq!(pay.len(), 1);
        assert_eq!(pay[0].id, native["items"][0]);
        assert_eq!(pay[0].amount, native["items"][1]);
        assert!(q.skill_environment.inventory.take_request().is_none());
    }
    Ok(())
}

/// 实际空槽先解析默认 EQU，再由 13 将武器放到场景。手持时的按键不扣无色，离手后才能发动。
#[test]
fn bare_hand_driver() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let empty = EquipmentRules::load(&a)?.collect(&a, &catalog, 4, &[])?;
    assert_eq!((empty.weapon_id, empty.weapon_index()?), (35000, 0));
    let mut p = actor(&a, empty.weapon_index()?, false)?;
    let slot = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|&id| id == Some(13))
        .context("missing will driver")?;
    p.runtime
        .skill_input
        .entries
        .swap(slot, usize::from(dnf_protocol::skill::QUICK_SLOTS[1]));
    let b = &p.skill_environment.bindings;
    let punch = b.shortcuts[0];
    let driver = b.shortcuts[1];
    let mut input = BindingInputContext::default();
    for t in (0..=1200).step_by(10) {
        let key = match t {
            10 => Some(punch),
            40 => Some(driver),
            _ => None,
        };
        step(&mut p, &mut input, t, key)?;
        p.apply_local_notifications()?;
    }
    assert!(!p.runtime.resources.motions.isCarryWeapon());
    assert!(!p.runtime.skills.skills[&PUNCH].isInCoolTime(1200));
    assert!(p.skill_environment.inventory.take_request().is_none());
    assert!(p.runtime.skills.skills[&PUNCH].enabled_for_state);
    step(&mut p, &mut input, 1210, Some(punch))?;
    p.apply_local_notifications()?;
    assert_eq!(p.runtime.action.state, state());
    Ok(())
}

/// 装备与附加记录依次修正 87 和 90。公共取消快照、被动冷却及本机表盘均使用角色时钟。
#[test]
fn dryout_notifications() -> Result<()> {
    use crate::{
        character::skill_use::SkillUseOptions,
        skill::{SkillDataSource, SkillModification},
    };
    let a = archive()?;
    let mut p = actor(&a, 4, false)?;
    let rule = SkillModification {
        job: 4,
        skill: DRY_OUT,
        index: 0,
        operation: 0,
        amount: 5,
        source: SkillDataSource::LevelInfo,
        mode: 14,
    };
    let slot = &mut p.skill_environment.modifier.slots[9];
    slot.equipment.push(rule.clone());
    slot.appendage.push(SkillModification {
        amount: 10,
        ..rule.clone()
    });
    slot.appendage.push(SkillModification {
        skill: PUNCH,
        amount: 31,
        ..rule.clone()
    });
    let mut input = BindingInputContext::default();
    step(&mut p, &mut input, 0, None)?;
    let i = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|&id| id == Some(8))
        .context("missing smasher")?;
    p.runtime
        .skill_input
        .entries
        .swap(i, usize::from(dnf_protocol::skill::QUICK_SLOTS[1]));
    let key = p.skill_environment.bindings.shortcuts[1];
    step(&mut p, &mut input, 10, Some(key))?;
    p.apply_local_notifications()?;
    step(&mut p, &mut input, 20, None)?;
    p.apply_local_notifications()?;
    assert_eq!(
        p.runtime.action.state,
        CharacterState::for_job(PriestState::Smasher)
    );
    let level = p.runtime.skills.skills[&DRY_OUT].level;
    let base = p.runtime.skills.skills[&DRY_OUT].level_data(0, level, None);
    assert_eq!(p.skill_environment.cancel_mp.unwrap().1, base + 15);
    let s = &p.runtime.skills.skills[&61];
    let cost = p.skill_environment.mp_cost(s)?;
    let mp = p.usage.mp.value;
    let r = &mut p.runtime;
    let mut control = PlayerSkillControl {
        after_use: None,
        input: &mut r.skill_input,
        skills: &mut r.skills,
        checker: &r.checker,
        usage: &mut p.usage,
        environment: &mut p.skill_environment,
    };
    assert!(control.use_skill(61, SkillUseOptions::STANDARD)?);
    assert!(p.skill_environment.cancel_mp.is_some());
    p.apply_local_notifications()?;
    assert_eq!(mp - p.usage.mp.value, cost);
    assert!(p.skill_environment.cancel_mp.is_none());
    let gauge = p
        .counted_gauges()
        .find(|g| g.icon == 0x18)
        .context("missing 87 gauge")?;
    assert_eq!(gauge.slot, 0);
    assert_eq!(gauge.stock, -1);
    assert_eq!(gauge.duration, gauge.elapsed);
    assert_eq!(gauge.highlight_ms, -gauge.elapsed);
    assert!(gauge.fade && !gauge.red);
    let end = p.runtime.resources.now_ms + gauge.elapsed;
    for row in original()?["gauge"].as_array().unwrap() {
        p.runtime.resources.now_ms = end - row[2].as_i64().unwrap() as i32;
        let g = p.dryout_gauge().unwrap();
        assert_eq!(
            serde_json::json!([
                g.slot,
                g.icon,
                g.elapsed,
                g.duration,
                g.stock,
                g.highlight_ms,
                g.fade as i32,
                g.red as i32
            ]),
            *row
        );
    }
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    placed(&mut p, true)?;
    enter(&mut p, &[0])?;
    enter(&mut p, &[1, 0])?;
    let s = &p.runtime.skills.skills[&PUNCH];
    assert_eq!(
        p.runtime.resources.motions.attack.damage,
        (s.fixed_damage(0, None) + 31) as f32
    );
    Ok(())
}

/// 使用频道和学习面板共用的学习、前置与 SP 规则，核对神之手觉醒位与 60 级上限。
#[test]
fn learning() -> Result<()> {
    use crate::skill::learning::{load, maximum, prepare, price};
    use dnf_protocol::{Character, skill::SkillInfo};
    let a = archive()?;
    let data = original()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 4,
        growth: 2,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for id in [87u8, 90] {
        let s = load(&a, 4, id)?;
        let mut info = SkillInfo {
            sp: 1000,
            ..Default::default()
        };
        for growth in [0, 1, 2, 3, 0x11, 0x13] {
            c.growth = growth;
            assert_eq!(maximum(&s, id, &c), Ok(0));
            assert!(prepare(&s, id, &c, &info).is_err());
        }
        c.growth = 0x12;
        if id == 90 {
            assert!(prepare(&s, id, &c, &info).is_err());
            for (i, pair) in data["requirements"]
                .as_array()
                .unwrap()
                .chunks_exact(2)
                .enumerate()
            {
                info.skills.push([
                    i as u8,
                    pair[0].as_u64().unwrap() as u8,
                    pair[1].as_u64().unwrap() as u8,
                ]);
            }
        }
        let mut level = 0;
        while let Ok(step) = prepare(&s, id, &c, &info) {
            assert_eq!(step.level, level + 1);
            assert_eq!(step.sp + price(&s, &c, level).unwrap(), info.sp);
            info.sp = step.sp;
            info.skills.retain(|row| row[1] != id);
            info.skills.push([step.slot, id, step.level]);
            level = step.level;
        }
        assert_eq!(level, if id == 87 { 6 } else { 7 });
    }
    Ok(())
}

/// 真实终击框和受击框封装为同一份 13。在重放和控制席分别核查命中、未命中及 05 去重。
#[test]
fn final_punch_contact() -> Result<()> {
    use crate::combat::{
        character_hit::receive_initial_character_hit, damage::DamageRules, hit_history::HitHistory,
    };
    use dnf_protocol::peer::HitPacket;
    let a = archive()?;
    let rules = DamageRules::load(&a)?;
    let id = [0x111, 22];
    let key = HitHistory::party_target(id);
    for right in [false, true] {
        let mut local = None;
        for remote in [false, true] {
            let mut p = actor(&a, 2, remote)?;
            p.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            placed(&mut p, true)?;
            enter(&mut p, &[0])?;
            for i in 1..=4 {
                p.runtime.resources.motions.hit_history.objects.insert(key);
                enter(&mut p, &[i, 1])?;
                assert!(
                    !p.runtime
                        .resources
                        .motions
                        .hit_history
                        .objects
                        .contains(&key)
                );
            }
            let x = if right { 460. } else { 340. };
            let mut target = PlayerCharacter::load_job(&a, 1, [x, 230., 0.], 0, 0, 60, 0)?;
            target.runtime.network_identity = Some(id);
            target.runtime.resources.facing = if right {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
            target.update(0, &Default::default(), None)?;
            let boxes = p.runtime.resources.motions.current_attack_boxes();
            let damage = &target
                .runtime
                .resources
                .motions
                .current_frame()
                .unwrap()
                .damage_boxes;
            let contact = crate::collision::intersect_animation_boxes(
                &boxes,
                p.runtime.position(),
                right,
                damage,
                target.runtime.position(),
                !right,
            )
            .context("missing BigBangPunch contact")?;
            let [x, y, z] = contact.origin;
            let [w, d, h] = contact.size;
            let mut hit = HitPacket {
                attacker: OWNER,
                target: id,
                contact_x_bits: x.to_bits(),
                contact_remaining: [y, z, w, d, h].map(|v| v as i16),
                stuck: true,
                random_seed: 123,
            };
            let hp = target.runtime.hp.value;
            assert!(receive_initial_character_hit(&hit, &mut p, &mut target, &rules)?.received);
            assert_eq!(target.runtime.hp.value, hp);
            hit.stuck = false;
            let body = hit.encode_body();
            assert_eq!(local.get_or_insert_with(|| body.clone()), &body);
            assert!(
                receive_initial_character_hit(
                    &HitPacket::decode_body(&body)?,
                    &mut p,
                    &mut target,
                    &rules
                )?
                .received
            );
            assert!(target.runtime.hp.value < hp);
            p.runtime.resources.motions.hit_history.objects.insert(key);
            assert!(enter(&mut p, &[4, 1]).is_err());
            assert!(
                p.runtime
                    .resources
                    .motions
                    .hit_history
                    .objects
                    .contains(&key)
            );
        }
    }
    Ok(())
}
