//! 双向宽屏回放。使用触点、角色技能控制、原动作和实际地图渲染器。
use super::*;
use crate::touch_pad::Fingers;

/// 仅装本场景需要的主动、被动。黑玫瑰特种战队单独学习，不能依赖散弹枪。
fn player(assets: &mut Assets, game: &mut ActionTest, id: i32, right: bool) -> Result<()> {
    game.world = TownScene::enter(
        assets,
        dnf_protocol::town::AreaState {
            actor_id: 1,
            town: 3,
            area: 6,
            position: [535, 302],
            direction: 5,
        },
    )?;
    assert!(game.world.mobile_wide);
    let [x, y] = game.world.entry.position;
    let mut p = PlayerCharacter::load_job(
        &assets.pvf,
        game.appearance.character.job,
        [x.into(), y.into(), 0.],
        0,
        0,
        60,
        4,
    )?;
    let mut learned = vec![[id.try_into()?, 1]];
    if matches!(id, 1 | 2) {
        learned.extend([
            [31, 2],
            [38, 2],
            [49, 1],
            [
                if game.appearance.character.job == 5 {
                    99
                } else {
                    69
                },
                1,
            ],
        ]);
    }
    if matches!(id, 56..=58) {
        learned.push([87, 1]);
    }
    if id == 48 {
        learned.push([90, 1]);
    }
    p.install_skills(&assets.pvf, &learned)?;
    if game.appearance.character.job == 2 && matches!(id, 1 | 2) {
        p.runtime
            .skills
            .skills
            .get_mut(&69)
            .unwrap()
            .data
            .level_info[1][0] = 1000;
    }
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 40,
            ..Default::default()
        });
    p.runtime.network_identity = Some([0, 1]);
    p.objects.install_scene([0, 1], false, [].into());
    p.runtime.damage.clock = || 0;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.particles.set_effect_rate(2);
    p.skill_camera_origin([215, 80]);
    let mut ch = game.appearance.character.clone();
    ch.level = 60;
    game.appearance = TestAppearance::prepare(assets, &mut p, ch)?;
    p.update(0, &Default::default(), Some(game.world.collision_map()))?;
    game.actor = p;
    Ok(())
}

/// 完整画布和脏矩形重绘逐像素一致，部分裁剪使用场景的实际坐标系。
fn draw(
    assets: &mut Assets,
    font: &mut Font,
    game: &mut ActionTest,
    canvas: &mut Canvas,
    id: i32,
    right: bool,
    now: i32,
) -> Result<()> {
    let mut scene = game.map_scene(assets)?;
    assert!(scene.mobile_wide);
    canvas.begin_frame();
    scene.render_frame(assets, font, canvas)?;
    canvas.finish_frame();
    let mut full = Canvas::desktop()?;
    scene.render(assets, font, &mut full)?;
    assert!(
        full.pixels == canvas.pixels,
        "局部重绘不一致 {id} {right} {now}"
    );
    // 67E49D 只写透明度。误走纯色图形效果时，瞄准镜外沿会出现整行纯白的实心方框。
    if id == 78 && now == 700 {
        for row in full.pixels.chunks_exact(full.width) {
            let largest = row.split(|pixel| pixel & 0x00ff_ffff != 0x00ff_ffff)
                .map(|span| span.len()).max().unwrap_or_default();
            assert!(largest < full.width / 3, "狙击镜遮罩被白色覆盖，连续 {largest} 像素");
        }
    }
    crate::dungeon::wide_effects_test::check_region(
        &mut scene,
        assets,
        font,
        &full,
        [if right { 362 } else { 78 }, 86, 340, 300],
    )?;
    if let Some(dir) = std::env::var_os("DNF_SPITFIRE_FRAMES") {
        let mut path = std::path::PathBuf::from(dir);
        if game.appearance.character.job == 5 {
            path.push("at_spitfire");
        }
        std::fs::create_dir_all(&path)?;
        full.save(&path.join(format!("{id}-{}-{now}.png", u8::from(right))))?;
    }
    Ok(())
}

