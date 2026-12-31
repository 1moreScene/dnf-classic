//! 崩拳原入口参数、首帧方向采样及实际状态生命周期的执行对照。
use super::*;
use crate::{character::StateRequest, jobs::player::PlayerCharacter};

/// 实际角色按原三十级与三档攻速收状态，不以另一个简化参数函数代替安装消费者。
#[test]
fn noirpera_fighter_dash_native_entries() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-melee.json"),
    )?)?;
    let mut actor = PlayerCharacter::load_job(&pvf, 1, [300., 300., 0.], 0, 0, 60, 2)?;
    let mut count = 0;
    for row in evidence["entries"]
        .as_array()
        .context("missing native entries")?
        .iter()
        .filter(|row| row["skill"] == 80)
    {
        actor.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: false,
        })?;
        actor.install_skills(&pvf, &[[80, row["level"].as_u64().unwrap() as u8]])?;
        actor.runtime.resources.attributes.attack_speed = row["speed"].as_i64().unwrap() as i32;
        actor
            .runtime
            .resources
            .character_hit_info
            .as_mut()
            .unwrap()
            .scale = 1.;
        actor.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::DashPunch),
            arguments: vec![],
            priority: 1,
            sent: false,
        })?;
        let r = &actor.runtime;
        assert_eq!(r.resources.motions.getCurrentAnimation().unwrap().0.index, 54);
        assert_eq!(
            r.resources.motions.attack.damage_bonus + 100,
            row["percent"].as_i64().unwrap() as i32,
            "{row:?}"
        );
        assert_eq!(
            r.resources.motions.attack.hit_scale,
            row["hit_scale"].as_f64().unwrap() as f32,
            "{row:?}"
        );
        assert_eq!(r.movement.rate_sources, [2; 2]);
        assert_eq!(r.movement.rate_multipliers, [1.; 2]);
        assert_eq!(
            r.movement.animation_rate,
            row["speed"].as_i64().unwrap() as i32,
            "{row:?}"
        );
        assert_eq!(
            actor
                .effects
                .animations
                .iter()
                .filter(|e| e.attached && e.path.contains("dashpunch"))
                .count(),
            2
        );
        assert!(
            !actor
                .effects
                .animations
                .iter()
                .find(|e| e.path.ends_with("dashpunchsub.ani"))
                .unwrap()
                .attached
        );
        count += 1;
    }
    assert_eq!(count, 90);
    Ok(())
}

/// 同一真实执行器对照原首帧门，重复推进和非控制端不会重新采样输入方向。
#[test]
fn noirpera_fighter_dash_native_movement() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-melee.json"),
    )?)?;
    let mut actor = PlayerCharacter::load_job(&pvf, 1, [300., 300., 0.], 0, 0, 60, 2)?;
    actor.install_skills(&pvf, &[[80, 20]])?;
    let mut fixture_layers = Vec::new();
    let mut fighter = Fighter::load(&pvf, &mut actor.runtime, &mut fixture_layers, 0)?;
    for row in evidence["dash_movement"]
        .as_array()
        .context("missing native movement")?
    {
        actor.runtime.controlling = true;
        actor.runtime.physics.locally_controlled = true;
        actor.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::DashPunch),
            arguments: vec![],
            priority: 1,
            sent: false,
        })?;
        let r = &mut actor.runtime;
        r.controlling = row["controls"].as_bool().unwrap();
        r.physics.locally_controlled = r.controlling;
        let directions = [
            MovementDirection::Left,
            MovementDirection::Right,
            MovementDirection::Up,
            MovementDirection::Down,
            MovementDirection::Stopped,
        ];
        r.resources.facing = directions[row["facing"].as_u64().unwrap() as usize];
        r.resources.input_directions =
            std::array::from_fn(|i| directions[row["inputs"][i].as_u64().unwrap() as usize]);
        r.resources
            .motions
            .seek_frame(row["frame"].as_i64().unwrap() as i32, r.resources.now_ms)?;
        r.resources.motions.advance(r.resources.now_ms)?;
        fighter.moved = row["moved"].as_bool().unwrap();
        fighter.advance(r, &mut actor.skill_environment.modifier)?;
        assert_eq!(
            fighter.moved,
            row["result"].as_u64().unwrap() != 0,
            "{row:?}"
        );
        for call in row["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c[0] == "4B0")
        {
            let args = call[1].as_array().unwrap();
            let axis = args[0].as_u64().unwrap() as usize;
            let actual = r.movement.axes[axis];
            assert_eq!(
                actual.parameters.straight_speed,
                args[1].as_u64().unwrap() as i32,
                "{row:?}"
            );
            assert_eq!(
                actual.parameters.diagonal_speed,
                args[2].as_u64().unwrap() as i32,
                "{row:?}"
            );
            assert_eq!(
                actual.parameters.acceleration,
                args[4].as_u64().unwrap() as u32 as i32,
                "{row:?}"
            );
            assert!(!actual.accept_direction_input);
            assert!(actual.stop_at_zero_velocity);
        }
    }
    Ok(())
}

