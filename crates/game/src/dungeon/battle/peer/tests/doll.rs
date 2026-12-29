//! 舒露露按完整角色投掷、普通召唤工厂、原生范围附加及退场收发验证。
use super::*;
use crate::{action::Key,character::{StateRequest,state::CharacterState}};
use dnf_protocol::peer::{ParticleMovement,PassiveObjectPacket,SummonPacket,CREATE_PASSIVE_OBJECT,SUMMON_MONSTER,DESTROY_OBJECT};

/// 固定原执行快照与本次参数分开读取，期待值不从 Rust 实现反推。
fn evidence()->Result<serde_json::Value> {Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-native.json"))?)?)}

/// 普通同类组按来源等级比较，等值保留原来源，未到扫描时不能提前抢占。
#[test]
fn noirpera_mage_doll_source_priority()->Result<()> {
    use crate::character::equipment_effects::{SourceAuraGroup,SourceAuraGroups};
    let make=|id,level,scanned|SourceAuraGroup{source:Key::Monster([0x211,id]),target:Key::Character([0x111,11]),category:15,level,
        changes:vec![],provocation:false,scanned};
    for row in evidence()?["doll_aura_priority"].as_array().unwrap().iter().filter(|r|r["present"]==true) {
        let old=row["old_level"].as_i64().unwrap() as i32;let new=row["new_level"].as_i64().unwrap() as i32;
        let mut groups=SourceAuraGroups::default();assert_eq!(groups.reconcile(vec![make(1,old,true)]).len(),1);
        let changes=groups.reconcile(vec![make(1,old,false),make(2,new,true)]);
        assert_eq!(changes.is_empty(),row["keep"].as_bool().unwrap(),"{row}");
        if !changes.is_empty() {assert!(!changes[0].enter);assert!(changes[1].enter);}
    }
    let mut groups=SourceAuraGroups::default();groups.reconcile(vec![make(1,10,true)]);
    assert_eq!(groups.reconcile(vec![make(2,20,false)]).len(),1);
    assert_eq!(groups.reconcile(vec![make(2,20,true)]).len(),1);
    assert_eq!(groups.reconcile(vec![]).len(),1);assert!(groups.reconcile(vec![]).is_empty());
    for row in evidence()?["doll_aura_defense"].as_array().unwrap() {
        let change=provocation_doll::defense_change(row["defense"].as_i64().unwrap() as i32,row["scale"].as_f64().unwrap() as f32);
        assert_eq!(change.value,row["outputs"][0]["value"].as_f64().unwrap() as f32,"{row}");
    }
    Ok(())
}

/// 范围真正写入怪物公共魔防，普通怪物依次换目标/视野/模式，离开只撤本来源并把视野写一。
#[test]
fn noirpera_mage_doll_aura_lifecycle()->Result<()> {
    let (pvf,room,mut battle,_,mut player,other)=fixture()?;let maps=MapCatalog::load(&pvf)?;let paths=Doc::paths(&pvf)?;
    for (index,uid,team,x) in [(60010,100,100,400),(409,101,0,440)] {
        let info=MapMonster{prefix:0,list_index:0,monster_unique_id:uid,monster_index:index,monster_level:40,monster_type:0,is_box_monster:0,box_index:0};
        let data=Arc::new(Template::load(&pvf,&paths,&info,&maps.monster_tables,&maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
        let mut m=Monster::spawn(data,info,[x,230,0],team!=0,0)?;m.team=team;
        if index==60010 {m.install_native_factory_argument(3,0);let a=&mut battle.apcs[0].player;m.initialize_doll(&a.runtime,&mut a.skill_environment.modifier,0)?;}
        battle.monsters.push(m);
    }
    let original=battle.monsters[1].defense_values().defense[1];let source=Key::Monster(battle.monsters[0].identity());
    // 5D8AC7 先挂 0Fh 类别再检查怪物域，玩家同样收到魔防属性，但没有单独期限。
    player.runtime.physics.axes[0].position=440.;
    player.runtime.physics.axes[1].position=230.;
    let status = |p:&PlayerCharacter,now| p.runtime.appendages.status_changes(now)
        .map(|(v,left)|(v.kind,v.value,left)).collect::<Vec<_>>();
    battle.install_native_targets(&mut player,&[&other])?;battle.advance_doll_auras(&mut player,&[&other],&room.collision,0)?;
    assert_eq!(battle.monsters[1].defense_values().defense[1],original-384);
    assert_eq!(status(&player,0),[(32,-384.,None)]);
    assert_eq!(battle.monsters[1].control.target,Some(source));assert_eq!(battle.monsters[1].sight,None);
    assert_eq!(battle.monsters[1].native_ai_mode.mode,9);
    let old_position=battle.monsters[1].position();battle.monsters[1].position[0]+=1000.;
    player.runtime.physics.axes[0].position+=1000.;
    battle.install_native_targets(&mut player,&[&other])?;battle.advance_doll_auras(&mut player,&[&other],&room.collision,249)?;
    assert_eq!(battle.monsters[1].defense_values().defense[1],original-384);
    assert_eq!(status(&player,249),[(32,-384.,None)]);
    battle.advance_doll_auras(&mut player,&[&other],&room.collision,250)?;
    assert!(status(&player,250).is_empty());
    assert_eq!(battle.monsters[1].defense_values().defense[1],original);assert_eq!(battle.monsters[1].sight,Some(1));
    assert_eq!(battle.monsters[1].control.target,Some(source));
    battle.monsters[1].position=old_position.map(|v|v as f32);
    player.runtime.physics.axes[0].position=440.;
    battle.install_native_targets(&mut player,&[&other])?;battle.advance_doll_auras(&mut player,&[&other],&room.collision,500)?;
    assert_eq!(battle.monsters[1].defense_values().defense[1],original-384);
    assert_eq!(status(&player,500),[(32,-384.,None)]);
    battle.monsters[0].hp=0;battle.advance_doll_auras(&mut player,&[&other],&room.collision,501)?;
    assert!(status(&player,501).is_empty());
    assert_eq!(battle.monsters[1].defense_values().defense[1],original);assert_eq!(battle.monsters[1].sight,Some(1));
    Ok(())
}

/// 原三个等级行、普通覆盖层和三种伤害来源逐个通过真实60010模板与实例接口。
#[test]
fn noirpera_mage_doll_native_parameters()->Result<()> {
    let (pvf,room,battle,_)=placement_fixture(7106,0,58)?;let maps=MapCatalog::load(&pvf)?;
    let info=MapMonster{monster_index:60010,monster_level:40,..battle.monsters[0].info.clone()};
    let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,&maps.monster_resources,
        Origin::Map(room.monster_difficulty,0))?);
    let mut source=PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],4,0,55,1)?;
    for row in evidence()?["doll_monster_init"].as_array().unwrap() {
        let level=row["level"].as_u64().unwrap() as u8;source.install_skills(&pvf,&[[43,level]])?;
        let mut m=Monster::spawn(data.clone(),info.clone(),[400,230,0],true,0)?;
        assert!(m.install_native_factory_argument(3,0));
        m.initialize_doll(&source.runtime,&mut source.skill_environment.modifier,0)?;
        assert_eq!(m.doll_parameters(),Some([row["lifetime"].as_i64().unwrap() as i32,row["radius"].as_i64().unwrap() as i32,row["defense"].as_i64().unwrap() as i32]));
        assert_eq!(m.native_appendage_layers().count(),4);assert_eq!(m.native.sounds,["SHU_APPEAR"]);
        for feedback in evidence()?["doll_feedback"].as_array().unwrap() {
            m.native.sounds.clear();let attack=AttackInfo{weapon_damage_apply:feedback["weapon"].as_bool().unwrap(),damage:feedback["damage"].as_f64().unwrap() as f32,
                absolute_damage:feedback["absolute"].as_i64().unwrap() as i32,..Default::default()};
            m.doll_hit(&attack,feedback["stuck"].as_bool().unwrap());
            let expected=feedback["outputs"].as_array().unwrap().iter().filter_map(|v|v.as_str().filter(|s|*s!="base")).collect::<Vec<_>>();
            assert_eq!(m.native.sounds,expected,"{feedback}");
        }
        let target=Key::Monster([0x211,5]);m.assign_ai_target(Some(target),5,false);
        m.advance_doll(false,false,20000)?;assert!(m.hp>0);
    }
    Ok(())
}

