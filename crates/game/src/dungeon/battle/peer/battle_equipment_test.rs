/// 覆盖普通装备 21 处选敌的全部六种参数组合，检查边界、同距与两个读取同一对象的 HP 分支。
#[test]
fn goblin_equipment_targets() -> Result<()> {
    let (_, _, mut battle, _) = fixture()?;
    let first = battle.monsters.remove(0);
    for (id, x, hp) in [
        (1, 100, 5),
        (2, 30, 1),
        (3, -30, 8),
        (4, 299, 9),
        (5, -299, 6),
        (6, 300, 2),
        (7, 500, 1),
        (8, 1, 0),
        (9, 2, 4),
        (10, 3, 5),
    ] {
        let mut info = first.info.clone();
        info.monster_unique_id = id;
        let mut m = Monster::spawn(first.data.clone(), info, [x, 0, 0], id != 10, 0)?;
        m.hp = hp;
        m.acknowledged = id == 9;
        battle.monsters.push(m);
    }
    let select = |kind: &str, radius| {
        battle
            .equipment_targets([0; 3], 0, kind, radius)
            .into_iter()
            .map(|(id, _)| id[1])
            .collect::<Vec<_>>()
    };
    assert_eq!(select("enemy near", 300), [2]);
    assert_eq!(select("enemy far", 300), [4]);
    assert_eq!(select("enemy hp min", 300), [1]);
    assert_eq!(select("enemy hp max", 300), [1]);
    assert_eq!(select("all enemy", 500), [1, 2, 3, 4, 5, 6]);
    assert_eq!(select("all enemy", -1), [1, 2, 3, 4, 5, 6, 7]);
    assert!(
        battle
            .equipment_targets([0; 3], 100, "all enemy", -1)
            .is_empty()
    );
    Ok(())
}

/// 对照 EQU 引用清单逐个走创建工厂。使用固定位置和一级输入，仅核对创建与继承，不代替运动和命中测试。
#[test]
fn equipment_object_catalog() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let refs: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/equipment-effects-exe.json"
    )))?;
    let point = [180, 60, 0];
    let mut player = actor(&pvf, 11, point)?;
    player.objects.install_scene([0x111,11], false, Arc::from([]));
    player.runtime.attributes.weapon_attack[0].base = 125;
    player.runtime.attributes.weapon_attack[1].base = 321;
    player.runtime.attributes.armor_ignore_attack = [21,32];
    player.refresh_attributes()?;
    let mut indices = std::collections::BTreeSet::new();
    for entry in refs["references"].as_array().unwrap() {
        if entry["tag"] == "[passive object]" {
            indices.insert(entry["value"].as_u64().unwrap() as u32);
        }
    }
    assert_eq!(indices.len(), 48);
    for index in indices {
        let def = crate::passive_object::ObjectDefinition::load(&pvf, index)?;
        player.objects.create_stationary(def.into(), point, true, 1, 0, (0xf000, None))
            .with_context(|| format!("OBJ {index}"))?;
    }
    player.runtime.attributes.weapon_attack[0].base = 400;
    player.runtime.attributes.armor_ignore_attack = [0;2];
    player.refresh_attributes()?;
    for o in &player.objects.instances {
        let a = AttackerDamageProperties::from_attack_source(&player.runtime, Some(o))?;
        assert_eq!(a.weapon_attack, [125.,321.], "OBJ {}", o.definition.index);
        assert_eq!(a.armor_ignore_attack, [21,32], "OBJ {}", o.definition.index);
    }
    Ok(())
}

/// 32290 的火球由 22 发出，命中 11 控制的怪物。15 使用 11 的编号和 22 的武器资料。
#[test]
fn equipment_object_contact_child() -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    let pos = m.position();
    let bounds = crate::collision::CollisionBox::from_bounds([200,60,30,11,10,10]);
    let owner = [0x111, 22];
    let mut shooter = actor(&pvf, 22, pos)?;
    let mut mirror = actor(&pvf, 22, pos)?;
    let mut host = actor(&pvf, 11, pos)?;
    let effect = dnf_pvf::equipment::PassiveObjectEffect {
        index: 23008, level: 40, offset: [120,0,90], mode: 0, particle: "Straight.ptl".into(),
    };
    for (p, remote) in [(&mut shooter, false), (&mut mirror, true)] {
        p.runtime.controlling = !remote;
        p.objects.install_scene(owner, false, Arc::from([]));
        p.objects.create_equipment_particle(&pvf, &effect, pos, true, 0, Some((owner,0xf001)))?;
        p.objects.take_messages();
        p.objects.install_scene(owner, remote, Arc::from([]));
        p.runtime.attributes.weapon_attack[1].base = 321;
        p.refresh_attributes()?;
        let source = p.objects.instances[0].local_identity();
        let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
            p,
            source,
            m.identity(),
            bounds,
        );
        assert!(m.receive_attack(p, &hit, remote, &battle.rules, &mut battle.effects, None)?);
        assert_eq!(p.objects.instances.len(), 1);
    }
    let mut messages = vec![];
    mirror.objects.send_contact_children(11, 0xf000, &mut host.objects, 0, &mut messages)?;
    assert_eq!(messages.len(), 1);
    let packet = StationaryObjectPacket::<4>::decode_body(&messages[0].body)?;
    assert_eq!((packet.owner, packet.index, packet.parameter), (Some(owner),23016,0));
    assert_eq!(packet.identity[0], 0xf000);
    assert_eq!(packet.position, [205,65,35]);
    assert_eq!(packet.data, [60,0,0,0]);
    assert!(!shooter.objects.receive_contact_child(22, &packet, 0)?);
    let mut forged = packet.clone();
    forged.data[2] = 1;
    assert!(!shooter.objects.receive_contact_child(11, &forged, 0)?);
    assert!(shooter.objects.receive_contact_child(11, &packet, 0)?);
    assert!(!shooter.objects.receive_contact_child(11, &packet, 0)?);
    for p in [&shooter, &mirror] {
        let o = &p.objects.instances[1];
        assert_eq!(o.body_scale(), 60. * 0.01);
        assert!(o.attack.as_ref().unwrap().weapon_damage_apply);
        assert_eq!(AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?.weapon_attack[1], 321.);
    }
    // 同一控制端使用本机分配的编号。STUCK 不登记爆炸，成功后 +894 保证后续目标不会重发。
    for stuck in [true, false] {
        shooter.objects.create_equipment_particle(&pvf, &effect, pos, true, 0, Some((owner,0xf001)))?;
        shooter.objects.take_messages();
        let i = shooter.objects.instances.len() - 1;
        let source = shooter.objects.instances[i].local_identity();
        let hit = crate::global::network::SendHitObjectPacket(
            &mut shooter,
            source,
            m.identity(),
            bounds,
            stuck,
        );
        m.set_master(Some(22), 0);
        assert!(m.receive_attack(&mut shooter, &hit, true, &battle.rules, &mut battle.effects, None)?);
        if !stuck {
            shooter.objects.contact_creation(i, &bounds, Some(22), true, 0)?;
        }
        let requests = shooter.objects.take_messages();
        assert_eq!(requests.len(), usize::from(!stuck));
        if !stuck {
            let p = StationaryObjectPacket::<4>::decode_body(&requests[0].body)?;
            assert_eq!(p.identity[0], 0xf001);
            assert_eq!(p.data, packet.data);
        }
    }
    Ok(())
}

