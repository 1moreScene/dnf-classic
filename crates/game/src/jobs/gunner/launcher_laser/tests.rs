//! 角色实际施放与物件生命周期。只改本次角色装入的技能表，不改共享资源。
use super::*;
use crate::{input::BindingInputContext, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 复用角色快捷栏和消耗检查，技能测试不替换动作、伤害或物件工厂。
fn player(a: &Archive, id: i32, rank: u8, right: bool, remote: bool) -> Result<PlayerCharacter> {
    player_for_job(a, 2, id, rank, right, remote)
}

/// 两个职业保留自身 CHR、技能表及穿戴上下文，使用相同的攻击与抓取回放。
fn player_for_job(a: &Archive, job: u8, id: i32, rank: u8, right: bool, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [720., 300., 0.], 3, 0, 60, 2)?;
    let owner = [0x111, 10000];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &[[39, rank], [41, 1], [71, rank], [89, 1]])?;
    p.runtime.skill_input.entries[0] = Some(id);
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    p.particles.configure(
        crate::particle_quality::EffectFrame {
            grade: 2,
            local_owner: !remote,
            view_width: 854,
            origins: Some([[-293, -60];4]),
            ..Default::default()
        },
        &Default::default(),
    );
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 保留真实按键边沿。控制端先发送角色 05，创建和物件 05 再由独立入口发出。
fn sample(p: &mut PlayerCharacter, d: &mut BindingInputContext, t: i32, down: bool) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    d.primary.set_key(b.shortcuts[0], down);
    let held = b.sample(d, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 修改单个角色的静态列、逐级百分比和蓄力上限，检查受击停顿、满蓄保持与松手后坐。
#[test]
fn gunner_launcher_laser_charge() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (rank, right, full) in [(1, true, false), (3, false, true)] {
        let mut p = player(&a, 39, rank, right, false)?;
        let mut d = BindingInputContext::default();
        let c = p.runtime.skills.skills.get_mut(&41).unwrap();
        if full {
            c.data.static_data[0] = 300;
            c.data.level_info[0][0] = 230;
            c.data.level_info[1][0] = 61;
        }
        let limit = c.level_data(0, c.level, None);
        let extra = if full { c.static_data(0, None) } else { 0 };
        let gain = if full {
            c.level_data(1, c.level, None)
        } else {
            0
        };
        let s = p.runtime.skills.skills.get_mut(&39).unwrap();
        if full {
            s.data.static_data[1] = 720;
            s.data.level_info[1][2] = 523;
            s.data.level_info[0][2] = 3211;
        }
        let range = s.static_data(1, None) + extra;
        let percent = s.attack_percent(1, None);
        let fixed = s.fixed_damage(0, None) * 100 / percent;
        let mut paused = None;
        let (mut fire, mut recoil, mut hit) = (false, false, false);
        let mut release = false;
        for t in (1..=4001).step_by(10) {
            sample(&mut p, &mut d, t, t == 1 || full && !release)?;
            p.apply_local_notifications()?;
            let hold = p.skill_hold(39).unwrap();
            if full && !release && hold.active {
                if paused.is_none() && hold.progress > 0. {
                    paused = Some((t, hold.progress));
                    p.runtime.pause_for_hit(80)?;
                }
                if let Some((start, progress)) = paused
                    && t - start < 80
                {
                    assert_eq!(hold.progress, progress);
                }
                if hold.progress == 1. {
                    assert!(p.objects.instances.is_empty());
                    release = true;
                }
            }
            for o in &p.objects.instances {
                if o.definition.index != 22017 {
                    continue;
                }
                assert_eq!(o.level, if full { limit } else { 0 });
                assert_eq!(o.motion.right, right);
                let atk = o.attack.as_ref().unwrap();
                assert_eq!(atk.damage, fixed as f32);
                assert_eq!(
                    atk.damage_bonus,
                    truncate_i32(
                        (1. + f64::from((gain as f32) * 0.01)) * f64::from(percent) - 100.
                    )
                );
                for b in o.attack_boxes() {
                    if b[0] + b[3] == range {
                        hit = true;
                    }
                }
                fire = true;
            }
            recoil |=
                p.runtime.action.state.job::<GunnerState>() == Some(GunnerState::SubWeaponRecoil);
            if recoil && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert!(
            fire && recoil && hit,
            "laser fire={fire} recoil={recoil} hit={hit}"
        );
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 71 准备松键和跨过最大保持期自动发射；校验球体与爆炸使用各自的尺寸、时间与 ATK。
#[test]
fn gunner_launcher_laser_extruder() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (rank, full) in [(1, false), (3, true)] {
        let mut p = player(&a, 71, rank, !full, false)?;
        let mut d = BindingInputContext::default();
        let s = p.runtime.skills.skills.get_mut(&71).unwrap();
        if full {
            s.data.static_data[0..10]
                .copy_from_slice(&[180, 200, 260, 380, 650, 25, 83, 117, 91, 139]);
            s.data.level_info[1][2] = 12987;
        }
        let damage = s.fixed_damage(i32::from(full), None);
        let speed = s.static_data(if full { 4 } else { 3 }, None);
        let scale = s.static_data(if full { 9 } else { 8 }, None) as f32 * 0.01;
        let life = s.static_data(2, None);
        let mut charge = false;
        let mut launch = None;
        let mut stop = None;
        let mut explosion = false;
        let (mut zoom, mut shot_light, mut explosion_light) = (false, false, false);
        for t in (1..=6001).step_by(10) {
            sample(&mut p, &mut d, t, t == 1 || full)?;
            // 724655…72475B 提前松开在同帧的 15 和角色 05 之间经历状态 2。
            if let Some(o) = p.objects.instances.first().filter(|o|o.received_state == Some(2)) {
                assert!(!o.attack_enabled);
                charge = true;
            }
            p.apply_local_notifications()?;
            p.advance_particles(&a)?;
            if let Some(frame) = p.effects.zoom_frame(t) {
                assert_eq!(frame.center, [720, 300, 71]);
                zoom = true;
            }
            shot_light |= p.effects.visible_flashes(|_| false).any(|f| f.spans == [0, 30, 0]);
            explosion_light |= p.effects.visible_flashes(|_| false).any(|f| f.spans == [0, 0, 100]);
            if t == 1 {
                assert_eq!(
                    p.runtime.action.state.job::<GunnerState>(),
                    Some(GunnerState::Extruder)
                );
                assert_eq!(p.runtime.hit_damage_type(), 1);
                assert_eq!(
                    p.skill_environment.inventory.take_request().unwrap()[0].amount,
                    2
                );
            }
            for o in &p.objects.instances {
                assert_eq!(o.definition.index, 22237);
                match o.received_state {
                    Some(2) => {
                        charge = true;
                        assert!(!o.attack_enabled);
                    }
                    Some(3) => {
                        launch.get_or_insert(t);
                        assert_eq!(p.runtime.hit_damage_type(), 0);
                        assert_eq!(o.particle.as_ref().unwrap().axes[0].first[0], speed);
                        assert!(o.attack_enabled);
                        assert_eq!(o.motion.right, !full);
                    }
                    Some(4) => {
                        let at = *stop.get_or_insert(t);
                        assert!(at - launch.unwrap() >= life);
                        if o.attack_enabled {
                            assert!(t - at >= 480);
                            assert_eq!(o.attack.as_ref().unwrap().damage, damage as f32);
                            assert_eq!(o.body_scale(), scale);
                            explosion |= !o.attack_boxes().is_empty();
                        }
                    }
                    _ => anyhow::bail!("unexpected Extruder phase"),
                }
            }
            if explosion && p.objects.instances.is_empty() && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(zoom, full);
        assert!(shot_light && explosion_light);
        assert!(
            charge && explosion,
            "charge={charge} launch={launch:?} stop={stop:?}"
        );
        assert!(p.objects.instances.is_empty());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 安装完整阵营、存活和受击资格，禁止用未注册身份进入状态九。
fn candidates(p: &mut PlayerCharacter, id: [u16; 2]) {
    use crate::{
        action::{Candidate, Kind},
        passive_object::HoldTarget,
    };
    let owner = p.runtime.network_identity.unwrap();
    let me = Candidate {
        key: Key::Character(owner),
        network: Some(owner),
        kind: Kind::Character(p.skill_environment.job.try_into().unwrap()),
        team: Some(0),
        position: p.runtime.position(),
        right: false,
        level: 60,
        hp: Some(1000),
        max: Some(1000),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let enemy = Candidate {
        key: Key::Monster(id),
        network: Some(id),
        kind: Kind::Monster(1),
        team: Some(100),
        position: [530, 300, 9],
        ..me
    };
    p.objects.hold_targets = Arc::from([HoldTarget {
        key: enemy.key,
        height: 100,
        hittable: true,
        grabbable: true,
        grabbable_without_flag: true,
    }]);
    p.objects
        .install_scene(owner, !p.runtime.controlling, Arc::from([me, enemy]));
}

/// 666C00 的 STUCK 门、1A 绑定与拒绝重放、爆炸命中后解除和 667BDA 的指定命中。
fn binding(
    local: &mut PlayerCharacter,
    remote: &mut PlayerCharacter,
    target: [u16; 2],
    t: i32,
) -> Result<()> {
    let o = &mut local.objects.instances[0];
    assert!(!o.collecting_extruder(target, true));
    assert!(o.collecting_extruder(target, false));
    o.extruder_hit(target);
    assert!(!o.collecting_extruder(target, false));
    assert!(remote.body_hold(target).is_none());
    let out = local.objects.take_messages();
    assert_eq!(out.len(), 1);
    let p = dnf_protocol::peer::SkillEffectPacket::<4>::decode_body(&out[0].body)?;
    assert!(remote.objects.instances[0].receive_extruder_target(p.clone()));
    assert!(!remote.objects.instances[0].receive_extruder_target(p));
    for player in [&mut *local, &mut *remote] {
        let hold = player.body_hold(target).flatten().unwrap();
        assert_eq!(hold.position[2], 9);
        assert_eq!(hold.facing, MovementDirection::Right);
    }
    local.objects.instances[0].extruder_state(4, &[], t)?;
    let out = local.objects.take_messages();
    assert_eq!(out.len(), 1);
    let q = SetStatePacket::decode_body(&out[0].body)?;
    remote.objects.receive_object_state(&q, t)?;
    assert!(remote.objects.take_messages().is_empty());
    for player in [local, remote] {
        assert!(player.body_hold(target).is_some());
        let at = player.runtime.position();
        player.objects.advance(t + 480, at, true)?;
        assert!(
            player.objects.instances[0]
                .shock_contact(target, [530, 300, 9], 100)
                .is_some()
        );
        player.objects.instances[0].release_extruder(target);
        assert!(player.body_hold(target).is_none());
    }
    Ok(())
}

/// 角色和物件按实发的 05、15 在另一席重放。伪造席号和重复创建均不能成功。
#[test]
fn gunner_launcher_laser_peer() -> Result<()> {
    laser_peer(2)
}

/// 女枪使用同一回放复核05、15 的两席身份及 1A 受体绑定、重复与释放。
#[test]
fn at_launcher_laser_peer() -> Result<()> {
    laser_peer(5)
}

/// 按实际职业创建输入席与当前场景，验证05、15 的两席身份及 1A 受体绑定、重复与释放。
fn laser_peer(job: u8) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [39, 71] {
        let mut local = player_for_job(&a, job, id, 1, id == 39, false)?;
        let mut remote = player_for_job(&a, job, id, 1, id == 39, true)?;
        let target = [0x211, 3];
        if id == 71 {
            candidates(&mut local, target);
            candidates(&mut remote, target);
        }
        let mut d = BindingInputContext::default();
        let mut created = 0;
        let mut fired = false;
        for t in (1..=4001).step_by(10) {
            remote.update(t, &Default::default(), None)?;
            sample(&mut local, &mut d, t, t == 1)?;
            let mut msgs = Vec::new();
            local.apply_notifications(Some(&mut msgs))?;
            local.objects.publish_creations(1, &mut msgs)?;
            msgs.extend(local.objects.take_messages());
            local.objects.publish_removals(&mut msgs)?;
            for msg in msgs {
                match msg.opcode {
                    SET_STATE => {
                        let q = SetStatePacket::decode_body(&msg.body)?;
                        if Some([q.network_id, q.object_id]) == remote.runtime.network_identity {
                            remote.receive_state(&StateRequest {
                                state: CharacterState::from_native(q.state.into()),
                                arguments: q.arguments,
                                priority: 0,
                                sent: true,
                            })?;
                        } else {
                            remote.objects.receive_object_state(&q, t)?;
                            fired |= q.state == 3;
                        }
                    }
                    CREATE_PASSIVE_OBJECT => {
                        created += 1;
                        if id == 39 {
                            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                            assert!(!remote.receive_gunner_stationary(p.clone(), 2)?);
                            assert!(remote.receive_gunner_stationary(p.clone(), 1)?);
                            assert!(!remote.receive_gunner_stationary(p, 1)?);
                            fired = true;
                        } else {
                            let p = StationaryObjectPacket::<12>::decode_body(&msg.body)?;
                            assert!(!remote.receive_extruder(p.clone(), 2)?);
                            assert!(remote.receive_extruder(p.clone(), 1)?);
                            assert!(!remote.receive_extruder(p, 1)?);
                        }
                    }
                    _ => {}
                }
            }
            if fired {
                let (x, y) = (&local.objects.instances[0], &remote.objects.instances[0]);
                assert_eq!(x.network_identity(), y.network_identity());
                assert_eq!(x.attack_enabled, y.attack_enabled);
                assert_eq!(
                    x.attack.as_ref().unwrap().damage,
                    y.attack.as_ref().unwrap().damage
                );
                assert_eq!(x.motion.right, y.motion.right);
                if id == 71 {
                    binding(&mut local, &mut remote, target, t)?;
                }
                break;
            }
        }
        assert_eq!(created, 1);
        assert!(fired, "missing launch {id}");
    }
    Ok(())
}


/// 通过真实逻辑键发出 SKL 指令，检查发动键的持续性及带球进入换房清理时的角色和物件状态。
#[test]
fn gunner_launcher_laser_command_room() -> Result<()> {
    laser_command_room(2)
}

/// 女枪使用同一回放复核手动指令蓄力、动作防护与换房清场。
#[test]
fn at_launcher_laser_command_room() -> Result<()> {
    laser_command_room(5)
}

/// 按实际职业创建输入席与当前场景，验证手动指令蓄力、动作防护与换房清场。
fn laser_command_room(job: u8) -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [39, 71] {
        let mut p = player_for_job(&a, job, id, 1, true, false)?;
        let mut d = BindingInputContext::default();
        let b = &p.skill_environment.bindings;
        let [left, right, skill] = [LogicalKey::Left, LogicalKey::Right, LogicalKey::Skill]
            .map(|key| b.keys[&(key as i32)].key);
        let mut held = false;
        for t in (10..=4000).step_by(10) {
            d.primary.set_key(left, id == 71 && t == 10);
            d.primary.set_key(right, t == 30 || t == 50);
            d.primary.set_key(skill, t >= 70);
            let down = p.skill_environment.bindings.sample(&mut d, &mut p.runtime, true);
            p.update(t, &down, None)?;
            p.apply_local_notifications()?;
            if p.skill_hold(id).is_some_and(|h| h.active && h.progress > 0.) {
                held = true;
                assert_eq!(p.runtime.hit_damage_type(), i16::from(id == 71));
                assert_eq!(p.objects.instances.len(), usize::from(id == 71));
                p.leave_room_objects(t)?;
                assert!(!p.skill_hold(id).unwrap().active);
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                assert_eq!(p.runtime.hit_damage_type(), 0);
                // 550997 出房时仅登记随行项，550C45 入房时才替换物件表。
                assert!(p.objects.instances.iter().all(|o| o.dead));
                p.place_in_scene(0, t, [720, 300])?;
                assert!(p.objects.instances.is_empty());
                break;
            }
        }
        assert!(held, "missing command hold {id}, state {:?}", p.runtime.action.state);
    }
    Ok(())
}

/// 切入决斗场后按该模式的 SKL 和装备、附加对象的本次修正重新生成射程、固伤与爆弹速度。
#[test]
fn gunner_launcher_laser_pvp() -> Result<()> {
    laser_pvp(2)
}

/// 在决斗场按女枪 39、71 自己的 SKL 和装备修正重放。
#[test]
fn at_launcher_laser_pvp() -> Result<()> {
    laser_pvp(5)
}

/// 共用人物与物件入口，读取当前职业自己的技能和装备来源。
fn laser_pvp(job: u8) -> Result<()> {
    use crate::skill::{SkillDataSource, SkillModification};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut p = player_for_job(&a, job, 39, 1, true, false)?;
    let dungeon = [39, 71].map(|id| p.runtime.skills.skills[&id].data.level_info[0][0]);
    p.install_pvp_skills(&a, &table, &[])?;
    for (i, id) in [39, 71].into_iter().enumerate() {
        assert_ne!(
            dungeon[i],
            p.runtime.skills.skills[&id].data.level_info[0][0]
        );
    }
    let rule = |skill, index, amount, mode| SkillModification {
        job: i32::from(job),
        skill,
        index,
        source: SkillDataSource::StaticData,
        operation: 0,
        amount,
        mode,
    };
    let weapon = &mut p.skill_environment.modifier.slots[9];
    weapon
        .equipment
        .extend([rule(39, 1, 41, 4), rule(39, 1, 200, 3), rule(71, 3, 61, 4)]);
    weapon.appendage.push(rule(39, 1, 17, 14));
    let s = &p.runtime.skills.skills[&39];
    let reach = s.static_data(1, None) + 41 + 17;
    let percent = s.attack_percent(1, None);
    let fixed = s.fixed_damage(0, None) * 100 / percent;
    for arguments in [vec![39, 0], vec![39, 1, 0]] {
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(GunnerState::SubWeapon),
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    let beam = p.objects.instances.first().context("未创建决斗场光束")?;
    let atk = beam.attack.as_ref().unwrap();
    assert_eq!(
        (atk.damage, atk.damage_bonus),
        (fixed as f32, percent - 100)
    );
    let bounds = beam.animation.as_ref().unwrap().clip.frames[3].attack_boxes[0];
    assert_eq!(bounds[0] + bounds[3], reach);
    p.leave_room_objects(0)?;
    p.place_in_scene(0, 0, [720, 300])?;
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(GunnerState::Extruder),
        arguments: vec![0],
        priority: 1,
        sent: true,
    })?;
    let speed = p.runtime.skills.skills[&71].static_data(3, None) + 61;
    let attack = p.runtime.skills.skills[&71].fixed_damage(0, None);
    let mut fired = false;
    for now in (10..=3600).step_by(10) {
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        if let Some(o) = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 22237)
        {
            if o.received_state == Some(3) {
                assert_eq!(o.particle.as_ref().unwrap().axes[0].first[0], speed);
                fired = true;
            }
            if o.received_state == Some(4) {
                assert_eq!(o.attack.as_ref().unwrap().damage, attack as f32);
                assert!(fired);
                return Ok(());
            }
        }
    }
    anyhow::bail!("决斗场 X-1 未进入爆炸阶段")
}

/// 未学习 41 时持续按键也必须自动发射，状态 26 的参数不带时长。
#[test]
fn gunner_launcher_laser_unlearned() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = player(&a, 39, 1, true, false)?;
    p.runtime.skills.skills.get_mut(&41).unwrap().set_learned_level(0);
    let mut d = BindingInputContext::default();
    let mut fired = false;
    for t in (1..=2001).step_by(10) {
        sample(&mut p, &mut d, t, true)?;
        let shooting = p.runtime.pending_request().is_some_and(|q| {
            q.state.job::<GunnerState>() == Some(GunnerState::SubWeapon)
                && q.arguments.as_slice() == [39, 1]
        });
        p.apply_local_notifications()?;
        assert!(p.skill_hold(39).is_none());
        if shooting {
            fired = true;
            assert_eq!(p.objects.instances[0].definition.index, 22017);
            assert_eq!(p.objects.instances[0].level, 0);
            break;
        }
    }
    assert!(fired);
    Ok(())
}

/// 6FD869、702677 按下普攻后再按 39，只有本次已学 89 时发起 26 并扣除 MP。
#[test]
fn gunner_launcher_laser_cancel() -> Result<()> {
    laser_cancel(2)
}

/// 按女枪 89 的实际学习状态从普攻转入激光炮，核实 MP。
#[test]
fn at_launcher_laser_cancel() -> Result<()> {
    laser_cancel(5)
}

/// 共用人物与物件入口，读取当前职业自己的技能和装备来源。
fn laser_cancel(job: u8) -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for learned in [false, true] {
        let mut p = player_for_job(&a, job, 39, 5, true, false)?;
        if !learned {
            p.runtime.skills.skills.get_mut(&89).unwrap().set_learned_level(0);
        }
        let mut input = BindingInputContext::default();
        let attack = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
        for now in [1, 11] {
            input.primary.set_key(attack, now == 1);
            sample(&mut p, &mut input, now, false)?;
            p.apply_local_notifications()?;
        }
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        let before = p.usage.mp.value;
        sample(&mut p, &mut input, 21, true)?;
        assert_eq!(p.runtime.pending_request().is_some_and(|q| {
            q.state.job::<GunnerState>() == Some(GunnerState::SubWeapon)
                && q.arguments.as_slice() == [39, 0]
        }), learned);
        p.apply_local_notifications()?;
        assert_eq!(p.usage.mp.value < before, learned);
        assert_eq!(p.skill_hold(39).unwrap().active, learned);
    }
    Ok(())
}