/// ACT 与装备共享三十号原字段，原浮点分支及最终 ATK 停顿消费者分别与原指令对照。
#[test]
fn noirpera_fighter_public_hit_pause_attribute() -> Result<()> {
    use crate::{attack::AttackInfo, character::equipment_effects::StatusProjection};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-melee.json"),
    )?)?;
    let mut actor = PlayerCharacter::load_job(&pvf, 1, [0.; 3], 0, 0, 60, 2)?;
    actor.runtime.attributes.reset_values();
    assert_eq!(actor.runtime.attributes.attack_hit_pause_attribute, 1.);
    for row in evidence["change_status_30"]
        .as_array()
        .context("missing original change status")?
    {
        let mut attributes = actor.runtime.attributes.clone();
        attributes.attack_hit_pause_attribute = row["initial"].as_f64().unwrap() as f32;
        let recovery = attributes.integer("[hit recovery]")?;
        let speed = attributes.action_speed("[attack speed]")?;
        let mut projection = StatusProjection::default();
        projection.sync(
            &mut attributes,
            vec![crate::global::status::CreateChangeStatus(
                30,
                row["percent"].as_bool().unwrap(),
                row["value"].as_f64().unwrap() as f32,
            )],
        )?;
        assert_eq!(
            attributes.attack_hit_pause_attribute.to_bits(),
            (row["result"].as_f64().unwrap() as f32).to_bits(),
            "{row}"
        );
        assert_eq!(attributes.integer("[hit recovery]")?, recovery);
        assert_eq!(attributes.action_speed("[attack speed]")?, speed);
        projection.sync(&mut attributes, vec![])?;
        assert_eq!(
            attributes.attack_hit_pause_attribute,
            row["initial"].as_f64().unwrap() as f32
        );
    }
    for row in evidence["attack_hit_pause"]
        .as_array()
        .context("missing original pause consumer")?
    {
        actor.runtime.resources.character_hit_info = None;
        actor.runtime.resources.attack_hit_pause_attribute =
            row["attribute_358"].as_f64().unwrap() as f32;
        actor.runtime.resources.install_attack(Some(&AttackInfo {
            hit_integer: row["pause"].as_i64().unwrap() as i32,
            ..Default::default()
        }));
        assert_eq!(
            actor.runtime.resources.motions.attack.hit_integer,
            row["result"].as_i64().unwrap() as i32,
            "{row}"
        );
    }
    Ok(())
}

