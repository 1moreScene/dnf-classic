//! CNMage 的参数必须与独立原 CPU 快照一致，不能把本实现反过来当作期待值。
use anyhow::Result;
use serde_json::Value;
use dnf_pvf::Archive;
use crate::{attack::AttackInfo,skill::{CNRDSkill,SkillDataTables,SkillModifierChain}};

/// 固定版本的原 CPU 快照包含施放向量、额外蓄力、附加对象与完整 ATK 结果。
fn evidence()->Result<Value> {Ok(serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-mage-native.json"))?)?)}
/// 原快照的有符号整数保留状态参数的 -1，不通过无符号转换重写边界。
fn n(value:&Value)->i32 {value.as_i64().unwrap() as i32}
/// 根据 SKL 声明加载相同地下城资料，动作列的含义仍由生产者决定。
fn skill(a:&Archive,index:i32,path:&str,level:i32)->Result<CNRDSkill> {
    let doc=dnf_pvf::skill::SkillDocument::parse(&a.read(path)?)?;
    let data=SkillDataTables::from_document(&doc,3,0)?;
    let mut s=CNRDSkill::new(index,data);s.set_learned_level(level);Ok(s)
}

/// 56 组实际参数向量逐项核对类型、动作组、准备/出手和空中扩展，避免拆参数时再次倒序。
#[test]
fn noirpera_mage_casting_arguments()->Result<()> {
    for row in evidence()?["casting_arguments"].as_array().unwrap() {
        let skill=n(&row["skill"]);let native=row["output"]["arguments"].as_array().unwrap();
        let static_values=row["static"].as_array().unwrap();
        let air=n(&row["state"])==6;
        let charge=match skill {11=>n(&static_values[3]),15 if !air=>n(&static_values[1]),17|27=>n(&static_values[2]),_=>0};
        let actual=super::caster::spell_arguments(skill,n(&native[3]),n(&static_values[if skill==100 {6}else{0}]),charge,air)?;
        assert_eq!(actual,native.iter().map(n).collect::<Vec<_>>(),"{row}");
    }
    Ok(())
}

/// 192 组原时钟、控制端及暂停门核对松键向量、满蓄等待和二百毫秒后的原通道色。
#[test]
fn noirpera_mage_charge_update()->Result<()> {
    for row in evidence()?["charge_update"].as_array().unwrap() {
        let (phase,release,visual,color)=super::caster::charge_frame(n(&row["phase"]) as u8,500,1000,n(&row["now"]),
            row["controls"].as_bool().unwrap(),row["held"].as_bool().unwrap(),row["paused"].as_bool().unwrap());
        let outputs=row["outputs"].as_array().unwrap();
        assert_eq!(phase,n(&row["next_phase"]) as u8,"{row}");
        assert_eq!(release,outputs.iter().find(|v|v["kind"]=="state").map(|v|n(&v["arguments"][1])),"{row}");
        assert_eq!(visual,outputs.iter().find(|v|v["kind"]=="effect").map(|v|n(&v["arguments"][0]) as u8),"{row}");
        let argb=color.map(|[r,g,b,a]|u32::from_be_bytes([a,r,g,b]));
        assert_eq!(argb,outputs.iter().find(|v|v["kind"]=="color").map(|v|v["arguments"][1].as_u64().unwrap() as u32),"{row}");
    }
    Ok(())
}

/// 96 组原完整 ATK 快照核对固定伤害相加、现有倍率、三槽异常与真实元素树。
#[test]
fn noirpera_mage_powder_attack()->Result<()> {
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for row in evidence()?["powder_attack"].as_array().unwrap() {
        let id=n(&row["skill"]);let level=n(&row["level"]);
        let path=if id==89 {"skill/mage/chillingpowder.skl"}else{"skill/mage/deathpowder.skl"};
        let s=skill(&a,id,path,level)?;
        let mut info=AttackInfo {damage:100.,damage_bonus:n(&row["bonus"]),..Default::default()};
        let mut modifier=SkillModifierChain {job:3,mode:0,slots:Default::default(),ai:None};
        super::powder::apply_attack(&mut info,&s,n(&row["state"]),n(&row["index"]),&mut modifier)?;
        let expected=&row["attack"];
        let actual=serde_json::to_value(&info)?;
        assert_eq!(&actual,expected,"{row}");
    }
    Ok(())
}

/// 18 组原 Buff 正常结算值经过正式角色入口，校验友好技能、颜色阶段与换武器有效门。
#[test]
fn noirpera_mage_powder_buff()->Result<()> {
    use crate::{jobs::player::PlayerCharacter,character::{StateRequest,state::CharacterState}};
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut player=PlayerCharacter::load_job(&a,3,[321.,230.,0.],4,0,60,4)?;
    for row in evidence()?["powder_buff"].as_array().unwrap() {
        let id=n(&row["skill"]);let friendly=if id==89 {87}else{85};
        player.install_skills(&a,&[[id as u8,n(&row["level"]) as u8],[friendly,n(&row["friendly"]) as u8]])?;
        player.receive_state(&StateRequest {state:CharacterState::Buff,arguments:vec![id],priority:1,sent:true})?;
        player.receive_state(&StateRequest {state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        let c=player.runtime.resources.weapon_colors.last().unwrap();
        assert_eq!(c.duration,n(&row["duration"]),"{row}");
        let fields=row["fields"].as_array().unwrap();
        assert_eq!(c.first.effect,n(&fields[0]) as i16,"{row}");
        assert_eq!(c.first.colors,[fields[2].as_u64().unwrap() as u32,fields[3].as_u64().unwrap() as u32],"{row}");
        assert_eq!(c.change_at,n(&fields[6]),"{row}");
        assert_eq!(c.second.colors,[fields[9].as_u64().unwrap() as u32,fields[10].as_u64().unwrap() as u32],"{row}");
        assert_eq!(c.second.duration,n(&fields[11]),"{row}");
        assert!(c.color(c.start,4).is_some());assert!(c.color(c.start,3).is_none());
        assert!(c.active(c.start+c.duration-1));assert!(!c.active(c.start+c.duration));
    }
    Ok(())
}

/// 原 4E4970 的五种时间队列覆盖零时间、严格一秒边界和最初一秒的次数换算。
#[test]
fn noirpera_mage_repeat_input()->Result<()> {
    for row in evidence()?["repeat_input"].as_array().unwrap() {
        let mut repeat=crate::character::repeat_input::RepeatInput::default();repeat.reset(0);
        for time in row["presses"].as_array().unwrap() {repeat.press(n(time));}
        assert_eq!(repeat.integer(n(&row["now"]),1.),n(&row["integer"]),"{row}");
    }
    Ok(())
}

/// 原六组 Thrust 参数验证已有装备/攻击倍率不会被技能覆盖，两个速度字段保留相同原单精度值。
#[test]
fn noirpera_mage_thrust_parameters()->Result<()> {
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for row in evidence()?["thrust_parameters"].as_array().unwrap() {
        let s=skill(&a,4,"skill/mage/thrust.skl",n(&row["level"]))?;
        let mut info=AttackInfo {damage_bonus:n(&row["bonus"]),..Default::default()};
        let mut modifier=SkillModifierChain {job:3,mode:0,slots:Default::default(),ai:None};
        let speed=super::native::thrust_parameters(&mut info,&s,&mut modifier)?;
        assert_eq!(info.damage,row["damage"].as_f64().unwrap() as f32,"{row}");
        assert_eq!(info.damage_bonus,n(&row["damage_bonus"]),"{row}");
        assert_eq!(speed,row["speed"].as_f64().unwrap() as f32,"{row}");
    }
    Ok(())
}

/// 完整 733030 原一千个取样点逐个核对，严格边界不能用四舍五入百分比替换。
#[test]
fn noirpera_mage_experiment_grade()->Result<()> {
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let s=skill(&a,100,"skill/mage/enhancedmagicmissile.skl",11)?;
    for row in evidence()?["experiment_grade"].as_array().unwrap() {
        let mut success=s.static_data(1,None);let mut great=s.static_data(2,None);
        let level=n(&row["friendly"]);
        if level>0 {let friend=skill(&a,86,"skill/mage/friendlyfluorescent.skl",level)?;
            success+=friend.level_data(s.static_data(4,None),level,None);great+=friend.level_data(s.static_data(5,None),level,None);}
        assert_eq!(super::spells::grade_from_draw(success,great,n(&row["draw"])),n(&row["grade"]),"{row}");
    }
    Ok(())
}

/// 十二份完整原附加数据覆盖亲和和成功档位，DWORD 固定伤害必须保持整数位模式。
#[test]
fn noirpera_mage_enhanced_payload()->Result<()> {
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut player=crate::jobs::player::PlayerCharacter::load_job(&a,3,[300.,230.,0.],4,0,60,4)?;
    for row in evidence()?["enhanced_producer"].as_array().unwrap() {
        for (id,path,level) in [(100,"skill/mage/enhancedmagicmissile.skl",n(&row["level"])),(86,"skill/mage/friendlyfluorescent.skl",n(&row["friendly"]))] {
            player.runtime.skills.skills.insert(id,skill(&a,id,path,level)?);
        }
        let mut modifier=SkillModifierChain {job:3,mode:0,slots:Default::default(),ai:None};
        let actual=super::spells::enhanced_data(&player.runtime,n(&row["grade"]),&mut modifier)?;
        let hex=actual.iter().map(|b|format!("{b:02x}")).collect::<String>();
        assert_eq!(hex,row["output"]["data"].as_str().unwrap(),"{row}");
    }
    Ok(())
}

/// 原 4FAA40 的十二份完整预警数据通过正式施法和发布链逐字节核验，两席位也严格拒绝篡改。
#[test]
fn noirpera_mage_halloween_warning()->Result<()> {
    use crate::character::{StateRequest,state::CharacterState,movement::MovementDirection};
    use dnf_protocol::peer::StationaryObjectPacket;
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for row in evidence()?["halloween_producer"].as_array().unwrap() {
        let mut host=crate::jobs::player::PlayerCharacter::load_job(&a,3,[300.,230.,n(&row["z"]) as f32],4,0,60,1)?;
        let mut peer=crate::jobs::player::PlayerCharacter::load_job(&a,3,[300.,230.,n(&row["z"]) as f32],4,0,60,1)?;
        for p in [&mut host,&mut peer] {p.install_skills(&a,&[[27,16]])?;p.runtime.network_identity=Some([0x111,7]);}
        peer.runtime.controlling=false;peer.objects.remote=true;
        host.runtime.resources.facing=if row["right"].as_bool().unwrap(){MovementDirection::Right}else{MovementDirection::Left};
        host.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![0,0,27,0,800,1,4,4,1000,1000,-1,1000],priority:1,sent:true})?;
        host.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![1,n(&row["fraction"])],priority:1,sent:true})?;
        let mut sent=vec![];host.objects.publish_creations(0,&mut sent)?;
        let packet=StationaryObjectPacket::<129>::decode_body(&sent[0].body)?;
        let expected=&row["output"];
        assert_eq!(packet.position.map(i32::from),[n(&expected["arguments"][3]),n(&expected["arguments"][4]),0],"{row}");
        let hex=packet.data.iter().map(|b|format!("{b:02x}")).collect::<String>();
        assert_eq!(hex,expected["data"].as_str().unwrap(),"{row}");
        let mut invalid=packet.clone();invalid.data[127]=255;invalid.data[128]=255;
        assert!(!peer.receive_mage_warning(invalid,0,0)?);
        assert!(!peer.receive_mage_warning(packet.clone(),1,0)?);
        assert!(peer.receive_mage_warning(packet.clone(),0,0)?);
        assert!(!peer.receive_mage_warning(packet,0,0)?);
    }
    Ok(())
}

