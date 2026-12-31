//! 原函数数值与公共命中临时字段的回归，实际技能生产者另由CNMage回放覆盖。
#[path = "tests/jol_test.rs"]
mod jol;
#[path = "tests/projectiles_test.rs"]
mod projectiles;
#[path = "tests/dark_test.rs"]
mod dark;
use super::*;

/// 固定原映像的期待值不由当前Rust公式重建，原PVF负责工厂和技能等级列。
fn resources()->Result<(Archive,serde_json::Value)> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok((crate::test_archive()?,
        serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/noirpera-mage-objects.json"))?)?))
}

/// 原18组蓄力样本同时检查伤害、缩放和ETC0层1；同份数据在远端不再次抽样。
#[test]
fn noirpera_apc_fluorescent_parameters()->Result<()> {
    let (pvf,evidence)=resources()?;
    let mut player=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
    let definition=Arc::new(ObjectDefinition::load(&pvf,23010)?);
    for row in evidence["fluorescent_parameters"].as_array().context("missing fluorescent oracle")? {
        let rank=row["rank"].as_i64().unwrap() as i32;
        player.install_skills(&pvf,&[[17,rank as u8]])?;
        for remote in [false,true] {
            let mut w=ObjectWorld::default();w.remote=remote;
            w.create_at_level(definition.clone(),[321.,230.,60.],true,0,rank)?;
            let object=&mut w.instances[0];
            object.install_mage_parameters(&player.runtime,&mut player.skill_environment.modifier,&(row["fraction"].as_u64().unwrap() as u16).to_le_bytes())?;
            let attack=object.attack.as_ref().unwrap();
            assert_eq!(attack.damage_bonus,row["bonus"].as_i64().unwrap() as i32,"{row}");
            assert_eq!(attack.damage,row["fixed"].as_f64().unwrap() as f32,"{row}");
            let scale=row["scales"][0].as_f64().unwrap() as f32;
            assert!((object.body_scale()-scale).abs()<0.000001,"scale {} expected {scale}, {row}",object.body_scale());
            assert_eq!(object.attached.len(),1);assert_eq!(object.attached[0].layer,1);
            assert_eq!(object.attached[0].scale,object.body_scale());
            let original=attack.damage_reaction;
            use crate::combat::{
                hit_receive::AttackModifierPhase::{Before, After},
                target_kind::{HitTarget, ObjectFlags},
            };
            // 保留原始三项断言，并验证同样的前后回调可用于怪物和角色，均不读取飓风的破招参数。
            for (target, expected) in [
                (HitTarget::Monster(&[]), original),
                (HitTarget::Monster(&[18]), 0),
                (HitTarget::Character(ObjectFlags::CHARACTER), 0),
            ] {
                object.contact_modifiers(Before, target, |_| panic!("不应查询破招"));
                assert_eq!(object.attack.as_ref().unwrap().damage_reaction, expected);
                object.contact_modifiers(After, target, |_| panic!("不应查询破招"));
                assert_eq!(object.attack.as_ref().unwrap().damage_reaction, original);
            }
        }
    }
    Ok(())
}

/// 完整72DA60的480组输出覆盖四元素、未学门与五类[skill class]，装备修正仍交公共链。
#[test]
fn noirpera_apc_mage_element_masteries()->Result<()> {
    let (pvf,evidence)=resources()?;
    let mut player=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
    for row in evidence["element_masteries"].as_array().context("missing mastery oracle")? {
        let group=row["group"].as_u64().unwrap() as usize;
        let rank=row["rank"].as_u64().unwrap() as u8;
        let learned=row["learned"].as_u64().unwrap() as u8;
        player.install_skills(&pvf,&[[17,learned],[61+group as u8,rank]])?;
        player.runtime.skills.skills.get_mut(&17).unwrap().data.skill_class=Some(row["skill_class"].as_u64().unwrap() as u8);
        let result=crate::skill::SkillSource{skills:&player.runtime.skills,modifier:&mut player.skill_environment.modifier}
            .element_mastery(group,17,row["bonus"].as_i64().unwrap() as i32);
        assert_eq!(result,row["result"].as_i64().unwrap() as i32,"{row}");
    }
    Ok(())
}

/// 完整68EFD0原输出核对范围、伤害和浮空力；预告结束后只生成原四附层、两独立图形及两份PTL。
#[test]
fn noirpera_apc_flamestrike_parameters_and_lifecycle()->Result<()> {
    let (pvf,evidence)=resources()?;
    let mut player=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
    let definition=Arc::new(ObjectDefinition::load(&pvf,23023)?);
    for row in evidence["flame_parameters"].as_array().context("missing FlameStrike oracle")? {
        if !row["present"].as_bool().unwrap() || row["rank"]==0 {continue;}
        let rank=row["rank"].as_u64().unwrap() as u8;player.install_skills(&pvf,&[[57,rank]])?;
        for right in [false,true] {for remote in [false,true] {
            let mut w=ObjectWorld::default();w.remote=remote;
            w.stationary_with_binding(ObjectSpawn{definition:definition.clone(),level:rank.into(),master:None},[321,230,0],right,0,Some((0xF000,Some(67))))?;
            let object=&mut w.instances[0];
            object.install_mage_parameters(&player.runtime,&mut player.skill_environment.modifier,&[])?;
            let attack=object.attack.as_ref().unwrap();
            assert_eq!(attack.damage_bonus,row["bonus"].as_i64().unwrap() as i32,"{row}");
            assert_eq!(attack.lift_up,row["lift"].as_i64().unwrap() as i32,"{row}");
            assert_eq!(object.body_scale(),row["scales"][0].as_f64().unwrap() as f32,"{row}");
            assert!(object.animation.is_none());assert_eq!(object.attached.len(),2);
            assert!(object.attached.iter().all(|a|a.ground && a.scale==object.body_scale()));
            let mut erupted=false;
            for now in (1..2501).step_by(10) {
                w.advance(now,[321,230,0],true)?;
                if let Some(object)=w.instances.first()
                    && object.animation_path().ends_with("/blast-normal.ani") {
                    erupted=true;assert_eq!(object.attached.len(),3);
                    assert_eq!(object.attached.iter().find(|a|a.layer==10).unwrap().scale,object.body_scale());
                    assert_eq!(object.motion_emitters.len(),2);
                    assert_eq!(w.effects.len(),2);
                    for fx in &w.effects {
                        assert!(fx.independent);assert_eq!(fx.animation.flip_type,Some(2));
                        assert!(fx.reference.is_some_and(|r|r.object==GraphicObject::Network([0xF000,67]) && r.before));
                    }
                    break;
                }
            }
            assert!(erupted);
            w.advance(3501,[321,230,0],true)?;assert!(w.instances.is_empty());
            let sounds=w.outputs.iter().filter_map(|(_,_,_,c)|if let Command::Sound(s)=c {Some(s.as_str())}else{None}).collect::<Vec<_>>();
            assert!(sounds.contains(&"FLAMES_FIRECIRCLE"));assert!(sounds.contains(&"FLAMES_EXPLOSION"));
        }}
    }
    Ok(())
}

/// 原36组完整入口检查主/子伤害及差异化缩放，三个原PTL的区域由真实原循环输出验收。
#[test]
fn noirpera_apc_halloween_parameters()->Result<()> {
    let (pvf,evidence)=resources()?;
    let mut player=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
    for row in evidence["halloween_parameters"].as_array().context("missing Halloween oracle")? {
        let rank=row["rank"].as_u64().unwrap() as u8;player.install_skills(&pvf,&[[27,rank]])?;
        let sub=row["sub"].as_bool().unwrap();let mut w=ObjectWorld::default();
        w.create_at_level(ObjectDefinition::load(&pvf,if sub {23014}else{23013})?.into(),[321.,230.,80.],true,0,rank.into())?;
        let object=&mut w.instances[0];object.attack.as_mut().unwrap().damage_bonus=row["initial_bonus"].as_i64().unwrap() as i32;
        object.install_mage_parameters(&player.runtime,&mut player.skill_environment.modifier,&(row["fraction"].as_u64().unwrap() as u16).to_le_bytes())?;
        assert_eq!(object.attack.as_ref().unwrap().damage_bonus,row["bonus"].as_i64().unwrap() as i32,"{row}");
        let scale=row["scale"].as_f64().unwrap() as f32;
        assert_eq!(object.mage_halloween.as_ref().unwrap().scale,scale,"{row}");
        if sub {
            assert_eq!(object.body_scale(),1.);assert!(object.attached.is_empty());assert_eq!(object.motion_emitters.len(),3);
            for (i,stream) in object.motion_emitters.iter_mut().enumerate() {
                assert_eq!(stream.scale,scale);
                assert_eq!(serde_json::json!(Arc::make_mut(&mut stream.source).parameters().area[..2]),row["areas"][i],"{row}");
            }
        }else {
            assert_eq!(object.body_scale(),scale);assert_eq!(object.attached.len(),2);
            assert!(object.attached.iter().all(|a|a.scale==scale));assert_eq!(object.motion_emitters.len(),1);
            assert_eq!(object.motion_emitters[0].start,-500);
        }
    }
    Ok(())
}

/// 原68DC20的十二份真实载荷逐字段解析，石化只安装一次且保留原第一个空槽。
#[test]
fn noirpera_enhanced_parameters()->Result<()> {
    let (pvf,evidence)=resources()?;
    let mut source=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[321.,230.,0.],0,0,60,1)?;
    for row in evidence["enhanced_parameters"].as_array().unwrap() {
        let text=row["data"].as_str().unwrap();let data=(0..text.len()).step_by(2).map(|i|u8::from_str_radix(&text[i..i+2],16)).collect::<Result<Vec<_>,_>>()?;
        let p=super::enhanced::EnhancedParameters::read(&data)?;
        assert_eq!(serde_json::json!([p.percent,p.fixed,p.maximum]),row["primary"]);
        assert_eq!(serde_json::json!(p.limits),row["limits"]);assert_eq!(serde_json::json!(p.percentages),row["percentages"]);
        let mut w=ObjectWorld::default();w.create_at_level(ObjectDefinition::load(&pvf,23043)?.into(),[321.,230.,60.],true,0,row["grade"].as_i64().unwrap() as i32)?;
        let o=&mut w.instances[0];o.install_mage_parameters(&source.runtime,&mut source.skill_environment.modifier,&data)?;
        let attack=o.attack.as_ref().unwrap();
        for (i,slot) in attack.active_status.iter().enumerate() {
            assert_eq!(slot.status,row["status"][i]["kind"].as_i64().unwrap() as i32);
            if slot.status!=18 {
                assert_eq!(slot.probability,row["status"][i]["probability"].as_f64().unwrap() as f32);
                assert_eq!(slot.level,row["status"][i]["level"].as_i64().unwrap() as i32);
                assert_eq!(slot.duration,row["status"][i]["duration"].as_i64().unwrap() as i32);
                assert_eq!(serde_json::json!(slot.parameters),row["parameters"]);
            }
        }
    }
    Ok(())
}

