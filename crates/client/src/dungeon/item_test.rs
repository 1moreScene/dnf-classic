//! 以真实注册表、洛兰房间和物品控制端验证所有未过期的召唤模板。
use super::*;
use dnf_game::character::item_cool_time::StackableCoolTimes;
use dnf_protocol::dungeon::Notification;

/// 逐件安装，按原时钟推进召唤阵，验证战斗对象、NPC 显示和到期时间。
#[test]
#[ignore]
fn consumable_summons() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut actor) = meteor_test::setup(&mut assets, 0)?;
    let mut font = crate::font::Font::new(assets.font()?)?;
    let mut canvas = crate::canvas::Canvas::new(640, 480)?;
    let pvf = &assets.pvf;
    scene.await_finish()?;
    scene.confirm(
        &assets,
        &MapCatalog::load(pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let mut counts = [0usize; 4];
    let mut ids = Vec::new();
    for (&id, stk) in &actor.catalog.1.stackables {
        let Some(c) = stk.consumable.as_ref() else {
            continue;
        };
        let kind = if c.npc.is_some() {
            2
        } else if c.experience.is_some() {
            3
        } else {
            usize::from(c.summon.unwrap().apc)
        };
        counts[kind] += 1;
        if stk.usable_in_dungeon(id, 60, dnf_game::inventory::unix_seconds()) {
            ids.push(id);
        }
    }
    assert_eq!(counts, [25, 31, 1, 16]);
    assert_eq!(ids.len(), 59);
    let mut errors = Vec::new();
    let mut times = StackableCoolTimes::default();
    for id in ids {
        let run = (|| -> Result<()> {
            let pvf = &assets.pvf;
            scene.used_stackable(&mut actor, pvf, id, 0, &mut times)?;
            let c = actor.catalog.1.stackables[&id].consumable.as_ref().unwrap();
            if let Some(s) = c.summon {
                let count = scene.combat.battle.apcs.len();
                scene.update_auras(&mut actor, pvf, 0)?;
                scene.update_auras(&mut actor, pvf, 1500)?;
                ensure!(
                    scene
                        .summons
                        .0
                        .iter()
                        .any(|m| m.index == s.index && m.in_battle),
                    "no battle object"
                );
                if s.apc {
                    ensure!(
                        scene.combat.battle.apcs.len() == count + 1,
                        "APC not installed"
                    );
                }
            } else if c.npc.is_some() {
                let npc = scene.npcs.last_mut().context("NPC not installed")?;
                npc.advance(1000)?;
                ensure!(npc.end == 300000, "wrong NPC end time");
            } else if let Some(e) = c.experience {
                let mut ui = crate::game_ui::GameUi::default();
                ui.item_effects.insert(id, e.duration_ms);
                scene.status_hud.experience = ui.experience_percent(&mut assets)?;
                ensure!(scene.status_hud.experience == Some(100), "wrong rate");
            }
            scene.scene(&mut assets, &mut font, &actor)?.render(
                &mut assets,
                &mut font,
                &mut canvas,
            )?;
            if !scene.npcs.is_empty() {
                scene.advance_npcs(299999)?;
                assert_eq!(scene.npcs.len(), 1);
                scene.advance_npcs(300000)?;
                assert!(scene.npcs.is_empty());
            }
            Ok(())
        })();
        if let Err(e) = run {
            errors.push(format!("{id}: {e:#}"));
        }
        scene.summons = Default::default();
        scene.combat.battle.apcs.clear();
        scene.npcs.clear();
        scene.status_hud = Default::default();
    }
    assert!(errors.is_empty(), "{errors:#?}");
    Ok(())
}
