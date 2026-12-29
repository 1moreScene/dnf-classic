//! 魔道学者的原指令对照、学习与实际角色入口。
use super::*;
use crate::{
    character::{
        StateRequest, equipment::EquipmentRules, input::LogicalKey, state::CharacterState,
    },
    skill::learning,
};
use dnf_protocol::{Character, peer::PassiveObjectPacket, player::EquippedItem, skill::SkillInfo};
use serde_json::Value;

/// 使用归档本体，兼容测试二进制从不同目录执行。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 从本版 SKL 和隔离原指令重新提取的独立结果。
fn evidence() -> Result<Value> {
    Ok(serde_json::from_slice(include_bytes!(
        "../../../../../../docs/pvf-script/evidence/witch-exe.json"
    ))?)
}

/// 装入转职四的真实技能表，双方使用同一来源身份。
fn player(a: &Archive, levels: &[[u8; 2]], local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [300., 230., 0.], 4, 0, 60, 4)?;
    p.install_skills(a, levels)?;
    p.runtime.controlling = local;
    p.runtime.network_identity = Some([0x111, 7]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.objects.install_scene([0x111, 7], !local, [].into());
    Ok(p)
}

/// 经过正式收包入口，保持状态向量的原长度。
fn enter(p: &mut PlayerCharacter, args: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 逐级验证导师、职业、前置、等级及扣点。转职赠送的技能另由 CHR 验证。
#[test]
fn witch_learning() -> Result<()> {
    let a = archive()?;
    let e = evidence()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 3,
        growth: 4,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    assert_eq!(
        e["chr"],
        serde_json::json!([184, 5, 91, 1, 102, 1, 18, 1, 25, 1, 37, 1, 43, 1])
    );
    assert_eq!(e["awakening"], serde_json::json!([110, 1]));
    for id in (85..=106).chain([109, 110]) {
        let row = &e["skills"][id.to_string()];
        let d = learning::load(&a, 3, id)?;
        c.growth = 4;
        let normal = row["normal"].as_i64().unwrap() as i32;
        let limit = normal.max(row["awakened"].as_i64().unwrap() as i32);
        assert_eq!(learning::maximum(&d, id, &c), Ok(normal));
        c.growth = 0x14;
        assert_eq!(learning::maximum(&d, id, &c), Ok(limit));
        assert_eq!(learning::teacher_limit(&d, 0x14), Some(limit), "{id}");
        assert_eq!(learning::teacher_limit(&d, 3).unwrap_or(0), 0);
        let mut info = SkillInfo {
            sp: u16::MAX,
            ..Default::default()
        };
        let cost = row["cost"][0].as_u64().unwrap() as u16;
        let need = row["required"].as_u64().unwrap() as u8;
        c.level = need;
        let pre: Vec<u8> = serde_json::from_value(row["prerequisite"].clone())?;
        if !pre.is_empty() {
            assert_eq!(learning::prepare(&d, id, &c, &info), Err(13060));
            for (i, v) in pre.chunks_exact(2).enumerate() {
                info.skills.push([i as u8, v[0], v[1]]);
            }
        }
        for lv in 0..limit as u8 {
            let level = need + lv * row["interval"].as_u64().unwrap() as u8;
            if level > 60 {
                break;
            }
            c.level = level - 1;
            assert_eq!(learning::prepare(&d, id, &c, &info), Err(1250), "{id}/{lv}");
            c.level = level;
            if cost > 0 {
                info.sp = cost - 1;
                assert_eq!(learning::prepare(&d, id, &c, &info), Err(770), "{id}/{lv}");
            }
            info.sp = cost;
            let learn = learning::prepare(&d, id, &c, &info)
                .map_err(|n| anyhow::anyhow!("skill {id}/{lv} error {n}"))?;
            assert_eq!((learn.level, learn.sp), (lv + 1, 0));
            info.skills.retain(|v| v[1] != id);
            info.skills.push([learn.slot, id, learn.level]);
        }
        assert_eq!(learning::prepare(&d, id, &c, &info), Err(1250));
    }
    Ok(())
}

/// 完整 733030 的九个调用点，检验分档、扣次包、第二次抽样次数及九列时长。
#[test]
fn witch_experiment_original() -> Result<()> {
    let a = archive()?;
    let mut p = player(
        &a,
        &[
            [85, 1],
            [86, 1],
            [87, 1],
            [88, 1],
            [93, 1],
            [95, 1],
            [97, 1],
            [99, 1],
            [100, 1],
            [101, 1],
            [103, 1],
            [104, 1],
            [105, 1],
            [106, 1],
            [110, 1],
        ],
        true,
    )?;
    let rows: Vec<[i32; 9]> = serde_json::from_value(evidence()?["experiment"].clone())?;
    assert_eq!(rows.len(), 162);
    for row @ [
        id,
        stock,
        active,
        first,
        second,
        expected,
        count,
        duration,
        notification,
    ] in rows
    {
        let r = &mut p.runtime;
        r.common_skills.remove_effect(97);
        r.common_skills.remove_effect(110);
        if stock > 0 {
            r.common_skills.timed_stock(97, 0, 20000, stock, true);
        }
        if active != 0 {
            r.common_skills.timed_changes(110, 0, 777, vec![]);
        }
        let mut draws = [first, second].into_iter();
        let grade = experiment_with(r, id, &mut p.skill_environment.modifier, |_| {
            draws.next().unwrap()
        })?;
        let packet = r.common_skills.stock_notifications.pop();
        assert_eq!(
            [
                grade,
                2 - draws.len() as i32,
                packet.map_or(255, |p| p.data[0] as i32)
            ],
            [expected, count, notification],
            "{row:?}"
        );
        assert_eq!(
            r.common_skills.effect_clock(110, 0).map_or(0, |v| v.1),
            if duration > 0 { duration } else { 777 * active },
            "{row:?}"
        );
    }
    Ok(())
}

/// 15h 产生、重放和篡改拒收。接收方不能用本地未修改的五字节长度截断亲和。
#[test]
fn witch_missile_peer() -> Result<()> {
    let a = archive()?;
    for row in evidence()?["missile"].as_array().unwrap() {
        let lv = row["level"].as_u64().unwrap() as u8;
        let mut levels = vec![[11, 1]];
        if lv != 0 {
            levels.push([86, lv]);
        }
        let mut p = player(&a, &levels, true)?;
        let mut q = player(&a, &levels, false)?;
        for actor in [&mut p, &mut q] {
            enter(actor, vec![0, 0, 11, 420, 300, 0, 4, 4])?;
            enter(actor, vec![1])?;
        }
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        let packet = PassiveObjectPacket::decode_body(&out.first().context("missile 15h")?.body)?;
        assert_eq!(packet.data.len() as u64, row["length"].as_u64().unwrap());
        let mut bad = packet.clone();
        bad.data.push(0);
        assert!(q.receive_passive(bad).is_err());
        if lv > 0 {
            let mut bad = packet.clone();
            bad.data[5] ^= 1;
            assert!(q.receive_passive(bad).is_err());
        }
        q.receive_passive(packet.clone())?;
        assert!(q.receive_passive(packet).is_err());
        for actor in [&mut p, &mut q] {
            let obj = &mut actor.objects.instances[0];
            let scale = if lv == 0 {
                1.
            } else {
                row["size"].as_u64().unwrap() as f32 * 0.01
            };
            assert_eq!(obj.body_scale(), scale);
            let origin = obj.position();
            // 十级亲和尾迹合长 96 像素，须等实际轨迹超过全长才有七层。
            obj.update(400, actor.runtime.position(), true)?;
            assert_eq!(obj.tail().len(), 7);
            let mut x = obj.position()[0];
            for (layer, value) in obj.tail().iter().zip(row["spacing"].as_array().unwrap()) {
                assert_eq!(layer.scale, scale);
                assert_eq!(
                    (x - layer.position[0]).abs(),
                    value.as_i64().unwrap() as i32,
                    "{origin:?}"
                );
                x = layer.position[0];
            }
        }
    }
    Ok(())
}

/// 真实输入经过费用、19h、05h 后安装糖果，观察席只消费 1A 的绝对余量。
#[test]
fn witch_candy_and_peer() -> Result<()> {
    let a = archive()?;
    let levels = [[97, 1], [100, 1]];
    let mut p = player(&a, &levels, true)?;
    let mut q = player(&a, &levels, false)?;
    let i = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(97))
        .context("shortcut")?;
    p.runtime.skill_input.entries.swap(0, i);
    let mut input = crate::input::BindingInputContext::default();
    let key = p.skill_environment.bindings.shortcuts[0];
    let before = p.usage.mp.value;
    for now in (10..=1700).step_by(10) {
        input.primary.set_key(key, now == 10);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(now, &held, None)?;
        if let Some(req) = p.runtime.pending_request().cloned() {
            q.receive_state(&req)?;
        }
        p.apply_local_notifications()?;
        if now == 10 {
            assert_eq!(p.runtime.casting.context("97 cast")?.skill, 97);
        }
        if now < 800 {
            assert!(p.candy_gauge().is_none());
        }
    }
    assert!(p.usage.mp.value < before);
    assert_eq!(p.candy_gauge().unwrap().stock, 1);
    assert!(p.runtime.skills.skills[&97].is_in_cool_time(1700));
    assert!(q.candy_gauge().is_none());
    assert_eq!(q.runtime.common_skills.remaining_stock(97, 0), 1);
    assert_eq!(p.runtime.status_changes(1700).count(), 0);
    assert_eq!(q.runtime.status_changes(1700).count(), 0);
    for actor in [&mut p, &mut q] {
        enter(actor, vec![0, 0, 100, 400, 600, 0, 4, 4])?;
        enter(actor, vec![1])?;
    }
    assert_eq!(p.objects.instances.last().unwrap().definition.index, 23043);
    assert!(q.objects.instances.is_empty());
    assert!(p.candy_gauge().is_none());
    let packet = p
        .runtime
        .common_skills
        .stock_notifications
        .pop()
        .context("97 missing 1A")?;
    assert!(q.receive_skill_effect(packet.clone())?);
    assert!(!q.receive_skill_effect(packet)?);
    for actor in [&p, &q] {
        let now = actor.runtime.resources.now_ms;
        assert_eq!(
            actor
                .runtime
                .common_skills
                .stock_clock(97, now + 299)
                .unwrap()
                .2,
            0
        );
        assert!(
            actor
                .runtime
                .common_skills
                .stock_clock(97, now + 300)
                .is_none()
        );
    }
    Ok(())
}

