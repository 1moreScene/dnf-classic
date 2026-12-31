//! 战斗法师使用正式 CHR、SKL、状态队列、绑定键盘和双方物件表。
use super::*;
use crate::{
    character::{StateRequest, input::LogicalKey},
    collision::CollisionBox,
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;

/// 直接使用同版角色表，保留武器系数和技能装入顺序。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}
/// 原指令输出和成长规则由 tests/test_battle_mage.py 独立保存。
fn evidence() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(include_bytes!(
        "../../../../../../docs/pvf-script/evidence/battle-mage.json"
    ))?)
}
/// 双方角色使用相同身份。无色小晶块走背包的实际消费入口。
fn actor(a: &Archive, weapon: usize, skills: &[[u8; 2]], remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [330., 230., 0.], weapon, 0, 60, 3)?;
    p.install_skills(a, skills)?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = !remote;
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.objects.install_scene([0x111, 7], remote, [].into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 70,
            ..Default::default()
        });
    p.runtime.resources.facing = MovementDirection::Right;
    Ok(p)
}
/// 用 05 的统一接收入口切换动作。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 远端枪击到达受体控制席后，同一命中已经可以拦截死亡，下一次同步才发出状态九。
#[test]
fn battle_mage_spear_controlled_target() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    use dnf_protocol::peer::{SET_STATE, SetStatePacket};
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    let mut p = actor(&a, 1, &[[69, 1]], true)?;
    let mut t = actor(&a, 1, &[], false)?;
    t.runtime.network_identity = Some([0x111, 8]);
    let key = 0x0111_0008;
    t.update(0, &Default::default(), None)?;
    let state = CharacterState::for_job(MageState::DragonSpear);
    enter(&mut p, state, &[0])?;
    p.contact(&mut t, CollisionBox::from_bounds([355, 230, 10, 1, 1, 1]))?;
    assert!(p.holds_target(key));
    t.runtime.request_hp(0, true)?;
    assert_eq!(t.runtime.hp.value, 1);
    assert!(!t.runtime.hp.dead);
    let mut messages = vec![];
    p.sync_target_with(&mut t, key, &map, Some(&mut messages))?;
    let msg = messages
        .iter()
        .find(|m| m.opcode == SET_STATE)
        .context("missing state 9")?;
    let held = SetStatePacket::decode_body(&msg.body)?;
    assert_eq!(held.state, 9);
    assert_eq!(held.arguments, [0, 0]);
    enter(&mut p, state, &[2])?;
    p.sync_target_with(&mut t, key, &map, Some(&mut messages))?;
    assert!(t.runtime.common_skills.deferred_death.is_none());
    assert_eq!(t.runtime.hp.value, 0);
    assert!(t.runtime.hp.dead);
    Ok(())
}
/// 原技能放在第一个真实快捷键，按住和松开都经过采样。
fn key(p: &mut PlayerCharacter, id: i32) -> Result<i32> {
    let entries = &mut p.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|v| *v == Some(id))
        .context("missing shortcut")?;
    entries.swap(i, 0);
    Ok(p.skill_environment.bindings.shortcuts[0])
}
/// 检查主动等级、SP、上一等级和前置不足的不同拒绝结果。职业上限与莎兰的可学列表分别核验。
#[test]
fn battle_mage_learning() -> Result<()> {
    use crate::skill::learning::{load, maximum, prepare, teacher_limit};
    use dnf_protocol::{Character, skill::SkillInfo};
    let a = archive()?;
    let rows = evidence()?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 3,
        growth: 3,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let entries = rows["skills"].as_array().unwrap();
    assert_eq!(entries.len(), 25);
    for row in entries {
        let i = row["id"].as_u64().unwrap() as u8;
        let t = load(&a, 3, i)?;
        c.growth = 3;
        let normal = row["normal"].as_i64().unwrap() as i32;
        assert_eq!(maximum(&t, i, &c), Ok(normal));
        if normal == 0 {
            assert_eq!(teacher_limit(&t, 3), None);
            c.growth = 0x13;
        }
        let cap = normal.max(row["awakening"].as_i64().unwrap() as i32);
        assert_eq!(teacher_limit(&t, c.growth), Some(cap));
        assert_eq!(row["offered"], i != 185);
        let price = row["price"][0].as_u64().unwrap() as u16;
        let mut info = SkillInfo {
            sp: price,
            ..Default::default()
        };
        c.level = row["required"][0].as_u64().unwrap() as u8 - 1;
        assert_eq!(prepare(&t, i, &c, &info), Err(1250), "skill {i}");
        c.level += 1;
        for pair in row["prerequisites"].as_array().unwrap() {
            assert_eq!(prepare(&t, i, &c, &info), Err(13060));
            info.skills.push([
                info.skills.len() as u8,
                pair[0].as_u64().unwrap() as u8,
                pair[1].as_u64().unwrap() as u8,
            ]);
        }
        let learned =
            prepare(&t, i, &c, &info).map_err(|code| anyhow::anyhow!("skill {i}: {code}"))?;
        assert_eq!((learned.id, learned.level, learned.sp), (i, 1, 0));
        if price > 0 {
            info.sp -= 1;
            assert_eq!(prepare(&t, i, &c, &info), Err(770));
        }
        info.skills.push([learned.slot, i, cap as u8]);
        assert_eq!(prepare(&t, i, &c, &info), Err(1250));
    }
    Ok(())
}
/// 五个武器槽的动作、龙花霸、技能等级、指令折扣和蓄力截断均对照 EXE 结果。
#[test]
fn battle_mage_weapons() -> Result<()> {
    let a = archive()?;
    let rows = evidence()?;
    for weapon in 0..5 {
        let mut p = actor(
            &a,
            weapon,
            &[
                [1, 1],
                [5, 10],
                [10, 1],
                [13, 1],
                [39, 1],
                [40, 1],
                [65, 1],
                [66, 1],
                [68, 1],
                [69, 1],
                [83, 1],
            ],
            false,
        )?;
        for row in rows["weapon_costs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["weapon"] == weapon)
        {
            let i = row["skill"].as_i64().unwrap() as i32;
            let s = p.runtime.skills.skills.get_mut(&i).unwrap();
            s.command_advantage = row["command"].as_bool().unwrap();
            let mut owner = p.skill_environment.owner();
            assert_eq!(row["mp"], s.mp_cost(-1, Some(&mut owner))?, "{row}");
            assert_eq!(
                row["cool_time"],
                s.cool_time(-1, Some(&mut owner))?,
                "{row}"
            );
        }
        for i in 0..3 {
            enter(&mut p, CharacterState::NormalAttack, &[i])?;
            let body = p.runtime.resources.current_motion().unwrap().0;
            assert_eq!(
                (body.action, body.index),
                (ActionMotion::Extra, 9 + i as usize)
            );
            assert_eq!(p.runtime.action.attack_index, i);
        }
        enter(&mut p, CharacterState::Standing, &[])?;
        enter(&mut p, CharacterState::DashAttack, &[])?;
        for now in (10..1200).step_by(10) {
            p.update(now, &BTreeSet::new(), None)?;
            p.apply_local_notifications()?;
            assert_ne!(
                p.runtime.action.state.job::<MageState>(),
                Some(MageState::Tumble)
            );
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        for level in [1, 5, 20] {
            let mut p = actor(
                &a,
                weapon,
                &[[13, level], [65, level], [68, level], [69, level]],
                false,
            )?;
            p.runtime.resources.attributes.attack_speed = 800 + weapon as i32 * 100;
            for row in rows["attacks"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["level"] == level)
            {
                let id = row["skill"].as_u64().unwrap();
                let state = CharacterState::for_job(match id {
                    13 => MageState::Swing,
                    65 => MageState::PokeThrow,
                    68 => MageState::HandStrike,
                    _ => MageState::DragonSpear,
                });
                match id {
                    13 => enter(&mut p, state, &[13])?,
                    65 => {
                        enter(&mut p, state, &[0])?;
                        p.grab_contact([2, 3], CollisionBox::from_bounds([0; 6]));
                        p.apply_local_notifications()?;
                        assert_eq!(p.grab_target(), Some(0x20003));
                    }
                    68 => {
                        enter(&mut p, state, &[0, 68])?;
                        enter(&mut p, state, &[1, row["ms"].as_i64().unwrap() as i32])?;
                        // AD6F00 先按累计时间定位，ADA970 再逐帧截断。帧 8 仅有 1 ms，高攻速时会同刻进入帧 9。
                        let clock = p.runtime.resources.current_motion().unwrap().1;
                        let at = clock.GetFrameStartTime(8);
                        let mut sum = 0;
                        let expected = clock.clip.frames.iter().position(|f| {
                            sum += (f64::from(f.delay_ms) / f64::from(clock.speed_percent) * 100.)
                                as i32;
                            sum > at
                        });
                        assert_eq!(clock.frame, expected);
                        assert!(matches!(clock.frame, Some(8 | 9)));
                    }
                    _ => enter(&mut p, state, &[0])?,
                }
                let attack = &p.runtime.resources.motions.attack;
                assert_eq!(row["bonus"], attack.damage_bonus, "{row}");
                if id == 13 {
                    assert_eq!(row["push"], attack.push_aside);
                }
                if matches!(id, 13 | 68) {
                    assert_eq!(row["lift"], attack.lift_up);
                }
                enter(&mut p, CharacterState::Standing, &[])?;
            }
        }
    }
    Ok(())
}
/// 准备期提前放开、指令发动、满蓄、命中停顿和返程，镜像席只按阶段推进。
#[test]
fn battle_mage_strength() -> Result<()> {
    let a = archive()?;
    for command in [false, true] {
        for early in [false, true] {
            let mut p = actor(&a, 0, &[[68, 1]], false)?;
            let mut other = actor(&a, 0, &[[68, 1]], true)?;
            let shortcut = key(&mut p, 68)?;
            let bindings = &p.skill_environment.bindings;
            let k = if command {
                bindings.keys[&(LogicalKey::Skill as i32)].key
            } else {
                shortcut
            };
            let left = bindings.keys[&(LogicalKey::Left as i32)].key;
            let right = bindings.keys[&(LogicalKey::Right as i32)].key;
            let mut dev = BindingInputContext::default();
            let mut charging = None;
            let mut steps = vec![];
            for now in (10..=4800).step_by(10) {
                dev.primary.set_key(left, command && now == 10);
                dev.primary
                    .set_key(right, command && matches!(now, 30 | 50));
                dev.primary.set_key(
                    k,
                    now >= 70
                        && now
                            < if early {
                                80
                            } else {
                                charging.map_or(5000, |t| t + 1080)
                            },
                );
                let keys = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                p.update(now, &keys, None)?;
                other.update(now, &BTreeSet::new(), None)?;
                if let Some(q) = p.runtime.pending_request().cloned() {
                    if q.state.job::<MageState>() == Some(MageState::HandStrike) {
                        steps.push(q.arguments[0]);
                        if q.arguments[0] == 1 {
                            assert_eq!(q.arguments[1] >= 1000, !early, "{q:?}");
                        }
                    }
                    other.receive_state(&q)?;
                }
                p.apply_local_notifications()?;
                if now == 70 {
                    assert_eq!(steps, [0], "command={command}");
                }
                if steps == [0]
                    && charging.is_none()
                    && p.runtime.resources.motions.motion_snapshot().unwrap().frame == 7
                {
                    charging = Some(now);
                    if !early {
                        p.runtime.pause_for_hit(50)?;
                        other.runtime.pause_for_hit(50)?;
                    }
                }
                if !early && charging.is_some_and(|t| now - t == 1060) {
                    assert_eq!(p.skill_hold(68).unwrap().progress, 1.);
                }
                if steps == [0, 1] {
                    assert_eq!(
                        p.runtime.resources.motions.attack.damage_bonus,
                        other.runtime.resources.motions.attack.damage_bonus
                    );
                }
                if steps.len() == 3 && p.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert_eq!(steps, [0, 1, 2]);
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert_eq!(other.runtime.action.state, p.runtime.action.state);
            assert_eq!(p.runtime.position()[2], 0);
            assert!(!p.skill_hold(68).unwrap().active);
        }
    }
    Ok(())
}
/// 快捷键进入所有近战独立动作，模拟实际交付和未命中，逐帧将 05、1A、15h 送给接收席。
#[test]
fn battle_mage_peer() -> Result<()> {
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let mixed = [110055, 170055, 230055, 290055, 350055, 400282, 410282, 420282, 700015];
    for (id, hit, ids, expected) in [
        (13, false, &[][..], 0),
        (65, false, &[], 0),
        (65, true, &[], 0),
        (66, true, &[], 0),
        (69, false, &[], 0),
        (69, true, &[], 7),
        (69, true, &[110023], 8),
        (69, true, &[680007], 9),
        (69, true, &mixed, 17),
        (69, false, &mixed, 0),
    ] {
        let gear = rules.test_gear(&a, &catalog, 3, ids)?;
        let weapon = if ids.is_empty() { 1 } else { gear.weapon_kind };
        let mut p = actor(&a, weapon, &[[id, 1]], false)?;
        let mut peer = actor(&a, weapon, &[[id, 1]], true)?;
        for caster in [&mut p, &mut peer] {
            gear.install_modifiers(&mut caster.skill_environment.modifier);
            gear.install_attacks(&mut caster.runtime.resources);
        }
        let k = key(&mut p, id.into())?;
        let mut dev = BindingInputContext::default();
        let mut phases = vec![];
        let mut objects = vec![];
        let mut repeated = 0;
        let mut contact = false;
        let mut direct = 0;
        let target = [0x112, 8];
        for now in (10..=9000).step_by(10) {
            dev.primary
                .set_key(k, now == 10 || id == 66 && now % 80 == 0);
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut dev, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            peer.update(now, &BTreeSet::new(), None)?;
            let frame = p
                .runtime
                .resources
                .motions
                .motion_snapshot()
                .map_or(-1, |v| v.frame);
            if hit && !contact && matches!(id, 65 | 69) && frame >= if id == 65 { 5 } else { 8 } {
                let pos = [450, 230, 0];
                let bounds = CollisionBox::from_bounds([450, 230, 0, 1, 1, 1]);
                p.mage_melee_contact(bounds, pos, Some(target))?;
                p.grab_contact(target, bounds);
                if id == 69 {
                    peer.grab_contact(target, bounds);
                }
                contact = true;
            }
            if let Some(q) = p.runtime.pending_request().cloned() {
                if q.state.job::<MageState>().is_some() {
                    phases.push(q.arguments.clone());
                }
                if let Some(t) = peer.peer_grab_request(q.state.native_code() as u8, &q.arguments) {
                    assert_eq!(t, target);
                    assert!(peer.bind_peer_grab(t, q.state.native_code() as u8));
                }
                peer.receive_state(&q)?;
            }
            let mut outputs = vec![];
            p.apply_notifications(Some(&mut outputs))?;
            if now == 10 {
                assert!(!phases.is_empty(), "no keyboard entry for {id}");
            }
            for msg in outputs
                .into_iter()
                .filter(|m| m.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT)
            {
                let packet = dnf_protocol::peer::SkillEffectPacket::<2>::decode_body(&msg.body)?;
                assert!(peer.receive_mage_effect(packet)?);
                repeated += 1;
            }
            if id == 65 && p.direct_contact(target, 230).is_some() {
                assert!(peer.receive_direct(target));
                assert!(!peer.receive_direct(target));
                assert!(p.direct_contact(target, 230).is_none());
                direct += 1;
            }
            let mut msgs = vec![];
            p.objects.publish_creations(1, &mut msgs)?;
            for msg in msgs
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            {
                assert!(!peer.receive_mage_stationary_body(&msg.body, 0, now)?);
                let mut bad = msg.body.clone();
                *bad.last_mut().unwrap() ^= 1;
                assert!(!peer.receive_mage_stationary_body(&bad, 1, now)?);
                assert!(peer.receive_mage_stationary_body(&msg.body, 1, now)?);
                assert!(!peer.receive_mage_stationary_body(&msg.body, 1, now)?);
                let obj = peer.objects.instances.last().unwrap();
                objects.push(obj.definition.index);
                let mine = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.network_identity() == obj.network_identity())
                    .unwrap();
                assert_eq!(obj.position(), mine.position());
                assert_eq!(obj.body_scale(), mine.body_scale());
                assert_eq!(
                    obj.attack.as_ref().unwrap().damage,
                    mine.attack.as_ref().unwrap().damage
                );
            }
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "{phases:?}"
        );
        assert_eq!(p.runtime.action.state, peer.runtime.action.state);
        assert_eq!(p.grab_target(), None);
        match id {
            13 => assert_eq!(phases, [vec![13]]),
            65 if hit => {
                assert_eq!(direct, 1);
                assert_eq!(objects, [23028]);
            }
            66 => {
                assert_eq!(phases, [vec![0], vec![1], vec![2]]);
                assert!(repeated > 0);
            }
            69 if hit => {
                let n = expected;
                assert_eq!(phases, [vec![0], vec![1], vec![2]]);
                assert_eq!(objects.len(), n + 1);
                assert!(objects[..n].iter().all(|v| *v == 23031));
                assert_eq!(objects[n], 23032);
            }
            _ => {
                assert!(objects.is_empty());
                assert!(!contact);
            }
        }
    }
    Ok(())
}
/// 72C927 的魔法护盾强化以已经舍入的 MP 消耗为基数，MP 不够时走原余额分支。
#[test]
fn battle_mage_shield() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    let a = archive()?;
    let rows = evidence()?;
    for level in [1, 4, 10] {
        let mut p = actor(&a, 0, &[[37, level], [60, 1]], false)?;
        enter(&mut p, CharacterState::Buff, &[37])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(p.runtime.common_skills.active(37));
        for row in rows["shield"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["level"] == level)
        {
            let n = |k: &str| row[k].as_i64().unwrap() as i32;
            p.usage.mp.value = n("mp");
            assert_eq!(
                p.remaining_damage_percent(n("damage"))?,
                Some(n("remaining")),
                "{row}"
            );
            assert_eq!(p.usage.mp.value, n("mp") - n("spent"), "{row}");
        }
    }
    Ok(())
}
/// 72CDA0 的五个取消被动与 736DC0 的龙牙命中窗口是两条独立路径。
#[test]
fn battle_mage_cancel() -> Result<()> {
    let a = archive()?;
    let pairs = [(4, 71), (12, 34), (13, 72), (14, 33), (65, 70)];
    for enabled in [false, true] {
        let skills = pairs
            .iter()
            .flat_map(|&(s, p)| [[s, 1], [p, u8::from(enabled)]])
            .collect::<Vec<_>>();
        let mut p = actor(&a, 0, &skills, false)?;
        enter(&mut p, CharacterState::NormalAttack, &[0])?;
        p.runtime.refresh_availability(&super::super::CNMage)?;
        for (skill, _) in pairs {
            assert_eq!(
                p.runtime.skills.skills[&i32::from(skill)].enabled_for_state,
                enabled
            );
        }
        enter(&mut p, CharacterState::for_job(MageState::Thrust), &[4])?;
        p.runtime.refresh_availability(&super::super::CNMage)?;
        for id in [12, 13, 14, 65] {
            assert!(!p.runtime.skills.skills[&id].enabled_for_state);
        }
        p.mage_melee_contact(
            CollisionBox::from_bounds([400, 230, 0, 3, 3, 3]),
            [400, 230, 0],
            None,
        )?;
        for id in [12, 13, 14] {
            assert!(p.runtime.skills.skills[&id].enabled_for_state);
        }
        assert!(!p.runtime.skills.skills[&65].enabled_for_state);
    }
    Ok(())
}
/// 取消蓄力后不能沿用暂停、声音或霸体，也不能接受之前的攻击阶段。
#[test]
fn battle_mage_interrupted() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 2, &[[68, 1], [14, 5], [13, 1], [20, 1]], true)?;
    let state = CharacterState::for_job(MageState::HandStrike);
    enter(&mut p, state, &[0, 68])?;
    for t in (10..=1800).step_by(10) {
        p.update(t, &Default::default(), None)?;
    }
    assert_eq!(p.skill_hold(68).unwrap().progress, 1.);
    enter(&mut p, CharacterState::Standing, &[])?;
    assert!(!p.skill_hold(68).unwrap().active);
    assert!(
        p.effects
            .animations
            .iter()
            .all(|l| !l.attached || !l.path.contains("strengthhandstrike"))
    );
    enter(&mut p, state, &[0, 14])?;
    assert!(p.skill_hold(14).unwrap().active);
    enter(&mut p, CharacterState::Standing, &[])?;
    let swing = CharacterState::for_job(MageState::Swing);
    enter(&mut p, swing, &[13])?;
    assert!(p.whip_effect(true).is_none());
    enter(&mut p, CharacterState::Standing, &[])?;
    enter(&mut p, swing, &[20])?;
    assert!(p.whip_effect(true).is_some());
    enter(&mut p, swing, &[13])?;
    assert!(p.whip_effect(true).is_none());
    enter(&mut p, swing, &[20])?;
    assert!(p.whip_effect(true).is_some());
    enter(&mut p, state, &[0, 14])?;
    enter(&mut p, state, &[0, 68])?;
    assert!(p.skill_hold(68).unwrap().active);
    assert!(!p.skill_hold(14).unwrap().active);
    enter(&mut p, state, &[0, 14])?;
    assert!(p.skill_hold(14).unwrap().active);
    assert!(!p.skill_hold(68).unwrap().active);
    Ok(())
}

