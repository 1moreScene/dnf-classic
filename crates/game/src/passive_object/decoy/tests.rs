//! 替身草人的原48组门与真实13→0E→17公共回调，不从技能名推定拾取行为。
use super::*;
use crate::{action::{Candidate,Key,Kind},jobs::player::PlayerCharacter,character::active_status::ActiveStatus};
use dnf_protocol::peer::{HitPacket,DESTROY_OBJECT};

/// 同版EXE每组完整受体回调由原脚本重新捕获。
fn evidence()->Result<serde_json::Value>{Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-native.json"))?)?)}
/// 队伍来自世界活动对象，角色控制权与物件控制权分别保存。
fn candidate(id:[u16;2],team:i32)->Candidate {Candidate{key:Key::Character(id),network:Some(id),kind:Kind::Character(3),team:Some(team),position:[321,230,0],right:true,level:60,hp:Some(100),max:Some(100),mp:Some(100),alive:true,confused:false,master:None,ai_target:None,attack:None,velocity:None}}
/// 正式工厂只按原构造等级读技能三的四列，普通物理与暂停帧不转换为PTL。
#[test]
fn noirpera_mage_decoy_parameters()->Result<()> {
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut source=PlayerCharacter::load_job(&a,3,[321.,230.,0.],4,0,60,1)?;source.install_skills(&a,&[[3,20]])?;
    let definition=Arc::new(ObjectDefinition::load(&a,23001)?);
    for row in evidence()?["decoy_contact"].as_array().unwrap().iter().filter(|v|v["controls"]==true && v["character"]==true && v["same_team"]==true && v["stuck"]==false) {
        let rank=row["level"].as_i64().unwrap() as i32;let mut world=ObjectWorld::default();
        world.create_at_level(definition.clone(),[321.,230.,50.],true,0,rank)?;let o=&mut world.instances[0];o.install_mage_parameters(&source.runtime,&mut source.skill_environment.modifier,&[])?;
        assert!(o.particle.is_none());assert_eq!(o.motion.velocity[2],200.);assert_eq!(o.z_acceleration,Some(-800));assert!(o.animation.as_ref().unwrap().is_paused());
        assert!((0..3).contains(&o.animation.as_ref().unwrap().frame.unwrap()));
        let expected=&row["outputs"];let s=&o.decoy.as_ref().unwrap().slot;
        assert_eq!(s.status,expected[1]["status"].as_i64().unwrap() as i32);assert_eq!(s.level,expected[1]["level"].as_i64().unwrap() as i32);
        assert_eq!(s.probability,expected[1]["probability"].as_f64().unwrap() as f32);assert_eq!(s.duration,expected[0]["duration"].as_i64().unwrap() as i32);
        assert_eq!(serde_json::to_value(&s.parameters)?,expected[0]["parameters"]);
    }Ok(())
}
/// 两控制席分别处理同一13，只有受体控制端申请Haste并发强制17；来源端必须先有这位受体的命中记录。
#[test]
fn noirpera_mage_decoy_party_contact()->Result<()> {
    use crate::combat::{character_hit::receive_party_hit,damage::DamageRules};
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;let rules=DamageRules::load(&a)?;
    let definition=Arc::new(ObjectDefinition::load(&a,23001)?);let source_id=[0x111,11];let target_id=[0x111,22];
    for stuck in [false,true] {for team in [100,101] {for controls in [false,true] {
        let mut source=PlayerCharacter::load_job(&a,3,[321.,230.,0.],4,0,60,1)?;source.runtime.network_identity=Some(source_id);source.install_skills(&a,&[[3,10]])?;
        let mut target=PlayerCharacter::load_job(&a,0,[321.,230.,0.],0,0,60,1)?;target.runtime.network_identity=Some(target_id);target.runtime.controlling=controls;
        let mut world=ObjectWorld::default();world.remote=controls;
        world.install_scene(source_id,controls,Arc::from([candidate(source_id,100),candidate(target_id,team)]));
        let id=world.stationary_with_binding(ObjectSpawn{definition:definition.clone(),level:10,master:Some(Key::Character(source_id))},[321,230,50],true,0,Some((0xF000,Some(67))))?;
        let mut object=world.instances.pop().unwrap();assert_eq!(object.id,id);object.install_mage_parameters(&source.runtime,&mut source.skill_environment.modifier,&[])?;
        let packet=HitPacket{attacker:[0xF000,67],target:target_id,contact_x_bits:310_f32.to_bits(),contact_remaining:[230,40,20,5,25],stuck,random_seed:123};
        let hp=target.runtime.hp.value;let result=receive_party_hit(&packet,&mut source,&mut target,&rules,Some(&mut object))?;assert!(result.received);assert_eq!(target.runtime.hp.value,hp);
        assert_eq!(target.runtime.has_active_status(ActiveStatus::Haste),controls&&team==100);
        let messages=target.objects.take_messages();assert_eq!(messages.iter().filter(|m|m.opcode==DESTROY_OBJECT).count(),usize::from(controls&&team==100));
        if !controls&&team==100 {
            assert!(!object.dead);world.instances.push(object);
            assert!(!world.receive_interception([0xF000,67],[0x111,99])?);
            assert!(world.receive_interception([0xF000,67],target_id)?);
            assert!(!world.receive_interception([0xF000,67],target_id)?);
        }else {assert_eq!(object.dead,controls&&team==100);}
    }}}Ok(())
}
