//! 使用树精丛林可触发的死亡粒子及传道师脚下粒子进行长时间回收验证。
use super::*;
use std::time::Instant;

/// 直接装入正式 PVF，固定随机时钟以便优化前后比较生成顺序。
fn fixture() -> Result<(Archive, ParticleScene, ObjectWorld)> {
    let archive = crate::test_archive()?;
    let mut scene = ParticleScene::default();
    scene.random.clock = || 0;
    scene.quality = 2;
    scene.settings.view_width = 854;
    Ok((archive, scene, ObjectWorld::default()))
}

/// 以三组正式 PTL 验证相机原点、创建区域、切换画幅和共享资源。已有图形不因后一次扩展而改变。
#[test]
fn wide_screen_particle_emitters() -> Result<()> {
    let (archive, mut scene, _) = fixture()?;
    for (name, area) in [("bigglass", 450), ("smallglass", 450), ("flash", 640)] {
        let path = format!("passiveobject/character/swordman/particle/waveeyefinish{name}.ptl");
        let original = crate::global::particle::CreateParticleCreater(&archive, &path)?;
        let mut emitter = MotionEmitter::screen_centered(&original, 200, 0);
        scene.particles.clear();
        for width in [854, 1067, 854] {
            scene.settings.view_width = width;
            scene.settings.origins = Some([[0, 120], [-100, 120], [-200, 120], [-345, 87]]);
            let point = emitter.emission_point(scene.frame());
            assert_eq!(point, [345 + width / 2, 233, 0]);
            let range = (area * width + 320) / 640;
            assert_eq!(emitter.source.document.area[0], range);
            assert_eq!(original.document.area[0], area);
            let first = scene.particles.len();
            let mut clock = scene.emitter(0);
            scene.emit_directed(&emitter.source, &mut clock, point, true, 200, None)?;
            assert!(scene.particles.len() > first, "{name} {width}");
            for p in &scene.particles[first..] {
                let x = p.motion.spawn.position[0] as i32;
                assert!((point[0] - range / 2..=point[0] + (range + 1) / 2).contains(&x));
                assert_eq!(p.scale, 1.);
            }
            assert_eq!(scene.particles[0].document.area[0], (area * 854 + 320) / 640);
        }
    }
    Ok(())
}

/// 93B5CF 仍检查左端横坐标。相同的视口外相对距离给出相同倍率，被动对象始终不受影响。
#[test]
fn wide_screen_particle_quality() -> Result<()> {
    let mut d = ParticleDocument::parse_for_playback(
        br#"[creation frequency] 100 [life time] 1000 [object] `a` -1 [/object]"#,
    )?;
    d.effect_rate = Some([0, 50, 100]);
    let mut frame = EffectFrame { origins: Some([[0, 120]; 4]), ..Default::default() };
    for width in [854, 1067] {
        frame.view_width = width;
        let rate = |x: i32, y: i32| frame.factor(&d, [x as f32, y as f32, 0.], 100.);
        assert_eq!(rate(0, 0), 1.);
        assert_eq!(rate(width - 1, 0), 1.);
        assert_eq!(rate(width - 1, 600), 1.);
        assert_eq!(rate(width, 600), 0.);
        assert_eq!(rate(-width / 5, 0), rate(width - 1 + width / 5, 0));
        assert!((rate(-width / 5, 0) - 0.5).abs() < 0.01);
        assert_eq!(rate(width * 2, 0), 0.);
    }
    d.kind = "[passive object]".into();
    assert_eq!(frame.factor(&d, [4000., 0., 0.], 100.), 1.);
    Ok(())
}

