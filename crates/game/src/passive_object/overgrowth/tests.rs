//! 植物原类、临时命中载荷和附加来源回归，使用正式 PVF 和固定 EXE 输出。
use super::*;
use crate::action::Kind as CandidateKind;

const SOURCE:Identity=[0x211,10000];
const OBJECT:Identity=[0xF000,67];

/// 测试受体保留完整身份及角色域，避免以创建席位替代原 +2C 类型门。
fn target(kind:CandidateKind)->NativeTarget {
    let id=if matches!(kind,CandidateKind::Monster(_)){[0x211,11]}else{[0x111,11]};
    NativeTarget {candidate:Candidate {key:if id[0]==0x211{Key::Monster(id)}else{Key::Character(id)},network:Some(id),kind,
        team:Some(0),position:[425,275,0],right:true,level:58,hp:Some(900),max:Some(1000),mp:None,
        alive:true,confused:false,master:None,ai_target:None,attack:None,velocity:None},
        state:0,height:80,sleeping:false,grabbable:true}
}

/// 共享正式工厂和控制权输入，来源队伍由 CNOvergrowth 候选继承。
fn world(definition:Arc<ObjectDefinition>,remote:bool,victim:NativeTarget)->Result<ObjectWorld> {
    let mut w=ObjectWorld::default();
    let source=Candidate {key:Key::Monster(SOURCE),network:Some(SOURCE),kind:CandidateKind::Monster(1052),team:Some(100),
        position:[321,230,0],..victim.candidate};
    w.install_native_scene(SOURCE,Arc::from([source,victim.candidate]));
    w.install_native_targets(Arc::from([victim]));w.remote=remote;
    w.stationary_with_binding(ObjectSpawn {definition,level:50,master:Some(Key::Monster(SOURCE))},[321,230,0],true,0,Some((OBJECT[0],Some(OBJECT[1]))))?;
    Ok(w)
}

