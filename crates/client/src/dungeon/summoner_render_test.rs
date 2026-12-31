//! 原始装备、施法输入和 15h/16h 交付共用地下城入口，检查主从动画与地图重绘。
use super::*;
use crate::audio::{Command, Group};
use dnf_game::character::action_entry::ActionMotion;
use dnf_game::character::attribute_record::AttributeRecord;
use dnf_protocol::{inventory::Item, player::CharacterStats};
use std::path::Path;

/// 构建已觉醒角色。扫把只作强制穿戴的绘图样本，不修改游戏中的装备资格。
fn setup(
    assets: &mut Assets,
    weapon: u32,
    skills: &[u8],
    right: bool,
) -> Result<(DungeonScene, ActiveCharacter)> {
    // 追加指令会再向前冲刺 400，洛兰出生房间在地图边界不能继续跟随。
    let dungeon = if skills.contains(&82) {
        benchmark_room::ASTRAY_THIEF
    } else {
        benchmark_room::LORIEN
    };
    let (mut room, old) = benchmark_room::setup_monsters(assets, 0, 0, dungeon)?;
    let mut ch = room.view.character.clone();
    ch.job = 3;
    ch.level = 60;
    ch.growth = 0x12;
    ch.appearance = dnf_protocol::default_appearance(ch.job)?;
    let look = ch
        .appearance
        .iter_mut()
        .find(|v| v.slot == 9)
        .context("missing weapon")?;
    look.item = weapon;
    look.look = weapon;
    let mut details = benchmark_room::swordman_details(assets, old.actor_id, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, ch.job)?;
    details.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 2)?.wire(100))?;
    details.skills = skills
        .iter()
        .copied()
        .chain([48, 75])
        .map(|id| [id, 1])
        .collect();
    details.equipment[0].id = weapon;
    details.equipment[0].look = weapon;
    details.equipment[0].durability = 1;
    let mut active = ActiveCharacter::from_assets(assets, &ch, &details, false, 0)?;
    room.combat.battle.install_control(active.actor_id, None, 0);
    let [mut x, y] = room.world.ground_position([320, 340]);
    if skills.contains(&82) {
        let center = room.world.collision_map().columns() as i32 * 8;
        x = if center >= 550 {
            center
        } else if right {
            100
        } else {
            center * 2 - 100
        };
    }
    room.world.follow_world([x, y]);
    let p = &mut active.player;
    p.runtime.controlling = true;
    p.runtime.physics.locally_controlled = true;
    p.runtime.damage.clock = || 0;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.place_in_room(room.entry.room().context("missing room")?, 0, [x, y])?;
    p.particles.quality = 2;
    p.runtime.skill_input.entries.fill(None);
    let mut bag = dnf_protocol::inventory::CNRDInventory::default();
    for (slot, id, additional) in [(0, 0, 10000), (73, 3037, 100)] {
        bag.spaces.entry(0).or_default().insert(
            slot,
            Item {
                slot,
                id,
                additional,
                ..Default::default()
            },
        );
    }
    room.materials
        .refresh(&bag, &mut p.skill_environment.inventory);
    room.view = ActorView::prepare(assets, p, ch)?;
    room.focus(true);
    Ok((room, active))
}

/// 正常整帧、跨阶段保留图和裁剪重放必须逐像素一致，所有画布均使用同一桌面尺寸。
fn frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
    dir: Option<&Path>,
    label: &str,
) -> Result<()> {
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    let mut full = Canvas::desktop()?;
    scene.render(assets, font, &mut full)?;
    assert_eq!([full.width, full.height], [854, 480]);
    assert!(full.pixels == retained.pixels, "{label} retained");
    if let Some(dir) = dir {
        full.save(&dir.join(format!("{label}.png")))?;
    }
    let rect = [118, 100, 404, 280];
    full.replay_region(rect);
    let [x, y, w, h] = rect;
    let x = x + full.ime_origin_x();
    for (i, row) in full.pixels.chunks_exact(full.width).enumerate() {
        let expected = &retained.pixels[i * full.width..(i + 1) * full.width];
        if (y..y + h).contains(&(i as i32)) {
            let (l, r) = (x as usize, (x + w) as usize);
            assert!(row[l..r] == expected[l..r], "{label} region row={i}");
            assert!(row[..l].iter().chain(&row[r..]).all(|&v| v == 0));
        } else {
            assert!(row.iter().all(|&v| v == 0));
        }
    }
    Ok(())
}

