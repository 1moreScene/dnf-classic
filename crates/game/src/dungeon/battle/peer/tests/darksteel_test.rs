//! 黑暗钢铁的原创建向量、完整空中物理及绘制提交属性回归。
use super::*;
use crate::action::Key;

/// 固定EXE输出由Python独立重建，不将当前Rust分支作为期望值来源。
fn evidence()->Result<serde_json::Value> {Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-darksteel.json"))?)?)}

/// 真实五动作MOB及配套OBJ经正式目录装入，两个登记共用同一原类。
fn steel_template(pvf:&Archive,room:&Room,battle:&Battle,index:u16)->Result<(Arc<Template>,MapMonster)> {
    let info=MapMonster{monster_index:index,..battle.monsters[0].info.clone()};let maps=MapCatalog::load(pvf)?;
    Ok((Arc::new(Template::load(pvf,&Doc::paths(pvf)?,&info,&maps.monster_tables,&maps.monster_resources,Origin::Map(room.monster_difficulty,0))?),info))
}

/// 192组非跳跃原帧门分别核对计数、波的位置和工厂控制门；原+2CC调用不等同观察端创建。
#[test]
fn noirpera_darksteel_native_producer_vectors()->Result<()> {
    let (pvf,room,mut battle,_)=placement_fixture(7106,0,58)?;let (data,info)=steel_template(&pvf,&room,&battle,1053)?;
    let mut p=actor(&pvf,11,[700,300,0])?;
    for row in evidence()?["producers"].as_array().unwrap().iter().filter(|r|r["slot"]!=2) {
        let slot=row["slot"].as_u64().unwrap() as usize;let frame=row["frame"].as_i64().unwrap();let count=row["count"].as_u64().unwrap() as u8;let controls=row["controls"].as_bool().unwrap();
        let mut m=Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?;m.right=true;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()),0)?;m.animation.frame=usize::try_from(frame).ok();
        m.darksteel.waves=count;m.darksteel.weight=count;
        let mut party=PartyFrame{map_targets:&[],controller:controls,others:&[],before:&[],after:&[],seat:0,winds:&mut battle.winds,summons:&mut battle.summons,
            monster_hit:None,player_object_count:0,projectile_count:0,target_hit:&mut battle.target_hit,equipment_hits:&mut battle.equipment_hits,hits:&mut battle.hits,score:&mut battle.score};
        m.advance_darksteel(&mut p,&mut party,&room.collision,0)?;
        assert_eq!([m.darksteel.waves as i64,m.darksteel.jump as i64,m.darksteel.weight as i64],std::array::from_fn(|i|row["next"][i].as_i64().unwrap()),"{row}");
        let created=row["output"].as_array().unwrap().iter().filter(|v|v["kind"]=="create" && controls).collect::<Vec<_>>();
        assert_eq!(m.objects.instances.len(),created.len(),"{row}");
        for (object,event) in m.objects.instances.iter().zip(created) {
            let a=&event["arguments"];assert_eq!((object.definition.index,object.level),(a[0].as_u64().unwrap() as u32,a[1].as_i64().unwrap() as i32));
            assert_eq!(object.position(),[321+a[4].as_u64().unwrap() as i32,230+a[5].as_u64().unwrap() as i32,a[6].as_u64().unwrap() as i32],"{row}");
        }
    }
    Ok(())
}

/// 原五次抽样顺序及八份原2CC向量全部一致；副本接收不再次抽随机。
#[test]
fn noirpera_darksteel_eight_steel_offsets()->Result<()> {
    let evidence=evidence()?;let row=evidence["producers"].as_array().unwrap().iter().find(|r|r["slot"]==2 && r["stage"]==1 && r["controls"]==true).unwrap();
    let mut n=0;let actual=super::super::super::darksteel::steel_offsets(||{let r=[239,59,120,1,0][n%5];n+=1;r});
    let expected=row["output"].as_array().unwrap().iter().filter(|v|v["kind"]=="create").map(|v|std::array::from_fn(|i|v["arguments"][4+i].as_u64().unwrap() as i32)).collect::<Vec<[i32;3]>>();
    assert_eq!(actual.as_slice(),expected);assert_eq!(n,40);Ok(())
}