/// 手势只指定时点。是否可再次投掷、开火、继续蓄气均由本帧的公共允许表决定。
fn replay_skill(assets: &mut Assets, font: &mut Font, id: i32, right: bool, job: u8) -> Result<()> {
    let mut game = ActionTest::load(assets, job)?;
    player(assets, &mut game, id, right)?;
    let mut canvas = Canvas::desktop()?;
    assert_eq!((canvas.width, canvas.height), (854, 480));
    let mut controls = Fingers::for_job(right, job);
    let mut census = Census::default();
    let mut changed = false;
    let mut charged = false;
    let mut orders = false;
    let mut first = true;
    let mut frames = 0;
    let mut last = BTreeSet::new();
    let ammo = matches!(id, 1 | 2);
    let start = std::time::Instant::now();
    let end = match id {
        1 | 2 => 5200,
        53 => game.actor.runtime.skills.skills[&id].data.level_info[6][0] + 3200,
        70 => 8500,
        78 => 7600,
        _ => 3200,
    };
    for now in (0..=end).step_by(20) {
        let p = &mut game.actor;
        let skill = match (ammo, now) {
            (true, 0..=1299) => 31,
            (true, 1300..=2599) => 38,
            _ => id,
        };
        controls.sync(p, skill);
        // 系统在扇区确认前取消触点时，不可留下一次待发送的快捷键。
        if !right && now == 0 {
            controls.skill(true, false);
            controls.skill(false, true);
        }
        let press = now == if right { 0 } else { 20 }
            || (ammo && matches!(now, 1300 | 2600))
            || (matches!(id, 56..=58) && now == 1400)
            || (matches!(id, 70 | 77 | 78) && now == 2400)
            || (id == 78 && matches!(now, 2800 | 4800));
        let release = now == if id == 53 { 1400 } else { 60 }
            || (ammo && matches!(now, 1360 | 2660))
            || (matches!(id, 56..=58) && now == 1460)
            || (matches!(id, 70 | 77 | 78) && now == 2460)
            || (id == 78 && matches!(now, 2860 | 4860));
        if press || release {
            controls.skill(press, false);
        }
        let stick = match (id, now) {
            // 连射在摇杆内圈行走时发起。外圈奔跑后再按攻击会进入滑铲。
            (1 | 2, 3980) => Some(if right { 30 } else { -30 }),
            (56..=58, 1400) | (78, 1540) => Some(if right { 56 } else { -56 }),
            (56..=58, 1520) | (78, 2220) | (1 | 2, 4100) => Some(0),
            _ => None,
        };
        let attack = match (id, now) {
            (1 | 2, 4000 | 4400) | (78, 1800 | 3800 | 5800) => Some(true),
            (1 | 2, 4060 | 4460) | (78, 1860 | 3860 | 5860) => Some(false),
            _ => None,
        };
        let keys = controls.sample(p, stick, attack);
        let held = p
            .skill_environment
            .bindings
            .sample(keys, &mut p.runtime, true);
        if ammo && now == 4000 {
            assert!(controls.stick.is_some_and(|s| !s.running));
        }
        p.runtime
            .set_stick(controls.stick.filter(|_| !held.is_empty()));
        p.update(now + 1, &held, Some(game.world.collision_map()))?;
        p.apply_local_notifications()?;
        if !right && now == 0 {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(p.objects.instances.is_empty());
        }
        p.advance_particles(&assets.pvf)?;
        census.sample(p);
        if id == 53 && now < 1400 {
            charged |= p
                .skill_hold(id)
                .is_some_and(|h| h.active && h.progress == 1.);
        }
        orders |= id == 70
            && now >= 2400
            && p.runtime.action.state == CharacterState::for_job(GunnerState::BlackRose);
        changed |= p.runtime.action.state != CharacterState::Standing;
        let current = census.ids.keys().copied().collect::<BTreeSet<_>>();
        let new = current != last;
        last = current;
        let flash = ammo
            && now >= 4000
            && first
            && p.effects
                .following
                .iter()
                .any(|f| f.variation == [0, (id - 1) as u32]);
        if flash {
            first = false;
        }
        if new
            || flash
            || matches!(now, 0 | 160 | 700 | 1520 | 2380)
            || (id == 70 && matches!(now, 3000 | 5400 | 6100))
            || (id == 53 && now == end - 1800)
            || now == end
        {
            draw(assets, font, &mut game, &mut canvas, id, right, now)?;
            frames += 1;
        }
    }
    eprintln!(
        "技能 {id} 朝右 {right} 时长 {:?} 核对 {frames} 帧 峰值 {:?} 对象 {:?}",
        start.elapsed(),
        census.peak,
        census.ids
    );
    assert!(changed, "未进入技能 {id} {right}");
    if ammo {
        assert!(!first);
        assert!(census.ids.get(&22001).is_some_and(|set| set.len() >= 2));
    }
    if matches!(id, 56..=58) {
        let s = &game.actor.runtime.skills.skills[&id];
        assert_eq!(
            game.actor.runtime.skill_effects.grenades[(id - 56) as usize].getRemainLoadNumber(),
            s.static_data(0, None) - 1
        );
    }
    match id {
        48 => assert!(census.ids.contains_key(&22253)),
        53 => {
            assert!(charged && census.ids.contains_key(&22209) && census.ids.contains_key(&22210))
        }
        76 => assert!(census.ids.contains_key(&22242)),
        77 => {
            let s = &game.actor.runtime.skills.skills[&id];
            let gauge = game
                .actor
                .counted_gauges()
                .find(|g| g.icon == 12)
                .context("缺少 C4 计数")?;
            assert_eq!(gauge.stock, s.static_data(2, None) - 2);
        }
        78 => {
            assert!(census.ids.contains_key(&22245));
            assert_eq!(census.ids[&22246].len(), 5);
            assert!(
                !game
                    .actor
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 22245)
            );
            assert_eq!(game.actor.runtime.action.state, CharacterState::Standing);
        }
        70 => {
            assert!(orders && (22229..=22236).all(|k| census.ids.contains_key(&k)));
            assert!(
                game.actor
                    .objects
                    .instances
                    .iter()
                    .all(|o| !(22229..=22233).contains(&o.definition.index))
            );
        }
        _ => (),
    }
    game.actor.leave_room_objects(end + 2)?;
    Ok(())
}