/// 固定帧序列下同时检查可见数量、覆盖位置、顺序和全局随机消耗。耗时只供同机比较。
#[test]
#[ignore]
fn particle_scene_lifetime_probe() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let bits = crate::global::particle::CreateParticleCreater(&archive, "monster/common/particle/monsterdiepiece.ptl")?;
    let fire = crate::global::particle::CreateParticleCreater(
        &archive,
        "passiveobject/common/particle/firemissileparticlefloor.ptl",
    )?;
    let mut clocks = (0..8).map(|_| scene.emitter(0)).collect::<Vec<_>>();
    let (mut digest, mut peak, mut generated) = (0u64, 0usize, 0usize);
    let begin = Instant::now();
    for now in (0..120000).step_by(20) {
        if now % 500 == 0 {
            scene.emit_graphics(bits.clone(), [140, 180, 30], now);
        }
        for (i, clock) in clocks.iter_mut().enumerate() {
            scene.emit_following(&fire, clock, [120 + i as i32 * 12, 180, 0], now, None)?;
        }
        scene.advance_instances(&mut world, now)?;
        peak = peak.max(scene.particles.len());
        for p in &scene.particles {
            generated += usize::from(p.motion.spawn.at == now);
            let frame = match &p.visual {
                Visual::Animation(_, a) => a.frame.unwrap_or_default(),
                _ => 0,
            };
            digest = digest.rotate_left(7).wrapping_add(frame as u64)
                ^ ((p.motion.position[0].to_bits() as u64) << 32)
                ^ u64::from(p.motion.position[2].to_bits())
                ^ u64::from(p.motion.alpha.to_bits());
        }
    }
    scene.advance_instances(&mut world, 130000)?;
    let continuous = begin.elapsed().as_micros();
    assert!(scene.particles.is_empty() && scene.generators.is_empty());
    let begin = Instant::now();
    for _ in 0..4096 {
        scene.emit_graphics(bits.clone(), [120, 180, 30], 131000);
    }
    scene.advance_instances(&mut world, 131000)?;
    let burst_count = scene.particles.len();
    scene.advance_instances(&mut world, 134000)?;
    let burst = begin.elapsed().as_micros();
    assert!(scene.particles.is_empty() && scene.generators.is_empty());
    scene.settings.origins = Some([[0, 0]; 4]);
    let begin = Instant::now();
    let mut hidden_peak = 0;
    for now in (140000..260000).step_by(50) {
        scene.emit_graphics(bits.clone(), [8000, 180, 30], now);
        scene.advance_instances(&mut world, now)?;
        hidden_peak = hidden_peak.max(scene.generators.len());
    }
    scene.advance_instances(&mut world, 265000)?;
    let suppressed = begin.elapsed().as_micros();
    let hidden_end = scene.generators.len();
    assert!(scene.particles.is_empty());
    let seed = scene.random.state.borrow().seed;
    println!(
        "particle-scene generated={generated} peak={peak} digest={digest} seed={seed} burst_count={burst_count} hidden_peak={hidden_peak} hidden_end={hidden_end} continuous_us={continuous} burst_us={burst} hidden_us={suppressed}"
    );
    // 同机固定输入的原实现基线。像素差异和 GPU 开销由客户端测试另行覆盖。
    assert_eq!(
        (generated, peak, seed, burst_count),
        (12000, 136, 835449129, 40960)
    );
    assert_eq!(digest, 7402220056072579953);
    assert_eq!((hidden_peak, hidden_end), (60, 0));
    scene.advance_instances(&mut world, 265020)?;
    assert_eq!(
        (
            scene.generators.capacity(),
            scene.particles.capacity(),
            scene.batch.capacity()
        ),
        (0, 0, 0)
    );
    Ok(())
}

/// 零档单批在原寿命内可恢复，恰到寿命没有运动块和后续随机数。跨 i32 回绕仍使用相对年龄。
#[test]
fn particle_scene_zero_rate() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let flash = crate::global::particle::CreateParticleCreater(&archive, "monster/common/particle/monsterdieflashyoung.ptl")?;
    assert_eq!(flash.document.life, Some(1000));
    let start = i32::MAX - 300;
    scene.quality = 0;
    scene.emit_graphics(flash.clone(), [140, 180, 20], start);
    scene.advance_instances(&mut world, start)?;
    assert_eq!((scene.generators.len(), scene.particles.len()), (1, 0));
    scene.quality = 2;
    scene.advance_instances(&mut world, start.wrapping_add(999))?;
    assert_eq!((scene.generators.len(), scene.particles.len()), (0, 20));
    assert!(scene.particles.iter().all(|p| p.motion.spawn.at == start));
    scene.advance_instances(&mut world, start.wrapping_add(1000))?;
    assert!(scene.particles.is_empty());
    let start = start.wrapping_add(1200);
    scene.quality = 0;
    scene.emit_graphics(flash, [140, 180, 20], start);
    scene.advance_instances(&mut world, start)?;
    let seed = scene.random.state.borrow().seed;
    scene.advance_instances(&mut world, start + 1000)?;
    assert!(scene.generators.is_empty());
    scene.quality = 2;
    scene.advance_instances(&mut world, start + 2000)?;
    assert_eq!(scene.random.state.borrow().seed, seed);
    assert!(scene.particles.is_empty());
    Ok(())
}

