//! 诺伊佩拉的独立处理动作、跨对象反馈和资源闭包。
use super::*;
use crate::action::{Event, Program};
#[path = "noirpera/vapor_test.rs"]
mod vapor;
#[path = "noirpera/ghoul_goliath_test.rs"]
mod ghoul_goliath;
#[path = "noirpera/falling_stone_test.rs"]
mod falling_stone;
#[path = "noirpera/targeting_test.rs"]
mod targeting;
#[path = "noirpera/ador_test.rs"]
mod ador;
#[path = "noirpera/ador_decoy_test.rs"]
pub(super) mod ador_decoy;
#[path = "noirpera/resident_feedback_test.rs"]
mod resident_feedback;
#[path = "noirpera/event_monsters_test.rs"]
mod event_monsters;
#[path = "noirpera/naias_test.rs"]
mod naias;
#[path = "noirpera/generator_aura_test.rs"]
mod generator_aura;
#[path = "noirpera/fire_aura_test.rs"]
mod fire_aura;
#[path = "noirpera/fallen_guardian_test.rs"]
mod fallen_guardian;

/// 原隔离执行结果由 Python 重新生成核对，Rust 使用同一份固定版本记录。
fn native_evidence() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-native.json"))?)?)
}

/// 原 4DCC00/4E43F0 的 160 组场景逐项核对三维扇区、最近横距、同距顺序和角度增量。
#[test]
fn noirpera_original_aim() -> Result<()> {
    use crate::passive_object::{AimTarget,AimCone};
    let numbers=|row:&serde_json::Value|row.as_array().unwrap().iter().map(|v|v.as_i64().unwrap() as i32).collect::<Vec<_>>();
    for row in native_evidence()?["original_aim"].as_array().unwrap() {
        let cone=AimCone {origin:numbers(&row["origin"]).try_into().unwrap(),right:row["right"].as_bool().unwrap(),
            base:numbers(&row["base"]).try_into().unwrap(),limits:numbers(&row["limits"]).try_into().unwrap(),
            range:row["range"].as_i64().unwrap() as i32,size:numbers(&row["size"]).try_into().unwrap()};
        let mut selected=Vec::new();
        let mut indices=Vec::new();
        for (i,t) in row["targets"].as_array().unwrap().iter().enumerate() {
            let target=AimTarget::bounds(numbers(&t["position"]).try_into().unwrap(),numbers(&t["footprint"]).try_into().unwrap(),t["height"].as_i64().unwrap() as i32);
            assert_eq!(target.accepts(&cone),row["accepted"][i].as_bool().unwrap(),"{row}");
            if t["active"].as_bool().unwrap() && t["enemy"].as_bool().unwrap() && !t["dead"].as_bool().unwrap() {
                selected.push(target);indices.push(i);
            }
        }
        let (index,delta)=crate::passive_object::aim(&selected,&cone);
        assert_eq!(index.map(|i|indices[i]),row["selected"].as_u64().map(|i|i as usize),"{row}");
        assert_eq!(delta,numbers(&row["delta"]).as_slice(),"{row}");
    }
    Ok(())
}

/// 24 组原 CNAzuriness 输入逐项核对帧门、消耗标志、两端声音及静止创建的真实参数。
#[test]
fn noirpera_azuriness_original() -> Result<()> {
    let (pvf,room,mut battle,_) = placement_fixture(7106,0,58)?;
    let maps=MapCatalog::load(&pvf)?;
    let info=MapMonster {monster_index:1061,..battle.monsters[0].info.clone()};
    let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    let mut p=actor(&pvf,11,[500,300,0])?;
    for row in native_evidence()?["original_azuriness"].as_array().unwrap() {
        let mut m=Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?;
        m.native.sounds.clear();
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()),0)?;
        m.azuriness.armed=row["armed"].as_bool().unwrap();
        let f=row["frame"].as_i64().unwrap();
        m.animation.frame=(f>=0).then_some(f as usize);
        let mut party=PartyFrame {map_targets:&[],controller:row["controls"].as_bool().unwrap(),others:&[],before:&[],after:&[],seat:0,
            winds:&mut battle.winds,summons:&mut battle.summons,monster_hit:None,player_object_count:0,
            projectile_count:0,target_hit:&mut battle.target_hit,equipment_hits:&mut battle.equipment_hits,
            hits:&mut battle.hits,score:&mut battle.score};
        m.advance_azuriness(&mut p,&mut party,0)?;m.advance_azuriness(&mut p,&mut party,0)?;
        let expected=row["created"].as_array().unwrap();
        assert_eq!(m.objects.instances.len(),expected.len(),"{row}");
        assert_eq!(m.native.sounds, row["sounds"].as_array().unwrap().iter().map(|s|s.as_str().unwrap()).collect::<Vec<_>>());
        if let Some(raw)=expected.first() {
            let raw=raw.as_array().unwrap();let n=|i:usize|raw[i].as_i64().unwrap() as i32;
            let o=&m.objects.instances[0];
            assert_eq!((o.definition.index,o.level),(n(0) as u32,n(1)));
            assert_eq!(o.position(),[321+n(4),230+n(5),n(6)]);
            assert!(o.particle.is_none());
            assert!(o.attached.iter().any(|a|a.layer==10 && a.path.ends_with("trident_light.ani")));
        }
    }
    Ok(())
}

/// 静止 15 之后只发送一次 09，接收端严格核对全部运动字段，随后按原重力和落地回收。
#[test]
fn noirpera_trident_peer() -> Result<()> {
    use dnf_protocol::peer::{StationaryObjectPacket,SetParticlePacket,SET_PARTICLE};
    let (pvf,room,mut local,group)=placement_fixture(7106,0,58)?;
    let maps=MapCatalog::load(&pvf)?;
    let info=MapMonster {monster_index:1061,..local.monsters[0].info.clone()};
    let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    for right in [false,true] {
        let (_,_,mut peer,_)=placement_fixture(7106,0,58)?;
        local.monsters=vec![Monster::spawn(data.clone(),info.clone(),[500,300,0],true,0)?];
        peer.monsters=vec![Monster::spawn(data.clone(),info.clone(),[500,300,0],true,0)?];
        local.install_control(11,Some(group.clone()),0);peer.install_control(22,Some(group.clone()),0);
        local.monsters[0].set_master(Some(11),0);peer.monsters[0].set_master(Some(11),0);
        let mut p=actor(&pvf,11,[500+if right{80}else{-80},300,0])?;
        p.runtime.hit_enabled=false;
        let observer=actor(&pvf,22,[900,300,0])?;
        let m=&mut local.monsters[0];m.switch(State::Attack(m.data.attack_slot(0).unwrap()),0)?;m.right=right;
        m.animation.seek_to_frame(3,0)?;m.animation.advance(0)?;
        local.update(&mut p,&room.collision,0,&[&observer])?;
        let created=std::mem::take(&mut local.summons.created);
        assert_eq!(created.len(),1);
        let packet=StationaryObjectPacket::<0>::decode_body(&created[0].body)?;
        assert_eq!((packet.index,packet.parameter,packet.position),(30516,0,[500+if right{60}else{-60},300,50]));
        assert_eq!(peer.receive_azuriness(11,&packet,0)?,Some(true));
        let motion=local.monsters[0].objects.take_messages().into_iter().filter(|p|p.opcode==SET_PARTICLE).collect::<Vec<_>>();
        assert_eq!(motion.len(),1);
        let motion=SetParticlePacket::decode_body(&motion[0].body)?;
        let mut bad=motion.clone();bad.motion.as_mut().unwrap().0[80..84].copy_from_slice(&31_i32.to_le_bytes());
        assert!(!peer.monsters[0].objects.receive_monster_particle(&bad,&room.collision,0)?);
        assert!(peer.monsters[0].objects.receive_monster_particle(&motion,&room.collision,0)?);
        assert!(!peer.monsters[0].objects.receive_monster_particle(&motion,&room.collision,0)?);
        for now in (20..=3000).step_by(20) {
            let owner=local.monsters[0].position();let other=peer.monsters[0].position();
            local.monsters[0].objects.advance_on_map(now,owner,true,Some(&room.collision))?;
            peer.monsters[0].objects.advance_on_map(now,other,true,Some(&room.collision))?;
            // 61E060 的控制端销毁由 17 交付；观察者不会凭自己的碰撞时刻重新发布注销。
            for message in local.monsters[0].objects.take_messages() {
                if message.opcode==dnf_protocol::peer::DESTROY_OBJECT {
                    let id=dnf_protocol::peer::DestroyObjectPacket::decode_body(&message.body)?.0;
                    let event=dnf_protocol::peer::ObjectMessage::Destroy(id);
                    assert!(peer.receive_object(11,event,&room.collision)?);
                }
            }
            peer.monsters[0].objects.advance_on_map(now,other,true,Some(&room.collision))?;
            let a=local.monsters[0].objects.instances.first();let b=peer.monsters[0].objects.instances.first();
            assert_eq!(a.map(|o|o.position()),b.map(|o|o.position()),"{right} {now}");
            if a.is_none() {break}
        }
        assert!(local.monsters[0].objects.instances.is_empty());
        assert!(peer.monsters[0].objects.instances.is_empty());
    }
    Ok(())
}