/// 战斗法师和普通皮甲分别按 4E24F0 顺序选择。场景四重读各技能自己的决斗表并启动指定冷却。
#[test]
fn battle_mage_armor_and_pvp() -> Result<()> {
    use crate::character::mastery::ArmorChange;
    let a = archive()?;
    let fields = dnf_pvf::equipment::ItemFields::parse(
        &a.read("equipment/character/common/jacket/leather/coat_dragonhide.equ")?,
    )?;
    let armor = |ids: &[i32]| ArmorChange::for_item(&a, 3, 11, &fields, 0, |id| ids.contains(&id));
    let (id, stats) = armor(&[67, 185])?.unwrap();
    assert_eq!(id, Some(67));
    assert!(
        stats.strength > 0. && stats.intelligence > 0. && stats.mp_regen > 0. && stats.cast > 0.
    );
    assert_eq!(armor(&[67])?.unwrap().1, stats);
    assert_eq!(armor(&[185])?.unwrap().0, Some(185));
    assert!(armor(&[])?.is_none());
    let mut p = actor(
        &a,
        1,
        &[[13, 1], [65, 1], [66, 1], [68, 1], [69, 1], [83, 1]],
        false,
    )?;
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
        for (id, ordinary, arena, start) in [
            (13, 350, 175, 0),
            (65, 220, 200, 0),
            (66, 70, 30, 20000),
            (68, 400, 245, 20000),
            (69, 350, 140, 40000),
            (83, 40000, 20000, 90000),
        ] {
            let s = &p.runtime.skills.skills[&id];
            assert_eq!(
                s.level_data(0, 1, None),
                if duel { arena } else { ordinary },
                "{id}"
            );
            assert_eq!(
                s.start_cool_time_ms(-1),
                if duel { start } else { 0 },
                "{id}"
            );
            assert_eq!(s.isInCoolTime(51), duel && start > 0, "{id}");
        }
        for (state, args, skill) in [
            (MageState::Swing, vec![13], 13),
            (MageState::DragonSpear, vec![0], 69),
        ] {
            let expected = p.runtime.skills.skills[&skill]
                .attack_percent(0, Some(&mut p.skill_environment.modifier));
            enter(&mut p, CharacterState::for_job(state), &args)?;
            assert_eq!(
                p.runtime.resources.motions.attack.damage_bonus,
                expected - 100
            );
            enter(&mut p, CharacterState::Standing, &[])?;
        }
    }
    Ok(())
}