/// 完整状态三的24组原输出核对每跳衰减、整数固定值归一化及三轴距离时长。
#[test]
fn noirpera_enhanced_flight_numbers()->Result<()> {
    let (_,evidence)=resources()?;
    for row in evidence["enhanced_flight_state"].as_array().unwrap() {
        let mut data=vec![];data.extend((row["percent"].as_u64().unwrap() as u16).to_le_bytes());data.extend((row["fixed"].as_u64().unwrap() as u32).to_le_bytes());data.push(10);
        data.extend([0;12]);for rate in [100_u16,50,45,40,35,30,25,20,15,10]{data.extend(rate.to_le_bytes());}
        let p=super::enhanced::EnhancedParameters::read(&data)?;
        let attack=p.attack(row["count"].as_i64().unwrap() as i32,&AttackInfo::default())?;
        assert_eq!(attack.damage_bonus,row["bonus"].as_i64().unwrap() as i32,"{row}");
        assert_eq!(attack.damage.to_bits(),row["damage_bits"].as_u64().unwrap() as u32,"{row}");
        let target=std::array::from_fn(|i|row["destination"][i].as_i64().unwrap() as i32);
        assert_eq!(super::enhanced::duration([300,230,60],target,3000)?,row["duration"].as_i64().unwrap() as i32,"{row}");
    }
    Ok(())
}

