//! 魔法师通用技能从正式技能表、指令、状态及受击入口回归，离线不操作游戏窗口。
use super::*;
use crate::character::{StateRequest, skill_use::SkillUseNotification};
use crate::combat::character_hit::HitCharacter;
use crate::jobs::player::PlayerCharacter;
use serde_json::Value;

/// 使用当前项目的完整 PVF。
fn archive() -> Result<Archive> {
    crate::test_archive()
}
/// 保留未转职职业，按原技能清单装入选定等级。
fn player(a: &Archive, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [300., 230., 0.], 4, 0, 60, 0)?;
    p.install_skills(a, skills)?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    Ok(p)
}
/// 收到 05 直接走角色的正式动作入口。
fn state(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}
/// 正常读条结束才提交增益。
fn buff(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    state(p, CharacterState::Buff, vec![id])?;
    state(p, CharacterState::Standing, vec![])
}
/// 使用实际 19h 接收逻辑处理元素及冷却。
fn used(p: &mut PlayerCharacter, id: u8) -> Result<()> {
    p.receive_skill_use(&SkillUseNotification {
        skill: id,
        level: 1,
        remaining_mp: p.usage.mp.value,
        run_skill_hooks: true,
    })
}
/// 从原指令中重新提取的独立对照，未启动原客户端。
fn evidence() -> Result<Value> {
    Ok(serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/mage-exe.json"
    ))?)?)
}
/// 4E933C、4CD559 均保留护盾与自动炫纹。死亡不改倒计时，解除仍由驱散或时限触发。
#[test]
fn mage_buff_audit_shield_and_chaser() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, &[[37, 1], [40, 1]])?;
    buff(&mut p, 37)?;
    buff(&mut p, 40)?;
    p.runtime.hp.dead = true;
    for now in [1, 29999, 30000] {
        p.runtime.resources.now_ms = now;
        crate::jobs::common::advance(
            &mut p.runtime, &mut p.skill_environment, &mut p.usage, &mut p.effects,
            &mut p.objects, &mut p.particles, &Default::default(),
        )?;
        assert!(p.runtime.common_skills.active(37));
        assert!(p.ai_skill_on(37));
        assert_eq!(p.runtime.common_skills.active(40), now < 30000);
        assert_eq!(p.runtime.status_changes(now).count(), 0);
    }
    p.runtime.hp.dead = false;
    buff(&mut p, 40)?;
    assert!(p.runtime.common_skills.active(40));
    p.disenchant()?;
    assert!(!p.runtime.common_skills.active(37));
    assert!(!p.ai_skill_on(37));
    assert!(!p.runtime.common_skills.active(40));
    Ok(())
}

/// 两种粉末共用 +3450。由 05h 附加后，换粉、逐项驱散或全部驱散都立即改变下一击。
#[test]
fn mage_buff_audit_powder() -> Result<()> {
    use crate::character::weapon::{MageWeapon, WeaponSubType};
    let a = archive()?;
    let mut p = player(&a, &[[89, 1], [90, 1]])?;
    let broom = WeaponSubType::Mage(MageWeapon::Broom);
    for (id, other) in [(89, 90), (90, 89)] {
        buff(&mut p, id)?;
        assert!(p.runtime.common_skills.active(id));
        assert!(!p.runtime.common_skills.active(other));
        assert_eq!(super::super::powder::kind(&p.runtime, broom), Some(id));
        assert_eq!(p.runtime.resources.weapon_colors.len(), 1);
        assert_eq!(p.runtime.status_changes(0).count(), 0);
    }
    let r = &mut p.runtime;
    assert!(r.common_skills.remove_one_dispellable(&mut r.resources.enchantments));
    p.flush_dispel()?;
    assert_eq!(super::super::powder::kind(&p.runtime, broom), None);
    assert!(p.runtime.resources.weapon_colors.is_empty());
    buff(&mut p, 89)?;
    p.disenchant()?;
    assert!(p.runtime.resources.weapon_colors.is_empty());
    buff(&mut p, 90)?;
    p.runtime.hp.dead = true;
    for now in [22499, 22500] {
        p.runtime.resources.now_ms = now;
        crate::jobs::common::advance(
            &mut p.runtime, &mut p.skill_environment, &mut p.usage, &mut p.effects,
            &mut p.objects, &mut p.particles, &Default::default(),
        )?;
        assert_eq!(p.runtime.common_skills.active(90), now < 22500);
        assert_eq!(p.runtime.resources.weapon_colors.len(), usize::from(now < 22500));
    }
    Ok(())
}