/// 原绘制回调前层/帧门对应公共激活位，重复绘制不叠属性，期限及来源注销一起移除。
#[test]
fn noirpera_darksteel_weight_lifetime()->Result<()> {
    let (pvf,room,mut battle,_)=placement_fixture(7106,0,58)?;let (data,info)=steel_template(&pvf,&room,&battle,1053)?;
    let mut p=actor(&pvf,11,[400,250,0])?;let target=Key::Character(p.runtime.network_identity.unwrap());
    let mut steel=Monster::spawn(data,info,[321,230,0],true,0)?;steel.darksteel.weight_target=Some((target,0));battle.monsters=vec![steel];
    battle.advance_darksteel_weight(&mut p,&[],0)?;assert_eq!(p.runtime.appendages.changes().count(),0);
    let start=battle.draw_change_graphics().next().unwrap().path;
    for now in (10..2000).step_by(10) {battle.advance_darksteel_weight(&mut p,&[],now)?;if battle.draw_change_graphics().any(|g|g.draw_gate.is_some()){break;}}
    let gate=battle.draw_change_graphics().find_map(|g|g.draw_gate.clone()).context("missing frame two draw gate")?;
    assert_eq!(p.runtime.appendages.changes().count(),0);gate.commit();gate.commit();
    let changes=p.runtime.appendages.changes().collect::<Vec<_>>();assert_eq!(changes.iter().map(|c|c.kind).collect::<Vec<_>>(),[11,8]);assert!(changes.iter().all(|c|c.percent && c.value==-70.));
    assert_eq!(p.runtime.appendages.status_changes(2000).count(),0);
    battle.advance_darksteel_weight(&mut p,&[],2000)?;let loops=battle.draw_change_graphics().collect::<Vec<_>>();assert_eq!(loops.len(),2);assert!(loops.iter().all(|g|g.path!=start));
    battle.advance_darksteel_weight(&mut p,&[],10000)?;assert!(battle.draw_change_graphics().next().is_none());assert_eq!(p.runtime.appendages.changes().count(),0);
    battle.monsters[0].darksteel.weight_target=Some((target,10000));battle.advance_darksteel_weight(&mut p,&[],10000)?;battle.clear_darksteel_weight(&mut p);assert!(battle.draw_change_graphics().next().is_none());
    let config=&evidence()?["weight_configuration"];assert_eq!(config["duration"],10000);assert_eq!(config["events"][3]["arguments"][0],11);assert_eq!(config["events"][4]["arguments"][0],8);
    assert!(evidence()?["armor_maintenance"].as_array().unwrap().iter().all(|r|r["active"].as_bool().unwrap()==r["appends"].as_array().unwrap().is_empty()));
    Ok(())
}

/// 五组原玩家槽覆盖空槽、同距首项及公共32位距离回绕，瞬移保留自身高度并挂两层落体ANI。
#[test]
fn noirpera_darksteel_original_teleport()->Result<()> {
    let (pvf,room,mut battle,_)=placement_fixture(7106,0,58)?;let (data,info)=steel_template(&pvf,&room,&battle,1053)?;let mut p=actor(&pvf,11,[700,300,0])?;
    for row in evidence()?["teleport_targets"].as_array().unwrap() {
        let mut m=Monster::spawn(data.clone(),info.clone(),[321,230,700],true,0)?;m.switch(State::Attack(m.data.attack_slot(2).unwrap()),0)?;m.darksteel.jump=3;m.darksteel.gravity=-1500;
        let source=m.instance_candidate();m.vapor.scene=row["players"].as_array().unwrap().iter().enumerate().filter_map(|(i,p)|p.as_array().map(|p|crate::action::Candidate{
            key:Key::Character([0x111,11+i as u16]),network:Some([0x111,11+i as u16]),kind:crate::action::Kind::Character(i as u8),position:[p[0].as_i64().unwrap() as i32,p[1].as_i64().unwrap() as i32,0],..source})).collect::<Vec<_>>().into();
        let mut party=PartyFrame{map_targets:&[],controller:false,others:&[],before:&[],after:&[],seat:0,winds:&mut battle.winds,summons:&mut battle.summons,
            monster_hit:None,player_object_count:0,projectile_count:0,target_hit:&mut battle.target_hit,equipment_hits:&mut battle.equipment_hits,hits:&mut battle.hits,score:&mut battle.score};
        m.advance_darksteel(&mut p,&mut party,&room.collision,0)?;
        let expected=row["events"].as_array().unwrap().iter().find(|v|v["kind"]=="position");
        assert_eq!(m.position(),expected.map_or([321,230,700],|e|std::array::from_fn(|i|e["value"][i].as_i64().unwrap() as i32)),"{row}");
        assert_eq!(m.darksteel.jump,4);assert_eq!(m.attached.len(),2);
    }Ok(())
}