/// 694A4F…694A85 只调用一次 +5C。零档被过滤的破碎粒子不应积压，也不在提档时补发。
#[test]
fn suppressed_landing_burst() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let path = "passiveobject/character/mage/particle/frostspinobjectdestroy.ptl";
    let source = crate::global::particle::CreateParticleCreater(&archive, path)?;
    let doc = &source.document;
    assert_eq!(doc.effect_rate, Some([0, 0, 100]));
    assert_eq!(doc.life.unwrap_or_default(), 0);
    assert_eq!(doc.landing, "[vanish]");
    scene.settings.view_width = 854;
    let start = i32::MAX - 100;
    for grade in [0, 1] {
        scene.quality = grade;
        for right in [true, false] {
            for _ in 0..128 {
                world.outputs.push((0, [350, 230, 135], right, Command::ParticleAt(path.into())));
            }
        }
        scene.advance(&archive, &mut world, start)?;
        assert_eq!(scene.generator_count(), 0);
        assert!(scene.particles.is_empty());
        let seed = scene.random.state.borrow().seed;
        scene.quality = 2;
        scene.advance_instances(&mut world, start.wrapping_add(20))?;
        assert!(scene.particles.is_empty());
        scene.advance_instances(&mut world, start.wrapping_add(3000))?;
        assert_eq!(scene.generator_count(), 0);
        assert_eq!(scene.random.state.borrow().seed, seed);
    }
    // 正常发射的高处碎片由运动块独立落地，不接受发射器的固定超时。
    world.outputs.push((0, [350, 230, 6000], false, Command::ParticleAt(path.into())));
    scene.advance(&archive, &mut world, start)?;
    assert_eq!(scene.generator_count(), 0);
    scene.advance_instances(&mut world, start.wrapping_add(3000))?;
    assert_eq!(scene.particles.len(), 2);
    assert!(scene.particles.iter().all(|p| p.motion.spawn.at == start));
    scene.advance_instances(&mut world, start.wrapping_add(7000))?;
    assert!(scene.particles.is_empty());
    Ok(())
}

/// 93DF20 连续补发保留原分母和取样序列，巨大时间差只为有效前缀分配空间。
#[test]
fn particle_scene_long_frame() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let fire = crate::global::particle::CreateParticleCreater(
        &archive,
        "passiveobject/common/particle/firemissileparticlefloor.ptl",
    )?;
    let mut clock = scene.emitter(0);
    scene.emit_following(&fire, &mut clock, [140, 180, 20], 0, None)?;
    scene.advance_instances(&mut world, 0)?;
    scene.emit_following(&fire, &mut clock, [140, 180, 20], 1_000_000, None)?;
    assert_eq!(scene.batch.len(), 8);
    assert!(scene.batch.capacity() < 10_000);
    assert_eq!(
        scene
            .batch
            .iter()
            .map(|s| 1_000_000 - s.at)
            .collect::<Vec<_>>(),
        [0, 100, 200, 300, 400, 500, 600, 700]
    );
    scene.advance_instances(&mut world, 1_000_000)?;
    scene.advance_instances(&mut world, 1_002_000)?;
    assert!(scene.particles.is_empty());
    Ok(())
}