/// 三叉戟的实际攻击框命中玩家，触发原 ATK 反馈；1000 贯穿力不会被 on attack 的销毁方式误当成无条件回收。
#[test]
fn noirpera_trident_contact() -> Result<()> {
    use crate::character::runtime_resources::ActionOutput;
    use dnf_protocol::peer::StationaryObjectPacket;
    for right in [false,true] {
        let (pvf,room,mut battle,_) = placement_fixture(7106,0,58)?;
        let maps=MapCatalog::load(&pvf)?;
        let info=MapMonster {monster_index:1061,..battle.monsters[0].info.clone()};
        let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
            &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
        battle.monsters=vec![Monster::spawn(data,info,[500,300,0],true,0)?];
        battle.install_control(11,None,0);
        let m=&mut battle.monsters[0];m.set_master(Some(11),0);
        m.switch(State::Attack(m.data.attack_slot(0).unwrap()),0)?;m.right=right;
        m.animation.seek_to_frame(3,0)?;m.animation.advance(0)?;
        let mut p=actor(&pvf,11,[500+if right {80}else{-80},300,0])?;
        p.update(0,&Default::default(),Some(&room.collision))?;
        p.runtime.resources.outputs.clear();
        let before=p.runtime.hp.value;
        let target=super::candidate_test::character(11,0,p.runtime.position());
        p.objects.install_scene([0x111,11],false,Arc::from([target]));
        let observer=actor(&pvf,22,[1000,300,0])?;
        battle.update(&mut p,&room.collision,0,&[&observer])?;
        let created=std::mem::take(&mut battle.summons.created);
        let packet=created.iter().find_map(|m|StationaryObjectPacket::<0>::decode_body(&m.body).ok().filter(|p|p.index==30516)).context("missing trident creation")?;
        let object=battle.monsters[0].objects.instances.iter().find(|o|o.peer_id==Some(packet.identity)).context("missing trident instance")?;
        assert!(object.history.objects.contains(&0x111));
        assert!(p.runtime.hp.value<before);
        assert!(p.runtime.resources.outputs.iter().any(|o|matches!(o,ActionOutput::SoundResource(s) if s=="AXE_DMG")));
        assert!(!battle.effects.is_empty());
        assert!(!object.dead);
    }
    Ok(())
}

/// 与 168 组原更新输入比较，气体和毒虫分别发出，空目标仍消费根刺标志。
#[test]
fn noirpera_monster_flower_original() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7106,0,58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index:905,..battle.monsters[0].info.clone()};
    let data = Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    let mut p = actor(&pvf,11,[425,275,0])?;
    let c = super::candidate_test::character(11,0,[425,275,0]);
    p.objects.install_scene([0x111,11],false,Arc::from([c]));
    let evidence = native_evidence()?;
    for row in evidence["original_monster_flower_frames"].as_array().unwrap() {
        let slot = row["attack"].as_u64().unwrap() as usize;
        let controls = row["controls"].as_bool().unwrap();
        let right = row["right"].as_bool().unwrap();
        let mut m = Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?;
        m.set_master(Some(if controls {11} else {22}),0);
        let i = m.data.attack_slot(slot).unwrap();
        m.switch(State::Attack(i),0)?;
        m.right = right;
        m.control.target = row["target"].as_bool().unwrap().then_some(c.key);
        // 隔离更新的输入含超过 ANI 的帧值；保留该输入以逐项核对原比较式。
        m.animation.frame = Some(row["frame"].as_u64().unwrap() as usize);
        let mut party = PartyFrame { map_targets:&[], controller:controls, others:&[],before:&[],after:&[],seat:0,
            winds:&mut battle.winds,summons:&mut battle.summons,monster_hit:None,player_object_count:0,
            projectile_count:0,target_hit:&mut battle.target_hit,equipment_hits:&mut battle.equipment_hits,
            hits:&mut battle.hits,score:&mut battle.score };
        m.advance_flower(&mut p,&mut party,0)?;
        m.advance_flower(&mut p,&mut party,0)?;
        assert_eq!(m.native.sounds.len(),row["sounds"].as_array().unwrap().len(),"{row}");
        let expected = row["created"].as_array().unwrap();
        assert_eq!(m.objects.instances.len()+m.native.lotus.len(),expected.len(),"{row}");
        let mut n = 0;
        for output in expected {
            let args = output["args"].as_array().unwrap();
            let int = |i:usize| args[i].as_i64().unwrap() as i32;
            if output["slot"] == "2D0" {
                let w = m.native.lotus[0];
                assert_eq!((w.index,w.level,w.position,w.direction,w.speed),
                    (int(5) as u16,int(6),[int(0) as i16,int(1) as i16,int(2) as i16],int(8) as u8,int(9) as i16));
            } else {
                let o = &m.objects.instances[n]; n += 1;
                assert_eq!((o.definition.index,o.level),(int(0) as u32,int(1)),"{row}");
                assert_eq!(o.position(),[321+if right {int(4)} else {-int(4)},230+int(5),int(6)]);
                assert_eq!(o.motion.right,right);
                assert_eq!(o.candidate().master,Some(crate::action::Key::Monster(m.identity())));
            }
        }
    }
    for index in [903,905,55025] {
        let mob = Doc::parse(&pvf.read(&format!("monster/{}",Doc::paths(&pvf)?[&index]))?)?;
        let params = monster_flower::Parameters::load(&pvf,index.try_into()?,&mob)?.unwrap();
        let thresholds = if index == 905 {vec![0,0,0]} else {vec![1,1,10]};
        for row in evidence["original_monster_flower_levels"].as_array().unwrap() {
            if row["thresholds"] != serde_json::json!(thresholds) { continue }
            let level = row["level"].as_i64().unwrap() as i32;
            for slot in 0..3 { assert_eq!(params.enabled(level,slot),row["enabled"][slot].as_bool().unwrap()); }
        }
    }
    Ok(())
}

/// 实际 Battle 更新产生 48012；两端通过同一预警链创建根刺，15 先于 05 也能回放。
#[test]
fn noirpera_monster_flower_peer() -> Result<()> {
    use dnf_protocol::peer::{StationaryObjectPacket,PassiveObjectPacket,ParticleMovement,WarningChild};
    let (pvf, room, mut local, group) = placement_fixture(7106,0,58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index:905,..local.monsters[0].info.clone()};
    let data = Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    let mut p = actor(&pvf,11,[425,275,0])?;
    let observer = actor(&pvf,22,[500,275,0])?;
    let c = super::candidate_test::character(11,0,p.runtime.position());
    for slot in [1,2] {
        let (_,_,mut peer,_) = placement_fixture(7106,0,58)?;
        local.monsters = vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
        peer.monsters = vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
        local.install_control(11,Some(group.clone()),0);
        peer.install_control(22,Some(group.clone()),0);
        local.monsters[0].set_master(Some(11),0);
        peer.monsters[0].set_master(Some(11),0);
        local.monsters[0].control.target = Some(c.key);
        let i = local.monsters[0].data.attack_slot(slot).unwrap();
        local.monsters[0].switch(State::Attack(i),0)?;
        local.monsters[0].animation.seek_to_frame(4,0)?;
        local.monsters[0].animation.advance(0)?;
        p.objects.install_scene([0x111,11],false,Arc::from([c]));
        local.update(&mut p,&room.collision,0,&[&observer])?;
        local.resolve_zealots(&pvf,&room.collision,&mut p,0)?;
        let created = std::mem::take(&mut local.summons.created);
        assert_eq!(created.len(),if slot==1 {1} else {2});
        for message in &created {
            if slot == 1 {
                let marker = StationaryObjectPacket::<24>::decode_body(&message.body)?;
                assert_eq!(marker.index,48012);
                assert!(peer.receive_monster_warning(&pvf,11,&marker,&room.collision,0)?);
                assert!(!peer.receive_monster_warning(&pvf,11,&marker,&room.collision,0)?);
            } else if let Ok(gas) = StationaryObjectPacket::<0>::decode_body(&message.body) {
                assert_eq!(gas.index,48021);
                assert_eq!(peer.receive_flower_gas(11,&gas,0)?,Some(true));
                assert_eq!(peer.receive_flower_gas(11,&gas,0)?,Some(false));
            } else {
                let bug = PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
                assert_eq!(bug.index,30349);
                assert_eq!(peer.receive_flower_bug(11,&bug,0)?,Some(true));
                assert_eq!(peer.receive_flower_bug(11,&bug,0)?,Some(false));
            }
        }
        if slot == 1 {
            for now in (20..=2000).step_by(20) {
                local.update(&mut p,&room.collision,now,&[&observer])?;
                let children = std::mem::take(&mut local.summons.created);
                for message in children {
                    if let Ok(child) = WarningChild::decode(&message.body) {
                        assert!(peer.receive_monster_warning_child(11,&child,now)?);
                        assert!(!peer.receive_monster_warning_child(11,&child,now)?);
                    }
                }
                if peer.monsters[0].objects.instances.iter().any(|o|o.definition.index==30351) {break}
            }
            assert!(peer.monsters[0].objects.instances.iter().any(|o|o.definition.index==30351));
        }
    }
    Ok(())
}