/// 按原指令登记的快捷键消耗和字符串引用核验，采用真实扣费累计值，排除施法期间的自动回蓝。
fn check_use(
    skill: u8,
    weapon: u32,
    active: &ActiveCharacter,
    before: i32,
    sounds: &[String],
) -> Result<()> {
    let p = &active.player;
    let evidence = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/pvf-script/evidence");
    let proof: serde_json::Value =
        serde_json::from_slice(&std::fs::read(evidence.join("summoner.json"))?)?;
    let costs: Vec<[i32; 5]> = serde_json::from_value(proof["expenses"].clone())?;
    let kind = WEAPONS.iter().position(|&id| id == weapon).unwrap() as i32;
    assert_eq!(p.getWeaponSubType(), kind);
    let &[_, _, _, base, cool] = costs
        .iter()
        .find(|row| row[..3] == [skill.into(), kind, 0])
        .context("missing original skill cost")?;
    let s = &p.runtime.skills.skills[&i32::from(skill)];
    let bonus = skill == 25 && weapon == 33925;
    assert_eq!(s.level, 1 + i32::from(bonus));
    let expected = if bonus {
        s.mp_cost(s.level, None)?
    } else {
        base
    };
    assert_eq!(
        p.skill_environment.consumed_mp - before,
        expected,
        "{skill} {weapon} MP"
    );
    assert_eq!(s.cool_time_duration_ms, cool, "{skill} {weapon} CD");
    let resources: serde_json::Value =
        serde_json::from_slice(&std::fs::read(evidence.join("summoner-resources.json"))?)?;
    let table = resources["native_sounds"]
        .as_array()
        .context("missing native sounds")?;
    // 顺序按 751C00…751FE2 的两个分支表；最后一个契约的汇合处没有等长跳转。
    let entries = match skill {
        30 => vec![0x7535D7],
        49 => vec![0x75122A, 0x75153C],
        50 => vec![0x75158F],
        81 => vec![0x75165B],
        _ => {
            let n = [21, 22, 23, 24, 25, 44, 45, 46, 47, 80, 76, 77, 78, 79, 82]
                .iter()
                .position(|&v| v == skill)
                .unwrap();
            let mut rows = vec![if n == 14 {
                0x751E2E
            } else {
                0x751C16 + 0x26 * n
            }];
            if n <= 8 {
                rows.push(if n == 8 {
                    0x751FDC
                } else {
                    0x751EA8 + 0x26 * n
                });
            }
            rows
        }
    };
    for address in entries {
        let row = table
            .iter()
            .find(|x| x["entry"] == format!("{address:X}"))
            .context("missing voice address")?;
        let tag = row["tag"].as_str().context("missing voice tag")?;
        assert_eq!(
            sounds.iter().filter(|s| s.as_str() == tag).count(),
            1,
            "{skill} {weapon} {tag} {sounds:?}"
        );
    }
    Ok(())
}

/// 从 CHR 的动作标签重取 LAY 装备层，与当前实际场景中的控件和同步方向逐一校对。
fn check_layers(
    scene: &Scene,
    assets: &mut Assets,
    room: &DungeonScene,
    active: &ActiveCharacter,
) -> Result<()> {
    let p = &active.player;
    let (motion, _) = p
        .runtime
        .resources
        .motions
        .getCurrentAnimation()
        .context("missing casting motion")?;
    let tag = match motion.action {
        ActionMotion::ThrowPrepare => format!("[throw motion {}-1]", motion.index + 1),
        ActionMotion::ThrowRelease => format!("[throw motion {}-2]", motion.index + 1),
        ActionMotion::Buff => "[buff motion]".to_owned(),
        _ => return Ok(()),
    };
    let ch = &room.view.character;
    let layers = crate::appearance::AppearanceMotion::load_runtime_at(assets, ch, &tag, None)?;
    assert!(!layers.weapon_layers.is_empty(), "{tag}");
    for layer in &layers.weapon_layers {
        let id = scene.find(&format!("appearance-{}-{}-{layer}", ch.slot, ch.name))?;
        let control = &scene.document().controls[id.index()];
        assert!(
            control.strings.contains(&layers.layers[*layer]),
            "{tag} {:?} {:?}",
            control.strings,
            layers.layers[*layer]
        );
        assert_eq!(
            scene.mirrored_animations.contains(&id.index()),
            p.runtime.resources.facing == MovementDirection::Left
        );
    }
    Ok(())
}