/// 按独立测试名拆分，失败时保留其他分支的回放结果。
fn run(ids: &[i32]) -> Result<()> {
    run_job(2, ids)
}

/// 同一输入和地图用不同职业的技能表、动作和身体形象。
fn run_job(job: u8, ids: &[i32]) -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for &id in ids {
        for right in [true, false] {
            replay_skill(&mut assets, &mut font, id, right, job)
                .with_context(|| format!("技能 {id} 朝右 {right}"))?;
        }
    }
    Ok(())
}

/// 装弹、方向与普攻连按。
#[test]
fn gunner_spitfire_touch_ammo() -> Result<()> {
    run(&[1, 2])
}
/// 三类手雷和实际投掷。
#[test]
fn gunner_spitfire_touch_grenades() -> Result<()> {
    run(&[56, 57, 58])
}
/// 男女枪各自用两种朝向验证狙击、移动与两种开枪输入。
#[test]
fn gunner_spitfire_touch_scope() -> Result<()> {
    run(&[78])?;
    run_job(5, &[78])
}
/// 地雷、C4、散弹枪与持续按压的地狱烈炎。
#[test]
fn gunner_spitfire_touch_ordnance() -> Result<()> {
    run(&[76, 77, 48, 53])
}
/// 单独学习觉醒，启用与再次下令。
#[test]
fn gunner_spitfire_touch_squad() -> Result<()> {
    run(&[70])
}

/// 战争女神不学习弹药主宰。直接触点和技能环分别进入普通攻击、地雷、C4 与散弹枪。
#[test]
fn at_spitfire_touch_ordnance() -> Result<()> {
    run_job(5, &[76, 77, 48])
}

/// 用实际枪口附层和 PTL 子弹检查女枪的五项弹药增益。
#[test]
fn at_spitfire_touch_ammo() -> Result<()> {
    run_job(5, &[1, 2])
}
