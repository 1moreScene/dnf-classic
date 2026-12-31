//! 使用实际角色、装备层和房间场景验证魔道学者。所有画面使用桌面宽屏。
use super::*;
use dnf_game::jobs::{mage::MageState, player::PlayerCharacter};

/// 以确定档位进入本版动作向量，后续阶段交给角色和物件公共时钟。
fn witch_entry(p: &mut PlayerCharacter, skill: i32, grade: i32) -> Result<()> {
    use MageState::*;
    let (state, args) = match skill {
        89 | 90 => (CharacterState::Buff, vec![skill]),
        92 => (CharacterState::for_job(BlackMantle), vec![]),
        95 => (CharacterState::for_job(TransformFlapper), vec![grade]),
        98 => (CharacterState::for_job(BroomSpin), vec![0]),
        103 => (CharacterState::for_job(AntiGravityStarter), vec![0, grade]),
        105 => (CharacterState::for_job(FluoreColliderCast), vec![0, grade]),
        106 => (CharacterState::for_job(HeatingFurnaceCast), vec![0, grade]),
        109 => (CharacterState::for_job(FusionCraft), vec![0]),
        _ => {
            let motion = match skill {
                97 => 3,
                99 => 2,
                104 => 1,
                _ => 0,
            };
            let prepare = p.runtime.skills.skills[&skill].casting_time(&mut p.skill_environment);
            let release = if skill == 104 {
                -1
            } else {
                p.runtime.skills.skills[&skill]
                    .static_data(if matches!(skill, 99..=101) { 6 } else { 0 }, None)
            };
            let mut args = vec![
                0,
                0,
                skill,
                prepare,
                release,
                motion,
                4,
                if skill == 104 { 0 } else { 4 },
            ];
            if matches!(skill, 43 | 99 | 101 | 104) {
                args.extend([1000, 1000, -1, 0, 0, grade]);
            }
            (CharacterState::Casting, args)
        }
    };
    p.receive_state(&StateRequest {
        state,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 验证技能起手、持续、收尾以及切换武器后的同一动作，全绘与保留画布逐像素比较。
fn frames(
    assets: &mut Assets,
    font: &mut Font,
    skill: i32,
    kind: usize,
    grade: i32,
    facing: MovementDirection,
) -> Result<Vec<u32>> {
    assets.particle_random = dnf_game::particle_scene::ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let (mut room, mut active) = room_fixture_test::setup_monsters(assets, 0, 0, room_fixture_test::LORIEN)?;
    room.combat.battle.install_control(active.actor_id, None, 0);
    assert!(room.world.mobile_wide);
    let mut pos = active.player.runtime.position();
    pos[0] = room.world.collision_map().columns() as i32 * 8;
    room.world.follow_world([pos[0], pos[1]]);
    if skill == 98 {
        pos[2] = 100;
    }
    let mut p = PlayerCharacter::load_job(&assets.pvf, 3, pos.map(|v| v as f32), kind, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, active.actor_id]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.objects
        .install_scene([0x111, active.actor_id], false, [].into());
    p.runtime.damage.clock = || 0;
    p.particles.quality = 2;
    p.runtime.resources.facing = facing;
    let mut levels = vec![[skill as u8, 1], [86, 1], [91, 1], [102, 1]];
    if skill == 43 {
        levels[0][1] = 5;
        levels.push([93, 1]);
    }
    if skill == 100 {
        levels.push([110, 1]);
    }
    p.install_skills(&assets.pvf, &levels)?;
    let item = [33023, 33324, 33622, 33925, 34236][kind];
    let mut ch = room.view.character.clone();
    ch.job = 3;
    ch.growth = 0x14;
    ch.level = 60;
    ch.appearance = dnf_protocol::default_appearance(3)?;
    let weapon = ch
        .appearance
        .iter_mut()
        .find(|v| v.slot == 9)
        .context("missing Mage weapon")?;
    weapon.item = item;
    weapon.look = item;
    room.view = ActorView::prepare(assets, &mut p, ch)?;
    witch_entry(&mut p, skill, grade)?;
    active.player = p;
    let mut retained = Canvas::desktop()?;
    let mut pose = vec![];
    let until = match skill {
        97 => 21400,
        100 => 6000,
        109 => 18000,
        103..=106 => 18000,
        99 | 101 => 13000,
        _ => 4200,
    };
    let mut visible = false;
    let mut powder = false;
    let mut premonition = false;
    let mut attacked = false;
    let mut monsters = std::collections::BTreeSet::new();
    let mut emitted = dnf_game::particle_scene::ParticleScene::default();
    let mut circle = [false; 7];
    let mut operated = false;
    let mut assembled = false;
    for now in (0..=until).step_by(40) {
        let p = &mut active.player;
        let map = room.world.collision_map();
        p.update(now, &Default::default(), Some(map))?;
        if skill == 100
            && p.runtime
                .pending_request()
                .is_some_and(|r| r.state == CharacterState::Casting && r.arguments == [1])
        {
            // 752A02 的两次抽取使用原随机源，第二次命中 110 的等级一门限。
            let chance = p.runtime.skills.skills[&110].level_data(0, 1, None) as u32;
            p.runtime.damage.random.borrow_mut().seed = (0..)
                .find(|&seed| {
                    let mut random = dnf_game::random::SeededRandom { seed };
                    random.next_value() % 1000 == [990, 500, 50][grade as usize]
                        && random.next_value() % 1000 < chance
                })
                .unwrap();
        }
        p.apply_local_notifications()?;
        if matches!(skill, 89 | 90)
            && !attacked
            && p.runtime.action.state == CharacterState::Standing
        {
            attacked = true;
            p.receive_state(&StateRequest {
                state: CharacterState::NormalAttack,
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
        }
        if matches!(skill, 43 | 109) {
            let battle = &mut room.combat.battle;
            battle.update(p, map, now, &[])?;
            battle.deliver_player_dolls(&assets.pvf, map, p, now, &mut vec![])?;
            battle.resolve_monster_summons(&assets.pvf, map, p, &mut emitted, now)?;
            for m in &mut battle.monsters {
                monsters.insert(m.info.monster_index);
                p.particles.advance_monster_particles(
                    &assets.pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    now,
                )?;
            }
        }
        p.advance_particles(&assets.pvf)?;
        let mut new_device_frame = false;
        if matches!(skill, 104..=106) {
            let (index, state) = match skill {
                104 => (23052, MageState::MegaDrill),
                105 => (23054, MageState::FluoreCollider),
                _ => (23056, MageState::HeatingFurnace),
            };
            let live = p
                .objects
                .instances
                .iter()
                .any(|o| !o.dead && o.definition.index == index);
            let working = live && p.runtime.action.state == CharacterState::for_job(state);
            new_device_frame = (!assembled && live) || (!operated && working);
            assembled |= live;
            operated |= working;
        }
        let mut new_circle_frame = false;
        if skill == 109 {
            let previous = circle;
            circle[6] |= p.effects.zoom_frame(now).is_some_and(|z| z.scale > 1.);
            circle[0] |= p.objects.instances.iter().any(|o| {
                o.fluore_circle()
                    && o.attached
                        .iter()
                        .any(|a| a.path.to_ascii_lowercase().contains("fluorerasa/thunder"))
            });
            for particle in &p.particles.particles {
                if let dnf_game::particle_scene::Visual::Animation(path, _) = &particle.visual {
                    let lower = path.to_ascii_lowercase();
                    circle[1] |= lower.contains("fluorerasa/expparticle");
                    circle[2] |= lower.contains("fireexplosionparticle") && particle.scale > 1.;
                    circle[3] |= lower.contains("lanternfactory/expparticle");
                    circle[4] |= lower.contains("frostspin/expparticle");
                    circle[5] |= lower.contains("plutopunch/expparticle");
                }
            }
            new_circle_frame = previous != circle;
        }
        let attached = p.effects.animations.iter().any(|e| e.attached);
        powder |= p.effects.animations.iter().any(|e| {
            e.attached && (e.path.contains("chillingpowder") || e.path.contains("deathpowder"))
        });
        premonition |= p
            .effects
            .animations
            .iter()
            .any(|e| e.attached && e.path.contains("successpremonition"));
        visible |= attached || !p.objects.instances.is_empty();
        if !(matches!(
            now,
            0 | 120
                | 280
                | 480
                | 680
                | 880
                | 1040
                | 1200
                | 1560
                | 2000
                | 3000
                | 3800
                | 5200
                | 5360
                | 5440
                | 5800
                | 8200
                | 10000
                | 15000
                | 20520
                | 20760
        ) || now == until
            || new_circle_frame
            || new_device_frame)
        {
            continue;
        }
        let mut full = Canvas::desktop()?;
        let mut scene = room.scene(assets, font, &active)?;
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        scene.render(assets, font, &mut full)?;
        assert_eq!(full.pixels.len(), 854 * 480);
        assert!(
            retained.pixels == full.pixels,
            "{skill} {kind} {grade} {facing:?} {now}"
        );
        // 仅保存已通过整帧比对的样本，沿用桌面画布的实际像素行距。
        if kind == 4
            && grade == 1
            && (new_circle_frame
                || new_device_frame
                || now == until
                || matches!(now, 120 | 1040 | 3000))
            && let Some(dir) = std::env::var_os("DNF_WITCH_RENDER_DIR")
        {
            full.save(
                &std::path::PathBuf::from(dir).join(format!("skill-{skill}-{facing:?}-{now}.png")),
            )?;
        }
        if now == 120 {
            pose = full.pixels.to_vec();
        }
    }
    if matches!(skill, 11 | 97 | 99 | 100 | 101) {
        assert!(visible, "missing {skill}");
    }
    if matches!(skill, 104..=106) {
        assert!(assembled, "未生成装置 {skill} {grade} {kind} {facing:?}");
        assert!(
            operated || (skill == 104 && grade == 0),
            "未进入操纵 {skill} {grade} {kind} {facing:?}"
        );
    }
    if skill == 97 {
        assert!(active.player.candy_gauge().is_none());
    }
    if matches!(skill, 89 | 90) {
        assert!(attacked);
        assert_eq!(powder, kind == 4, "{skill} {kind} {facing:?}");
    }
    if skill == 100 {
        assert_eq!(premonition, grade != 0, "{skill} {grade} {kind} {facing:?}");
        assert!(
            !active
                .player
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("successpremonition"))
        );
    }
    if skill == 109 {
        assert!(monsters.contains(&60042));
        assert_eq!(
            circle, [true; 7],
            "技能 109 雷光、电圈解体、火焰、工厂解体、冰霜解体、暗影拳解体、镜头 {kind} {facing:?}"
        );
    }
    if skill == 43 {
        assert!(monsters.contains(&60010));
    }
    Ok(pose)
}

/// 五种武器须能分别绘出准备姿势，两侧均不能丢失魔法星弹和幸运棒棒糖。
#[test]
fn witch_weapon_and_missile_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut poses = vec![];
        for kind in 0..5 {
            let pose = frames(&mut assets, &mut font, 11, kind, 0, facing)?;
            assert!(!poses.contains(&pose), "duplicate weapon {kind} {facing:?}");
            poses.push(pose);
        }
        for id in [89, 90, 92, 95, 97, 98, 100] {
            for kind in (if id == 98 { 4 } else { 0 })..5 {
                let grades: &[i32] = if kind == 4 && matches!(id, 95 | 100) {
                    &[0, 1, 2]
                } else {
                    &[1]
                };
                for &grade in grades {
                    frames(&mut assets, &mut font, id, kind, grade, facing)
                        .with_context(|| format!("witch {id} {kind} {grade} {facing:?}"))?;
                }
            }
        }
    }
    Ok(())
}

/// 两侧各验证三个档位，觉醒没有实验抽签。
#[test]
fn witch_device_and_potion_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        for id in [43, 99, 101, 103, 104, 105, 106, 109] {
            for kind in 0..5 {
                let grades: &[i32] = if kind == 4 && id != 109 {
                    &[0, 1, 2]
                } else {
                    &[1]
                };
                for &grade in grades {
                    frames(&mut assets, &mut font, id, kind, grade, facing)
                        .with_context(|| format!("witch {id} {kind} {grade} {facing:?}"))?;
                }
            }
        }
    }
    Ok(())
}
