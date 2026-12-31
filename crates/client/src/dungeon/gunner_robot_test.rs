//! 洛兰空场按原寿命引爆 RX-78，核验召唤物、22214 与碎片各自的绘制和注销。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::{
    attribute_record::AttributeRecord, movement::MovementDirection, state::CharacterState,
};
use dnf_protocol::player::CharacterStats;
use std::path::Path;

/// 使用正式入场和 EQU 属性安装，镜头及地图沿用洛兰的初始房间。
fn setup(
    assets: &mut Assets,
    job: u8,
    weapon: u32,
    right: bool,
) -> Result<(DungeonScene, ActiveCharacter)> {
    // 地图在入场时已推进首批粒子。与角色伤害时钟一起固定，防止每种武器的洛兰背景不同。
    assets.particle_random = dnf_game::particle_scene::ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let (mut room, old) = benchmark_room::setup_monsters(assets, 0, 0, benchmark_room::LORIEN)?;
    let mut ch = room.view.character.clone();
    ch.job = job;
    ch.level = 60;
    ch.appearance = dnf_protocol::default_appearance(job)?;
    let gun = ch
        .appearance
        .iter_mut()
        .find(|v| v.slot == 9)
        .context("missing gun")?;
    gun.item = weapon;
    gun.look = weapon;
    let mut details = room_fixture_test::swordman_details(assets, old.actor_id, 60)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, job)?;
    details.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 0)?.wire(100))?;
    details.skills = vec![[27, 1]];
    details.equipment[0].id = weapon;
    details.equipment[0].look = weapon;
    details.equipment[0].durability = 1;
    let mut active = ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &ch, &details, 0)?;
    room.combat.battle.install_control(active.actor_id, None, 0);
    let [x, y] = room.world.ground_position([420, 340]);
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
    assert!(p.runtime.teleport(room.world.collision_map(), [x, y, 0]));
    p.runtime.skill_input.entries[0] = Some(27);
    p.particles.quality = 2;
    p.objects
        .install_scene([0x111, active.actor_id], false, [].into());
    room.view = ActorView::prepare(assets, p, ch)?;
    Ok((room, active))
}