/// 两株藤蔓命中同一怪物，验证控制端和回放端都直接束缚，第二株离场不能解除第一株。
#[test]
fn equipment_object_vine() -> Result<()> {
    use crate::{character::active_status::ActiveStatus, passive_object::ObjectDefinition};
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut p = actor(&pvf, 11, [180, 60, 0])?;
    let m = &mut battle.monsters[0];
    m.hp = 100000;
    let pos = m.position();
    p.objects.install_scene([0x111, 11], false, Arc::from([m.object_candidate().unwrap()]));
    let def = Arc::new(ObjectDefinition::load(&pvf, 1030)?);
    let bounds = crate::collision::CollisionBox::from_bounds([200, 60, 30, 10, 10, 10]);
    for (id, stuck, control) in [(16, true, true), (17, false, false), (18, false, true)] {
        p.objects
            .create_stationary(def.clone(), pos, true, 1, 0, (0xf001, Some(id)))?;
        let hit = crate::global::network::SendHitObjectPacket(
            &mut p,
            [0xf001, id],
            m.identity(),
            bounds,
            stuck,
        );
        assert!(m.receive_attack(
            &mut p,
            &hit,
            control,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        assert_eq!(m.status_kinds().contains(&ActiveStatus::Hold), !stuck);
    }
    let mut bindings = vec![];
    p.objects.collect_vine_bindings(&mut bindings);
    assert_eq!(bindings.len(), 2);
    for id in [18,17] {
        p.objects.instances.iter_mut().find(|o| o.peer_id == Some([0xf001,id])).unwrap().destroy()?;
        p.objects.advance(1, pos, true)?;
        bindings.clear();
        p.objects.collect_vine_bindings(&mut bindings);
        for b in bindings.iter().copied() {
            m.apply_vine(b, &p.runtime.resources.statuses, 1)?;
            assert_eq!(m.status_kinds().contains(&ActiveStatus::Hold), id == 18);
        }
    }
    assert!(!m.status_kinds().contains(&ActiveStatus::Hold));
    Ok(())
}

/// 4AA888 只检查创建来源和当次 ATK。同一物件模板的装备版、普通版和无伤害版分别验证。
#[test]
fn equipment_object_attack_success() -> Result<()> {
    use crate::character::equipment_effects::EventContext;
    use crate::passive_object::ObjectDefinition;
    let (pvf, _, battle, _) = fixture()?;
    let mut player = actor(&pvf, 22, [180, 60, 0])?;
    player.runtime.controlling = true;
    let owner = player.runtime.network_identity.unwrap();
    player.objects.install_scene(owner, false, Arc::from([]));
    let m = &battle.monsters[0];
    let def = Arc::new(ObjectDefinition::load(&pvf, 48076)?);
    player.objects.create_equipment_stationary(def.clone(), m.position(), true, 1, 0, None)?;
    player.objects.create_stationary(def, m.position(), true, 1, 0, (0xf001, None))?;
    for (i, o) in player.objects.instances.iter().enumerate() {
        let packet = HitPacket {
            attacker: o.local_identity(), target: m.identity(), stuck: false, random_seed: 0,
            contact_x_bits: 0, contact_remaining: [0; 5],
        };
        let attack = o.attack.as_ref().unwrap();
        assert!(attack.has_damage());
        let test = |a| EventContext::from_attack_hit(&player, Some(o), a, &packet);
        assert_eq!(test(attack).is_some(), i == 1);
        let mut empty = attack.clone();
        empty.weapon_damage_apply = false;
        empty.damage = 0.;
        empty.absolute_damage = 0;
        assert!(test(&empty).is_none());
    }
    Ok(())
}

/// 两个独立物件只在同一帧覆盖哥布林。分别使用创建时的武器资料和自己的命中历史。
#[test]
fn equipment_object_simultaneous() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(22, Some(group), 0);
    let mut p = actor(&pvf, 22, [180, 60, 0])?;
    let other = actor(&pvf, 11, [400, 60, 0])?;
    p.runtime.controlling = true;
    p.objects.install_scene([0x111, 22], false, Arc::from([]));
    let pos = battle.monsters[0].position();
    let before = battle.monsters[0].hp;
    let def = Arc::new(ObjectDefinition::load(&pvf, 48076)?);
    for (id, power) in [(17, 125), (18, 400)] {
        p.runtime.attributes.weapon_attack[0].base = power;
        p.refresh_attributes()?;
        p.objects.create_equipment_stationary(def.clone(), pos, true, 1, 0, Some((0xf001, Some(id))))?;
        let o = p.objects.instances.last_mut().unwrap();
        // 隔离动画时序和贯穿，只覆盖一次真实地图碰撞与 13 收发。
        o.body_target = Some(1);
        o.body_boxes = vec![[-100,-100,0,200,200,200]];
        o.piercing_power = None;
        o.attack_enabled = true;
    }
    battle.update(&mut p, &room.collision, 0, &[&other])?;
    let ids = battle.hits.iter().map(|h| h.attacker).collect::<Vec<_>>();
    assert_eq!(ids, [[0xf001, 17], [0xf001, 18]]);
    assert_eq!(battle.monsters[0].hp, before);
    assert!(battle.equipment_hits.is_empty());
    for (o, power) in p.objects.instances.iter().zip([125., 400.]) {
        assert_eq!(AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?.weapon_attack[0], power);
        assert!(o.history.objects.contains(&battle.monsters[0].hit_key()));
    }
    battle.hits.clear();
    battle.update(&mut p, &room.collision, 1, &[&other])?;
    assert!(battle.hits.is_empty());
    Ok(())
}

/// 4AA360 的父对象副本不受下一次穿戴刷新影响，4FD290 仍取拥有者当前暴击率。
#[test]
fn equipment_object_inheritance() -> Result<()> {
    use crate::passive_object::{ObjectDefinition, ObjectSpawn};
    use crate::action::Key;
    let (pvf, _, battle, _) = fixture()?;
    let point = [180, 60, 0];
    let mut player = actor(&pvf, 11, point)?;
    let owner = [0x111, 11];
    player.objects.install_scene(owner, false, Arc::from([]));
    let def = Arc::new(ObjectDefinition::load(&pvf, 5000)?);
    use crate::character::equipment_effects::StatusProjection;
    let mut projection = StatusProjection::default();
    player.runtime.attributes.weapon_attack[0].base = 125;
    player.runtime.attributes.armor_ignore_attack = [21, 32];
    projection.sync(&mut player.runtime.attributes, vec![
        crate::global::status::CreateChangeStatus(6, true, 15.9),
        crate::global::status::CreateChangeStatus(7, true, -3.9),
        crate::global::status::CreateChangeStatus(7, false, 80.),
    ])?;
    player.refresh_attributes()?;
    let first = player.objects.create_stationary(def.clone(), point, true, 0, 0, (0xf000, Some(17)))?;
    projection.sync(&mut player.runtime.attributes, vec![])?;
    player.runtime.attributes.weapon_attack[0].base = 400;
    player.runtime.attributes.armor_ignore_attack = [42, 63];
    player.runtime.attributes.critical_hit[0] = 11.;
    player.refresh_attributes()?;
    player.objects.stationary_with_binding(ObjectSpawn {
        definition: def.clone(), level: 0, master: Some(Key::Passive(Some(owner), first)),
    }, point, true, 1, None)?;
    player.objects.create_stationary(def, point, true, 0, 2, (0xf000, Some(19)))?;
    let mut damages = Vec::new();
    for (i, o) in player.objects.instances.iter().enumerate() {
        let a = AttackerDamageProperties::from_attack_source(&player.runtime, Some(o))?;
        assert_eq!(a.weapon_attack[0], if i < 2 {125.} else {400.});
        assert_eq!(a.attack_bonus_percent, if i < 2 {[15., -3.]} else {[0.; 2]});
        assert_eq!(a.armor_ignore_attack, if i < 2 {[21, 32]} else {[42, 63]});
        assert_eq!(a.critical_hit[0], 11.);
        assert_eq!(a.object_flags, o.object_flags());
        assert_eq!(a.attribute_source_flags, player.runtime.queue.object_flags);
        let damage = DamageCalculationInput {
            attack: AttackInfo { damage: 100., weapon_damage_apply: true, ..Default::default() },
            attacker: a,
            defender: battle.monsters[0].defense_values(),
            event: DamageEvent::initial_character(0, 100, false, false),
            rules: battle.rules.clone(),
        }.calculate(&mut InitialEnvironment)?;
        damages.push(damage.damage);
    }
    assert_eq!(player.objects.instances.len(), 3);
    assert_eq!(damages[0], damages[1]);
    assert!(damages[0] > 0 && damages[2] > damages[0], "{damages:?}");
    Ok(())
}

/// 装备创建的 OBJ 62001 的原 ACT 在 0、5、10、15 帧生成 8746、8749，逐包核对直系归属和继承。
#[test]
fn equipment_object_inheritance_act() -> Result<()> {
    use crate::{particle_scene::ParticleScene, passive_object::ObjectDefinition};
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, BehaviorPacket, ParticleMovement, PassiveObjectPacket};
    let (pvf, _, _, _) = fixture()?;
    let pos = [480, 180, 0];
    let owner = [0x111, 11];
    let mut local = actor(&pvf, 11, pos)?;
    let mut remote = actor(&pvf, 11, pos)?;
    let mut particles = ParticleScene::default();
    let def = Arc::new(ObjectDefinition::load(&pvf, 62001)?);
    for (p, mirror) in [(&mut local, false), (&mut remote, true)] {
        p.objects.install_scene(owner, mirror, Arc::from([]));
        p.runtime.attributes.weapon_attack[0].base = 125;
        p.refresh_attributes()?;
        p.objects.create_stationary(def.clone(), pos, true, 0, 0, (0xf000, Some(17)))?;
        p.runtime.attributes.weapon_attack[0].base = 400;
        p.refresh_attributes()?;
    }
    let mut spawned = Vec::new();
    for now in (0..5000).step_by(16) {
        local.objects.advance(now, pos, true)?;
        remote.objects.advance(now, pos, true)?;
        particles.advance(&pvf, &mut local.objects, now)?;
        for msg in local.objects.take_messages() {
            if msg.opcode == DO_BEHAVIOR {
                remote.objects.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, now)?;
                continue;
            }
            if msg.opcode != CREATE_PASSIVE_OBJECT { continue; }
            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
            assert_eq!(p.owner, [0xf000, 17]);
            assert!(remote.objects.receive_moving_child(&pvf, &p, now)?, "frame {now} {}", p.index);
            assert!(!remote.objects.receive_moving_child(&pvf, &p, now)?);
            for character in [&local, &remote] {
                let child = character.objects.instances.iter().find(|o| o.peer_id == Some(p.identity)).unwrap();
                let a = AttackerDamageProperties::from_attack_source(&character.runtime, Some(child))?;
                assert_eq!(a.weapon_attack[0], 125.);
            }
            spawned.push(p.index);
        }
    }
    assert_eq!(spawned.iter().filter(|&&id| id == 8746).count(), 6, "{spawned:?}");
    assert_eq!(spawned.iter().filter(|&&id| id == 8749).count(), 4, "{spawned:?}");
    Ok(())
}

