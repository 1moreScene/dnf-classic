//! Mami真实技能100的双席创建、原生手动命中、跳转与正式Canvas消费者。
use super::*;
use crate::{canvas::Canvas,font::Font};
use dnf_game::{ai_character::{Controller,Scripts},character::movement::MovementDirection,dungeon::battle::Apc};
use dnf_protocol::{party::Party,peer::{CREATE_PASSIVE_OBJECT,HIT,HP_DAMAGE,SET_STATE,USE_SKILL,DESTROY_OBJECT,PassiveObjectHeader}};
use std::sync::Arc;

/// 原AIC完整构造技能、装备与禁止表；思考时钟后移只隔离本次快捷键100，不改脚本。
pub(super) fn mami(assets:&Assets,position:[i32;3],right:bool)->Result<Apc> {
    let pvf=&assets.pvf;let values=dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts=Arc::new(Scripts::load(pvf,&values,"aicharacter/_weresist/magician/mami/body.aic",0)?);
    let info=dnf_protocol::dungeon::MapMonster{prefix:0,list_index:0,monster_unique_id:30000,monster_index:15605,
        monster_level:scripts.character.profile.identity.level,monster_type:5,is_box_monster:0,box_index:0};
    let mut a=Apc::from_scripts(pvf,&dnf_pvf::equipment::Catalog::load_runtime(pvf)?,
        &dnf_game::character::equipment::EquipmentRules::load(pvf)?,scripts.clone(),info,position,100,0)?;
    a.ai=Controller::new(scripts,10000);a.player.runtime.damage.clock=||0;
    a.player.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};Ok(a)
}

/// 在同一Scene隐藏实际物件及其独立图形作差分，不用另一次绘制改变尾迹采样。
fn capture(room:&mut DungeonScene,assets:&mut Assets,font:&mut Font,local:&ActiveCharacter,out:&std::path::Path,
    right:bool,phase:&str)->Result<usize> {
    let mut scene=room.scene(assets,font,local)?;let mut full=Canvas::desktop()?;
    scene.render(assets,font,&mut full)?;let mut repeated=Canvas::desktop()?;scene.render(assets,font,&mut repeated)?;
    assert_eq!(full.pixels,repeated.pixels,"same enhanced Scene {right} {phase}");
    for (i,control) in scene.document.controls.iter().enumerate() {
        if matches!(control.parameters(),Ok(dnf_pvf::ui::Parameters::Animation{path}) if path.to_ascii_lowercase().contains("enhancedmagicmissile"))
            || control.name.starts_with("native-tail-") {scene.states[i].visible=false;}
    }
    let mut hidden=Canvas::desktop()?;scene.render(assets,font,&mut hidden)?;
    let pixels=full.pixels.iter().zip(&hidden.pixels).filter(|(a,b)|a!=b).count();
    let path=out.join(format!("{right}-{phase}.png"));if path.exists(){std::fs::remove_file(&path)?;}full.save(&path)?;Ok(pixels)
}