/// 15603原AIC已学43且未禁止23017；测试只指定一次施放，不更改其真实KEY与来源限制表。
fn fixture()->Result<(Archive,Room,Battle,Battle,PlayerCharacter,PlayerCharacter)> {
    use crate::{ai_character::{Controller,Scripts},character::equipment::EquipmentRules};
    let (pvf,room,mut host,party)=placement_fixture(7106,0,60)?;
    let mut peer=Battle::load(&pvf,&MapCatalog::load(&pvf)?,&room,false,0)?;
    let catalog=dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;let rules=EquipmentRules::load(&pvf)?;
    let values=dnf_pvf::monster::ai::OperatingValues::load(&pvf)?;
    let scripts=Arc::new(Scripts::load(&pvf,&values,"aicharacter/_weresist/magician/ghoul/body.aic",0)?);
    for b in [&mut host,&mut peer] {
        b.monsters.clear();b.apcs.clear();
        b.apcs.push(Apc::from_scripts(&pvf,&catalog,&rules,scripts.clone(),MapMonster{prefix:0,list_index:0,monster_unique_id:10000,
            monster_index:15603,monster_level:55,monster_type:5,is_box_monster:0,box_index:0},[321,230,0],100,0)?);
        b.apcs[0].ai=Controller::new(scripts.clone(),0);
    }
    host.install_control(11,Some(party.clone()),0);peer.install_control(22,Some(party),0);
    let mut player=actor(&pvf,11,[521,130,0])?;let mut other=actor(&pvf,22,[900,330,0])?;
    host.install_native_targets(&mut player,&[&other])?;peer.install_native_targets(&mut other,&[&player])?;
    Ok((pvf,room,host,peer,player,other))
}

