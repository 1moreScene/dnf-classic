//! 斯卡萨 9310 领主房的实际屏幕层、动画和物件绘制。
use super::*;
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

/// 用对端 05 选择本体动作，再交回本端控制，所有后续触发器均由房间推进。
fn enter(assets: &mut Assets, slot: i32) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut dungeon, mut active) = room_fixture(assets, 9310, 60)?;
    active.player.runtime.physics.axes[0].position = 550.;
    active.player.runtime.physics.axes[1].position = 270.;
    let map = dungeon.world.collision_map();
    let battle = &mut dungeon.combat.battle;
    let other = active.actor_id + 1;
    battle.install_control(
        active.actor_id,
        Some(dnf_protocol::party::Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(other), Some(active.actor_id), None, None],
            leader: 0,
        }),
        0,
    );
    let [network_id, object_id] = battle.monsters[0].identity();
    assert!(battle.receive_object(
        other,
        ObjectMessage::State(SetStatePacket {
            network_id,
            object_id,
            state: 8,
            arguments: vec![slot],
        }),
        map
    )?);
    battle.install_control(active.actor_id, None, 0);
    Ok((dungeon, active))
}

/// 沿用地下城的战斗和物件交付顺序。震动与粒子分别由原命令队列消费，每次只取本帧的新请求。
fn advance(
    d: &mut DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    now: i32,
) -> Result<usize> {
    active.player.runtime.resources.now_ms = now;
    d.advance_battle(active, now, assets)?;
    active.player.advance_particles(&assets.pvf)?;
    let m = &mut d.combat.battle.monsters[0];
    assert_eq!(m.position(), [11, 285, 0]);
    active.player.particles.advance_monster_particles(
        &assets.pvf,
        &mut m.objects,
        &mut m.object_particles,
        now,
    )?;
    let mut shakes = 0;
    for (_, _, _, command) in &m.objects.outputs {
        if let dnf_game::action::Command::Shake(args) = command {
            assert_eq!(*args, [1, 1000]);
            assert_eq!(m.animation.frame, Some(8));
            shakes += 1;
        }
    }
    d.shake.consume(&mut m.objects.outputs, now);
    d.shake.advance(now);
    Ok(shakes)
}

/// 按 05 切入原攻击槽，检查 MAP 锚点、攻速、三次跳帧与冰柱的可见像素。
#[test]
fn scasa_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (slot, sample, x) in [(0, 4400, 360), (8, 3200, 790), (20, 3100, 320)] {
        let (mut dungeon, mut active) = enter(&mut assets, slot)?;
        let mut shakes = 0;
        for now in (0..=sample).step_by(20) {
            shakes += advance(&mut dungeon, &mut active, &mut assets, now)?;
        }
        let m = &dungeon.combat.battle.monsters[0];
        let [network_id, object_id] = m.identity();
        assert!(m.attached.len() >= 11);
        assert!(
            m.attached
                .iter()
                .all(|(sub, _)| sub.clock.speed_percent == m.animation.speed_percent)
        );
        // 8147 的 Stomping.ani 只有低空判定框，8700 才是地面冲击波。
        if slot == 20 {
            assert!(
                m.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 8147 && !o.attack_boxes().is_empty())
            );
        }
        let obj = m
            .objects
            .instances
            .iter()
            .find(|o| {
                o.definition.index
                    == match slot {
                        0 => 8148,
                        8 => 8142,
                        _ => 8700,
                    }
            })
            .context("missing attack object")?;
        let name = format!("mob-{network_id}-{object_id}-object-{}", obj.id);
        dungeon.world.follow_world([x, 285]);
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        let mut with = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        if let Some(root) = std::env::var_os("DNF_SCASA_FRAMES") {
            with.save(&std::path::PathBuf::from(root).join(format!("{slot}.png")))?;
        }
        let node = scene.find(&name)?;
        let bottom = scene.map_layer_end[usize::from(Layer::Bottom.draw_order())];
        assert_eq!(node.index() < bottom, slot == 20, "{slot} {name}");
        let body = scene.find(&format!("mob-{network_id}-{object_id}-0"))?;
        assert!(body.index() >= bottom);
        scene.set_alpha(node, 0)?;
        let mut without = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut without)?;
        assert!(with.pixels != without.pixels, "{slot} {name}");
        if slot == 20 {
            for now in (sample + 20..=5000).step_by(20) {
                shakes += advance(&mut dungeon, &mut active, &mut assets, now)?;
                if shakes == 3 {
                    // 548E20 每次覆盖起点。以第三次落脚为准，不能从第一次或取图时刻开始算。
                    dungeon.shake.advance(now + 1000);
                    break;
                }
            }
            assert_eq!(shakes, 3);
            assert_eq!(dungeon.shake.offset, [0; 2]);
        } else {
            assert_eq!(shakes, 0);
        }
    }
    Ok(())
}