/// 远古魔法书按真实方向输入选择队友，距离等于范围时不能选中。
#[test]
fn witch_book_target() -> Result<()> {
    let a = archive()?;
    for (level, distance) in [(0, 50), (1, 449), (1, 450)] {
        let mut skills = vec![[41, 1]];
        if level > 0 {
            skills.push([86, level]);
        }
        let mut p = player(&a, &skills, true)?;
        p.runtime.set_party_targets([
            ([0x111, 7], [300, 230, 0]),
            ([0x112, 8], [300 + distance, 230, 0]),
        ]);
        let i = p
            .runtime
            .skill_input
            .entries
            .iter()
            .position(|v| *v == Some(41))
            .context("book slot")?;
        p.runtime.skill_input.entries.swap(0, i);
        let mut dev = crate::input::BindingInputContext::default();
        let b = &p.skill_environment.bindings;
        let shortcut = b.shortcuts[0];
        let right = b.keys[&(LogicalKey::Right as i32)].key;
        let mut selected = false;
        let mut ally = false;
        for now in (10..=1500).step_by(10) {
            dev.primary.set_key(shortcut, now == 10);
            dev.primary.set_key(right, now == 1100);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            selected |= p.runtime.personal_cast().is_some();
            if let Some(effect) = p.runtime.take_party_effect() {
                assert_eq!(effect.target, [0x112, 8]);
                ally = true;
            }
        }
        assert_eq!(selected, level > 0);
        assert_eq!(ally, level > 0 && distance < 450);
        assert_eq!(p.runtime.common_skills.active(41), level == 0 || ally);
    }
    Ok(())
}