/// 等级、剩余 MP 和舍入边界逐行核对。再次使用只关闭并启动冷却。
#[test]
fn mage_shield_native() -> Result<()> {
    let a = archive()?;
    let doc = evidence()?;
    for level in [1, 4, 10] {
        let mut p = player(&a, &[[37, level]])?;
        buff(&mut p, 37)?;
        assert!(p.runtime.common_skills.active(37));
        for v in doc["shield"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["level"] == level)
        {
            let n = |k: &str| v[k].as_i64().unwrap() as i32;
            p.usage.mp.value = n("mp");
            assert_eq!(
                p.remaining_damage_percent(n("damage"))?,
                Some(n("remaining")),
                "{v}"
            );
            assert_eq!(p.usage.mp.value, n("mp") - n("spent"), "{v}");
            let sent = p
                .skill_environment
                .drain_outputs()
                .into_iter()
                .filter_map(|output| match output {
                    crate::character::player_skill_environment::PlayerSkillOutput::Mp(packet) => {
                        Some((packet.identity, packet.value))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                sent,
                if n("spent") > 0 {
                    vec![([0x111, 7], p.usage.mp.value)]
                } else {
                    vec![]
                },
                "{v}"
            );
        }
        used(&mut p, 37)?;
        assert!(!p.runtime.common_skills.active(37));
        assert!(p.runtime.skills.skills[&37].isInCoolTime(0));
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("aurashield"))
        );
    }
    Ok(())
}
/// 重复同属性不激活，也不续期。最后四个有效标记独立提供第四档智力。
#[test]
fn mage_elemental_chain() -> Result<()> {
    for (id, group) in evidence()?["elements"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(
            crate::jobs::mage::element_group(id as i32).unwrap_or(4) as u64,
            group.as_u64().unwrap(),
            "{id}"
        );
    }
    let a = archive()?;
    let mut p = player(&a, &[[29, 1], [15, 1], [16, 1], [17, 1], [18, 1], [11, 1]])?;
    buff(&mut p, 29)?;
    for (id, expected) in [
        (15, 0),
        (15, 0),
        (16, 15),
        (18, 30),
        (11, 45),
        (17, 45),
        (15, 75),
    ] {
        used(&mut p, id)?;
        // 72BC84 改写智力发生在挂接之后，不能多登记一份常驻图标。
        assert_eq!(p.runtime.common_skills.status_changes(0).count(), 0);
        assert_eq!(
            p.runtime
                .common_skills
                .changes()
                .filter(|x| x.kind == 1)
                .map(|x| x.value as i32)
                .sum::<i32>(),
            expected
        );
    }
    for now in (20..=8020).step_by(20) {
        p.update(now, &Default::default(), None)?;
    }
    assert!(!p.runtime.common_skills.changes().any(|x| x.kind == 1));
    p.runtime.common_skills.disenchant();
    p.update(8040, &Default::default(), None)?;
    assert!(
        !p.effects
            .animations
            .iter()
            .any(|e| e.attached && e.path.contains("elementalchain"))
    );
    Ok(())
}
/// 7375BF 复用激活对象时才登记已有的行，72BC84 后写的属性不改登记副本。
#[test]
fn skill_status_chain_refresh() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, &[[29, 1], [15, 1], [16, 1], [18, 1]])?;
    buff(&mut p, 29)?;
    used(&mut p, 15)?;
    used(&mut p, 16)?;
    assert_eq!(p.runtime.common_skills.status_changes(0).count(), 0);
    buff(&mut p, 29)?;
    used(&mut p, 18)?;
    let c = &p.runtime.common_skills;
    assert_eq!(c.changes().find(|c| c.kind == 1).unwrap().value, 30.);
    assert_eq!(c.status_changes(0).next().map(|(c, _, id)| (c.value, id)), Some((15., Some(29))));
    Ok(())
}

