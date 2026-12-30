//! 区分 +648 对新穿戴请求的限制与 +43C 对已经到达的武器更新。
//! 后者可能落在不可主动换装的阶段，这里直接走实际职业资料切换入口。
use super::GunnerState;
use crate::{
    character::{input::LogicalKey, state::CharacterState},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, PassiveObjectPacket, SkillEffectPacket};
use dnf_pvf::{Archive, character::Document};

/// 通过当前客户端归档装配技能和职业对象。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 激光炮需学习蓄电技能才进入蓄力阶段。
fn learned(skill: u8) -> Vec<[u8; 2]> {
    let mut learned = vec![[skill, 1]];
    if skill == 39 {
        learned.push([41, 1]);
    }
    learned
}

/// 仿照角色详情重发，先重算穿戴技能，再安装枪型。已进入的动作和已支付的 MP 都应保留。
fn update_weapon(
    p: &mut PlayerCharacter,
    a: &Archive,
    doc: &Document,
    skill: u8,
    kind: usize,
) -> Result<()> {
    let before = (p.runtime.action.state, p.usage.mp.value);
    p.install_skills_with_equipment(a, &learned(skill), &[])?;
    p.change_weapon(a, doc, kind)?;
    assert_eq!((p.runtime.action.state, p.usage.mp.value), before);
    Ok(())
}

/// 通过正式技能、材料和快捷栏装配控制席或观察席。动作从玩家按键发起。
fn actor(a: &Archive, job: u8, kind: usize, skill: u8, remote: bool) -> Result<PlayerCharacter> {
    let growth = match skill {
        9 | 15 | 51 | 64 | 72 | 100 => 1,
        _ => 2,
    };
    let mut p = PlayerCharacter::load_job(a, job, [600., 300., 0.], kind, 0, 60, growth)?;
    let owner = [0x111, 10000];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &learned(skill))?;
    let entries = &mut p.runtime.skill_input.entries;
    let pos = entries
        .iter()
        .position(|v| *v == Some(skill.into()))
        .context("missing skill slot")?;
    entries.swap(0, pos);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 原快捷栏、方向键和攻击键走同一采样器。角色通知由调用者交付，便于验证 1A 与 15 到达顺序。
fn sample(
    p: &mut PlayerCharacter,
    t: i32,
    shortcut: bool,
    button: Option<LogicalKey>,
) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], shortcut);
    if let Some(key) = button {
        keys.primary.set_key(b.keys[&(key as i32)].key, true);
    }
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 两席推进至同一时刻。接收席只从动作、技能效果和枪弹通知还原这次射击。
fn deliver(
    p: &mut PlayerCharacter,
    q: &mut PlayerCharacter,
    t: i32,
    skill: u8,
    shots: &mut Vec<PassiveObjectPacket>,
) -> Result<usize> {
    q.update(t, &Default::default(), None)?;
    let pending = p.runtime.pending_request().cloned();
    let mut out = Vec::new();
    p.apply_notifications(Some(&mut out))?;
    let mut effects = 0;
    for packet in out.into_iter().filter(|m| m.opcode == CHANGE_SKILL_EFFECT) {
        match skill {
            15 => assert!(q.receive_walk_shoot(SkillEffectPacket::decode_body(&packet.body)?)),
            73 => {
                let release = SkillEffectPacket::<4>::decode_body(&packet.body)?;
                assert!(q.receive_cannon_release(release.clone()));
                assert!(!q.receive_cannon_release(release));
            }
            _ => panic!("unexpected skill effect for {skill}"),
        }
        effects += 1;
    }
    if let Some(request) = pending {
        q.receive_state(&request)?;
    }
    for object in &mut p.objects.instances {
        if let Some(packet) = object.take_creation(0x111) {
            q.receive_passive(packet.clone())?;
            shots.push(packet);
            let other = q
                .objects
                .instances
                .last()
                .context("missing received bullet")?;
            assert_eq!(other.definition.index, object.definition.index);
            assert_eq!(other.piercing_power, object.piercing_power);
        }
    }
    Ok(effects)
}