/// 同名发射共享 PTL、剪辑及路径。混入普通命令时保留输出顺序，时钟和朝向仍按每个请求保存。
#[test]
fn particle_scene_reuse() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let path = "monster/common/particle/monsterdiepiece.ptl";
    for (now, right) in [(0, false), (500, true)] {
        world.outputs.push((1, [0; 3], right, Command::StopSound));
        world.outputs.push((
            1,
            [150, 170, 20],
            right,
            Command::Particle(path.into(), [10, 0, 0]),
        ));
        world.outputs.push((1, [0; 3], right, Command::StopSound));
        scene.advance(&archive, &mut world, now)?;
        assert!(matches!(
            &world.outputs[..],
            [(_, _, _, Command::StopSound), (_, _, _, Command::StopSound)]
        ));
        world.outputs.clear();
    }
    assert_eq!(scene.graphics.len(), 1);
    assert_eq!(scene.particles.len(), 20);
    let (p, q) = (&scene.particles[0], &scene.particles[10]);
    assert!(Arc::ptr_eq(&p.document, &q.document));
    let (Visual::Animation(a, l), Visual::Animation(b, r)) = (&p.visual, &q.visual) else {
        anyhow::bail!("缺少死亡粒子动作");
    };
    assert!(Arc::ptr_eq(a, b) && Arc::ptr_eq(&l.clip, &r.clip));
    assert!(!p.motion.right && q.motion.right);
    assert_eq!((p.motion.spawn.at, q.motion.spawn.at), (0, 500));
    scene.advance(&archive, &mut world, 3000)?;
    assert_eq!(scene.particles.len(), 10);
    scene.advance(&archive, &mut world, 3500)?;
    assert!(scene.particles.is_empty());
    Ok(())
}

/// 怪物的单次发射只更新新增的实例。既有粒子在公共场景推进前仍保留上帧时间。
#[test]
fn particle_scene_monster_batch() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let path = "monster/common/particle/monsterdiepiece.ptl";
    let mut local = None;
    for now in [0, 3000] {
        world.outputs.push((
            0,
            [135, 180, 20],
            true,
            Command::Particle(path.into(), [0; 3]),
        ));
        scene.advance_monster_particles(&archive, &mut world, &mut local, now)?;
        assert!(local.is_none() && world.outputs.is_empty());
    }
    assert_eq!(scene.particles.len(), 20);
    assert_eq!(scene.graphics.len(), 1);
    scene.advance_instances(&mut world, 3000)?;
    assert_eq!(scene.particles.len(), 10);
    assert!(scene.particles.iter().all(|p| p.motion.spawn.at == 3000));
    scene.advance_instances(&mut world, 6000)?;
    assert!(scene.particles.is_empty());
    Ok(())
}

/// 食人花的混乱气体与冰奈斯的冰冻气体各有本地编号。降档只减少烟雾，不推迟 6B756D。
#[test]
fn monster_gas_particle_lifetime() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    for (index, quality) in [(48021, 0), (48023, 2)] {
        scene.set_effect_rate(quality);
        let def = Arc::new(ObjectDefinition::load(&archive, index)?);
        let owner = world.create_at_level(def, [300., 300., 0.], true, 0, 10)?;
        let mut local = None;
        for now in [0, 289, 290, 291, 4291] {
            world.advance(now, [0; 3], false)?;
            scene.advance_instances(&mut world, now)?;
            scene.advance_monster_particles(&archive, &mut world, &mut local, now)?;
            assert_eq!(local.is_some(), now < 290);
            assert_eq!(world.instances.iter().any(|o| o.id == owner && !o.dead), now < 290);
            assert_eq!(scene.particles.is_empty(), now == 4291);
        }
        assert!(world.instances.is_empty());
        assert_eq!(world.outputs.iter().filter(|v| matches!(v.3, Command::StopSound)).count(), 1);
        world.outputs.clear();
    }
    Ok(())
}

/// 4ADC33 只交付一批。用正频率的销毁粒子检查角色物件表和怪物物件表，移除来源后仍能显示。
#[test]
fn particle_scene_destroy_batch() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let def = Arc::new(ObjectDefinition::load(&archive, 8105)?);
    for (monster, now) in [(false, 0), (true, 3000)] {
        world.create(def.clone(), [300., 200., 0.], false, now)?;
        world.instances[0].destroy()?;
        world.instances[0].destroy()?;
        world.advance(now, [0; 3], true)?;
        assert!(world.instances.is_empty());
        if monster {
            let mut local = None;
            scene.advance_monster_particles(&archive, &mut world, &mut local, now)?;
            assert!(local.is_none());
        } else {
            scene.advance(&archive, &mut world, now)?;
        }
        assert_eq!(scene.generator_count(), 0);
        assert_eq!(scene.particles.len(), 1);
        assert_eq!(scene.particles[0].motion.spawn.position, [300., 200., 0.]);
        for age in [999, 1000, 2000] {
            scene.advance_instances(&mut world, now + age)?;
            assert_eq!(scene.particles.len(), usize::from(age < 1000));
        }
    }
    Ok(())
}