/// 固定版本的原脚本和原函数输出只读共享，测试不能用当前实现重建预期。
fn resources()->Result<(Archive,serde_json::Value)> {
    Ok((Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?,
        serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-native.json"))?)?))
}

/// 原 288 组植物输入核对控制权、阶段、落地门、帧门和 905 的无扩展工厂参。
#[test]
fn noirpera_overgrowth_plants_original()->Result<()> {
    let (pvf,evidence)=resources()?;
    let definitions=[30520,30521].map(|i|ObjectDefinition::load(&pvf,i).map(Arc::new));
    let [flower,seed]=definitions;let flower=flower?;let seed=seed?;
    for row in evidence["original_overgrowth_plants"].as_array().context("missing plant oracle")? {
        let index=row["index"].as_u64().unwrap() as u32;
        let mut w=world(if index==30520{flower.clone()}else{seed.clone()},!row["controls"].as_bool().unwrap(),target(CandidateKind::Character(0)))?;
        let o=&mut w.instances[0];
        o.overgrowth.as_mut().unwrap().phase=row["phase"].as_i64().unwrap() as i32;
        if index==30520 {o.overgrowth.as_mut().unwrap().issued=row["phase"].as_i64().unwrap()!=0;}
        o.motion.position[2]=row["z"].as_i64().unwrap() as f32;
        o.animation.as_mut().unwrap().frame=usize::try_from(row["frame"].as_i64().unwrap()).ok();
        o.advance_overgrowth(0)?;
        let outputs=row["outputs"].as_array().unwrap();
        assert_eq!(o.dead,outputs.iter().any(|e|e["kind"]=="destroy"),"{row}");
        let summon=o.take_overgrowth_summon();
        let expected=outputs.iter().find(|e|e["kind"]=="summon");
        assert_eq!(summon.is_some(),expected.is_some(),"{row}");
        if let (Some(p),Some(e))=(summon,expected) {
            let a=e["args"].as_array().unwrap();let row=&p.monsters[0];
            assert_eq!(p.source,OBJECT);assert!(row.parameters.is_none());
            assert_eq!((row.index,p.team,row.level,row.position,row.direction,row.factory_argument),
                (a[0].as_u64().unwrap() as u16,a[1].as_u64().unwrap() as u16,a[2].as_u64().unwrap() as u8,
                 std::array::from_fn(|i|a[3+i].as_i64().unwrap() as i16),a[6].as_u64().unwrap() as u8,a[14].as_u64().unwrap() as u32),"{e}");
        }
        assert_eq!(o.received_state==Some(3),outputs.iter().any(|e|e["kind"]=="state"),"{row}");
    }
    Ok(())
}

/// 两个原生接触门在 STUCK、APC 和 MOB 上分别核对，Bug 的独立来源附加仅撤销自身。
#[test]
fn noirpera_overgrowth_contact_lifetime()->Result<()> {
    let (pvf,_)=resources()?;
    for index in [30525,30527] {
        let d=Arc::new(ObjectDefinition::load(&pvf,index)?);
        for kind in [CandidateKind::Character(0),CandidateKind::Apc,CandidateKind::Monster(409)] {
            for stuck in [false,true] {
                let victim=target(kind);let mut w=world(d.clone(),false,victim)?;
                let o=&mut w.instances[0];o.native_contact_target(victim,stuck,0)?;
                let expected=!matches!(kind,CandidateKind::Monster(_)) && (index==30525||!stuck);
                assert_eq!(o.overgrowth.as_ref().unwrap().target.is_some(),expected);
                let commands=o.take_native_target_commands();
                if !expected {assert!(commands.is_empty());continue}
                if index==30525 {
                    assert!(matches!(commands[0].action,NativeTargetAction::Position{position:[321,229,0],forced:true}));
                } else {
                    assert!(matches!(&commands[0].action,NativeTargetAction::NativeChange{changes,..} if changes.len()==2));
                    o.advance_overgrowth(2999)?;assert!(o.overgrowth.as_ref().unwrap().shots.is_empty());
                    o.advance_overgrowth(3000)?;assert_eq!(o.overgrowth.as_ref().unwrap().shots.len(),1);
                }
                o.destroy()?;o.remove_overgrowth();let releases=o.take_native_target_commands();
                assert_eq!(releases.len(),1);o.remove_overgrowth();assert!(o.take_native_target_commands().is_empty());
            }
        }
    }
    Ok(())
}

/// 原十八字节实参包含浮点截断、负坐标和短整数窄化；可选尾部只在整次临时命中返回后改变 ATK。
#[test]
fn noirpera_temporary_hit_data_and_tail()->Result<()> {
    let (pvf,evidence)=resources()?;
    for row in evidence["original_temporary_hit_data"].as_array().context("missing temporary oracle")? {
        let values=row["values"].as_array().unwrap().iter().map(|v|v.as_f64().unwrap() as f32).collect::<Vec<_>>();
        let data=CNTemporaryHitData {target:std::array::from_fn(|i|row["identity"][i].as_u64().unwrap() as u16),
            contact:crate::collision::CollisionBox{origin:values[..3].try_into()?,size:values[3..].try_into()?},reaction:row["flag"]==1};
        let expected=row["bytes"].as_str().unwrap().as_bytes().chunks_exact(2)
            .map(|v|u8::from_str_radix(std::str::from_utf8(v).unwrap(),16)).collect::<std::result::Result<Vec<_>,_>>()?;
        assert_eq!(data.encode().as_slice(),expected);
    }
    let definition=Arc::new(ObjectDefinition::load(&pvf,48037)?);let victim=target(CandidateKind::Character(0));
    for remote in [false,true] {
        let mut w=world(definition.clone(),remote,victim)?;
        let o=&mut w.instances[0];let initial=o.attack.as_ref().unwrap().clone();
        let mut data=CNTemporaryHitData{target:[0x111,11],contact:crate::collision::CollisionBox{origin:[425.,275.,0.],size:[0.;3]},reaction:true}.encode().to_vec();
        data.push(1);data.extend_from_slice(&(-12i16).to_le_bytes());data.extend_from_slice(&175.5f32.to_le_bytes());
        data.push(9);data.extend_from_slice(&80.5f32.to_le_bytes());data.extend_from_slice(&42.9f32.to_le_bytes());data.extend_from_slice(&4000i32.to_le_bytes());
        data.extend_from_slice(&[1i32,2].into_iter().flat_map(i32::to_le_bytes).collect::<Vec<_>>());data.push(3);data.extend_from_slice(&4i32.to_le_bytes());
        o.apply_creation_data(&data)?;
        assert_eq!(o.attack.as_ref().unwrap().damage_bonus,if remote{-12}else{initial.damage_bonus});
        o.finish_temporary_contact();let attack=o.attack.as_ref().unwrap();
        assert_eq!((attack.damage,attack.damage_bonus,attack.damage_rate_percent),(50.,-12,175.5));
        assert_eq!((attack.active_status[0].level,attack.active_status[0].duration),(42,4000));
        assert_eq!(attack.active_status[0].parameters,[1,2,3,4]);
    }
    Ok(())
}