/// 4A8980 的外层已推进 ANI 才进入派生方法；长帧直接跨过门槛时不延后到下一帧。
#[test]
fn noirpera_native_update_order() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf,room,mut battle,_) = placement_fixture(7106,0,58)?;
    assert_eq!(native_evidence()?["original_object_update_order"],serde_json::json!([
        "522D60","AD8290",{"callback":"194","position":[425,275,0],"frame":4}]));
    let mut world = ObjectWorld::default();
    world.create_at_level(Arc::new(ObjectDefinition::load(&pvf,30351)?),[400.,250.,0.],true,0,0)?;
    let end = world.instances[0].animation.as_ref().unwrap().GetFrameStartTime(2);
    world.advance(0,[400,250,0],true)?;
    assert_eq!(world.instances.len(),1);
    world.advance(end,[400,250,0],true)?;
    assert!(world.instances.is_empty());
    assert!(world.take_messages().iter().all(|m|m.opcode!=dnf_protocol::peer::DESTROY_OBJECT));
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index:905,..battle.monsters[0].info.clone()};
    let data = Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    battle.monsters = vec![Monster::spawn(data,info,[321,230,0],true,0)?];
    battle.install_control(11,None,0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11),0);
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()),0)?;
    let end = m.animation.GetFrameStartTime(4)+1;
    let mut p = actor(&pvf,11,[500,300,0])?;
    p.runtime.hit_enabled = false;
    battle.update(&mut p,&room.collision,0,&[])?;
    assert!(battle.monsters[0].objects.instances.is_empty());
    battle.update(&mut p,&room.collision,end,&[])?;
    assert!(battle.monsters[0].objects.instances.iter().any(|o|o.definition.index==48021));
    assert!(battle.monsters[0].objects.instances.iter().any(|o|o.definition.index==30349));
    Ok(())
}

/// CNSunkenRock 的三份登记对照原 144 组更新，保留普通僵尸来源的默认 ATK 和控制端回收。
#[test]
fn noirpera_sunken_rock_original() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf,_,battle,_) = placement_fixture(7106,0,58)?;
    let evidence = native_evidence()?;
    for index in [30068,30069,48009] {
        let def = Arc::new(ObjectDefinition::load(&pvf,index)?);
        for row in evidence["original_sunken_rock"]["frames"].as_array().unwrap() {
            let parent = match row["parent"].as_str() {Some("CNSteelMaster")=>38,Some("CNClayMaster")=>39,Some("CNMasterDogri")=>40,_=>56409};
            let controls = row["controls"].as_bool().unwrap();
            let mut world = ObjectWorld::default();
            let mut source = battle.monsters[0].instance_candidate();
            source.kind = crate::action::Kind::Monster(parent);
            let owner = source.network.unwrap();
            world.install_native_monster(owner,parent,row["role"].as_u64().unwrap() as u8,true);
            world.install_scene(owner,!controls,Arc::from([source]));
            world.create_stationary(def.clone(),[321,230,0],true,58,0,(0xFFFE,Some(5)))?;
            let o = &mut world.instances[0];
            o.set_monster_creator(owner);
            assert!(o.attached.iter().any(|a|a.layer == -101));
            world.collect_outputs();
            assert!(world.outputs.iter().any(|(_,_,_,c)|matches!(c,crate::action::Command::Sound(s) if s=="DOLL_STONE_READY")));
            world.outputs.clear();
            let a = world.instances[0].animation.as_mut().unwrap();
            a.frame = Some(row["frame"].as_u64().unwrap() as usize);
            a.finished = row["finished"].as_bool().unwrap();
            for phase in ["first","second"] {
                world.advance(0,[321,230,0],true)?;
                world.collect_outputs();
                let events = row[phase].as_array().unwrap();
                let sounds:Vec<_> = events.iter().filter_map(|e|e["sound"].as_str()).collect();
                let actual:Vec<_> = world.outputs.iter().filter_map(|(_,_,_,c)|if let crate::action::Command::Sound(s)=c {Some(s.as_str())}else{None}).collect();
                assert_eq!(actual,sounds,"{index} {phase} {row}");
                world.outputs.clear();
                let children:Vec<_> = std::mem::take(&mut world.native_children);
                let expected:Vec<_> = events.iter().filter_map(|e|e["creation"].as_array()).collect();
                assert_eq!(children.len(),expected.len(),"{index} {row}");
                for (child,raw) in children.iter().zip(expected) {
                    assert_eq!(child.source,owner);
                    assert_eq!(child.definition.index,raw[1].as_u64().unwrap() as u32);
                    assert_eq!(child.position,[3,4,5].map(|i|raw[i].as_i64().unwrap() as i32));
                }
                if phase == "first" {
                    assert_eq!(world.instances.is_empty(),row["dead"].as_bool().unwrap(),"{index} {row}");
                    if let Some(o) = world.instances.first() {
                        let chosen = row["first"].as_array().unwrap().iter().find_map(|e|e["attack"].as_u64());
                        let mut expected = if let Some(slot) = chosen {
                            def.document.attacks.get(slot as usize).map(|p| {
                                let p = dnf_pvf::passive_object::relative(&def.owner,p)?;
                                AttackInfo::from_script(&pvf.read(&p)?)
                            }).transpose()?
                        } else {def.attack.clone()};
                        if let Some(a) = &mut expected {a.damage=0.;}
                        assert_eq!(serde_json::to_value(&o.attack)?,serde_json::to_value(expected)?);
                    }
                }
            }
        }
    }
    for row in evidence["original_sunken_rock"]["initialization"].as_array().unwrap() {
        let mut def = ObjectDefinition::load(&pvf,30069)?;
        def.document.int_data = row["data"].as_array().unwrap().iter().map(|n|n.as_i64().unwrap() as i32).collect();
        let mut world = ObjectWorld::default();
        world.create_at_level(Arc::new(def),[321.,230.,0.],true,0,row["level"].as_i64().unwrap() as i32)?;
        assert_eq!(world.instances[0].attack.as_ref().unwrap().damage,row["damage"].as_f64().unwrap() as f32);
    }
    for row in evidence["original_sunken_rock"]["overlays"].as_array().unwrap() {
        let mut world = ObjectWorld::default();
        world.install_native_monster([0x211,10000],if row["dogri"].as_bool().unwrap(){40}else{56409},0,true);
        world.create_at_level(Arc::new(ObjectDefinition::load(&pvf,30069)?),[321.,230.,0.],!row["mirror"].as_bool().unwrap(),0,58)?;
        let o = &mut world.instances[0];o.set_monster_creator([0x211,10000]);
        let actual = if row["front"].as_bool().unwrap(){o.native_overlay()}else{None};
        let draw = row["rendered"].as_array().unwrap();
        assert_eq!(actual.is_some(),!draw.is_empty());
        if let Some(color) = actual {assert_eq!(color,[255,255,255,80]);assert_eq!(draw[0][7],0x50FFFFFFu32);assert_eq!(draw[0][4],2);}
    }
    Ok(())
}

/// 爆炸沿原怪物归属发出；15 先于结束帧或晚于 17 均共用保留的单次后继验收。
#[test]
fn noirpera_sunken_rock_peer() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::{StationaryObjectPacket,passive_network};
    let (pvf,room,mut local,group) = placement_fixture(7106,0,58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index:40,monster_type:3,..local.monsters[0].info.clone()};
    let data = Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    let def = Arc::new(ObjectDefinition::load(&pvf,30069)?);
    let mut p = actor(&pvf,11,[500,300,0])?;
    let observer = actor(&pvf,22,[550,300,0])?;
    for remove_first in [false,true] {
        let (_,_,mut peer,_) = placement_fixture(7106,0,58)?;
        local.monsters = vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
        peer.monsters = vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
        local.install_control(11,Some(group.clone()),0);peer.install_control(22,Some(group.clone()),0);
        for (b,remote) in [(&mut local,false),(&mut peer,true)] {
            let m = &mut b.monsters[0];m.set_master(Some(11),0);
            let source=m.instance_candidate();
            m.objects.install_scene(m.identity(),remote,Arc::from([source]));
            m.objects.create_stationary(def.clone(),[321,230,0],true,58,0,(passive_network(0),Some(5)))?;
            let owner=m.identity();m.objects.instances[0].set_monster_creator(owner);
        }
        p.objects.summon_ids.insert(5);
        let m = &mut local.monsters[0];m.objects.instances[0].animation.as_mut().unwrap().finished=true;
        let mut party=PartyFrame {map_targets:&[],controller:true,others:&[&observer],before:&[],after:&[],seat:0,
            winds:&mut local.winds,summons:&mut local.summons,monster_hit:None,player_object_count:0,
            projectile_count:0,target_hit:&mut local.target_hit,equipment_hits:&mut local.equipment_hits,
            hits:&mut local.hits,score:&mut local.score};
        m.advance_projectiles(&mut p,&mut party,&room.collision,0)?;
        let messages=std::mem::take(&mut local.summons.created);
        assert_eq!(messages.len(),4);
        if remove_first {peer.monsters[0].objects.receive_destroy([passive_network(0),5])?;peer.monsters[0].objects.advance(0,[321,230,0],true)?;}
        for message in messages {
            let packet=StationaryObjectPacket::<0>::decode_body(&message.body)?;
            assert_eq!((packet.owner,packet.index,packet.parameter),(Some(local.monsters[0].identity()),30056,0));
            let mut bad=packet.clone();bad.position[2]+=1;
            assert!(!peer.receive_native_child(&pvf,11,&bad,0)?);
            assert!(peer.receive_native_child(&pvf,11,&packet,0)?);
            assert!(!peer.receive_native_child(&pvf,11,&packet,0)?);
            let o=peer.monsters[0].objects.instances.last().unwrap();
            assert!(o.inherited_attack.is_some());
            assert_eq!(o.candidate().master,Some(crate::action::Key::Monster(local.monsters[0].identity())));
        }
    }
    Ok(())
}