/// 正式快捷键与15/05/13/14/17在两端运行；受击框由Game库存提供，尾迹仅绘制不复制命中。
#[test]
fn noirpera_enhanced_actual_peer_canvas()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out=std::env::var_os("DNF_ENHANCED_RENDER_DIR").map(std::path::PathBuf::from)
        .unwrap_or_else(||root.join("artifacts/noirpera/render/enhanced"));
    std::fs::create_dir_all(&out)?;let mut assets=Assets::open(&root.join("dnf-client"))?;let mut rows=vec![];
    for right in [false,true] {
        let (mut host,mut owner)=equipment::tests::party_room(&mut assets,9,0)?;
        let (mut peer,mut other)=equipment::tests::party_room(&mut assets,10,0)?;
        assets.mount("dungeon-noirpera-apc-resources.json")?;
        let party=Party{id:1,title:0,capacity:2,members:[Some(9),Some(10),None,None],leader:0};
        let point=host.world.ground_position([300,340]);let destination=[point[0]+if right {180}else{-180},point[1],0];
        for (scene,local) in [(&mut host,9),(&mut peer,10)] {
            scene.combat.battle.monsters.clear();scene.combat.battle.apcs.push(mami(&assets,[point[0],point[1],0],right)?);
            scene.combat.battle.install_control(local,Some(party),0);scene.outgoing.clear();
            scene.combat.battle.apcs[0].player.update(0,&Default::default(),None)?;
        }
        owner.player.runtime.damage_box_enabled=false;peer.others[0].active.player.runtime.damage_box_enabled=false;
        for target in [&mut other.player,&mut host.others[0].active.player] {
            target.runtime.attributes.set_base("[hp max]",100000)?;target.runtime.assign_hp(100000,true);
            for (axis,value) in target.runtime.physics.axes.iter_mut().zip(destination){axis.position=value as f32;axis.velocity=0.;}
            target.update(100,&Default::default(),None)?;
        }
        host.combat.battle.update(&mut owner.player,&host.world.collision_map,100,&[&host.others[0].active.player])?;
        peer.combat.battle.update(&mut other.player,&peer.world.collision_map,100,&[&peer.others[0].active.player])?;
        host.combat.prepare_apc_views(&mut assets)?;let mut font=Font::new(assets.font()?)?;
        let mana=host.combat.battle.apcs[0].player.usage.mp.value;let hp=other.player.runtime.hp.value;
        let mut identity=None;let mut hits=0;let mut reports=0;let mut sequence=vec![];let mut captured=vec![];
        for now in (101..3102).step_by(10) {
            owner.player.runtime.resources.now_ms=now;other.player.runtime.resources.now_ms=now;
            owner.player.update(now,&Default::default(),None)?;other.player.update(now,&Default::default(),None)?;
            let mut messages=vec![];
            if now==101 {
                let source=&mut host.combat.battle.apcs[0].player;
                let slot=source.runtime.skill_input.entries.iter().position(|s|*s==Some(100)).context("Mami missing original shortcut100")?;
                let mut keys=dnf_game::input::BindingInputContext::default();keys.primary.set_key(source.skill_environment.bindings.shortcuts[slot],true);
                let held=source.skill_environment.bindings.sample(&mut keys,&mut source.runtime,true);
                source.update(now,&held,None)?;source.apply_notifications(Some(&mut messages))?;
            }
            host.combat.battle.update(&mut owner.player,&host.world.collision_map,now,&[&host.others[0].active.player]).with_context(||format!("host battle t{now}"))?;
            host.combat.battle.create_apc_objects(&assets.pvf,&host.world.collision_map,&mut owner.player,&[&host.others[0].active.player],now).with_context(||format!("native creation t{now}"))?;
            host.attack_apcs(&mut owner,now).with_context(||format!("APC contact t{now}"))?;
            host.combat.battle.collect_peer(owner.player.runtime.network_identity.unwrap(),host.combat.position,now,&mut messages)?;
            for message in &messages {
                if message.opcode==CREATE_PASSIVE_OBJECT {
                    let header=PassiveObjectHeader::decode(&message.body)?;assert_eq!(header.index,23043);assert!(!header.moving);identity=Some(header.identity);
                }
                if message.opcode==HIT {hits+=1;}
                sequence.push((message.opcode,now));
            }
            for message in equipment::tests::transfer(0,messages)? {let opcode=message.opcode;let diagnostic=format!("{:02X?}",message.body);assert!(peer.receive(9,message,&mut other,&assets.pvf).with_context(||format!("receive {opcode:X} t{now}"))?,"rejected {opcode:X} t{now}: {diagnostic}");}
            peer.combat.battle.update(&mut other.player,&peer.world.collision_map,now,&[&peer.others[0].active.player])?;
            let damage=other.player.runtime.damage.reports.drain(..).map(|p|p.message()).collect::<Vec<_>>();reports+=damage.len();
            for message in equipment::tests::transfer(1,damage)? {assert_eq!(message.opcode,HP_DAMAGE);assert!(host.receive(10,message,&mut owner,&assets.pvf)?);}
            let source=&host.combat.battle.apcs[0].player;
            let object=source.objects.instances.iter().find(|o|o.definition.index==23043 && !o.dead);
            let familiar_visible=object.filter(|o|o.received_state==Some(2)).map(|o|->Result<bool>{
                let ani=dnf_pvf::ani::Animation::parse_for_playback(&assets.pvf.read(o.animation_path())?)?;
                Ok(o.animation.as_ref().and_then(|a|a.frame).and_then(|f|ani.frames.get(f)).is_some_and(|f|f.image_frame.is_some()))
            }).transpose()?.unwrap_or(false);
            let phase=if object.is_some_and(|o|o.received_state==Some(2)) && !captured.contains(&"start") {Some("start")}
                else if familiar_visible && !captured.contains(&"familiar") {Some("familiar")}
                else if object.is_some_and(|o|o.received_state==Some(3) && (o.position()[0]-point[0]).abs()>=80) && !captured.contains(&"flight") {Some("flight")}
                else if identity.is_some() && object.is_none() && source.objects.effects.iter().all(|e|!e.path.to_ascii_lowercase().contains("enhancedmagicmissile") || e.animation.finished) && !captured.contains(&"end") {Some("end")}else{None};
            if let Some(phase)=phase {
                let pixels=capture(&mut host,&mut assets,&mut font,&owner,&out,right,phase)?;
                assert_eq!(pixels>0,!matches!(phase,"start"|"end"),"enhanced {right} {phase}");captured.push(phase);
                rows.push(serde_json::json!({"right":right,"phase":phase,"now":now,"pixels":pixels,"hits":hits,"reports":reports,"hp":other.player.runtime.hp.value}));
            }
            if captured.contains(&"end") {break;}
        }
        assert!(identity.is_some());assert!(host.combat.battle.apcs[0].player.usage.mp.value<mana);
        assert_eq!(captured,["start","familiar","flight","end"]);assert_eq!(hits,1);assert_eq!(reports,1);assert!(other.player.runtime.hp.value<hp);
        assert_eq!(other.player.runtime.hp.value,host.others[0].active.player.runtime.hp.value);
        assert!(sequence.iter().any(|p|p.0==USE_SKILL)&&sequence.iter().any(|p|p.0==SET_STATE));
        assert!(sequence.iter().position(|p|p.0==HIT)<sequence.iter().position(|p|p.0==DESTROY_OBJECT));
        assert!(peer.combat.battle.apcs[0].player.objects.instances.iter().all(|o|o.definition.index!=23043));
    }
    std::fs::write(out.join("frames.json"),serde_json::to_vec_pretty(&rows)?)?;Ok(())
}
