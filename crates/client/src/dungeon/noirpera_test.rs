//! 诺伊佩拉原生物件经过正式资源挂载、对象生命周期与软件绘制；不用桌面操作代替回归。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::passive_object::ObjectDefinition;

/// 用15608原AIC的a.key创建8090，再由实际物件生命周期生成601；保留同一MOB实例及来源装备。
fn ador_scene(assets:&mut Assets,right:bool)->Result<(DungeonScene,ActiveCharacter,[i32;2])> {
    use dnf_game::{ai_character::Scripts,dungeon::battle::Apc};
    use dnf_protocol::{dungeon::MapMonster,party::Party,peer::{MotionPacket,ObjectMessage}};
    use std::sync::Arc;
    let (mut scene,mut active)=room_fixture_test::setup(assets,0)?;
    assets.mount("dungeon-event-resources.json")?;assets.mount("dungeon-noirpera-apc-resources.json")?;
    scene.combat.battle.monsters.clear();
    let point=scene.world.ground_position([300,360]);let pvf=&assets.pvf;
    let values=dnf_pvf::monster::ai::OperatingValues::load(pvf)?;
    let scripts=Arc::new(Scripts::load(pvf,&values,"aicharacter/_weresist/magician/firewitch/body.aic",0)?);
    let info=MapMonster{prefix:0,list_index:0,monster_unique_id:30000,monster_index:15608,
        monster_level:scripts.character.profile.identity.level,monster_type:5,is_box_monster:0,box_index:0};
    let mut apc=Apc::from_scripts(pvf,&dnf_pvf::equipment::Catalog::load_runtime(pvf)?,
        &dnf_game::character::equipment::EquipmentRules::load(pvf)?,scripts,info,[point[0],point[1],0],100,0)?;
    apc.player.runtime.resources.facing=if right {dnf_game::character::movement::MovementDirection::Right}else{dnf_game::character::movement::MovementDirection::Left};
    scene.combat.battle.apcs.push(apc);scene.combat.battle.install_control(active.actor_id,None,0);
    scene.combat.battle.update(&mut active.player,&scene.world.collision_map,1,&[])?;
    let program=dnf_pvf::monster::ai::key::Program::parse(&pvf.read("aicharacter/_weresist/magician/firewitch/key/a.key")?)?;
    let spawn=program.0.into_iter().find_map(|op|if let dnf_pvf::monster::ai::key::Instruction::Create(s)=op{Some(s)}else{None}).context("firewitch a.key creation")?;
    let actor=&mut scene.combat.battle.apcs[0];actor.ai.creations.clear();actor.ai.creations.push(spawn);
    scene.combat.battle.create_apc_objects(pvf,&scene.world.collision_map,&mut active.player,&[],1)?;
    let mut hit=false;let mut last=None;let mut last_stuck=-1;
    for now in (1..2102).step_by(10) {
        let actor=&mut scene.combat.battle.apcs[0];actor.player.update(now,&Default::default(),None)?;actor.player.apply_notifications(None)?;
        active.player.update(now,&Default::default(),None)?;
        if !hit && now>101 {
            if let Some((position,bounds))=actor.player.objects.instances.iter().filter(|o|o.definition.index==8090 && !o.dead)
                .find_map(|o|o.attack_boxes().first().copied().map(|b|(o.position(),b))) && position[2]<=100 {
                active.player.runtime.physics.axes[0].position=(position[0]+if right {bounds[0]+bounds[3]/2}else{-bounds[0]-bounds[3]/2}) as f32;
                active.player.runtime.physics.axes[1].position=(position[1]+bounds[1]+bounds[4]/2) as f32;
                active.player.runtime.physics.axes[2].position=0.;
                let packets=apc::contacts(None,&mut actor.player,&mut active.player,&active.rules,&mut last,&mut last_stuck,None,None,now,&mut scene.combat.battle.effects)?;
                if let Some(packet)=packets.first() {assert!(!packet.stuck);hit=true;}
            }
        }
        actor.player.advance_particles(pvf)?;
        scene.combat.battle.create_apc_objects(pvf,&scene.world.collision_map,&mut active.player,&[],now)?;
    }
    assert!(hit,"8090实际接触后才审阅后继601反馈");
    assert_eq!(scene.combat.battle.monsters.len(),1);assert_eq!(scene.combat.battle.monsters[0].info.monster_index,601);
    scene.combat.prepare_apc_views(assets)?;
    scene.combat.battle.install_control(22,Some(Party{id:1,title:0,capacity:4,
        members:[Some(active.actor_id),Some(22),None,None],leader:0}),2102);
    let id=scene.combat.battle.monsters[0].identity();
    assert!(scene.combat.battle.receive_object(active.actor_id,ObjectMessage::Motion(MotionPacket{
        object:id,owner:[0x111,active.actor_id],room:[0;2],position:[point[0] as f32,point[1] as f32,0.],
        velocity:[0.;3],acceleration:[0;3],remaining:[-1;3],direction:right.into()}),&scene.world.collision_map)?);
    Ok((scene,active,point))
}

