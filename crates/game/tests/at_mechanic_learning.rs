//! 女神枪手的注册、机械师赠送、NPC、学习与穿戴，始终使用实际项目归档。
use anyhow::{Context, Result};
use dnf_game::{
    character::equipment::EquipmentRules,
    jobs::player::PlayerCharacter,
    skill::{SkillType, learning},
};
use dnf_protocol::{Character, player::EquippedItem, skill::SkillInfo};
use dnf_pvf::{
    Archive, appearance::numbered_paths, character::Document, equipment::Catalog, npc::Npc,
    recipe::CompoundRecipe,
};

/// 读取宽屏归档。Python 另从原始归档对照每条注册及引用的 SKL。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 用真实技能槽和学习条件逐级购买，验证临界等级、前置、技能上限和 SP。
#[test]
fn at_mechanic_teacher() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 5)?;
    let change = &doc.growtypes[&4];
    let grants = change.attributes.skills.as_ref().unwrap();
    let gifts = grants
        .iter()
        .map(|s| (s.skill, s.level))
        .collect::<Vec<_>>();
    assert_eq!(
        gifts,
        [
            (187, 1),
            (183, 5),
            (46, 1),
            (7, 1),
            (12, 1),
            (27, 1),
            (56, 1),
            (91, 1)
        ]
    );
    let awake = change.awakenings[&1].awakening_skills.as_ref().unwrap();
    assert_eq!(awake.len(), 1);
    assert_eq!((awake[0].skill, awake[0].level), (95, 1));
    let mut actor = Character {
        slot: 0,
        name: String::new(),
        job: 5,
        growth: 3,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut offered = Vec::new();
    for (tag, ids) in Npc::load(&a, 17)?.skills {
        if tag.eq_ignore_ascii_case("[at gunner]") {
            offered.extend(ids);
        }
    }
    let mut promoted = Vec::new();
    let mut awakened = Vec::new();
    let mut stolen = Vec::new();
    for id in numbered_paths(&a.read("skill/atgunnerskill.lst")?)?.into_keys() {
        let id = u8::try_from(id)?;
        let t = learning::load(&a, actor.job, id)?;
        let cap = |g| learning::teacher_limit(&t, g).unwrap_or_default();
        let max = cap(0x13);
        if learning::steal_limit(&t, 3).is_some() {
            assert!(learning::steal_offered(&a, 5, id)?);
            assert_eq!(max, 0);
            stolen.push(id);
        } else if id < 169 && max > 0 {
            assert!(offered.contains(&i32::from(id)));
            if cap(3) == 0 {
                awakened.push(id);
            } else if cap(0) == 0 {
                promoted.push(id);
            }
        }
        if id == 42 {
            assert!(learning::steal_offered(&a, 5, id)?);
            for g in [1, 2, 4, 0x11, 0x12, 0x14] {
                assert_eq!(learning::steal_limit(&t, g), Some(5));
                assert_eq!(learning::student_level(&t, g, 0), Some(24));
                assert_eq!(cap(g), 0);
            }
            assert_eq!(learning::student_level(&t, 3, 0), Some(20));
            assert_eq!(learning::steal_limit(&t, 3), None);
        }
        if id >= 169 || (max == 0 && !stolen.contains(&id)) {
            continue;
        }
        if id == 95 || id == 96 {
            assert_eq!(t.learning.growtype_maximum_level, Some([0; 5]));
            assert_eq!(t.learning.skill_fitness_second_growtype, [1]);
            for g in [0, 1, 2, 3, 4, 0x11, 0x12, 0x14, 0x23] {
                actor.growth = g;
                assert_eq!(learning::maximum(&t, id, &actor), Ok(0));
                assert_eq!(cap(g), 0);
            }
        }
        actor.growth = 0x13;
        let mut info = SkillInfo {
            sp: u16::MAX,
            ..Default::default()
        };
        let limit = learning::maximum(&t, id, &actor).unwrap();
        assert_eq!(
            limit,
            learning::steal_limit(&t, actor.growth).unwrap_or(max)
        );
        for (slot, &[other, rank]) in t.learning.pre_required_skill.iter().enumerate() {
            info.skills.push([slot as u8, other as u8, rank as u8]);
        }
        let mut purchased = 0;
        for old in 0..limit as u8 {
            let need = learning::student_level(&t, actor.growth, old).unwrap() as u8;
            let price = learning::price(&t, &actor, old).unwrap();
            if need > 60 {
                break;
            }
            if need > 0 {
                actor.level = need - 1;
                assert_eq!(learning::prepare(&t, id, &actor, &info), Err(1250));
            }
            actor.level = need;
            if old == 0 && !info.skills.is_empty() {
                info.skills[0][2] -= 1;
                assert_eq!(learning::prepare(&t, id, &actor, &info), Err(13060));
                info.skills[0][2] += 1;
            }
            if price > 0 {
                let saved = info.sp;
                info.sp = price - 1;
                assert_eq!(learning::prepare(&t, id, &actor, &info), Err(770));
                info.sp = saved;
            }
            let next = learning::prepare(&t, id, &actor, &info).unwrap();
            assert_eq!((next.sp, next.level), (info.sp - price, old + 1));
            if old == 0 {
                assert_eq!(next.slot < 6, t.skill_type == SkillType::Active);
                info.skills.push([next.slot, id, next.level]);
            } else {
                let row = info.skills.last_mut().unwrap();
                assert_eq!(row[0], next.slot);
                row[2] = next.level;
            }
            info.sp = next.sp;
            purchased += 1;
        }
        actor.level = 60;
        assert_eq!(learning::prepare(&t, id, &actor, &info), Err(1250));
        println!(
            "at_mechanic_row {id} {limit} {purchased} {}",
            u16::MAX - info.sp
        );
    }
    assert_eq!(
        promoted,
        [28, 29, 42, 43, 46, 50, 59, 63, 79, 80, 81, 83, 91]
    );
    assert_eq!(awakened, [95, 96]);
    assert_eq!(stolen, [2, 11, 40]);
    Ok(())
}