/// 五件原 EQU 在同一角色逐件换装，等级一的 14 个主动技能与两套按键共 140 条消耗。
#[test]
fn witch_weapons() -> Result<()> {
    let a = archive()?;
    let costs: Vec<[i32; 5]> = serde_json::from_value(evidence()?["costs"].clone())?;
    let mut levels: Vec<_> = costs.iter().step_by(10).map(|v| [v[0] as u8, 1]).collect();
    levels.extend([[91, 1], [102, 1]]);
    let mut p = player(&a, &levels, true)?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let broom = catalog.get(34236)?;
    assert_eq!(broom.required_skill(), Some(91));
    assert!(!crate::inventory::meets_required_skill(broom, |_| Ok(
        None
    ))?);
    assert!(crate::inventory::meets_required_skill(broom, |id| Ok((id
        == 91)
        .then_some(1)))?);
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 3)?;
    for (kind, id) in [33023, 33324, 33622, 33925, 34236].into_iter().enumerate() {
        let mut b = rules.collect(
            &a,
            &catalog,
            3,
            &[EquippedItem {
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
            }],
        )?;
        b.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &levels, &b.common.skills)?;
        b.refresh_mastery(&mut p)?;
        p.change_weapon(&a, &doc, b.weapon_index()?)?;
        b.install_attacks(&mut p.runtime.resources);
        b.install_wear(&mut p.runtime, &doc)?;
        if kind == 4 {
            let s = &p.runtime.skills.skills[&95];
            for (i, delta) in [(0, -25), (1, 10), (2, 15)] {
                assert_eq!(
                    s.static_data(i, Some(&mut p.skill_environment.modifier)),
                    s.static_data(i, None) + delta
                );
            }
        }
        assert_eq!(p.weapon_sub_type(), kind as i32);
        for &[skill, _, command, mp, cd] in costs.iter().filter(|v| v[1] == kind as i32) {
            let s = p.runtime.skills.skills.get_mut(&skill).unwrap();
            let mut owner = p.skill_environment.owner();
            s.command_advantage = command != 0;
            assert_eq!(
                (
                    s.mp_cost(-1, Some(&mut owner))?,
                    s.cool_time(-1, Some(&mut owner))?
                ),
                (mp, cd),
                "skill {skill} weapon {kind} command {command}"
            );
            s.command_advantage = false;
        }
    }
    Ok(())
}

