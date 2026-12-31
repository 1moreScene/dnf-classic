//! 施法者按快捷键出手，观察者只消费状态与 OBJ。每次从本地 PVF 重载原表。
use super::*;
use crate::{
    character::{
        StateRequest, active_status::ActiveStatus, casting::Casting, equipment::EquipmentRules,
        state::CharacterState,
    },
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification},
};
use dnf_pvf::{character::Document, equipment::Catalog, parameter::EtcParameterDocument};

/// 本机脚本与频道使用同一份归档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 使用同一施法者身份创建两个独立的运行实例。远端的移动同步故意落后一段距离。
fn actor(a: &Archive, id: i32, level: u8, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, 2)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = local;
    p.objects.install_scene(owner, !local, [].into());
    p.install_skills(a, &[[id as u8, level]])?;
    p.runtime.skill_input.entries[0] = Some(id);
    p.update(0, &Default::default(), None)?;
    if !local {
        p.runtime.physics.axes[0].position += 6.;
    }
    Ok(p)
}

/// 与桌面和触控快捷键共用输入映射、消耗和冷却。
fn frame(p: &mut PlayerCharacter, now: i32, pressed: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], pressed);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    p.objects.advance(now, p.runtime.position(), true)
}

/// 按 05h 的准备和出手参数走职业分派。
fn cast(p: &mut PlayerCharacter, args: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 读取该角色有效技能表，用 S0 作为释放时间。
fn prepare(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let s = &p.runtime.skills.skills[&id];
    let m = &mut p.skill_environment.modifier;
    let args = Casting::arguments(id, s.casting_time(m), s.static_data(0, Some(m)), 2);
    cast(p, args.to_vec())
}

/// 检查准备和释放分别挂两层，退出时不得留下角色特效。
fn attached(p: &PlayerCharacter) -> Vec<&str> {
    p.effects
        .animations
        .iter()
        .filter(|v| v.attached && v.path.contains("grasphandofanger"))
        .map(|v| v.path.rsplit('/').next().unwrap())
        .collect()
}

/// 一份 15h 只消费一次。施法席、壳体、附加区和所属对象必须一致，04h 偏差不改变命中位置。
fn receive<const N: usize>(p: &mut PlayerCharacter, body: &[u8], now: i32) -> Result<()> {
    let event = StationaryObjectPacket::<N>::decode_body(body)?;
    let mut bad = event.clone();
    bad.data[N - 1] ^= 1;
    assert!(!p.receive_skill_object(bad, 0, now)?);
    let mut wrong = event.clone();
    wrong.owner = Some([0x112, 12]);
    assert!(!p.receive_skill_object(wrong, 0, now)?);
    assert!(!p.receive_skill_object(event.clone(), 1, now)?);
    assert!(p.receive_skill_object(event.clone(), 0, now)?);
    assert!(!p.receive_skill_object(event.clone(), 0, now)?);
    assert_eq!(
        p.objects.instances[0].position(),
        event.position.map(i32::from)
    );
    assert_eq!(p.objects.instances[0].peer_id, Some(event.identity));
    Ok(())
}

/// 两种朝向各保留同一创建编号。验证束缚只在第二击安装，法阵双轴翻转只落在后两层。
#[test]
fn priest_area_release_and_peer() -> Result<()> {
    let a = archive()?;
    for id in [HAND, AREA] {
        for right in [true, false] {
            let mut local = actor(&a, id, 4, true)?;
            let mut remote = actor(&a, id, 4, false)?;
            for p in [&mut local, &mut remote] {
                p.runtime.resources.facing = if right {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                let modification = |index, amount| SkillModification {
                    job: 4,
                    skill: id,
                    index,
                    operation: 0,
                    amount,
                    source: SkillDataSource::LevelInfo,
                    mode: 3,
                };
                p.skill_environment.modifier.slots[9]
                    .equipment
                    .push(modification(1, 7));
                p.skill_environment.modifier.slots[9]
                    .appendage
                    .push(modification(3, 3));
            }
            prepare(&mut remote, id)?;
            frame(&mut local, 1, true)?;
            let now_cast = local.runtime.casting.context("missing local casting")?;
            assert_eq!(now_cast.skill, id);
            assert!(local.objects.instances.is_empty());
            if id == HAND {
                assert_eq!(attached(&local), ["cast1.ani", "cast2.ani"]);
            }
            let mut now = 1;
            while local.objects.instances.is_empty() && now < 2000 {
                now += 10;
                frame(&mut local, now, false)?;
            }
            assert_eq!(local.objects.instances.len(), 1);
            cast(&mut remote, vec![1])?;
            if id == HAND {
                for p in [&local, &remote] {
                    assert_eq!(attached(p), ["blast1.ani", "blast2.ani"]);
                }
            }
            assert!(remote.objects.instances.is_empty());
            let mut wire = vec![];
            local.objects.publish_creations(0, &mut wire)?;
            assert_eq!(wire.len(), 1);
            if id == HAND {
                receive::<16>(&mut remote, &wire[0].body, now)?;
            } else {
                receive::<10>(&mut remote, &wire[0].body, now)?;
            }
            let obj = &local.objects.instances[0];
            let peer = &remote.objects.instances[0];
            assert_eq!(obj.peer_id, peer.peer_id);
            assert_eq!(obj.position(), peer.position());
            assert_eq!(obj.motion.right, right);
            let s = &local.runtime.skills.skills[&id];
            let m = &mut local.skill_environment.modifier;
            let second = s.fixed_damage(1, Some(m));
            assert_eq!(second, s.fixed_damage(1, None) + 7);
            let l2 = s.level_data(2, s.level, Some(m));
            let l3 = s.level_data(3, s.level, Some(m));
            assert_eq!(l3, s.level_data(3, s.level, None) + 3);
            let dx = if id == HAND { 60 } else { l3 / 2 + 20 };
            assert_eq!(
                obj.position(),
                [
                    300 + if right { dx } else { -dx },
                    300,
                    if id == HAND { 60 } else { 0 }
                ]
            );
            for o in [obj, peer] {
                let atk = o.attack.as_ref().unwrap();
                assert_eq!(atk.weapon_damage_apply, id == AREA);
                if id == HAND {
                    assert_eq!(atk.damage, s.fixed_damage(0, Some(m)) as f32);
                    assert_eq!(atk.hit_wav, "GHOANGER_HIT_01");
                    assert!(atk.active_status.iter().all(|v| v.status == 18));
                    assert_eq!(o.object_layers().len(), 2);
                } else {
                    let ratio = s.attack_percent(0, Some(m));
                    assert_eq!(
                        (atk.damage_bonus, atk.damage, atk.lift_up),
                        (ratio - 100, (second * 100 / ratio) as f32, l2)
                    );
                    assert_eq!(o.body_scale(), l3 as f32 * 0.005);
                    assert_eq!(o.object_layers().len(), 3);
                    for (i, layer) in o.object_layers().iter().enumerate() {
                        assert_eq!(layer.layer, i as i32 + 1);
                        assert_eq!(o.layer_scale(layer.layer), o.body_scale());
                        assert_eq!(layer.clock.flip_type, if i == 0 { None } else { Some(3) });
                    }
                }
            }
            if id == HAND {
                let l4 = s.level_data(4, s.level, Some(m));
                let elapsed = obj.animation.as_ref().unwrap().GetFrameStartTime(5);
                for p in [&mut local, &mut remote] {
                    let x = p.runtime.position();
                    let w = &mut p.objects;
                    w.instances[0].history.objects.insert(77);
                    w.instances[0].history.repeat_times.insert(77, now);
                    w.advance(now + elapsed - 1, x, true)?;
                    assert!(w.instances[0].history.objects.contains(&77));
                    w.advance(now + elapsed, x, true)?;
                    let o = &mut w.instances[0];
                    assert!(o.history.objects.is_empty() && o.history.repeat_times.is_empty());
                    let atk = o.attack.as_ref().unwrap();
                    assert_eq!(atk.hit_wav, "GHOANGER_HIT_02");
                    assert_eq!(atk.damage, second as f32);
                    let hold = &atk.active_status[0];
                    assert_eq!(
                        (hold.status, hold.probability, hold.level, hold.duration),
                        (ActiveStatus::Hold as i32, l2 as f32 * 0.1, l3, l4)
                    );
                    o.history.objects.insert(77);
                    w.advance(now + elapsed + 1, x, true)?;
                    assert!(w.instances[0].history.objects.contains(&77));
                }
            }
            local
                .objects
                .advance(now + 5000, local.runtime.position(), true)?;
            assert!(local.objects.instances.is_empty());
            remote.leave_room_objects(now + 5000)?;
            assert!(attached(&remote).is_empty());
        }
    }
    Ok(())
}

/// 五种武器及 CHR 默认武器均使用同一动作入口。换装和插地不应改变已建 OBJ 或跳过有效等级修正。
#[test]
fn priest_area_weapon_and_pvp() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let empty = EquipmentRules::load(&a)?.collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    for id in [HAND, AREA] {
        for pvp in [false, true] {
            let mut p = actor(&a, id, 7, true)?;
            if pvp {
                p.install_pvp_skills(&a, &table, &[])?;
            }
            for kind in (0..5).chain([empty.weapon_index()?]) {
                p.change_weapon(&a, &doc, kind)?;
                for unarmed in [false, true] {
                    p.runtime.resources.motions.setCarryWeapon(!unarmed);
                    prepare(&mut p, id)?;
                    cast(&mut p, vec![1])?;
                    let o = p
                        .objects
                        .instances
                        .last()
                        .context("missing caster object")?;
                    let atk = o.attack.as_ref().unwrap();
                    let s = &p.runtime.skills.skills[&id];
                    let m = &mut p.skill_environment.modifier;
                    let base = if id == HAND {
                        s.fixed_damage(0, Some(m))
                    } else {
                        s.fixed_damage(1, Some(m)) * 100 / s.attack_percent(0, Some(m))
                    };
                    assert_eq!(atk.damage, base as f32);
                    let index = o.id;
                    p.change_weapon(&a, &doc, (kind + 1) % 5)?;
                    let o = p.objects.instances.last().unwrap();
                    assert_eq!(o.id, index);
                    assert_eq!(o.attack.as_ref().unwrap().damage, base as f32);
                    p.receive_state(&StateRequest {
                        state: CharacterState::Standing,
                        arguments: vec![],
                        priority: 0,
                        sent: true,
                    })?;
                    assert!(attached(&p).is_empty());
                    p.change_weapon(&a, &doc, kind)?;
                }
            }
            assert_eq!(p.objects.instances.len(), 12);
        }
    }
    Ok(())
}

/// 准备中被打断或切房均取消角色附层与待创建记录，不再自动出手。
#[test]
fn priest_area_interruption() -> Result<()> {
    let a = archive()?;
    for id in [HAND, AREA] {
        let mut p = actor(&a, id, 1, true)?;
        prepare(&mut p, id)?;
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(attached(&p).is_empty());
        frame(&mut p, 2000, false)?;
        assert!(p.objects.instances.is_empty());
        prepare(&mut p, id)?;
        p.leave_room_objects(2010)?;
        assert!(attached(&p).is_empty());
        assert!(p.objects.instances.is_empty());
        assert!(p.runtime.casting.is_none());
    }
    Ok(())
}

/// 真实插地后重新走快捷入口，五类 CHR 武器校验起手 MP、冷却与换装后的出手等级。
#[test]
fn priest_area_after_will_driver() -> Result<()> {
    use crate::jobs::priest::will_driver;
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    for kind in 0..5 {
        for id in [HAND, AREA] {
            let mut p = actor(&a, id, 4, true)?;
            p.change_weapon(&a, &doc, kind)?;
            p.install_skills(&a, &[[id as u8, 4], [will_driver::SKILL as u8, 1]])?;
            p.runtime.skill_input.entries[0] = Some(id);
            p.receive_state(&StateRequest {
                state: will_driver::state(),
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
            for now in (10..2000).step_by(10) {
                frame(&mut p, now, false)?;
                if p.runtime.action.state == CharacterState::Standing {
                    break;
                }
            }
            assert!(!p.runtime.resources.motions.isCarryWeapon(), "插地失败 {kind}");
            let s = &p.runtime.skills.skills[&id];
            assert!(s.enabled_for_state, "插地后允许技能 {id}");
            let mp = s.mp_cost(-1, Some(&mut p.skill_environment.owner()))?;
            let cd = s.cool_time(-1, Some(&mut p.skill_environment.owner()))?;
            let initial = p.usage.mp.value;
            let begin = p.runtime.resources.now_ms + 10;
            frame(&mut p, begin, true)?;
            assert_eq!(p.runtime.casting.context("插地后未开始施法")?.skill, id);
            assert_eq!(p.usage.mp.value, initial - mp);
            assert_eq!(p.runtime.skills.skills[&id].remaining_cool_time(begin), cd);
            p.change_weapon(&a, &doc, (kind + 1) % 5)?;
            p.equipment_skill_level("priest", id, 1);
            assert_eq!(p.runtime.skills.skills[&id].level, 5);
            assert_eq!(p.runtime.skills.skills[&id].remaining_cool_time(begin), cd);
            let index = if id == HAND { GRASP } else { RISING };
            for now in (begin + 10..begin + 2000).step_by(10) {
                frame(&mut p, now, false)?;
                if p.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == u32::from(index))
                {
                    break;
                }
            }
            let mut events = vec![];
            p.objects.publish_creations(0, &mut events)?;
            let expected = Creation::read(&p.runtime, id, &mut p.skill_environment.modifier)?;
            let mut seen = 0;
            // 24002 另有落地状态 05h，公共发布队列中只有 15h 才含被动对象创建头。
            for event in events.iter().filter(|e| e.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT) {
                let header = dnf_protocol::peer::PassiveObjectHeader::decode(&event.body)?;
                if header.index == index {
                    // 15h 的附加资料后还有三个标志字节，按正式接收入口的字宽解码。
                    let data = if id == HAND {
                        StationaryObjectPacket::<16>::decode_body(&event.body)?
                            .data
                            .to_vec()
                    } else {
                        StationaryObjectPacket::<10>::decode_body(&event.body)?
                            .data
                            .to_vec()
                    };
                    assert_eq!(data, expected.data, "插地后换装 {kind}/{id}");
                    assert_eq!(header.parameter, expected.packet.parameter);
                    seen += 1;
                }
            }
            assert_eq!(seen, 1, "插地后未出手 {kind}/{id}");
        }
    }
    Ok(())
}