/// 在吸气前、渐入、吐气、冰柱、消退和到期时分别换镜头。屏幕两端均需渐暗，冰柱和本体在底层之后绘制。
#[test]
fn scasa_flash_and_particles() -> Result<()> {
    use dnf_game::particle_scene::Visual;
    let mut retained = Canvas::desktop()?;
    let mut render = crate::dungeon::wide_effects_test::renderer(&retained)?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut active) = enter(&mut assets, 0)?;
    active.player.runtime.physics.axes[0].position = 970.;
    active.player.runtime.hit_enabled = false;
    let mut start = None;
    let mut phases = Vec::new();
    let mut fire = false;
    let mut crest = false;
    let mut has_ice = false;
    let bottom = Layer::Bottom.draw_order();
    for now in (0..=12_000).step_by(20) {
        advance(&mut d, &mut active, &mut assets, now)?;
        let m = &d.combat.battle.monsters[0];
        if start.is_none()
            && let Some(f) = active.player.effects.visible_flashes(|_| false).next()
        {
            assert_eq!(m.animation.frame, Some(7));
            assert_eq!(f.start, now);
            start = Some(now);
        }
        let age = start.map_or(-1, |t| now - t);
        let expect = match age {
            -1 if now == 0 => 0,
            0 | 9500 => 0,
            740 => 74,
            2100 | 6000 => 150,
            8500 => 75,
            _ => continue,
        };
        phases.push(age);
        let [owner, uid] = m.identity();
        let origin = m.position();
        let ice = m
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 8148)
            .map(|o| format!("mob-{owner}-{uid}-object-{}", o.id));
        let mut parts = Vec::new();
        for (n, p) in active.player.particles.particles.iter().enumerate() {
            let Visual::Animation(path, _) = &p.visual else {
                continue;
            };
            let name = path.to_ascii_lowercase();
            let is_fire = name.ends_with("/scasa_breath_fire.ani");
            if !is_fire && !name.ends_with("/scasacrescent.ani") {
                continue;
            }
            assert_eq!(
                p.layer()?,
                if is_fire {
                    Layer::Bottom
                } else {
                    Layer::Normal
                }
            );
            parts.push((
                format!("action-test-particle-{}-{n}", active.actor_id),
                is_fire,
            ));
        }
        for (focus, visible) in [(200, true), (970, false)] {
            d.world.follow_world([focus, 285]);
            assert_eq!(d.world.in_view(origin), visible);
            let mut scene = d.scene(&mut assets, &mut font, &active)?;
            let edge = scene.map_layer_end[usize::from(bottom)];
            assert!(scene.find(&format!("mob-{owner}-{uid}-0"))?.index() >= edge);
            if let Some(name) = &ice {
                assert!(scene.find(name)?.index() >= edge);
                has_ice = true;
            }
            if expect == 0 {
                assert!(scene.flashes.is_empty());
            } else {
                assert_eq!(scene.flashes, [(bottom, 0, [0, 0, 0, expect])]);
            }
            render(&mut scene, &mut assets, &mut font, &mut retained)?;
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(retained.pixels == full.pixels, "保留画布 {age} {focus}");
            if age == 2100 {
                crate::dungeon::wide_effects_test::check_region(
                    &mut scene,
                    &mut assets,
                    &mut font,
                    &full,
                    [-full.ime_origin_x(), 100, full.width as i32, 160],
                )?;
            }
            if let Some(root) = std::env::var_os("DNF_SCASA_FRAMES") {
                full.save(
                    &std::path::PathBuf::from(root).join(format!("breath-{age}-{focus}.png")),
                )?;
            }
            let mut without = Canvas::desktop()?;
            for (name, is_fire) in &parts {
                let id = scene.find(name)?;
                assert_eq!(id.index() < edge, *is_fire);
                let old = scene.states[id.index()].alpha;
                scene.set_alpha(id, 0)?;
                scene.render(&mut assets, &mut font, &mut without)?;
                if full.pixels != without.pixels {
                    if *is_fire {
                        // 完整画面与错误地在层尾再盖黑色的画面必须有实际可见差异。
                        assert_eq!(scene.flash_before, [Some(id.index())]);
                        scene.set_alpha(id, old)?;
                        let before = std::mem::take(&mut scene.flash_before);
                        scene.render(&mut assets, &mut font, &mut without)?;
                        assert!(full.pixels != without.pixels, "吐息火焰应在闪屏上方");
                        scene.flash_before = before;
                        fire = true;
                    } else {
                        crest = true;
                    }
                }
                scene.set_alpha(id, old)?;
            }
            if expect != 0 {
                scene.flashes.clear();
                scene.render(&mut assets, &mut font, &mut without)?;
                for x in [0, full.width - 1] {
                    assert!(
                        (x..full.pixels.len())
                            .step_by(full.width)
                            .any(|i| full.pixels[i] != without.pixels[i]),
                        "画布边缘 {age} {focus} {x}"
                    );
                }
            }
        }
        if age == 9500 {
            break;
        }
    }
    assert_eq!(phases, [-1, 0, 740, 2100, 6000, 8500, 9500]);
    assert!(
        has_ice && fire && crest,
        "冰柱 {has_ice} 吐息 {fire} 冰波 {crest}"
    );
    Ok(())
}

