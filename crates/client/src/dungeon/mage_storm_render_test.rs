//! 正式桌面视口下验证指定落点、冰墙扇面及带独立附层的法阵。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

/// 起手、满蓄、重复施法、消失前后分别比较局部与全量绘制，并用去掉对象的同帧核实可见像素。
#[test]
fn mage_elementalist_storm_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        for (id, prepare, release, motion, limit, end) in [
            (55, 800, 800, 3, 800, 7500),
            (56, 1000, 800, 2, 0, 5000),
            (59, 1000, 900, 1, 800, 13000),
        ] {
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            let mut pos = active.player.runtime.position();
            pos[0] = room.world.collision_map().columns() as i32 * 8;
            room.world.follow_world([pos[0], pos[1]]);
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 3, pos.map(|n| n as f32), 2, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, active.actor_id]);
            p.runtime.resources.facing = facing;
            p.install_skills(&assets.pvf, &[[id as u8, 1]])?;
            let mut ch = room.view.character.clone();
            ch.job = 3;
            ch.level = 60;
            ch.growth = 1;
            ch.appearance.clear();
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            let cast = |p: &mut PlayerCharacter, arguments| {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })
            };
            p.runtime.controlling = false;
            let mut args = vec![
                0,
                0,
                id,
                prepare,
                release,
                motion,
                4,
                if id == 59 { 0 } else { 4 },
            ];
            if limit > 0 {
                args.extend([1000, 1000, -1, limit]);
            }
            cast(&mut p, args)?;
            active.player = p;
            let mut retained = Canvas::desktop()?;
            let mut visible = std::collections::BTreeSet::new();
            let mut pillars = false;
            let mut pillar_pixels = false;
            let start = prepare + limit;
            let mut marks = vec![
                0,
                prepare,
                start,
                start + 100,
                start + 300,
                start + 500,
                start + end,
            ];
            marks.extend(
                match id {
                    55 => vec![
                        900, 1000, 1100, 1200, 1260, 1400, 1700, 2000, 4000, 5000, 5800,
                    ],
                    56 => vec![800, 1800, 3900, 4000, 4140, 4280, 4300],
                    _ => vec![
                        600, 900, 1200, 2200, 4400, 7300, 9300, 9500, 9700, 10100, 11000,
                    ],
                }
                .into_iter()
                .map(|n| start + n),
            );
            for now in (0..=start + end).step_by(20) {
                let p = &mut active.player;
                p.update(now, &Default::default(), None)?;
                if now == start {
                    p.runtime.controlling = true;
                    cast(p, if id == 56 { vec![1] } else { vec![1, limit] })?;
                }
                if now > start {
                    p.apply_local_notifications()?;
                }
                if id == 55 && matches!(now - start, 1000 | 2200 | 3400 | 4600) {
                    cast(p, vec![1])?;
                }
                p.advance_particles(&assets.pvf)?;
                pillars |= p
                    .objects
                    .effects
                    .iter()
                    .any(|e| e.path.is_empty() && e.attached.len() == 9);
                if !marks.contains(&now) {
                    continue;
                }
                let indices = p
                    .objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead)
                    .map(|o| o.definition.index)
                    .collect::<Vec<_>>();
                let [cx, cy, _] = p.camera_position();
                room.world.follow_world([cx, cy]);
                let mut full = Canvas::desktop()?;
                {
                    let mut scene = room.scene(&mut assets, &mut font, &active)?;
                    retained.begin_frame();
                    scene.render_frame(&mut assets, &mut font, &mut retained)?;
                    retained.finish_frame();
                    scene.render(&mut assets, &mut font, &mut full)?;
                }
                assert!(
                    retained.pixels == full.pixels,
                    "id={id} {facing:?} now={now}"
                );
                // 空主体没有纹理。只取走它的附层，保留法阵、时钟及全部地图节点，核实可见像素来自冰柱。
                if id == 59 && pillars && !pillar_pixels {
                    let mut attached = Vec::new();
                    for (index, fx) in active.player.objects.effects.iter_mut().enumerate() {
                        if fx.path.is_empty() && !fx.attached.is_empty() {
                            attached.push((index, std::mem::take(&mut fx.attached)));
                        }
                    }
                    if !attached.is_empty() {
                        let mut baseline = Canvas::desktop()?;
                        room.scene(&mut assets, &mut font, &active)?.render(
                            &mut assets,
                            &mut font,
                            &mut baseline,
                        )?;
                        for (index, layers) in attached {
                            active.player.objects.effects[index].attached = layers;
                        }
                        pillar_pixels = full.pixels != baseline.pixels;
                    }
                }
                if indices.iter().any(|i| !visible.contains(i)) {
                    let objects = std::mem::take(&mut active.player.objects.instances);
                    let mut baseline = Canvas::desktop()?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut baseline,
                    )?;
                    active.player.objects.instances = objects;
                    if full.pixels != baseline.pixels {
                        visible.extend(indices);
                    }
                }
            }
            assert!(
                visible.contains(&match id {
                    55 => 23020,
                    56 => 23022,
                    _ => 23027,
                }),
                "缺少对象可见像素 {id} {facing:?} {visible:?}"
            );
            if id == 59 {
                assert!(pillars && pillar_pixels, "冰柱附层 {facing:?}");
            }
            assert!(active.player.objects.instances.is_empty(), "id={id}");
            assert!(active.player.objects.effects.is_empty());
            assert!(active.player.particles.particles.is_empty());
            assert_eq!(
                active
                    .player
                    .particles
                    .generator_count_with_objects(&active.player.objects),
                0
            );
            assert!(!active.player.effects.animations.iter().any(|a| a.attached));
            assert!(active.player.runtime.cursor_effects().next().is_none());
        }
    }
    Ok(())
}