/// 真实Battle推进起跳→600高度停留→八钢片→最近玩家瞬移→落地爆炸，两席交付完整15及04/05/17。
#[test]
fn noirpera_darksteel_jump_peer_lifecycle()->Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT,ParticleMovement,PassiveObjectPacket,StationaryObjectPacket,MOTION,SET_STATE,DESTROY_OBJECT};
    let (pvf,room,mut host,group)=placement_fixture(7106,0,58)?;let (_,_,mut peer,_)=placement_fixture(7106,0,58)?;let (data,info)=steel_template(&pvf,&room,&host,1053)?;
    host.monsters=vec![Monster::spawn(data.clone(),info.clone(),[500,300,0],true,0)?];peer.monsters=vec![Monster::spawn(data,info,[500,300,0],true,0)?];
    host.install_control(11,Some(group.clone()),0);peer.install_control(22,Some(group),0);
    for battle in [&mut host,&mut peer] {battle.monsters[0].set_master(Some(11),0);battle.monsters[0].next_attack=i32::MAX;}
    let mut local=actor(&pvf,11,[570,300,0])?;let mut remote=actor(&pvf,22,[100,300,0])?;let mut local_copy=actor(&pvf,11,[570,300,0])?;let mut remote_copy=actor(&pvf,22,[100,300,0])?;
    for p in [&mut local,&mut remote,&mut local_copy,&mut remote_copy] {p.runtime.hit_enabled=false;p.update(0,&Default::default(),Some(&room.collision))?;}
    for p in [&mut local_copy,&mut remote_copy] {p.runtime.controlling=false;p.objects.remote=true;}
    let m=&mut host.monsters[0];m.switch(State::Attack(m.data.attack_slot(2).unwrap()),0)?;m.animation.seek_to_frame(2,0)?;m.animation.advance(0)?;
    let mut steel_count=0;let mut explosions=0;let mut hold_start=None;let mut hold_end=None;let mut max_height=0;let mut motion=false;let mut phase=0;
    for now in (0..=6000).step_by(20) {
        host.update(&mut local,&room.collision,now,&[&remote_copy])?;peer.update(&mut remote,&room.collision,now,&[&local_copy])?;
        let current=host.monsters[0].darksteel.jump;max_height=max_height.max(host.monsters[0].position()[2]);
        if current==2 && hold_start.is_none(){hold_start=Some(now);}if current==3 && hold_end.is_none(){hold_end=Some(now);}phase=phase.max(current);
        let mut messages=Vec::new();host.collect_peer([0x111,11],[0;2],now,&mut messages)?;
        for message in messages {
            if message.opcode==CREATE_PASSIVE_OBJECT {
                if let Ok(packet)=PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body) {
                    assert_eq!(packet.index,30496);assert_eq!(peer.receive_darksteel_moving(11,&packet,now)?,Some(true));assert_eq!(peer.receive_darksteel_moving(11,&packet,now)?,Some(false));steel_count+=1;
                } else if let Ok(packet)=StationaryObjectPacket::<0>::decode_body(&message.body) {
                    assert_eq!(packet.index,30495);assert_eq!(peer.receive_darksteel_object(11,&packet,now)?,Some(true));explosions+=1;
                }
            } else if matches!(message.opcode,MOTION|SET_STATE|DESTROY_OBJECT)
                && let Some(event)=ObjectMessage::decode(&message,[0;2],[0x111,11],|id|peer.motion(id))? {
                if message.opcode==MOTION && event.identity()==host.monsters[0].identity(){motion=true;}
                // 30495原本两端独立结束；已自然注销时17的世界查找为空，仍按原无对象分支忽略。
                let ended=message.opcode==DESTROY_OBJECT && !peer.has_object(event.identity());
                let id=event.identity();assert!(peer.receive_object(11,event,&room.collision)? || ended,"rejected {} {id:?} at {now}",message.opcode);
            }
        }
        if phase==5 && now>5500 {break;}
    }
    assert_eq!(phase,5);assert_eq!((steel_count,explosions),(8,1));assert!(motion);assert!(max_height>600);
    assert_eq!(hold_end.unwrap()-hold_start.unwrap(),3000);assert_eq!(host.monsters[0].position()[2],0);assert_eq!(peer.monsters[0].position()[2],0);
    assert!(local.runtime.resources.outputs.iter().any(|o|matches!(o,crate::character::runtime_resources::ActionOutput::SoundResource(tag) if tag=="MATEO_DESTROY")));
    assert!(!matches!(host.monsters[0].state,State::Attack(_)));assert!(!matches!(peer.monsters[0].state,State::Attack(_)));
    Ok(())
}

