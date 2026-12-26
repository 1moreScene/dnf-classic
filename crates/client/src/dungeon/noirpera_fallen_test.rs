//! 诺伊佩拉原封印门召唤1006，再由真实动作创建魔杖/睡眠，验证命中与正式绘制。
use super::*;
use crate::{canvas::Canvas,font::Font};
use dnf_protocol::{dungeon::{MapCreateInfo,MapInfo,MapMonster},party::Party,
    peer::{MotionPacket,ObjectMessage,SetStatePacket}};

/// 原60036的八行民兵先结束，实际30528门消耗耐久后经通用16工厂生成四个普通1006。
fn setup(assets:&mut Assets,slot:i32,right:bool)->Result<(DungeonScene,ActiveCharacter,[u16;2])> {
    let (mut scene,mut active)=benchmark_room::setup_level(assets,0,1,(5,1502),27675,60)?;
    let maps=MapCatalog::load(&assets.pvf)?;let map=&maps.maps[&60036];
    let room=scene.entry.loading_room()?;room.map_index=60036;
    let monsters=(0u8..100).filter_map(|i|map.map.dungeon.placement(i).map(|row|(i,row)))
        .map(|(i,row)|Ok(MapMonster{prefix:0,list_index:i,monster_unique_id:10000+u16::from(i),
            monster_index:row.index.try_into()?,monster_level:58,monster_type:0,is_box_monster:0,box_index:0})).collect::<Result<Vec<_>>>()?;
    assert_eq!(monsters.len(),8);room.start.info=MapInfo::Create(MapCreateInfo{map_index:60036,monsters,items:vec![],hell_enabled:1});
    room.collision=dnf_game::world::CNRDMap::load(&assets.pvf,&map.path,&map.map)?;
    scene.world=MapScene::load_dungeon(assets,&maps,room)?;
    scene.combat=combat::RoomCombat::load(assets,&maps,room,false,0)?;
    scene.combat.battle.install_control(active.actor_id,None,0);scene.bind_map_contents(&active)?;
    scene.world.advance_traps(&assets.pvf,0,[].into(),false,None)?;
    for m in &mut scene.combat.battle.monsters {m.confirm_death()?;}
    let traps=&mut scene.world.traps.as_mut().context("Noire seal room has no MAP objects")?.world;
    scene.combat.battle.update_map_summons(&assets.pvf,&scene.world.collision_map,&mut active.player,traps,1)?;
    let gate=traps.instances.iter_mut().find(|o|o.definition.index==30528).context("original 30528 absent")?;
    gate.damage(gate.hp.context("seal HP not bound")?,true,1)?;
    assert!(scene.combat.battle.update_map_summons(&assets.pvf,&scene.world.collision_map,&mut active.player,traps,2)?);
    let guardians=scene.combat.battle.monsters.iter().filter(|m|m.info.monster_index==1006).map(|m|m.identity()).collect::<Vec<_>>();
    assert_eq!(guardians.len(),4);let source=guardians[0];
    for m in &mut scene.combat.battle.monsters {if m.identity()!=source {m.confirm_death()?;}}
    let point=scene.world.ground_position([320,340]);scene.world.follow_world(point);
    // 普通04/05还原所选动作，随后正式归属交接使同一原工厂实例负责生产；不替换模板或动画。
    scene.combat.battle.install_control(active.actor_id,Some(Party{id:1,title:0,capacity:2,
        members:[Some(22),Some(active.actor_id),None,None],leader:0}),2);
    assert!(scene.combat.battle.receive_object(22,ObjectMessage::Motion(MotionPacket{object:source,owner:[0x111,22],room:[0;2],
        position:[point[0] as f32,point[1] as f32,0.],velocity:[0.;3],acceleration:[0;3],remaining:[-1;3],direction:right.into()}),&scene.world.collision_map)?);
    assert!(scene.combat.battle.receive_object(22,ObjectMessage::State(SetStatePacket{network_id:source[0],object_id:source[1],state:8,arguments:vec![slot]}),&scene.world.collision_map)?);
    scene.combat.battle.install_control(active.actor_id,None,2);
    let target=[point[0]+if right {150}else{-150},point[1],0];
    let r=&mut active.player.runtime;r.attributes.set_base("[hp max]",1_000_000)?;r.assign_hp(1_000_000,true);
    r.attributes.set_base("[stuck resistance]",-100_000)?;r.damage.clock=||0;r.attack_enabled=false;
    for (axis,value) in r.physics.axes.iter_mut().zip(target) {axis.position=value as f32;axis.velocity=0.;}
    active.player.update(2,&Default::default(),None)?;
    Ok((scene,active,source))
}

/// 同一Scene只隐藏所选真实OBJ及其附层，重复渲染不改变动作或额外制造攻击。
fn capture(room:&DungeonScene,active:&ActiveCharacter,assets:&mut Assets,font:&mut Font,prefix:&str,
    out:&std::path::Path,right:bool,index:u32,phase:&str)->Result<usize> {
    let mut scene=room.scene(assets,font,active)?;let mut full=Canvas::new(640,480)?;scene.render(assets,font,&mut full)?;
    let mut repeated=Canvas::new(640,480)?;scene.render(assets,font,&mut repeated)?;assert_eq!(full.pixels,repeated.pixels);
    for (i,c) in scene.document.controls.iter().enumerate() {if c.name==prefix || c.name.starts_with(&format!("{prefix}-")) {scene.states[i].visible=false;}}
    let mut hidden=Canvas::new(640,480)?;scene.render(assets,font,&mut hidden)?;
    let pixels=full.pixels.iter().zip(&hidden.pixels).filter(|(a,b)|a!=b).count();
    let path=out.join(format!("{index}-{right}-{phase}.png"));if path.exists(){std::fs::remove_file(&path)?;}full.save(&path)?;Ok(pixels)
}