/// 正式1Dh建立两个命令图形；双朝向、移动跟随、源注销及结束分别通过同Scene隐藏差分验证。
#[test]
fn noirpera_ador_command_scene()->Result<()> {
    use dnf_protocol::peer::{MonsterMessagePacket,MotionPacket,ObjectMessage};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out=root.join("artifacts/noirpera/render/ador");std::fs::create_dir_all(&out)?;
    let mut assets=Assets::open(&root.join("dnf-client"))?;let mut rows=Vec::new();
    for right in [false,true] {
        let (mut room,mut active,point)=ador_scene(&mut assets,right)?;
        let id=room.combat.battle.monsters[0].identity();
        let packet=MonsterMessagePacket {object:id,controller:active.actor_id,command:0x0e,
            arguments:vec![id[0].into(),id[1].into(),0x111,active.actor_id.into()]};
        assert!(room.combat.battle.receive_monster_message(active.actor_id,&packet,&room.world.collision_map,&mut active.player,3000)?);
        let effects=&room.combat.battle.monsters[0].objects.effects;
        assert_eq!(effects.len(),2);
        let shortest=effects.iter().map(|e|e.animation.clip.duration_ms()).min().unwrap();
        let longest=effects.iter().map(|e|e.animation.clip.duration_ms()).max().unwrap();assert!(shortest>3);
        let mut font=Font::new(assets.font()?)?;
        for (phase,time) in [("start",3000),("active",3000+shortest/3),("retired",3000+shortest*2/3),("end",3001+longest)] {
            if phase=="active" {
                assert!(room.combat.battle.receive_object(active.actor_id,ObjectMessage::Motion(MotionPacket {
                    object:id,owner:[0x111,active.actor_id],room:[0;2],position:[(point[0]+40) as f32,point[1] as f32,0.],
                    velocity:[0.;3],acceleration:[0;3],remaining:[-1;3],direction:right.into()}),&room.world.collision_map)?);
            }
            let monster=&mut room.combat.battle.monsters[0];let position=monster.position();
            monster.objects.advance(time,position,!monster.acknowledged)?;
            if phase=="active" {assert!(monster.objects.effects.iter().all(|e|e.position[0]==point[0]+40));}
            let mut scene=room.scene(&mut assets,&mut font,&active)?;
            let controls=scene.document.controls.iter().enumerate().filter_map(|(i,c)|
                matches!(c.parameters(),Ok(dnf_pvf::ui::Parameters::Animation{path}) if path.to_ascii_lowercase().contains("commoneffect/animation/command")).then_some(i)).collect::<Vec<_>>();
            if phase=="end" {assert!(controls.is_empty());}else{assert_eq!(controls.len(),2);}
            let mut full=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut full)?;
            for &i in &controls {scene.states[i].visible=false;}
            let mut hidden=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut hidden)?;
            let pixels=full.pixels.iter().zip(&hidden.pixels).filter(|(a,b)|a!=b).count();
            if phase=="active" || phase=="retired" {assert!(pixels>0,"{phase} right{right}");}
            if phase=="end" {assert_eq!(pixels,0);}
            let path=out.join(format!("command-{right}-{phase}.png"));if path.exists(){std::fs::remove_file(&path)?;}full.save(&path)?;
            rows.push(serde_json::json!({"right":right,"phase":phase,"time":time,"visible_pixels":pixels}));
            if phase=="active" {room.combat.battle.monsters[0].confirm_death()?;}
        }
    }
    std::fs::write(out.join("command.json"),serde_json::to_vec_pretty(&rows)?)?;Ok(())
}

/// 根刺和落石分别绘制起手、持续及回收阶段，两种朝向均检查对象自身确实产生像素。
#[test]
fn noirpera_native_objects_scene() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/noirpera/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root)?;
    let mut results = Vec::new();
    for index in [30351, 30069] {
        for right in [false, true] {
            let (room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            assets.mount("dungeon-event-resources.json")?;
            let mut font = Font::new(assets.font()?)?;
            let [x, y] = room.world.ground_position([300, 340]);
            let definition = std::sync::Arc::new(ObjectDefinition::load(&assets.pvf, index)?);
            active.player.objects.create_stationary(
                definition,
                [x, y, 0],
                right,
                58,
                0,
                (0xFFFE, Some(42)),
            )?;
            let a = active.player.objects.instances[0]
                .animation
                .as_ref()
                .context("missing native clip")?;
            let mid = a.GetFrameStartTime(if index == 30351 { 1 } else { 7 }) + 1;
            let end = if index == 30351 {
                a.GetFrameStartTime(2)
            } else {
                a.clip.duration_ms()
            };
            let mut visible = 0;
            for (phase, now) in [("start", 0), ("active", mid), ("end", end + 1)] {
                active.player.update(now, &Default::default(), None)?;
                let mut canvas = Canvas::mobile()?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut canvas,
                )?;
                let objects = std::mem::take(&mut active.player.objects.instances);
                let mut base = Canvas::mobile()?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut base,
                )?;
                let count = canvas
                    .pixels
                    .iter()
                    .zip(&base.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                active.player.objects.instances = objects;
                if count > 0 {
                    visible += 1;
                }
                if phase == "end" {
                    assert!(active.player.objects.instances.is_empty());
                }
                let face = if right { "right" } else { "left" };
                let path = out.join(format!("{index}-{face}-{phase}.png"));
                if path.exists() {
                    std::fs::remove_file(&path)?;
                }
                canvas.save(&path)?;
                results.push(serde_json::json!({"index":index,"right":right,"phase":phase,"time":now,"visible_pixels":count}));
            }
            assert!(visible > 0, "{index} right={right}");
        }
    }
    std::fs::write(
        out.join("native-objects.json"),
        serde_json::to_vec_pretty(&results)?,
    )?;
    Ok(())
}