/// 四类实际ANI攻击框进入Battle判交，分别验成功/STUCK的HP、命中反馈及原hit wav。
#[test]
fn noirpera_darksteel_native_player_contacts()->Result<()> {
    let (pvf,room,mut battle,_)=placement_fixture(7106,0,58)?;let (data,info)=steel_template(&pvf,&room,&battle,1053)?;
    for index in [30495,30496,30498,30499] {for right in [false,true] {for stuck in [false,true] {
        battle.effects.clear();battle.hits.clear();
        let mut p=actor(&pvf,11,[570,300,0])?;p.runtime.hp.value=1000000;p.runtime.attributes.set_base("[stuck resistance]",if stuck{100000}else{-100000})?;
        let mut m=Monster::spawn(data.clone(),info.clone(),[500,300,0],true,0)?;m.set_master(Some(11),0);m.next_attack=i32::MAX;
        let owner=m.identity();let stats=m.attack_values();let definition=Arc::new(crate::passive_object::ObjectDefinition::load(&pvf,index)?);
        m.objects.create_at_level(definition,[570.,300.,if index==30496{30.}else{0.}],right,0,0)?;
        let object=m.objects.instances.last_mut().unwrap();object.inherit_monster(&stats);object.set_monster_creator(owner);
        let first=object.animation.as_ref().unwrap().clip.frames.iter().position(|f|!f.attack_boxes.is_empty()).context("native object has no attack ANI frame")?;
        object.animation.as_mut().unwrap().seek_to_frame(first as i32,0)?;battle.monsters=vec![m];battle.install_control(11,None,0);
        let hp=p.runtime.hp.value;let mut contact=false;
        for now in (0..=600).step_by(10) {
            p.update(now,&Default::default(),Some(&room.collision))?;battle.update(&mut p,&room.collision,now,&[])?;
            if !battle.effects.is_empty(){contact=true;break;}
        }
        assert!(contact,"{index} {right} {stuck}");assert_eq!(p.runtime.hp.value==hp,stuck,"{index} {right}");
        if index!=30495 && !stuck {assert!(p.runtime.resources.outputs.iter().any(|o|matches!(o,crate::character::runtime_resources::ActionOutput::SoundResource(tag) if tag=="SSTAR_DMG")),"{index}");}
    }}}Ok(())
}

/// A9FDC0/A9FEB0的1152组真实输出覆盖取消、模式、地图消失和期限端点，业务端只提供地图读值。
#[test]
fn noirpera_darksteel_countdown_original_queries()->Result<()> {
    use crate::dungeon::countdown::{CNRDCountDown,CountDownContext};
    for row in evidence()?["countdown_queries"].as_array().unwrap() {
        let flag=|name:&str|row[name].as_bool().unwrap();
        let mut countdown=CNRDCountDown::default();if flag("cancelled"){countdown.cancel();}
        let c=CountDownContext{limit:flag("present").then(||row["limit"].as_i64().unwrap() as i32),special_mode:flag("special"),
            extra_limit:flag("extra").then_some(100),rules_flag:flag("rules_flag"),explicit_timer:flag("explicit")};
        let elapsed=(!flag("disappear")).then(||row["elapsed"].as_i64().unwrap() as i32);
        assert_eq!(countdown.limit(&c).unwrap_or(-1),row["selected"].as_i64().unwrap() as i32,"{row}");
        assert_eq!(countdown.expired(&c,elapsed),flag("expired"),"{row}");
    }Ok(())
}

/// 自身登记与移除分别派原+164/+168；七号不按怪物数量累计，后来新增才重新启用音乐。
#[test]
fn noirpera_darksteel_scene_registration_order()->Result<()> {
    let (pvf,room,mut battle,_)=placement_fixture(7106,0,58)?;let (data,info)=steel_template(&pvf,&room,&battle,1053)?;
    battle.monsters=vec![Monster::spawn(data.clone(),info.clone(),[321,230,0],true,0)?];
    assert!(battle.darksteel_music_active());battle.register_darksteel_scene();
    let mut second=Monster::spawn(data.clone(),info.clone(),[421,230,0],true,0)?;
    battle.register_darksteel_monster(&mut second);battle.monsters.push(second);
    assert!(battle.darksteel_music_active());assert!(!battle.countdown.cancelled());
    battle.remove_darksteel_scene();assert!(!battle.darksteel_music_active());assert!(battle.countdown.cancelled());
    battle.register_darksteel_scene();assert!(!battle.darksteel_music_active(),"存活的旧实例不重复登记七号");
    let mut third=Monster::spawn(data,info,[521,230,0],true,0)?;battle.register_darksteel_monster(&mut third);battle.monsters.push(third);
    assert!(battle.darksteel_music_active());assert!(battle.countdown.cancelled(),"新增不清除原CountDown取消位");
    battle.remove_darksteel_scene();assert!(!battle.darksteel_music_active());Ok(())
}
