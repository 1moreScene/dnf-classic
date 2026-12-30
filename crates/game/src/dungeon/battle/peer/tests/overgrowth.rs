//! 原 CNOvergrowth 的完整帧参数、植物孵化与实例属性生命周期回归。
use super::*;
use crate::action::{Candidate,Key,Kind};
use dnf_protocol::peer::{StationaryObjectPacket,SummonPacket,CREATE_PASSIVE_OBJECT,SUMMON_MONSTER};

/// 原指令记录由 Python 从固定 EXE 重建，Rust 不自行生成期望帧门。
fn evidence()->Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-native.json"))?)?)
}

/// 按正式 MOB 和同一副本配置装载原生类，不把地图怪物编号换成简化测试类型。
fn template(pvf:&Archive,room:&Room,battle:&Battle)->Result<(Arc<Template>,MapMonster)> {
    let info=MapMonster {monster_index:1052,..battle.monsters[0].info.clone()};
    let maps=MapCatalog::load(pvf)?;
    let data=Arc::new(Template::load(pvf,&Doc::paths(pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    Ok((data,info))
}

/// 原记录的五个发射槽逐项核对控制门、左右偏移、帧阈值和声音；随机 PTL 用原输出的抽样值比对。
#[test]
fn noirpera_overgrowth_original()->Result<()> {
    let (pvf,room,mut battle,_)=placement_fixture(7106,0,58)?;
    let (data,info)=template(&pvf,&room,&battle)?;
    let mut p=actor(&pvf,11,[425,275,0])?;
    for row in evidence()?["original_overgrowth_frames"].as_array().context("missing overgrowth oracle")? {
        let slot=row["slot"].as_u64().unwrap() as usize;
        let mut m=Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()),0)?;
        m.native.sounds.clear();m.right=row["right"].as_bool().unwrap();m.overgrowth.armed=true;
        m.animation.frame=Some(row["frame"].as_i64().unwrap() as usize);
        let target=super::scasa::character(11,0,[425,275,0]);
        let mut scene=(0..row["count"].as_u64().unwrap()).map(|i|Candidate {
            key:Key::Monster([0x211,i as u16+30]),network:Some([0x211,i as u16+30]),kind:Kind::Monster(905),
            ..m.instance_candidate()}).collect::<Vec<_>>();
        if row["target"].as_bool().unwrap() {scene.push(target);m.control.target=Some(target.key);}
        m.overgrowth.scene=scene.into();
        let mut party=PartyFrame {map_targets:&[],controller:row["controls"].as_bool().unwrap(),others:&[],before:&[],after:&[],seat:0,
            winds:&mut battle.winds,summons:&mut battle.summons,monster_hit:None,player_object_count:0,projectile_count:0,
            target_hit:&mut battle.target_hit,equipment_hits:&mut battle.equipment_hits,hits:&mut battle.hits,score:&mut battle.score};
        m.advance_overgrowth(&mut p,&mut party,&room.collision,0)?;
        m.advance_overgrowth(&mut p,&mut party,&room.collision,0)?;
        let outputs=row["outputs"].as_array().unwrap();
        let expected=outputs.iter().filter(|o|o["kind"]=="stationary"||o["kind"]=="moving").collect::<Vec<_>>();
        assert_eq!(m.objects.instances.len(),expected.len(),"{row}");
        assert_eq!(m.native.sounds,outputs.iter().filter(|o|o["kind"]=="sound").map(|o|o["value"].as_str().unwrap()).collect::<Vec<_>>(),"{row}");
        assert_eq!(m.objects.effects.len(),outputs.iter().filter(|o|o["kind"]=="effect").count());
        for (o,e) in m.objects.instances.iter().zip(&expected) {
            let args=e["args"].as_array().unwrap();let n=|i:usize|args[i].as_u64().unwrap() as i32;
            let (index,parameter,point)=if e["kind"]=="stationary" {(n(1),n(2),[n(3),n(4),n(5)])}
                else {(n(0),n(1),[321+if m.right {n(4)}else{-n(4)},230+n(5),n(6)])};
            assert_eq!((o.definition.index,o.level,o.position()),(index as u32,parameter,point),"{row}");
        }
        if slot==2 {
            let mut random=row["random"].as_array().unwrap().iter().map(|v|v.as_u64().unwrap() as u32);
            let mut doc=dnf_pvf::particle::ParticleDocument::parse_for_playback(&pvf.read("monster/cosmofiend/particle/seed.ptl")?)?;
            for e in expected {
                let seed=data.overgrowth.as_ref().unwrap().seed_projectile(&mut doc,||random.next().unwrap());
                let expected=e["motion"].as_str().unwrap().as_bytes().chunks_exact(2)
                    .map(|v|u8::from_str_radix(std::str::from_utf8(v).unwrap(),16)).collect::<std::result::Result<Vec<_>,_>>()?;
                assert_eq!(seed.movement([0;3],true,seed.initial_yaw()?)?.raw_block().as_slice(),expected);
            }
        }
    }
    Ok(())
}

/// 原 x87 的边界包括大生命值，四次阈值不会在同一轮全部消费，半生命使用严格小于。
#[test]
fn noirpera_overgrowth_hp_gates()->Result<()> {
    let (pvf,room,battle,_)=placement_fixture(7106,0,58)?;
    let (mut data,info)=template(&pvf,&room,&battle)?;
    for maximum in [1000,100000001] {
        Arc::get_mut(&mut data).context("unexpected shared fixture")?.hp=maximum;
        for row in evidence()?["original_overgrowth_gates"].as_array().context("missing overgrowth HP oracle")?
            .iter().filter(|r|r["maximum"].as_i64()==Some(maximum.into())) {
            let mut m=Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?;
            assert_eq!(m.max_hp(),maximum);m.hp=row["hp"].as_i64().unwrap() as i32;
            m.set_attack_enabled(2, row["seed"].as_bool().unwrap());m.overgrowth.half=row["half"].as_bool().unwrap();
            m.set_attack_enabled(3, m.overgrowth.half);
            m.overgrowth.thresholds=std::array::from_fn(|i|row["thresholds"][i].as_i64().unwrap()<0);
            m.advance_overgrowth_gates();
            assert_eq!([m.attack_enabled(2),m.attack_enabled(3)],
                [row["ready"][0].as_bool().unwrap(),row["ready"][1].as_bool().unwrap()],"{row}");
            assert_eq!(m.overgrowth.thresholds,std::array::from_fn(|i|row["remaining"][i].as_i64().unwrap()<0),"{row}");
            assert_eq!(m.overgrowth.half,row["half_consumed"].as_bool().unwrap(),"{row}");
        }
    }
    Ok(())
}

/// 实际 World 完成召唤花后交付 16；远端在源 ANI 未推进前验收，重复 16 和换 UID 重放均拒绝。
#[test]
fn noirpera_overgrowth_flower_peer()->Result<()> {
    let (pvf,room,mut local,group)=placement_fixture(7106,0,58)?;
    let (_,_,mut peer,_)=placement_fixture(7106,0,58)?;
    let (data,info)=template(&pvf,&room,&local)?;
    local.monsters=vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
    peer.monsters=vec![Monster::spawn(data,info,[321,230,0],true,0)?];
    local.install_control(11,Some(group.clone()),0);peer.install_control(22,Some(group),0);
    local.monsters[0].set_master(Some(11),0);peer.monsters[0].set_master(Some(11),0);
    let mut p=actor(&pvf,11,[425,275,0])?;p.runtime.hit_enabled=false;
    let other=actor(&pvf,22,[800,300,0])?;
    p.objects.install_scene([0x111,11],false,Arc::from([super::scasa::character(11,0,p.runtime.position())]));
    let m=&mut local.monsters[0];m.switch(State::Attack(m.data.attack_slot(1).unwrap()),0)?;
    m.control.target=Some(Key::Character([0x111,11]));m.animation.seek_to_frame(2,0)?;m.animation.advance(0)?;
    local.update(&mut p,&room.collision,0,&[&other])?;
    let creation=local.summons.created.iter().filter(|m|m.opcode==CREATE_PASSIVE_OBJECT)
        .find_map(|m|StationaryObjectPacket::<0>::decode_body(&m.body).ok().filter(|p|p.index==30520)).context("missing flower summoner")?;
    assert_eq!(peer.receive_overgrowth_object(11,&creation,0)?,Some(true));
    let mut scene=crate::particle_scene::ParticleScene::default();
    for now in (20..=1200).step_by(20) {
        local.update(&mut p,&room.collision,now,&[&other])?;
        local.resolve_monster_summons(&pvf,&room.collision,&mut p,&mut scene,now)?;
        if local.monsters.len()>1 {break}
    }
    let packet=local.summons.created.iter().find(|m|m.opcode==SUMMON_MONSTER)
        .map(|m|SummonPacket::decode_body(&m.body)).transpose()?.context("missing native flower 16")?;
    assert_eq!(packet.source,creation.identity);assert!(packet.monsters[0].parameters.is_none());
    assert_eq!((packet.monsters[0].index,packet.monsters[0].level,packet.monsters[0].factory_argument),(905,40,0));
    assert!(peer.receive_summon(&pvf,&room.collision,&p,packet.clone(),600)?);
    assert!(!peer.receive_summon(&pvf,&room.collision,&p,packet.clone(),600)?);
    let mut repeated=packet;repeated.monsters[0].identity[1]=repeated.monsters[0].identity[1].wrapping_add(100);
    assert!(!peer.receive_summon(&pvf,&room.collision,&p,repeated,600)?);
    Ok(())
}

/// 同能力、同数值的两只原生附加分别保留，删除一个来源只撤销自身，切房解除剩余实例。
#[test]
fn noirpera_native_change_sources() {
    use dnf_pvf::equipment::ChangeStatus;
    let mut a=crate::action::appendage::Appendages::default();
    let change=ChangeStatus {kind:31,percent:true,value:-100.};
    let first=Key::Passive(Some([0x211,10]),1);let second=Key::Passive(Some([0x211,10]),2);
    a.set_native_change(first,vec![change.clone()]);a.set_native_change(second,vec![change.clone()]);
    assert_eq!(a.changes().count(),2);
    assert_eq!(a.status_changes(0).count(),0);
    a.set_native_change(first,Vec::new());assert_eq!(a.changes().count(),1);
    a.change_room(100);assert_eq!(a.changes().count(),0);
}

/// 原 320 组 +314 输入逐项比较，治疗由唯一控制端提交并经过公共 HP 上限处理。
#[test]
fn noirpera_mistylime_original_damage()->Result<()> {
    let (pvf,room,battle,_)=placement_fixture(7106,0,58)?;
    let info=MapMonster {monster_index:1060,..battle.monsters[0].info.clone()};
    let maps=MapCatalog::load(&pvf)?;
    let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    for row in evidence()?["original_mistylime_damage"].as_array().context("missing mistylime oracle")? {
        let mut m=Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?;
        m.hp=300;
        let attack=AttackInfo {elemental_properties:row["elements"].as_array().unwrap().iter()
            .map(|n|n.as_i64().unwrap() as i32).collect(),..Default::default()};
        let damage=m.mistylime_damage(&attack,row["damage"].as_i64().unwrap() as i32,row["controls"].as_bool().unwrap(),0)?;
        assert_eq!(damage,row["result"].as_i64().unwrap() as i32,"{row}");
        let hp=row["hp"].as_array().unwrap().first().map_or(300,|a|a[0].as_i64().unwrap() as i32);
        assert_eq!(m.hp,hp.min(m.max_hp()),"{row}");
    }
    Ok(())
}

/// 真实 50B180→872C50 的 144 组转移覆盖初始化、两种领主、基础模式和目标消失。
#[test]
fn noirpera_succubus_original_ai_modes()->Result<()> {
    let (pvf,room,battle,_)=placement_fixture(7106,0,58)?;
    let maps=MapCatalog::load(&pvf)?;
    let info=MapMonster {monster_index:1060,..battle.monsters[0].info.clone()};
    let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,
        &maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    for row in evidence()?["original_succubus_ai_modes"].as_array().context("missing succubus AI oracle")? {
        let mut info=info.clone();info.monster_type=row["role"].as_u64().unwrap() as u8;
        let mut m=Monster::spawn(data.clone(),info,[321,230,0],true,0)?;
        assert!(m.native.sounds.contains(&"SUCCUBUS_01"));
        m.native_ai_mode.mode=row["mode"].as_i64().unwrap() as i32;
        m.native_ai_mode.pattern=row["pattern"].as_i64().unwrap() as i32;
        m.advance_factory_pursuit(row["target"].as_bool().unwrap(),0,||panic!())?;
        assert_eq!(m.native_ai_mode.mode,row["result"].as_i64().unwrap() as i32,"{row}");
    }
    Ok(())
}

/// 原 501820 在攻击和受击时仍消费检查时间，恢复待机不能立即多执行一轮派生 AI。
#[test]
fn noirpera_native_ai_cadence()->Result<()> {
    for state in [0,2,3,4,5,8,9] {
        let mut instance=ai_mode::Instance::default();
        for row in evidence()?["original_ai_mode_cadence"].as_array().context("missing AI cadence oracle")?
            .iter().filter(|r|r["state"].as_u64()==Some(state.into())) {
            let now=row["now"].as_i64().unwrap() as i32;
            assert_eq!(instance.tick(now,state),!row["calls"].as_array().unwrap().is_empty(),"{row}");
        }
    }
    Ok(())
}

/// 原 150 组方向选择保留地图边界、80/40概率和随机调用次数，寻路出口使用相同已声明输入。
#[test]
fn noirpera_native_ai_directions()->Result<()> {
    for row in evidence()?["original_ai_mode_directions"].as_array().context("missing AI direction oracle")? {
        let x=row["x"].as_i64().unwrap() as i32;
        let boundary=if x<80 {Some(1)}else if x>1488 {Some(-1)}else{None};
        let mut values=row["random"].as_array().unwrap().iter().map(|v|v.as_u64().unwrap() as u32);
        let actual=ai_mode::axes(row["mode"].as_i64().unwrap() as i32,0,boundary,||[1,1],||values.next().unwrap());
        let expected=std::array::from_fn(|i|match row["direction"][i].as_u64().unwrap(){0|2=>-1,1|3=>1,4=>0,_=>panic!("unknown original direction")});
        assert_eq!(actual,expected,"{row}");assert!(values.next().is_none(),"{row}");
    }
    Ok(())
}

/// 原 +242C 只由 Active 来源接口写入；半视野边界与首个攻击范围偏移均取原执行结果。
#[test]
fn noirpera_native_ai_source_follow()->Result<()> {
    for row in evidence()?["original_ai_mode_source"].as_array().context("missing AI source oracle")? {
        if let Some(position)=row["source_position"].as_array() {
            let target=[position[0].as_i64().unwrap() as i32,position[1].as_i64().unwrap() as i32,0];
            let actual=ai_mode::source_axes([321,230,0],target,[[120,0],[0;2],[30,0],[0;2]]);
            let expected=std::array::from_fn(|i|match row["direction"][i].as_u64().unwrap(){0|2=>-1,1|3=>1,_=>panic!("unknown direction")});
            assert_eq!(actual,expected,"{row}");
        } else {
            let follow=ai_mode::source_follow(5,row["state"].as_u64().unwrap() as u8,row["target"].as_bool().unwrap(),350,
                row["source"].as_bool().unwrap().then(||row["distance"].as_i64().unwrap() as i32));
            assert_eq!(if follow{24}else{5},row["mode"].as_i64().unwrap() as i32,"{row}");
        }
    }
    Ok(())
}

/// 正式种子 PTL 落地后换原生状态三、孵化带 60000 工厂参的 905，再按原时限创建 1060 并立即注销。
#[test]
fn noirpera_overgrowth_seed_transformation()->Result<()> {
    use dnf_protocol::peer::{PassiveObjectPacket,ParticleMovement,SET_STATE,DestroyObjectPacket,DESTROY_OBJECT};
    let (pvf,room,mut local,group)=placement_fixture(7106,0,58)?;
    let (_,_,mut peer,_)=placement_fixture(7106,0,58)?;
    let (data,info)=template(&pvf,&room,&local)?;
    local.monsters=vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
    peer.monsters=vec![Monster::spawn(data,info,[321,230,0],true,0)?];
    local.install_control(11,Some(group.clone()),0);peer.install_control(22,Some(group),0);
    local.monsters[0].set_master(Some(11),0);peer.monsters[0].set_master(Some(11),0);
    let mut p=actor(&pvf,11,[425,275,0])?;p.runtime.hit_enabled=false;
    let other=actor(&pvf,22,[800,300,0])?;
    let m=&mut local.monsters[0];m.switch(State::Attack(m.data.attack_slot(2).unwrap()),0)?;
    m.animation.seek_to_frame(6,0)?;m.animation.advance(0)?;
    local.update(&mut p,&room.collision,0,&[&other])?;
    let packets=local.summons.created.iter().filter(|m|m.opcode==CREATE_PASSIVE_OBJECT)
        .filter_map(|m|PassiveObjectPacket::<ParticleMovement>::decode_particle(&m.body).ok().filter(|p|p.index==30521)).collect::<Vec<_>>();
    assert_eq!(packets.len(),10);
    for packet in &packets {assert_eq!(peer.receive_overgrowth_moving(11,packet,0)?,Some(true));}
    local.summons.created.clear();
    let mut scene=crate::particle_scene::ParticleScene::default();let mut born=None;
    for now in (20..=10000).step_by(20) {
        local.monsters[0].objects.advance_on_map(now,[321,230,0],true,Some(&room.collision))?;
        for msg in local.monsters[0].objects.take_messages() {
            if msg.opcode==SET_STATE {
                let state=dnf_protocol::peer::SetStatePacket::decode_body(&msg.body)?;
                peer.monsters[0].objects.receive_object_state(&state,now)?;
            }
        }
        local.resolve_monster_summons(&pvf,&room.collision,&mut p,&mut scene,now)?;
        if local.monsters.len()>1 {born=Some(now);break;}
    }
    let born=born.context("seed never hatched through actual particle physics")?;
    let packet=local.summons.created.iter().find(|m|m.opcode==SUMMON_MONSTER)
        .map(|m|SummonPacket::decode_body(&m.body)).transpose()?.context("missing timed flower 16")?;
    let source=packet.monsters[0].identity;
    assert_eq!((packet.monsters[0].index,packet.monsters[0].level,packet.monsters[0].factory_argument),(905,40,60000));
    assert!(packet.monsters[0].parameters.is_none());
    assert!(peer.receive_summon(&pvf,&room.collision,&p,packet,born)?);
    local.distribute(&p,&[&other],born);
    let master=local.monsters.iter().find(|m|m.identity()==source).unwrap().master().context("missing flower controller")?;
    assert_eq!(master,11);assert!(peer.receive_master(11,source,master));
    local.summons.created.clear();
    let flower=local.monsters.iter_mut().find(|m|m.identity()==source).unwrap();
    flower.check_flower_transformation(true,born+59999);
    local.resolve_flower_transformations(&pvf,&room.collision,&mut p,born+59999)?;
    assert!(!local.monsters.iter().find(|m|m.identity()==source).unwrap().acknowledged);
    local.monsters.iter_mut().find(|m|m.identity()==source).unwrap().check_flower_transformation(true,born+60000);
    local.resolve_flower_transformations(&pvf,&room.collision,&mut p,born+60000)?;
    let mut out=Vec::new();local.collect_peer([0x111,11],[0,0],born+60000,&mut out)?;
    let transformed=out.iter().position(|p|p.opcode==SUMMON_MONSTER).context("missing transformation 16")?;
    let removed=out.iter().position(|p|p.opcode==DESTROY_OBJECT && DestroyObjectPacket::decode_body(&p.body).is_ok_and(|p|p.0==source))
        .context("missing immediate flower 17")?;
    assert!(transformed<removed);
    let packet=SummonPacket::decode_body(&out[transformed].body)?;
    assert_eq!((packet.source,packet.monsters[0].index,packet.monsters[0].factory_argument),(source,1060,0));
    assert!(packet.monsters[0].parameters.is_none());
    assert!(peer.receive_summon(&pvf,&room.collision,&p,packet,born+60000)?);
    assert!(peer.receive_object(11,ObjectMessage::Destroy(source),&room.collision)?);
    let remote=peer.monsters.iter_mut().find(|m|m.identity()==source).unwrap();
    assert!(remote.acknowledged && remote.hp==0);assert!(remote.take_removal());assert!(!remote.take_removal());
    let m=local.monsters.iter_mut().find(|m|m.identity()==source).unwrap();
    assert!(m.acknowledged && m.consumed && m.hp==0);
    assert!(m.death.as_ref().is_some_and(|d|d.finished && d.last_started));
    assert!(m.take_removal());assert!(!m.take_removal());
    Ok(())
}

/// Bug 由实际第五攻击发射，普通 ANI 接触后周期建立十八字节 48037；两席共用 13 扣血和 17 回收。
#[test]
fn noirpera_overgrowth_bug_two_seats()->Result<()> {
    use dnf_protocol::peer::{PassiveObjectPacket,ParticleMovement,HIT,HP_DAMAGE};
    let (pvf,room,mut host,group)=placement_fixture(7106,0,58)?;
    let (_,_,mut peer,_)=placement_fixture(7106,0,58)?;
    let (data,info)=template(&pvf,&room,&host)?;
    host.monsters=vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
    peer.monsters=vec![Monster::spawn(data,info,[321,230,0],true,0)?];
    host.install_control(11,Some(group.clone()),0);peer.install_control(22,Some(group),0);
    for battle in [&mut host,&mut peer] {battle.monsters[0].set_master(Some(11),0);battle.monsters[0].next_attack=i32::MAX;}
    let m=&mut host.monsters[0];m.right=true;m.switch(State::Attack(m.data.attack_slot(5).unwrap()),0)?;
    m.animation.seek_to_frame(2,0)?;m.animation.advance(0)?;
    let mut local=actor(&pvf,11,[100,300,0])?;let mut remote=actor(&pvf,22,[390,230,80])?;
    let mut local_copy=actor(&pvf,11,[100,300,0])?;let mut remote_copy=actor(&pvf,22,[390,230,80])?;
    local.runtime.controlling=true;remote.runtime.controlling=true;
    for p in [&mut local_copy,&mut remote_copy] {p.runtime.controlling=false;p.objects.remote=true;}
    for p in [&mut local,&mut remote,&mut local_copy,&mut remote_copy] {p.update(0,&Default::default(),Some(&room.collision))?;}
    let before=remote.runtime.hp.value;let mut bug=None;let mut temporary=None;let mut periodic=0;let mut removed=false;
    for now in (0..=3400).step_by(20) {
        if now>0 {for p in [&mut local,&mut remote,&mut local_copy,&mut remote_copy] {p.update(now,&Default::default(),Some(&room.collision))?;}}
        host.monsters[0].next_attack=i32::MAX;peer.monsters[0].next_attack=i32::MAX;
        host.update(&mut local,&room.collision,now,&[&remote_copy])?;
        host.apply_native_actor_commands(&mut remote_copy,&room.collision)?;
        let mut out=Vec::new();host.collect_peer([0x111,11],[0;2],now,&mut out)?;
        for message in transfer(0,out)? {
            if message.opcode==CREATE_PASSIVE_OBJECT {
                if let Ok(p)=PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body) {
                    assert_eq!(p.index,30527);bug=Some(p.identity);
                    assert_eq!(peer.receive_overgrowth_moving(11,&p,now)?,Some(true));continue;
                }
                let p=StationaryObjectPacket::<18>::decode_body(&message.body)?;
                assert_eq!((p.owner,p.index,p.parameter),(bug,48037,50));temporary=Some(p.identity);
                let received=peer.receive_native_temporary(11,&p,now)?;
                assert_eq!(received,Some(true),"at={now} p={p:?} instances={:?}",peer.monsters[0].objects.instances.iter()
                    .map(|o|(o.peer_id,o.definition.index,o.dead,!o.native_controls(),o.position())).collect::<Vec<_>>());continue;
            }
            if message.opcode==HIT {
                let p=HitPacket::decode_body(&message.body)?;
                if Some(p.attacker)==temporary {
                    periodic+=1;assert_eq!(p.target,[0x111,22]);
                    let mut wrong=p.clone();wrong.contact_remaining[0]+=1;
                    assert_eq!(peer.receive_native_contact(11,&wrong,&mut remote,&room.collision,now)?,Some(false));
                }
                assert_eq!(peer.receive_native_contact(11,&p,&mut remote,&room.collision,now)?,Some(true));
                if Some(p.attacker)==temporary {
                    // 15 只授权一次定点接触。在 17 到达前重放相同正文或更换种子均不能再次结算。
                    let hp=remote.runtime.hp.value;
                    let mut repeated=p.clone();
                    for seed in [p.random_seed,p.random_seed.wrapping_add(1)] {
                        repeated.random_seed=seed;
                        let accepted=peer.receive_native_contact(11,&repeated,&mut remote,&room.collision,now)?;
                        assert_eq!((accepted,remote.runtime.hp.value),(Some(false),hp));
                    }
                }
                continue;
            }
            if message.opcode==HP_DAMAGE {continue;}
            if let Some(event)=ObjectMessage::decode(&message,[0;2],[0x111,11],|id|peer.motion(id))? {
                if message.opcode==DESTROY_OBJECT && Some(event.identity())==temporary {removed=true;}
                if event.identity()[0]!=0x111 {assert!(peer.receive_object(11,event,&room.collision)?);}
            }
        }
        peer.update(&mut remote,&room.collision,now,&[&local_copy])?;
        peer.apply_native_actor_commands(&mut remote,&room.collision)?;
    }
    assert!(bug.is_some());assert!(temporary.is_some(),"Bug never captured actual ANI contact");
    assert_eq!(periodic,1);assert!(removed);assert!(remote.runtime.hp.value<before);
    assert!(host.monsters[0].objects.instances.iter().all(|o|o.definition.index!=48037));
    assert!(peer.monsters[0].objects.instances.iter().all(|o|o.definition.index!=48037));
    Ok(())
}
