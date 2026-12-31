//! 63E820 在地面绘制结束时提交独立图像。使用真实地图和两种房间种子检查投影和重绘。
use super::*;
use crate::canvas::SpriteStyle;
use dnf_game::{jobs::player::PlayerCharacter, random::room_random};
use dnf_pvf::ui::{Control, Document, Parameters};
use std::sync::Arc;

/// 只保留场景中的标记控件，与首帧加法图像逐像素比较，另检查左右边缘裁剪。
fn check_mark(
    assets: &mut Assets,
    font: &mut Font,
    control: &Control,
    [x, y]: [i32; 2],
) -> Result<Vec<u32>> {
    let sprite = assets.sprite("Monster/FlyingMonsterMark.img", 0)?;
    assert_eq!(
        (sprite.width, sprite.height, sprite.trim),
        (33, 13, [236, 254])
    );
    let mut scene = Scene::from_document(
        "mark",
        Document {
            encoding: "utf-8-bom",
            controls: vec![control.clone()],
        },
        assets,
    )?;
    let id = scene.id(0)?;
    assert_eq!(scene.state(id)?.position, [x - 252, y - 260]);
    let mut canvas = Canvas::mobile()?;
    scene.enable_wide_preview();
    let view = scene.screen_view();
    for sx in [view.left, view.left + view.width - 1, x] {
        let position = [sx - 252, y - 260];
        scene.set_position(id, position)?;
        let mut expected = Canvas::mobile()?;
        scene.set_visible(id, false)?;
        scene.render(assets, font, &mut expected)?;
        scene.set_visible(id, true)?;
        expected.sprite_styled(
            &sprite,
            [position[0] + expected.ime_origin_x(), position[1]],
            SpriteStyle {
                effect: 2,
                ..Default::default()
            },
        );
        canvas.begin_frame();
        scene.render_frame(assets, font, &mut canvas)?;
        canvas.finish_frame();
        assert!(expected.pixels == canvas.pixels, "x={sx}");
        assert!(canvas.pixels.iter().any(|&v| v != canvas.pixels[0]));
    }
    Ok(canvas.pixels)
}

/// 通过快捷键召唤一只罗刹，令目标离阵避免多次创建。覆盖起手、待机、寿命结束。
#[test]
fn epidemic_rasa_mark() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut previous = None;
    for right in [true, false] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([300, 340]);
        let owner = [0x111, active.actor_id];
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.resources.facing = MovementDirection::Right;
        p.runtime.resources.statuses.room_seed = (0..)
            .find(|&seed| (room_random(seed, 0x14a6c9a, 2) != 0) == right)
            .unwrap();
        p.particles.quality = 2;
        p.install_skills(&assets.pvf, &[[75, 1]])?;
        let mut ch = room.view.character.clone();
        ch.growth = 18;
        ch.level = 60;
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        let entries = &mut p.runtime.skill_input.entries;
        let index = entries
            .iter()
            .position(|s| *s == Some(75))
            .context("missing Rasa shortcut")?;
        entries.swap(0, index);
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        let mut target = room.combat.battle.monsters[0]
            .object_candidate()
            .context("missing target")?;
        target.position = [x + 122, y, 45];
        p.objects.install_scene(owner, false, Arc::from([target]));
        active.player = p;
        let mut device = BindingInputContext::default();
        let mut canvas = Canvas::mobile()?;
        let mut seen = [false; 4];
        for now in (20..=20000).step_by(20) {
            let p = &mut active.player;
            let bindings = &mut p.skill_environment.bindings;
            device.primary.set_key(bindings.shortcuts[0], now == 20);
            let held = bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            p.skill_environment.inventory.take_request();
            room.view.advance_career(p, now)?;
            p.advance_particles(&assets.pvf)?;
            let child = p
                .objects
                .instances
                .iter()
                .find(|o| !o.dead && o.definition.index == 20042);
            let stage = if let Some(o) = child {
                assert_eq!(o.motion.right, right);
                assert_eq!(o.position(), target.position);
                if o.animation_path().ends_with("startup.ani") {
                    1
                } else {
                    assert!(
                        o.animation_path().ends_with("stay.ani"),
                        "{}",
                        o.animation_path()
                    );
                    2
                }
            } else if seen[2] {
                3
            } else if p
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 48012)
            {
                p.objects.install_scene(owner, false, Arc::from([]));
                0
            } else {
                continue;
            };
            if std::mem::replace(&mut seen[stage], true) {
                continue;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut marks = Vec::new();
            for (index, control) in scene.document().controls.iter().enumerate() {
                let id = scene.id(index)?;
                if let Parameters::Image(image) = scene.parameters(id)?
                    && image
                        .sprite
                        .path
                        .eq_ignore_ascii_case("Monster/FlyingMonsterMark.img")
                {
                    assert_eq!((image.sprite.frame, image.effect), (0, 2));
                    marks.push((index, control));
                }
            }
            assert_eq!(marks.len(), usize::from(stage == 2));
            if let [(i, c)] = marks.as_slice() {
                assert!(*i < scene.local_body.context("missing actor")?.0.index());
                let at = room.world.screen_position([x + 122, y, 0], Layer::Normal);
                let pixels = check_mark(&mut assets, &mut font, c, at)?;
                if let Some(other) = previous.replace(pixels) {
                    assert!(previous.as_ref().unwrap() == &other);
                }
            }
            let mut full = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            assert!(full.pixels == canvas.pixels, "{right} {stage} {now}");
            if let Some(dir) = std::env::var_os("DNF_SOULBRINGER_FRAMES") {
                let facing = if right { "Right" } else { "Left" };
                full.save(
                    &std::path::PathBuf::from(dir).join(format!("75-mark-{facing}-{stage}.png")),
                )?;
            }
            if stage == 3 {
                break;
            }
        }
        assert_eq!(seen, [true; 4]);
    }
    Ok(())
}
