//! 天帷禁地上门。用实际地图、怪物行和频道通知验证门附件、移动请求和清场后帧更新。
use super::*;
use crate::{canvas::Canvas, font::Font, game_ui::GameUi};

/// 载入截图所在的 6003，保留左门、上门和右墙以及八只常驻怪。
fn fixture(assets: &mut Assets) -> Result<(DungeonScene, ActiveCharacter)> {
    fixture_at_device(assets, None)
}

/// 机关用例只把末只怪物放入指定机关的攻击范围，保留 MAP 机关的坐标、行号和时钟。
fn fixture_at_device(
    assets: &mut Assets,
    device: Option<i32>,
) -> Result<(DungeonScene, ActiveCharacter)> {
    fixture_room(assets, 6003, [1, 1], device)
}

/// 按指定房间的 MAP 生成怪物行和机关，离屏回放也经过切图及加载确认。
fn fixture_room(
    assets: &mut Assets,
    map_index: u16,
    position: [u8; 2],
    device: Option<i32>,
) -> Result<(DungeonScene, ActiveCharacter)> {
    let (mut d, a) = crate::dungeon::benchmark_room::setup_level(assets, 0, 1, (4, 27), 27675, 60)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    if let Some(device) = device {
        let map = &mut maps.maps.get_mut(&map_index).unwrap().map;
        let &[_, x, y, z] = map
            .passive_objects
            .iter()
            .find(|row| row[0] == device)
            .unwrap();
        let target = map.dungeon.monsters.last_mut().unwrap();
        assert_eq!(target.index, 1040);
        target.position = [x, y, z];
    }
    let mut start = d.entry.room().unwrap().start.clone();
    start.position = position;
    let MapInfo::Create(data) = &mut start.info else {
        unreachable!()
    };
    data.map_index = map_index;
    let base = data.monsters.remove(0);
    for (row, m) in maps.maps[&map_index]
        .map
        .dungeon
        .monsters
        .iter()
        .enumerate()
    {
        data.monsters.push(MapMonster {
            list_index: row.try_into()?,
            monster_unique_id: base.monster_unique_id + u16::try_from(row)?,
            monster_index: m.index.try_into()?,
            monster_level: 39,
            ..base.clone()
        });
    }
    if map_index == 6003 {
        assert_eq!(data.monsters.len(), 8);
    }
    let next = d
        .entry
        .layout()
        .unwrap()
        .room(&assets.pvf, &maps, d.entry.script(), start)?;
    let room = d.entry.loading_room()?;
    *room = next;
    d.world = MapScene::load_dungeon(assets, &maps, room)?;
    d.combat = RoomCombat::load(assets, &maps, room, false, 0)?;
    d.combat.battle.install_control(a.actor_id, None, 0);
    d.await_finish()?;
    d.confirm(assets, &maps, &Notification::FinishLoading.frame()?, 0)?;
    Ok((d, a))
}

