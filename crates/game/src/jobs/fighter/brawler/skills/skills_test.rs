//! 使用本地职业脚本、同一角色连续换装、公共输入状态与真实运动块。
use super::*;
use crate::jobs::player::PlayerCharacter;
use crate::{
    action::{Candidate, Key, Kind},
    attack::AttackInfo,
    character::{StateRequest, equipment::EquipmentRules, state::CharacterState},
    combat::character_hit::HitCharacter,
    random::SeededRandom,
};
use dnf_protocol::{
    avatar::Cell,
    inventory::Item,
    peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket},
    player::EquippedItem,
};
use dnf_pvf::{character::Document, equipment::Catalog};
const ME: [u16; 2] = [0x111, 7];

/// 读取客户端实际加载的脚本归档。
fn pvf() -> Result<Archive> {
    crate::test_archive()
}

/// 装载三号转职，觉醒和普通技能使用同一运行时角色。
fn actor(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    p.install_skills(
        a,
        &[
            [12, 1],
            [13, 5],
            [25, 1],
            [32, 1],
            [33, 1],
            [38, 1],
            [43, 1],
            [44, 1],
            [45, 1],
            [65, 1],
            [73, 1],
        ],
    )?;
    p.runtime.network_identity = Some(ME);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(ME, remote, [].into());
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 模拟 05 先入施法再进入下一动作。只有成功返回站立才完成增益。
fn cast(p: &mut PlayerCharacter, id: i32, end: CharacterState) -> Result<()> {
    for (state, arguments) in [(CharacterState::Buff, vec![id]), (end, vec![])] {
        p.receive_state(&StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 从原技能键绑定进入公共按键检查器，出站再经本机通知入口。
fn key(p: &mut PlayerCharacter, t: i32, k: i32, pressed: bool) -> Result<()> {
    let mut input = crate::input::BindingInputContext::default();
    input.primary.set_key(k, pressed);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut input, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}

/// 使用 92B830 的既有生成器寻找临界值，不改技能概率。
fn next_roll(p: &mut PlayerCharacter, n: u32) {
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = (0..)
        .find(|&seed| SeededRandom { seed }.next_value() % 1000 == n)
        .unwrap();
}

/// 将 Python 直接读取的原始 SKL 成长列交给正式老师和偷学规则复核，不靠命名决定技能类别。
#[test]
fn fighter_brawler_learning_and_heavy() -> Result<()> {
    use crate::skill::learning;
    let a = pvf()?;
    // apply_tree 先读初始表，再用第 4 组的同号技能覆盖。觉醒只合并第一阶段赠送技能。
    let (_, chr) = Document::for_job(&a, 1)?;
    let grow = &chr.growtypes[&4];
    let granted = grow
        .attributes
        .skills
        .as_ref()
        .unwrap()
        .iter()
        .map(|s| (s.skill, s.level))
        .collect::<Vec<_>>();
    assert_eq!(
        granted,
        [
            (73, 1),
            (32, 1),
            (33, 1),
            (182, 5),
            (12, 1),
            (13, 1),
            (17, 1),
            (9, 1)
        ]
    );
    let awaken = grow.awakenings[&1].awakening_skills.as_ref().unwrap();
    assert_eq!(awaken.len(), 1);
    assert_eq!((awaken[0].skill, awaken[0].level), (65, 1));
    let matrix: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../../../docs/pvf-script/evidence/fighter-brawler.json"
    ))?;
    let mut learned = vec![];
    for row in matrix["skills"].as_array().unwrap() {
        let id = row["id"].as_u64().unwrap() as u8;
        let data = learning::load(&a, 1, id)?;
        let cap = row["cap"].as_i64().unwrap() as i32;
        let awake = row["awake"].as_i64().unwrap() as i32;
        let regular = learning::teacher_limit(&data, 3).unwrap_or_default();
        let advanced = learning::teacher_limit(&data, 0x13).unwrap_or_default();
        if row["group"] == "偷师候选" {
            assert!(learning::steal_offered(&a, 1, id)?);
            assert_eq!(learning::steal_limit(&data, 3), Some(cap));
            assert_eq!((regular, advanced), (0, 0));
        } else {
            assert_eq!((regular, advanced), (cap, cap.max(awake)), "skill {id}");
            assert!(learning::steal_limit(&data, 3).is_none());
        }
        if matches!(row["group"].as_str(), Some("本职" | "共享" | "觉醒")) && id != 73 {
            learned.push([id, 1]);
        }
    }
    assert_eq!(learned.len(), 36);
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let coat = EquippedItem {
        slot: 11,
        id: 11202,
        durability: 40,
        additional: 0,
        attribute: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let mut armor = rules.collect(&a, &catalog, 1, &[coat])?;
    let mut p = actor(&a, false)?;
    let mut read = |skills: &[[u8; 2]]| -> Result<_> {
        p.install_skills(&a, skills)?;
        for &[id, rank] in skills {
            assert_eq!(
                p.runtime.skills.skills[&i32::from(id)].level,
                i32::from(rank)
            );
        }
        armor.refresh_mastery(&mut p)?;
        let mut stats = p.runtime.attributes.clone();
        armor.apply(&mut stats)?;
        Ok([
            stats.integer("[physical attack]")?,
            stats.integer("[magical attack]")?,
            stats.integer("[cast speed]")?,
        ])
    };
    let old = read(&learned)?;
    learned.push([73, 1]);
    let full = read(&learned)?;
    assert_eq!([full[0] - old[0], full[1] - old[1]], [7, 9]);
    assert!(full[2] > old[2]);
    assert_eq!(read(&learned[..36])?, old);
    Ok(())
}

/// 涂毒、双重投掷、挑衅的快捷栏与连续方向指令都必须消耗 MP 并进入冷却。
#[test]
fn fighter_brawler_command_and_cooldown() -> Result<()> {
    let a = pvf()?;
    for (id, dir) in [(POISON, 3), (DOUBLE_THROW, 0), (TAUNT, 1)] {
        for command in [false, true] {
            let mut p = actor(&a, false)?;
            let before = p.usage.mp.value;
            if command {
                for (n, k) in [dir, dir, 8].into_iter().enumerate() {
                    let physical = p.skill_environment.bindings.keys[&k].key;
                    key(&mut p, 10 + 20 * n as i32, physical, true)?;
                    key(&mut p, 20 + 20 * n as i32, physical, false)?;
                }
            } else {
                p.runtime.skill_input.entries[0] = Some(id);
                let k = p.skill_environment.bindings.shortcuts[0];
                key(&mut p, 10, k, true)?;
            }
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Buff,
                "{id} command {command}"
            );
            assert!(p.usage.mp.value < before && p.runtime.skills.skills[&id].isInCoolTime(100));
            for now in (80..1500).step_by(20) {
                key(&mut p, now, 0, false)?;
            }
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            if id == TAUNT {
                // apply_local_notifications 已取走待发 1A，留下本场本次待分配的目标表。
                let t = p
                    .runtime
                    .common_skills
                    .taunt
                    .as_ref()
                    .context("missing taunt")?;
                assert_eq!((t.source, t.duration), (ME, 10000));
            } else {
                assert!(p.runtime.common_skills.active(id));
            }
        }
    }
    Ok(())
}

/// 6D9240 先消耗念气波，命中自晕的临界值不再进入念气波准备段。
#[test]
fn fighter_brawler_overstrain_after_use() -> Result<()> {
    let a = pvf()?;
    for (roll, level) in [(9, 18), (9, 60), (10, 60)] {
        let mut p = actor(&a, false)?;
        p.runtime.level = level;
        next_roll(&mut p, roll);
        let before = p.usage.mp.value;
        p.runtime.skill_input.entries[0] = Some(12);
        let k = p.skill_environment.bindings.shortcuts[0];
        key(&mut p, 10, k, true)?;
        assert!(p.usage.mp.value < before && p.runtime.skills.skills[&12].isInCoolTime(100));
        let out = &p.runtime.resources.statuses.outgoing;
        assert_eq!(out.len(), usize::from(roll == 9));
        if roll == 9 {
            let status = &out[0];
            assert_eq!(
                (status.status, status.target, status.source),
                (3, ME, Some(ME))
            );
            // 52480C 对一级眩晕计算等级差。在 60 级时持续为零，仍发送 0E。
            assert_eq!(status.duration, if level == 18 { 141 } else { 0 });
        }
        assert_eq!(
            p.runtime.has_active_status(ActiveStatus::Stun),
            roll == 9 && level == 18
        );
        assert_eq!(
            p.runtime.action.state == CharacterState::Casting,
            roll == 10
        );
    }
    Ok(())
}

/// 不允许动作中断时抢挂涂毒。角色 ATK 可不应用武器，同名毒不占用原槽，满槽时覆盖第三槽。
#[test]
fn fighter_brawler_poison_slots_and_modes() -> Result<()> {
    let a = pvf()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for arena in [false, true] {
        let mut p = actor(&a, false)?;
        if arena {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        cast(&mut p, POISON, CharacterState::Running)?;
        assert!(p.runtime.resources.status_enchantment.is_none());
        cast(&mut p, POISON, CharacterState::Standing)?;
        let r = &mut p.runtime;
        let duration = if arena { 20000 } else { 60000 };
        assert_eq!(
            r.resources.status_enchantment.as_ref().unwrap().duration,
            duration
        );
        for (slots, expected) in [
            ([18, 18, 18], 0),
            ([2, 18, 18], 1),
            ([2, 11, 18], 2),
            ([2, 11, 1], 2),
        ] {
            let mut atk = AttackInfo::default();
            atk.weapon_damage_apply = false;
            for (s, id) in atk.active_status.iter_mut().zip(slots) {
                s.status = id;
            }
            r.resources.install_attack(Some(&atk));
            let v = &r.resources.motions.attack.active_status[expected];
            assert_eq!(
                (v.status, v.probability, v.level, v.duration),
                (2, 100., 23, 500)
            );
            // 562760 模式十三在决斗场按最高可学等级和实际等级折算被动第六列。
            assert_eq!(
                r.skills.skills[&65].attack_percent(5, None),
                if arena { 8 } else { 2 }
            );
            assert_eq!(v.parameters, [if arena { 56 } else { 53 }]);
        }
        r.resources.install_attack(None);
        assert!(
            r.resources
                .motions
                .attack
                .active_status
                .iter()
                .all(|s| s.status != 2)
        );
        p.leave_room_objects(40)?;
        p.place_in_scene(2, 40, [200, 180])?;
        assert!(p.runtime.resources.status_enchantment.is_some());
        p.update(duration, &Default::default(), None)?;
        assert!(p.runtime.resources.status_enchantment.is_none());
        assert!(
            p.runtime
                .resources
                .weapon_colors
                .iter()
                .all(|e| e.skill != POISON)
        );
    }
    Ok(())
}

/// 5B7510 写入的第二条毒仍逐槽走 4C0150。驱散和换房不会撤走已登记在受体的独立计时。
#[test]
fn fighter_brawler_poison_hit_and_dispel() -> Result<()> {
    use crate::character::active_status::ActiveStatusSource;
    let a = pvf()?;
    let mut p = actor(&a, false)?;
    cast(&mut p, POISON, CharacterState::Standing)?;
    let r = &mut p.runtime;
    let mut atk = AttackInfo::default();
    let mut first = r
        .resources
        .status_enchantment
        .as_ref()
        .unwrap()
        .status
        .clone();
    first.duration *= 2;
    atk.active_status[0] = first;
    r.resources.install_attack(Some(&atk));
    let source = ActiveStatusSource::character(r)?;
    let mut q = PlayerCharacter::load_job(&a, 1, [420., 230., 0.], 0, 0, 23, 0)?;
    let mut remote = PlayerCharacter::load_job(&a, 1, [420., 230., 0.], 0, 0, 23, 0)?;
    let victim = [ME[0], 8];
    for (t, controls) in [(&mut q, true), (&mut remote, false)] {
        t.runtime.network_identity = Some(victim);
        t.runtime.controlling = controls;
        t.runtime.physics.locally_controlled = controls;
        t.update(0, &Default::default(), None)?;
        t.runtime
            .apply_attack_statuses(&r.resources.motions.attack, source)?;
    }
    let sent = &q.runtime.resources.statuses.outgoing;
    assert_eq!(sent.len(), 2);
    for packet in sent {
        assert_eq!(
            (packet.status, packet.target, packet.source),
            (2, victim, Some(ME))
        );
        assert!(remote.runtime.receive_active_status(packet, source)?);
    }
    assert!(remote.runtime.resources.statuses.outgoing.is_empty());
    let poison = ActiveStatus::Poison;
    for t in [&q, &remote] {
        let v = &t.runtime.resources.statuses.get(poison).instances;
        assert_eq!(v.len(), 2);
        // 4BFA97 先乘一百再乘单精度百分之一，向零截断后才发送。与 EXE 片段回放一致。
        assert_eq!((v[0].duration, v[1].duration), (999, 499));
        assert!(
            v.iter()
                .all(|v| v.source.identity == Some(ME) && v.parameters == [53])
        );
    }
    // 驱散后若同帧收到下一次攻击的 05，也不能继续给新安装的攻击副本附毒。
    p.disenchant()?;
    assert!(p.runtime.resources.status_enchantment.is_none());
    assert!(
        p.runtime
            .resources
            .weapon_colors
            .iter()
            .all(|e| e.skill != POISON)
    );
    p.runtime.resources.install_attack(Some(&atk));
    assert_eq!(
        p.runtime.resources.motions.attack.active_status[1].status,
        18
    );
    p.leave_room_objects(10)?;
    let hp = q.runtime.hp.value;
    for now in (10..=1100).step_by(10) {
        q.update(now, &Default::default(), None)?;
        if now == 600 {
            assert_eq!(q.runtime.resources.statuses.get(poison).instances.len(), 1);
            assert!(q.runtime.hp.value < hp);
        }
    }
    assert!(!q.runtime.has_active_status(poison));
    Ok(())
}

/// 6D8B80 的 13 / 25 在普攻中单独决定能否抛沙，强制擒月炎不能代替。
#[test]
fn fighter_brawler_cancel_sand() -> Result<()> {
    let a = pvf()?;
    for passive in [25, 48] {
        let mut p = actor(&a, false)?;
        p.install_skills(&a, &[[3, 5], [13, 5], [passive, 1]])?;
        p.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0],
            priority: 1,
            sent: false,
        })?;
        assert_eq!(
            p.runtime.skills.skills[&13].enabled_for_state,
            passive == 25
        );
        assert_eq!(p.runtime.skills.skills[&3].enabled_for_state, passive == 48);
    }
    Ok(())
}