/// 魔法秀时间、打断、冷却与粒子终止。重复安装技能不能重复登记相同附层。
#[test]
fn mage_showtime_recycle() -> Result<()> {
    let a = archive()?;
    let skills = [[2, 10], [29, 1], [15, 1], [37, 1], [28, 1]];
    let mut p = player(&a, &skills)?;
    let count = p.effects.animations.len();
    p.install_skills(&a, &skills)?;
    assert_eq!(p.effects.animations.len(), count);
    state(&mut p, CharacterState::Buff, vec![2])?;
    p.leave_room_objects(0)?;
    assert!(!p.runtime.common_skills.active(2));
    state(&mut p, CharacterState::Standing, vec![])?;
    let base = p.runtime.skills.skills[&15].cool_time(1, Some(&mut p.skill_environment.owner()))?;
    buff(&mut p, 2)?;
    used(&mut p, 15)?;
    assert_eq!(
        p.runtime.skills.skills[&15].cool_time_duration_ms,
        base * 700 / 1000
    );
    assert!(cool_time(&p.runtime, &mut p.skill_environment, 29, 1)?.is_none());
    let mut before = 0;
    let mut after = 0;
    for now in (20..=23000).step_by(20) {
        if now == 2000 {
            p.leave_room_objects(now)?;
            p.place_in_scene(7, now, [80, 160])?;
            assert!(p.particles.particles.is_empty());
            assert!(p.objects.effects.is_empty() && p.objects.instances.is_empty());
            assert!(p.runtime.common_skills.active(2));
            let rows: Vec<_> = p.runtime.status_changes(now)
                .map(|(change, left, skill)| (change.kind, left, skill))
                .collect();
            assert_eq!(rows, [(12, Some(18000), Some(2))]);
        }
        p.update(now, &Default::default(), None)?;
        p.advance_particles(&a)?;
        let peak = if now < 2000 { &mut before } else { &mut after };
        *peak = (*peak).max(p.particles.particles.len());
    }
    assert!(before > 0 && after > 0);
    assert!(p.particles.particles.is_empty());
    assert!(!p.runtime.common_skills.active(2));
    assert_eq!(p.runtime.status_changes(23000).count(), 0);
    Ok(())
}

/// 已开启的护盾即使剩余 MP 为零也能通过同一个快捷键关闭，关闭不会再进入状态十四。
#[test]
fn mage_shield_toggle_shortcut() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, &[[37, 1]])?;
    buff(&mut p, 37)?;
    p.usage.mp.value = 0;
    let slots = &mut p.runtime.skill_input.entries;
    let i = slots
        .iter()
        .position(|id| *id == Some(37))
        .context("shield not bound")?;
    slots.swap(0, i);
    let mut devices = crate::input::BindingInputContext::default();
    devices
        .primary
        .set_key(p.skill_environment.bindings.shortcuts[0], true);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut devices, &mut p.runtime, true);
    p.update(10, &held, None)?;
    p.apply_local_notifications()?;
    assert!(!p.runtime.common_skills.active(37));
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.runtime.skills.skills[&37].isInCoolTime(10));
    Ok(())
}
/// 远古魔法书的恢复实例与智力附加分开到期。驱散的独立图形在收招后仍按 ANI 消失。
#[test]
fn mage_book_dispel() -> Result<()> {
    let a = archive()?;
    let mut p = player(&a, &[[41, 1], [28, 1]])?;
    p.usage.mp.value = 0;
    for args in [vec![0, 0, 41, 800, 600, 3, 4, 4], vec![1]] {
        state(&mut p, CharacterState::Casting, args)?;
    }
    assert!(
        p.runtime
            .common_skills
            .changes()
            .any(|x| x.kind == 1 && x.value == 14.)
    );
    assert_eq!(p.runtime.damage.delayed.len(), 1);
    state(&mut p, CharacterState::Standing, vec![])?;
    for args in [vec![0, 0, 28, 1000, 500, 2, 4, 4], vec![1]] {
        state(&mut p, CharacterState::Casting, args)?;
    }
    assert_eq!(p.objects.effects.len(), 5);
    let packet = p.runtime.common_skills.area_packet.take().unwrap();
    assert_eq!(packet.skill, 28);
    assert!(packet.targets.is_empty());
    state(&mut p, CharacterState::Standing, vec![])?;
    for now in (20..=10100).step_by(20) {
        p.update(now, &Default::default(), None)?;
    }
    assert!(p.objects.effects.is_empty());
    assert!(p.runtime.damage.delayed.is_empty());
    assert!(p.usage.mp.value >= 98);
    assert!(p.runtime.common_skills.active(41));
    assert!(p.runtime.common_skills.recovery_visual.is_none());
    Ok(())
}