/// 消化液独立击杀及玩家先命中两条路径都经真实判交、死亡计时和命令 42，通知 38 前不提前开门。
#[test]
fn bloodhell_vehemos_device_death() -> Result<()> {
    use dnf_protocol::peer::{HitPacket, MAP_OBJECT_NETWORK};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (device, assist) in [(1058, false), (1060, true)] {
        let (mut d, mut a) = fixture_at_device(&mut assets, Some(device))?;
        a.player.runtime.damage.clock = || 0;
        let battle = &mut d.combat.battle;
        let (target, others) = battle.monsters.split_last_mut().unwrap();
        for other in others {
            other.confirm_death()?;
        }
        let id = target.identity();
        let uid = id[1];
        let [x, y, _] = target.position();
        battle.update(&mut a.player, d.world.collision_map(), 0, &[])?;
        let player_damage = if assist {
            let before = battle.monsters.last().unwrap().hp;
            a.player.receive_state(&dnf_game::character::StateRequest {
                state: dnf_game::character::state::CharacterState::NormalAttack,
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
            a.player.runtime.attack_enabled = true;
            let packet = HitPacket {
                attacker: [0x111, a.actor_id],
                target: id,
                contact_x_bits: (x as f32).to_bits(),
                contact_remaining: [y as i16, 0, 8, 8, 8],
                stuck: false,
                random_seed: 2,
            };
            assert!(battle.receive_hit(&mut a.player, packet)?);
            let target = battle.monsters.last_mut().unwrap();
            assert!(target.hp > 0 && target.hp < before);
            target.take_damage_reports();
            (before - target.hp) as u32
        } else {
            0
        };
        // 缩短反复等待机关的时间，只调低剩余 HP，不安装攻击者或贡献记录。
        battle.monsters.last_mut().unwrap().hp = 1;
        for now in (0..=1600).step_by(100) {
            a.player.runtime.resources.now_ms = now;
            d.world
                .advance_traps(&assets.pvf, now, [].into(), false, None)?;
            d.combat
                .battle
                .monsters
                .last_mut()
                .unwrap()
                .animation
                .advance(now)?;
            d.attack_dungeon_fields(&mut a)?;
        }
        let target = d.combat.battle.monsters.last_mut().unwrap();
        assert_eq!(target.hp, 0);
        let reports = target.take_damage_reports();
        assert_eq!(reports.len(), 1);
        let trap = d
            .world
            .traps
            .as_ref()
            .unwrap()
            .world
            .instances
            .iter()
            .find(|o| o.definition.index == device as u32 && o.position()[..2] == [x, y])
            .unwrap();
        assert_eq!(reports[0].attacker[0], MAP_OBJECT_NETWORK);
        assert_eq!(reports[0].attacker, trap.local_identity());
        for now in (1620..=5000).step_by(20) {
            a.player.runtime.resources.now_ms = now;
            d.advance_battle(&mut a, now, &mut assets)?;
        }
        let reports = d
            .commands
            .iter()
            .filter(|(op, _)| *op == DIE_MONSTER)
            .map(|(_, b)| DieMonster::parse(b))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(reports.len(), 1);
        let cmd = &reports[0];
        assert_eq!(cmd.uid, uid);
        assert_eq!(cmd.killer, if assist { a.actor_id } else { u16::MAX });
        if assist {
            assert_eq!(cmd.contributions, [(0x111, a.actor_id, player_damage, 1)]);
        } else {
            assert!(cmd.contributions.is_empty());
        }
        assert_eq!(cmd.position, [x as u16, y as u16]);
        assert!(!d.combat.gates_open && !d.combat.battle.open());
        let frame = Frame {
            kind: 0,
            opcode: MONSTER_DIED,
            body: MonsterDied {
                uid,
                drops: vec![],
                marks: 0,
                boss: None,
            }
            .body()?,
        };
        d.battle_frame(&mut assets, &frame, 0, &mut a)?;
        assert!(d.combat.gates_open && d.combat.battle.open());
    }
    Ok(())
}

/// 最后一份 38 到来前保持关闭。确认后必须切换上门的附件并允许前往 (1,0)。
#[test]
fn bloodhell_up_gate() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut d, mut a) = fixture(&mut assets)?;
    let gates = d.entry.room().unwrap().gates.clone();
    let i = gates
        .iter()
        .position(|g| g.direction == Direction::Up)
        .unwrap();
    let [x, y, w, h] = gates[i].area();
    let center = [x + w / 2, y + h / 2];
    let door = |scene: &DungeonScene| {
        let objects = &scene.world.objects;
        objects[objects.len() - gates.len() + i]
            .animations
            .iter()
            .map(|a| a.path.clone())
            .collect::<Vec<_>>()
    };
    let closed = door(&d);
    let mut order: Vec<_> = d
        .combat
        .battle
        .monsters
        .iter()
        .map(|m| (m.info.monster_index, m.info.monster_unique_id))
        .collect();
    order.sort_unstable();
    for (_, uid) in order.into_iter().rev() {
        assert!(!d.combat.gates_open);
        assert_eq!(door(&d), closed);
        assert!(d.combat.walk_to_gate(&gates, center).is_none());
        let frame = Frame {
            kind: 0,
            opcode: MONSTER_DIED,
            body: MonsterDied {
                uid,
                drops: vec![],
                marks: 0,
                boss: None,
            }
            .body()?,
        };
        d.battle_frame(&mut assets, &frame, 0, &mut a)?;
    }
    assert!(d.combat.gates_open);
    assert_ne!(door(&d), closed);
    assert_eq!(
        d.combat
            .walk_to_gate(&gates, center)
            .unwrap()
            .position,
        [1, 0]
    );
    Ok(())
}