/// 724D08 仅在起手前核对手炮。724DEB…724ED7 收到在途换枪结果后仍按发动键组松开或超时。
#[test]
fn gunner_switch_profession_cannon() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, doc) = Document::for_job(&a, job)?;
        for auto in [false, true] {
            let mut p = actor(&a, job, 3, 73, false)?;
            let mut q = actor(&a, job, 3, 73, true)?;
            let mut changed = false;
            let mut count = 0;
            let mut shots = Vec::new();
            for now in (1..=6001).step_by(10) {
                sample(&mut p, now, !changed || auto, None)?;
                count += deliver(&mut p, &mut q, now, 73, &mut shots)?;
                if !changed
                    && p.skill_hold(73)
                        .is_some_and(|h| h.active && h.progress > 0.)
                {
                    assert!(!p.can_change_equipment(9));
                    changed = true;
                    for player in [&mut p, &mut q] {
                        update_weapon(player, &a, &doc, 73, 0)?;
                    }
                    assert!(p.skill_hold(73).is_some_and(|h| h.active));
                }
                if changed && p.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert!(changed);
            assert_eq!(count, 1);
            assert_eq!(shots.len(), 1);
            assert_eq!(shots[0].index, 22238);
            assert_eq!(shots[0].data[0], u8::from(auto));
            for player in [&mut p, &mut q] {
                assert_eq!(player.runtime.action.state, CharacterState::Standing);
                assert!(!player.skill_hold(73).is_some_and(|h| h.active));
            }
        }
    }
    Ok(())
}

/// 724A2E 提交第一方向，712872 先计数再保存 S(4+枪型)。首发前换成手炮不能使已提交的方向报错。
#[test]
fn gunner_switch_profession_multi() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, doc) = Document::for_job(&a, job)?;
        for before_first in [false, true] {
            let mut p = actor(&a, job, 0, 72, false)?;
            let mut q = actor(&a, job, 0, 72, true)?;
            let limit = p.runtime.skills.skills[&72].static_data(4, None) as usize;
            let mut changed = false;
            let mut shots = Vec::new();
            for now in (1..=8001).step_by(10) {
                sample(
                    &mut p,
                    now,
                    now == 1,
                    (now % 40 == 11).then_some(LogicalKey::Right),
                )?;
                deliver(&mut p, &mut q, now, 72, &mut shots)?;
                if !changed && (before_first || !shots.is_empty()) {
                    assert_eq!(
                        p.runtime.action.state.job::<GunnerState>(),
                        Some(GunnerState::MultiHeadShot)
                    );
                    assert!(!p.can_change_equipment(9));
                    changed = true;
                    for player in [&mut p, &mut q] {
                        update_weapon(player, &a, &doc, 72, 3)?;
                    }
                }
                if changed && p.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert!(changed);
            if before_first {
                assert_eq!(shots.len(), 1);
                assert_eq!(shots[0].index, 22010);
            } else {
                assert_eq!(shots.len(), limit);
                assert_eq!(shots[0].index, 22001);
                assert!(shots[1..].iter().all(|shot| shot.index == 22010));
            }
            for player in [&p, &q] {
                assert_eq!(player.runtime.action.state, CharacterState::Standing);
            }
        }
    }
    Ok(())
}

/// 710A22 入场限定弹数，708873 触发单发，71E1DE 取本次枪械发射器。第二发后应按原余量收招。
#[test]
fn gunner_switch_profession_walk() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, doc) = Document::for_job(&a, job)?;
        let mut p = actor(&a, job, 0, 15, false)?;
        let mut q = actor(&a, job, 0, 15, true)?;
        for player in [&mut p, &mut q] {
            player
                .runtime
                .skills
                .skills
                .get_mut(&15)
                .unwrap()
                .data
                .level_info[3][0] = 2;
        }
        let mut shots = Vec::new();
        let mut count = 0;
        let mut changed = false;
        for now in (1..=4001).step_by(10) {
            sample(
                &mut p,
                now,
                now == 1,
                (now % 100 == 11).then_some(LogicalKey::Attack),
            )?;
            count += deliver(&mut p, &mut q, now, 15, &mut shots)?;
            if !changed && shots.len() == 1 {
                assert!(!p.can_change_equipment(9));
                changed = true;
                for player in [&mut p, &mut q] {
                    update_weapon(player, &a, &doc, 15, 4)?;
                }
            }
            if changed && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(count, 2);
        assert_eq!(
            shots.iter().map(|shot| shot.index).collect::<Vec<_>>(),
            [22001, 22013]
        );
        for player in [&p, &q] {
            assert_eq!(player.runtime.action.state, CharacterState::Standing);
        }
    }
    Ok(())
}