/// 70BFB5、70C6EE 直接切入死亡动作。只有已离枪的压缩量子炮继续由物件推进。
#[test]
fn gunner_launcher_laser_death() -> Result<()> {
    laser_death(2)
}

/// 死亡时按女枪角色的 39、71 发射阶段检查物件留存。
#[test]
fn at_launcher_laser_death() -> Result<()> {
    laser_death(5)
}

/// 共用人物与物件入口，读取当前职业自己的技能和装备来源。
fn laser_death(job: u8) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, fired) in [(39, false), (71, false), (39, true), (71, true)] {
        let mut p = player_for_job(&a, job, id, 1, true, false)?;
        let mut input = BindingInputContext::default();
        let mut died = false;
        for now in (1..=3001).step_by(10) {
            sample(&mut p, &mut input, now, now == 1 || !fired)?;
            p.apply_local_notifications()?;
            if fired {
                if !p.objects.instances.iter().any(|o| o.attack_enabled) {
                    continue;
                }
            } else if !p.skill_hold(id).is_some_and(|h| h.active && h.progress > 0.) {
                continue;
            }
            p.runtime.hp.dead = true;
            p.runtime.hp.value = 0;
            p.receive_state(&StateRequest {
                state: CharacterState::Dead,
                arguments: vec![0],
                priority: 3,
                sent: false,
            })?;
            assert_eq!(p.runtime.action.state, CharacterState::Dead);
            assert!(!p.skill_hold(id).unwrap().active);
            let active = p.objects.instances.iter().filter(|o| !o.dead).count();
            assert_eq!(active, usize::from(id == 71 && fired));
            died = true;
            break;
        }
        assert!(died, "未进入死亡检查阶段，技能 {id} 已发射 {fired}");
    }
    Ok(())
}