/// 普通命中的HitLayers独立于霸体明灭，差分保留地图、施法者与刚生成的OBJ。
fn feedback(room:&mut DungeonScene,active:&mut ActiveCharacter,assets:&mut Assets,font:&mut Font,
    out:&std::path::Path,right:bool,index:u32)->Result<usize> {
    let tag=if index==30505 {"BLUNT_HIT"}else{"R_STAFF_HIT"};
    assert!(active.player.runtime.resources.outputs.iter().any(|o|matches!(o,
        dnf_game::character::runtime_resources::ActionOutput::SoundResource(sound) if sound==tag)));
    let mut full=Canvas::new(640,480)?;room.scene(assets,font,active)?.render(assets,font,&mut full)?;
    let impacts=std::mem::take(&mut room.combat.impacts);
    let mut hidden=Canvas::new(640,480)?;room.scene(assets,font,active)?.render(assets,font,&mut hidden)?;
    room.combat.impacts=impacts;
    let pixels=full.pixels.iter().zip(&hidden.pixels).filter(|(a,b)|a!=b).count();
    let path=out.join(format!("{index}-{right}-feedback.png"));if path.exists(){std::fs::remove_file(&path)?;}full.save(&path)?;Ok(pixels)
}

/// 两朝向沿封印门→1006→原动作→OBJ→实际玩家反馈，分别检查起手、持续与独立生命周期退出。
#[test]
fn noirpera_fallen_actual_seal_canvas()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");let out=root.join("artifacts/noirpera/render/fallen");
    std::fs::create_dir_all(&out)?;let mut assets=Assets::open(&root.join("dnf-client"))?;let mut rows=vec![];
    for (slot,index) in [(4,30505u32),(5,30504)] {for right in [false,true] {
        let (mut room,mut active,source)=setup(&mut assets,slot,right)?;let mut font=Font::new(assets.font()?)?;
        let initial=active.player.runtime.hp.value;let mut identity=None;let mut started=None;let mut phases=vec![];let mut hit=false;let mut sleep=false;let mut hit_feedback=false;
        for now in (3..15004).step_by(10) {
            active.player.update(now,&Default::default(),Some(&room.world.collision_map))?;
            room.combat.battle.update(&mut active.player,&room.world.collision_map,now,&[])?;
            active.player.advance_particles(&assets.pvf)?;
            room.combat.impacts.advance(room.combat.battle.effects.drain(..),&mut assets,now)?;
            let m=room.combat.battle.monsters.iter().find(|m|m.identity()==source).context("original guardian lost")?;
            if identity.is_none() && let Some(o)=m.objects.instances.iter().find(|o|o.definition.index==index && !o.dead) {
                if index == 30505 {
                    // 4AA444 先把怪物等级加到基础槽。实际命中仍需经过 4BA9B0 的异常判定。
                    let sleep_level = |attack: &dnf_game::attack::AttackInfo| {
                        attack.active_status.iter()
                            .find(|s| s.status == dnf_game::character::active_status::ActiveStatus::Sleep as i32)
                            .map(|s| s.level)
                    };
                    let level = i32::from(m.info.monster_level);
                    assert!(level > 0);
                    assert_eq!(o.definition.attack.as_ref().and_then(sleep_level), Some(0));
                    assert_eq!(o.attack.as_ref().and_then(sleep_level), Some(level));
                }
                identity=Some(o.id);started=Some(now);
            }
            let alive=identity.is_some_and(|id|m.objects.instances.iter().any(|o|o.id==id && !o.dead));
            hit|=active.player.runtime.hp.value<initial;
            sleep|=active.player.runtime.has_active_status(dnf_game::character::active_status::ActiveStatus::Sleep);
            if hit && !hit_feedback {
                let pixels=feedback(&mut room,&mut active,&mut assets,&mut font,&out,right,index)?;
                assert!(pixels>0,"original {index} hit feedback has no visible pixels");hit_feedback=true;
                rows.push(serde_json::json!({"index":index,"right":right,"phase":"feedback","now":now,"pixels":pixels}));
            }
            if let (Some(id),Some(at))=(identity,started) {
                let phase=if phases.is_empty(){Some("start")}
                    else if now>=at+60 && alive && !phases.contains(&"active"){Some("active")}
                    else if !alive && !phases.contains(&"end"){Some("end")}else{None};
                if let Some(phase)=phase {
                    let prefix=format!("mob-{}-{}-object-{id}",source[0],source[1]);
                    let pixels=capture(&room,&active,&mut assets,&mut font,&prefix,&out,right,index,phase)?;
                    assert_eq!(pixels>0,phase!="end","{index} {right} {phase}");phases.push(phase);
                    rows.push(serde_json::json!({"index":index,"right":right,"phase":phase,"now":now,"pixels":pixels,
                        "hp":active.player.runtime.hp.value,"hit":hit,"sleep":sleep,"source":source}));
                }
                if phases.contains(&"end"){break;}
            }
        }
        assert_eq!(phases,["start","active","end"]);assert!(hit,"original {index} did not hit actual player");
    }}
    std::fs::write(out.join("frames.json"),serde_json::to_vec_pretty(&rows)?)?;Ok(())
}
