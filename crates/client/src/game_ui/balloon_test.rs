/// 用 50074 的原版中文词条和 Popup 图集验证真实怪物绘制路径、双标识与到期清除。
#[test]
fn monster_guard_balloon_canvas() -> Result<()> {
    use crate::canvas::Canvas;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let text = dnf_pvf::character::TextValue::reference("<7::speech_on_situation_1752>")?;
    let line = assets.optional_script_text(&text)?.expect("missing guard speech");
    assert_eq!(line, "嘿嘿，我不会傻愣着让你打！");
    for (id, expected) in [(610, "有人砸场子啦！！"), (615, "兄弟们抄家伙啊！")] {
        let text = dnf_pvf::character::TextValue::reference(&format!("<7::speech_on_situation_{id}>"))?;
        assert_eq!(assets.optional_script_text(&text)?.as_deref(), Some(expected));
    }
    let mut balloon = MessageBalloon::default();
    balloon.show(&line);
    assert!(balloon.update(100));
    let mut scene = Scene::from_document("monster", dnf_pvf::ui::Document {
        encoding: "utf-8-bom", controls: vec![],
    }, &mut assets)?;
    scene.enable_wide_preview();
    let mut blank = Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut blank)?;
    balloon.draw_object(&mut scene, &mut assets, &mut font, [0x211, 7], [310, 230])?;
    assert!(!scene.find_all("balloon:529:7:text:0").is_empty());
    let mut shown = Canvas::mobile()?;
    scene.render(&mut assets, &mut font, &mut shown)?;
    assert!(blank.pixels != shown.pixels);
    balloon.update(3099);
    assert!(!balloon.empty());
    assert!(balloon.update(3100));
    assert!(balloon.empty());
    Ok(())
}