/// 第 6 槽的四个 [SUB ANI WITH XY] 在第 13 层同点叠画。翻面只反转横向偏移，不改变 Y。
#[test]
fn scasa_shout_layers() -> Result<()> {
    let mut retained = Canvas::desktop()?;
    let mut render = crate::dungeon::wide_effects_test::renderer(&retained)?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut active) = enter(&mut assets, 6)?;
    active.player.runtime.hit_enabled = false;
    d.world.follow_world([200, 285]);
    for now in (0..=240).step_by(20) {
        assert_eq!(advance(&mut d, &mut active, &mut assets, now)?, 0);
    }
    for right in [true, false] {
        let m = &mut d.combat.battle.monsters[0];
        m.right = right;
        let [owner, uid] = m.identity();
        let ids: Vec<_> = m
            .attached
            .iter()
            .enumerate()
            .filter_map(|(n, (a, offset))| {
                if a.layer != 13 {
                    return None;
                }
                assert_eq!(*offset, [390, -160]);
                Some(format!("mob-sub-{owner}-{uid}-{n}"))
            })
            .collect();
        assert_eq!(ids.len(), 4);
        let [x, y] = d.world.screen_position(m.position(), Layer::Normal);
        let mut scene = d.scene(&mut assets, &mut font, &active)?;
        render(&mut scene, &mut assets, &mut font, &mut retained)?;
        let mut fresh = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut fresh)?;
        assert!(fresh.pixels == retained.pixels);
        for name in ids {
            let id = scene.find(&name)?;
            assert_eq!(
                scene.states[id.index()].position,
                [x + if right { 390 } else { -390 }, y - 160]
            );
            scene.set_alpha(id, 0)?;
        }
        if right {
            let mut hidden = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut hidden)?;
            assert!(fresh.pixels != hidden.pixels);
        }
    }
    Ok(())
}
