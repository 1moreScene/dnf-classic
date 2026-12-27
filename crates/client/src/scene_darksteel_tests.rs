//! 绘制提交门使用正式钢铁ANI及实际Canvas，离屏或隐藏不提前激活属性。
use crate::{assets::Assets,canvas::Canvas,font::Font,scene::Scene};
use anyhow::Result;
use dnf_pvf::ui::{Control,Document,Parameters};

/// 同一实例反复重绘只有一个激活位；左右镜像与未显示的控件分别执行实际绘制器。
#[test]
fn noirpera_darksteel_visible_draw_gate()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");let mut assets=Assets::open(&root)?;assets.mount("dungeon-event-resources.json")?;let mut font=Font::new(assets.font()?)?;
    let path="monster/cosmofiend/animation_darksteel/darksteelspeedweightgroundstart.ani";
    for (point,visible,alpha,expected) in [([320,240],true,255,true),([-2000,240],true,255,false),([320,240],false,255,false),([320,240],true,0,false)] {
        for mirrored in [false,true] {
            let mut scene=Scene::from_document("darksteel-draw",Document{encoding:"utf-8-bom",controls:vec![Control::new("ground",point,Parameters::Animation{path:path.into()})?]},&mut assets)?;
            scene.enable_wide_preview();
            let mut clock=dnf_game::animation::CNRDAnimation::new(assets.game_animation(path)?,0)?;clock.seek_to_frame(2,0)?;
            let id=crate::scene::ControlId(0);scene.sync_game_animation(id,&clock,mirrored,1.)?;scene.states[0].visible=visible;scene.states[0].alpha=alpha;
            let gate=dnf_game::action::DrawGate::default();scene.states[0].draw_gate=Some(gate.clone());
            let mut canvas=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut canvas)?;scene.render(&mut assets,&mut font,&mut canvas)?;
            assert_eq!(gate.active(),expected,"{point:?} {visible} {alpha} {mirrored}");
        }
    }
    Ok(())
}