/// 原 73FAB6 的倍率一千必须在截断之前应用，原 43F720 同时决定次数和下一圈速度。
#[test]
fn noirpera_mage_pierce_loop()->Result<()> {
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let s=skill(&a,66,"skill/mage/randompiercestrike.skl",14)?;
    let mut modifier=SkillModifierChain {job:3,mode:0,slots:Default::default(),ai:None};
    for row in evidence()?["pierce_loop"].as_array().unwrap() {
        assert_eq!(super::pierce::loop_values(&s,n(&row["rate"]),&mut modifier),(n(&row["count"]),n(&row["speed"])),"{row}");
    }
    Ok(())
}

/// 7397B0 的原消费经过正式角色状态与1Ah入口，覆盖重启、历史清理、速度和离场霸体撤销。
#[test]
fn noirpera_mage_pierce_effect()->Result<()> {
    use crate::character::{StateRequest,state::CharacterState};
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let mut p=crate::jobs::player::PlayerCharacter::load_job(&a,3,[300.,230.,0.],4,0,60,3)?;
    p.install_skills(&a,&[[66,14]])?;p.runtime.network_identity=Some([0x111,7]);p.runtime.controlling=false;
    for row in evidence()?["pierce_effect"].as_array().unwrap() {
        p.receive_state(&StateRequest{state:CharacterState::for_job(super::MageState::RandomPierceStrike),arguments:vec![0],priority:1,sent:true})?;
        assert!(p.runtime.shows_super_armor());
        p.receive_state(&StateRequest{state:CharacterState::for_job(super::MageState::RandomPierceStrike),arguments:vec![1],priority:1,sent:true})?;
        for _ in 1..n(&row["count"]) {
            assert!(p.receive_mage_effect(dnf_protocol::peer::SkillEffectPacket{identity:[0x111,7],skill:66,data:[100,0]})?);
        }
        p.runtime.resources.motions.hit_history.objects.insert(99);
        let packet=dnf_protocol::peer::SkillEffectPacket{identity:[0x111,7],skill:66,data:(n(&row["speed"]) as u16).to_le_bytes()};
        assert!(p.receive_mage_effect(packet)?);
        assert!(p.runtime.resources.motions.hit_history.objects.is_empty());
        p.runtime.resources.motions.advance(p.runtime.resources.now_ms)?;
        let (_,motion)=p.runtime.resources.motions.getCurrentAnimation().unwrap();
        assert_eq!(motion.frame,Some(0));assert_eq!(motion.speed_percent,n(&row["speed"]) as f32);
        p.receive_state(&StateRequest{state:CharacterState::Standing,arguments:vec![],priority:0,sent:true})?;
        assert!(!p.runtime.shows_super_armor());
        assert!(!p.receive_mage_effect(dnf_protocol::peer::SkillEffectPacket{identity:[0x111,7],skill:66,data:[100,0]})?);
    }
    Ok(())
}