/// 已在途的手炮更新有两处原版中断门。723AF1 检查准备段，722CCF 检查地面走射。
#[test]
fn gunner_switch_profession_desperado() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 2)?;
    for stage in [GunnerState::Desperado, GunnerState::WalkShoot] {
        let mut p = actor(&a, 2, 0, 64, false)?;
        let mut changed = false;
        for now in (1..=4001).step_by(10) {
            sample(&mut p, now, now == 1, None)?;
            p.apply_local_notifications()?;
            if changed {
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                assert!(p.can_change_equipment(9));
                break;
            }
            if p.runtime.action.state.job::<GunnerState>() == Some(stage) {
                assert!(!p.can_change_equipment(9));
                update_weapon(&mut p, &a, &doc, 64, 3)?;
                changed = true;
            }
        }
        assert!(changed);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 6FE990 允许状态 45、49。720241 待发时收到新武器后仍使用双枪极舞刃的独立 22275。
#[test]
fn gunner_switch_profession_twin() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 5)?;
    let mut p = actor(&a, 5, 0, 100, false)?;
    let mut attack = false;
    let mut shot = None;
    for now in (1..=6001).step_by(10) {
        let press = now > 1 && !attack && p.runtime.action.state == CharacterState::Standing;
        sample(&mut p, now, now == 1, press.then_some(LogicalKey::Attack))?;
        p.apply_local_notifications()?;
        if now == 1 {
            assert_eq!(
                p.runtime.action.state.job::<GunnerState>(),
                Some(GunnerState::TwinStart)
            );
            assert!(p.can_change_equipment(9));
            update_weapon(&mut p, &a, &doc, 100, 3)?;
        }
        if press {
            attack = true;
            assert_eq!(
                p.runtime.action.state.job::<GunnerState>(),
                Some(GunnerState::TwinGun)
            );
            assert!(p.can_change_equipment(9));
            update_weapon(&mut p, &a, &doc, 100, 4)?;
        }
        for o in &p.objects.instances {
            assert_eq!(o.definition.index, 22275);
            assert_eq!(*shot.get_or_insert(o.id), o.id);
        }
        if attack && p.runtime.action.state == CharacterState::Standing {
            break;
        }
    }
    assert!(shot.is_some());
    assert!(p.runtime.common_skills.active(100));
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    Ok(())
}

/// 26、30、36、41、44 和释放前的施法状态允许发起武器更换。检查各技能专用物件与收招。
#[test]
fn gunner_switch_profession_independent() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, doc) = Document::for_job(&a, job)?;
        let awakening = if job == 2 { (54, 22211) } else { (97, 22270) };
        let bomb = if job == 2 { 22240 } else { 22260 };
        for (skill, expected) in [
            (12, 22200),
            (13, 22201),
            (36, 22204),
            (39, 22017),
            (40, 22203),
            (45, 22206),
            (51, 22254),
            (71, 22237),
            (75, bomb),
            awakening,
        ] {
            let mut p = actor(&a, job, 0, skill, false)?;
            let mut ids = std::collections::BTreeSet::new();
            let mut changed = false;
            for now in (1..=15001).step_by(10) {
                let hold = matches!(skill, 13 | 36 | 39) && now < 1001;
                sample(&mut p, now, now == 1 || hold, None)?;
                p.apply_local_notifications()?;
                if !changed
                    && (skill != 39
                        || p.skill_hold(39)
                            .is_some_and(|h| h.active && h.progress > 0.))
                {
                    let current = p.runtime.action.state;
                    assert_ne!(current, CharacterState::Standing, "{job}/{skill}");
                    assert!(p.can_change_equipment(9), "{job}/{skill} {current:?}");
                    update_weapon(&mut p, &a, &doc, skill, 3)?;
                    changed = true;
                }
                for o in &p.objects.instances {
                    if o.definition.index == expected {
                        ids.insert(o.id);
                    }
                }
                if changed && !ids.is_empty() && p.runtime.action.state == CharacterState::Standing
                {
                    break;
                }
            }
            assert!(changed, "{job}/{skill} did not change");
            assert!(!ids.is_empty(), "{job}/{skill} missing {expected}");
            if skill != 12 {
                assert_eq!(ids.len(), if skill == 51 { 2 } else { 1 }, "{job}/{skill}");
            }
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Standing,
                "{job}/{skill}"
            );
        }
    }
    Ok(())
}

/// 71CE27 在乱射、枪舞中每发使用当时的枪械，已经发出的范围弹保留原物件。
#[test]
fn gunner_switch_profession_dance() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, doc) = Document::for_job(&a, job)?;
        let mut p = actor(&a, job, 0, 9, false)?;
        let mut shots = Vec::new();
        let mut changed = false;
        for now in (1..=6001).step_by(10) {
            sample(&mut p, now, now == 1, None)?;
            p.apply_local_notifications()?;
            for o in &mut p.objects.instances {
                if let Some(packet) = o.take_creation(0x111) {
                    shots.push(packet.index);
                }
            }
            if !changed && shots.len() == 1 {
                assert_eq!(
                    p.runtime.action.state.job::<GunnerState>(),
                    Some(GunnerState::RandomShoot)
                );
                assert!(!p.can_change_equipment(9));
                update_weapon(&mut p, &a, &doc, 9, 4)?;
                assert_eq!(p.objects.instances.last().unwrap().definition.index, 22001);
                changed = true;
            }
            if changed && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert!(shots.len() > 1);
        assert_eq!(shots[0], 22001);
        assert!(shots[1..].iter().all(|&id| id == 22013));
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}