/// 复用同一角色的动画槽反复穿脱，逐件核验 20 件散件、8/9 件档位和两种武器。
#[test]
fn equipment_completion_spear_swap() -> Result<()> {
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let mut p = actor(&a, 1, &[[69, 1]], true)?;
    let mixed = [110055, 170055, 230055, 290055, 350055, 400282, 410282, 420282, 700015];
    let mut set = vec![110115, 170115, 230115, 290115, 350115, 400532, 410532, 420532];
    let mut cases = vec![(mixed.to_vec(), 17), (vec![], 7), (set.clone(), 7)];
    for weapon in [680029, 700029] {
        set.push(weapon);
        cases.push((set.clone(), 9));
        set.pop();
    }
    for id in [110023, 110055, 170023, 170055, 230023, 230055, 290023, 290055, 350023, 350055,
               400122, 400282, 410122, 410282, 420122, 420282, 680007, 680015, 700007, 700015] {
        cases.push((vec![id], if id >= 680007 { 9 } else { 8 }));
    }
    cases.push((mixed.to_vec(), 17));
    let state = CharacterState::for_job(MageState::DragonSpear);
    let mut capacity = None;
    for (ids, n) in cases {
        let gear = rules.test_gear(&a, &catalog, 3, &ids)?;
        gear.install_modifiers(&mut p.skill_environment.modifier);
        assert_eq!(p.runtime.skills.skills[&69].static_data(0, Some(&mut p.skill_environment.modifier)), n, "{ids:?}");
        enter(&mut p, state, &[0])?;
        enter(&mut p, state, &[1])?;
        let attached = |p: &PlayerCharacter| p.effects.animations.iter()
            .filter(|layer| layer.attached && layer.path.contains("/dragonspear/chaser")).count();
        assert_eq!(attached(&p), 2 * n as usize, "{ids:?}");
        let slots = p.effects.animations.len();
        assert_eq!(*capacity.get_or_insert(slots), slots);
        enter(&mut p, state, &[2])?;
        assert_eq!(attached(&p), 0);
        enter(&mut p, CharacterState::Standing, &[])?;
    }
    Ok(())
}
