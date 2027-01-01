//! 使用安装的 PVF 和精简 NPK 离屏测量同屏主体、装备、霸体和粒子。
use super::*;
use dnf_game::character::action_entry::ActionMotion;
use dnf_pvf::town::Layer;
use std::time::Instant;

#[path = "invincible_test.rs"]
mod invincible_test;
#[path = "action_test/weapon_combo_test.rs"]
mod weapon_combo_test;

/// 用不同等级端点、装备施法修正和 CHR 速度验证准备时间只换算一次，受击暂停不推进蓝条。
#[test]
fn casting_gauge_timing() -> Result<()> {
    use dnf_game::skill::{SkillDataSource, SkillDataTables, SkillModification};
    use dnf_pvf::skill::SkillDocument;
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut test = ActionTest::load(&mut assets, 3)?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = empty_scene(&mut assets)?;
    let script = SkillDocument::parse(
        b"[maximum level] 3 [casting time] 100 200
          [dungeon] [casting time] 600 300 [/dungeon]
          [pvp] [casting time] 90 60 [/pvp]",
    )?;
    let data = SkillDataTables::from_document(&script, 3, 0)?;
    assert_eq!(data.casting_time, [600, 450, 300]);
    assert_eq!(
        SkillDataTables::from_document(&script, 3, 4)?.casting_time,
        [90, 75, 60]
    );
    let skill = test.actor.runtime.skills.skills.get_mut(&11).unwrap();
    skill.level = 2;
    skill.data.casting_time = data.casting_time;
    test.actor.skill_environment.modifier.slots[0]
        .equipment
        .push(SkillModification {
            job: 3,
            skill: 11,
            index: 0,
            operation: 0,
            amount: 50,
            source: SkillDataSource::CastingTime,
            mode: 14,
        });
    test.actor
        .runtime
        .attributes
        .set_base("[cast speed]", 1250)?;
    test.actor.refresh_attributes()?;
    test.physical_key_state("KeyA", true);
    test.update(&mut scene, &mut assets, &mut font)?;
    test.physical_key_state("KeyA", false);
    // (450 + 50) × 1000 / 1250 = 400 毫秒。停顿后余下的两百毫秒仍按原速推进。
    for (step, expected) in [(200, Some(25)), (60, Some(25)), (199, Some(49)), (1, None)] {
        if step == 60 {
            test.actor.runtime.pause_for_hit(60)?;
        }
        scene.advance(step);
        test.update(&mut scene, &mut assets, &mut font)?;
        assert_eq!(test.actor.runtime.casting_gauge_width(), expected);
    }
    assert_eq!(test.actor.objects.instances.len(), 1);
    Ok(())
}