/// 62001 已经发出 ACT 后强制退场，模拟两次更新之间才收到子对象 15。
#[test]
fn equipment_object_inheritance_removed() -> Result<()> {
    use crate::{particle_scene::ParticleScene, passive_object::ObjectDefinition};
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, BehaviorPacket, ParticleMovement, PassiveObjectPacket};
    let (pvf, _, _, _) = fixture()?;
    let pos = [480, 180, 0];
    let owner = [0x111, 11];
    let mut local = actor(&pvf, 11, pos)?;
    let mut remote = actor(&pvf, 11, pos)?;
    let def = Arc::new(ObjectDefinition::load(&pvf, 62001)?);
    for (p, mirror) in [(&mut local,false),(&mut remote,true)] {
        p.objects.install_scene(owner,mirror,Arc::from([]));
        p.runtime.attributes.weapon_attack[0].base=125;
        p.refresh_attributes()?;
        p.objects.create_stationary(def.clone(),pos,true,0,0,(0xf000,Some(17)))?;
        p.runtime.attributes.weapon_attack[0].base=400;
        p.refresh_attributes()?;
        p.objects.advance(0,pos,true)?;
    }
    for msg in local.objects.take_messages() {
        if msg.opcode==DO_BEHAVIOR {
            remote.objects.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?,0)?;
        }
    }
    local.objects.instances[0].destroy()?;
    remote.objects.receive_destroy([0xf000,17])?;
    for p in [&mut local,&mut remote] {
        p.objects.advance(1,pos,true)?;
        assert!(p.objects.instances.is_empty());
    }
    ParticleScene::default().advance(&pvf,&mut local.objects,1)?;
    let mut children=0;
    for msg in local.objects.take_messages() {
        if msg.opcode!=CREATE_PASSIVE_OBJECT {continue;}
        let p=PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
        assert!(remote.objects.receive_moving_child(&pvf,&p,1)?);
        assert!(!remote.objects.receive_moving_child(&pvf,&p,1)?);
        for character in [&local,&remote] {
            let o=character.objects.instances.iter().find(|o|o.peer_id==Some(p.identity)).unwrap();
            let values=AttackerDamageProperties::from_attack_source(&character.runtime,Some(o))?;
            assert_eq!(values.weapon_attack[0],125.);
        }
        children+=1;
    }
    assert!(children>0);
    Ok(())
}