/// 同帧由桌面完整画布与跨阶段保留画布分别绘制，记录真实房间的像素。
fn replay(
    job: u8,
    assets: &mut Assets,
    font: &mut Font,
    dir: Option<&Path>,
    kind: usize,
    weapon: u32,
    right: bool,
) -> Result<()> {
    let mut retained = Canvas::desktop()?;
    assert_eq!([retained.width, retained.height], [854, 480]);
    let (mut room, mut actor) = setup(assets, job, weapon, right)?;
    assert!(room.world.mobile_wide);
    assert_eq!(actor.player.getWeaponSubType(), kind as i32);
    let right = u8::from(right);
    let prefix = format!("27-{kind}-0-{right}");
    let mut keys = BindingInputContext::default();
    let mut emitted = dnf_game::particle_scene::ParticleScene::default();
    let mut frames = Vec::new();
    let mut peak = [0usize; 4];
    let mut peak_generators = 0;
    let mut peak_layers = 0;
    let mut sampled_particles = 0;
    let mut summons = 0;
    let mut appeared = None;
    let mut exploded = None;
    let mut blast = None;
    let mut focus = None;
    let mut settled = None;
    let mut seen = false;
    for now in (0..=12000).step_by(20) {
        let p = &mut actor.player;
        keys.primary
            .set_key(p.skill_environment.bindings.shortcuts[0], now == 20);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        let map = room.world.collision_map();
        p.update(now, &held, Some(map))?;
        p.apply_local_notifications()?;
        let battle = &mut room.combat.battle;
        battle.update(p, map, now, &[])?;
        battle.resolve_monster_summons(&assets.pvf, map, p, &mut emitted, now)?;
        // RX-78 的碎片进入玩家场景，不应另有未推进的怪物死亡粒子。
        assert!(
            emitted.particles.is_empty() && emitted.generator_count() == 0,
            "RX-78 {prefix} unexpected removal particles t={now}"
        );
        p.advance_particles(&assets.pvf)?;
        let mut generators = p.particles.generator_count_with_objects(&p.objects);
        let layers = p.effects.animations.iter().filter(|a| a.attached).count();
        let mut counts = [
            p.objects.instances.len(),
            0,
            p.objects.effects.len(),
            p.effects.following.len(),
        ];
        for robot in &mut battle.monsters {
            assert_eq!(robot.info.monster_index, 60002);
            assert!(!robot.hostile);
            appeared.get_or_insert(now);
            p.particles.advance_monster_particles(
                &assets.pvf,
                &mut robot.objects,
                &mut robot.object_particles,
                now,
            )?;
            // 22214 发出的粒子转入玩家场景，等待下一次发射的生成器仍归机器人。
            if let Some(local) = &robot.object_particles {
                generators += local.generator_count_with_objects(&robot.objects);
            }
            counts[0] += robot.objects.instances.len();
            counts[2] += robot.objects.effects.len();
            for o in &robot.objects.instances {
                if o.definition.index == 22214 {
                    exploded.get_or_insert(now);
                    blast.get_or_insert(o.position());
                }
            }
        }
        counts[1] = p.particles.particles.len();
        let particle_record = exploded.is_some() && counts[1] > peak[1];
        peak_generators = peak_generators.max(generators);
        peak_layers = peak_layers.max(layers);
        for (v, n) in peak.iter_mut().zip(counts) {
            *v = (*v).max(n);
        }
        battle.finish_solo_frame()?;
        let count = battle.monsters.len();
        summons = summons.max(count);
        let idle = focus.is_some()
            && count == 0
            && counts == [0; 4]
            && generators == 0
            && layers == 0
            && p.runtime.action.state == CharacterState::Standing;
        // 清场后再推进 200 毫秒。期间若出现延迟发射，重新计算连续空闲时间。
        if !idle {
            settled = None;
        }
        let ended = idle && now - *settled.get_or_insert(now) >= 200;
        if now == 60 {
            assert_eq!(p.runtime.action.state, CharacterState::from_native(29));
        } else if !seen && appeared.is_some_and(|t| now - t >= 100) && exploded.is_none() {
            seen = true;
        } else if focus.is_none() && exploded.is_some_and(|t| now - t >= 60) && counts[1] > 0 {
            assert!(generators > 0, "RX-78 {prefix} missing emitters t={now}");
            focus = Some(now);
        } else if !ended && !particle_record {
            continue;
        }
        // 无目标时仍会前进。按爆炸物的实际世界坐标取景，不能跟随已经移出地图的本体。
        let [x, y, _] = p.runtime.position();
        let blast_frame = focus == Some(now) || particle_record;
        if blast_frame {
            let [bx, by, _] = blast.context("missing RX-78 explosion")?;
            room.world.follow_world([(x + bx) / 2, (y + by) / 2]);
            if !room.world.in_view([bx, by, 0]) {
                room.world.follow_world([bx, by]);
            }
        } else if ended {
            room.world.follow_world([x, y]);
        }
        let mut scene = room.scene(assets, font, &actor)?;
        retained.begin_frame();
        scene.render_frame(assets, font, &mut retained)?;
        retained.finish_frame();
        let mut full = Canvas::desktop()?;
        scene.render(assets, font, &mut full)?;
        assert!(
            retained.pixels == full.pixels,
            "RX-78 {prefix} partial frame t={now}"
        );
        // 左右最外列都必须有实际地图，不能把 640 像素画面居中后保存两条纯色边。
        for edge in [0, full.width - 1] {
            assert!(
                full.pixels
                    .chunks_exact(full.width)
                    .any(|row| row[edge] != full.pixels[edge]),
                "RX-78 {prefix} empty edge x={edge} t={now}"
            );
        }
        if blast_frame {
            let [sx, sy] = room.world.screen_position(blast.unwrap(), Layer::Normal);
            let inset = full.ime_origin_x();
            let left = (sx - 80).clamp(-inset, full.width as i32 - inset - 160);
            let top = (sy - 110).clamp(0, full.height as i32 - 220);
            wide_effects_test::check_region(
                &mut scene,
                assets,
                font,
                &full,
                [left, top, 160, 220],
            )?;
        } else if seen && !ended {
            let m = &room.combat.battle.monsters[0];
            let [net, uid] = m.identity();
            let id = scene.find(&format!("mob-{net}-{uid}-{}", m.body_layer()))?;
            assert_eq!(
                scene.state(id)?.position,
                room.world.screen_position(m.position(), Layer::Normal)
            );
        }
        if let Some(dir) = dir {
            full.save(&dir.join(format!("{prefix}-{now}.png")))?;
        }
        sampled_particles = sampled_particles.max(counts[1]);
        frames.push(serde_json::json!({"t":now,"counts":counts,"summons":count,
            "generators":generators,"layers":layers}));
        if ended {
            assert_eq!(summons, 1);
            assert!(seen && peak[0] > 0 && peak[1] > 0);
            assert_eq!(sampled_particles, peak[1]);
            if let Some(dir) = dir {
                let row = serde_json::json!({"job":job,"skill":27,"kind":kind,"weapon":weapon,"right":right,"silver":0,
                    "peak":peak,"end":counts,"focus":focus,"frames":frames,"summons":summons,"summons_end":count,
                    "generators":peak_generators,"generators_end":generators,
                    "layers":peak_layers,"layers_end":layers,"settled":settled});
                std::fs::write(
                    dir.join(format!("{prefix}.json")),
                    serde_json::to_vec_pretty(&row)?,
                )?;
            }
            return Ok(());
        }
    }
    anyhow::bail!(
        "incomplete RX-78 {prefix} appeared={appeared:?} exploded={exploded:?} peak={peak:?}"
    )
}

/// 五种武器各自按一次快捷键，不直接创建怪物或干预其寿命。
#[test]
fn gunner_robot_render() -> Result<()> {
    replay_robot(2, "DNF_GUNNER_FRAMES")
}

/// 女枪手使用自身 CHR 的安装动作及 RX-78 技能表。
#[test]
fn at_gunner_robot_render() -> Result<()> {
    replay_robot(5, "DNF_AT_GUNNER_FRAMES")
}

/// 五种实装武器和两种朝向共用正常房间及控制席。
fn replay_robot(job: u8, output: &str) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "gunner-skill-resources.json",
        "common-skill-resources.json",
        "character-action-resources.json",
        "dungeon-noirpera-apc-resources.json",
        "dungeon-monster-actions-resources.json",
        "dungeon-monster-objects-resources.json",
        "dungeon-monsters-resources.json",
        "dungeon-death-actions-resources.json",
        "equipment-effect-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    let mut font = Font::new(assets.font()?)?;
    let dir = std::env::var_os(output).map(std::path::PathBuf::from);
    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir)?;
    }
    for (kind, weapon) in [31090, 31337, 31951, 32257, 31709].into_iter().enumerate() {
        for right in [false, true] {
            replay(
                job,
                &mut assets,
                &mut font,
                dir.as_deref(),
                kind,
                weapon,
                right,
            )?;
        }
    }
    Ok(())
}