/// 原 4E8C90 登记的零时长立即读满。准备动作的 70 毫秒补时不能延迟或重复完成效果。
#[test]
fn casting_gauge_instant() -> Result<()> {
    use dnf_game::character::{StateRequest, casting::Casting, state::CharacterState};
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    for (prepare, controlling) in [(0, true), (1, false)] {
        let mut test = ActionTest::load(&mut assets, 3)?;
        let actor = &mut test.actor;
        actor.runtime.controlling = controlling;
        actor.runtime.attributes.set_base("[cast speed]", 1250)?;
        actor.refresh_attributes()?;
        actor.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: Casting::arguments(11, prepare, 300, 0).to_vec(),
            priority: 1,
            sent: true,
        })?;
        assert_eq!(actor.runtime.casting_gauge_width(), None);
        assert_eq!(actor.effects.following.len(), 1);
        assert_eq!(
            actor.effects.following[0].path,
            "common/etc/animation/endofcasting.ani"
        );
        for now in [0, 69, 70] {
            actor.update(now, &Default::default(), None)?;
            assert_eq!(actor.runtime.casting_gauge_width(), None);
            assert_eq!(actor.effects.following.len(), 1);
            assert_eq!(
                actor
                    .runtime
                    .pending_request()
                    .map(|r| r.arguments.as_slice()),
                (controlling && now == 70).then_some(&[1][..])
            );
            assert!(actor.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 非控制端只使用收到的状态参数。打断和迟到的出手通知都不能留下蓝条。
#[test]
fn casting_gauge_remote() -> Result<()> {
    use dnf_game::character::{StateRequest, casting::Casting, state::CharacterState};
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut test = ActionTest::load(&mut assets, 3)?;
    let actor = &mut test.actor;
    actor.runtime.controlling = false;
    let request = |state, arguments| StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    };
    let prepare = |ms| {
        request(
            CharacterState::Casting,
            Casting::arguments(11, ms, 300, 0).to_vec(),
        )
    };
    actor.receive_state(&prepare(800))?;
    actor.update(200, &Default::default(), None)?;
    assert_eq!(actor.runtime.casting_gauge_width(), Some(12));
    let mut scene = empty_scene(&mut assets)?;
    test.appearance
        .draw(&mut scene, &mut assets, &test.world, actor, false)?;
    let [x, y] = test
        .world
        .screen_position(actor.runtime.position(), Layer::Normal);
    let (&fill, rect) = scene.visual_clips.first_key_value().unwrap();
    assert_eq!(
        scene.states[fill].position,
        [x - 25, y - actor.runtime.height - 10]
    );
    assert_eq!(*rect, [0, 0, 12, 2]);
    actor.receive_state(&request(CharacterState::Standing, vec![]))?;
    assert_eq!(actor.runtime.casting_gauge_width(), None);
    actor.advance_particles(&assets.pvf)?;
    assert!(actor.effects.following.is_empty());
    actor.receive_state(&prepare(200))?;
    for now in [400, 401] {
        actor.update(now, &Default::default(), None)?;
        actor.advance_particles(&assets.pvf)?;
        assert_eq!(actor.runtime.casting_gauge_width(), None);
        assert_eq!(actor.effects.following.len(), 1);
        assert!(actor.runtime.pending_request().is_none());
    }
    actor.receive_state(&request(CharacterState::Casting, vec![1]))?;
    assert!(actor.objects.instances.is_empty());
    Ok(())
}

/// 让本地角色使用真实键位，选中 ANI 后再走普通命中接收和 HP 请求。
#[test]
fn armor_receiver() -> Result<()> {
    use dnf_game::combat::{character_hit::receive_initial_character_hit, damage::DamageRules};
    use dnf_protocol::peer::HitPacket;
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut source = ActionTest::load(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = empty_scene(&mut assets)?;
    scene.advance(16);
    source.physical_key_state("KeyX", true);
    source.update(&mut scene, &mut assets, &mut font)?;
    source.actor.runtime.network_identity = Some([1, 1]);
    let rules = DamageRules::load(&assets.pvf)?;
    for (job, stuck, ignore, controlling, fatal) in [
        (0, false, false, true, false),
        (4, false, false, true, false),
        (4, true, false, true, false),
        (4, false, true, true, false),
        (4, false, false, false, false),
        (4, false, false, true, true),
        (3, false, false, true, false),
    ] {
        let mut test = ActionTest::load(&mut assets, job)?;
        test.physical_key_state("KeyZ", true);
        test.update(&mut scene, &mut assets, &mut font)?;
        let target = &mut test.actor;
        assert_eq!(
            target.runtime.resources.motions.frame_damage_type() == 1,
            job == 4
        );
        assert_eq!(target.runtime.hit_damage_type() == 1, job != 3);
        target.runtime.network_identity = Some([2, 1]);
        target.runtime.controlling = controlling;
        if fatal {
            target.runtime.assign_hp(1, false);
        }
        let hp = target.runtime.hp.value;
        let attack = &mut source.actor.runtime.resources.motions.attack;
        attack.ignore_super_armor = i32::from(ignore);
        attack.absolute_damage = if fatal { 100 } else { 1 };
        let packet = HitPacket {
            attacker: [1, 1],
            target: [2, 1],
            contact_x_bits: 10f32.to_bits(),
            contact_remaining: [0, 0, 1, 1, 1],
            stuck,
            random_seed: 123,
        };
        receive_initial_character_hit(
            &HitPacket::decode_body(&packet.encode_body())?,
            &mut source.actor,
            target,
            &rules,
        )?;
        assert_eq!(target.runtime.hp.value < hp, controlling && !stuck);
        assert_eq!(target.runtime.hp.dead, fatal);
        assert_eq!(
            target.runtime.queue.pending.is_some(),
            ignore || fatal || job == 3
        );
        assert_eq!(target.runtime.hit_damage_type() == 1, job != 3);
        target.advance_particles(&assets.pvf)?;
        let flash = job != 3 && !fatal;
        assert_eq!(target.effects.body.light.is_some(), flash);
        assert_eq!(!target.particles.particles.is_empty(), flash);
        if flash {
            let delta = target.effects.body.armor.unwrap().hit_offset.unwrap();
            assert_ne!(delta, [0, 0]);
            assert!(delta.iter().all(|v| [-5, 0, 5].contains(v)));
            for particle in &target.particles.particles {
                assert_eq!(particle.motion.spawn.at, 16);
            }
            if job == 4 && controlling && !stuck && !ignore {
                let mut canvas = Canvas::mobile()?;
                target.runtime.resources.now_ms = 16 + 48;
                target.advance_particles(&assets.pvf)?;
                let mut sample = empty_scene(&mut assets)?;
                test.appearance
                    .draw(&mut sample, &mut assets, &test.world, target, true)?;
                sample.render(&mut assets, &mut font, &mut canvas)?;
                if let Some(path) = std::env::var_os("DNF_ARMOR_SCREENSHOT") {
                    canvas.save(&PathBuf::from(path))?;
                }
                let pixels = canvas.pixels.clone();
                let light = sample
                    .document()
                    .controls
                    .iter()
                    .position(|c| c.name.ends_with("-armor-damage"))
                    .unwrap();
                sample.set_visible(sample.id(light)?, false)?;
                sample.render(&mut assets, &mut font, &mut canvas)?;
                assert_ne!(pixels, canvas.pixels);
            }
            target.runtime.resources.now_ms = 16 + 160;
            target.advance_particles(&assets.pvf)?;
            assert!(target.effects.body.light.is_none());
            target.runtime.resources.now_ms = 16 + 599;
            target.effects.body.receive_hit(&target.runtime);
            target.advance_particles(&assets.pvf)?;
            assert!(target.particles.particles.is_empty());
            target.runtime.resources.now_ms += 1;
            target.effects.body.receive_hit(&target.runtime);
            // 长帧也须以命中时刻计寿命，下一次处理不补画已经消亡的粒子。
            target.runtime.resources.now_ms += 330;
            target.advance_particles(&assets.pvf)?;
            assert!(target.effects.body.light.is_none());
            assert!(target.particles.particles.is_empty());
        }
    }
    Ok(())
}

/// 不同来源的霸体互不污染，关闭覆盖后回到实际帧，单次防御不能开启持续轮廓。
#[test]
fn armor_override() -> Result<()> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut test = ActionTest::load(&mut assets, 1)?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = empty_scene(&mut assets)?;
    test.actor.runtime.defense.super_armor = true;
    assert!(!test.actor.runtime.shows_super_armor());
    test.actor.runtime.defense.super_armor = false;
    scene.advance(16);
    test.physical_key_state("KeyZ", true);
    test.update(&mut scene, &mut assets, &mut font)?;
    let actor = &mut test.actor.runtime;
    assert_eq!(actor.hit_damage_type(), 1);
    actor
        .resources
        .motions
        .set_damage_type_override(Some(2), 16)?;
    assert_eq!(actor.hit_damage_type(), 2);
    assert!(!actor.can_calculate_hit_damage());
    assert!(actor.shows_super_armor());
    assert!(actor.invincible_brightness().is_some());
    actor.resources.motions.set_damage_type_override(None, 16)?;
    assert_eq!(actor.hit_damage_type(), 1);
    assert!(actor.invincible_brightness().is_none());
    actor
        .resources
        .motions
        .set_damage_type_override(Some(1), 16)?;
    actor.resources.motions.advance(336)?;
    assert_eq!(actor.resources.motions.frame_damage_type(), 0);
    assert_eq!(actor.hit_damage_type(), 1);
    let frame = actor.resources.motions.getCurrentAnimation().unwrap().1.frame;
    actor
        .resources
        .motions
        .set_damage_type_override(None, 336)?;
    assert_eq!(actor.resources.motions.getCurrentAnimation().unwrap().1.frame, frame);
    assert_eq!(actor.hit_damage_type(), 0);
    assert!(!actor.shows_super_armor());
    Ok(())
}

/// 主动技能通知先于状态更新，重复通知不得重置同一段残影，下一次按原 +2F90 清理时序重入。
#[test]
fn cancel_reentry() -> Result<()> {
    use dnf_game::skill::SkillType;
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut test = ActionTest::load(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = empty_scene(&mut assets)?;
    scene.advance(16);
    test.physical_key_state("KeyX", true);
    test.update(&mut scene, &mut assets, &mut font)?;
    let a = &mut test.actor;
    a.runtime.controlling = false;
    a.effects.body.receive_skill(&a.runtime, SkillType::Passive);
    a.advance_particles(&assets.pvf)?;
    assert!(a.effects.body.cancel_frame(16).is_none());
    for now in [16, 166, 615, 616, 800, 816, 832] {
        a.runtime.resources.now_ms = now;
        if matches!(now, 16 | 166 | 615 | 816) {
            a.effects.body.receive_skill(&a.runtime, SkillType::Active);
        }
        a.advance_particles(&assets.pvf)?;
        let frame = a.effects.body.cancel_frame(now);
        match now {
            16 | 832 => assert_eq!(frame.unwrap().alpha, 255),
            166 => assert_eq!(frame.unwrap().alpha, 170),
            615 => assert_eq!(frame.unwrap().alpha, 0),
            _ => assert!(frame.is_none()),
        }
    }
    Ok(())
}

/// 对照同一现场有无取消帧的最终像素，验证左右朝向、原帧保留和到期回收。
#[test]
fn cancel_pixels() -> Result<()> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let mut test = ActionTest::load(&mut assets, 3)?;
        test.actor.runtime.resources.facing = facing;
        let mut scene = empty_scene(&mut assets)?;
        test.physical_key_state("KeyX", true);
        test.update(&mut scene, &mut assets, &mut font)?;
        test.physical_key_state("KeyX", false);
        for _ in 0..7 {
            scene.advance(16);
            test.update(&mut scene, &mut assets, &mut font)?;
        }
        let (motion, clock) = test.actor.runtime.resources.motions.getCurrentAnimation().unwrap();
        let original = clock.frame.unwrap();
        assert_eq!(motion.action, ActionMotion::NormalAttack);
        test.physical_key_state("KeyZ", true);
        test.update(&mut scene, &mut assets, &mut font)?;
        let cancel = test.actor.effects.body.cancel_frame(112).unwrap();
        assert_eq!((cancel.motion, cancel.frame), (motion, original));
        assert!(test.actor.effects.body.armor.is_none());
        scene.render(&mut assets, &mut font, &mut canvas)?;
        let first = canvas.pixels.clone();
        assert_eq!(scene.actor_effects.len(), 1);
        scene.actor_effects.clear();
        scene.render(&mut assets, &mut font, &mut canvas)?;
        assert!(
            first
                .iter()
                .zip(&canvas.pixels)
                .any(|(&a, &b)| a == 0xffffff && b != a)
        );
        assert!(
            first
                .iter()
                .zip(&canvas.pixels)
                .all(|(&a, &b)| [0, 8, 16].iter().all(|i| (a >> i) & 255 >= (b >> i) & 255))
        );
        test.physical_key_state("KeyZ", false);
        scene.advance(450);
        test.update(&mut scene, &mut assets, &mut font)?;
        assert!(scene.actor_effects.is_empty());
        assert_eq!(test.actor.effects.body.cancel_frame(562).unwrap().alpha, 0);
        scene.advance(150);
        test.update(&mut scene, &mut assets, &mut font)?;
        assert!(test.actor.effects.body.cancel_frame(712).is_none());
    }
    Ok(())
}

