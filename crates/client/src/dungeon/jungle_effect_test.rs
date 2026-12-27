//! 真实副本的 ANI、PTL 图像和怪物物件按绘制顺序进入公共场景。
use super::*;
use crate::{canvas::Canvas, font::Font, town::ParticleDraw};
use dnf_game::passive_object::ObjectDefinition;
use dnf_pvf::ui::{Control, Document, Parameters};
use std::sync::Arc;

/// 基准路径逐张解码、取样，不经过提前剔除。对比初始离屏、贴边、前后帧重绘和再次离屏。
#[test]
fn jungle_effect_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in ["monsters", "monster-objects", "sealed", "event"] {
        assets.mount(&format!("dungeon-{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "jungle",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.enable_wide_preview();
    let view = scene.screen_view();
    let mut nodes = Vec::new();
    let mut states = Vec::new();
    for path in [
        "monster/hunter/commonani/spitouteffect.ani",
        "monster/hunter/rollinghunterani/jumpattackrolling.ani",
        "monster/hunter/hunterani/cry.ani",
        "passiveobject/common/animation/fireexplosion.ani",
        "passiveobject/common/animation/fireexplosionparticle1.ani",
        "passiveobject/common/animation/fireexplosionparticle2.ani",
        "passiveobject/common/animation/fireexplosionparticle3.ani",
        "passiveobject/common/animation/fireexplosionparticle4.ani",
        "passiveobject/common/animation/earthfirel.ani",
        "passiveobject/common/animation/firemissileparticlefloor1.ani",
        "passiveobject/common/animation/firemissileparticlefloor2.ani",
    ] {
        let clip = assets.animation(path)?;
        for (frame, raw) in clip.frames.iter().enumerate() {
            if raw.image.is_none() {
                continue;
            }
            let i = nodes.len();
            let id = scene.add_control(
                Control::new(
                    format!("effect-{i}"),
                    [-10000, 200],
                    Parameters::Animation { path: path.into() },
                )?,
                &mut assets,
            )?;
            scene.seek_animation(id, frame)?;
            if i % 2 == 0 {
                scene.mirrored_animations.insert(id.index());
            }
            let player = scene.players[id.index()].as_mut().unwrap();
            let raw = &mut Arc::make_mut(&mut player.clip).frames[frame];
            if i % 5 == 1 {
                raw.clip = Some([-70, -63, 119, 66]);
                raw.rotation = 0.32;
                player.visual_scale = 1.33;
            }
            if i % 7 == 3 {
                raw.flip = (1 + i % 3) as i16;
            }
            if path.starts_with("passiveobject/common/animation/fireexplosion") {
                player.visual_scale = 2.;
            }
            let mut f = player.scaled_visual();
            if i % 2 == 0 {
                f.scale[0] = -f.scale[0];
                f.rotation = -f.rotation;
                if let Some(clip) = &mut f.clip {
                    clip[0] = clip[0].wrapping_neg().wrapping_sub(clip[2]);
                }
            }
            states.push(f);
            nodes.push(id);
        }
    }
    let sonic = assets.animation("monster/hunter/particle/sonic1.ani")?;
    let pulse = &sonic.frames[0];
    let direct = assets.animation("monster/hunter/alexani/attack.ani")?;
    let (raw_path, raw_index) = direct
        .frames
        .iter()
        .find_map(|f| f.image.as_ref())
        .context("alex image")?;
    let raw_id = crate::layout::image(
        &mut scene,
        &mut assets,
        "direct",
        raw_path,
        *raw_index,
        [-10000, 200],
    )?;
    scene.set_alpha(raw_id, 173)?;
    for i in 0..128 {
        let mut style = pulse.sprite_style(191, 0);
        style.rotation = i as f32 * 0.11;
        style.scale[0] *= if i % 2 == 0 { 1. } else { -1. };
        scene.map_particles.push(ParticleDraw {
            before: nodes.len(),
            clip: sonic.clone(),
            frame: 0,
            position: [-10000, 200],
            offset: pulse.position,
            style,
        });
    }
    let base = assets.cache_memory();
    let mut actual = Canvas::mobile()?;
    let mut gpu = std::env::var_os("DNF_TEST_GPU")
        .map(|_| crate::canvas::gpu::ProfileDevice::new(&actual))
        .transpose()?;
    let mut draw = |scene: &mut Scene, assets: &mut Assets, canvas: &mut Canvas| -> Result<()> {
        canvas.begin_frame();
        scene.render_frame(assets, &mut font, canvas)?;
        if let Some(device) = &mut gpu {
            device.draw(canvas)?;
            device.readback(canvas)?;
        } else {
            canvas.finish_frame();
        }
        Ok(())
    };
    for _ in 0..2 {
        draw(&mut scene, &mut assets, &mut actual)?;
        assert!(actual.pixels.iter().all(|&p| p == 0x27232b));
        let hidden = assets.cache_memory();
        assert_eq!(hidden["decoded_sprite_count"], base["decoded_sprite_count"]);
        assert_eq!(hidden["decoded_sprite_bytes"], base["decoded_sprite_bytes"]);
    }
    let mut max_pixels = 0;
    for shift in [0, 1, -1, -10000, 0] {
        let mut expected = Canvas::mobile()?;
        expected.clear(0x27232b);
        for (i, (&id, f)) in nodes.iter().zip(&states).enumerate() {
            let [x, y] = [
                view.left + shift + (i % 7) as i32 * (view.width - 1) / 6,
                130 + ((i / 7) % 4) as i32 * 100,
            ];
            scene.set_position(id, [x, y])?;
            let x = x + expected.ime_origin_x();
            let (path, index) = f.image.as_ref().unwrap();
            let sprite = assets.sprite(path, *index)?;
            if let Some([l, t, w, h]) = f.clip {
                expected.intersect_clip([
                    x + i32::from(l),
                    y + i32::from(t),
                    i32::from(w),
                    i32::from(h),
                ]);
            }
            expected.sprite_anchored(&sprite, [x, y], f.position, f.sprite_style(255, 0));
            expected.clip(None);
        }
        for (i, p) in scene.map_particles.iter_mut().enumerate() {
            let x = shift + (i % 16) as i32 * (view.width - 1) / 15;
            p.position = [view.left + x, (i / 16) as i32 * 65];
            let (path, frame) = pulse.image.as_ref().context("sonic image")?;
            let sprite = assets.sprite(path, *frame)?;
            expected.sprite_anchored(&sprite, [x, p.position[1]], p.offset, p.style);
        }
        let pos = [shift + 188, 95];
        scene.set_position(raw_id, pos)?;
        let sprite = assets.sprite(raw_path, *raw_index)?;
        expected.sprite_styled(
            &sprite,
            [pos[0] + expected.ime_origin_x(), pos[1]],
            crate::canvas::SpriteStyle {
                rgba: [255, 255, 255, 173],
                ..Default::default()
            },
        );
        draw(&mut scene, &mut assets, &mut actual)?;
        let different = actual
            .pixels
            .iter()
            .zip(&expected.pixels)
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(different, 0, "shift {shift}");
        let pixels = actual.pixels.iter().filter(|&&p| p != 0x27232b).count();
        assert_eq!(pixels == 0, shift == -10000);
        max_pixels = max_pixels.max(pixels);
    }
    let reference = assets.cache_memory()["decoded_sprite_count"]
        .as_u64()
        .unwrap()
        - base["decoded_sprite_count"].as_u64().unwrap();
    assert!(reference > 1);
    eprintln!(
        "jungle effect animation_controls={} image_controls=1 particles={} hidden_decoded=0 eager_decoded={reference} changed_pixels={max_pixels}",
        nodes.len(),
        scene.map_particles.len()
    );
    Ok(())
}

/// 同一组怪物按旧查找方式逐个定位，核对每个物件的持有者、深度、网络身份和退场后的重新登记。
#[test]
fn jungle_effect_objects() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, active) = benchmark_room::setup_monsters(&mut assets, 0, 16, (4, 22))?;
    let mut font = Font::new(assets.font()?)?;
    let def = Arc::new(ObjectDefinition::load(&assets.pvf, 30003)?);
    for (i, m) in room.combat.battle.monsters.iter_mut().enumerate() {
        let [x, y, _] = m.position();
        for j in 0..4 {
            m.objects.create(
                def.clone(),
                [(x + j * 3) as f32, (y + j) as f32, 50.],
                i % 2 == 0,
                0,
            )?;
        }
    }
    let mut ys = Vec::new();
    let mut keys = Vec::new();
    let (_, objects) = room.combat.add_depths(&mut ys, &mut keys);
    assert_eq!(objects.len(), 64);
    let mut probes = 0;
    let mut names = Vec::new();
    let monsters = &room.combat.battle.monsters;
    for (n, &(owner, object)) in objects.iter().enumerate() {
        let mut i = n;
        for m in monsters {
            probes += 1;
            if let Some(o) = m.objects.instances.get(i) {
                assert_eq!(m.identity(), owner);
                assert!(std::ptr::eq(o, object));
                break;
            }
            i -= m.objects.instances.len();
        }
        assert_eq!(ys[monsters.len() + n], object.drawing_y());
        assert_eq!(
            keys[monsters.len() + n],
            object.network_identity().map(crate::town::DrawKey::network)
        );
        names.push(format!(
            "mob-{}-{}-object-{}",
            owner[0], owner[1], object.id
        ));
    }
    assert_eq!(probes, 544);
    eprintln!(
        "jungle effect owner_lookups={probes} indexed_lookups={}",
        objects.len()
    );
    let before = room.scene(&mut assets, &mut font, &active)?;
    for name in &names {
        before.find(name)?;
    }
    room.combat.battle.monsters[0].objects.instances.clear();
    let after = room.scene(&mut assets, &mut font, &active)?;
    for (i, name) in names.iter().enumerate() {
        assert_eq!(after.find_all(name).len(), usize::from(i >= 4));
    }
    Ok(())
}