/// 法阵、门和角色本体分别检查，精灵升级时只使用同房间上一次实际施法交付的介质。
fn replay(
    assets: &mut Assets,
    font: &mut Font,
    dir: Option<&Path>,
    weapon: u32,
    skills: &[u8],
    right: bool,
) -> Result<()> {
    let (mut room, mut active) = setup(assets, weapon, skills, right)?;
    assert!(room.world.mobile_wide);
    let mut retained = Canvas::desktop()?;
    let mut audio = crate::audio::SceneAudio::default();
    let mut ui = crate::game_ui::GameUi::default();
    let key = active.player.skill_environment.bindings.shortcuts[0];
    let mut now = 0;
    for &skill in skills {
        let index =
            active.player.runtime.skills.skills[&i32::from(skill)].static_data(2, None) as u32;
        active.player.runtime.skill_input.entries[0] = Some(i32::from(skill));
        let mut seen = std::collections::BTreeSet::new();
        let mut sounds = Vec::new();
        let mut gate_sound = None;
        let mut appeared = None;
        let mut peak_particles = 0;
        let start = now;
        let prefix = format!("{skill}-{weapon}-{}", u8::from(right));
        let before = active.player.skill_environment.consumed_mp;
        let mut stats = None;
        for elapsed in (0..=8000).step_by(40) {
            now = start + elapsed + 40;
            room.devices.primary.set_key(key, elapsed == 40);
            room.update(
                assets,
                &mut active,
                now,
                now as u64,
                true,
                &mut audio,
                &mut ui,
            )
            .with_context(|| format!("{prefix} t={now}"))?;
            audio.actor(active.actor_id.into(), &mut active.player);
            for cmd in audio.drain() {
                match cmd {
                    Command::Play { tag, group, .. } => {
                        if tag == "BOODONG_CIRCLE_LOOP" {
                            assert!(matches!(group, Group::Object(_, 10000)));
                            assert!(gate_sound.replace(group).is_none());
                        }
                        sounds.push(tag);
                    }
                    Command::Stop(g) if Some(g) == gate_sound => {
                        gate_sound = None;
                    }
                    _ => {}
                }
            }
            let p = &active.player;
            if p.runtime.action.state == CharacterState::Casting {
                assert!(
                    p.runtime
                        .resources
                        .motions
                        .current_attack_boxes()
                        .is_empty(),
                    "{prefix} t={now}"
                );
            }
            if stats.is_none() && p.runtime.action.state == CharacterState::Casting {
                let skl = &p.runtime.skills.skills[&i32::from(skill)];
                let (motion, anim) = p
                    .runtime
                    .resources
                    .motions
                    .getCurrentAnimation()
                    .context("missing preparation")?;
                assert_eq!(motion.index, skl.static_data(3, None) as usize);
                assert!(
                    anim.current_frame()
                        .is_none_or(|f| f.attack_boxes.is_empty())
                );
                assert_eq!(
                    p.runtime.movement.animation_rate,
                    p.runtime.attributes.action_speed("[cast speed]")?
                );
                stats = Some((
                    p.skill_environment.consumed_mp - before,
                    skl.cool_time_duration_ms,
                    motion,
                    anim.speed_percent,
                ));
            }
            peak_particles = peak_particles.max(p.particles.particles.len());
            let summon = room
                .summons
                .0
                .iter()
                .find(|s| s.index == index && !s.circle.is_empty());
            let monster = room
                .combat
                .battle
                .monsters
                .iter()
                .find(|m| m.info.monster_index as u32 == index);
            if monster.is_some() {
                appeared.get_or_insert(now);
            }
            let phase = if let Some(s) = summon {
                let f = s.circle[0].1.frame.unwrap_or_default();
                if skill == 82 && f >= 15 {
                    "close"
                } else if skill == 82 && f >= 14 {
                    "exit"
                } else if skill == 82
                    && (f > 12 || f == 12 && s.circle[0].1.frame_elapsed_ms() >= 800)
                {
                    "walk"
                } else if skill == 82 && f >= 12 {
                    "move"
                } else if skill == 82 && f >= 10 {
                    "light"
                } else if skill == 82 && f >= 8 {
                    "open"
                // 上位精灵的出场只有两帧，各 500 毫秒；按各自 ANI 的帧数确定持续阶段。
                } else if f >= (s.circle[0].1.clip.frames.len() / 2).clamp(1, 3) {
                    "circle"
                } else {
                    "start"
                }
            } else if appeared.is_some_and(|t| now - t >= if skill == 82 { 1600 } else { 480 })
                && p.runtime.action.state == CharacterState::Standing
            {
                "end"
            } else if monster.is_some() {
                "body"
            } else if p.runtime.action.state == CharacterState::Casting {
                "cast"
            } else {
                continue;
            };
            if !seen.insert(phase) {
                continue;
            }
            let label = format!("{prefix}-{phase}");
            let mut scene = room
                .scene(assets, font, &active)
                .with_context(|| label.clone())?;
            check_layers(&scene, assets, &room, &active)?;
            if let Some(s) = summon {
                assert_eq!(s.right, right, "{label}");
                if skill == 82 {
                    let control = |n| scene.find(&format!("summon-door-{}-{n}", s.id));
                    let main = control(0)?;
                    if phase == "light" {
                        assert!(
                            scene
                                .flashes
                                .iter()
                                .any(|&(layer, effect, c)| layer == Layer::Cover.draw_order()
                                    && effect == 2
                                    && c[3] > 0)
                        );
                        assert!(!p.particles.particles.is_empty());
                    }
                    if matches!(phase, "move" | "walk") {
                        let a = control(3)?;
                        let b = control(4)?;
                        let [x, _] = scene.state(main)?.position;
                        let [cx, cy] = scene.state(a)?.position;
                        let dx = if right { cx - x } else { x - cx };
                        if phase == "move" {
                            assert!((-35..=-32).contains(&dx), "{label} dx={dx}");
                        } else {
                            assert!((29..=35).contains(&dx), "{label} dx={dx}");
                        }
                        assert_eq!(scene.state(b)?.position, [cx, cy]);
                        let [left, top, width, height] = scene.visual_clips[&a.index()];
                        assert_eq!(
                            scene.visual_clips[&a.index()],
                            scene.visual_clips[&b.index()]
                        );
                        let view = room.world.screen_view();
                        assert_eq!(view.width, 854);
                        assert_eq!([top + cy, height], [0, 480]);
                        assert_eq!(
                            [left + cx, left + cx + width],
                            if right {
                                [x - 10, view.left + 854]
                            } else {
                                [view.left, x + 10]
                            }
                        );
                    } else {
                        assert!(control(3).is_err() && control(4).is_err(), "{label}");
                    }
                }
            }
            frame(&mut scene, assets, font, &mut retained, dir, &label)?;
            if phase == "end" {
                let (slot, aura) = p
                    .effects
                    .status_layers
                    .iter()
                    .enumerate()
                    .find(|(_, e)| e.path.ends_with("summonmonsterauraarea.ani"))
                    .context("missing aura")?;
                assert!(
                    aura.attached && aura.animation.finished && aura.layer >= 0 && !aura.ground
                );
                assert_eq!(aura.animation.frame, Some(0));
                let aura = scene.find(&format!(
                    "actor-status-layer-{}-{slot}",
                    room.view.character.slot
                ))?;
                assert!(!scene.mirrored_animations.contains(&aura.index()));
                assert_eq!(
                    scene.state(aura)?.position,
                    room.world
                        .screen_position(p.runtime.position(), Layer::Normal)
                );
                scene.states[aura.index()].visible = false;
                let mut without_aura = Canvas::desktop()?;
                scene.render(assets, font, &mut without_aura)?;
                assert!(
                    without_aura.pixels != retained.pixels,
                    "{label} invisible aura"
                );
                scene.states[aura.index()].visible = true;
                let m = monster.context("missing summoned monster")?;
                let [net, uid] = m.identity();
                let body = scene.find(&format!("mob-{net}-{uid}-{}", m.body_layer()))?;
                assert_eq!(m.summon_mark(active.actor_id, 0), Some(1), "{label}");
                scene.find(&format!("summon-mark-{net}-{uid}"))?;
                scene.states[body.index()].visible = false;
                let mut without = Canvas::desktop()?;
                scene.render(assets, font, &mut without)?;
                assert!(
                    without.pixels != retained.pixels,
                    "{label} invisible monster"
                );
                break;
            }
        }
        check_use(skill, weapon, &active, before, &sounds)?;
        for stage in ["cast", "start", "circle", "end"] {
            assert!(
                seen.contains(stage),
                "{prefix} missing {stage} stages={seen:?} sounds={sounds:?} state={:?}",
                active.player.runtime.action.state
            );
        }
        if skill == 82 {
            for stage in ["open", "light", "move", "walk", "exit", "close"] {
                assert!(seen.contains(stage), "{prefix} missing {stage}");
            }
            assert!(
                peak_particles > 0 && gate_sound.is_none(),
                "{prefix} door effects"
            );
            let gate = sounds
                .iter()
                .map(String::as_str)
                .filter(|v| v.starts_with("CASILLAS_DOOR_") || *v == "BOODONG_CIRCLE_LOOP")
                .collect::<Vec<_>>();
            assert_eq!(
                gate,
                [
                    "CASILLAS_DOOR_FLASH",
                    "CASILLAS_DOOR_OPEN",
                    "BOODONG_CIRCLE_LOOP",
                    "CASILLAS_DOOR_CLOSE"
                ]
            );
        }
        if let Some((id, amount)) = match skill {
            44 => Some((0, 110)),
            46 | 47 => Some((3037, 3)),
            82 => Some((3037, 7)),
            _ => None,
        } {
            let rows = room.materials.take_request().context("missing cast cost")?;
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].id, rows[0].amount), (id, amount), "{prefix}");
        }
        if skill == 82 {
            // 同一冷却期再次按下原快捷键。按 05 的实际阶段采样，不能重新消耗七个碎片。
            let owner = active
                .player
                .runtime
                .network_identity
                .context("missing owner")?;
            assert_eq!(room.combat.battle.casillas_stage(owner), Some((true, -1)));
            let mut stages = std::collections::BTreeSet::new();
            let mut voice = 0;
            for step in 0..400 {
                now += 20;
                room.devices.primary.set_key(key, step == 1);
                room.update(
                    assets,
                    &mut active,
                    now,
                    now as u64,
                    true,
                    &mut audio,
                    &mut ui,
                )?;
                audio.actor(active.actor_id.into(), &mut active.player);
                for command in audio.drain() {
                    if matches!(command,Command::Play{tag,..} if tag=="WZ_CASILLAS_SWORD") {
                        voice += 1;
                    }
                }
                let (available, stage) = room
                    .combat
                    .battle
                    .casillas_stage(owner)
                    .context("missing Casillas")?;
                if available || !stages.insert(stage) {
                    continue;
                }
                let mut scene = room.scene(assets, font, &active)?;
                frame(
                    &mut scene,
                    assets,
                    font,
                    &mut retained,
                    dir,
                    &format!("{prefix}-order{stage}"),
                )?;
                if stage < 0 {
                    break;
                }
            }
            assert_eq!(voice, 1);
            assert_eq!(
                stages,
                [-1, 0, 1, 2, 3, 4].into_iter().collect(),
                "{prefix} sword"
            );
            assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
        }
        eprintln!(
            "{prefix} phases={seen:?} elapsed={} particles={peak_particles} cast={stats:?}",
            now - start
        );
    }
    Ok(())
}