/// 正式投掷15→角色来源16→父17，两席共享60010工厂；重复16和换UID重放均被每实例声明挡住。
#[test]
fn noirpera_mage_doll_summon_peer()->Result<()> {
    for right in [false,true] {
        let (pvf,room,mut host,mut peer,mut player,other)=fixture()?;
        host.apcs[0].player.runtime.resources.facing=if right{crate::character::movement::MovementDirection::Right}else{crate::character::movement::MovementDirection::Left};
        let actor=&mut host.apcs[0].player;
        actor.receive_state(&StateRequest{state:CharacterState::Casting,arguments:crate::character::casting::Casting::arguments(43,0,500,0).to_vec(),priority:1,sent:true})?;
        actor.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![1,0],priority:1,sent:true})?;
        let mut initial=vec![];actor.objects.publish_creations(0,&mut initial)?;
        assert_eq!(initial.len(),1);
        let packet=PassiveObjectPacket::<ParticleMovement>::decode_particle(&initial[0].body)?;assert_eq!(packet.index,23017);assert_eq!(packet.data,[3]);
        assert!(peer.receive_apc_object(&pvf,11,0,Some(&packet),None)?);
        let mut created=None;let mut sequence=Vec::new();
        for now in (1..2002).step_by(10) {
            host.apcs[0].player.update(now,&Default::default(),Some(&room.collision))?;
            host.create_apc_objects(&pvf,&room.collision,&mut player,&[&other],now)?;
            let mut messages=Vec::new();host.collect_peer([0x111,11],[0;2],now,&mut messages)?;
            for message in messages {
                if message.opcode==SUMMON_MONSTER {
                    let packet=SummonPacket::decode_body(&message.body)?;let row=&packet.monsters[0];
                    assert_eq!(packet.source,host.apcs[0].identity());assert_eq!(row.index,60010);assert_eq!(row.factory_argument,3);
                    assert_eq!(peer.receive_apc_summon(&pvf,&room.collision,&player,&packet,now)?,Some(true));
                    assert_eq!(peer.receive_apc_summon(&pvf,&room.collision,&player,&packet,now)?,Some(false));
                    let mut changed=packet.clone();changed.monsters[0].identity[1]^=123;
                    assert_eq!(peer.receive_apc_summon(&pvf,&room.collision,&player,&changed,now)?,Some(false));
                    created=Some(row.identity);sequence.push(SUMMON_MONSTER);
                } else if message.opcode==DESTROY_OBJECT {
                    let p=ObjectMessage::decode(&message,[0;2],[0x111,11],|id|peer.motion(id))?.unwrap();
                    let _=peer.receive_object(11,p,&room.collision)?;sequence.push(DESTROY_OBJECT);
                } else if message.opcode==CREATE_PASSIVE_OBJECT {anyhow::bail!("unexpected second doll producer");}
            }
            if created.is_some(){break;}
        }
        let id=created.context("doll never reached native monster factory")?;
        assert_eq!(sequence,[SUMMON_MONSTER,DESTROY_OBJECT]);
        for b in [&host,&peer] {let m=b.monsters.iter().find(|m|m.identity()==id).unwrap();assert_eq!(m.team(),100);assert_eq!(m.source(),Some(b.apcs[0].identity()));assert_eq!(m.native_appendage_layers().count(),4);}
    }
    Ok(())
}