/// 只创建角色控件，剥离地图、字体、窗口和文件读写的干扰。
fn empty_scene(assets: &mut Assets) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "actors",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.enable_wide_preview();
    Ok(scene)
}

/// 输出各阶段耗时分位数，单位为微秒，测试不将本机的帧预算写入运行时。
fn distribution(mut values: Vec<u128>) -> Value {
    values.sort_unstable();
    json!({"median":values[values.len()/2], "p95":values[(values.len()*95).div_ceil(100)-1], "max":values.last()})
}

/// 固定使用空斩打的真实霸体帧，以最高粒子质量同时反复命中，重复经过发射与回收边界。
#[test]
#[ignore = "需要本机角色资源，使用 Python 单独执行压力测试"]
fn armor_crowd() -> Result<()> {
    use dnf_game::combat::{character_hit::receive_initial_character_hit, damage::DamageRules};
    use dnf_protocol::peer::HitPacket;
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut test = ActionTest::load(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut initial = empty_scene(&mut assets)?;
    test.physical_key_state("KeyX", true);
    test.update(&mut initial, &mut assets, &mut font)?;
    test.actor.runtime.network_identity = Some([1, 1]);
    let rules = DamageRules::load(&assets.pvf)?;
    let origin = test.world.screen_position([0; 3], Layer::Normal);
    let mut actors = vec![];
    for i in 0..64 {
        let pos = [
            (45 + (i % 8) * 78 - origin[0]) as f32,
            (120 + (i / 8) * 46 - origin[1]) as f32,
            0.,
        ];
        let (mut actor, view) = TestAppearance::load(&mut assets, 4, i as u16, pos, 0)?;
        let motions = &mut actor.runtime.resources.motions;
        motions.setCurrentAnimation(Some(
            motions
                .body_motion(ActionMotion::Extra, 1)
                .context("missing antiairupper")?,
        ))?;
        motions.restart(0)?;
        motions.advance(0)?;
        motions.set_paused(true, 0)?;
        assert_eq!(motions.frame_damage_type(), 1);
        actor.runtime.network_identity = Some([2, i as u16]);
        if i % 2 == 0 {
            actor.runtime.resources.facing = MovementDirection::Left;
        }
        actor.particles.quality = 2;
        actors.push((actor, view));
    }
    let mut report = json!({"actors":actors.len(),"quality":2,"unit":"us"});
    let mut peak = 0;
    let mut bursts = vec![];
    let mut packets = 0;
    for mode in ["body", "armor", "hit"] {
        let mut samples = vec![];
        let mut loaded = 0;
        for frame in 0..if mode == "hit" { 120 } else { 40 } {
            let age = frame * 15;
            let now = 1 + age + if mode == "hit" { 600 } else { 0 };
            let start = Instant::now();
            if mode == "hit" {
                test.actor.runtime.resources.now_ms = now;
                for (actor, _) in &mut actors {
                    actor.runtime.resources.now_ms = now;
                    let packet = HitPacket {
                        attacker: [1, 1],
                        target: actor.runtime.network_identity.unwrap(),
                        contact_x_bits: (actor.runtime.position()[0] as f32).to_bits(),
                        contact_remaining: [0, 0, 1, 1, 1],
                        stuck: false,
                        random_seed: 123,
                    };
                    let hp = actor.runtime.hp.value;
                    let hit =
                        receive_initial_character_hit(&packet, &mut test.actor, actor, &rules)?;
                    assert!(
                        hit.received
                            && hit.damage.is_some()
                            && actor.runtime.queue.pending.is_none()
                    );
                    // 每次完整扣血后恢复测试起点，使所有角色能持续承受三轮通知。
                    actor.runtime.assign_hp(hp, false);
                    actor.runtime.hp_outputs.clear();
                    actor.runtime.resources.outputs.clear();
                    packets += 1;
                }
            }
            let received = Instant::now();
            let mut total = 0;
            for (actor, _) in &mut actors {
                actor.runtime.resources.now_ms = now;
                if mode == "hit" {
                    // 同一帧额外重入一次绘制通知，确认不会重复发射。
                    actor.effects.body.receive_hit(&actor.runtime);
                }
                if mode != "body" {
                    actor.advance_particles(&assets.pvf)?;
                    let armor = actor.effects.body.armor.context("missing armor")?;
                    assert_eq!(armor.hit_offset.is_some(), mode == "hit");
                }
                let count = actor.particles.particles.len();
                assert_eq!(
                    count,
                    if mode == "hit" && age % 600 < 330 {
                        6
                    } else {
                        0
                    },
                    "age {age}"
                );
                total += count;
            }
            peak = peak.max(total);
            let updated = Instant::now();
            let mut scene = empty_scene(&mut assets)?;
            for (actor, view) in &actors {
                view.draw(&mut scene, &mut assets, &test.world, actor, false)?;
            }
            scene.advance(now as u64);
            loaded = loaded.max(scene.document().controls.len());
            let built = Instant::now();
            scene.render(&mut assets, &mut font, &mut canvas)?;
            drop(scene);
            let end = Instant::now();
            let times = [
                received - start,
                updated - received,
                built - updated,
                end - built,
                end - received,
                end - start,
            ]
            .map(|d| d.as_micros());
            if mode == "hit" && age % 600 == 0 {
                bursts.push(times);
            }
            if mode != "body" || frame > 0 {
                samples.push(times);
            }
        }
        let mut results = json!({"max_controls":loaded,"samples":samples.len()});
        for (i, key) in [
            "receive",
            "update",
            "scene",
            "draw_and_drop",
            "visual",
            "total",
        ]
        .iter()
        .enumerate()
        {
            results[key] = distribution(samples.iter().map(|s| s[i]).collect());
        }
        report[mode] = results;
    }
    report["peak_particles"] = json!(peak);
    report["hit_packets"] = json!(packets);
    report["bursts"] = json!(bursts);
    println!("{report}");
    if let Some(path) = std::env::var_os("DNF_ARMOR_REPORT") {
        fs::write(path, serde_json::to_vec_pretty(&report)?)?;
    }
    Ok(())
}

/// 六职业按实际快捷键进入增益状态，逐帧提交蓝条、附加动画和生效后的替图。
#[test]
fn common_skill_effects() -> Result<()> {
    use dnf_game::character::{equipment_effects::StatusProjection, state::CharacterState};
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    assets.mount("active-status-hud-resources.json")?;
    assets.load_chinese_numbered_strings()?;
    for job in 0..6 {
        let mut t = ActionTest::load(&mut assets, job)?;
        let mut scene = empty_scene(&mut assets)?;
        let hud = crate::game_ui::ActiveStatusHud::default();
        t.actor
            .install_skills(&assets.pvf, &[[175, 1], [176, 1], [180, 1], [190, 1]])?;
        let mut projection = StatusProjection::default();
        for (id, frame, expected) in [
            (175, 4, Some((8, 200))),
            (176, 5, Some((1, 15))),
            (180, 21, None),
        ] {
            let entries = &mut t.actor.runtime.skill_input.entries;
            let slot = entries.iter().position(|entry| *entry == Some(id)).unwrap();
            entries.swap(0, slot);
            let before = t.actor.usage.mp.value;
            t.physical_key_state("KeyA", true);
            t.update(&mut scene, &mut assets, &mut font)?;
            t.physical_key_state("KeyA", false);
            assert_eq!(
                t.actor.runtime.action.state,
                CharacterState::Buff,
                "job {job} skill {id}"
            );
            assert!(t.actor.usage.mp.value < before);
            assert_eq!(t.actor.runtime.casting_gauge_width(), Some(0));
            for step in 0..100 {
                scene.advance(16);
                t.update(&mut scene, &mut assets, &mut font)?;
                if step == 5 || t.actor.runtime.action.state == CharacterState::Standing {
                    let mut sample = empty_scene(&mut assets)?;
                    t.appearance
                        .draw(&mut sample, &mut assets, &t.world, &mut t.actor, false)?;
                    sample.render(&mut assets, &mut font, &mut canvas)?;
                    if step == 5 {
                        assert!(!sample.visual_clips.is_empty());
                    } else {
                        break;
                    }
                }
            }
            assert_eq!(t.actor.runtime.action.state, CharacterState::Standing);
            // 同一动画时刻分别改变三轴，三层跟随父对象，ANI 自身位移由动画播放器处理。
            if id == 175 {
                let original = t.actor.runtime.physics;
                assert_eq!(t.actor.runtime.common_skills.visuals().count(), 3);
                for axis in 0..3 {
                    t.actor.runtime.physics = original;
                    t.actor.runtime.physics.axes[axis].position += 17.0;
                    let mut sample = empty_scene(&mut assets)?;
                    t.appearance
                        .draw(&mut sample, &mut assets, &t.world, &mut t.actor, false)?;
                    for (i, v) in t.actor.runtime.common_skills.visuals().enumerate() {
                        let name = format!("common-skill-{}-{i}", t.appearance.character.slot);
                        let control = sample.find(&name)?;
                        let actor = t.actor.runtime.position();
                        let point = std::array::from_fn(|j| actor[j] + v.offset[j]);
                        assert_eq!(
                            sample.document().controls[control.0].position,
                            t.world.screen_position(point, Layer::Normal)
                        );
                    }
                }
                t.actor.runtime.physics = original;
            }
            let r = &mut t.actor.runtime;
            assert!(r.common_skills.visuals().any(|v| v.icon == Some(frame)));
            let changes = r.common_skills.changes().cloned().collect::<Vec<_>>();
            if let Some((kind, value)) = expected {
                assert!(
                    changes
                        .iter()
                        .any(|v| v.kind == kind && v.value == value as f32)
                );
            }
            projection.sync(&mut r.attributes, changes)?;
            t.actor.refresh_attributes()?;
            scene.advance(16);
            t.update(&mut scene, &mut assets, &mut font)?;
        }
        // 两个属性图标分别进入物品栏上方。不屈意志没有 CNChangeStatus 属性行。
        for suffix in ["moving", "1"] {
            let mut sample = empty_scene(&mut assets)?;
            hud.draw(
                &mut sample,
                &mut assets,
                &t.world,
                &t.actor.runtime,
                std::iter::empty(),
            )?;
            sample.find(&format!("hud:status:0:{suffix}"))?;
            sample.find(&format!("hud:status:1:{suffix}"))?;
            assert!(sample.find(&format!("hud:status:2:{suffix}")).is_err());
            sample.render(&mut assets, &mut font, &mut canvas)?;
            scene.advance(300);
            t.update(&mut scene, &mut assets, &mut font)?;
        }
        t.actor
            .runtime
            .leave_room_objects(scene.elapsed_ms as i32)?;
        assert_eq!(t.actor.runtime.common_skills.changes().count(), 2);
        scene.advance(21000);
        t.update(&mut scene, &mut assets, &mut font)?;
        assert_eq!(t.actor.runtime.common_skills.changes().count(), 0);
        // 对端施法被其他状态抢占，不应产生属性。受身蹲伏退出时恢复碰撞。
        t.actor.runtime.controlling = false;
        let request = |state, arguments| dnf_game::character::StateRequest {
            state,
            arguments,
            priority: 1,
            sent: true,
        };
        t.actor
            .receive_state(&request(CharacterState::Buff, vec![175]))?;
        t.actor
            .receive_state(&request(CharacterState::QuickStanding, vec![190]))?;
        assert_eq!(t.actor.runtime.common_skills.changes().count(), 0);
        assert!(!t.actor.runtime.damage_box_enabled);
        assert!(t.actor.runtime.casting_gauge_width().is_none());
        let now = t.actor.runtime.resources.now_ms;
        t.actor.runtime.resources.motions.advance(now)?;
        assert!(t.actor.runtime.invincible_brightness().is_some(), "job {job}");
        t.actor
            .receive_state(&request(CharacterState::Standing, vec![]))?;
        assert!(t.actor.runtime.damage_box_enabled);
        assert_eq!(t.actor.runtime.hit_damage_type(), 1);
        assert!(t.actor.runtime.shows_super_armor());
        assert!(t.actor.runtime.invincible_brightness().is_none(), "job {job}");
        scene.advance(299);
        t.update(&mut scene, &mut assets, &mut font)?;
        assert_eq!(t.actor.runtime.hit_damage_type(), 1);
        scene.advance(1);
        t.update(&mut scene, &mut assets, &mut font)?;
        assert_eq!(t.actor.runtime.hit_damage_type(), 0);
    }
    Ok(())
}

#[path = "../../../tests/skill_architecture/skills/client_test.rs"]
mod skills_test;
