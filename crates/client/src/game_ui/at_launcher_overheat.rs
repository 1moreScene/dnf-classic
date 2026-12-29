//! 93 的技能面板封印、重绘和 1A 必须使用同一个正式学习槽。
use super::*;
use crate::{font::Font, game_ui::GameUi};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket};

/// 以技能面板已登记的 93 按原 UI 流程先封印再恢复，核对像素、技能标志和控制席消息。
#[test]
fn at_launcher_overheat_panel() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    GameUi::mount(&mut assets)?;
    assets.mount("at_launcher-resources.json")?;
    // Characters::new 和正式房间已挂载共用两帧 passive_sealing.img 的原清单。
    assets.mount("battle-mage-resources.json")?;
    let mut actor = PlayerCharacter::load_job(&assets.pvf, 5, [300., 230., 0.], 3, 0, 60, 2)?;
    actor.install_skills(&assets.pvf, &[[93, 5]])?;
    let identity = [0x111, 10000];
    actor.runtime.network_identity = Some(identity);
    actor.objects.install_scene(identity, false, [].into());
    let slot = actor
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|s| *s == Some(93))
        .context("未分配超温重火器技能槽")? as u8;
    let mut scene = Scene::from_document(
        "at_launcher",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.panel_skill_slot(&mut assets, slot, [310, 202])?;
    let mut font = Font::new(assets.font()?)?;
    let mut retained = Canvas::desktop()?;
    let mut open = None;
    for (step, sealed) in [false, true, false].into_iter().enumerate() {
        if step != 0 {
            assert!(scene.toggle_skill_command(&mut actor, slot, 93)?);
        }
        scene.update_skill_slots(&mut actor)?;
        let s = &actor.runtime.skills.skills[&93];
        assert_eq!(s.sealed, sealed);
        assert!(!s.command_blocked);
        let icon = scene
            .skill_slots
            .values()
            .find(|entry| entry.slot == slot)
            .and_then(|entry| entry.icon.as_ref())
            .context("缺少超温重火器图标")?;
        assert_eq!((icon.id, icon.function_seal), (93, Some(sealed)));
        let mut out = vec![];
        actor.apply_notifications(Some(&mut out))?;
        let effects = out
            .iter()
            .filter(|msg| msg.opcode == CHANGE_SKILL_EFFECT)
            .map(|msg| SkillEffectPacket::<1>::decode_body(&msg.body))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(effects.len(), usize::from(step > 0));
        if let Some(p) = effects.first() {
            assert_eq!(
                (p.identity, p.skill, p.data),
                (identity, 93, [u8::from(sealed)])
            );
        }
        let mut full = Canvas::desktop()?;
        assert_eq!((full.width, full.height), (854, 480));
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        scene.render(&mut assets, &mut font, &mut full)?;
        assert!(retained.pixels == full.pixels);
        if let Some(dir) = std::env::var_os("DNF_AT_LAUNCHER_FRAMES") {
            std::fs::create_dir_all(&dir)?;
            full.save(&std::path::PathBuf::from(dir).join(format!("93-panel-{step}.png")))?;
        }
        if let Some(ref original) = open {
            assert_eq!(original == &full.pixels, !sealed);
        } else {
            open = Some(full.pixels);
        }
    }
    Ok(())
}
