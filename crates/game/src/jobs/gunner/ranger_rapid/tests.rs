//! 双角色真实技能输入、状态请求、发射通知和逐次接触。测试数据只改内存中的已解码 SKL。
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    character::StateRequest,
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    passive_object::{ContactTarget, HoldTarget},
};

const OWNER: [u16; 2] = [0x111, 10000];

/// 从当前运行目录读同版归档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 双方均经正式职业、装备和技能表入口，只有主控一侧采样按键。
fn actor(
    a: &Archive,
    job: u8,
    kind: usize,
    id: u8,
    level: u8,
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [320., 300., 0.], kind, 0, 60, 1)?;
    p.install_skills(a, &[[id, level]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.skill_input.entries[0] = Some(id.into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 1,
            ..Default::default()
        });
    p.objects.install_scene(OWNER, remote, [].into());
    p.runtime.controlling = !remote;
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 采样动作与快捷键，经主控端 1A 实际编码、远端解码，再接受同一帧的 05。
fn step(
    p: &mut PlayerCharacter,
    q: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    now: i32,
    shortcut: bool,
    held: &[i32],
) -> Result<Option<StateRequest>> {
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], shortcut);
    for i in 0..=6 {
        keys.primary.set_key(b.keys[&i].key, held.contains(&i));
    }
    let sample = b.sample(keys, &mut p.runtime, true);
    p.update(now, &sample, None)?;
    q.update(now, &Default::default(), None)?;
    let request = p.runtime.pending_request().cloned();
    let mut out = Vec::new();
    p.apply_notifications(Some(&mut out))?;
    for message in out {
        if message.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT {
            let effect = SkillEffectPacket::<0>::decode_body(&message.body)?;
            assert_eq!(effect.skill, 15);
            assert!(q.receive_walk_shoot(effect));
            assert!(!p.receive_walk_shoot(effect));
        }
    }
    if let Some(req) = request.as_ref() {
        q.receive_state(req)?;
    }
    Ok(request)
}

