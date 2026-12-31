//! 854×480 复核擒月炎、伏虎霸王拳与狂 · 霸王拳的主体、附层、冲击波和爆炸。
use super::*;
use dnf_game::{
    character::{StateRequest, active_status::ActiveStatus, state::CharacterState},
    collision::{CollisionBox, intersect_animation_boxes},
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
};
use dnf_protocol::peer::HitPacket;

/// 在实际试探框内放置受体，角色自身 CHR 受击框决定是否能提交 13。
fn contact(
    p: &mut PlayerCharacter,
    t: &mut PlayerCharacter,
    rules: &DamageRules,
    right: bool,
) -> Result<bool> {
    let r = &p.runtime;
    let s = &mut t.runtime;
    let attacks = r.resources.motions.current_attack_boxes();
    for b in &attacks {
        let world = CollisionBox::from_bounds(*b).in_world(r.position(), right);
        s.physics.axes[0].position = world.center()[0] as f32;
        let damage = &s
            .resources
            .motions
            .current_frame()
            .context("抓取受体缺少 CHR 帧")?
            .damage_boxes;
        let Some(hit) =
            intersect_animation_boxes(&attacks, r.position(), right, damage, s.position(), !right)
        else {
            continue;
        };
        let [x, y, z] = hit.origin;
        let [w, d, h] = hit.size;
        let packet = HitPacket {
            attacker: r.network_identity.unwrap(),
            target: s.network_identity.unwrap(),
            contact_x_bits: x.to_bits(),
            contact_remaining: [y, z, w, d, h].map(|n| n as i16),
            stuck: false,
            random_seed: 123,
        };
        return Ok(receive_initial_character_hit(&packet, p, t, rules)?.received);
    }
    Ok(false)
}

/// 普通伏虎使用倒地受体，狂 · 霸王拳使用有异常的站立受体。真实外观提供倒地末帧测量。
fn victim(
    assets: &mut Assets,
    room: &DungeonScene,
    p: &PlayerCharacter,
    id: u8,
    right: bool,
) -> Result<PlayerCharacter> {
    let mut t = PlayerCharacter::load_job(
        &assets.pvf,
        1,
        p.runtime.position().map(|n| n as f32),
        0,
        0,
        60,
        3,
    )?;
    t.runtime.network_identity = Some([0x111, 77]);
    t.runtime.resources.facing = if right {
        MovementDirection::Left
    } else {
        MovementDirection::Right
    };
    let _ = ActorView::prepare(assets, &mut t, room.view.character.clone())?;
    t.update(0, &Default::default(), None)?;
    if id == 14 {
        t.receive_state(&StateRequest {
            state: CharacterState::Damage,
            arguments: vec![4, 2, 1, 0, 0],
            priority: 1,
            sent: false,
        })?;
        t.runtime.resources.motions.advance(0)?;
    } else if id == 74 {
        t.runtime
            .set_active_status(ActiveStatus::Bleeding, 1, 5000, &[1], Default::default())?;
    }
    Ok(t)
}