/// 与原 +5F4 的 112 组输入逐项比较；实际状态切换、公共随机和对象构造均参与回放。
#[test]
fn noirpera_get_up_original() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monster-get-up.json"))?)?;
    let mut templates = BTreeMap::new();
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    p.runtime.damage.clock = || 0;
    for row in evidence["original"].as_array().unwrap() {
        let index = if row["entry"] == "86EAB0" { 1050 } else { 61001 };
        let role = row["role"].as_u64().unwrap() as u8;
        let controls = row["controls"].as_bool().unwrap();
        let random = row["random"].as_u64().unwrap() as u32;
        let expected = !row["created"].as_array().unwrap().is_empty();
        let info = MapMonster { monster_index: index, monster_type: role, ..battle.monsters[0].info.clone() };
        if !templates.contains_key(&(index, role)) {
            // 原回调还接受内部角色 8；通知 29 的地图类型只允许 0…3，不把 8 填进地图 HP 计算。
            let map_info = MapMonster {monster_type:if role == 8 {3} else {role}, ..info.clone()};
            let mut data = Template::load(&pvf, &paths, &map_info,
                &maps.monster_tables, &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?;
            data.get_up = get_up::definition(&pvf, index, role)?;
            templates.insert((index, role), Arc::new(data));
        }
        let mut m = Monster::spawn(templates[&(index, role)].clone(), info, [321, 230, 0], true, 0)?;
        m.set_master(Some(if controls {11} else {22}), 0);
        m.right = true;
        m.switch(State::Damage, 0)?;
        m.switch(State::Sitting, 1)?;
        assert!(m.pending_get_up.is_some());
        let seed = (0..10000).find(|seed| crate::random::SeededRandom {seed:*seed}.next_value() % 100 == random % 100).unwrap();
        p.runtime.damage.random.borrow_mut().seed = seed;
        let mut party = PartyFrame {
            map_targets: &[], controller: controls, others: &[], before: &[], after: &[], seat: 0,
            winds: &mut battle.winds, summons: &mut battle.summons, monster_hit: None,
            player_object_count: 0, projectile_count: 0, target_hit: &mut battle.target_hit,
            equipment_hits: &mut battle.equipment_hits, hits: &mut battle.hits, score: &mut battle.score,
        };
        m.flush_get_up(&mut p, &mut party, 1)?;
        m.flush_get_up(&mut p, &mut party, 1)?;
        assert_eq!(m.objects.instances.len(), usize::from(expected), "{row}");
        let consumed = controls && m.data.get_up.is_some();
        assert_eq!(p.runtime.damage.random.borrow().seed != seed, consumed, "{row}");
        if expected {
            let o = &m.objects.instances[0];
            assert_eq!((o.definition.index, o.attack.as_ref().unwrap().damage), (30022, 0.));
            assert_eq!(o.position(), [321, 230, 0]);
            assert_eq!(o.candidate().master, Some(crate::action::Key::Monster(m.identity())));
        }
        m.switch(State::Waiting, 2)?;
        m.switch(State::Sitting, 3)?;
        assert!(m.pending_get_up.is_none());
    }
    Ok(())
}

/// 倒地、落地恢复帧及坐起走完整 Battle 更新，起身回调由状态恢复自然触发，不直接指定 Sitting。
#[test]
fn noirpera_get_up_recovery() -> Result<()> {
    let (pvf,room,mut battle,_) = placement_fixture(7106,0,58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index:1050,..battle.monsters[0].info.clone()};
    let data = Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    assert!(data.sitting.is_some() && data.get_up.is_some());
    battle.monsters = vec![Monster::spawn(data,info,[400,250,0],true,0)?];
    battle.install_control(11,None,0);
    battle.monsters[0].set_master(Some(11),0);
    battle.monsters[0].enter_reaction(State::Damage,vec![4,0,0,0,100],0)?;
    let mut p = actor(&pvf,11,[550,300,0])?;
    p.runtime.hit_enabled=false;
    p.runtime.damage.clock=||0;
    let seed=(0..10000).find(|seed|crate::random::SeededRandom {seed:*seed}.next_value()%100<30).unwrap();
    let mut recovered=false;
    for now in (20..=6000).step_by(20) {
        p.runtime.damage.random.borrow_mut().seed=seed;
        battle.update(&mut p,&room.collision,now,&[])?;
        let m=&battle.monsters[0];
        if m.state==State::Sitting {
            assert_eq!(m.objects.instances.iter().filter(|o|o.definition.index==30022).count(),1);
            assert!(m.pending_get_up.is_none());
            recovered=true;
            break;
        }
    }
    assert!(recovered,"倒地恢复未进入原坐起动作");
    Ok(())
}

/// 新控制者的创建包不撤销旧席位已发射物件的控制权；旧物件仍独立报告自己的 17。
#[test]
fn noirpera_native_control_handoff() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::{StationaryObjectPacket,ObjectDirection,DestroyObjectPacket,passive_network};
    let (pvf,room,battle,group)=placement_fixture(7106,0,58)?;
    let maps=MapCatalog::load(&pvf)?;
    for index in [1050,905] {
        let (_,_,mut peer,_)=placement_fixture(7106,0,58)?;
        let info=MapMonster {monster_index:index,..battle.monsters[0].info.clone()};
        let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
            &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
        peer.monsters=vec![Monster::spawn(data,info,[400,250,0],true,0)?];
        peer.install_control(22,Some(group.clone()),0);
        let m=&mut peer.monsters[0];m.set_master(Some(11),0);
        let source=m.identity();
        m.objects.install_scene(source,false,Arc::from([]));
        let old=[passive_network(1),15];
        m.objects.create_stationary(Arc::new(ObjectDefinition::load(&pvf,30022)?),[400,250,0],true,0,0,(old[0],Some(old[1])))?;
        let p=StationaryObjectPacket {owner:Some(source),identity:[passive_network(0),23],index:if index==1050 {30022}else{48021},
            parameter:if index==1050 {0}else{10},position:[400,250,0],direction:ObjectDirection::Right,data:[]};
        let accepted=if index==1050 {peer.receive_get_up(11,&p,0)?}else{peer.receive_flower_gas(11,&p,0)?};
        assert_eq!(accepted,Some(true));
        for o in &mut peer.monsters[0].objects.instances {o.destroy()?;}
        let messages=peer.monsters[0].objects.take_messages();
        let removed:Vec<_>=messages.iter().filter(|m|m.opcode==dnf_protocol::peer::DESTROY_OBJECT).collect();
        assert_eq!(removed.len(),1);
        assert_eq!(removed[0].body,DestroyObjectPacket(old).message().body);
    }
    Ok(())
}