/// 4E48A0 的 APC 分支取当前敌人坐标，未找到时保留原水平偏移，4FA3A0 保留方向四。
#[test]
fn noirpera_mage_flame_producer()->Result<()> {
    use crate::{action::{Candidate,Key,Kind},character::{StateRequest,state::CharacterState,movement::MovementDirection}};
    use dnf_protocol::peer::StationaryObjectPacket;
    let a=Archive::open(concat!(env!("CARGO_MANIFEST_DIR"),"/../../dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    for row in evidence()?["flame_producer"].as_array().unwrap() {
        let mut host=crate::jobs::player::PlayerCharacter::load_job(&a,3,[300.,230.,0.],4,0,60,1)?;
        let mut peer=crate::jobs::player::PlayerCharacter::load_job(&a,3,[300.,230.,0.],4,0,60,1)?;
        for p in [&mut host,&mut peer] {p.install_skills(&a,&[[57,n(&row["level"]) as u8]])?;p.runtime.network_identity=Some([0x111,7]);}
        let right=row["right"].as_bool().unwrap();host.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};
        let enemy=Key::Character([0x111,8]);
        let mut me=Candidate{key:Key::Character([0x111,7]),network:Some([0x111,7]),kind:Kind::Apc,team:Some(1),position:[300,230,0],
            right,level:60,hp:Some(100),max:Some(100),mp:Some(100),alive:true,confused:false,master:None,
            ai_target:row["target"].as_bool().unwrap().then_some(enemy),attack:None,velocity:None};
        let mut target=me.clone();target.key=enemy;target.network=Some([0x111,8]);target.kind=Kind::Character(0);target.team=Some(2);target.position=[700,250,0];
        me.position=host.runtime.position();host.objects.install_scene([0x111,7],false,std::sync::Arc::from([me,target]));
        peer.runtime.controlling=false;peer.objects.remote=true;
        host.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![0,0,57,0,0,1,4,4],priority:1,sent:true})?;
        host.receive_state(&StateRequest{state:CharacterState::Casting,arguments:vec![1],priority:1,sent:true})?;
        let mut sent=vec![];host.objects.publish_creations(0,&mut sent)?;
        let packet=StationaryObjectPacket::<0>::decode_body(&sent[0].body)?;let args=row["arguments"].as_array().unwrap();
        assert_eq!(packet.position.map(i32::from),[n(&args[3]),n(&args[4]),n(&args[5])],"{row}");
        assert_eq!(packet.direction as i32,n(&args[6]),"{row}");
        assert!(!peer.receive_mage_stationary(packet.clone(),1,0)?);
        assert!(peer.receive_mage_stationary(packet.clone(),0,0)?);
        assert!(!peer.receive_mage_stationary(packet,0,0)?);
        assert_eq!(host.objects.instances[0].attack.as_ref().unwrap().damage,peer.objects.instances[0].attack.as_ref().unwrap().damage);
    }
    Ok(())
}
