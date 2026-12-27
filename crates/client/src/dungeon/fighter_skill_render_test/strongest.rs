//! 71 的起手、踩地、蓄力、实际命中、镜头推近和回收，逐帧核对宽屏局部重绘。
use super::*;
use dnf_game::{
    character::input::LogicalKey,
    collision::intersect_animation_boxes,
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
};
use dnf_protocol::peer::HitPacket;

/// 以真实攻击框和受击框相交生成 13h，触发与副本相同的角色回调。
fn impact(
    p: &mut PlayerCharacter,
    pvf: &dnf_pvf::Archive,
    rules: &DamageRules,
    right: bool,
) -> Result<()> {
    let [x, y, z] = p.runtime.position();
    let to = [x + if right { 70 } else { -70 }, y, z];
    let mut target = PlayerCharacter::load_job(pvf, 1, to.map(|v| v as f32), 0, 0, 60, 0)?;
    let owner = p.runtime.network_identity.context("missing actor")?;
    let other = [owner[0], owner[1].wrapping_add(1)];
    target.runtime.network_identity = Some(other);
    target.update(0, &Default::default(), None)?;
    let damage = &target
        .runtime
        .resources
        .motions
        .current_frame()
        .unwrap()
        .damage_boxes;
    let contact = intersect_animation_boxes(
        &p.runtime.resources.motions.current_attack_boxes(),
        [x, y, z],
        right,
        damage,
        to,
        !right,
    )
    .context("武神强踢未相交")?;
    let [x, y, z] = contact.origin;
    let [w, d, h] = contact.size;
    let packet = HitPacket {
        attacker: owner,
        target: other,
        contact_x_bits: x.to_bits(),
        contact_remaining: [y, z, w, d, h].map(|v| v as i16),
        stuck: false,
        random_seed: 123,
    };
    assert!(receive_initial_character_hit(&packet, p, &mut target, rules)?.received);
    Ok(())
}

/// 只撤除独立效果或只撤除背板，角色、地图和镜头不变。宽屏整帧和局部重绘必须逐像素相同。
pub(super) fn render(
    room: &DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    path: &Path,
    back_only: bool,
) -> Result<usize> {
    let mut full = Canvas::desktop()?;
    let mut scene = room.scene(assets, font, active)?;
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    scene.render(assets, font, &mut full)?;
    ensure!(
        full.pixels == retained.pixels,
        "武神强踢局部重绘有差异 {}",
        path.display()
    );
    let p = &mut active.player;
    let backs = std::mem::take(&mut p.effects.screen_animations);
    let world = (!back_only).then(|| std::mem::take(&mut p.objects));
    let flash = (!back_only).then(|| std::mem::take(&mut p.effects.flashes));
    let layers = (!back_only).then(|| std::mem::take(&mut p.effects.animations));
    let mut base = Canvas::desktop()?;
    room.scene(assets, font, active)?
        .render(assets, font, &mut base)?;
    let p = &mut active.player;
    p.effects.screen_animations = backs;
    if let Some(world) = world {
        p.objects = world;
    }
    if let Some(flash) = flash {
        p.effects.flashes = flash;
    }
    if let Some(layers) = layers {
        p.effects.animations = layers;
    }
    let pixels = full
        .pixels
        .iter()
        .zip(&base.pixels)
        .filter(|(a, b)| a != b)
        .count();
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    full.save(path)?;
    Ok(pixels)
}

/// 上、中、低画质及左右朝向均按快捷键起手，蓄力后由逻辑技能键提前结束。
#[test]
fn fighter_striker_strongest_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/striker/kick-frames");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut rows = vec![];
    for quality in 0..=2 {
        for right in [false, true] {
            let mut retained = Canvas::desktop()?;
            let (mut room, mut active) = setup_job(&mut assets, 71, right, 2)?;
            active.player.particles.quality = quality;
            active
                .player
                .skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 73,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            let mut input = BindingInputContext::default();
            let mut stamp = None;
            let mut built = None;
            let mut hit = None;
            let mut shown = false;
            for now in (0..=4600).step_by(20) {
                let p = &mut active.player;
                let b = &mut p.skill_environment.bindings;
                input.primary.set_key(b.shortcuts[0], now == 20);
                input.primary.set_key(
                    b.keys[&(LogicalKey::Skill as i32)].key,
                    Some(now - 1000) == built,
                );
                let held = b.sample(&mut input, &mut p.runtime, true);
                p.update(now, &held, Some(room.world.collision_map()))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                if !p.objects.instances.is_empty() {
                    stamp.get_or_insert(now);
                }
                if p.charging_strongest() {
                    built.get_or_insert(now);
                }
                if hit.is_none()
                    && !p
                        .runtime
                        .resources
                        .motions
                        .current_attack_boxes()
                        .is_empty()
                {
                    impact(p, &assets.pvf, &rules, right)?;
                    assert_eq!(p.effects.screen_animations.len(), 3);
                    hit = Some(now);
                }
                let zoom = p.effects.zoom_frame(now);
                let [x, y, _] = p.camera_position();
                room.world.follow_world([x, y]);
                if let Some(z) = zoom {
                    room.world.apply_zoom(z, p.runtime.position());
                }
                let phase = if now == 40 {
                    "start"
                } else if Some(now - 40) == stamp {
                    "stamp"
                } else if Some(now - 840) == built {
                    "charge"
                } else if Some(now) == hit {
                    "impact"
                } else if Some(now - 100) == hit {
                    "zoom"
                } else if Some(now - 700) == hit {
                    "return"
                } else if now == 4600 {
                    "clean"
                } else {
                    continue;
                };
                let side = if right { "right" } else { "left" };
                let image = format!("{quality}-{side}-{phase}.png");
                let backs = p.effects.screen_animations.len();
                let objects = p.objects.instances.len();
                let layers = p
                    .effects
                    .animations
                    .iter()
                    .filter(|a| a.attached && a.path.contains("strongestlowkick"))
                    .count();
                if phase == "clean" {
                    // 21022 保留身份直到房间注销，透明末帧既无碰撞也不贡献像素。
                    assert_eq!(objects, 1);
                    assert!(p.objects.instances[0].attack_boxes().is_empty());
                    assert_eq!((layers, backs, p.effects.flashes.len()), (0, 0, 0));
                    assert!(zoom.is_none());
                }
                let pixels = render(
                    &room,
                    &mut active,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    &out.join(&image),
                    matches!(phase, "impact" | "zoom"),
                )?;
                if phase == "clean" {
                    assert_eq!(pixels, 0);
                }
                if matches!(phase, "charge" | "stamp") {
                    assert!(pixels > 0, "{phase} {quality} {side}");
                }
                if matches!(phase, "impact" | "zoom") && pixels > 0 {
                    shown = true;
                }
                rows.push(serde_json::json!({"file":image,"ms":now,"quality":quality,"right":right,"phase":phase,
                    "pixels":pixels,"objects":objects,"layers":layers,"backs":backs,"zoom":zoom.map(|z|z.scale)}));
            }
            ensure!(
                stamp.is_some() && built.is_some() && hit.is_some() && shown,
                "武神强踢回放缺段 {quality} {right} {stamp:?} {built:?} {hit:?} {shown}"
            );
        }
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
