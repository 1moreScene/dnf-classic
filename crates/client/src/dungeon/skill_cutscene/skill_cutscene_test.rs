use super::*;
use crate::{
    canvas::Canvas,
    dungeon::equipment::tests::{party_room, transfer},
    font::Font,
};
use dnf_game::{character::weapon::SwordmanWeapon, input::BindingInputContext};
use dnf_protocol::{inventory::Item, peer::USE_SKILL};
use std::path::Path;

/// 原版六职业的全部登记项都要可读，频道限制、未知技能和中途关闭用同一套消费者。
#[test]
fn skill_cutscene_table() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut cut = CNRDSkillCutScene::load(&mut assets)?;
    assert_eq!(cut.rows.len(), 46);
    assert_eq!(cut.rows.iter().filter(|r| r.onair_only).count(), 22);
    let mut player = PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 1)?;
    for i in 0..cut.rows.len() {
        let r = &cut.rows[i];
        let clip = assets.animation(&r.ani_file)?;
        assert_eq!(clip.frames.len(), 1);
        let (image, n) = clip.frames[0].image.as_ref().unwrap();
        assert!(!assets.sprite(image, *n)?.pixels.is_empty());
        let restricted = r.onair_only;
        let skill = r.skill;
        player.skill_environment.job = r.job;
        for on_air in [false, true] {
            player.effects.skill_cutscenes.extend([
                (0, MovementDirection::Left),
                (skill, MovementDirection::Right),
            ]);
            cut.collect(&mut player);
            cut.advance(&mut assets, 0, on_air, 0)?;
            assert_eq!(
                cut.current.as_ref().map(|p| p.row),
                (!restricted || on_air).then_some(i)
            );
            assets.options.game.0[GameSettings::SKILL_CUTSCENE] = 0;
            player
                .effects
                .skill_cutscenes
                .push((skill, MovementDirection::Right));
            cut.collect(&mut player);
            cut.advance(&mut assets, 10, on_air, 0)?;
            assets.options.game.0[GameSettings::SKILL_CUTSCENE] = 1;
            assert!(cut.pending.is_empty());
            cut.advance(&mut assets, 1501, on_air, 0)?;
            assert!(cut.current.is_none());
        }
    }
    Ok(())
}