/// 让同一批实际烟雾分别经过地图批次和逐粒子控件。横移、裁剪和透明度变化后逐像素比较。
#[test]
fn bloodhell_fume_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.particle_random.clock = || 0;
    let mut font = Font::new(assets.font()?)?;
    let (mut d, _) = fixture(&mut assets)?;
    compare_fumes(&mut assets, &mut font, &mut d, false)?;
    let (mut d, _) = fixture_room(&mut assets, 6005, [1, 0], None)?;
    compare_fumes(&mut assets, &mut font, &mut d, true)
}

/// 6003 保留原有两个镜头，6005 同时驱动两处机关，在烟雾放大、旋转和消散时核对全图与裁剪。
fn compare_fumes(
    assets: &mut Assets,
    font: &mut Font,
    d: &mut DungeonScene,
    pair: bool,
) -> Result<()> {
    let mut cached = Canvas::new(640, 480)?;
    let mut direct = Canvas::new(640, 480)?;
    let mut peak = 0;
    for now in (0..=3700).step_by(if pair { 1 } else { 10 }) {
        d.world
            .advance_traps(&assets.pvf, now, [].into(), false, None)?;
        if pair
            && !matches!(
                now,
                0 | 1100 | 1700 | 2180 | 2182 | 2185 | 2350 | 2690 | 3300
            )
            || !pair && now % 100 != 0
        {
            continue;
        }
        if pair {
            d.world.follow_world([667, 260]);
            d.world.follow_world([567, 260]);
            assert_eq!(
                d.world.screen_position([421, 255, 0], Layer::Normal),
                [124, 375]
            );
            assert_eq!(
                d.world.screen_position([531, 222, 0], Layer::Normal),
                [234, 342]
            );
        } else {
            d.world
                .follow_world([if now < 1600 { 750 } else { 1050 }, 290]);
        }
        let mut batched = d.world.scene_with_objects(assets, &[], |_, _, _| Ok(()))?;
        peak = peak.max(batched.map_particles.len());
        let particles = std::mem::take(&mut d.world.traps.as_mut().unwrap().particles);
        let mut individual = d.world.scene_with_layers(
            assets,
            &[],
            |_| Layer::Normal,
            |_| None,
            [],
            [],
            [("independent".to_owned(), &particles)],
            |_, _, _| Ok(()),
        )?;
        assert!(individual.map_particles.is_empty());
        d.world.traps.as_mut().unwrap().particles = particles;
        let crop = if pair {
            [112, 295, 121, 67]
        } else {
            [215, 110, 120, 310]
        };
        for clip in [None, Some(crop)] {
            cached.begin_frame();
            cached.clip(clip);
            direct.clip(clip);
            batched.render_frame(assets, font, &mut cached)?;
            cached.finish_frame();
            individual.render_frame(assets, font, &mut direct)?;
            assert!(
                cached.pixels == direct.pixels,
                "pair={pair} t={now} clip={clip:?}"
            );
        }
    }
    assert!(peak > 0);
    if pair {
        assert!(peak >= 2 * 700 - 2, "双机关高频发射未覆盖，峰值 {peak}");
    }
    Ok(())
}