/// 左右手弹数、速度、伤害和命中两列应随技能实例变化，15 仅传一次，观察席不复制发射。
#[test]
fn gunner_ranger_rapid_walk_peer() -> Result<()> {
    let a = archive()?;
    for (job, kind, level) in [(2, 0, 1), (5, 1, 2), (2, 2, 3), (5, 3, 4), (2, 4, 5)] {
        let mut p = actor(&a, job, kind, 15, level, false)?;
        let mut q = actor(&a, job, kind, 15, level, true)?;
        for v in [&mut p, &mut q] {
            v.runtime.resources.facing = if job == 2 {
                Direction::Right
            } else {
                Direction::Left
            };
            let data = &mut v.runtime.skills.skills.get_mut(&WALK).unwrap().data;
            data.static_data[kind] = 37;
            data.static_data[kind + 5] = 71;
            data.level_info[0][usize::from(level - 1)] = 421;
            data.level_info[kind + 3][usize::from(level - 1)] = 2;
        }
        let mut keys = BindingInputContext::default();
        let req = step(&mut p, &mut q, &mut keys, 1, true, &[])?.context("walk request")?;
        assert_eq!(req.arguments, [WALK]);
        assert_eq!(req.state.job::<GunnerState>(), Some(GunnerState::WalkShoot));
        for v in [&p, &q] {
            assert!(v.runtime.skill_effects.check_attached_effect(job.into(), WALK));
            assert!(!v.runtime.skill_effects.check_attached_effect(job.into(), DESPERADO));
        }
        let mut shots = 0;
        let mut directions = Vec::new();
        for now in (11..3001).step_by(10) {
            let held: &[i32] = match now {
                11 => &[3, 5],
                301 => &[3, 4],
                _ if now > 500 && now % 100 == 1 => &[3, 5],
                _ => &[3],
            };
            step(&mut p, &mut q, &mut keys, now, false, held)?;
            for o in &mut p.objects.instances {
                if let Some(packet) = o.take_creation(0x111) {
                    shots += 1;
                    directions.push(packet.motion.right);
                    // 04 与发射通知可能相隔几帧；接收端走射中的角色位置不是 15 的原点。
                    let origin = packet.motion.position;
                    q.runtime.physics.axes[0].position = p.runtime.physics.axes[0].position + 3.;
                    q.runtime.physics.axes[1].position = p.runtime.physics.axes[1].position - 1.;
                    q.receive_passive(packet)?;
                    let other = q.objects.instances.last_mut().unwrap();
                    assert_eq!(other.position(), origin);
                    assert!(other.take_creation(0x111).is_none());
                    let attack = o.attack.as_ref().unwrap();
                    assert_eq!(attack.damage_bonus, 321);
                    assert_eq!(attack.hit_integer, 37);
                    assert!((attack.hit_scale - 0.71).abs() < 0.001);
                    assert_eq!(
                        serde_json::to_value(attack)?,
                        serde_json::to_value(other.attack.as_ref().unwrap())?
                    );
                }
            }
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(shots, 2, "job {job} kind {kind}");
        assert_ne!(directions[0], directions[1]);
        for v in [&p, &q] {
            assert_eq!(v.runtime.action.state, CharacterState::Standing);
            assert!(v.runtime.skills.skills[&WALK].isInCoolTime(v.runtime.resources.now_ms));
            assert!(!v.runtime.skill_effects.check_attached_effect(job.into(), WALK));
            assert!(
                !v.effects
                    .animations
                    .iter()
                    .any(|x| x.attached && x.path.contains("walkshoot"))
            );
        }
    }
    Ok(())
}

/// 同一场景有朝前、背后和过高的目标，验证平面方向门、范围和排序。
fn scene(p: &mut PlayerCharacter, right: bool) {
    let me = Candidate {
        key: Key::Character(OWNER),
        network: Some(OWNER),
        kind: Kind::Character(2),
        team: Some(0),
        position: p.runtime.position(),
        right,
        level: 60,
        hp: Some(100),
        max: Some(100),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let mut all = vec![me];
    let mut bodies = vec![];
    for (i, x, z, hp) in [
        (1, 110, 0, 100),
        (2, 130, 0, 300),
        (3, -130, 0, 900),
        (4, 10, 400, 1000),
        (5, 260, 0, 2000),
    ] {
        let id = [0x112, i];
        let key = Key::Monster(id);
        all.push(Candidate {
            key,
            network: Some(id),
            kind: Kind::Monster(1),
            team: Some(12),
            position: [320 + if right { x } else { -x }, 300, z],
            hp: Some(hp),
            ..me
        });
        bodies.push(HoldTarget {
            key,
            height: 90,
            hittable: true,
            grabbable: false,
            grabbable_without_flag: false,
        });
    }
    p.objects.install_scene(OWNER, false, all.into());
    p.objects.hold_targets = bodies.into();
}

/// 每段一次 PTL，第一段两个直接接触，第二段仅一个。已命中目标次序降低，观察席不自动结算。
#[test]
fn gunner_ranger_rapid_multi_peer() -> Result<()> {
    let a = archive()?;
    for (job, right) in [(2, true), (5, false)] {
        let mut p = actor(&a, job, 0, 72, 2, false)?;
        let mut q = actor(&a, job, 0, 72, 2, true)?;
        for v in [&mut p, &mut q] {
            v.runtime.resources.facing = if right {
                Direction::Right
            } else {
                Direction::Left
            };
            let d = &mut v.runtime.skills.skills.get_mut(&MULTI).unwrap().data;
            d.level_info[0][1] = 623;
            d.level_info[1][1] = 100;
            d.static_data[4] = 2;
            d.static_data[1] = 400;
        }
        scene(&mut p, right);
        let mut keys = BindingInputContext::default();
        let req = step(&mut p, &mut q, &mut keys, 1, true, &[])?.context("multi request")?;
        assert_eq!(req.arguments, [0]);
        let mut shots = 0;
        for now in (11..4001).step_by(10) {
            let direction = if right { 3 } else { 2 };
            let held = if now % 40 == 11 {
                std::slice::from_ref(&direction)
            } else {
                &[]
            };
            step(&mut p, &mut q, &mut keys, now, false, held)?;
            for o in &mut p.objects.instances {
                if let Some(packet) = o.take_creation(0x111) {
                    q.receive_passive(packet)?;
                    let other = q.objects.instances.last_mut().unwrap();
                    assert!(other.native_contact_targets().next().is_none());
                    assert!(other.take_creation(0x111).is_none());
                    let attack = o.attack.as_ref().unwrap();
                    assert_eq!(attack.damage_bonus, 523);
                    assert_eq!(
                        serde_json::to_value(attack)?,
                        serde_json::to_value(other.attack.as_ref().unwrap())?
                    );
                    let targets = o.native_contact_targets().collect::<Vec<_>>();
                    let expected = if shots == 0 {
                        vec![Key::Monster([0x112, 2]), Key::Monster([0x112, 1])]
                    } else {
                        vec![Key::Monster([0x112, 1])]
                    };
                    assert_eq!(targets, expected);
                    for target in targets {
                        let (point, _) = o.take_native_contact_for(target).unwrap();
                        assert!(o.take_native_contact_for(target).is_none());
                        if let Key::Monster(id @ [_, 2]) = target {
                            o.contact_effect(
                                point,
                                ContactTarget {
                                    identity: Some(id),
                                    position: [450, 300, 0],
                                    height: 90,
                                },
                                now,
                            )?;
                        }
                        o.finish_native_contact_attempt()?;
                    }
                    assert!(o.dead);
                    p.runtime
                        .skills
                        .skills
                        .get_mut(&MULTI)
                        .unwrap()
                        .data
                        .level_info[1][1] = 0;
                    shots += 1;
                }
            }
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(shots, 2);
        assert_eq!(q.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 707A00…707B85 同一轮五发每发重读完整扇角，左右都含边界；近距 70 无方向限制。
#[test]
fn gunner_ranger_rapid_multi_angle() -> Result<()> {
    let a = archive()?;
    for (job, right) in [(2, true), (2, false), (5, true), (5, false)] {
        let mut p = actor(&a, job, 0, 72, 2, false)?;
        let mut q = actor(&a, job, 0, 72, 2, true)?;
        let cases = [
            (120, 0, 29, false),
            (90, 100, 29, true),
            (89, 100, 29, false),
            (0, -70, 0, true),
            (0, -71, 0, false),
        ];
        for v in [&mut p, &mut q] {
            v.runtime.resources.facing = if right { Direction::Right } else { Direction::Left };
            let data = &mut v.runtime.skills.skills.get_mut(&MULTI).unwrap().data;
            data.static_data[1] = 400;
            data.static_data[4] = cases.len() as i32;
        }
        scene(&mut p, right);
        let mut actors = p.objects.action_scene()[..2].to_vec();
        let mut keys = BindingInputContext::default();
        step(&mut p, &mut q, &mut keys, 1, true, &[])?.context("multi request")?;
        let mut shots = 0;
        for now in (11..6001).step_by(10) {
            let (width, dx, dy, selected) = cases[shots];
            p.runtime.skills.skills.get_mut(&MULTI).unwrap().data.static_data[3] = width;
            actors[1].position = [320 + if right { dx } else { -dx }, 300 + dy, 0];
            p.objects.install_scene(OWNER, false, actors.clone().into());
            let key = if right { 3 } else { 2 };
            let held = if now % 40 == 11 { std::slice::from_ref(&key) } else { &[] };
            step(&mut p, &mut q, &mut keys, now, false, held)?;
            for o in &mut p.objects.instances {
                if let Some(packet) = o.take_creation(0x111) {
                    q.receive_passive(packet)?;
                    assert_eq!(
                        o.take_native_contact_for(actors[1].key).is_some(), selected,
                        "job={job}, right={right}, shot={shots}, angle={width}"
                    );
                    o.finish_native_contact_attempt()?;
                    shots += 1;
                }
            }
            if shots == cases.len() { break; }
        }
        assert_eq!(shots, cases.len());
    }
    Ok(())
}

/// 乱射入口沿用 24 的共用实现。中断移动射击或切房后不得残留请求、走射动作及附层。
#[test]
fn gunner_ranger_rapid_interrupt() -> Result<()> {
    let a = archive()?;
    for id in [9, 15, 72] {
        let mut p = actor(&a, 2, 0, id, 1, false)?;
        let mut q = actor(&a, 2, 0, id, 1, true)?;
        let mut keys = BindingInputContext::default();
        let req = step(&mut p, &mut q, &mut keys, 1, true, &[])?.context("skill entry")?;
        let expected = match id {
            9 => 24,
            15 => 27,
            _ => 37,
        };
        assert_eq!(req.state.native_code(), expected);
        if id == 9 {
            continue;
        }
        step(&mut p, &mut q, &mut keys, 11, false, &[5])?;
        p.leave_room_objects(11)?;
        q.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        for v in [&mut p, &mut q] {
            assert!(!v.gunner_actions.ranger_rapid.as_ref().unwrap().active());
            v.update(500, &Default::default(), None)?;
            assert!(v.objects.instances.is_empty());
            assert!(
                !v.effects
                    .animations
                    .iter()
                    .any(|x| x.attached && x.path.contains("walkshoot"))
            );
        }
    }
    Ok(())
}

/// 677C81 在枪弹属性安装之后乘硬直弹。72 的说明等级列 2 不覆盖 ATK，6761B2 单独覆盖贯穿。
#[test]
fn gunner_ranger_rapid_support_order() -> Result<()> {
    use crate::jobs::gunner::ammo::BulletBuff;
    let a = archive()?;
    for (job, id) in [(2, WALK), (2, MULTI), (5, MULTI)] {
        let mut p = actor(&a, job, 0, id as u8, 1, false)?;
        if id == MULTI {
            p.runtime
                .skills
                .skills
                .get_mut(&id)
                .unwrap()
                .data
                .level_info[2][0] = 837;
        }
        let gun = p.gunner.as_ref().unwrap();
        let m = &mut p.skill_environment.modifier;
        emit(&mut p.runtime, &mut p.objects, m, gun, [320, 300, 100], id)?;
        let first = p.objects.instances.last().context("first shot")?;
        let initial = first.attack.as_ref().unwrap().hit_scale;
        let pierce = first.piercing_power.unwrap();
        if id == MULTI {
            assert!((initial - 8.37).abs() > 0.001);
            assert_eq!(pierce, 1000);
        } else {
            let skill = &p.runtime.skills.skills[&WALK];
            assert!((initial - skill.static_data(5, Some(m)) as f32 * 0.01).abs() < 0.001);
        }
        for (skill, value) in [(38, 21), (31, 17)] {
            BulletBuff::Timed {
                skill,
                value,
                duration: 800,
            }
            .apply(&mut p.runtime, 0)?;
        }
        emit(&mut p.runtime, &mut p.objects, m, gun, [320, 300, 100], id)?;
        let second = p.objects.instances.last().context("second shot")?;
        assert_eq!(second.piercing_power, Some(if id == MULTI { 1000 } else { pierce + 17 }));
        assert!((second.attack.as_ref().unwrap().hit_scale - initial * 1.21).abs() < 0.001);
    }
    Ok(())
}

/// 679915 的两项加成先作用于武器，随后 67994F 对 6、9、64、72 写固定贯穿。15 保留加成。
#[test]
fn gunner_ranger_rapid_piercing_order() -> Result<()> {
    use crate::jobs::gunner::ammo::BulletBuff;
    let a = archive()?;
    for job in [2, 5] {
        for kind in 0..5 {
            let mut p = actor(&a, job, kind, 15, 1, false)?;
            let mut learned = vec![[6, 1], [9, 1], [15, 1], [22, 1], [72, 1]];
            if job == 2 { learned.push([64, 1]); }
            p.install_skills(&a, &learned)?;
            p.runtime.skills.skills.get_mut(&22).unwrap().data.level_info[1][0] = 23;
            BulletBuff::Timed { skill: 31, value: 17, duration: 800 }.apply(&mut p.runtime, 0)?;
            let base = p.gun_parameters().unwrap()[8];
            let gun = p.gunner.as_ref().unwrap();
            let modifier = &mut p.skill_environment.modifier;
            for id in [6, 9, WALK, DESPERADO, MULTI] {
                if id == DESPERADO && job != 2 || kind == 3 && matches!(id, DESPERADO | MULTI) {
                    continue;
                }
                let start = p.objects.instances.len();
                emit(&mut p.runtime, &mut p.objects, modifier, gun, [320, 300, 100], id)?;
                let o = p.objects.instances.get(start).context("missing gunner shot")?;
                let expected = if id == WALK { base + 17 + if kind == 0 { 23 } else { 0 } } else { 1000 };
                assert_eq!(o.piercing_power, Some(expected), "job={job}, kind={kind}, id={id}");
            }
        }
    }
    Ok(())
}

/// 同一枪械改装决斗场技能表后，实际发射器必须按该表和当前修正链初始化弹体。
#[test]
fn gunner_ranger_rapid_pvp_shots() -> Result<()> {
    let a = archive()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for (job, id) in [(2, WALK), (5, MULTI)] {
        let mut p = actor(&a, job, 0, id as u8, 3, false)?;
        let normal = p.runtime.skills.skills[&id].level_data(0, 3, None);
        p.install_pvp_skills(&a, &table, &[])?;
        let m = &mut p.skill_environment.modifier;
        let s = &p.runtime.skills.skills[&id];
        assert_ne!(normal, s.level_data(0, 3, None));
        let expected = s.attack_percent(0, Some(m)) - 100;
        emit(
            &mut p.runtime,
            &mut p.objects,
            m,
            p.gunner.as_ref().unwrap(),
            [320, 300, 100],
            id,
        )?;
        let object = p.objects.instances.last().context("PVP rapid emission")?;
        assert_eq!(object.attack.as_ref().unwrap().damage_bonus, expected);
    }
    Ok(())
}

/// 枪弹原点能越过地图边界。用实际的 05、1A 与 PTL 建立两席，反向或再多一像素均不可通过。
#[test]
fn gunner_ranger_rapid_muzzle_map_edge() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, passive_network};
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for (job, skill) in [(2, 5), (2, 15), (2, 64), (5, 5), (5, 15)] {
        for right in [false, true] {
            // 女左轮原地首发在中心正上方，选用横向有偏移的手炮检查地图边缘。
            let kind = if job == 5 && skill == 15 { 3 } else { 0 };
            let mut p = actor(&a, job, kind, skill, 1, false)?;
            let mut q = actor(&a, job, kind, skill, 1, true)?;
            let edge = if right { (map.columns() * 16) as i32 - 1 } else { 0 };
            for v in [&mut p, &mut q] {
                v.runtime.resources.facing = if right { Direction::Right } else { Direction::Left };
                if skill == 64 {
                    v.skill_environment.inventory.refresh(false);
                    v.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
                        slot: 169, id: 3037, additional: 5, ..Default::default()
                    });
                }
            }
            // 观察端保持角色在地图内。控制端位于边缘，真实 PTL 生成的弹体则落在边界之外。
            p.runtime.physics.axes[0].position = edge as f32;
            let mut keys = BindingInputContext::default();
            step(&mut p, &mut q, &mut keys, 1, true, &[])?.with_context(|| format!("missing shot entry for job={job}, skill={skill}, right={right}"))?;
            let mut checked = false;
            for now in (11..6001).step_by(10) {
                let held: &[i32] = if skill == 15 && now == 11 { &[5] } else { &[] };
                step(&mut p, &mut q, &mut keys, now, false, held)?;
                let Some(shot) = p.objects.instances.iter_mut()
                    .find_map(|o| o.take_creation(passive_network(1))) else { continue };
                let [x, y, z] = shot.motion.position;
                assert_eq!(shot.motion.right, right);
                assert!(!map.contains_position([x, y]), "job={job}, skill={skill}, x={x}");
                let mut wrong = shot.clone();
                wrong.motion.right = !right;
                assert!(!q.receive_object(ObjectMessage::Create(wrong), 1, &map, &mut None)?);
                let mut wrong = shot.clone();
                wrong.index = u16::MAX;
                assert!(!q.receive_object(ObjectMessage::Create(wrong), 1, &map, &mut None)?);
                // 6FE330 实测左轮男走射最大前伸 40，女手炮 28。原地首发分别为 32 与 7。
                let maximum = if skill == 5 { (x - edge).abs() } else if job == 2 { 40 } else { 28 };
                if skill != 5 {
                    assert_eq!((x - edge).abs(), if job == 2 { 32 } else { 7 });
                }
                let outside = edge + if right { maximum + 1 } else { -maximum - 1 };
                for point in [[outside, y, z], [x, y, -1], [x, -3, z]] {
                    let mut wrong = shot.clone();
                    wrong.motion.position = point;
                    assert!(!q.receive_object(ObjectMessage::Create(wrong), 1, &map, &mut None)?);
                }
                assert!(q.receive_object(ObjectMessage::Create(shot.clone()), 1, &map, &mut None)?);
                assert_eq!(q.objects.instances.last().unwrap().position(), shot.motion.position);
                assert!(!q.receive_object(ObjectMessage::Create(shot), 1, &map, &mut None)?);
                checked = true;
                break;
            }
            assert!(checked, "missing shot for job={job}, skill={skill}");
        }
    }
    Ok(())
}

/// 700E18 第七参为零。原地走射一帧的身体线条到期后仍应接收 7094E1 的透明度更新。
#[test]
fn gunner_ranger_rapid_body_lifetime() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let mut q = actor(&a, job, 0, 15, 1, true)?;
        q.receive_state(&StateRequest {
            state: CharacterState::for_job(GunnerState::WalkShoot),
            arguments: vec![WALK],
            priority: 1,
            sent: true,
        })?;
        q.update(500, &Default::default(), None)?;
        let body = q.effects.animations.iter()
            .find(|v| v.attached && v.path.ends_with("bodyreadystay.ani"))
            .context("walk body detached before firing")?;
        assert!(body.animation.finished);
        assert_eq!(body.alpha, Some(0));
        assert!(q.receive_walk_shoot(SkillEffectPacket {
            identity: OWNER,
            skill: WALK as u8,
            data: [],
        }));
        let mut lit = [false; 2];
        for now in (510..=1500).step_by(10) {
            q.update(now, &Default::default(), None)?;
            let mut layers = q.effects.animations.iter()
                .filter(|v| v.attached && v.path.contains("/walkshoot/") && v.path.contains("body"));
            let v = layers.next().context("missing walking hand")?;
            assert!(layers.next().is_none());
            if v.alpha.is_some_and(|a| a > 0) {
                lit[0] |= v.path.ends_with("bodyreadystay.ani");
                lit[1] |= v.path.ends_with("bodyrightstay.ani");
            }
        }
        assert_eq!(lit, [true; 2]);
        q.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: true,
        })?;
        assert!(!q.effects.animations.iter().any(|v| v.attached && v.path.contains("/walkshoot/")));
    }
    Ok(())
}