/// 共用相同原指令的 79、40 仍有独立封印与两个方向的记录，96 仅注册一份。
#[test]
fn at_mechanic_command_registration() -> Result<()> {
    let a = archive()?;
    let mut p = PlayerCharacter::load_job(&a, 5, [0.; 3], 1, 0, 60, 3)?;
    p.install_skills(&a, &[[79, 3], [80, 5], [81, 7], [95, 1], [96, 1]])?;
    let original = p.runtime.skills.skills[&79]
        .command_bindings
        .commands
        .clone();
    assert_eq!(original.len(), 2);
    p.install_skills(&a, &[[79, 3], [80, 5], [81, 7], [95, 1], [96, 1], [40, 1]])?;
    let r = &mut p.runtime;
    let extra = r.skills.skills[&40].command_bindings.commands.clone();
    assert_eq!(extra.len(), 2);
    assert_eq!(original, r.skills.skills[&79].command_bindings.commands);
    for (&a, &b) in original.iter().zip(&extra) {
        assert_ne!(a, b);
        assert_eq!(r.checker.commands[a].units, r.checker.commands[b].units);
    }
    for id in [79, 40] {
        r.skills
            .skills
            .get_mut(&id)
            .unwrap()
            .set_enabled_for_state(true, &mut r.checker)?;
    }
    // 注册顺序相同的两组镜像都按首个启用句柄触发，同帧不能再触发另一招。
    let replay = |r: &dnf_game::character::runtime::CharacterRuntime, first: bool| -> Result<()> {
        for (&a, &b) in original.iter().zip(&extra) {
            let mut checker = r.checker.clone();
            let units = checker.commands[a].units.clone();
            for (index, unit) in units.into_iter().enumerate() {
                let now = index as i32 * 40;
                checker.update(now, &Default::default())?;
                checker.update(now + 20, &unit.keys.into_iter().collect())?;
            }
            let states = [checker.commands[a].state, checker.commands[b].state];
            assert_eq!(states, if first { [1, 0] } else { [0, 1] });
        }
        Ok(())
    };
    replay(r, true)?;
    for blocked in [true, false] {
        r.skills
            .skills
            .get_mut(&79)
            .unwrap()
            .set_command_blocked(blocked, &mut r.checker)?;
        replay(r, !blocked)?;
    }
    r.skills
        .skills
        .get_mut(&40)
        .unwrap()
        .set_command_blocked(true, &mut r.checker)?;
    replay(r, true)?;
    assert!(extra.iter().all(|&i| !r.checker.commands[i].enabled));
    assert!(original.iter().all(|&i| r.checker.commands[i].enabled));
    assert!(r.skills.skills[&95].command_bindings.commands.is_empty());
    let g0 = &r.skills.skills[&96];
    assert_eq!(g0.command_bindings.commands.len(), 1);
    assert_eq!(g0.data.league_ban, 1);
    assert_eq!(
        g0.consume_items(1, g0.data.maximum_level, None)?,
        [(3037, 5)]
    );
    assert!(g0.mp_cost(7, None)? > g0.mp_cost(1, None)?);
    Ok(())
}