/// 15 在起身 05 前后均可交付；只有原工厂资格与控制席位匹配时接收，重复 UID 不再创建。
#[test]
fn noirpera_get_up_peer() -> Result<()> {
    use dnf_protocol::peer::{StationaryObjectPacket, ObjectDirection, passive_network};
    let (pvf, room, battle, group) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {monster_index:1050, ..battle.monsters[0].info.clone()};
    let data = Arc::new(Template::load(&pvf, &Doc::paths(&pvf)?, &info,
        &maps.monster_tables, &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?);
    for before_state in [true, false] {
        let (_, _, mut peer, _) = placement_fixture(7106, 0, 58)?;
        peer.monsters[0] = Monster::spawn(data.clone(), info.clone(), [321, 230, 0], true, 0)?;
        peer.install_control(22, Some(group), 0);
        let m = &mut peer.monsters[0];
        m.set_master(Some(11), 0);
        m.switch(State::Damage, 0)?;
        if !before_state { m.switch(State::Sitting, 1)?; }
        let p = StationaryObjectPacket {owner:Some(m.identity()), identity:[passive_network(0), 23],
            index:30022, parameter:0, position:[321,230,0], direction:ObjectDirection::Right, data:[]};
        assert_eq!(peer.receive_get_up(22, &p, 1)?, Some(false));
        assert_eq!(peer.receive_get_up(11, &StationaryObjectPacket {parameter:1, ..p.clone()}, 1)?, Some(false));
        assert_eq!(peer.receive_get_up(11, &StationaryObjectPacket {position:[321,230,1], ..p.clone()}, 1)?, Some(false));
        assert_eq!(peer.receive_get_up(11, &p, 1)?, Some(true));
        if before_state { peer.monsters[0].switch(State::Sitting, 1)?; }
        assert_eq!(peer.receive_get_up(11, &p, 1)?, Some(false));
        let o = &peer.monsters[0].objects.instances[0];
        assert_eq!(o.local_identity(), p.identity);
        assert_eq!(o.attack.as_ref().unwrap().damage, 0.);
    }
    Ok(())
}

/// 原生受伤、死亡和出生反馈与主体状态共用；维波攻击霸体在受击和描边中读取同一个值。
#[test]
fn noirpera_cosmofiend_feedback() -> Result<()> {
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    let evidence = native_evidence()?;
    for index in [1050, 1051, 1052, 1053, 61425, 61426, 61427, 61428] {
        let info = MapMonster {monster_index:index, ..battle.monsters[0].info.clone()};
        let data = Arc::new(Template::load(&pvf, &paths, &info, &maps.monster_tables,
            &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?);
        let mut m = Monster::spawn(data, info, [400,250,0], true, 0)?;
        assert_eq!(m.native.sounds, ["HM_LAUGH"]);
        m.native.sounds.clear();
        let slot = m.data.attack_slot(0).context("missing native attack")?;
        m.switch(State::Attack(slot), 1)?;
        // 8710E0 在状态分支之前恢复钢管恶魔的全状态霸体。
        assert_eq!(m.super_armor(), matches!(index,1051|61426|1053|61428),"{index}");
        m.native.sounds.clear();
        m.switch(State::Damage, 2)?;
        assert_eq!(m.native.sounds, ["HM_ATK"]);
        assert!(!m.cosmofiend_armor());
        m.switch(State::Damage, 3)?;
        assert_eq!(m.native.sounds.len(), 1);
        m.switch(State::Waiting, 4)?;
        m.switch(State::Damage, 5)?;
        assert_eq!(m.native.sounds.len(), 2);
        m.die()?;
        assert_eq!(m.native.sounds.last(), Some(&"HM_DIE"));
        for row in evidence["original_cosmofiend_feedback"].as_array().unwrap() {
            let state = |n: u64| match n {4=>State::Damage,5=>State::Down,8=>State::Attack(slot),_=>State::Waiting};
            let old = state(row["old"].as_u64().unwrap());
            m.state = state(row["new"].as_u64().unwrap());
            m.native.sounds.clear();
            m.enter_cosmofiend_feedback(old);
            let expected:Vec<_> = row["sounds"].as_array().unwrap().iter().map(|v|v.as_str().unwrap()).collect();
            assert_eq!(m.native.sounds, expected, "{index} {row}");
        }
        if matches!(index,1051|61426) {
            for row in evidence["original_vapor_armor"].as_array().unwrap() {
                m.state = if row[0] == 8 {State::Attack(slot)} else {State::Waiting};
                assert_eq!(m.cosmofiend_armor(), row[2].as_bool().unwrap(), "{row}");
            }
        }
    }
    Ok(())
}

/// Rust 路径正规化与原 B33BB0 隔离执行一致，不把开头斜杠误判为操作系统绝对路径。
#[test]
fn noirpera_native_resource_paths() -> Result<()> {
    for row in native_evidence()?["original_resource_paths"].as_array().unwrap() {
        assert_eq!(dnf_pvf::passive_object::relative(row[0].as_str().unwrap(), row[1].as_str().unwrap())?,
            row[2].as_str().unwrap());
    }
    Ok(())
}

/// 原销毁门在基类推进前读帧；控制端回收冲击波，闪电的两端都回收自己的附层。
#[test]
fn noirpera_native_passive_frames() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let (pvf, _, _, _) = placement_fixture(7106, 0, 58)?;
    let evidence = native_evidence()?;
    let mut count = 0;
    for row in evidence["original_darksteel_frames"].as_array().unwrap() {
        let index = row[0].as_u64().unwrap() as u32;
        let controls = row[1].as_bool().unwrap();
        let frame = row[2].as_u64().unwrap() as i32;
        let expected = row[3].as_bool().unwrap();
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        let mut world = ObjectWorld::default();
        world.install_scene([0x111, 11], !controls, Arc::from([]));
        world.create_stationary(def, [400, 250, 0], true, 0, 0, (0xFFFE, Some(1)))?;
        let o = &mut world.instances[0];
        let a = o.animation.as_mut().unwrap();
        if frame as usize >= a.clip.frames.len() { continue; }
        a.seek_to_frame(frame, 0)?;
        a.advance(0)?;
        world.advance(0, [400, 250, 0], true)?;
        assert_eq!(world.instances.first().is_none_or(|o| o.dead), expected, "{index} control={controls} frame={frame}");
        count += 1;
    }
    assert!(count >= 24);
    for index in [30495, 30506] {
        let mut world = ObjectWorld::default();
        world.create_stationary(ObjectDefinition::load(&pvf, index)?.into(), [400, 250, 0], true, 0, 0, (0xFFFE, Some(2)))?;
        world.collect_outputs();
        let groups: Vec<_> = std::mem::take(&mut world.outputs).into_iter().filter_map(|(_, _, _, c)| {
            if let crate::action::Command::AttachedParticle(path) = c { Some(path) } else { None }
        }).collect();
        assert_eq!(groups.len(), 3);
        let duration = world.instances[0].animation.as_ref().unwrap().clip.duration_ms();
        world.advance(duration - 1, [400, 250, 0], true)?;
        assert!(world.instances.first().is_some_and(|o| !o.dead));
        world.advance(duration, [400, 250, 0], true)?;
        assert!(world.instances.first().is_none_or(|o| o.dead));
    }
    for index in [30022, 50590] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        let mut world = ObjectWorld::default();
        for parameter in [0, 327] {
            world.create_stationary(def.clone(), [400, 250, 0], true, parameter, 0, (0xFFFE, Some(parameter as u16 + 1)))?;
            let o = world.instances.last().unwrap();
            assert_eq!(o.attack.as_ref().unwrap().damage, parameter as f32);
            assert_eq!(o.attached.iter().filter(|a| a.ground).count(), 2);
        }
        world.collect_outputs();
        assert_eq!(world.outputs.iter().filter(|(_, _, _, c)| matches!(c,
            crate::action::Command::Sound(tag) if tag == "SAJAHU_SPREAD")).count(), 2);
        let duration = world.instances[0].animation.as_ref().unwrap().clip.duration_ms();
        world.advance(duration, [400, 250, 0], true)?;
        assert!(world.instances.iter().all(|o| o.dead));
    }
    Ok(())
}

/// CNAuxoRoot 的原 +64 停用不同于 +170 销毁，两个席位均按帧撤下，且不多发 17 或重复声音。
#[test]
fn noirpera_auxo_root() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use dnf_protocol::peer::DESTROY_OBJECT;
    let (pvf, _, _, _) = placement_fixture(7106, 0, 58)?;
    let def = Arc::new(ObjectDefinition::load(&pvf, 30351)?);
    let evidence = native_evidence()?;
    for remote in [false, true] {
        let mut tested = 0;
        for row in evidence["original_auxo_root"].as_array().unwrap() {
            let frame = row[0].as_u64().unwrap() as i32;
            let mut world = ObjectWorld::default();
            world.install_scene([0x211,10000], remote, Arc::from([]));
            world.create_stationary(def.clone(), [400,250,0], true, 0, 0, (0xFFFE,Some(42)))?;
            let clock = world.instances[0].animation.as_mut().unwrap();
            if frame as usize >= clock.clip.frames.len() {continue;}
            clock.seek_to_frame(frame, 0)?;
            clock.advance(0)?;
            world.advance(0, [400,250,0], true)?;
            world.advance(0, [400,250,0], true)?;
            world.collect_outputs();
            assert_eq!(world.instances.iter().any(|o|!o.dead), row[1].as_bool().unwrap(), "{row}");
            assert_eq!(world.outputs.iter().filter(|(_,_,_,c)| matches!(c,
                crate::action::Command::Sound(tag) if tag=="AUXO_ROOT_ATK")).count(), row[2].as_u64().unwrap() as usize);
            assert!(world.take_messages().iter().all(|p|p.opcode!=DESTROY_OBJECT));
            tested += 1;
        }
        assert!(tested >= 3);
    }
    let mut world = ObjectWorld::default();
    world.create_stationary(def, [400,250,0], true, 0, 0, (0xFFFE,Some(42)))?;
    world.instances[0].complete_hit(true, false)?;
    world.collect_outputs();
    assert!(!world.outputs.iter().any(|(_,_,_,c)| matches!(c,
        crate::action::Command::Sound(tag) if tag=="TRAP_GRASS_HIT")));
    world.instances[0].complete_hit(false, false)?;
    world.collect_outputs();
    assert_eq!(world.outputs.iter().filter(|(_,_,_,c)| matches!(c,
        crate::action::Command::Sound(tag) if tag=="TRAP_GRASS_HIT")).count(), 1);
    Ok(())
}

/// PoisonBug 的两份 OBJ 共用间隔和 PTL；重置同一个发射器，已发出的五百毫秒粒子独立保留。
#[test]
fn noirpera_poison_bug_particles() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    use crate::particle_scene::ParticleScene;
    let (pvf, _, _, _) = placement_fixture(7106, 0, 58)?;
    let evidence = native_evidence()?;
    for index in [30349,30350] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        for direction in [0,1] {
            let mut world = ObjectWorld::default();
            world.create_at_level(def.clone(), [400.,250.,50.], true, 0, direction)?;
            let mut scene = ParticleScene::default();
            let mut count = 0;
            for row in evidence["original_poison_bug_ticks"].as_array().unwrap() {
                let now = row[0].as_i64().unwrap() as i32;
                count += row[1].as_u64().unwrap() as usize;
                world.instances[0].native_particles(&mut scene, now)?;
                assert_eq!(scene.particles.len(),count,"{index} {direction} {now}");
                assert!(scene.particles.iter().all(|p|p.motion.right==(direction==1)));
                assert!(scene.particles.iter().all(|p|p.document.life==Some(500)));
            }
            world.instances[0].deactivate();
            world.instances[0].native_particles(&mut scene, 1000)?;
            assert_eq!(scene.particles.len(),count);
            scene.advance_instances(&mut world, 1000)?;
            assert!(scene.particles.is_empty());
        }
    }
    Ok(())
}

