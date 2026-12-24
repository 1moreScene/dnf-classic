//! 火焰魔女原KEY物件的真实ANI碰撞、玩家反馈与正式Canvas，独立于Game两席消息回归。
use super::*;
use crate::{canvas::Canvas,font::Font};
use dnf_game::{ai_character::Scripts,dungeon::battle::Apc,character::movement::MovementDirection};
use std::sync::Arc;

/// 原AIC构造负责装备、技能和AI修正，测试只放置网络实例和朝向。
fn firewitch(assets:&Assets,position:[i32;3],right:bool)->Result<Apc> {
    let pvf=&assets.pvf;let values=dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts=Arc::new(Scripts::load(pvf,&values,"aicharacter/_weresist/magician/firewitch/body.aic",0)?);
    let info=dnf_protocol::dungeon::MapMonster{prefix:0,list_index:0,monster_unique_id:30000,monster_index:15608,
        monster_level:scripts.character.profile.identity.level,monster_type:5,is_box_monster:0,box_index:0};
    let mut a=Apc::from_scripts(pvf,&dnf_pvf::equipment::Catalog::load_runtime(pvf)?,
        &dnf_game::character::equipment::EquipmentRules::load(pvf)?,scripts,info,position,100,0)?;
    a.player.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};Ok(a)
}