/// 同一份角色施法分别送到 APC 接触与普通怪物战斗帧。有效框只能结算一击，九层冰柱不得产生额外命中。
#[test]
fn mage_elementalist_storm_contacts() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let rules = dnf_game::combat::damage::DamageRules::load(&assets.pvf)?;
    for id in [55, 56, 59] {
        for character in [true, false] {
            let (mut room, active) = room_fixture_test::setup(&mut assets, 0)?;
            let [x, y, _] = room.combat.battle.monsters[0].position();
            let actor = match id {
                56 => [x, y - 37, 0],
                59 => [x - 350, y, 0],
                _ => [x, y, 0],
            };
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 3, actor.map(|n| n as f32), 2, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, active.actor_id]);
            p.runtime.resources.facing = MovementDirection::Right;
            p.runtime.damage.clock = || 0;
            p.install_skills(&assets.pvf, &[[id as u8, 1]])?;
            let state = |p: &mut PlayerCharacter, arguments| {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })
            };
            state(
                &mut p,
                match id {
                    55 => vec![0, 0, 55, 800, 800, 3, 4, 4, 1000, 1000, -1, 800],
                    56 => vec![0, 0, 56, 1000, 800, 2, 4, 4],
                    _ => vec![0, 0, 59, 1000, 900, 1, 4, 0, 1000, 1000, -1, 800],
                },
            )?;
            state(&mut p, if id == 56 { vec![1] } else { vec![1, 800] })?;
            if id == 55 {
                state(&mut p, vec![1])?;
            }
            let mut target =
                PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 0)?;
            target.runtime.network_identity = Some([0x111, 22]);
            target.runtime.damage.clock = || 0;
            target.update(0, &Default::default(), None)?;
            let mut packets = Vec::new();
            let mut last = None;
            let mut stuck = -1;
            let mut effects = Vec::new();
            let hp = if character {
                target.runtime.hp.value
            } else {
                room.combat.battle.monsters[0].hp
            };
            for now in (20..=800).step_by(20) {
                p.update(now, &Default::default(), None)?;
                if character {
                    target.update(now, &Default::default(), None)?;
                    packets.extend(crate::dungeon::apc::contacts(
                        None,
                        &mut p,
                        &mut target,
                        &rules,
                        &mut last,
                        &mut stuck,
                        None,
                        None,
                        now,
                        &mut effects,
                    )?);
                } else {
                    room.combat
                        .battle
                        .update(&mut p, room.world.collision_map(), now, &[])?;
                    if room.combat.battle.monsters[0].hp < hp {
                        break;
                    }
                }
            }
            if character {
                assert_eq!(packets.len(), 1, "角色命中次数 {id}");
                assert!(target.runtime.hp.value < hp, "角色伤害 {id} {:?}", packets);
            } else {
                assert!(room.combat.battle.monsters[0].hp < hp, "怪物伤害 {id}");
            }
        }
    }
    Ok(())
}