/// 22120 的 8063 从原始待机动作感知附近角色，等待后通过 attack.act 的第六帧生成 8036。
#[test]
fn equipment_object_inheritance_cypher() -> Result<()> {
    use crate::{action::{Candidate,Key,Kind},particle_scene::ParticleScene,passive_object::ObjectDefinition};
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, BehaviorPacket, StationaryObjectPacket};
    let (pvf,_,_,_)=fixture()?;
    let pos=[480,180,0];
    let owner=[0x111,11];
    let mut local=actor(&pvf,11,pos)?;
    let mut remote=actor(&pvf,11,pos)?;
    let mut particles=ParticleScene::default();
    let def=Arc::new(ObjectDefinition::load(&pvf,8063)?);
    let candidate=Candidate{
        key:Key::Character(owner),network:Some(owner),kind:Kind::Character(0),team:Some(0),
        position:pos,right:true,level:55,hp:Some(100),max:Some(100),mp:None,alive:true,
        confused:false,master:None,ai_target:None,attack:None,velocity:None,
    };
    for (p,mirror) in [(&mut local,false),(&mut remote,true)] {
        p.objects.install_scene(owner,mirror,Arc::from([candidate]));
        p.runtime.attributes.weapon_attack[0].base=125;
        p.refresh_attributes()?;
        p.objects.create_stationary(def.clone(),pos,true,0,0,(0xf000,Some(17)))?;
        p.runtime.attributes.weapon_attack[0].base=400;
        p.refresh_attributes()?;
    }
    let mut states=Vec::new();
    let mut children=Vec::new();
    for now in (0..14500).step_by(16) {
        local.objects.advance(now,pos,true)?;
        remote.objects.advance(now,pos,true)?;
        particles.advance(&pvf,&mut local.objects,now)?;
        for msg in local.objects.take_messages() {
            match msg.opcode {
                DO_BEHAVIOR=>remote.objects.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?,now)?,
                SET_STATE=>{
                    let state=SetStatePacket::decode_body(&msg.body)?;
                    states.push(state.state);
                    remote.objects.receive_object_state(&state,now)?;
                }
                CREATE_PASSIVE_OBJECT=>{
                    let p=StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!((p.owner,p.index,p.parameter),(Some([0xf000,17]),8036,45));
                    assert!(remote.objects.receive_child(&pvf,&p,now)?);
                    assert!(!remote.objects.receive_child(&pvf,&p,now)?);
                    for character in [&local,&remote] {
                        let child=character.objects.instances.iter().find(|o|o.peer_id==Some(p.identity)).unwrap();
                        assert!(child.homing);
                        assert_eq!(AttackerDamageProperties::from_attack_source(&character.runtime,Some(child))?.weapon_attack[0],125.);
                    }
                    children.push((now,p.identity));
                }
                _=>{}
            }
        }
        if children.len()>=2 {break;}
    }
    assert_eq!(children.len(),2,"states={states:?} children={children:?}");
    assert!(children[1].0-children[0].0>=4000);
    assert_ne!(children[0].1,children[1].1);
    assert!(!local.objects.instances.iter().any(|o|o.peer_id==Some(children[0].1)));
    Ok(())
}