/// 以动作与创建对象确定采样位置，逐帧应用技能和动作通知，对照完整绘制与局部重绘。
#[test]
fn fighter_brawler_render_stages_grab() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/fighter-brawler/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = vec![];
    for (skill, trigger, ending) in [(3u8, 3u8, 21014u32), (14, 14, 21024), (74, 14, 21025)] {
        for right in [false, true] {
            for quality in 0..=if skill == 3 { 2 } else { 0 } {
                let (mut room, mut actor) = setup_job(&mut assets, trigger, right, 3)?;
                let p = &mut actor.player;
                p.install_skills(&assets.pvf, &[[2, 1], [3, 1], [14, 5], [74, 1]])?;
                p.runtime.skill_input.entries.fill(None);
                p.runtime.skill_input.entries[0] = Some(trigger.into());
                p.particles.quality = quality;
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 169,
                        id: 3037,
                        additional: 1,
                        ..Default::default()
                    });
                let mut target = victim(&mut assets, &room, p, skill, right)?;
                let mut touched = false;
                let mut input = BindingInputContext::default();
                let mut canvas = Canvas::desktop()?;
                assert_eq!((canvas.width, canvas.height), (854, 480));
                let mut peaks = [0; 3];
                let mut visible = 0;
                let mut next = 0;
                let mut punches = 0;
                let mut active_ms = None;
                let mut blast_ms = None;
                for now in (0..=5000).step_by(10) {
                    let p = &mut actor.player;
                    input
                        .primary
                        .set_key(p.skill_environment.bindings.shortcuts[0], now == 20);
                    let held =
                        p.skill_environment
                            .bindings
                            .sample(&mut input, &mut p.runtime, true);
                    p.update(now, &held, Some(room.world.collision_map()))?;
                    p.apply_local_notifications()?;
                    if !touched {
                        touched = contact(p, &mut target, &rules, right)?;
                    }
                    if p.sync_apc_grab(&mut target, room.world.collision_map(), None)?
                        .is_some()
                    {
                        punches += 1;
                    }
                    p.advance_particles(&assets.pvf)?;
                    let counts = [
                        p.objects.instances.len(),
                        p.particles.particles.len(),
                        p.objects.effects.len(),
                    ];
                    for i in 0..3 {
                        peaks[i] = peaks[i].max(counts[i]);
                    }
                    let body = p
                        .runtime
                        .resources
                        .motions
                        .getCurrentAnimation()
                        .map(|(key, ani)| (key.index, ani.frame));
                    let take = match next {
                        0 => now == 20,
                        // 三个擒月炎附层的首帧均无图并延迟 140ms，采中帧才能验证亮层。
                        1 => {
                            p.grab_target().is_some()
                                && match skill {
                                    3 => {
                                        body.is_some_and(|(_, frame)| frame == Some(12))
                                            && p.effects.animations.iter().any(|layer| {
                                                let frames = &layer.animation.clip.frames;
                                                layer.attached
                                                    && layer.animation.frame.is_some_and(|n| {
                                                        // 游戏帧仅记录时钟与判定，图片取同一帧号的客户端 ANI。
                                                        n >= frames.len() / 2
                                                            && assets
                                                                .animation(&layer.path)
                                                                .is_ok_and(|clip| {
                                                                    clip.frames.get(n).is_some_and(
                                                                        |f| f.image.is_some(),
                                                                    )
                                                                })
                                                    })
                                            })
                                    }
                                    14 => punches == 3,
                                    _ => punches == 4,
                                }
                        }
                        // FireExplosion 为 400ms 空图帧，两个末拳为 300ms 空图帧。留 100ms 给 PTL 和独立 ANI 展开。
                        2 => {
                            p.objects
                                .instances
                                .iter()
                                .any(|o| o.definition.index == ending)
                                && now - *blast_ms.get_or_insert(now) >= 100
                        }
                        3 => now == 5000,
                        _ => false,
                    };
                    if !take {
                        continue;
                    }
                    let phase = ["start", "active", "end", "clean"][next];
                    let side = if right { "right" } else { "left" };
                    let file = format!("grab-{skill}-{side}-{quality}-{phase}.png");
                    let state = p.runtime.action.state;
                    let pixels = difference(
                        &mut room,
                        &mut actor,
                        &mut assets,
                        &mut font,
                        &mut canvas,
                        &out.join(&file),
                    )?;
                    rows.push(serde_json::json!({"skill":skill,"right":right,"quality":quality,"phase":phase,"time":now,
                        "file":file,"pixels":pixels,"counts":counts,"peaks":peaks,"hit":touched,"body":body,"punches":punches}));
                    if next == 1 {
                        active_ms = Some(now);
                        if skill == 3 {
                            ensure!(pixels > 0, "{file} 擒月炎中帧无附层差分");
                        }
                    }
                    if next == 2 {
                        ensure!(
                            active_ms.is_some_and(|t| t < now),
                            "{file} 持续采样晚于收尾"
                        );
                    }
                    if next == 3 {
                        ensure!(
                            counts == [0; 3] && pixels == 0 && state == CharacterState::Standing,
                            "{file} 残留 {state:?} {counts:?} {pixels}"
                        );
                    } else {
                        visible += pixels;
                    }
                    next += 1;
                }
                ensure!(
                    next == 4 && touched && visible > 0 && peaks[0] > 0,
                    "技能 {skill} 方向 {right} 缺阶段 {next} 接触 {touched} 峰值 {peaks:?} 像素 {visible} 直击 {punches}"
                );
                assert_eq!(
                    punches,
                    match skill {
                        3 => 0,
                        14 => 7,
                        _ => 8,
                    }
                );
            }
        }
    }
    std::fs::write(out.join("grab.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