/// 二十级原强拳成功回调经公共Buff状态实际执行，未到期、到期与驱散清理使用同一角色。
#[test]
fn noirpera_fighter_strongfist_native_and_lifecycle() -> Result<()> {
    use crate::attack::AttackInfo;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-buff.json"),
    )?)?;
    let mut actor = PlayerCharacter::load_job(&pvf, 1, [0.; 3], 0, 0, 60, 2)?;
    let mut now = 0;
    for row in evidence["strong_fist"]
        .as_array()
        .context("missing native StrongFist rows")?
    {
        actor.install_skills(&pvf, &[[37, row["level"].as_u64().unwrap() as u8]])?;
        actor.receive_state(&StateRequest {
            state: CharacterState::Buff,
            arguments: vec![37],
            priority: 1,
            sent: false,
        })?;
        assert!(!actor.runtime.common_skills.active(37));
        let deadline = now + 5000;
        while actor.runtime.action.state == CharacterState::Buff {
            now += 10;
            assert!(now < deadline, "StrongFist cast did not finish");
            actor.update(now, &Default::default(), None)?;
            actor.apply_notifications(None)?;
        }
        assert_eq!(actor.runtime.action.state, CharacterState::Standing);
        assert!(actor.runtime.common_skills.active(37));
        let changes = actor.runtime.common_skills.changes().collect::<Vec<_>>();
        for (actual, native) in changes.iter().zip(row["changes"].as_array().unwrap()) {
            assert_eq!(actual.kind, native["kind"].as_i64().unwrap() as i32);
            assert_eq!(actual.percent, native["percent"].as_bool().unwrap());
            assert_eq!(actual.value, native["value"].as_f64().unwrap() as f32);
        }
        assert_eq!(changes.len(), 3);
        let key = actor.runtime.resources.motions.getCurrentAnimation().unwrap().0;
        assert_eq!(
            actor
                .runtime
                .resources
                .motions
                .temporary_equipment
                .layers(key)
                .count(),
            1
        );
        assert!(
            actor
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("/gangcast.ani"))
        );
        let before_scale = actor.runtime.resources.class_hit_scale;
        assert_eq!(before_scale, row["multiplier"].as_f64().unwrap() as f32);
        actor.runtime.resources.install_attack(Some(&AttackInfo {
            hit_scale: 1.,
            ..Default::default()
        }));
        assert_eq!(
            actor.runtime.resources.motions.attack.hit_scale,
            before_scale
        );
        let end = now + row["duration"].as_i64().unwrap() as i32;
        now = end - 1;
        actor.update(now, &Default::default(), None)?;
        actor.apply_notifications(None)?;
        assert!(actor.runtime.common_skills.active(37));
        now = end;
        actor.update(now, &Default::default(), None)?;
        actor.apply_notifications(None)?;
        assert!(!actor.runtime.common_skills.active(37));
        assert_eq!(actor.runtime.resources.class_hit_scale, 1.);
        assert_eq!(
            actor
                .runtime
                .resources
                .motions
                .temporary_equipment
                .layers(key)
                .count(),
            0
        );
        assert!(
            !actor
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("/gangcast.ani"))
        );
        now += 10;
    }
    actor.receive_state(&StateRequest {
        state: CharacterState::Buff,
        arguments: vec![37],
        priority: 1,
        sent: false,
    })?;
    actor.receive_state(&StateRequest {
        state: CharacterState::Running,
        arguments: vec![],
        priority: 1,
        sent: false,
    })?;
    assert!(!actor.runtime.common_skills.active(37));
    actor.receive_state(&StateRequest {
        state: CharacterState::Buff,
        arguments: vec![37],
        priority: 1,
        sent: false,
    })?;
    for _ in 0..500 {
        now += 10;
        actor.update(now, &Default::default(), None)?;
        actor.apply_notifications(None)?;
        if actor.runtime.common_skills.active(37) {
            break;
        }
    }
    assert!(actor.runtime.common_skills.active(37));
    actor.runtime.common_skills.disenchant();
    now += 10;
    actor.update(now, &Default::default(), None)?;
    actor.apply_notifications(None)?;
    assert_eq!(actor.runtime.resources.class_hit_scale, 1.);
    assert!(!actor.runtime.common_skills.active(37));
    let key = actor.runtime.resources.motions.getCurrentAnimation().unwrap().0;
    assert_eq!(
        actor
            .runtime
            .resources
            .motions
            .temporary_equipment
            .layers(key)
            .count(),
        0
    );
    actor.receive_state(&StateRequest {state:CharacterState::Buff,arguments:vec![37],priority:1,sent:false})?;
    while actor.runtime.action.state==CharacterState::Buff {
        now+=10;actor.update(now,&Default::default(),None)?;actor.apply_notifications(None)?;
    }
    assert!(actor.runtime.common_skills.active(37));
    actor.runtime.hp.dead=true;actor.runtime.hp.value=0;
    actor.receive_state(&StateRequest {state:CharacterState::Dead,arguments:vec![0],priority:3,sent:false})?;
    actor.update(now+1,&Default::default(),None)?;
    assert!(actor.runtime.common_skills.active(37),"CNChangeStatus +40 must preserve its original deadline");
    assert!(actor.runtime.resources.class_hit_scale>1.);
    Ok(())
}