/// 原生范围附加在双方各自投影，五百毫秒扫描与独立附层不随换招重启。
#[test]
fn noirpera_native_change_status_aura() -> Result<()> {
    use crate::character::equipment_effects::AuraActor;
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    for (index, radius, kind, percent, value) in [
        (1051, 300, 10, true, -10.),
        (61426, 300, 10, true, -10.),
        (1052, 700, 29, false, -100.),
        (61427, 700, 29, false, -100.),
    ] {
        let info = MapMonster { monster_index: index, ..battle.monsters[0].info.clone() };
        let data = Arc::new(Template::load(&pvf, &Doc::paths(&pvf)?, &info,
            &maps.monster_tables, &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?);
        let mut reference = None;
        for master in [11, 22] {
            let mut m = Monster::spawn(data.clone(), info.clone(), [400, 250, 0], true, 0)?;
            m.set_master(Some(master), 0);
            let target = AuraActor { identity: [0x111, 11], team: 0,
                position: [400 + radius, 250, 0], excluded: false };
            let ally = AuraActor { identity: [0x111, 22], team: 100, ..target };
            let mut out = vec![];
            m.advance_native_appendages(0, &[target, ally], &mut out);
            assert_eq!(out.len(), 1, "{index}");
            let row = &out[0].1;
            assert_eq!((out[0].0, row.kind, row.percent, row.value), (target.identity, kind, percent, value));
            if let Some(old) = &reference { assert_eq!(&out, old); } else { reference = Some(out.clone()); }
            let outside = AuraActor { position: [target.position[0] + 1, 250, 0], ..target };
            out.clear();
            m.advance_native_appendages(499, &[outside, ally], &mut out);
            assert_eq!(out.len(), 1);
            out.clear();
            m.advance_native_appendages(500, &[outside, ally], &mut out);
            assert!(out.is_empty());
            m.advance_native_appendage_layers(637)?;
            let clock = m.native_appendage_layers().next().context("missing aura layer")?.0.clock.frame_start_ms;
            m.switch(State::Moving, 637)?;
            assert_eq!(m.native_appendage_layers().next().unwrap().0.clock.frame_start_ms, clock);
            m.advance_native_appendages(1000, &[target, ally], &mut out);
            assert_eq!(out.len(), 1);
            out.clear();
            m.acknowledged = true;
            m.advance_native_appendages(1001, &[target, ally], &mut out);
            assert!(out.is_empty());
        }
    }
    Ok(())
}

/// 同一份原普通 ACT 只在来源持有处理动作时执行 DO PROC，行为表仍属于普通 ACT。
#[test]
fn noirpera_proc_gate_in_current_action() -> Result<()> {
    let (pvf, _, battle, _) = placement_fixture(7106, 1, 58)?;
    let doc = crate::action::playback_document(
        &pvf.read("monster/newmonsters/screamingcave/bloodystormhardy/action/move.act")?,
    )?;
    let me = battle.monsters[0].instance_candidate();
    let subject = crate::action::Subject {
        me,
        objects: &[],
        master: me.master,
        frame: -1,
        hit: None,
        attacker: None,
        removed: None,
    };
    for available in [false, true] {
        let program = act::movement(&doc, available)?.unwrap();
        let mut state = crate::action::State::new(&program, 0);
        let mut vars = BTreeMap::new();
        let mut random = crate::random::SeededRandom { seed: 0 };
        let first = state.dispatch(&program, Event::Enter, 0, &mut vars, &mut random, &subject);
        assert_eq!(
            first
                .iter()
                .filter(|c| matches!(c, crate::action::Command::Summon(_)))
                .count(),
            9
        );
        state.dispatch(
            &program,
            Event::Tick,
            13000,
            &mut vars,
            &mut random,
            &subject,
        );
        let next = state.dispatch(
            &program,
            Event::Enter,
            13001,
            &mut vars,
            &mut random,
            &subject,
        );
        assert_eq!(
            next.iter()
                .filter(|c| matches!(c, crate::action::Command::Summon(_)))
                .count(),
            if available { 9 } else { 0 }
        );
    }
    Ok(())
}

/// 空主体处理动作不随普通动作制造帧事件，换动作也不撤销独立处理实例。
#[test]
fn noirpera_proc_lifecycle() -> Result<()> {
    for (map, row, id) in [
        (7103, 0, 61420),
        (7103, 1, 61419),
        (7105, 1, 56802),
        (7106, 0, 56408),
        (7106, 1, 61004),
    ] {
        let (_, _, mut battle, _) = placement_fixture(map, row, 58)?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let exec = m.proc_action.as_deref().context("未装载独立处理动作")? as *const _;
        m.switch(State::Moving, 100)?;
        m.switch(State::Waiting, 200)?;
        assert_eq!(m.proc_action.as_deref().unwrap() as *const _, exec);
        m.set_master(Some(11), 200);
        let mut p = actor(
            &crate::test_archive()?,
            11,
            [400, 250, 0],
        )?;
        for now in [200, 400, 8000] {
            battle.advance_proc_actions(&mut p, &[], now)?;
        }
        let m = &battle.monsters[0];
        assert!(m.act_summons.is_empty() && m.objects.directed.is_empty());
        assert_eq!(m.state, State::Waiting);
    }
    Ok(())
}

/// 裂缝只在受击事件、少于二十五只时按原五项权重选择召唤，普通 Tick 不触发。
#[test]
fn noirpera_proc_rift() -> Result<()> {
    let (pvf, _, mut battle, _) = placement_fixture(7106, 1, 58)?;
    let source = battle.monsters[0].identity();
    battle.install_control(11, None, 0);
    battle.monsters[0].set_master(Some(11), 0);
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    let mut spawned = 0;
    for now in 0..100 {
        battle.monsters[0].action_trigger(Event::Damage, now);
        battle.advance_proc_actions(&mut p, &[], now)?;
        for s in battle.monsters[0].act_summons.drain(..) {
            assert_eq!((s.index, s.level, s.team), (61422, 58, 100));
            assert!([300, 500, 700, 900].contains(&s.position[0]));
            assert!((200..=240).contains(&s.position[1]));
            assert_eq!((s.position[2], s.circle), (0, false));
            spawned += 1;
        }
    }
    assert!(spawned > 0 && spawned < 100);
    let path = "monster/newmonsters/ancient/noir_dimension_gate/action/proc.act";
    let doc = crate::action::playback_document(&pvf.read(path)?)?;
    let normal = Program::compile_for_playback(&doc)?;
    let mut state = crate::action::State::new(&normal, 0);
    let me = battle.monsters[0].object_candidate().unwrap();
    let subject = crate::action::Subject {
        me,
        objects: &[],
        frame: -1,
        master: None,
        hit: None,
        attacker: None,
        removed: None,
    };
    assert!(
        state
            .dispatch(
                &normal,
                Event::Damage,
                0,
                &mut BTreeMap::new(),
                &mut crate::random::SeededRandom { seed: 0 },
                &subject
            )
            .is_empty()
    );
    assert_eq!(battle.monsters[0].identity(), source);
    Ok(())
}

/// 二十五只狄瑞吉的邪念已在场时，实际受击也不能再放行召唤。
#[test]
fn noirpera_proc_rift_limit() -> Result<()> {
    let (pvf, _, mut battle, _) = placement_fixture(7106, 1, 58)?;
    let (_, _, mut spirits, _) = placement_fixture(60036, 0, 58)?;
    let base = spirits.monsters.remove(0);
    for i in 0..25 {
        let mut info = base.info.clone();
        info.monster_unique_id = 10100 + i;
        battle.monsters.push(Monster::spawn(
            base.data.clone(),
            info,
            [400, 220, 0],
            true,
            0,
        )?);
    }
    battle.install_control(11, None, 0);
    battle.monsters[0].set_master(Some(11), 0);
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    for now in 0..100 {
        battle.monsters[0].action_trigger(Event::Damage, now);
        battle.advance_proc_actions(&mut p, &[], now)?;
        assert!(battle.monsters[0].act_summons.is_empty());
    }
    Ok(())
}

/// 独立动作的 33h 不生成远端怪物；16h 交付一次，同 UID 重发和错误控制者均拒绝。
#[test]
fn noirpera_proc_peer() -> Result<()> {
    use dnf_protocol::peer::BehaviorPacket;
    let (pvf, room, mut host, group) = placement_fixture(7106, 1, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7106, 1, 58)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for battle in [&mut host, &mut peer] {
        battle.monsters[0].set_master(Some(11), 0);
    }
    let mut local = actor(&pvf, 11, [400, 250, 0])?;
    let mut other = actor(&pvf, 22, [450, 250, 0])?;
    peer.advance_proc_actions(&mut other, &[&local], 0)?;
    for now in 0..100 {
        host.monsters[0].action_trigger(Event::Damage, now);
        host.advance_proc_actions(&mut local, &[&other], now)?;
        if !host.monsters[0].act_summons.is_empty() {
            break;
        }
    }
    host.resolve_act_summons(&pvf, &room.collision, &mut local, 100)?;
    let messages = transfer(0, std::mem::take(&mut host.summons.created))?;
    let mut behavior_count = 0;
    for msg in messages
        .iter()
        .filter(|m| m.opcode == dnf_protocol::peer::DO_BEHAVIOR)
    {
        let packet = BehaviorPacket::decode_body(&msg.body)?;
        assert_eq!(packet.action, [13, 0]);
        assert!(!peer.receive_monster_behavior(22, &packet, 100)?);
        assert!(peer.receive_monster_behavior(11, &packet, 100)?);
        assert_eq!(peer.monsters.len(), 1);
        behavior_count += 1;
    }
    assert!(behavior_count > 0);
    let mut summons = 0;
    for msg in messages.iter().filter(|m| m.opcode == SUMMON_MONSTER) {
        let packet = SummonPacket::decode_body(&msg.body)?;
        assert!(peer.receive_summon(&pvf, &room.collision, &local, packet.clone(), 100)?);
        assert!(!peer.receive_summon(&pvf, &room.collision, &local, packet, 100)?);
        summons += 1;
    }
    assert_eq!(
        (summons, peer.monsters.len(), host.monsters.len()),
        (1, 2, 2)
    );
    Ok(())
}

/// 真实 Bite.act 对选中角色交付黑幕和牵引，换招后牵引仍由受体的公共附加对象计时。
#[test]
fn noirpera_bite_feedback() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7107, 0, 58)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    let [x, y, z] = m.position();
    let mut p = actor(&pvf, 11, [x + 100, y + 30, z])?;
    let character = super::candidate_test::character(11, 0, p.runtime.position());
    let slot = m.data.attack_slot(5).context("Bite 原槽 5")?;
    m.switch(State::Attack(slot), 0)?;
    m.advance_act_movement(
        &room.collision,
        0,
        0,
        &mut vec![1],
        true,
        &[character],
        &mut crate::random::SeededRandom { seed: 0 },
    )?;
    battle.resolve_act_targets(&mut p, &room.collision, 0)?;
    let mut flashes = p.effects.visible_flashes(|_| false);
    let flash = flashes.next().context("牵引受体的底层闪屏")?;
    assert_eq!(flash.spans, [500, 2500, 100]);
    assert_eq!(flash.layer, dnf_pvf::town::Layer::Bottom);
    assert!(flashes.next().is_none());
    assert!(p.runtime.appendages.pulling());
    battle.monsters[0].switch(State::Waiting, 0)?;
    let before = p.runtime.position();
    p.runtime.advance_appendages(
        character,
        &[character, battle.monsters[0].object_candidate().unwrap()],
        30,
        &room.collision,
        &[],
    )?;
    assert!(p.runtime.position()[0] < before[0]);
    p.runtime
        .advance_appendages(character, &[], 3001, &room.collision, &[])?;
    assert!(!p.runtime.appendages.pulling());
    Ok(())
}