/// 仅用装备投影检查拳套分支，不授予拳套使用资格。技能存续中切换武器再卸装，检查精通和抗性。
#[test]
fn fighter_brawler_requip_claw_and_enchant() -> Result<()> {
    let a = pvf()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, chr) = Document::for_job(&a, 1)?;
    let mut p = actor(&a, false)?;
    cast(&mut p, POISON, CharacterState::Standing)?;
    let base = p.runtime.attributes.clone();
    for (id, durability) in [
        (0, 1),
        (29001, 1),
        (29300, 1),
        (29600, 1),
        (29600, 0),
        (29900, 1),
        (30200, 1),
        (0, 1),
    ] {
        if id != 0 {
            let instance = dnf_protocol::inventory::Item {
                id,
                durability,
                ..Default::default()
            };
            assert_eq!(
                crate::inventory::meets_item_requirements(
                    &catalog,
                    &instance,
                    1,
                    p.runtime.level.try_into()?,
                    p.runtime.movement.pause_kind,
                    p.skill_environment.tower_consumables_only,
                    false,
                    |skill| p.runtime.skills.skills.get(&skill).map(|s| s.level)
                )?,
                id != 30200 && durability > 0,
                "街霸穿戴许可 {id}/{durability}"
            );
        }
        let w = EquippedItem {
            slot: 9,
            id,
            durability,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut eq = rules.collect(
            &a,
            &catalog,
            1,
            if id == 0 {
                &[]
            } else {
                std::slice::from_ref(&w)
            },
        )?;
        p.change_weapon(&a, &chr, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_attacks(&mut p.runtime.resources);
        let mut stats = base.clone();
        eq.apply(&mut stats)?;
        assert_eq!(
            stats.integer("[poison resistance]")? - base.integer("[poison resistance]")?,
            130
        );
        p.apply_growth_attributes(stats)?;
        for weapon_damage_apply in [true, false] {
            let mut atk = AttackInfo::default();
            atk.weapon_damage_apply = weapon_damage_apply;
            p.runtime.resources.install_attack(Some(&atk));
            let slots = &p.runtime.resources.motions.attack.active_status;
            let bleed = slots.iter().find(|s| s.status == 11);
            assert_eq!(
                bleed.is_some(),
                weapon_damage_apply && id == 29600 && durability > 0,
                "weapon {id}/{durability}"
            );
            if let Some(v) = bleed {
                assert_eq!(
                    (v.probability, v.level, v.duration, v.parameters.as_slice()),
                    (10., 28, 1000, &[86][..])
                );
            }
            assert_eq!(slots.iter().filter(|s| s.status == 2).count(), 1);
            if id == 29600 && durability > 0 && weapon_damage_apply {
                // 5C12C3 对已有出血叠加前三项，覆盖参数。第三个槽已满时由 5B7510 覆写。
                atk.active_status[0] = AttackActiveStatus {
                    status: 11,
                    probability: 15.,
                    level: 2,
                    duration: 500,
                    parameters: vec![1],
                };
                atk.active_status[1].status = 3;
                atk.active_status[2].status = 1;
                p.runtime.resources.install_attack(Some(&atk));
                let slots = &p.runtime.resources.motions.attack.active_status;
                let first = &slots[0];
                assert_eq!(
                    (
                        first.status,
                        first.probability,
                        first.level,
                        first.duration,
                        first.parameters.as_slice()
                    ),
                    (11, 25., 30, 1500, &[86][..])
                );
                assert_eq!((slots[1].status, slots[2].status), (3, 2));
                atk.active_status[0].status = 6;
                p.runtime.resources.install_attack(Some(&atk));
                assert_eq!(
                    p.runtime
                        .resources
                        .motions
                        .attack
                        .active_status
                        .each_ref()
                        .map(|v| v.status),
                    [6, 3, 2]
                );
            }
        }
    }
    Ok(())
}

/// 逐个降低一个前置的等级。含两个前置的技能必须同时具备，未觉醒也不能提前购买 64。
#[test]
fn fighter_brawler_prerequisites() -> Result<()> {
    use crate::skill::learning::{load, prepare};
    use dnf_protocol::{Character, skill::SkillInfo};
    let a = pvf()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 1,
        growth: 0x13,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for (id, parents) in [
        (14, vec![[2, 1]]),
        (25, vec![[13, 5]]),
        (48, vec![[3, 5]]),
        (52, vec![[13, 5]]),
        (61, vec![[60, 5]]),
        (64, vec![[3, 5], [38, 5]]),
        (74, vec![[14, 5]]),
        (76, vec![[14, 5], [38, 5]]),
        (77, vec![[75, 5], [60, 5]]),
        (96, vec![[75, 5]]),
    ] {
        let s = load(&a, 1, id)?;
        let mut info = SkillInfo {
            sp: 1000,
            ..Default::default()
        };
        for [parent, level] in parents {
            info.skills.push([info.skills.len() as u8, parent, level]);
        }
        for i in 0..info.skills.len() {
            info.skills[i][2] -= 1;
            assert_eq!(prepare(&s, id, &c, &info).unwrap_err(), 13060, "skill {id}");
            info.skills[i][2] += 1;
        }
        let bought = prepare(&s, id, &c, &info).unwrap();
        assert_eq!((bought.id, bought.level), (id, 1));
        assert!(bought.sp < info.sp);
        if id == 64 {
            c.growth = 3;
            assert_eq!(prepare(&s, id, &c, &info).unwrap_err(), 1250);
            c.growth = 0x13;
        }
    }
    Ok(())
}

/// 5631F0 与 563460 分别取物理或魔法列。未声明武器效果的七招不继承武器倍率。
#[test]
fn fighter_brawler_weapon_costs() -> Result<()> {
    let a = pvf()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, chr) = Document::for_job(&a, 1)?;
    let mut p = actor(&a, false)?;
    let base = p.runtime.attributes.clone();
    let skills = [
        (3, 20, 5500),
        (14, 27, 15000),
        (38, 25, 60000),
        (43, 24, 30000),
        (44, 20, 30000),
        (52, 50, 20000),
        (60, 20, 6000),
        (64, 300, 120000),
        (75, 17, 12000),
        (76, 60, 20000),
        (77, 140, 45000),
    ];
    let learned = skills.map(|(id, _, _)| [id as u8, 1]);
    for (id, sub) in [
        (0, 0),
        (29001, 0),
        (29300, 1),
        (29600, 2),
        (29900, 5),
        (30200, 3),
        (0, 0),
    ] {
        let w = EquippedItem {
            slot: 9,
            id,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut eq = rules.collect(
            &a,
            &catalog,
            1,
            if id == 0 {
                &[]
            } else {
                std::slice::from_ref(&w)
            },
        )?;
        p.change_weapon(&a, &chr, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &learned, &eq.common.skills)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_wear(&mut p.runtime, &chr)?;
        let mut stats = base.clone();
        eq.apply(&mut stats)?;
        p.apply_growth_attributes(stats)?;
        assert_eq!(p.getWeaponSubType() as usize, sub);
        // 58B5DD 在实际穿脱后读取与跳跃共用的去武器攻速。保留上面的真实装备数据。
        let disk = Cell { slot: 3, id: 6001 };
        let projectile = catalog.1.stackables[&disk.id]
            .projectile
            .as_deref()
            .unwrap();
        let rate = p.runtime.attributes.attack_speed_without_weapon()?;
        assert!(p.prepare_throw(&a, disk, projectile)?);
        assert_eq!(
            &p.runtime.pending_request().unwrap().arguments[8..],
            &[rate, rate]
        );
        p.apply_local_notifications()?;
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        assert!(p.release_throw().is_none());
        let params = chr.weapon_skill_info.as_ref().unwrap()[sub]
            .parameters
            .map(|v| v as f32);
        for (skill, mp, cd) in skills {
            let s = &p.runtime.skills.skills[&skill];
            let [m, c] = match skill {
                3 | 14 | 60 => [params[0], params[1]],
                76 => [params[2], params[3]],
                _ => [1., 1.],
            };
            let expected = (
                (f64::from(mp) * f64::from(m)) as i32,
                (f64::from(cd) * f64::from(c)) as i32,
            );
            let mut owner = p.skill_environment.owner();
            let actual = (
                s.mp_cost(-1, Some(&mut owner))?,
                s.cool_time(-1, Some(&mut owner))?,
            );
            assert_eq!(actual, expected, "EQU {id} SKL {skill}");
        }
    }
    Ok(())
}

/// 29689 同时提升 45 和 38 各两级。换装后精通随装重算，已附加的毒保存本次发动参数。
#[test]
fn fighter_brawler_equipment_levels() -> Result<()> {
    let a = pvf()?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, chr) = Document::for_job(&a, 1)?;
    let mut p = actor(&a, false)?;
    let weapon = EquippedItem {
        slot: 9,
        id: 29689,
        durability: 39,
        additional: 0,
        attribute: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let levels = [[38, 1], [45, 1], [65, 1]];
    for equipped in [true, false] {
        let items = if equipped {
            std::slice::from_ref(&weapon)
        } else {
            &[]
        };
        let mut eq = rules.collect(&a, &catalog, 1, items)?;
        p.change_weapon(&a, &chr, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &levels, &eq.common.skills)?;
        eq.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_attacks(&mut p.runtime.resources);
        for id in [38, 45] {
            let skill = &p.runtime.skills.skills[&id];
            assert_eq!(skill.levels().learned_level, 1);
            assert_eq!(skill.level, if equipped { 3 } else { 1 });
        }
        if equipped {
            cast(&mut p, POISON, CharacterState::Standing)?;
        }
        let atk = AttackInfo {
            weapon_damage_apply: true,
            ..Default::default()
        };
        p.runtime.resources.install_attack(Some(&atk));
        let slots = &p.runtime.resources.motions.attack.active_status;
        let poison = slots.iter().find(|v| v.status == 2).context("缺少涂毒")?;
        assert_eq!(
            (poison.level, poison.parameters.as_slice()),
            (29, &[82][..])
        );
        let bleed = slots.iter().find(|v| v.status == 11);
        assert_eq!(bleed.is_some(), equipped);
        if let Some(v) = bleed {
            assert_eq!((v.level, v.parameters.as_slice()), (34, &[134][..]));
        }
    }
    cast(&mut p, POISON, CharacterState::Standing)?;
    let state = &p
        .runtime
        .resources
        .status_enchantment
        .as_ref()
        .unwrap()
        .status;
    assert_eq!((state.level, state.parameters.as_slice()), (23, &[53][..]));
    Ok(())
}

/// 6F9057 按直径的一半选敌。观察端接受空缺目标而不重新选取，同一目标表不得回放两次。
#[test]
fn fighter_brawler_provocation_targets() -> Result<()> {
    let a = pvf()?;
    let mut p = actor(&a, false)?;
    let mut q = actor(&a, true)?;
    let scene: Arc<[Candidate]> = [(7, 1, 400), (8, 2, 600), (9, 2, 601), (10, 1, 401)]
        .map(|(id, team, x)| Candidate {
            kind: Kind::Character(1),
            key: Key::Character([ME[0], id]),
            network: Some([ME[0], id]),
            right: true,
            position: [x, 230, 0],
            team: Some(team),
            level: 60,
            alive: true,
            hp: Some(100),
            max: Some(100),
            mp: None,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        })
        .into();
    for actor in [&mut p, &mut q] {
        actor
            .objects
            .install_scene(ME, !actor.runtime.controlling, scene.clone());
        cast(actor, TAUNT, CharacterState::Standing)?;
        assert_eq!(actor.objects.effects.len(), 3);
    }
    let msg = p
        .runtime
        .common_skills
        .area_packet
        .take()
        .unwrap()
        .message()?;
    let packet = SkillTargetPacket::decode_body(&msg.body)?;
    assert_eq!(packet.targets, [[ME[0], 8]]);
    for id in [8, 10, 7] {
        let mut bad = packet.clone();
        bad.targets.push([ME[0], id]);
        assert!(!q.receive_skill_targets(bad)?);
    }
    // 9 已在接收席半径外，11 已离场。先后顺序来自报文，不能重新按场景排序。
    let mut received = packet.clone();
    received.targets = vec![[ME[0], 9], [ME[0], 11], [ME[0], 8]];
    assert!(q.receive_skill_targets(received)?);
    assert!(!q.receive_skill_targets(packet)?);
    let t = q.runtime.common_skills.taunt.as_ref().unwrap();
    assert_eq!(t.targets, [[ME[0], 9], [ME[0], 8]]);
    assert_eq!(
        (
            t.penalty.kind,
            t.penalty.value,
            t.resistance.kind,
            t.resistance.value,
            t.duration
        ),
        (33, 30., 26, -3., 10000)
    );
    // 6E2B57 分类八只允许一份，5CD190 本身不向 5B5FC0 登记属性。
    let mut target = actor(&a, false)?;
    target.runtime.network_identity = Some([ME[0], 8]);
    t.apply_character(&mut target.runtime, &mut target.objects)?;
    t.apply_character(&mut target.runtime, &mut target.objects)?;
    let r = &mut target.runtime;
    assert_eq!(r.common_skills.changes().filter(|c| c.kind == 33).count(), 1);
    assert_eq!(r.status_changes(0).count(), 0);
    assert!(r.common_skills.remove_one_dispellable(&mut r.resources.enchantments));
    assert!(!r.common_skills.has_dispellable());
    assert!(r.common_skills.changes().all(|c| c.kind != 33));
    Ok(())
}

/// 4EF0DC 在施法时只上报一次。十级的真实冷却超过低十六位，频道据已学表复算。
#[test]
fn fighter_brawler_double_throw_report() -> Result<()> {
    use crate::character::player_skill_environment::PlayerSkillOutput;
    use dnf_protocol::skill::UseSkill;
    let a = pvf()?;
    for (level, cd) in [(1, 30000), (10, 75000)] {
        let mut p = actor(&a, false)?;
        p.install_skills(&a, &[[43, level]])?;
        p.runtime.skill_input.entries[0] = Some(DOUBLE_THROW);
        let mut input = crate::input::BindingInputContext::default();
        input
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(10, &held, None)?;
        let reports: Vec<_> = p
            .skill_environment
            .outputs
            .iter()
            .filter_map(|o| {
                if let PlayerSkillOutput::Channel(r) = o {
                    Some(*r)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(reports.len(), 1);
        let r = UseSkill::parse(&reports[0].body())?;
        assert_eq!((r.skill, r.cool_time), (43, cd as u16));
        assert!(r.random <= 0x7fff);
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, CharacterState::Buff);
        assert!(!p.runtime.common_skills.active(DOUBLE_THROW));
        assert!(p.runtime.skills.skills[&DOUBLE_THROW].isInCoolTime(10 + cd - 1));
        assert!(!p.runtime.skills.skills[&DOUBLE_THROW].isInCoolTime(10 + cd));
    }
    Ok(())
}

/// 从真实飞盘准备动作推进经过出手帧，末件没有第二次，二次投掷不递归。
#[test]
fn fighter_brawler_double_throw_inventory() -> Result<()> {
    let a = pvf()?;
    let catalog = Catalog::load_runtime(&a)?;
    let cell = Cell { slot: 3, id: 6001 };
    let item = catalog.1.stackables[&cell.id]
        .projectile
        .as_deref()
        .unwrap();
    assert_eq!(item.style, 1);
    for (buff, amount, n) in [(false, 2, 1), (true, 1, 1), (true, 2, 2)] {
        let mut p = actor(&a, false)?;
        p.skill_environment.inventory.observe(&Item {
            slot: cell.slot,
            id: cell.id,
            additional: amount,
            ..Default::default()
        });
        if buff {
            cast(&mut p, DOUBLE_THROW, CharacterState::Standing)?;
        }
        assert!(p.prepare_throw(&a, cell, item)?);
        p.apply_local_notifications()?;
        let mut uses = vec![];
        let mut restarts = 0;
        for t in (5..2000).step_by(5) {
            key(&mut p, t, 0, false)?;
            if let Some(id) = p.take_repeated_cooldown() {
                assert_eq!(id, cell.id);
                restarts += 1;
            }
            if let Some(c) = p.release_throw() {
                assert_eq!(c, cell);
                uses.push(t);
                p.skill_environment.inventory.refresh(false);
                p.skill_environment.inventory.observe(&Item {
                    slot: cell.slot,
                    id: cell.id,
                    additional: amount - uses.len() as u32,
                    ..Default::default()
                });
            }
        }
        assert_eq!(uses.len(), n, "{buff} {amount} times {uses:?}");
        assert_eq!(restarts, n - 1);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 4ED602 两次都重查首堆。首投已经删格才能跨堆，未决时同堆数量还要大于 40FEE0。
#[test]
fn fighter_brawler_double_throw_pending() -> Result<()> {
    let a = pvf()?;
    let catalog = Catalog::load_runtime(&a)?;
    let first = Cell { slot: 3, id: 6001 };
    let selected = Cell { slot: 41, id: 6001 };
    let item = catalog.1.stackables[&first.id]
        .projectile
        .as_deref()
        .unwrap();
    for (amount, answer, expected) in [
        (1, Some(true), vec![first, selected]),
        (1, None, vec![first]),
        (2, None, vec![first, first]),
        (2, Some(false), vec![first]),
    ] {
        let mut p = actor(&a, false)?;
        let bag = |p: &mut PlayerCharacter, remaining| {
            p.skill_environment.inventory.refresh(false);
            for (c, n) in [(selected, 2), (first, remaining)] {
                if n > 0 {
                    p.skill_environment.inventory.observe(&Item {
                        slot: c.slot,
                        id: c.id,
                        additional: n,
                        ..Default::default()
                    });
                }
            }
        };
        bag(&mut p, amount);
        cast(&mut p, DOUBLE_THROW, CharacterState::Standing)?;
        assert!(p.prepare_throw(&a, selected, item)?);
        p.apply_local_notifications()?;
        let old_rate = p.runtime.movement.animation_rate;
        let mut issued = vec![];
        for now in (5..1200).step_by(5) {
            key(&mut p, now, 0, false)?;
            if p.take_repeated_cooldown().is_some() {
                let rate = p.runtime.attributes.attack_speed_without_weapon()?;
                assert_ne!(2 * rate, old_rate);
                assert_eq!(p.runtime.movement.animation_rate, 2 * rate);
            }
            if let Some(cell) = p.release_throw() {
                p.sent_throw(cell, now);
                issued.push((cell, now));
                if issued.len() == 1 {
                    p.runtime.attributes.add_base("[attack speed]", 200)?;
                    p.refresh_attributes()?;
                    if let Some(ok) = answer {
                        assert_eq!(p.finish_throw(cell, now, ok), ok);
                        if ok {
                            bag(&mut p, amount - 1);
                        }
                    }
                }
            }
        }
        assert_eq!(issued.iter().map(|v| v.0).collect::<Vec<_>>(), expected);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        if issued.len() == 2 {
            let (c, t) = issued[1];
            if answer.is_none() {
                assert!(!p.finish_throw(c, t, true));
                assert!(p.finish_throw(first, issued[0].1, true));
            }
            assert!(p.finish_throw(c, t, true));
            assert!(!p.finish_throw(c, t, true));
        } else if answer.is_none() {
            assert!(p.throw_pending());
            p.leave_room_objects(1200)?;
            assert!(!p.finish_throw(first, issued[0].1, true));
        }
        assert!(!p.throw_pending());
    }
    Ok(())
}

/// 原 5CC5F7 的等号、受击真实攻击、两份独立 PTL、一级毒参数、15 和注销同时核对。
#[test]
fn fighter_brawler_blood_peer_burst() -> Result<()> {
    let a = pvf()?;
    let mut p = actor(&a, false)?;
    let mut q = actor(&a, true)?;
    let mut atk = AttackInfo::default();
    atk.damage_reaction = 0;
    atk.weapon_damage_apply = false;
    next_roll(&mut p, 100);
    p.receive_hit_appendages(&atk, false)?;
    assert!(p.objects.instances.is_empty());
    atk.absolute_damage = 1;
    next_roll(&mut p, 101);
    p.receive_hit_appendages(&atk, false)?;
    assert!(p.objects.instances.is_empty());
    next_roll(&mut p, 100);
    p.receive_hit_appendages(&atk, true)?;
    q.receive_hit_appendages(&atk, false)?;
    assert!(q.objects.instances.is_empty());
    assert_eq!(p.objects.instances.len(), 2);
    let mut out = vec![];
    p.objects.publish_creations(1, &mut out)?;
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].opcode, CREATE_PASSIVE_OBJECT);
    let body = &out[0].body;
    type Packet = PassiveObjectPacket<ParticleMovement>;
    let batch = Packet::decode_burst(body)?;
    assert_eq!(Packet::encode_burst(&batch)?, *body);
    assert!(Packet::decode_particle(body).is_err());
    assert!(Packet::decode_burst(&body[..body.len() - 1]).is_err());
    let mut bad = batch.clone();
    bad[1].motion.first[0][0] += 1;
    assert!(!q.receive_fighter_burst(bad, 1)?);
    assert!(!q.receive_fighter_burst(batch.clone(), 2)?);
    assert!(q.objects.instances.is_empty());
    assert!(q.receive_fighter_burst(batch.clone(), 1)?);
    assert!(!q.receive_fighter_burst(batch.clone(), 1)?);
    for o in p.objects.instances.iter().chain(&q.objects.instances) {
        let v = &o.attack.as_ref().unwrap().active_status[0];
        assert_eq!(
            (
                v.status,
                v.probability,
                v.level,
                v.duration,
                v.parameters[0]
            ),
            (2, 48., 100, 1000, 990)
        );
        assert_eq!(o.animation.as_ref().unwrap().clip.frames[2].delay_ms, 7000);
    }
    for t in (0..=8500).step_by(20) {
        for actor in [&mut p, &mut q] {
            actor.objects.advance(t, [400, 230, 0], true)?;
        }
        if t == 500 {
            for (left, right) in p.objects.instances.iter().zip(&q.objects.instances) {
                assert_eq!(left.position(), right.position());
                assert_eq!(left.position()[2], 0);
            }
        }
    }
    assert!(p.objects.instances.iter().all(|o| o.dead));
    for packet in batch {
        q.objects.receive_destroy(packet.identity)?;
    }
    assert!(q.objects.instances.iter().all(|o| o.dead));
    let mut bleeding = actor(&a, false)?;
    assert!(bleeding.runtime.set_active_status(
        ActiveStatus::Bleeding,
        1,
        1000,
        &[86],
        Default::default()
    )?);
    for (roll, n) in [(301, 0), (300, 2)] {
        next_roll(&mut bleeding, roll);
        bleeding.receive_hit_appendages(&atk, false)?;
        assert_eq!(bleeding.objects.instances.len(), n);
    }
    // 旧房撤销角色附加，进入下一房时才由 place_in_scene 重置物件世界与 PTL。
    bleeding.leave_room_objects(20)?;
    bleeding.place_in_scene(2, 20, [200, 180])?;
    assert!(bleeding.objects.instances.is_empty());
    assert!(bleeding.particles.particles.is_empty());
    let mut late = vec![];
    bleeding.objects.publish_creations(1, &mut late)?;
    assert!(late.is_empty());
    Ok(())
}

/// 4CD559 按附加逐个调用 +40。死亡之前已从 5CC691 发出的物件仍各自等动画结束。
#[test]
fn fighter_brawler_death_and_expiry() -> Result<()> {
    let a = pvf()?;
    let mut p = actor(&a, false)?;
    cast(&mut p, POISON, CharacterState::Standing)?;
    cast(&mut p, DOUBLE_THROW, CharacterState::Standing)?;
    let mut atk = AttackInfo::default();
    atk.absolute_damage = 1;
    next_roll(&mut p, 100);
    p.receive_hit_appendages(&atk, false)?;
    let mut created = vec![];
    p.objects.publish_creations(1, &mut created)?;
    assert_eq!(created.len(), 1);
    let ids = PassiveObjectPacket::<ParticleMovement>::decode_burst(&created[0].body)?
        .into_iter()
        .map(|o| o.identity)
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    p.runtime.hp.dead = true;
    p.runtime.hp.value = 0;
    p.receive_state(&StateRequest {
        state: CharacterState::Dead,
        arguments: vec![0],
        priority: 3,
        sent: false,
    })?;
    let mut retired = vec![];
    for now in (20..=8500).step_by(20).chain([9999, 10000, 59999, 60000]) {
        p.update(now, &Default::default(), None)?;
        assert_eq!(p.runtime.common_skills.active(POISON), now < 60000);
        assert_eq!(p.runtime.common_skills.active(DOUBLE_THROW), now < 10000);
        assert_eq!(
            p.runtime
                .resources
                .weapon_colors
                .iter()
                .any(|c| c.skill == POISON),
            now < 60000
        );
        p.runtime
            .resources
            .install_attack(Some(&AttackInfo::default()));
        let slots = &p.runtime.resources.motions.attack.active_status;
        assert_eq!(slots.iter().any(|s| s.status == 2), now < 60000);
        if now == 500 {
            assert_eq!(
                p.objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead && o.definition.index == 21020)
                    .count(),
                2
            );
        }
        let mut out = vec![];
        p.objects.publish_removals(&mut out)?;
        for packet in out {
            assert_eq!(packet.opcode, dnf_protocol::peer::DESTROY_OBJECT);
            let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&packet.body)?.0;
            assert!(now > 7000 && now <= 8500);
            retired.push(id);
        }
    }
    assert_eq!(retired, ids);
    Ok(())
}