/// 740E61、75209D 选择另一名队友，施法者仅获得智力，恢复对象与图标归队友所有。
#[test]
fn mage_book_personal_cast() -> Result<()> {
    let a = archive()?;
    let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 4)?;
    p.install_skills(&a, &[[41, 1], [86, 1]])?;
    p.runtime.network_identity = Some([0x111, 7]);
    let mut other = player(&a, &[[11, 1]])?;
    other.runtime.network_identity = Some([0x112, 8]);
    other.usage.mp.value = 0;
    p.runtime
        .set_party_targets([([0x111, 7], [300, 230, 0]), ([0x112, 8], [350, 230, 0])]);
    for args in [
        vec![0, 0, 41, 800, 600, 3, 4, 4, 1000, 1000, 450, 0],
        vec![2],
        vec![1, 8],
    ] {
        state(&mut p, CharacterState::Casting, args)?;
    }
    let effect = p
        .runtime
        .take_party_effect()
        .context("no recovery for ally")?;
    assert!(p.runtime.damage.delayed.is_empty());
    assert!(p.runtime.common_skills.recovery_visual.is_none());
    assert!(other.runtime.apply_party_effect(effect, 0));
    assert_eq!(p.runtime.common_skills.status_changes(0).next().unwrap().2, Some(41));
    assert_eq!(other.runtime.common_skills.status_changes(0).next().unwrap().2, None);
    for target in [&p, &other] {
        assert!(
            target
                .runtime
                .common_skills
                .changes()
                .any(|v| v.kind == 1 && v.value == 14.)
        );
    }
    assert_eq!(other.runtime.damage.delayed.len(), 1);
    assert!(
        other
            .runtime
            .common_skills
            .visuals()
            .any(|v| v.icon == Some(29))
    );
    for now in (20..=10020).step_by(20) {
        other.update(now, &Default::default(), None)?;
    }
    assert!(other.runtime.common_skills.recovery_visual.is_none());
    assert!(other.usage.mp.value >= 98);
    assert!(
        other
            .runtime
            .common_skills
            .changes()
            .any(|v| v.kind == 1 && v.value == 14.)
    );
    Ok(())
}

/// 未学和分别学会三个被动后，刷新角色真实可用表，只开放对应的普通攻击取消或空中施放。
#[test]
fn mage_cancel_and_jump_skills() -> Result<()> {
    let a = archive()?;
    for passive in [0, 32, 34, 42] {
        let mut skills = vec![[11, 1], [12, 1], [15, 1]];
        if passive != 0 {
            skills.push([passive, 1]);
        }
        let mut p = player(&a, &skills)?;
        let r = &mut p.runtime;
        r.action.state = CharacterState::NormalAttack;
        r.refresh_availability(&crate::jobs::mage::CNMage)?;
        for (id, need) in [(11, 32), (12, 34)] {
            assert_eq!(
                r.skills.skills[&id].enabled_for_state,
                passive == need,
                "{passive} {id}"
            );
        }
        r.action.state = CharacterState::Jump;
        r.refresh_availability(&crate::jobs::mage::CNMage)?;
        assert_eq!(r.skills.skills[&15].enabled_for_state, passive == 42);
    }
    Ok(())
}
/// 每项地面主动技能必须真正接受快捷栏输入，避免只验证手工构造的状态。
#[test]
fn mage_all_ground_shortcuts() -> Result<()> {
    let a = archive()?;
    for id in [
        2u8, 4, 11, 12, 14, 15, 16, 17, 18, 20, 25, 28, 29, 37, 41, 43,
    ] {
        let mut p = player(&a, &[[id, 1]])?;
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|s| *s == Some(i32::from(id)))
            .with_context(|| format!("missing slot {id}"))?;
        entries.swap(i, 0);
        let mut devices = crate::input::BindingInputContext::default();
        devices
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut devices, &mut p.runtime, true);
        p.update(10, &held, None)?;
        assert!(p.runtime.pending_request().is_some(), "skill {id}");
        p.apply_local_notifications()
            .with_context(|| format!("skill {id}"))?;
        assert_ne!(
            p.runtime.action.state,
            CharacterState::Standing,
            "skill {id}"
        );
    }
    Ok(())
}