/// 用布甲上衣重算穿戴属性。91 在两项都学时独占，未学时回到 187，183 不参与战斗投影。
#[test]
fn at_mechanic_cloth_and_recipes() -> Result<()> {
    let a = archive()?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let mut p = PlayerCharacter::load_job(&a, 5, [0.; 3], 1, 0, 60, 3)?;
    let coat = EquippedItem {
        slot: 11,
        id: 10000,
        durability: 28,
        additional: 0,
        attribute: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let mut worn = rules.collect(&a, &catalog, 5, &[coat])?;
    let mut stats = |skills: &[[u8; 2]], adjust: bool| -> Result<_> {
        p.install_skills(&a, skills)?;
        if adjust {
            p.runtime
                .skills
                .skills
                .get_mut(&91)
                .unwrap()
                .data
                .static_data[4] += 100;
        }
        worn.refresh_mastery(&mut p)?;
        let mut out = p.runtime.attributes.clone();
        worn.apply(&mut out)?;
        Ok([
            out.integer("[magical attack]")?,
            out.integer("[magical defense]")?,
            out.integer("[cast speed]")?,
        ])
    };
    let base = stats(&[], false)?;
    assert_eq!(stats(&[[183, 5]], false)?, base);
    let common = stats(&[[187, 1]], false)?;
    let job = stats(&[[91, 1]], false)?;
    let both = [[187, 1], [91, 1], [183, 5]];
    assert_eq!(stats(&both, false)?, job);
    assert!(job[0] > common[0] && common[0] > base[0]);
    assert!(job[1] > common[1] && common[2] > base[2]);
    assert_eq!(stats(&both, true)?[0] - job[0], 30);
    let mut ordinary = 0;
    let mut extended = 0;
    let mut required = std::collections::BTreeMap::new();
    for &id in catalog.1.stackables.keys() {
        let fields = catalog
            .item_info(&a, id)
            .with_context(|| format!("STK {id}"))?;
        if CompoundRecipe::parse(&fields).is_ok() {
            ordinary += 1;
        }
        if let Ok(plan) = CompoundRecipe::expert(&fields) {
            extended += 1;
            for (skill, _) in plan.skills {
                assert_ne!(skill, 183, "STK {id}");
                *required.entry(skill).or_insert(0) += 1;
            }
        }
    }
    assert!(ordinary > 0 && extended >= ordinary && !required.is_empty());
    println!(
        "at_mechanic_recipes {} {ordinary} {extended} {required:?}",
        catalog.1.stackables.len()
    );
    Ok(())
}

/// 女机械真实按键在同指令下按安装先后和封印切换。只检查公共冷却，没有替目标强制写动作。
#[test]
fn at_mechanic_command_runtime() -> Result<()> {
    use dnf_game::{character::input::LogicalKey, input::BindingInputContext};
    let a = archive()?;
    for (prior, sealed, expect) in [
        (Some(79u8), None, 79),
        (Some(40), None, 40),
        (None, Some(40), 79),
        (None, Some(79), 40),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 5, [500., 300., 0.], 0, 0, 60, 3)?;
        if let Some(id) = prior {
            p.install_skills(&a, &[[id, 1]])?;
        }
        p.install_skills(&a, &[[79, 1], [40, 1]])?;
        if let Some(block) = sealed {
            let r = &mut p.runtime;
            r.skills
                .skills
                .get_mut(&block)
                .unwrap()
                .set_command_blocked(true, &mut r.checker)?;
        }
        p.update(0, &Default::default(), None)?;
        let mut input = BindingInputContext::default();
        for (i, key) in [LogicalKey::Left, LogicalKey::Right, LogicalKey::Skill]
            .into_iter()
            .enumerate()
        {
            for j in 0..2 {
                let now = 20 + 40 * i as i32 + 20 * j;
                let b = &mut p.skill_environment.bindings;
                input.primary.set_key(b.keys[&(key as i32)].key, j == 0);
                let held = b.sample(&mut input, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                p.objects.advance(now, p.runtime.position(), true)?;
            }
        }
        let timers = [79, 40].map(|id| p.runtime.skills.skills[&id].remaining_cool_time(120));
        assert_eq!(
            p.runtime.casting.map(|c| c.skill),
            (expect == 79).then_some(79)
        );
        assert_eq!(timers.map(|t| t > 0), [expect == 79, expect == 40]);
    }
    Ok(())
}