/// 对真实的 467 条指定敌人的异常执行同一构造和 0E 回放，施法无目标时单独计数。
#[test]
fn goblin_equipment_status_catalog() -> Result<()> {
    use crate::character::{
        StateRequest,
        active_status::{ActiveStatus::{Sleep, Stun}, ActiveStatusSource},
        equipment_effects::{EquipmentEffects, status_request},
    };
    use dnf_pvf::equipment::{Catalog, EquipmentEffect as Effect, EquipmentTest};
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    player.runtime.controlling = true;
    let source = ActiveStatusSource::character(&player.runtime)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let m = &mut battle.monsters[0];
    let mut counts = [0; 3];
    let mut random = EquipmentEffects::default();
    let states = &player.runtime.resources.statuses;
    for (&id, item) in &catalog.0 {
        if !(9..=18).contains(&item.slot) {
            continue;
        }
        let Some(p) = &item.parameters else {
            continue;
        };
        for ability in
            std::iter::once(&p.ability).chain(p.set.abilities.values().map(|s| &s.ability))
        {
            for c in &ability.conditions {
                let mut duration = 0;
                let mut timing = crate::character::equipment_effects::EffectDuration::default();
                let mut enemy = false;
                for effect in &c.effects {
                    match effect {
                        Effect::Target(name, _) => enemy = name == "enemy",
                        Effect::Duration(n) => duration = *n,
                        Effect::ActiveStatus(name, ..) if enemy => {
                            if c.tests
                                .iter()
                                .any(|t| matches!(t, EquipmentTest::Casting(_)))
                            {
                                counts[0] += 1;
                                continue;
                            }
                            counts[if name == "any" { 1 } else { 2 }] += 1;
                            let kind = random.equipment_status_kind(name).unwrap();
                            let effective = timing.resolve(duration, m.human_armor());
                            let slot =
                                status_request(effect, kind, &states.table, MONSTER, effective)
                                    .unwrap();
                            if name == "any" && slot.duration == 0 {
                                continue;
                            }
                            m.statuses = Some(Box::new(states.empty_like()));
                            let packet = m
                                .equipment_status(&pvf, 11, slot, source, 0, 3)?
                                .with_context(|| format!("未安装 {id} {kind:?}"))?;
                            let decoded =
                                ActiveStatusPacket::decode_body(&packet.message()?.body)?;
                            assert_eq!(decoded, packet);
                            let applied = m
                                .statuses
                                .as_ref()
                                .unwrap()
                                .get(kind)
                                .instances
                                .first()
                                .unwrap();
                            assert_eq!(applied.duration, i32::from(packet.duration), "{id}");
                            assert_eq!(
                                applied.parameters,
                                packet
                                    .parameters
                                    .iter()
                                    .copied()
                                    .map(i32::from)
                                    .collect::<Vec<_>>(),
                                "{id}"
                            );
                            let duration = applied.duration;
                            if matches!(kind, Sleep | Stun) {
                                // 补齐战斗更新的动作切换。睡眠进入四，眩晕进入九后才开始计时。
                                m.advance_equipment(0, true)?;
                                if kind == Sleep {
                                    m.advance_sleep(0)?;
                                    assert_eq!(m.state, State::Damage);
                                } else {
                                    m.sync_hold(0, true)?;
                                    assert_eq!(m.state, State::Held);
                                }
                                m.advance_equipment(0, false)?;
                                m.advance_equipment(duration - 1, false)?;
                                assert!(m.status_kinds().contains(&kind), "{id} {kind:?}");
                            }
                            m.advance_equipment(duration, false)?;
                            assert!(m.status_kinds().is_empty(), "{id} {kind:?}");
                            if kind == Sleep {
                                m.switch(State::Waiting, duration)?;
                            } else if kind == Stun {
                                m.sync_hold(duration, true)?;
                                assert_eq!(m.state, State::Waiting);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    assert_eq!(counts, [2, 6, 459]);
    let id = player.z_skill();
    player.install_skills(&pvf, &[[id.try_into()?, 1]])?;
    player.receive_skill_use(&crate::character::skill_use::SkillUseNotification {
        skill: id.try_into()?,
        level: 1,
        remaining_mp: player.usage.mp.value,
        run_skill_hooks: false,
    })?;
    assert_eq!(player.runtime.action.getCurrentSkillIndex(), id);
    let level = player.runtime.skills.skills[&id].level;
    player.equipment_skill_level("fighter", id, 5);
    assert_eq!(player.runtime.skills.skills[&id].level, level);
    player.equipment_skill_level("swordman", id, 5);
    assert!(player.runtime.skills.skills[&id].level > level);
    player.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 0,
        sent: false,
    })?;
    assert_eq!(player.runtime.skills.skills[&id].level, level);
    assert!(player.runtime.character.temporary_skill_levels.is_empty());
    Ok(())
}

/// 逐件用登记条件核验本击的增伤、暴击、减伤与怪物属性，并检查没有修改共享模板。
#[test]
fn goblin_equipment_modifiers() -> Result<()> {
    use crate::character::equipment_effects::{EffectSource, damage::HitConditions};
    use dnf_pvf::equipment::{Catalog, EquipmentEffect as Effect, EquipmentTest as Test};
    let (pvf, _, mut battle, _) = fixture()?;
    let player = actor(&pvf, 11, [180, 60, 0])?;
    let r = &player.runtime;
    let m = &mut battle.monsters[0];
    let base = DamageCalculationInput {
        attack: AttackInfo {
            damage: 1000.,
            critical_hit: 100.,
            ..Default::default()
        },
        attacker: AttackerDamageProperties::initial_character(
            &r.attributes,
            r.queue.object_flags,
            r.level,
        )?,
        defender: DefenderDamageProperties::initial_character(
            &r.attributes,
            r.queue.object_flags,
            r.level,
        )?,
        event: DamageEvent::initial_character(0, 100, true, true),
        rules: battle.rules.clone(),
    };
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut totals = [0; 4];
    for (&item, equ) in &catalog.0 {
        if !(9..=18).contains(&equ.slot) {
            continue;
        }
        let Some(p) = &equ.parameters else { continue };
        for c in std::iter::once(&p.ability)
            .chain(p.set.abilities.values().map(|a| &a.ability))
            .flat_map(|a| &a.conditions)
        {
            let mut enemy = false;
            for e in &c.effects {
                match e {
                    Effect::Target(kind, _) => {
                        enemy = kind == "enemy";
                        continue;
                    }
                    Effect::Stat(change) if enemy => {
                        let initial = m.defense_values();
                        m.equipment_stat(change, 10000, 0);
                        let changed = m.defense_values();
                        match change.kind {
                            5 => assert_eq!(changed.defense[0], initial.defense[0] - 2500),
                            32 => assert_eq!(changed.defense[1], initial.defense[1] - 2500),
                            24 => assert_eq!(
                                changed.elemental_resistance,
                                initial.elemental_resistance.map(|v| v - 6)
                            ),
                            _ => panic!("未验证的怪物属性 {item}"),
                        }
                        m.advance_equipment(10000, true)?;
                        assert_eq!(m.defense_values().defense, initial.defense);
                        assert_eq!(
                            m.defense_values().elemental_resistance,
                            initial.elemental_resistance
                        );
                        totals[3] += 1;
                        continue;
                    }
                    Effect::IncreaseDamage(..)
                    | Effect::IncreaseCriticalDamage(..)
                    | Effect::AddAbsoluteDefense(..) => {}
                    _ => continue,
                }
                let rules = HitConditions::collect(
                    &[EffectSource {
                        enchant: None,
                        item,
                        slot: equ.slot,
                        set: None,
                        aura: None,
                        conditions: vec![c.clone()],
                    }],
                    0,
                );
                let mut input = base.clone();
                if c.tests
                    .iter()
                    .any(|t| matches!(t, Test::AttackType(s) if s == "magical"))
                {
                    input.attack.attack_type = 1;
                }
                rules.attack(&mut input, [0; 3], [150, 0, 0], 3);
                rules.defend(&mut input, 19, 3, || Ok(100))?;
                match e {
                    Effect::IncreaseDamage(_, n) => {
                        totals[0] += 1;
                        assert_eq!(
                            input.attacker.final_damage_bonus_percent, *n as f32,
                            "{item}"
                        );
                    }
                    Effect::IncreaseCriticalDamage(_, n) => {
                        totals[1] += 1;
                        assert_eq!(
                            input.attacker.critical_damage_multiplier,
                            1. + *n as f32 / 100.,
                            "{item}"
                        );
                    }
                    Effect::AddAbsoluteDefense(kind, _, n) => {
                        totals[2] += 1;
                        let mut expected = base.defender.flat_reduction;
                        for (i, name) in ["physical", "magical"].iter().enumerate() {
                            if kind == "all" || kind == name {
                                expected[i] += *n as f32;
                            }
                        }
                        assert_eq!(input.defender.flat_reduction, expected, "{item}");
                        let mut unchanged = base.clone();
                        unchanged.attack.critical_hit = 0.;
                        unchanged.event.back_attack = false;
                        unchanged.event.counter_attack = false;
                        if c.tests.len() > 1 {
                            rules.defend(&mut unchanged, 20, 3, || Ok(100))?;
                            assert_eq!(
                                unchanged.defender.flat_reduction, base.defender.flat_reduction,
                                "{item}"
                            );
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
    assert_eq!(totals, [15, 2, 25, 3]);
    Ok(())
}

/// 用真实 EQU 的参数走本次伤害封送，并用哥布林检测解除、击退与反伤模板。
#[test]
fn goblin_equipment_damage() -> Result<()> {
    use crate::character::{
        active_status::StatusAttack,
        equipment_effects::{EffectSource, EquipmentEffects, damage::HitConditions},
    };
    use dnf_pvf::equipment::Catalog;
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [180, 60, 0])?;
    player.runtime.controlling = true;
    let catalog = Catalog::load_runtime(&pvf)?;
    let source = |id| {
        let item = catalog.get(id).unwrap();
        EffectSource {
            enchant: None,
            item: id,
            slot: item.slot,
            set: None,
            aura: None,
            conditions: {
                let p = item.parameters.as_ref().unwrap();
                std::iter::once(&p.ability)
                    .chain(p.set.abilities.values().map(|s| &s.ability))
                    .flat_map(|a| a.conditions.iter().cloned())
                    .collect()
            },
        }
    };
    let r = &player.runtime;
    let mut input = DamageCalculationInput {
        attack: AttackInfo {
            damage: 1000.,
            critical_hit: 100.,
            ..Default::default()
        },
        attacker: AttackerDamageProperties::initial_character(
            &r.attributes,
            r.queue.object_flags,
            r.level,
        )?,
        defender: DefenderDamageProperties::initial_character(
            &r.attributes,
            r.queue.object_flags,
            r.level,
        )?,
        event: DamageEvent::initial_character(0, 100, false, false),
        rules: battle.rules.clone(),
    };
    let baseline = input.calculate(&mut InitialEnvironment)?;
    assert!(baseline.critical && baseline.damage > 0);
    let mut initial = input.clone();
    HitConditions::collect(&[source(20133), source(32007)], 0).attack(
        &mut input,
        [0; 3],
        [20, 0, 0], 3,
    );
    assert_eq!(input.attacker.final_damage_bonus_percent, 8.);
    assert_eq!(input.attacker.critical_damage_multiplier, 1.4);
    assert!(input.calculate(&mut InitialEnvironment)?.damage > baseline.damage);
    assert_eq!(initial.calculate(&mut InitialEnvironment)?, baseline);
    let defense = HitConditions::collect(&[source(10492), source(10889)], 0);
    let original = initial.defender.flat_reduction;
    defense.defend(&mut initial, 100, 3, || Ok(100))?;
    assert_eq!(initial.defender.flat_reduction, original.map(|v| v + 40.));
    let reduced = initial.calculate(&mut InitialEnvironment)?;
    assert!(reduced.critical && reduced.damage < baseline.damage);
    let mut effects = EquipmentEffects::default();
    let maximum = player.runtime.attributes.integer("[hp max]")?;
    player.runtime.hp.value = maximum / 2;
    effects.restore("HP", "%", 10, 1000, 0, &player)?;
    effects.advance_restores(&mut player, 1000)?;
    assert_eq!(player.runtime.hp.value, maximum / 2 + maximum / 10);
    let m = &mut battle.monsters[0];
    let base = m.defense_values().defense;
    let change = crate::global::status::CreateChangeStatus(5, false, -5.);
    m.equipment_stat(&change, 100, 0);
    m.attach_stat(&change, 100, 0, true);
    assert_eq!(m.defense_values().defense[0], base[0] - 10);
    m.disenchant();
    assert_eq!(m.defense_values().defense[0], base[0] - 5);
    m.advance_equipment(100, true)?;
    assert_eq!(m.defense_values().defense, base);
    m.equipment_knockback(22, false, 100)?;
    assert!(!matches!(m.state, State::Knockback(_)));
    m.equipment_knockback(11, false, 100)?;
    assert!(matches!(m.state, State::Knockback(_)));
    assert_eq!(m.state_packet().arguments.get(5), Some(&1));
    for index in StatusAttack::THORN {
        let m = &mut battle.monsters[0];
        m.hp = m.data.hp;
        let p = m.immediate_packet(index, 5, Some([0x111, 11]));
        let (_, packet) = battle.immediate_hit(&pvf, &mut player, p, None, None)?.unwrap();
        assert!(!packet.stuck);
        assert_eq!(battle.monsters[0].take_damage_reports().len(), 1);
    }
    Ok(())
}

/// 本体与投掷物共用受击入口；真实角色、目标控制端、远端回放与状态到期共用洛兰夹具。
#[test]
fn goblin_equipment_receiver() -> Result<()> {
    use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [100, 60, 0])?;
    player.runtime.controlling = true;
    let m = &mut battle.monsters[0];
    let id = m.identity();
    let attack = AttackInfo {
        absolute_damage: 5,
        damage_reaction: 0,
        ..Default::default()
    };
    let contact = || Contact {
        bounds: CollisionBox::from_bounds([0; 6]),
        direction: facing(true),
        facing: facing(true),
        custom: None,
    };
    let mut events = vec![];
    for controlling in [false, true] {
        player.runtime.controlling = controlling;
        Monster::strike(
            (&m.data, MONSTER, m.attack_stuck_penalty()),
            &m.attack_values(),
            id,
            m.position(),
            &mut events,
            &mut player,
            &battle.rules,
            &attack,
            1,
            contact(),
            &mut battle.effects,
        )?;
        assert_eq!(events.len(), if controlling { 2 } else { 0 });
    }
    assert_eq!(events[0].0.code(), 1);
    assert_eq!(events[1].0.code(), 6);
    assert_eq!(events[0].1.target, Some(id));
    assert!(events[1].1.damage > 0);
    let source = ActiveStatusSource::character(&player.runtime)?;
    let slot = crate::attack::AttackActiveStatus {
        status: ActiveStatus::Curse as i32,
        level: 33,
        duration: 20000,
        parameters: vec![20; 4],
        ..Default::default()
    };
    assert!(
        m.equipment_status(&pvf, 22, slot.clone(), source, 0, 3)?
            .is_none()
    );
    let packet = m.equipment_status(&pvf, 11, slot, source, 0, 3)?.unwrap();
    assert_eq!(m.status_kinds(), [ActiveStatus::Curse]);
    assert_eq!(m.attack_values().strength, m.data.attacker.strength - 20.);
    let raw = packet.message()?;
    let decoded = ActiveStatusPacket::decode_body(&raw.body)?;
    let (_, _, mut replica, group) = fixture()?;
    replica.install_control(22, Some(group), 0);
    assert!(!replica.receive_monster_status(&pvf, 22, &decoded, source, 0)?);
    assert!(replica.receive_monster_status(&pvf, 11, &decoded, source, 0)?);
    assert_eq!(replica.monsters[0].status_kinds(), [ActiveStatus::Curse]);
    // 4BFA9A 的单精度 0.01 略小于百分之一，原 20000 经 CRT 截断到 19999。
    assert_eq!(packet.duration, 19999);
    m.advance_equipment(19998, true)?;
    assert_eq!(m.status_kinds(), [ActiveStatus::Curse]);
    m.advance_equipment(19999, true)?;
    assert!(m.status_kinds().is_empty());
    assert_eq!(m.attack_values().strength, m.data.attacker.strength);
    let pos = m.position();
    let n = battle.equipment_targets(pos, 0, "enemy near", 1);
    assert_eq!(n[0].0, id);
    assert!(
        battle
            .equipment_targets([pos[0] + 1, pos[1], pos[2]], 0, "enemy near", 1)
            .is_empty()
    );
    Ok(())
}

/// 洛兰哥布林的命中通知驱动两件真实 EQU，经可靠队列在另一端查回相同元素和持续时间。
#[test]
fn goblin_equipment_attack() -> Result<()> {
    use crate::character::equipment_effects::{
        EffectSource, EquipmentEffects, EquipmentEvent, probability_draw,
    };
    use dnf_pvf::equipment::{Catalog, EquipmentEffect};
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(22, Some(group), 0);
    let mut player = actor(&pvf, 22, [180, 60, 0])?;
    player.runtime.controlling = true;
    let target = &mut battle.monsters[0];
    let before = target.hp;
    let mut packet = HitPacket {
        attacker: [0x111, 22],
        target: target.identity(),
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        random_seed: 0,
        stuck: true,
    };
    let mut attack = AttackInfo {
        weapon_damage_apply: true,
        ..Default::default()
    };
    attack.elemental_properties.insert(1);
    // 当前角色控制攻击，怪物由另一端控制。本端既不能写怪物生命，也不能在闪避或重放时触发。
    for (fresh, stuck, received, count) in [
        (true, true, true, 0),
        (true, false, true, 2),
        (false, false, false, 2),
    ] {
        if fresh {
            player.runtime.resources.install_attack(Some(&attack));
        }
        packet.stuck = stuck;
        let local = hit::LocalHit {
            score: &mut battle.score,
            equipment: &mut battle.equipment_hits,
            now: 0,
        };
        assert_eq!(
            target.receive_attack(
                &mut player,
                &packet,
                false,
                &battle.rules,
                &mut battle.effects,
                Some(local)
            )?,
            received
        );
        assert_eq!(battle.equipment_hits.len(), count);
        assert_eq!(target.hp, before);
    }
    assert_eq!(battle.equipment_hits[0].0.code(), 4);
    assert_eq!(battle.equipment_hits[1].0.code(), 0);
    let ctx = &battle.equipment_hits[1].1;
    assert_eq!(ctx.target, Some(target.identity()));
    assert_eq!(ctx.elements, [1]);
    let catalog = Catalog::load_runtime(&pvf)?;
    for (id, name, probability) in [(22131, "light", 3), (26183, "fire", 1)] {
        let item = dnf_protocol::player::EquippedItem {
            id,
            slot: catalog.get(id)?.slot,
            durability: 1,
            additional: 0,
            attribute: 0,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let sources = EffectSource::collect(&catalog, &[item], &[])?;
        let mut sender = EquipmentEffects::default();
        let mut receiver = EquipmentEffects::default();
        let seed = (0..10000)
            .find(|&s| probability_draw(s, 0) < probability * 100)
            .unwrap();
        sender.enter(seed, 0, &sources);
        receiver.enter(seed, 0, &sources);
        let mut trigger = |time| {
            sender.trigger(
                packet.attacker,
                EquipmentEvent::AttackSuccess,
                ctx,
                time,
                &mut Default::default(),
            )
        };
        let activated = trigger(0)?;
        assert_eq!(activated.len(), 1);
        assert!(trigger(1)?.is_empty());
        let messages = transfer(1, vec![activated[0].packet.message()?])?;
        assert_eq!(messages.len(), 1);
        let decoded = EquipmentEffectPacket::decode_body(&messages[0].body)?;
        assert_eq!(decoded, activated[0].packet);
        let remote = receiver.receive(decoded, 3)?.unwrap();
        for activation in [&activated[0], &remote] {
            assert!(activation.timed_effects().any(
                |(e, duration)| matches!(e, EquipmentEffect::ElementalWeapon(n) if n == name)
                    && duration == 30000
            ));
        }
    }
    Ok(())
}