/// 原75组完整方向入口核对五槽、X零门及主体与两附层共用的残余角。
#[test]
fn noirpera_enhanced_head_directions()->Result<()> {
    let (_,evidence)=resources()?;
    for row in evidence["enhanced_head_directions"].as_array().unwrap() {
        let goal=std::array::from_fn(|i|row["delta"][i].as_i64().unwrap() as i32);
        let (right,slot,rotation)=super::enhanced::head_direction([0;3],goal);
        assert_eq!(right,row["right"].as_bool().unwrap(),"{row}");assert_eq!(slot,row["heading"].as_u64().unwrap() as usize,"{row}");
        assert!((rotation-row["angles"][0].as_f64().unwrap() as f32).abs()<0.000001,"{row}");
    }
    Ok(())
}

/// 原首次选择的20组独立资格上下文同时覆盖矩形四边、身高上限、同分首个及敌我/受击/活动/死亡门。
#[test]
fn noirpera_enhanced_first_targets()->Result<()> {
    let (pvf,evidence)=resources()?;let mut source=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[300.,230.,0.],0,0,60,1)?;
    let text=evidence["enhanced_parameters"][0]["data"].as_str().unwrap();
    let data=(0..text.len()).step_by(2).map(|i|u8::from_str_radix(&text[i..i+2],16)).collect::<Result<Vec<_>,_>>()?;
    for row in evidence["enhanced_first_targets"].as_array().unwrap() {
        let mut w=ObjectWorld::default();w.create_at_level(ObjectDefinition::load(&pvf,23043)?.into(),[300.,230.,60.],row["right"].as_bool().unwrap(),0,1)?;
        let o=&mut w.instances[0];o.install_mage_parameters(&source.runtime,&mut source.skill_environment.modifier,&data)?;
        o.team=Some(100);let mut targets=vec![];let mut holds=vec![];
        for (i,raw) in row["targets"].as_array().unwrap().iter().enumerate() {
            let id=[0x111,10+i as u16];let active=raw[5]==1;let alive=raw[6]==0;
            let c=Candidate{key:Key::Character(id),network:Some(id),kind:if active {Kind::Character(i as u8)}else {Kind::Passive(1)},
                team:Some(if raw[3]==1 {0}else{100}),position:std::array::from_fn(|n|raw[n].as_i64().unwrap() as i32),right:true,
                level:60,hp:Some(if alive{100}else{0}),max:Some(100),mp:None,alive,confused:false,master:None,ai_target:None,attack:None,velocity:None};
            targets.push(NativeTarget{candidate:c,state:0,height:80,sleeping:false,grabbable:true});
            holds.push(HoldTarget{key:c.key,height:80,hittable:raw[4]==1,grabbable:true,grabbable_without_flag:true});
        }
        o.scene=targets.iter().map(|t|t.candidate).collect();o.native_targets=targets.into();o.hold_targets=holds.into();
        let selected=o.enhanced_first_target().map(|t|t.candidate.network.unwrap()[1]-10);
        assert_eq!(selected,row["selected"].as_u64().map(|v|v as u16),"{row}");
    }
    Ok(())
}