/// 暴风式从快捷键和无色消耗进入本机回放，同一份可靠通知到达队友，校验入场、回弹、停留和退出。
#[test]
fn skill_cutscene_hundred() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut local) = party_room(&mut assets, 10, 0)?;
    let peer = &mut room.others[0].active.player;
    peer.install_skills(&assets.pvf, &[[86, 1]])?;
    let identity = peer.runtime.network_identity;
    let mut retained = Canvas::mobile()?;
    for (amount, facing) in [
        (4, MovementDirection::Right),
        (5, MovementDirection::Right),
        (5, MovementDirection::Left),
    ] {
        let mut caster = PlayerCharacter::load_job(
            &assets.pvf,
            0,
            [0.; 3],
            SwordmanWeapon::LightSword.index(),
            0,
            60,
            1,
        )?;
        caster.runtime.network_identity = identity;
        caster.install_skills(&assets.pvf, &[[86, 1]])?;
        caster.runtime.resources.facing = facing;
        caster.skill_environment.inventory.observe(&Item {
            slot: 169,
            id: 3037,
            additional: amount,
            ..Default::default()
        });
        let slots = &mut caster.runtime.skill_input.entries;
        let slot = slots.iter().position(|e| *e == Some(86)).unwrap();
        slots.swap(0, slot);
        let mut dev = BindingInputContext::default();
        dev.primary
            .set_key(caster.skill_environment.bindings.shortcuts[0], true);
        let held = caster
            .skill_environment
            .bindings
            .sample(&mut dev, &mut caster.runtime, true);
        caster.update(10, &held, None)?;
        let mut messages = Vec::new();
        caster.apply_notifications(Some(&mut messages))?;
        let mut sender = CNRDSkillCutScene::load(&mut assets)?;
        sender.collect(&mut caster);
        sender.advance(&mut assets, 0, false, 320)?;
        let uses: Vec<_> = messages
            .into_iter()
            .filter(|m| m.opcode == USE_SKILL)
            .collect();
        if amount < 5 {
            assert!(sender.current.is_none() && uses.is_empty());
            continue;
        }
        assert_eq!(uses.len(), 1);
        assert_eq!(
            sender.current.unwrap().mirror_anchor.is_some(),
            facing == MovementDirection::Left
        );
        room.others[0].active.player.runtime.resources.facing = facing;
        let msg = transfer(0, uses)?.remove(0);
        assert!(!room.receive(11, msg.clone(), &mut local, &assets.pvf)?);
        assert!(room.skill_cutscene.pending.is_empty());
        assert!(room.receive(9, msg, &mut local, &assets.pvf)?);
        room.others[0].active.player.runtime.resources.facing = facing.opposite();
        for (now, x) in [
            (0, -400),
            (40, -200),
            (80, -5),
            (104, 7),
            (128, -5),
            (144, -5),
            (944, -5),
            (945, -5),
            (969, 7),
            (1009, -193),
            (1051, -400),
            (1501, -400),
        ] {
            if now == 104 {
                local
                    .player
                    .effects
                    .skill_cutscenes
                    .push((85, facing.opposite()));
            }
            room.advance_skill_cutscene(&mut assets, &mut local, now, false)?;
            let mut scene = Scene::from_document(
                "skill-cutscene",
                dnf_pvf::ui::Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            room.draw_skill_cutscene(&mut scene, &mut assets)?;
            if now < 1500 {
                let p = room.skill_cutscene.current.as_ref().unwrap();
                assert_eq!(p.position, [x, 480]);
                assert_eq!(p.mirror_anchor.is_some(), facing == MovementDirection::Left);
                assert_eq!(room.skill_cutscene.rows[p.row].skill, 86);
            } else {
                assert!(room.skill_cutscene.current.is_none());
            }
            let mut full = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(full.pixels == retained.pixels, "{facing:?} at {now}");
            assert_eq!(full.pixels.iter().any(|&c| c != 0x27232b), x != -400);
            // 左右入场均贴实际画幅边缘。进出途中只平移轨迹，逐行比较整张插图。
            for width in [844, 1067] {
                crate::town::mobile::configure(width, 480);
                let mut wide = Canvas::mobile()?;
                let mut shot = Scene::from_document(
                    "skill-cutscene",
                    dnf_pvf::ui::Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                shot.enable_wide_preview();
                room.draw_skill_cutscene(&mut shot, &mut assets)?;
                shot.render(&mut assets, &mut font, &mut wide)?;
                let common = wide.width.min(full.width);
                let edge = |w: usize| if facing == MovementDirection::Left { w - common } else { 0 };
                let left = edge(wide.width);
                let base = edge(full.width);
                for (row, original) in wide
                    .pixels
                    .chunks_exact(wide.width)
                    .zip(full.pixels.chunks_exact(full.width))
                {
                    assert_eq!(
                        &row[left..left + common],
                        &original[base..base + common],
                        "{width} {facing:?} {now}"
                    );
                    for (line, start) in [(row, left), (original, base)] {
                        assert!(line[..start]
                            .iter()
                            .chain(&line[start + common..])
                            .all(|&p| p == 0x27232b));
                    }
                }
            }
            crate::town::mobile::configure(retained.width as u32, retained.height as u32);
            if now == 104 {
                let (w, h) = (full.width * 2, full.height * 2);
                let mut scaled = vec![0; w * h];
                full.present(&mut scaled, w, h);
                for (i, &v) in scaled.iter().enumerate() {
                    assert_eq!(v, full.pixels[(i / w / 2) * full.width + i % w / 2]);
                }
            }
            if let Some(dir) = std::env::var_os("DNF_SKILL_CUTSCENE_FRAMES") {
                full.save(&Path::new(&dir).join(format!("{facing:?}-{now}.png")))?;
            }
        }
    }
    Ok(())
}