/// Swallow 的强制位置与朝向使用同一来源朝向，命中回调后按原帧释放 DOWN 参数。
#[test]
fn noirpera_swallow_feedback() -> Result<()> {
    for right in [false, true] {
        let (pvf, room, mut battle, _) = placement_fixture(7107, 0, 58)?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.right = right;
        let origin = m.position();
        let mut p = actor(&pvf, 11, origin)?;
        p.runtime.resources.facing = facing(right);
        let character = super::candidate_test::character(11, 0, origin);
        let slot = m.data.attack_slot(6).context("Swallow 原槽 6")?;
        m.switch(State::Attack(slot), 0)?;
        m.advance_act_movement(
            &room.collision,
            0,
            0,
            &mut vec![],
            true,
            &[character],
            &mut crate::random::SeededRandom { seed: 0 },
        )?;
        m.actor_event(&p, ai::Event::Attack(false), 1)?;
        m.advance_act_movement(
            &room.collision,
            1,
            0,
            &mut vec![4],
            true,
            &[character],
            &mut crate::random::SeededRandom { seed: 0 },
        )?;
        battle.resolve_act_targets(&mut p, &room.collision, 1)?;
        assert_eq!(p.runtime.resources.facing, facing(!right));
        assert!(battle.monster_control([0x111, 11]).held);
        let m = &mut battle.monsters[0];
        m.advance_act_movement(
            &room.collision,
            2,
            0,
            &mut vec![10],
            true,
            &[character],
            &mut crate::random::SeededRandom { seed: 0 },
        )?;
        assert_eq!(
            battle.monster_control([0x111, 11]).down,
            Some([4, 0, 1, 3000, 200])
        );
    }
    Ok(())
}

/// 从原 ANI 攻击框与角色受击框实际判交，检查两个朝向的伤害及吞噬后的命中事件。
#[test]
fn noirpera_contact_feedback() -> Result<()> {
    for (map, row, attack, distance) in [(7101, 0, 0, 35), (7107, 0, 6, 30)] {
        for right in [false, true] {
            let (pvf, room, mut battle, _) = placement_fixture(map, row, 58)?;
            battle.install_control(11, None, 0);
            let m = &mut battle.monsters[0];
            m.set_master(Some(11), 0);
            let [x, y, _] = m.position();
            let mut local = actor(
                &pvf,
                11,
                [x + if right { distance } else { -distance }, y, 0],
            )?;
            local.update(0, &Default::default(), Some(&room.collision))?;
            prepare_receiver(&mut local)?;
            let initial = local.runtime.hp.value;
            m.right = right;
            m.switch(State::Attack(m.data.attack_slot(attack).unwrap()), 0)?;
            let mut hit = false;
            let mut held = false;
            let mut released = false;
            for now in (0..=6000).step_by(10) {
                local.runtime.resources.now_ms = now;
                let c = super::candidate_test::character(11, 0, local.runtime.position());
                local
                    .objects
                    .install_scene([0x111, 11], false, Arc::from([c]));
                battle.update(&mut local, &room.collision, now, &[])?;
                hit |= local.runtime.hp.value < initial;
                let control = battle.monster_control([0x111, 11]);
                held |= control.held;
                released |= control.down.is_some();
                if hit && (map == 7101 || held && released) {
                    break;
                }
            }
            assert!(hit, "MAP {map} 原槽 {attack} 朝右 {right} 没有发生实际命中");
            if map == 7107 {
                assert!(
                    held && released,
                    "实际命中后缺少吞噬或释放：{held}/{released}"
                );
            }
        }
    }
    Ok(())
}

/// 05 可以先于销毁行为抵达。接收端仍用包内原攻击槽验证，跨控制席只由目标控制者报告死亡。
#[test]
fn noirpera_destroy_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(7103, 1, 58)?;
    let (_, _, mut extra, _) = placement_fixture(7103, 0, 58)?;
    let mut target = extra.monsters.remove(0);
    target.info.monster_unique_id += 1;
    host.monsters.push(target);
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(mut info) = room.start.info.clone() else {
        unreachable!()
    };
    info.monsters = host.monsters.iter().map(|m| m.info.clone()).collect();
    let remote_room = Room {
        start: StartMap {
            info: MapInfo::Create(info),
            ..room.start.clone()
        },
        ..room
    };
    let mut peer = Battle::load(&pvf, &maps, &remote_room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        b.monsters[0].set_master(Some(11), 0);
        b.monsters[1].set_master(Some(22), 0);
    }
    let scene = host
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect::<Vec<_>>();
    let slot = host.monsters[0].data.attack_slot(1).unwrap();
    host.monsters[0].switch(State::Attack(slot), 0)?;
    host.monsters[0].advance_act_movement(
        &remote_room.collision,
        0,
        0,
        &mut vec![6],
        true,
        &scene,
        &mut crate::random::SeededRandom { seed: 0 },
    )?;
    let packet = host.monsters[0]
        .act_movement
        .as_mut()
        .unwrap()
        .targets
        .packets
        .pop()
        .unwrap();
    peer.monsters[0].switch(State::Down, 0)?;
    assert!(!peer.receive_monster_behavior(22, &packet, 0)?);
    let mut bad = packet.clone();
    bad.action[1] = 0;
    assert!(!peer.receive_monster_behavior(11, &bad, 0)?);
    assert!(peer.receive_monster_behavior(11, &packet, 0)?);
    assert!(!peer.receive_monster_behavior(11, &packet, 0)?);
    let mut p = actor(&pvf, 22, [400, 250, 0])?;
    peer.resolve_act_targets(&mut p, &remote_room.collision, 0)?;
    assert_eq!(
        (peer.monsters[1].hp, peer.monsters[1].killer),
        (0, Some(u16::MAX))
    );
    assert!(!peer.monsters[1].acknowledged);
    Ok(())
}

/// 合体从真实 Cross.act 选择一只悲鸣僵尸，随后哀嚎僵尸召出融合体并销毁自身。
#[test]
fn noirpera_ghoul_combination() -> Result<()> {
    let (pvf, room, mut battle, _) = map_fixture(7103, 58)?;
    let (_, _, mut other, _) = placement_fixture(7103, 1, 58)?;
    let mut ghoul = other.monsters.remove(0);
    ghoul.info.monster_unique_id = battle.monsters[0].info.monster_unique_id + 1;
    battle.monsters.push(ghoul);
    battle.install_control(11, None, 0);
    for m in &mut battle.monsters {
        m.set_master(Some(11), 0);
    }
    let source = battle
        .monsters
        .iter()
        .position(|m| m.info.monster_index == 61419)
        .unwrap();
    let target = battle
        .monsters
        .iter()
        .position(|m| m.info.monster_index == 61420)
        .unwrap();
    let rows = battle
        .monsters
        .iter()
        .map(|m| m.info.clone())
        .collect::<Vec<_>>();
    assert!(declared_destruction(&pvf, &rows, &rows[target])?);
    assert!(declared_destruction(&pvf, &rows, &rows[source])?);
    let mut unrelated = rows[target].clone();
    unrelated.monster_index = 61004;
    assert!(!declared_destruction(
        &pvf,
        &[rows[source].clone(), unrelated.clone()],
        &unrelated
    )?);
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    let scene = battle
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect::<Vec<_>>();
    let m = &mut battle.monsters[source];
    m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 0)?;
    m.advance_act_movement(
        &room.collision,
        0,
        0,
        &mut vec![6],
        true,
        &scene,
        &mut crate::random::SeededRandom { seed: 0 },
    )?;
    let packet = m
        .act_movement
        .as_mut()
        .unwrap()
        .targets
        .packets
        .pop()
        .context("缺少目标销毁 33")?;
    assert_eq!(packet.targets, vec![battle.monsters[target].identity()]);
    battle.resolve_act_targets(&mut p, &room.collision, 0)?;
    assert_eq!(battle.monsters[target].hp, 0);
    assert_eq!(battle.monsters[target].killer, Some(u16::MAX));
    let scene = battle
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect::<Vec<_>>();
    battle.monsters[source].advance_act_movement(
        &room.collision,
        1,
        0,
        &mut vec![15],
        true,
        &scene,
        &mut crate::random::SeededRandom { seed: 0 },
    )?;
    battle.resolve_act_targets(&mut p, &room.collision, 1)?;
    assert_eq!(battle.monsters[source].hp, 0);
    battle.resolve_act_summons(&pvf, &room.collision, &mut p, 1)?;
    assert_eq!(
        battle
            .monsters
            .iter()
            .filter(|m| m.info.monster_index == 56409 && m.hp > 0)
            .count(),
        1
    );
    Ok(())
}

