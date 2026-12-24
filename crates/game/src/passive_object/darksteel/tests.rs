//! 原生钢片HP提交及黑云双计时器、预警后继与回收。
use super::*;
const SOURCE:Identity=[0x211,10000];
const OBJECT:Identity=[0xF000,67];

/// 只读正式PVF和独立原CPU记录，实例始终经过公共OBJ工厂。
fn resources()->Result<(Archive,serde_json::Value)> {Ok((Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?,
    serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-darksteel.json"))?)?))}

/// 原直接怪物来源和席位域标识分别安装，接收端不能被默认World控制标志覆盖。
fn world(definition:Arc<ObjectDefinition>,remote:bool,creator:bool)->Result<ObjectWorld> {
    let mut w=ObjectWorld::default();let source=Candidate{key:Key::Monster(SOURCE),network:Some(SOURCE),kind:Kind::Monster(1053),team:Some(100),position:[800,400,0],right:true,level:58,
        hp:Some(5000),max:Some(5000),mp:None,alive:true,confused:false,master:None,ai_target:None,attack:None,velocity:None};
    w.install_native_scene(SOURCE,if creator{Arc::from([source])}else{Arc::from([])});w.remote=remote;
    w.stationary_with_binding(ObjectSpawn{definition,level:0,master:creator.then_some(Key::Monster(SOURCE))},[321,230,0],true,0,Some((OBJECT[0],Some(OBJECT[1]))))?;
    Ok(w)
}

/// 42组原4AA9E0→6C1D00顺序；新HP2500与本次2500相等时已销毁，两端一致。
#[test]
fn noirpera_darksteel_damage_after_hp_write()->Result<()> {
    let (pvf,e)=resources()?;let definition=Arc::new(ObjectDefinition::load(&pvf,30496)?);
    for row in e["steel_damage_state"].as_array().unwrap() {for remote in [false,true] {
        let mut w=world(definition.clone(),remote,true)?;let o=&mut w.instances[0];o.hp=Some(row["hp"].as_i64().unwrap() as i32);o.dead=row["destroyed"].as_bool().unwrap();
        o.receive_damage_state(&[row["amount"].as_i64().unwrap() as i32,row["remaining"].as_i64().unwrap() as i32,321,230,0,0xffff,0xffff],0)?;
        assert_eq!(o.hp,Some(row["after"].as_u64().unwrap() as i32),"{row}");
        assert_eq!(o.dead,row["destroyed"].as_bool().unwrap() || row["events"].as_array().unwrap().iter().any(|r|r["kind"]=="destroy"),"{row}");
    }}Ok(())
}

/// 原1024组中无钢片的确定分支覆盖两个时钟和四动作，+BC通过条件作为公共地图接口输入。
#[test]
fn noirpera_darksteel_cloud_original_lifecycle()->Result<()> {
    let (pvf,e)=resources()?;let definition=Arc::new(ObjectDefinition::load(&pvf,30497)?);
    for row in e["cloud_updates"].as_array().unwrap().iter().filter(|r|r["steels"]==false && r["passable"]==true) {
        let mut w=world(definition.clone(),!row["controls"].as_bool().unwrap(),row["creator"].as_bool().unwrap())?;let o=&mut w.instances[0];let now=10000;
        let s=o.cloud.as_mut().unwrap();s.stage=row["stage"].as_u64().unwrap() as usize;s.checked=now-row["interval"].as_i64().unwrap() as i32;s.created=now-row["lifetime"].as_i64().unwrap() as i32;
        o.animation.as_mut().unwrap().finished=row["finished"].as_bool().unwrap();o.advance_darksteel_cloud(now,None,&[])?;
        assert_eq!(o.cloud.as_ref().unwrap().stage,row["after"].as_u64().unwrap() as usize,"{row}");
        assert_eq!(o.dead,row["events"].as_array().unwrap().iter().any(|v|v["kind"]=="destroy"),"{row}");
        let expected=row["events"].as_array().unwrap().iter().filter(|v|v["kind"]=="warning").collect::<Vec<_>>();
        assert_eq!(o.cloud.as_ref().unwrap().shots.len(),expected.len(),"{row}");
        for (shot,event) in o.cloud.as_ref().unwrap().shots.iter().zip(expected) {assert_eq!(shot.position,std::array::from_fn(|i|event["arguments"][i].as_u64().unwrap() as i32),"{row}");}
    }Ok(())
}

/// 黑云48012→30498保留直接来源，重复15拒绝；子物件新增派+164，注销不重入发射。
#[test]
fn noirpera_darksteel_cloud_warning_peer()->Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT,StationaryObjectPacket,WarningChild};
    let (pvf,_)=resources()?;let definition=Arc::new(ObjectDefinition::load(&pvf,30497)?);let mut local=world(definition.clone(),false,true)?;let mut peer=world(definition,true,true)?;
    local.instances[0].cloud_motion(1,0)?;local.advance(1000,[800,400,0],true)?;
    let message=local.take_messages().into_iter().find(|m|m.opcode==CREATE_PASSIVE_OBJECT).context("missing steel warning")?;
    let warning=StationaryObjectPacket::<24>::decode_body(&message.body)?;assert_eq!(peer.receive_cloud_warning(&warning,1000)?,Some(true));assert_eq!(peer.receive_cloud_warning(&warning,1000)?,Some(false));
    let mut child=false;
    for now in (1020..=3500).step_by(20) {local.advance(now,[800,400,0],true)?;for message in local.take_messages().into_iter().filter(|m|m.opcode==CREATE_PASSIVE_OBJECT) {
        if let Ok(packet)=WarningChild::decode(&message.body) {assert!(peer.receive_warning_child(&packet,now)?);assert!(!peer.receive_warning_child(&packet,now)?);child=true;}
    }if child{break;}}
    assert!(child);let bolt=peer.instances.iter().find(|o|o.definition.index==30498).context("missing steel lightning")?;
    assert_eq!(bolt.level,10);assert_eq!(bolt.candidate().master,Some(peer.instances[0].candidate().key));
    assert_eq!(peer.instances[0].cloud.as_ref().unwrap().stage,2,"30498注册应派新增回调");
    let id=bolt.id;peer.instances[0].cloud_motion(1,3600)?;peer.instances.iter_mut().find(|o|o.id==id).unwrap().destroy()?;peer.notify_removals(3600)?;
    assert_eq!(peer.instances[0].cloud.as_ref().unwrap().stage,1,"+168注销不能冒充+164新增");
    Ok(())
}

/// 原6C3F80的RTTI与直接来源矩阵逐项核验，新增只接受被动对象且创建者必须是本云。
#[test]
fn noirpera_darksteel_cloud_added_original()->Result<()> {
    let (pvf,e)=resources()?;let definition=Arc::new(ObjectDefinition::load(&pvf,30497)?);
    for row in e["cloud_added"].as_array().unwrap().iter().filter(|r|r["present"]==true) {
        let mut w=world(definition.clone(),false,true)?;let o=&mut w.instances[0];o.cloud_motion(1,0)?;
        let candidate=Candidate{kind:if row["passive"]==true {Kind::Passive(30498)}else{Kind::Monster(1053)},
            master:Some(if row["own"]==true{o.candidate().key}else{Key::Monster(SOURCE)}),..o.candidate()};
        o.darksteel_added(candidate,10)?;
        assert_eq!(o.cloud.as_ref().unwrap().stage,if row["motions"].as_array().unwrap().is_empty(){1}else{2},"{row}");
    }Ok(())
}

/// 6C6C60仅第一次落地生成源二独立Dust；其时钟不被钢片命中暂停和注销冻结，地面主体已关闭攻击。
#[test]
fn noirpera_darksteel_landing_independent_clock()->Result<()> {
    let (pvf,e)=resources()?;let definition=Arc::new(ObjectDefinition::load(&pvf,30496)?);
    let row=e["steel_landing"].as_array().unwrap().iter().find(|r|r["landed"]==false&&r["height"]==0&&r["passable"]==true&&r["z_passable"]==true).unwrap();
    assert_eq!((row["source"].as_i64(),row["elapsed"].as_i64(),row["later"].as_i64()),(Some(2),Some(25),Some(65)));
    let mut w=world(definition,false,true)?;w.instances[0].motion.position[2]=1.;w.advance(10,[800,400,0],true)?;
    assert!(w.effects.is_empty());w.instances[0].motion.position[2]=0.;w.advance(20,[800,400,0],true)?;
    assert!(!w.instances[0].attack_enabled);assert_eq!(w.effects.len(),1);let dust=&w.effects[0];
    assert!(dust.path.ends_with("darksteelsteeldust.ani"));assert_eq!(dust.position,[321,230,0]);
    let registration=dust.registration;let mut expected=dust.animation.clone();
    w.instances[0].hit_pause=Some(crate::character::damage::HitPause{until_ms:1000,resume_paused:false});
    w.advance(60,[800,400,0],true)?;expected.advance(60)?;
    assert_eq!(w.effects.len(),1);assert_eq!(w.effects[0].registration,registration);
    assert_eq!((w.effects[0].animation.frame,w.effects[0].animation.frame_elapsed_ms()),(expected.frame,expected.frame_elapsed_ms()));
    assert!(w.instances[0].hit_pause.is_some());w.instances[0].destroy()?;
    w.advance(80,[800,400,0],true)?;expected.advance(80)?;
    assert_eq!(w.effects.len(),1);assert_eq!(w.effects[0].animation.frame,expected.frame);Ok(())
}

/// 原世界被动对象向量的50组坐标/编号结果，不额外套阵营、来源、死亡或敌人筛选。
#[test]
fn noirpera_darksteel_cloud_original_targets()->Result<()> {
    let (pvf,e)=resources()?;let definition=Arc::new(ObjectDefinition::load(&pvf,30497)?);let mut w=world(definition,false,true)?;
    for row in e["cloud_targets"].as_array().unwrap() {
        let o=&mut w.instances[0];let mut target=o.candidate();target.kind=Kind::Passive(row["index"].as_u64().unwrap() as u32);
        target.position=[321+row["dx"].as_i64().unwrap() as i32,230+row["dy"].as_i64().unwrap() as i32,999];target.alive=false;target.master=None;
        o.scene=Arc::from([target]);assert_eq!(!o.steel_cloud_targets().is_empty(),row["selected"].as_bool().unwrap(),"{row}");
    }Ok(())
}