/// 逐行和原 71DD38、71E1A8、6FE330 的输出比对。包括全部九姿势、双向、不同帧与同一发的枪口和弹体。
#[test]
fn gunner_ranger_rapid_walk_coordinates() -> Result<()> {
    let a = archive()?;
    let rows: Vec<[i32; 12]> = serde_json::from_str(include_str!(
        "../../../../../../docs/pvf-script/evidence/gunner-ranger-walk.json"
    ))?;
    let mut checked = 0;
    for job in [2, 5] {
        for kind in 0..5 {
            let p = actor(&a, job, kind, 15, 1, false)?;
            let gun = p.gunner.as_ref().unwrap();
            for [female, weapon, right, hand, pose, frame, x, y, z, bx, by, bz] in &rows {
                if (*female == 1) != (job == 5) || *weapon != kind as i32 {
                    continue;
                }
                let step = walk::step_frame(*pose as usize, *frame as usize, if job == 5 { 6 } else { 8 });
                let offset = |flash| walk::walk_offset(gun, *right == 1, *hand == 1, step, flash);
                assert_eq!(offset(true), [*x, *y, *z]);
                assert_eq!(offset(false), [*bx, *by, *bz]);
                assert!(permits_walk_offset(gun, *right == 1, |d| d == [*bx, *by, *bz]));
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 1800);
    Ok(())
}