/// 三类攻击物件命中真实玩家，四类物件的起手/持续/结束帧按实际对象差分；40002原等级零保留零固定伤害。
#[test]
fn noirpera_apc_firewitch_contacts_canvas()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out=root.join("artifacts/noirpera/render/firewitch");std::fs::create_dir_all(&out)?;
    let mut assets=Assets::open(&root.join("dnf-client"))?;let mut rows=vec![];
    for index in [8090,8089,8094,40002] {for right in [false,true] {
        let (mut room,mut active)=meteor_test::setup(&mut assets,0)?;
        assets.mount("dungeon-noirpera-apc-resources.json")?;
        let point=room.world.ground_position([300,340]);room.combat.battle.monsters.clear();
        room.combat.battle.apcs.push(firewitch(&assets,[point[0],point[1],0],right)?);
        room.combat.battle.install_control(active.actor_id,None,0);
        room.combat.battle.update(&mut active.player,&room.world.collision_map,1,&[])?;
        room.combat.prepare_apc_views(&mut assets)?;
        let actor=&mut room.combat.battle.apcs[0];
        let key=match index {8090=>"a.key",8089=>"s.key",8094=>"d.key",40002=>"strike.key",_=>unreachable!()};
        let program=dnf_pvf::monster::ai::key::Program::parse(&assets.pvf.read(&format!("aicharacter/_weresist/magician/firewitch/key/{key}"))?)?;
        let spawn=program.0.into_iter().find_map(|op|if let dnf_pvf::monster::ai::key::Instruction::Create(s)=op {Some(s)}else{None}).unwrap();
        actor.ai.creations.clear();actor.ai.creations.push(spawn);
        room.combat.battle.create_apc_objects(&assets.pvf,&room.world.collision_map,&mut active.player,&[],1)?;
        let mut font=Font::new(assets.font()?)?;let mut hit=false;let mut last=None;let mut last_stuck=-1;
        let hp=active.player.runtime.hp.value;let mut frames=vec![];
        for now in (1..2102).step_by(10) {
            let actor=&mut room.combat.battle.apcs[0];
            actor.player.update(now,&Default::default(),None)?;actor.player.apply_notifications(None)?;
            active.player.update(now,&Default::default(),None)?;
            if !hit && index!=40002 && now>101 {
                if let Some((position,bounds))=actor.player.objects.instances.iter().filter(|o|o.definition.index==index && !o.dead)
                    .find_map(|o|o.attack_boxes().first().copied().map(|b|(o.position(),b)))
                    && position[2]<=100 {
                    active.player.runtime.physics.axes[0].position=(position[0]+if right {bounds[0]+bounds[3]/2}else{-bounds[0]-bounds[3]/2}) as f32;
                    active.player.runtime.physics.axes[1].position=(position[1]+bounds[1]+bounds[4]/2) as f32;
                    active.player.runtime.physics.axes[2].position=0.;
                    let packets=contacts(None,&mut actor.player,&mut active.player,&active.rules,&mut last,&mut last_stuck,None,None,now,&mut room.combat.battle.effects)?;
                    if let Some(packet)=packets.first() {assert!(!packet.stuck);hit=true;assert!(active.player.runtime.hp.value<hp);}
                }
            }
            actor.player.advance_particles(&assets.pvf)?;
            room.combat.battle.create_apc_objects(&assets.pvf,&room.world.collision_map,&mut active.player,&[],now)?;
            let phase=if now==1 {Some("start")}else if now==101 {Some("active")}else if now==2101 {Some("end")}else{None};
            if let Some(phase)=phase {
                let mut canvas=Canvas::new(640,480)?;let mut full_scene=room.scene(&mut assets,&mut font,&active)?;
                full_scene.render(&mut assets,&mut font,&mut canvas)?;
                let mut repeated=Canvas::new(640,480)?;full_scene.render(&mut assets,&mut font,&mut repeated)?;
                assert_eq!(canvas.pixels,repeated.pixels,"same Scene index{index} right{right} {phase}");
                if index==8090 && phase=="end" {
                    let glow=full_scene.document.controls.iter().enumerate().filter_map(|(i,c)|
                        matches!(c.parameters(),Ok(dnf_pvf::ui::Parameters::Animation{path}) if path.to_lowercase().contains("magefireglow")).then_some(i)).collect::<Vec<_>>();
                    assert!(!glow.is_empty(),"real 601 lacks MageFireGlow control");
                    for &i in &glow {full_scene.states[i].visible=false;}
                    let mut hidden=Canvas::new(640,480)?;full_scene.render(&mut assets,&mut font,&mut hidden)?;
                    assert!(canvas.pixels.iter().zip(&hidden.pixels).any(|(a,b)|a!=b),"MageFireGlow has no visible pixels facing{right}");
                    let path=out.join(format!("601-{right}-glow-hidden.png"));if path.exists(){std::fs::remove_file(&path)?;}hidden.save(&path)?;
                    for &i in &glow {full_scene.states[i].visible=true;}
                }
                let actor=&mut room.combat.battle.apcs[0];
                let instances=std::mem::take(&mut actor.player.objects.instances);let effects=std::mem::take(&mut actor.player.objects.effects);
                let particles=std::mem::take(&mut actor.player.particles.particles);
                let mut base=Canvas::new(640,480)?;let mut base_scene=room.scene(&mut assets,&mut font,&active)?;
                base_scene.render(&mut assets,&mut font,&mut base)?;
                let actor=&mut room.combat.battle.apcs[0];actor.player.objects.instances=instances;actor.player.objects.effects=effects;actor.player.particles.particles=particles;
                let pixels=canvas.pixels.iter().zip(&base.pixels).filter(|(a,b)|a!=b).count();
                if actor.player.objects.instances.is_empty() && actor.player.objects.effects.is_empty() && actor.player.particles.particles.is_empty() {
                    assert_eq!(pixels,0,"empty objects index{index} right{right} {phase}");
                }
                if index==8090 && phase=="end" && !right {
                    let signature=|s:&crate::scene::Scene|s.document.controls.iter().enumerate().map(|(i,c)|
                        serde_json::json!({"name":c.name,"parameters":format!("{:?}",c.parameters()),"state":s.states[i],
                            "visual":s.players[i].as_ref().map(|p|p.visual()),"scale":s.players[i].as_ref().map(|p|p.visual_scale),"mirrored":s.mirrored_animations.contains(&i)})).collect::<Vec<_>>();
                    std::fs::write(out.join("end-scenes.json"),serde_json::to_vec_pretty(&serde_json::json!({"full":signature(&full_scene),"base":signature(&base_scene)}))?)?;
                    let path=out.join("end-base.png");if path.exists(){std::fs::remove_file(&path)?;}base.save(&path)?;
                }
                let file=out.join(format!("{index}-{right}-{phase}.png"));if file.exists(){std::fs::remove_file(&file)?;}canvas.save(&file)?;
                rows.push(serde_json::json!({"index":index,"right":right,"phase":phase,"now":now,"object_pixels":pixels,"hit":hit,
                    "objects":actor.player.objects.instances.iter().map(|o|o.definition.index).collect::<Vec<_>>(),
                    "effects":actor.player.objects.effects.iter().map(|e|e.path).collect::<Vec<_>>(),
                    "particles":actor.player.particles.particles.len() }));
                frames.push(phase);
            }
        }
        assert_eq!(frames,["start","active","end"]);assert!(hit || index==40002,"no actual hit {index} {right}");
        assert!(rows.iter().filter(|r|r["index"]==index && r["right"]==right && r["phase"]!="end").any(|r|r["object_pixels"].as_u64().unwrap()>0),"no visible object {index} {right}");
    }}
    std::fs::write(out.join("objects.json"),serde_json::to_vec_pretty(&rows)?)?;Ok(())
}