/// 中断未发射的动作，检查持有输入与循环层撤销，后续时钟不能再次触发。
#[test]
fn gunner_launcher_laser_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [39, 71] {
        let mut p = player(&a, id, 1, true, false)?;
        let mut d = BindingInputContext::default();
        for t in (1..=3001).step_by(10) {
            sample(&mut p, &mut d, t, true)?;
            p.apply_local_notifications()?;
            if p.skill_hold(id)
                .is_some_and(|h| h.active && h.progress > 0.)
            {
                p.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
                assert!(!p.skill_hold(id).unwrap().active);
                break;
            }
        }
        sample(&mut p, &mut d, 3101, false)?;
        p.apply_local_notifications()?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 660009 的男女枪两列只各加一次 18%，核验 41 L1 及满蓄后实际 22017 攻击副本。
#[test]
fn equipment_completion_charged_laser() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    for job in [2, 5] {
        for (ids, expected) in [(&[][..], 40), (&[660009], 47)] {
            let mut p = player_for_job(&a, job, 39, 3, true, false)?;
            let gear = rules.test_gear(&a, &catalog, job, ids)?;
            gear.install_modifiers(&mut p.skill_environment.modifier);
            gear.install_attacks(&mut p.runtime.resources);
            let c = &p.runtime.skills.skills[&41];
            let limit = c.level_data(0, c.level, None);
            assert_eq!(c.level_data(1, c.level, Some(&mut p.skill_environment.modifier)), expected);
            let percent = p.runtime.skills.skills[&39].attack_percent(1, None);
            for arguments in [vec![39, 0], vec![39, 1, limit]] {
                p.receive_state(&StateRequest {
                    state: CharacterState::for_job(GunnerState::SubWeapon),
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
            let beam = p.objects.instances.iter().find(|o| o.definition.index == 22017).context("缺少满蓄光束")?;
            let rate = f64::from(expected as f32 * 0.01);
            assert_eq!(beam.attack.as_ref().unwrap().damage_bonus,
                ((1. + rate) * f64::from(percent) - 100.) as i32);
        }
    }
    Ok(())
}
