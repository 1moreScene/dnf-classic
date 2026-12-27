//! 30502 的6C11D0额外绘制经真实封印门、布兰兹发射与公共地面图像进入Canvas。
use super::*;
use crate::canvas::{Canvas, SpriteStyle};
use crate::font::Font;
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
use dnf_pvf::ui::{Document, Parameters};

/// 隔离真实场景生成的标记，按原图首帧、effect2与零高度锚点核对整帧及边缘局部重绘。
fn check(assets:&mut Assets,font:&mut Font,control:&dnf_pvf::ui::Control,point:[i32;2])->Result<()> {
    let sprite=assets.sprite("Monster/FlyingMonsterMark.img",0)?;
    assert_eq!((sprite.width,sprite.height,sprite.trim),(33,13,[236,254]));
    let mut scene=Scene::from_document("fireball-mark",Document{encoding:"utf-8-bom",controls:vec![control.clone()]},assets)?;
    let id=scene.id(0)?;assert_eq!(scene.state(id)?.position,[point[0]-252,point[1]-260]);
    scene.enable_wide_preview();
    let view = scene.screen_view();
    for x in [view.left, view.left + view.width - 1, point[0]] {
        let at=[x-252,point[1]-260];scene.set_position(id,at)?;
        let mut expected=Canvas::mobile()?;scene.set_visible(id,false)?;scene.render(assets,font,&mut expected)?;
        scene.set_visible(id,true)?;expected.sprite_styled(&sprite,[at[0]+expected.ime_origin_x(),at[1]],SpriteStyle{effect:2,..Default::default()});
        let mut actual=Canvas::mobile()?;actual.begin_frame();scene.render_frame(assets,font,&mut actual)?;actual.finish_frame();
        assert_eq!(expected.pixels,actual.pixels,"mark screen x={x}");
        assert!(actual.pixels.iter().any(|&p|p!=actual.pixels[0]));
    }
    Ok(())
}

/// 原封印门产生1050，普通05选槽3，再让本机实际发射；两朝向保留起手、飞行与1800ms回收。
#[test]
fn noirpera_braze_fireball_ground_mark_canvas()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out=root.join("artifacts/noirpera/render/fireball-mark");std::fs::create_dir_all(&out)?;
    let mut assets=Assets::open(&root.join("dnf-client"))?;let mut font=Font::new(assets.font()?)?;let mut rows=vec![];
    for right in [false,true] {
        let (mut room,mut active)=noirpera_fire_aura_test::setup(&mut assets,right)?;
        let source=room.combat.battle.monsters[0].identity();
        assert!(room.combat.battle.receive_object(11,ObjectMessage::State(SetStatePacket{
            network_id:source[0],object_id:source[1],state:8,arguments:vec![3]}),&room.world.collision_map)?);
        room.combat.battle.install_control(active.actor_id,None,3);
        let mut object=None;let mut seen=[false;3];
        for now in (4..6505).step_by(10) {
            active.player.update(now,&Default::default(),Some(&room.world.collision_map))?;
            room.combat.battle.update(&mut active.player,&room.world.collision_map,now,&[])?;
            let m=&room.combat.battle.monsters[0];
            if object.is_none() {object=m.objects.instances.iter().find(|o|!o.dead && o.definition.index==30502).map(|o|o.id);}
            let Some(id)=object else {continue;};
            let o=m.objects.instances.iter().find(|o|o.id==id && !o.dead);
            let phase=match o {
                Some(o) if o.animation_path().ends_with("fireballstart.ani")=>0,
                Some(_)=>1,None=>2,
            };
            if std::mem::replace(&mut seen[phase],true){continue;}
            let position=o.map(|o|{assert_eq!(o.motion.right,right);assert!(o.shows_flying_monster_mark());o.position()});
            let mut scene=room.scene(&mut assets,&mut font,&active)?;
            let name=format!("flying-monster-mark-mob-{}-{}-{id}",source[0],source[1]);
            let controls=scene.document.controls.iter().enumerate().filter(|(_,c)|c.name==name).map(|(i,c)|(i,c.clone())).collect::<Vec<_>>();
            assert_eq!(controls.len(),usize::from(phase!=2),"right={right} phase={phase}");
            if let (Some([x,y,z]),[(index,control)])=(position,controls.as_slice()) {
                assert!(z>0,"the body is airborne while the mark stays on the ground");
                let Parameters::Image(image)=scene.parameters(scene.id(*index)?)? else {anyhow::bail!("mark is not image");};
                assert_eq!((image.sprite.frame,image.effect),(0,2));
                let at=room.world.screen_position([x,y,0],Layer::Normal);check(&mut assets,&mut font,control,at)?;
            }
            let mut full=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut full)?;
            let path=out.join(format!("{right}-{phase}.png"));if path.exists(){std::fs::remove_file(&path)?;}full.save(&path)?;
            rows.push(serde_json::json!({"right":right,"phase":phase,"now":now,"object":id,"position":position,"marks":controls.len()}));
            if phase==2 {break;}
        }
        assert_eq!(seen,[true;3],"actual fireball lifecycle right={right}");
    }
    std::fs::write(out.join("frames.json"),serde_json::to_vec_pretty(&rows)?)?;Ok(())
}