/// 旋风腿原缓存入口二百七十组，实际角色安装的轴、动画、攻击和最低高度分别对照。
#[test]
fn noirpera_fighter_whirl_native_entries()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/fighter-whirl.json"))?)?;
    let mut p=PlayerCharacter::load_job(&pvf,1,[300.,200.,0.],0,0,60,2)?;
    for row in evidence["entries"].as_array().context("missing WhirlwindKick native entries")? {
        p.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:false})?;
        p.install_skills(&pvf,&[[58,row["level"].as_u64().unwrap() as u8]])?;
        p.runtime.resources.attributes.attack_speed=row["speed"].as_i64().unwrap() as i32;
        p.runtime.physics.axes[2].position=row["height"].as_i64().unwrap() as f32;
        p.runtime.resources.input_directions=[MovementDirection::Stopped;2];
        p.receive_state(&StateRequest {state:CharacterState::for_job(FighterState::WhirlwindKick),arguments:vec![],priority:1,sent:false})?;
        let r=&p.runtime;
        assert_eq!(r.resources.motions.getCurrentAnimation().unwrap().0.index,18);
        assert_eq!(r.resources.motions.attack.damage_bonus+100,row["percent"].as_i64().unwrap() as i32);
        assert_eq!(r.physics.axes[2].position,(row["height"].as_i64().unwrap() as f32).max(30.));
        assert_eq!(r.physics.axes[2].velocity,0.);
        assert_eq!(r.physics.axes[2].acceleration,0);
        assert_eq!(r.movement.axes[0].parameters.straight_speed,250);
        assert_eq!(r.movement.axes[1].parameters.straight_speed,50);
        assert!(!r.movement.axes[0].accept_direction_input && r.movement.axes[1].accept_direction_input);
        assert_eq!(r.movement.rate_sources,[2,2]);
        assert_eq!(p.effects.animations.iter().filter(|e|e.attached && e.path.contains("whirlwindkick")).count(),2);
    }
    Ok(())
}

/// 旋风腿通过真实 PlayerCharacter.update 冻结周期与附层，命中暂停不提前消费末轮。
#[test]
fn noirpera_fighter_whirl_actual_pause_lifecycle()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut p=PlayerCharacter::load_job(&pvf,1,[300.,200.,0.],0,0,60,2)?;
    p.install_skills(&pvf,&[[58,1]])?;
    p.runtime.resources.attributes.attack_speed=1000;
    p.receive_state(&StateRequest {state:CharacterState::for_job(FighterState::WhirlwindKick),arguments:vec![],priority:1,sent:false})?;
    let mut cycles=0;
    for now in (0..=1450).step_by(10) {
        if now==110 {p.runtime.pause_for_hit(150)?;}
        p.runtime.resources.motions.hit_history.objects.insert(99);
        p.update(now,&Default::default(),None)?;
        if p.runtime.resources.motions.hit_history.objects.is_empty(){cycles+=1;}
        p.apply_notifications(None)?;
        if now<1430 {
            assert_eq!(p.runtime.action.state,CharacterState::for_job(FighterState::WhirlwindKick),"now={now}");
        } else {
            assert_eq!(p.runtime.action.state,CharacterState::Jump,"now={now}");
            break;
        }
    }
    assert_eq!(cycles,3);
    assert!(!p.effects.animations.iter().any(|e|e.attached && e.path.contains("whirlwindkick")));
    assert!(p.runtime.resources.outputs.iter().any(|o|matches!(o,crate::character::runtime_resources::ActionOutput::StopSoundGroup(21))));
    Ok(())
}

/// 原状态三十四打开跳跃指令，实际绑定按下提前退出时两层和循环声同时结束。
#[test]
fn noirpera_fighter_whirl_actual_jump_cancel()->Result<()> {
    use crate::character::input::LogicalKey;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut p=PlayerCharacter::load_job(&pvf,1,[300.,200.,0.],0,0,60,2)?;
    p.install_skills(&pvf,&[[58,1]])?;
    p.receive_state(&StateRequest {state:CharacterState::for_job(FighterState::WhirlwindKick),arguments:vec![],priority:1,sent:false})?;
    p.update(0,&Default::default(),None)?;
    let mut keys=crate::input::BindingInputContext::default();
    let key=p.skill_environment.bindings.keys[&(LogicalKey::Jump as i32)].key;
    keys.primary.set_key(key,true);
    let held=p.skill_environment.bindings.sample(&mut keys,&mut p.runtime,true);
    p.update(10,&held,None)?;
    assert_eq!(p.runtime.queue.pending.as_ref().unwrap().arguments,[1,0,50]);
    p.apply_notifications(None)?;
    assert_eq!(p.runtime.action.state,CharacterState::Jump);
    assert!(!p.effects.animations.iter().any(|e|e.attached&&e.path.contains("whirlwindkick")));
    Ok(())
}