/// 4E24F0 在皮甲 185 之前选取职业技能。102 的力量两列均为零，保留原表。
#[test]
fn witch_armor_and_pvp() -> Result<()> {
    let a = archive()?;
    let fields = dnf_pvf::equipment::ItemFields::parse(
        &a.read("equipment/character/common/jacket/leather/coat_dragonhide.equ")?,
    )?;
    let (id, stats) =
        crate::character::mastery::ArmorChange::for_item(&a, 3, 11, &fields, 0, |id| {
            matches!(id, 102 | 185)
        })?
        .unwrap();
    assert_eq!(id, Some(102));
    assert_eq!(stats.strength, 0.);
    assert!(
        stats.magic_critical > 0.
            && stats.cast > 0.
            && stats.mp_regen > 0.
            && stats.intelligence > 0.
    );
    let levels: Vec<_> = (85..=106).chain([109, 110]).map(|id| [id, 1]).collect();
    let mut p = player(&a, &levels, true)?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for duel in [false, true] {
        if duel {
            p.install_pvp_skills(&a, &table, &[])?;
            p.enter_pvp(&a)?;
            p.pvp_start_cool_times(50)?;
        }
        let m = &mut p.skill_environment.modifier;
        let skill = &p.runtime.skills.skills;
        assert_eq!(
            skill[&109].start_cool_time_ms(-1),
            if duel { 90000 } else { 0 }
        );
        assert_eq!(skill[&109].is_in_cool_time(51), duel);
        assert_eq!(
            skill[&100].static_data(10, Some(m)),
            if duel { 70 } else { 200 }
        );
        assert_eq!(
            skill[&86].level_data(7, 1, Some(m)),
            if duel { 44 } else { 88 }
        );
        assert_eq!(skill[&86].level_data(8, 1, Some(m)), 120);
        assert_eq!(
            skill[&87].level_data(8, 1, Some(m)),
            if duel { 380 } else { 760 }
        );
        assert_eq!(
            skill[&109].level_data(4, 1, Some(m)),
            if duel { 458 } else { 1526 }
        );
    }
    Ok(())
}

/// 72BDB6 的三个冷却分支，普通舒露露没有改良时不能取得 88 号的修正。
#[test]
fn witch_cool_times() -> Result<()> {
    let a = archive()?;
    for improved in [false, true] {
        let mut levels = vec![[28, 1], [43, 5], [85, 1], [88, 1], [92, 3], [95, 1]];
        if improved {
            levels.push([93, 1])
        }
        let mut p = player(&a, &levels, true)?;
        for (id, rate) in [(28, 20), (43, 20), (95, 20)] {
            let base = p.runtime.skills.skills[&id]
                .cool_time(-1, Some(&mut p.skill_environment.owner()))?;
            let result =
                super::super::buffs::cool_time(&p.runtime, &mut p.skill_environment, id, -1)?;
            assert_eq!(
                result,
                (improved || id != 43).then_some(base * (1000 - rate) / 1000)
            );
        }
    }
    Ok(())
}
