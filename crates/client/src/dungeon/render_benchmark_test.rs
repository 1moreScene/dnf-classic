//! 固定战斗快照循环提交到实际隐藏窗口。生成对象、AI、网络和伤害结算不计入绘制耗时。
use super::*;
use crate::{canvas::Canvas, font::Font, window::Controller};
#[path = "map_profile_test.rs"]
mod map_profile;
use dnf_game::{
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use std::collections::VecDeque;

struct Frames {
    snapshots: VecDeque<Scene>,
    rest: Option<Scene>,
    start: Option<std::time::Instant>,
    idle: bool,
}

impl Controller for Frames {
    /// 固定画面不叠加随时间变化的帧率文字。
    fn show_metrics(&self) -> bool {
        false
    }

    /// 每次展示一个预生成的时间点，不按硬件速度跳过中间帧。
    fn update(&mut self, scene: &mut Scene, _: &mut Assets, _: &mut Font) -> Result<bool> {
        if self.rest.is_some() || self.start.is_some() {
            let elapsed = self
                .start
                .get_or_insert_with(std::time::Instant::now)
                .elapsed();
            // 同一进程两段相同重载，各自跟随两秒静止帧。交换时保留循环队列中的快照。
            let idle = elapsed.as_secs() % 4 >= 2 || elapsed.as_secs() >= 8;
            if self.idle != idle {
                std::mem::swap(self.rest.as_mut().unwrap(), scene);
                self.idle = idle;
            }
            if idle {
                return Ok(elapsed.as_secs() >= 8);
            }
        }
        let mut next = self.snapshots.pop_front().unwrap();
        std::mem::swap(&mut next, scene);
        self.snapshots.push_back(next);
        Ok(false)
    }
}

/// 额外的算术密集场景，使用公共暗角绘制器改变光照位置。静止阶段仍采用原始首帧。
fn vignette(scene: &Scene, _: &mut Font, canvas: &mut Canvas) -> Result<()> {
    if scene.elapsed_ms != 0 {
        let x = (scene.elapsed_ms % 320) as i32 + 160;
        for _ in 0..8 {
            canvas.vignette([x, 240], [16, 480]);
        }
    }
    Ok(())
}

/// 在起始地图放置四十个独立怪物并在其脚底坐标生成四属性命中，保留地图和人物。
fn crowd(
    assets: &mut Assets,
    font: &mut Font,
    dungeon: (i32, u16),
    stress: bool,
) -> Result<VecDeque<Scene>> {
    let (mut room, active) = room_fixture_test::setup_monsters(assets, 0, 1, dungeon)?;
    eprintln!("map={}", room.world.map_path);
    let battle = &mut room.combat.battle;
    let mut info = battle.monsters.remove(0).info;
    info.is_box_monster = 1;
    let mut hits = vec![];
    for i in 0..40 {
        let xy = [68 + 72 * (i % 8), 80 + 86 * (i / 8)];
        let [x, y] = room.world.ground_position(xy);
        info.monster_unique_id = 10000 + i as u16;
        battle.release_box_monster(
            &assets.pvf,
            room.entry.room().unwrap(),
            info.clone(),
            [x, y, 0],
            0,
        )?;
        hits.push(crate::hit_layers::tests::effect(
            &room.world,
            xy,
            15,
            i % 2 != 0,
        ));
    }
    assert_eq!(battle.monsters.len(), 40);
    let mut frames = VecDeque::new();
    for t in (0..2000).step_by(10) {
        room.combat.impacts.advance(hits.drain(..), assets, t)?;
        if t == 0 {
            assert_eq!(room.combat.impacts.len(), 480);
        }
        if room.combat.impacts.len() == 0 {
            break;
        }
        for m in &mut room.combat.battle.monsters {
            m.animation.advance(t)?;
        }
        let mut scene = room.scene(assets, font, &active)?;
        // 仅在负载交替测试中追加重复绘制，放大首段密集命中开销。保留原首帧作为轻载及像素对照。
        if stress && t > 0 {
            if t > 120 {
                break;
            }
            for _ in 1..24 {
                room.combat.impacts.draw(&mut scene, &room.world);
            }
        }
        let count = scene
            .document()
            .controls
            .iter()
            .filter(|c| c.name.starts_with("mob-"))
            .count();
        ensure!(count >= 40, "怪物主体数不足 {count}");
        frames.push_back(scene);
    }
    Ok(frames)
}

/// 复用技能回归中的职业、输入和库存，截取持续吸附、爆发与魔狱血刹二段。
fn skill(assets: &mut Assets, font: &mut Font, id: i32) -> Result<VecDeque<Scene>> {
    let (mut room, mut active) = room_fixture_test::setup(assets, 0)?;
    let [x, y] = room.world.ground_position([320, 340]);
    room.world.follow_world([x, y]);
    let mut frames = VecDeque::new();
    if id == 85 {
        let actor = &mut active.player;
        actor.install_skills(&assets.pvf, &[[85, 1]])?;
        room.view = ActorView::prepare(assets, actor, room.view.character.clone())?;
        actor.runtime.resources.facing = MovementDirection::Right;
        assert!(
            actor
                .runtime
                .teleport(room.world.collision_map(), [x, y, 0])
        );
        for arguments in [vec![0, 0, 85, 600, 800, 1, 3, 3], vec![1]] {
            actor.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        for now in (20..=3600).step_by(20) {
            let actor = &mut active.player;
            if now == 1900 {
                actor.runtime.network_identity = Some([0x111, 23]);
                actor.runtime.controlling = true;
                actor.receive_state(&StateRequest {
                    state: CharacterState::JobSpecific(46),
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
            }
            actor.update(now, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            actor.advance_particles(&assets.pvf)?;
            if now >= 1900 {
                frames.push_back(room.scene(assets, font, &active)?);
            }
        }
    } else {
        let mut actor =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
        actor.runtime.network_identity = Some([0x111, 23]);
        actor.install_skills(
            &assets.pvf,
            &[[63, 1], [65, 1], [24, 1], [76, 1], [79, 1], [81, 1]],
        )?;
        actor.runtime.resources.facing = MovementDirection::Right;
        room.view = ActorView::prepare(assets, &mut actor, room.view.character.clone())?;
        active.player = actor;
        let mut device = BindingInputContext::default();
        let mut now = 0;
        let mut seen = false;
        for (skill, duration) in [(65, 1800), (76, 2000), (24, 2700), (79, 4800), (81, 5000)] {
            let p = &mut active.player;
            assert!(p.runtime.teleport(room.world.collision_map(), [x, y, 0]));
            p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries
                .iter()
                .position(|s| *s == Some(skill))
                .context("missing shortcut")?;
            entries.swap(0, slot);
            for tick in (0..duration).step_by(20) {
                now += 20;
                let p = &mut active.player;
                let bindings = &mut p.skill_environment.bindings;
                device.primary.set_key(
                    bindings.shortcuts[0],
                    tick == 0 || skill == 79 && tick < 2200,
                );
                let held = bindings.sample(&mut device, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                p.skill_environment.inventory.take_request();
                p.advance_particles(&assets.pvf)?;
                if i32::from(skill) != id {
                    continue;
                }
                let selected = if skill == 79 {
                    seen |= tick >= 1700 && !p.effects.repeated.is_empty();
                    (800..2600).contains(&tick)
                } else {
                    seen |= p
                        .objects
                        .effects
                        .iter()
                        .filter(|f| f.path.contains("bloodexp"))
                        .count()
                        >= 15;
                    (400..2800).contains(&tick)
                };
                if selected {
                    room.world.follow_world([p.runtime.position()[0], y]);
                    frames.push_back(room.scene(assets, font, &active)?);
                }
            }
            if i32::from(skill) == id {
                break;
            }
        }
        ensure!(seen, "未触发目标技能特效 {id}");
    }
    Ok(frames)
}

/// 黑暗玄廊 2203 用 05 选定挥动攻击后由本机控制。回放保留实际吊灯、角色和装备层。
fn expeller(assets: &mut Assets, font: &mut Font) -> Result<VecDeque<Scene>> {
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut scene, mut active) = expeller_test::setup(assets, &maps, 2203, 0, 700)?;
    scene.bind_map_contents(&active)?;
    scene
        .world
        .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
    let world = &mut scene.world.traps.as_mut().unwrap().world;
    scene.combat.battle.sync_chandeliers(world, 0)?;
    for now in [0, 2000, 4400] {
        expeller_test::step(&mut scene, &mut active, assets, now)?;
    }
    let battle = &mut scene.combat.battle;
    let [network_id, object_id] = battle.monsters[0].identity();
    let start = battle.monsters[0].position()[0];
    let attack = SetStatePacket {
        network_id,
        object_id,
        state: 8,
        arguments: vec![0],
    };
    assert!(battle.receive_object(
        11,
        ObjectMessage::State(attack),
        scene.world.collision_map()
    )?);
    battle.install_control(active.actor_id, None, 4400);
    let mut frames = VecDeque::new();
    for now in (4400..=6200).step_by(20) {
        expeller_test::step(&mut scene, &mut active, assets, now)?;
        frames.push_back(scene.scene(assets, font, &active)?);
    }
    let dx = scene.combat.battle.monsters[0].position()[0] - start;
    assert_ne!(dx, 0);
    eprintln!("map={} dx={dx}", scene.world.map_path);
    Ok(frames)
}

/// 每个进程只测一个场景和后端，计时与普通实时窗口共用 FrameProfile。
#[test]
#[ignore = "仅由 Python 性能脚本显式调用"]
fn render_workload() -> Result<()> {
    let case = std::env::var("DNF_RENDER_BENCHMARK")?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    if let Ok(shadows) = std::env::var("DNF_BENCH_SHADOWS") {
        assets.options.game.0[0] = shadows.parse()?;
    }
    eprintln!("shadows={}", assets.options.game.0[0]);
    let mut font = Font::new(assets.font()?)?;
    let mask = matches!(case.as_str(), "alternating_vignette" | "alternating_expeller");
    let mut frames = match case.as_str() {
        "crowd" => crowd(&mut assets, &mut font, room_fixture_test::LORIEN, false)?,
        "expeller" | "alternating_expeller" => expeller(&mut assets, &mut font)?,
        "thief" | "alternating" | "alternating_vignette" => crowd(
            &mut assets,
            &mut font,
            room_fixture_test::ASTRAY_THIEF,
            case == "alternating",
        )?,
        _ => skill(&mut assets, &mut font, case.parse()?)?,
    };
    eprintln!("workload={case} snapshots={}", frames.len());
    if mask {
        for (i, scene) in frames.iter_mut().enumerate() {
            scene.elapsed_ms = i as u64 * 10;
        }
    }
    let rest = if case == "alternating" || mask {
        frames.pop_front()
    } else {
        None
    };
    let first = frames.pop_back().context("缺少场景")?;
    crate::window::open_controlled(
        assets,
        font,
        first,
        Canvas::mobile()?,
        true,
        mask.then_some(vignette as crate::window::Decoration),
        Some(Box::new(Frames {
            snapshots: frames,
            rest,
            start: None,
            idle: false,
        })),
    )?;
    Ok(())
}
