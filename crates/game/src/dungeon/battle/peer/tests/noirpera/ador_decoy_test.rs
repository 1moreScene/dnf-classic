//! 真实替身草人后端→原15→CNAdor的17/18→同组属性→普通17移除。
use super::*;
use crate::{action::{Candidate,Key,Kind},character::{StateRequest,state::CharacterState}};
use dnf_protocol::peer::{StationaryObjectPacket,SET_STATE,DESTROY_OBJECT};

/// 同版48组完整82A200只对其活动分支比较公共选择器，控制/状态门由真实Battle另验。
#[test]
fn noirpera_ador_decoy_original_selection()->Result<()> {
    let value:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-ador-decoy.json"))?)?;
    for row in value["queries"].as_array().unwrap().iter().filter(|r|r["control"]==true && r["state"]==0) {
        let count=row["count"].as_u64().unwrap() as usize;
        let scene=row["distances"].as_array().unwrap().iter().take(count).enumerate().map(|(i,d)| {
            let id=[0xf000,100+i as u16];Candidate{key:Key::Passive(Some([0x111,11]),i as u32),network:Some(id),kind:Kind::Passive(23001),
                position:[d.as_i64().unwrap() as i32,0,0],right:true,level:10,hp:None,max:None,mp:None,alive:true,confused:false,
                master:None,ai_target:None,attack:None,velocity:None,team:Some(i as i32)}
        }).collect::<Vec<_>>();
        let expected=row["events"].as_array().unwrap().last().filter(|r|r[0]=="state").map(|r|[r[2].as_u64().unwrap() as u16,r[3].as_u64().unwrap() as u16]);
        assert_eq!(crate::dungeon::battle::ador_decoy::nearest(&scene,[0;3],300),expected,"{row}");
    }Ok(())
}

/// 108组原绑定分支中控制端的50/51、299/300与fury门，对应真正的状态/目的地消费者。
#[test]
fn noirpera_ador_decoy_original_bound_ai()->Result<()> {
    let (_,_,b,_)=battle()?;let source=&b.monsters[0];
    let value:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-ador-decoy.json"))?)?;
    for row in value["bound_ai"].as_array().unwrap().iter().filter(|r|r["control"]==true) {
        let mut m=Monster::spawn(source.data.clone(),source.info.clone(),[0;3],true,0)?;
        m.ador.fury=row["fury"].as_i64().unwrap() as i32;m.native_ai_mode.mode=row["mode"].as_i64().unwrap() as i32;
        let id=[0xf000,100];let mut candidate=m.instance_candidate();candidate.network=Some(id);candidate.kind=Kind::Passive(23001);
        candidate.position=[row["distance"].as_i64().unwrap() as i32,0,0];candidate.alive=true;
        m.vapor.scene=Arc::from([candidate]);m.ador.decoy.target=Some(id);m.advance_ador_ai(true,333)?;
        let expected=row["events"].as_array().unwrap().iter().find(|e|e[0]=="state").map(|e|e[1].as_u64().unwrap() as u8);
        assert_eq!(matches!(m.state,State::Spirit(18|19)).then(||m.state_packet().state),expected,"{row}");
        if row["events"].as_array().unwrap().iter().any(|e|e[0]=="goal") {assert_eq!(m.native_ai_mode.mode,25,"{row}");}
    }Ok(())
}

/// 实际受击快捷键进WarpOnDamage，保留两次费用和原云/草人生产，不直接构造23001。
pub(in crate::dungeon::battle::peer::tests) fn decoy(pvf:&Archive,id:u16,seat:u8)->Result<(PlayerCharacter,StateRequest,StationaryObjectPacket<0>)> {
    let mut p=PlayerCharacter::load_job(pvf,3,[500.,300.,0.],4,0,60,1)?;
    // 固定受击传送的随机时钟，与通用 actor 夹具相同，避免每次回放落点不同。
    p.runtime.damage.clock=||0;
    p.runtime.network_identity=Some([0x111,id]);p.install_skills(pvf,&[[3,10]])?;p.usage.mp.value=1000;
    p.receive_state(&StateRequest{state:CharacterState::Knockback,arguments:vec![4,100,0,0,1000],priority:3,sent:true})?;
    let slot=p.runtime.skill_input.entries.iter().position(|s|*s==Some(3)).context("Warp binding")?;
    p.runtime.skill_input.entries.swap(slot,0);let mut device=crate::input::BindingInputContext::default();
    device.primary.set_key(p.skill_environment.bindings.shortcuts[0],true);
    let held=p.skill_environment.bindings.sample(&mut device,&mut p.runtime,true);p.update(10,&held,None)?;
    let request=p.runtime.pending_request().cloned().context("Warp request was not emitted")?;p.apply_local_notifications()?;
    let mut messages=vec![];p.objects.publish_creations(seat,&mut messages)?;
    let packet=messages.into_iter().find_map(|m|StationaryObjectPacket::<0>::decode_body(&m.body).ok().filter(|p|p.index==23001)).context("real Decoy15 absent")?;
    assert_eq!(packet.parameter,10);assert_eq!(p.objects.instances.iter().filter(|o|o.definition.index==23001).count(),1);
    Ok((p,request,packet))
}

/// 原Noire派生610与实际Mage草人进入同一库存；禁用随机攻击只为隔离原333ms选诱饵门。
fn battle()->Result<(Archive,Room,Battle,dnf_protocol::party::Party)> {
    let (pvf,room,mut battle,group)=placement_fixture(7106,0,58)?;let maps=MapCatalog::load(&pvf)?;
    let info=MapMonster{monster_index:610,..battle.monsters[0].info.clone()};
    let data=Arc::new(Template::load(&pvf,&Doc::paths(&pvf)?,&info,&maps.monster_tables,&maps.monster_resources,Origin::Map(room.monster_difficulty,0))?);
    let mut m=Monster::spawn(data,info,[540,300,0],true,0)?;m.hp=m.max_hp();m.next_attack=i32::MAX;m.set_master(Some(11),0);
    battle.monsters=vec![m];battle.apcs.clear();Ok((pvf,room,battle,group))
}