/// 原+A4只在状态三使用起点与目标Y较大值，实际插值位置不能取代原排序参考。
#[test]
fn noirpera_enhanced_native_depth()->Result<()> {
    let (pvf,evidence)=resources()?;let mut source=crate::jobs::player::PlayerCharacter::load_job(&pvf,3,[300.,230.,0.],0,0,60,1)?;
    let text=evidence["enhanced_parameters"][0]["data"].as_str().unwrap();
    let data=(0..text.len()).step_by(2).map(|i|u8::from_str_radix(&text[i..i+2],16)).collect::<Result<Vec<_>,_>>()?;
    for row in evidence["enhanced_depths"].as_array().unwrap().iter().filter(|r|r["phase"]==3) {
        let y=row["origin"].as_i64().unwrap() as i32;let goal=row["goal"].as_i64().unwrap() as i32;
        let mut world=ObjectWorld::default();world.create_at_level(ObjectDefinition::load(&pvf,23043)?.into(),[300.,y as f32,60.],true,0,1)?;
        let object=&mut world.instances[0];object.install_mage_parameters(&source.runtime,&mut source.skill_environment.modifier,&data)?;
        object.enhanced_state(3,&[500,goal,60],1)?;object.motion.position[1]=999.;
        assert_eq!(object.drawing_y(),row["value"].as_i64().unwrap() as i32,"{row}");
    }
    Ok(())
}
