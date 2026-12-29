//! 柔道家的实际动作、命中、施放者与场景对象，宽屏按同一帧复核局部重绘。
use super::*;
use dnf_game::{
    character::{
        StateRequest,
        state::{CharacterState, JumpMode, JumpPhase},
    },
    collision::intersect_animation_boxes,
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
};
use dnf_protocol::peer::HitPacket;

/// 让真实身体位于试探侧，用当前 CHR 两组框计算 13h。背摔强化要求同向。
fn contact(
    p: &mut PlayerCharacter,
    t: &mut PlayerCharacter,
    rules: &DamageRules,
    right: bool,
) -> Result<bool> {
    let r = &p.runtime;
    let s = &mut t.runtime;
    s.resources.facing = r.resources.facing;
    let [x, y, z] = r.position();
    let target = [x + if right { 45 } else { -45 }, y, z];
    for (axis, v) in s.physics.axes.iter_mut().zip(target) {
        axis.position = v as f32;
    }
    let Some(hit) = intersect_animation_boxes(
        &r.resources.motions.current_attack_boxes(),
        r.position(),
        right,
        &s.resources
            .motions
            .current_frame()
            .context("目标 CHR")?
            .damage_boxes,
        target,
        right,
    ) else {
        return Ok(false);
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
    Ok(receive_initial_character_hit(&packet, p, t, rules)?.received)
}

/// 单独撤下指定阶段的图形，滑行时保留落地点的九块岩石。其余物件、主体和粒子原样绘制。
fn effect_pixels(
    room: &DungeonScene,
    actor: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &Canvas,
    id: u8,
    phase: usize,
) -> Result<usize> {
    let p = &mut actor.player;
    let mut selected: Vec<_> = p
        .objects
        .effects
        .iter()
        .enumerate()
        .filter_map(|(n, fx)| {
            let path = fx.path;
            let hide = match (id, phase) {
                (18, 5) => path.ends_with("/jumpsuplex/hit.ani"),
                (18, 8) => path.contains("/jumpsuplex/crash"),
                (88, 5 | 6) => {
                    path.contains("/wildcannonspike/stone") && !path.contains("stoneexp")
                }
                (88, 8) => path.contains("/wildcannonspike/stoneexp"),
                _ => false,
            };
            hide.then_some(n)
        })
        .skip(if id == 88 && phase == 6 { 9 } else { 0 })
        .collect();
    let mut removed = vec![];
    while let Some(n) = selected.pop() {
        removed.push((n, p.objects.effects.remove(n)));
    }
    let mut hidden = vec![];
    if id == 18 && phase == 6 {
        for (n, a) in p.effects.animations.iter_mut().enumerate() {
            if a.attached && a.path.contains("/jumpsuplex/roll") {
                a.attached = false;
                hidden.push(n);
            }
        }
    }
    let mut base = Canvas::desktop()?;
    room.scene(assets, font, actor)?
        .render(assets, font, &mut base)?;
    for (n, fx) in removed.into_iter().rev() {
        actor.player.objects.effects.insert(n, fx);
    }
    for n in hidden {
        actor.player.effects.animations[n].attached = true;
    }
    Ok(canvas
        .pixels
        .iter()
        .zip(&base.pixels)
        .filter(|(a, b)| a != b)
        .count())
}

/// 两个朝向和三档画质经整帧与局部重绘校验。图片和实际释放时刻保留在职业目录。
#[test]
fn fighter_grappler_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/fighter-grappler/render");
    std::fs::create_dir_all(&out)?;
    let mut assets = fighter_resources(&root)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = vec![];
    for (id, times) in [
        (18u8, [20, 760, 1100, 5000]),
        (88, [20, 200, 440, 4500]),
        (9, [20, 180, 440, 3500]),
        (54, [20, 240, 840, 3500]),
        (81, [20, 80, 180, 2400]),
        (87, [20, 240, 420, 3500]),
        (89, [20, 400, 920, 5800]),
        (63, [20, 900, 5300, 10400]),
        (49, [20, 480, 1240, 6500]),
        (62, [20, 120, 320, 5000]),
    ] {
        for right in [false, true] {
            for quality in 0..=if matches!(id, 9 | 63 | 88) { 2 } else { 0 } {
                let (mut room, mut actor) = setup_job(&mut assets, id, right, 4)?;
                let p = &mut actor.player;
                if id == 88 {
                    // 向右从房间左侧起跳，给落地后的滑行留足距离。最低画质向左仍覆盖边缘裁剪。
                    if right || quality != 0 {
                        let [x, _] = room
                            .world
                            .ground_position([if right { 120 } else { 520 }, 340]);
                        p.runtime.physics.axes[0].position = x as f32;
                    }
                }
                p.particles.quality = quality;
                p.install_skills(&assets.pvf, &[[id, 1], [10, 1], [22, 1]])?;
                p.runtime.skill_input.entries.fill(None);
                p.runtime.skill_input.entries[0] = Some(id.into());
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 73,
                        id: 3037,
                        additional: 50,
                        ..Default::default()
                    });
                let mut target = PlayerCharacter::load_job(
                    &assets.pvf,
                    1,
                    p.runtime.position().map(|v| v as f32),
                    0,
                    0,
                    60,
                    0,
                )?;
                target.runtime.network_identity = Some([0x111, 77]);
                target.update(0, &Default::default(), None)?;
                if id == 87 {
                    target.receive_state(&StateRequest {
                        state: CharacterState::Damage,
                        arguments: vec![4, 0, 1, 0, 0],
                        priority: 1,
                        sent: false,
                    })?;
                }
                let mut touched = false;
                let mut input = BindingInputContext::default();
                let mut canvas = Canvas::desktop()?;
                assert_eq!((canvas.width, canvas.height), (854, 480));
                let mut peak = 0;
                let mut active = false;
                let mut visible = 0;
                let mut spike_attachments = None;
                let mut spike_saved = false;
                let mut cyclone_saved = false;
                let mut spike_final = false;
                let mut samples = [false; 3];
                for now in (0..=times[3]).step_by(20) {
                    let p = &mut actor.player;
                    if now == 20 && matches!(id, 62 | 88) {
                        p.runtime.physics.axes[2].position = 160.;
                        p.receive_state(&StateRequest {
                            state: CharacterState::Jump,
                            arguments: JumpPhase::Airborne.arguments(JumpMode::Normal, 0),
                            priority: 1,
                            sent: false,
                        })?;
                    }
                    input.primary.set_key(
                        p.skill_environment.bindings.shortcuts[0],
                        now == 20 || id == 54 && now > 20 && now < 1040,
                    );
                    let held =
                        p.skill_environment
                            .bindings
                            .sample(&mut input, &mut p.runtime, true);
                    p.update(now, &held, Some(room.world.collision_map()))?;
                    p.apply_local_notifications()?;
                    if !touched && matches!(id, 9 | 18 | 49 | 62 | 63 | 87 | 88 | 89) {
                        touched = contact(p, &mut target, &rules, right)?;
                    }
                    if touched && id == 49 {
                        let [net, uid] = target.runtime.network_identity.unwrap();
                        p.sync_target(
                            &mut target,
                            (u32::from(net) << 16) | u32::from(uid),
                            room.world.collision_map(),
                        )?;
                        target.update(
                            now,
                            &Default::default(),
                            Some(room.world.collision_map()),
                        )?;
                        target.apply_local_notifications()?;
                    }
                    p.advance_particles(&assets.pvf)?;
                    if id == 88 {
                        let [x, y, _] = p.camera_position();
                        room.world.follow_world([x, y]);
                    }
                    for o in p
                        .objects
                        .instances
                        .iter()
                        .filter(|o| o.definition.index == 21038 && !o.dead)
                    {
                        // 第零帧事件安装全部 ETC 槽。每层按各自的 ANI 时钟自动卸下，主体可更晚结束。
                        let layers = o.object_layers();
                        let slots: Vec<_> = layers.iter().map(|a| a.layer).collect();
                        if let Some(previous) = &spike_attachments {
                            ensure!(
                                slots == *previous,
                                "裂石破天 {quality} 档 {now}ms 附层 {slots:?}，上一帧应保留 {previous:?}"
                            );
                        } else if layers.is_empty() {
                            continue;
                        } else {
                            let count = if quality > 1 { 4 } else { 3 };
                            ensure!(
                                slots == (1..=count).collect::<Vec<_>>(),
                                "裂石破天 {quality} 档 {now}ms 首次附层 {slots:?}"
                            );
                        }
                        for layer in layers.iter().filter(|a| a.layer == 4) {
                            ensure!(layer.clock.flip_type == Some(4));
                        }
                        let mut next = vec![];
                        for layer in layers {
                            let mut clock = layer.clock.clone();
                            clock.advance(now + 20)?;
                            if !clock.finished {
                                next.push(layer.layer);
                            }
                        }
                        spike_attachments = Some(next);
                    }
                    let mut rocks = 0;
                    let mut floors = 0;
                    let mut breaking = 0;
                    let mut hit = false;
                    let mut crash = false;
                    for effect in &p.objects.effects {
                        if effect.path.contains("/wildcannonspike/stoneexp") {
                            breaking += 1;
                        } else if effect.path.contains("/wildcannonspike/stone") {
                            rocks += 1;
                            ensure!((0.8..=1.2).contains(&effect.scale));
                        } else if effect.path.ends_with("/wildcannonspike/floor.ani") {
                            floors += 1;
                            ensure!(effect.ground);
                        }
                        hit |= effect.path.ends_with("/jumpsuplex/hit.ani");
                        crash |= effect.path.ends_with("/jumpsuplex/crashover.ani");
                    }
                    let rolls: Vec<_> = p
                        .effects
                        .animations
                        .iter()
                        .filter(|a| a.attached && a.path.contains("/jumpsuplex/roll"))
                        .map(|a| (a.layer, a.scale))
                        .collect();
                    let capture = match id {
                        18 => [hit, rolls.len() == 2, crash && rolls.is_empty()],
                        88 => [
                            rocks == 9 && floors == 1,
                            rocks > 9 && floors >= 2,
                            breaking > 0,
                        ],
                        _ => [false; 3],
                    };
                    let counts = [
                        p.objects.instances.len(),
                        p.particles.particles.len(),
                        p.objects.effects.len(),
                    ];
                    peak = peak.max(counts[0]);
                    let state = p.runtime.action.state;
                    active |= state != CharacterState::Standing;
                    // 纸片一的寿命为 3000 ms，随机范围 32%，仅第三档生成。单独验证发射器退出后的余寿。
                    let i = if id == 54 && now == 1120 {
                        ensure!(p.effects.motion_color.is_none());
                        6
                    } else if id == 63 && now == 8200 {
                        ensure!(
                            counts[0] == 0 && counts[2] == 0 && state == CharacterState::Standing
                        );
                        ensure!(
                            p.particles
                                .particles
                                .iter()
                                .all(|p| quality == 2 && p.document.life == Some(3000))
                        );
                        5
                    } else if let Some(i) = times.iter().position(|&time| time == now) {
                        i
                    } else if let Some(n) = (0..3).find(|&n| capture[n] && !samples[n]) {
                        [5, 6, 8][n]
                    } else if id == 88 && !spike_saved && spike_attachments.is_some() {
                        spike_saved = true;
                        7
                    } else if id == 88
                        && !spike_final
                        && p.objects.instances.iter().any(|o| {
                            !o.dead
                                && o.definition.index == 21038
                                && o.animation
                                    .as_ref()
                                    .and_then(|a| a.frame)
                                    .is_some_and(|i| i >= 10)
                        })
                    {
                        // 65B0F2 的终结攻击换段后再采一次，以免只看到爆炸的第一帧。
                        spike_final = true;
                        9
                    } else if id == 89
                        && !cyclone_saved
                        && p.objects.instances.iter().any(|o| {
                            o.definition.index == 21040 && !o.dead && !o.object_layers().is_empty()
                        })
                    {
                        8
                    } else if visible == 0
                        && (counts[0] + counts[2] > 0
                            || matches!(id, 54 | 81 | 87) && now % 60 == 0)
                    {
                        4
                    } else {
                        continue;
                    };
                    // 补采样可能在首次可见前运行多次，每个时刻须保留独立图像。
                    let sample = if matches!(i, 4 | 8) {
                        format!("-{now}ms")
                    } else {
                        String::new()
                    };
                    let file = format!(
                        "{id}-{}-{quality}{sample}-{i}.png",
                        if right { "right" } else { "left" }
                    );
                    let layer_slots: Vec<_> = p
                        .objects
                        .instances
                        .iter()
                        .filter(|o| !o.dead && o.definition.index == 21038)
                        .flat_map(|o| {
                            o.object_layers()
                                .iter()
                                .map(|a| (a.layer, a.clock.flip_type))
                        })
                        .collect();
                    let pixels = strongest::render(
                        &room,
                        &mut actor,
                        &mut assets,
                        &mut font,
                        &mut canvas,
                        &out.join(&file),
                        false,
                    )?;
                    let mut changed = 0;
                    if matches!(id, 18 | 88) && matches!(i, 5 | 6 | 8) {
                        changed = effect_pixels(
                            &room,
                            &mut actor,
                            &mut assets,
                            &mut font,
                            &canvas,
                            id,
                            i,
                        )?;
                        if changed == 0 {
                            continue;
                        }
                        samples[match i {
                            5 => 0,
                            6 => 1,
                            _ => 2,
                        }] = true;
                    }
                    rows.push(serde_json::json!({"file":file,"skill":id,"quality":quality,"time":now,"right":right,
                        "state":format!("{state:?}"),"touched":touched,"counts":counts,"peak":peak,"pixels":pixels,
                        "spike_layers":layer_slots,"trail":[rocks,floors,breaking],"rolls":rolls,"changed":changed}));
                    if i == 3 {
                        std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&rows)?)?;
                        ensure!(
                            counts == [0; 3] && pixels == 0 && state == CharacterState::Standing,
                            "{file} 残留 {state:?} {counts:?} {pixels}"
                        );
                    }
                    if id == 89 && i == 8 && pixels > 0 {
                        cyclone_saved = true;
                    }
                    if i == 9 {
                        ensure!(pixels > 0, "裂石破天终结攻击不可见");
                    }
                    visible += pixels;
                }
                ensure!(
                    active && visible > 0,
                    "技能 {id} 没有可见图形，发动 {active} 命中 {touched} 对象 {peak}"
                );
                if matches!(id, 18 | 88) {
                    ensure!(
                        samples == [true; 3],
                        "技能 {id} 朝右 {right} 缺少可见阶段 {samples:?} 碰撞 {touched}"
                    );
                }
                if id == 88 {
                    ensure!(
                        spike_attachments.is_some() && spike_saved && spike_final,
                        "裂石破天未挂载附层"
                    );
                }
                if id == 89 {
                    ensure!(cyclone_saved, "地狱摇篮终结波没有可见帧");
                }
                if matches!(id, 9 | 18 | 49 | 62 | 63 | 87 | 88 | 89) {
                    ensure!(touched && peak > 0, "技能 {id} 没有真实碰撞或物件");
                }
            }
        }
    }
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