/// 两个共享 OBJ、ANI 和 PTL 的爆炸使用独立倍率。前一个对象先回收，后者的下标随之改变。
#[test]
fn particle_scene_flower_explosion() -> Result<()> {
    let (archive, mut scene, mut world) = fixture()?;
    let def = Arc::new(ObjectDefinition::load(&archive, 1070)?);
    for (x, scale) in [(100., 100u16), (500., 200)] {
        world.create_at_level(def.clone(), [x, 200., 0.], true, 0, 200)?;
        world
            .instances
            .last_mut()
            .unwrap()
            .apply_creation_data(&scale.to_le_bytes())?;
    }
    let mut seen = [false; 2];
    let mut moving = [false; 2];
    let mut after = false;
    for now in (0..=1500).step_by(10) {
        if now == 60 {
            world.instances[0].destroy()?;
        }
        world.advance(now, [0; 3], true)?;
        scene.advance(&archive, &mut world, now)?;
        for p in scene.particles.iter().filter(|p| p.motion.spawn.at == now) {
            let second = p.motion.spawn.position[0] > 300.;
            assert_eq!(p.scale, if second { 2. } else { 1. });
            if p.document.axes[0].kind == "[straight line]" && p.document.axes[0].first[0] != 0 {
                assert_eq!(
                    p.document.axes[0].first,
                    [if second { 200 } else { 100 }, 0]
                );
                assert_eq!(p.document.gravity, -50);
                moving[usize::from(second)] = true;
            }
            seen[usize::from(second)] = true;
            if now > 60 {
                assert!(second);
                after = true;
            }
        }
        if now == 400 {
            assert!(world.instances.is_empty() && scene.generators.is_empty());
            assert!(!scene.particles.is_empty());
        }
    }
    assert!(after && seen == [true; 2] && moving == [true; 2]);
    assert_eq!(scene.graphics.len(), 4);
    assert_eq!(scene.generators.capacity(), 0);
    assert_eq!(scene.particles.capacity(), 0);
    assert_eq!(scene.batch.capacity(), 0);
    Ok(())
}

/// 621BA0 按 MAP 坐标和已过时长生成首批鱼群、水泡，灯在 62D400 后不再发射。
#[test]
fn palace_object_particle_factory() -> Result<()> {
    use dnf_pvf::passive_object::{PassiveObjectDocument, relative};
    let (archive, mut scene, mut world) = fixture()?;
    let point = [314, 276, 182];
    for (id, count) in [(14, 15), (15, 1), (16, 10), (17, 1), (18, 1), (1053, 1)] {
        let (path, doc) = PassiveObjectDocument::load(&archive, id)?;
        let particle = if id == 1053 {
            "Particle/Light.ptl"
        } else {
            &doc.string_data[0]
        };
        scene.emit_map_object(
            &archive,
            &relative(&path, particle)?,
            point,
            id,
            &doc.int_data,
            1792,
        )?;
        scene.advance(&archive, &mut world, 0)?;
        assert_eq!(scene.particles.len(), count, "OBJ {id}");
        assert!(scene.generators.is_empty(), "OBJ {id}");
        for p in &scene.particles {
            for axis in 0..3 {
                let radius = p.document.area[axis] / 2;
                assert!(
                    (p.motion.spawn.position[axis] as i32 - point[axis]).abs() <= radius,
                    "OBJ {id} {:?}",
                    p.motion.spawn
                );
            }
        }
        assert_eq!(
            scene.particles.iter().any(|p| p.motion.spawn.at < 0),
            count > 1
        );
        scene.advance(&archive, &mut world, 500)?;
        assert_eq!(scene.particles.len(), count, "OBJ {id}");
        scene.particles.clear();
    }
    Ok(())
}