/// 按相同脚底位置和时间步驱动实际房间更新、界面、绘制、局部合成。输出各阶段纳秒。
#[test]
#[ignore = "优化构建离屏采样"]
fn bloodhell_profile() -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::time::Instant;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let pair = std::env::var("DNF_BLOODHELL_PAIR").as_deref() == Ok("1");
    static CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    assets.particle_random.clock = || CLOCK.load(std::sync::atomic::Ordering::Relaxed);
    let mut font = Font::new(assets.font()?)?;
    let (mut d, mut a) = if pair {
        fixture_room(&mut assets, 6005, [1, 0], None)?
    } else {
        fixture(&mut assets)?
    };
    for m in &mut d.combat.battle.monsters {
        m.confirm_death()?;
    }
    let mut ui = GameUi::default();
    let mut view = d.scene(&mut assets, &mut font, &a)?;
    let mut canvas = Canvas::new(640, 480)?;
    let mut samples = Vec::new();
    let mut hashes = Vec::new();
    let mut counts = Vec::new();
    let mut elapsed_ms = Vec::new();
    let step: i32 = std::env::var("DNF_BLOODHELL_STEP")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(2);
    let frames: i32 = std::env::var("DNF_BLOODHELL_FRAMES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1500);
    let jitter = std::env::var("DNF_BLOODHELL_JITTER").as_deref() == Ok("1");
    let mut now = 0;
    for i in 0..frames {
        let dt = if i == 0 {
            0
        } else if pair && jitter {
            [2, 1, 3, 1, 2, 1, 0, 3, 2, 4, 3, 2][i as usize % 12]
        } else if pair {
            step
        } else if jitter {
            [4, 7, 3, 6, 5, 8, 4, 3][i as usize % 8]
        } else {
            5
        };
        now += dt;
        if pair {
            CLOCK.store(now as u32, std::sync::atomic::Ordering::Relaxed);
        }
        let pos = if pair {
            [590, 260, 0]
        } else if i < frames / 2 {
            [750, 290, 0]
        } else {
            [1050, 290, 0]
        };
        if i == 0 || (!pair && i == frames / 2) {
            assert!(a.player.runtime.teleport(d.world.collision_map(), pos));
        }
        let start = Instant::now();
        view.advance(dt as u64);
        d.update(
            &mut assets,
            &mut a,
            now,
            now as u64,
            true,
            &mut view.audio,
            &mut ui,
        )?;
        d.commands.clear();
        d.outgoing.clear();
        view.audio.actor(u32::from(a.actor_id), &mut a.player);
        drop(view.audio.drain());
        ui.hud.update_gauges(now, a.status().gauges()?, None)?;
        ui.hud.update_sp(now as u64, None)?;
        d.update_balloons(now as u64);
        let simulated = Instant::now();
        let mut next = d.scene(&mut assets, &mut font, &a)?;
        let world = Instant::now();
        d.draw_monster_hp(&mut next, &mut assets, &mut font)?;
        d.draw_score(&mut next, &mut assets, &font, now)?;
        ui.build_with_dungeon(
            &mut next,
            &mut assets,
            &mut font,
            &d.view.character,
            Some(&a.status()),
            Some(&d),
            |_, _, _| Ok(()),
        )?;
        next.update_skill_slots(&mut a.player)?;
        let hud = Instant::now();
        next.inherit_animations(&view)?;
        next.audio.inherit(&mut view.audio);
        view = next;
        let built = Instant::now();
        canvas.begin_frame();
        assets.begin_frame();
        view.render_frame(&mut assets, &mut font, &mut canvas)?;
        let rendered = Instant::now();
        canvas.finish_frame();
        assets.finish_frame();
        let end = Instant::now();
        counts.push(view.map_particles.len());
        elapsed_ms.push(now);
        if i % 10 == 0 {
            hashes.push(format!(
                "{:x}",
                Sha256::digest(bytemuck::cast_slice(&canvas.pixels))
            ));
        }
        samples.push(
            [
                simulated - start,
                world - simulated,
                hud - world,
                built - hud,
                rendered - built,
                end - rendered,
                end - start,
            ]
            .map(|t| t.as_nanos() as u64),
        );
    }
    std::fs::write(
        std::env::var("DNF_MAP_PROFILE")?,
        serde_json::to_vec(
            &serde_json::json!({"samples":samples,"hashes":hashes,"particles":counts,"elapsed_ms":elapsed_ms}),
        )?,
    )?;
    Ok(())
}