/// 用五份原 EQU 在同一角色上依次换装，检查真实技能等级、武器攻速以及施法动作的速度来源。
#[test]
fn mage_equipment_levels_and_speed() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 3)?;
    let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 4)?;
    let base = p.runtime.attributes.clone();
    let learned = [[4, 1], [12, 1], [16, 1], [17, 1], [25, 1], [41, 1]];
    // 五件原 EQU 均在不同栏位加技能。换回矛时还需清除扫把所给的远古魔法书等级。
    for (id, kind, speed, levels) in [
        (33023, 0, -50, [2, 1, 1, 1, 1, 1]),
        (33324, 1, 60, [1, 3, 1, 1, 1, 1]),
        (33622, 2, 100, [1, 1, 2, 1, 1, 1]),
        (33925, 3, -100, [1, 1, 1, 3, 2, 1]),
        (34236, 4, 60, [1, 1, 1, 1, 1, 2]),
        (33023, 0, -50, [2, 1, 1, 1, 1, 1]),
    ] {
        let item = EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut bonuses = rules.collect(&a, &catalog, 3, &[item])?;
        bonuses.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &learned, &bonuses.common.skills)?;
        bonuses.refresh_mastery(&mut p)?;
        let mut attributes = base.clone();
        bonuses.apply(&mut attributes)?;
        p.change_weapon(&a, &doc, bonuses.weapon_index()?)?;
        bonuses.install_attacks(&mut p.runtime.resources);
        bonuses.install_wear(&mut p.runtime, &doc)?;
        p.apply_growth_attributes(attributes)?;
        assert_eq!(p.getWeaponSubType(), kind, "{id}");
        let rates = &p.runtime.resources.attributes;
        assert_eq!(
            rates.attack_speed.cmp(&rates.jump_attack_speed),
            speed.cmp(&0),
            "{id}"
        );
        let actual = learned.map(|[id, _]| p.runtime.skills.skills[&i32::from(id)].level);
        assert_eq!(actual, levels, "{id}");
        state(
            &mut p,
            CharacterState::Casting,
            vec![0, 0, 16, 500, 500, 3, 4, 4, 1000, 1000, -1, 800],
        )?;
        assert_eq!(
            p.runtime.movement.animation_rate,
            p.runtime.attributes.action_speed("[cast speed]")?,
            "{id}"
        );
        state(&mut p, CharacterState::Standing, vec![])?;
    }
    Ok(())
}

/// 保留粉末期间切换武器，验证同一技能当前使用的动作附层及属性。
#[test]
fn mage_thrust_and_upper_weapon_switch() -> Result<()> {
    use crate::jobs::mage::MageState;
    let a = archive()?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 3)?;
    let mut p = PlayerCharacter::load_job(&a, 3, [300., 230., 0.], 4, 0, 60, 4)?;
    p.install_skills(&a, &[[4, 1], [12, 1], [89, 1], [90, 1]])?;
    for powder in [89, 90] {
        buff(&mut p, powder)?;
        for kind in [4, 0, 1, 2, 3, 4] {
            p.change_weapon(&a, &doc, kind)?;
            let hit = p.runtime.resources.character_hit_info.unwrap();
            assert_eq!(
                (hit.blood, hit.pause_ms, hit.scale),
                (
                    kind == 0,
                    [80, 100, 60, 120, 80][kind],
                    [1.3, 1., 0.8, 1., 1.][kind]
                )
            );
            let wav = ["R_SPEAR", "R_POLE", "R_ROD", "R_STAFF", "R_BROOM"][kind];
            assert_eq!(
                p.runtime.resources.weapon_wav,
                [wav.to_string(), format!("{wav}_HIT")]
            );
            assert_eq!(
                p.skill_environment.weapon_multipliers,
                [
                    [1.1, 1.05, 0.95, 0.95],
                    [1.; 4],
                    [0.95, 0.95, 1., 1.],
                    [1., 1., 1.1, 1.1],
                    [1.; 4]
                ][kind]
            );
            for (skill, action) in [(4, MageState::Thrust), (12, MageState::UpperSwing)] {
                state(&mut p, CharacterState::for_job(action), vec![skill])?;
                let attack = &p.runtime.resources.motions.attack;
                if skill == 12 {
                    assert_eq!(attack.hit_wav, format!("{wav}_HIT"));
                }
                let layers = p
                    .effects
                    .animations
                    .iter()
                    .filter(|e| e.attached && e.path.contains("powder/"))
                    .count();
                assert_eq!(
                    layers,
                    if kind == 4 { 3 } else { 0 },
                    "{kind} {skill} {powder}"
                );
                assert_eq!(
                    attack
                        .elemental_properties
                        .contains(&(if powder == 89 { 1 } else { 2 })),
                    kind == 4
                );
                state(&mut p, CharacterState::Standing, vec![])?;
                assert!(
                    !p.effects
                        .animations
                        .iter()
                        .any(|e| e.attached && e.path.contains("powder/"))
                );
            }
        }
    }
    Ok(())
}