/// 单机真实Battle选择、感叹号、吞食动画、四项共同期限与驱散；普通移除只由草人自身发布一次。
#[test]
fn noirpera_ador_decoy_actual_consumption()->Result<()> {
    let (pvf,room,mut b,_)=battle()?;let (mut p,_,packet)=decoy(&pvf,11,0)?;b.install_control(11,None,10);
    let skill=&p.runtime.skills.skills[&3];let duration=skill.level_data(1,10,None);
    let expected=[(11,2),(10,3),(0,4),(1,5)].map(|(kind,col)|(kind,skill.level_data(col,10,None)));
    let mut phases=vec![];let mut consumed=None;
    for now in (11..2500).step_by(10) {
        p.update(now,&Default::default(),Some(&room.collision))?;b.monsters[0].next_attack=i32::MAX;b.update(&mut p,&room.collision,now,&[])?;
        let state=b.monsters[0].state_packet().state;
        if matches!(state,17|18) && !phases.contains(&state) {phases.push(state);}
        if state==18 {consumed=Some(now);break;}
    }
    let at=consumed.context("natural CNAdor did not consume the real Decoy")?;assert_eq!(phases,[17,18]);
    assert!(p.objects.instances.iter().filter(|o|o.network_identity()==Some(packet.identity)).all(|o|o.dead));
    assert!(b.monsters[0].attack_body().body.to_ascii_lowercase().ends_with("eatdecoy.ani"));
    assert_eq!(b.monsters[0].changes.len(),1,"one CNChangeStatus contains all four values");
    for (kind,value) in expected {let actual=b.monsters[0].equipment_value(kind,1000);assert!(actual>1000 || value==0,"kind={kind}, value={value}, actual={actual}");}
    let mut out=vec![];p.objects.publish_removals(&mut out)?;p.objects.publish_removals(&mut out)?;
    assert_eq!(out.iter().filter(|p|p.opcode==DESTROY_OBJECT).count(),1);
    b.monsters[0].advance_equipment(at+duration-1,true)?;assert_eq!(b.monsters[0].changes.len(),1);
    b.monsters[0].advance_equipment(at+duration,true)?;assert!(b.monsters[0].changes.is_empty());
    Ok(())
}

/// 草人由另一席控制：05的17/18驱动双方回调，双方本地消费后仅源控制席发布17，接收端不回发。
#[test]
fn noirpera_ador_decoy_cross_controller()->Result<()> {
    let (pvf,room,mut host,group)=battle()?;let (_,_,mut peer,_)=battle()?;
    host.install_control(11,Some(group.clone()),10);peer.install_control(22,Some(group),10);
    let (mut owner,request,packet)=decoy(&pvf,22,1)?;
    let mut remote=PlayerCharacter::load_job(&pvf,3,[500.,300.,0.],4,0,60,1)?;remote.install_skills(&pvf,&[[3,10]])?;
    remote.runtime.network_identity=Some([0x111,22]);remote.runtime.controlling=false;
    remote.objects.install_scene([0x111,22],true,Arc::from([]));remote.runtime.resources.now_ms=10;remote.receive_state(&request)?;
    assert!(remote.receive_mage_stationary(packet.clone(),1,10)?);
    let mut local=actor(&pvf,11,[1000,600,0])?;let mut observer=actor(&pvf,11,[1000,600,0])?;observer.runtime.controlling=false;
    let mut phases=vec![];let mut ended=false;
    for now in (11..2500).step_by(10) {
        local.update(now,&Default::default(),Some(&room.collision))?;owner.update(now,&Default::default(),Some(&room.collision))?;
        host.monsters[0].next_attack=i32::MAX;host.update(&mut local,&room.collision,now,&[&remote])?;
        host.apply_consumed_objects(std::iter::once(&mut remote))?;
        let mut packets=vec![];host.collect_peer([0x111,11],[0;2],now,&mut packets)?;
        for msg in packets {if msg.opcode==SET_STATE {
            let p=dnf_protocol::peer::SetStatePacket::decode_body(&msg.body)?;
            if matches!(p.state,17|18){phases.push(p.state);}
            assert!(peer.receive_object(11,ObjectMessage::State(p),&room.collision)?);
        }}
        peer.update(&mut owner,&room.collision,now,&[&observer])?;
        if host.monsters[0].state==State::Spirit(18) {
            assert_eq!(peer.monsters[0].state,State::Spirit(18));assert_eq!(host.monsters[0].changes.len(),1);assert_eq!(peer.monsters[0].changes.len(),1);
            for battle in [&mut host, &mut peer] {
                assert_eq!(battle.monsters[0].object_audio().filter(|v| *v == (-1, Some("FIRESOUL_CAST"))).count(), 1);
            }
            assert!(owner.objects.instances.iter().filter(|o|o.network_identity()==Some(packet.identity)).all(|o|o.dead));
            assert!(remote.objects.instances.iter().filter(|o|o.network_identity()==Some(packet.identity)).all(|o|o.dead));
            let mut sent=vec![];owner.objects.publish_removals(&mut sent)?;assert_eq!(sent.iter().filter(|m|m.opcode==DESTROY_OBJECT).count(),1);
            let mut echo=vec![];remote.objects.publish_removals(&mut echo)?;assert!(echo.is_empty());ended=true;break;
        }
    }
    assert!(ended);assert!(phases.contains(&17)&&phases.contains(&18));Ok(())
}