/// 魔法师正常入图，固定地图粒子时钟与画质以便逐次对比。
fn resources() -> Result<(Assets, Font, Option<std::path::PathBuf>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "common-skill-resources.json",
        "character-action-resources.json",
    ] {
        assets.mount(name)?;
    }
    assets.options.game.0[3] = 2;
    assets.particle_random = dnf_game::particle_scene::ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    for tick in (0..=21_000).step_by(8) {
        assets.effect_monitor.update(2, || tick, || tick);
    }
    let font = Font::new(assets.font()?)?;
    let dir = std::env::var_os("DNF_SUMMONER_FRAMES").map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    Ok((assets, font, dir))
}

/// 经正常地下城挂载读取全部依赖 ANI 的每个不同 IMG 帧，包含回放中没有随机选到的动作。
#[test]
fn summoner_mounted_animations() -> Result<()> {
    let (mut assets, _, _) = resources()?;
    let _room = benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/summoner-resources.json");
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(manifest)?)?;
    let scripts = data["scripts"]
        .as_object()
        .context("missing summoner paths")?;
    let mut checked = std::collections::BTreeSet::new();
    let mut failures = Vec::new();
    for name in scripts.keys().filter(|s| s.ends_with(".ani")) {
        let clip = assets.animation(name).with_context(|| name.to_owned())?;
        for (image, number) in clip.frames.iter().filter_map(|f| f.image.as_ref()) {
            if checked.insert((image.to_ascii_lowercase(), *number))
                && let Err(error) = assets.sprite(image, *number)
            {
                failures.push(format!("{name} {image}[{number}] {error:#}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    assert!(!checked.is_empty());
    eprintln!("summoner IMG frames={}", checked.len());
    Ok(())
}

const WEAPONS: [u32; 5] = [33023, 33324, 33622, 33925, 34236];

/// 默认一把魔杖双向逐项回放，完整检查把每个技能扩展到五个实际武器条目。
fn directions() -> impl Iterator<Item = (bool, u32)> {
    let all = std::env::var_os("DNF_SUMMONER_WEAPONS").is_some();
    [true, false].into_iter().flat_map(move |right| {
        WEAPONS
            .into_iter()
            .filter(move |&w| all || w == 33622)
            .map(move |w| (right, w))
    })
}

/// 五种武器下的弗利特和各系召唤由实际快捷键输入触发，双向检查法阵与怪物绘制。
#[test]
fn summoner_room_render() -> Result<()> {
    let (mut assets, mut font, dir) = resources()?;
    for (right, weapon) in directions() {
        for seq in [
            &[82u8][..],
            &[21, 79, 47],
            &[22, 78],
            &[23, 76],
            &[24, 77],
            &[25],
            &[44],
            &[45],
            &[46],
        ] {
            replay(&mut assets, &mut font, dir.as_deref(), weapon, seq, right)?;
        }
    }
    for right in [true, false] {
        for weapon in WEAPONS {
            replay(&mut assets, &mut font, dir.as_deref(), weapon, &[80], right)?;
        }
    }
    Ok(())
}

/// 通过快捷键检查跟随、献祭、印记与狂化从起手到收招的独立图形、地面层和弹体。
#[test]
fn summoner_support_render() -> Result<()> {
    let (mut assets, mut font, dir) = resources()?;
    for (right, weapon) in directions() {
        for skill in [30u8, 49, 50, 81] {
            let (mut room, mut active) = setup(&mut assets, weapon, &[21, skill, 51], right)?;
            let mut retained = Canvas::desktop()?;
            let mut audio = crate::audio::SceneAudio::default();
            let mut ui = crate::game_ui::GameUi::default();
            let key = active.player.skill_environment.bindings.shortcuts[0];
            // 真实召唤亚德炎，跟随和狂化应在它身上起效，献祭再由它产生火焰爆炸。
            active.player.runtime.skill_input.entries[0] = Some(21);
            let mut warmup = 0;
            for now in (20..=2400).step_by(20) {
                room.devices.primary.set_key(key, now == 60);
                room.update(
                    &mut assets,
                    &mut active,
                    now,
                    now as u64,
                    true,
                    &mut audio,
                    &mut ui,
                )?;
                audio.actor(active.actor_id.into(), &mut active.player);
                drop(audio.drain());
                if active.player.runtime.action.state == CharacterState::Standing
                    && room
                        .combat
                        .battle
                        .monsters
                        .iter()
                        .any(|m| m.info.monster_index == 60007 && m.visible())
                {
                    warmup = now;
                    break;
                }
            }
            assert!(warmup > 0);
            active.player.runtime.skill_input.entries[0] = Some(i32::from(skill));
            let mut seen = std::collections::BTreeSet::new();
            let mut peak_layers = 0;
            let mut initial_layers = 0;
            let mut summon_layer = false;
            let mut sounds = Vec::new();
            let label = format!("{skill}-{weapon}-{}", u8::from(right));
            let before = active.player.skill_environment.consumed_mp;
            for tick in (20..=4600).step_by(20) {
                let now = tick + warmup;
                // 只在献祭施法前和读条期间对齐测试站位，精灵仍能自行移动，实际释放由距离筛选决定。
                if skill == 49
                    && (tick <= 60 || active.player.runtime.action.state == CharacterState::Casting)
                    && let Some(m) = room
                        .combat
                        .battle
                        .monsters
                        .iter()
                        .find(|m| m.info.monster_index == 60007 && m.visible() && m.hp > 0)
                {
                    let [x, y, _] = m.position();
                    let dx = active.player.runtime.skills.skills[&49].static_data(0, None);
                    let aim = x - if right { dx } else { -dx };
                    assert!(
                        active
                            .player
                            .runtime
                            .teleport(room.world.collision_map(), [aim, y, 0])
                    );
                }
                room.devices.primary.set_key(key, tick == 60);
                room.update(
                    &mut assets,
                    &mut active,
                    now,
                    now as u64,
                    true,
                    &mut audio,
                    &mut ui,
                )?;
                audio.actor(active.actor_id.into(), &mut active.player);
                for cmd in audio.drain() {
                    if let Command::Play { tag, .. } = cmd {
                        sounds.push(tag);
                    }
                }
                if tick < 60 {
                    continue;
                }
                let p = &active.player;
                if matches!(
                    p.runtime.action.state,
                    CharacterState::Casting | CharacterState::Buff
                ) {
                    assert!(
                        p.runtime
                            .resources
                            .motions
                            .current_attack_boxes()
                            .is_empty(),
                        "{label} t={now}"
                    );
                }
                let marked = room
                    .combat
                    .battle
                    .monsters
                    .iter()
                    .filter(|m| m.info.monster_index == 60007)
                    .flat_map(|m| &m.objects.effects)
                    .any(|e| {
                        e.independent
                            && match skill {
                                30 => e.path.contains("followmeflag"),
                                81 => e.path.contains("summonmonsterreckless/h_m_"),
                                _ => false,
                            }
                    });
                summon_layer |= marked;
                let area = p
                    .effects
                    .animations
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| {
                        e.attached
                            && (e.path.contains("sacrificespirit")
                                || e.path.contains("summonmonsterreckless"))
                    })
                    .collect::<Vec<_>>();
                peak_layers = peak_layers.max(area.len());
                if initial_layers == 0 {
                    initial_layers = area.len();
                }
                let whistle = p
                    .objects
                    .effects
                    .iter()
                    .find(|e| e.path.contains("followmecast"));
                let ball = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 23018 && !o.dead);
                let phases = if let Some(e) = whistle {
                    let [x, y, z] = p.runtime.position();
                    assert_eq!(e.position, [x + if right { 17 } else { -17 }, y, z + 81]);
                    "whistle"
                } else if ball.is_some() {
                    "ball"
                } else if p
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 30550 && !o.dead)
                {
                    "explosion"
                } else if area.iter().any(|(_, e)| e.path.ends_with("2.ani")) && skill == 81 {
                    "release"
                } else if !area.is_empty() {
                    "area"
                } else if matches!(
                    p.runtime.action.state,
                    CharacterState::Casting | CharacterState::Buff
                ) {
                    "cast"
                } else if !seen.is_empty()
                    && tick >= 2600
                    && p.runtime.action.state == CharacterState::Standing
                {
                    "end"
                } else {
                    continue;
                };
                if !seen.insert(phases) {
                    continue;
                }
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                check_layers(&scene, &mut assets, &room, &active)?;
                if skill == 49 {
                    let [x, y] = room
                        .world
                        .screen_position(p.runtime.position(), Layer::Normal);
                    for (i, e) in area {
                        let id = scene.find(&format!(
                            "action-test-effect-{}-{i}",
                            room.view.character.slot
                        ))?;
                        assert!(e.ground);
                        assert_eq!(
                            scene.state(id)?.position,
                            [x + if right { 200 } else { -200 }, y]
                        );
                    }
                }
                frame(
                    &mut scene,
                    &mut assets,
                    &mut font,
                    &mut retained,
                    dir.as_deref(),
                    &format!("{label}-{phases}"),
                )?;
                if phases == "end" {
                    break;
                }
            }
            check_use(skill, weapon, &active, before, &sounds)?;
            let target = match skill {
                30 => "whistle",
                49 => "area",
                50 => "ball",
                81 => "release",
                _ => unreachable!(),
            };
            assert!(
                seen.contains(target) && seen.contains("end"),
                "{label} {seen:?} {sounds:?}"
            );
            if skill == 49 {
                assert_eq!(peak_layers, 2);
                assert!(seen.contains("explosion"), "{label} {seen:?}");
            }
            if matches!(skill, 30 | 81) {
                assert!(summon_layer, "{label} missing monster animation");
            }
            if skill == 81 {
                assert_eq!(initial_layers, 4);
                assert!(peak_layers >= 4);
            }
            if matches!(skill, 49 | 81) {
                let cost = room
                    .materials
                    .take_request()
                    .context("missing support cost")?;
                assert_eq!(
                    (cost[0].id, cost[0].amount),
                    (3037, if skill == 49 { 1 } else { 2 })
                );
            }
            eprintln!("{label} {seen:?}");
        }
    }
    Ok(())
}