/// 按原 MAP 的十四条摆放运行自然 AI，不直接指定 Cross 槽或注入命中/帧事件。
#[test]
fn noirpera_ghoul_room_ai() -> Result<()> {
    let (pvf, mut room, _, _) = placement_fixture(7103, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let rows = &maps.maps[&7103].map.dungeon.monsters;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    let base = info.monsters[0].clone();
    info.monsters = rows
        .iter()
        .enumerate()
        .map(|(i, row)| MapMonster {
            monster_index: row.index as u16,
            monster_unique_id: 10000 + i as u16,
            list_index: i as u8,
            ..base.clone()
        })
        .collect();
    assert_eq!(info.monsters.len(), 14);
    let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    p.runtime.hit_enabled = false;
    p.runtime.attack_enabled = false;
    for now in (0..=30000).step_by(20) {
        // 从左侧向两组中间缓慢移动，使各组依次进入原视野；不改怪物坐标和朝向。
        p.runtime.physics.axes[0].position = 400. + now.min(10000) as f32 * 0.03;
        p.runtime.physics.axes[1].position = 350.;
        p.runtime.resources.now_ms = now;
        let c = super::candidate_test::character(11, 0, p.runtime.position());
        let mut scene = battle
            .monsters
            .iter()
            .filter_map(Monster::object_candidate)
            .collect::<Vec<_>>();
        scene.push(c);
        p.objects.install_scene([0x111, 11], false, scene.into());
        battle.update(&mut p, &room.collision, now, &[])?;
        battle.resolve_act_summons(&pvf, &room.collision, &mut p, now)?;
        if battle
            .monsters
            .iter()
            .any(|m| m.info.monster_index == 56409 && m.hp > 0)
        {
            assert!(
                battle
                    .monsters
                    .iter()
                    .any(|m| m.info.monster_index == 61419 && m.act_destroyed)
            );
            assert!(
                battle
                    .monsters
                    .iter()
                    .any(|m| m.info.monster_index == 61420 && m.act_destroyed)
            );
            return Ok(());
        }
    }
    anyhow::bail!(
        "原房间自然 AI 未形成融合体：{:?}",
        battle
            .monsters
            .iter()
            .map(|m| (m.info.monster_index, m.state, m.position()))
            .collect::<Vec<_>>()
    )
}

/// 融合僵尸尖叫对全部角色队派发眩晕；原版拒绝的附层不撤销其有效主体和行为。
#[test]
fn noirpera_scream_status() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (pvf, room, mut battle, _) = placement_fixture(7103, 1, 58)?;
    let info = MapMonster {
        monster_index: 56409,
        ..battle.monsters[0].info.clone()
    };
    let maps = MapCatalog::load(&pvf)?;
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    let slot = data
        .skills
        .iter()
        .position(|s| s.motion.body.ends_with("/scream.ani"))
        .unwrap();
    use dnf_pvf::monster::ai::Query;
    let target = [400, 250, 0];
    let mut other = info.clone();
    other.monster_unique_id += 1;
    battle.monsters = vec![
        Monster::spawn(data.clone(), info, [450, 250, 0], true, 0)?,
        Monster::spawn(data, other, [450, 250, 0], true, 0)?,
    ];
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, target)?;
    let c = super::candidate_test::character(11, 0, target);
    let enabled = |m: &Monster| m.query(Query::AttackEnabled(1, 0), target);
    let decide = |m: &mut Monster, now| {
        m.decide_attack(target, 0, now, || 0, |m, q| m.query(q, target))
    };
    let scream = |m: &mut Monster, scene: &[crate::action::Candidate], now, controller| -> Result<()> {
        m.switch(State::Attack(slot), now)?;
        m.advance_act_movement(
            &room.collision, now, 0, &mut vec![3], controller, scene,
            &mut crate::random::SeededRandom { seed: 0 },
        )?;
        Ok(())
    };
    let [first, second] = battle.monsters.as_mut_slice() else { unreachable!() };
    first.set_master(Some(11), 0);
    second.set_master(Some(11), 0);
    assert_eq!(first.data.skills[slot].cooltime, 90000);
    assert_eq!(decide(first, 5000), Some(slot));
    // 角色队为空时不执行行为，不能仅因跨过第 3 帧就关掉触发器。
    scream(first, &[], 5000, true)?;
    first.switch(State::Waiting, 7500)?;
    assert_eq!(enabled(first), 1);
    // 原动作通过异常接口派发，无敌帧不等于拒绝异常。
    p.runtime.resources.motions.set_damage_type_override(Some(2), 8000)?;
    assert_eq!(p.runtime.hit_damage_type(), 2);
    scream(first, &[c], 8000, true)?;
    battle.resolve_act_targets(&mut p, &room.collision, 8000)?;
    assert!(p.runtime.has_active_status(ActiveStatus::Stun));
    let [first, second] = battle.monsters.as_mut_slice() else { unreachable!() };
    assert_eq!(enabled(first), 0, "尖叫成功后原槽 1 的触发器 0 应关闭");
    assert_eq!(enabled(second), 1);
    first.switch(State::Waiting, 10500)?;
    assert_ne!(decide(first, 11000), Some(slot));
    assert_ne!(decide(first, 100000), Some(slot));
    assert_eq!(decide(second, 11000), Some(slot));
    // 强制重入也应读取旧开关，副本推进和换主不能重新开启。
    scream(first, &[c], 101000, true)?;
    assert!(first.objects.directed.is_empty());
    scream(second, &[c], 11000, false)?;
    second.set_master(Some(12), 14000);
    second.switch(State::Waiting, 14000)?;
    second.set_master(Some(11), 15000);
    assert_eq!(enabled(second), 0);
    assert_ne!(decide(second, 16000), Some(slot));
    Ok(())
}

/// 狄瑞吉的邪念吸收动作的 SET HP 0 共用直接赋值与死亡时钟，不伪造一次受击事件。
#[test]
fn noirpera_absorption_hp() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(60036, 0, 58)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let slot = m
        .data
        .skills
        .iter()
        .position(|s| s.motion.body.ends_with("/abssorption.ani"))
        .unwrap();
    m.set_master(Some(11), 0);
    m.switch(State::Attack(slot), 0)?;
    m.advance_act_movement(
        &room.collision,
        0,
        0,
        &mut vec![4],
        true,
        &[],
        &mut crate::random::SeededRandom { seed: 0 },
    )?;
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    battle.resolve_act_targets(&mut p, &room.collision, 0)?;
    assert_eq!(battle.monsters[0].hp, 0);
    assert_eq!(battle.monsters[0].state, State::Down);
    assert!(!battle.monsters[0].act_destroyed);
    assert!(!battle.monsters[0].acknowledged);
    Ok(())
}

/// 原受击回调先于扣血，致死一击产生的直接召唤仍须交付，不能被帧尾 HP 门丢弃。
#[test]
fn noirpera_fatal_proc_summon() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7106, 1, 58)?;
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [400, 250, 0])?;
    let base = battle.monsters[0].data.clone();
    let info = battle.monsters[0].info.clone();
    let pos = battle.monsters[0].position();
    for seed in 0..100 {
        battle.monsters = vec![Monster::spawn(base.clone(), info.clone(), pos, true, 0)?];
        battle.monsters[0].set_master(Some(11), 0);
        p.runtime.damage.random.borrow_mut().seed = seed;
        let hp = battle.monsters[0].hp;
        battle.monsters[0].apply_damage(
            hp,
            Some(11),
            &AttackInfo::default(),
            MovementDirection::Right,
            0,
            0,
        )?;
        battle.advance_proc_actions(&mut p, &[], 0)?;
        if battle.monsters[0].act_summons.is_empty() {
            continue;
        }
        battle.resolve_act_summons(&pvf, &room.collision, &mut p, 0)?;
        assert_eq!(battle.monsters.len(), 2);
        assert_eq!(battle.monsters[1].info.monster_index, 61422);
        return Ok(());
    }
    anyhow::bail!("所有原随机选择都未抽中召唤")
}

/// 同时更新上限和当前生命，避免首次 HP 请求把超上限的测试值截断，造成虚假扣血。
fn prepare_receiver(player: &mut PlayerCharacter) -> Result<()> {
    let r = &mut player.runtime;
    r.attributes.set_base("[hp max]", 1_000_000)?;
    let maximum = r.attributes.integer("[hp max]")?;
    r.assign_hp(maximum, true);
    assert_eq!(r.hp.value, maximum);
    Ok(())
}
