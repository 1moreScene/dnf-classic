/// 原回旋到瞬踢残影在两档、两方向进入正式装备绘制链，逐帧核对全量与局部重绘。
#[test]
fn noirpera_apc_melee_render()->Result<()> {
    use dnf_game::character::{StateRequest,state::CharacterState};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets=Assets::open(&root)?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    let mut font=Font::new(assets.font()?)?;
    for job in [2,5] {
        for quality in [1,2] {
            for direction in [MovementDirection::Left,MovementDirection::Right] {
                let mut game=ActionTest::load(&mut assets,job)?;
                let position=game.actor.runtime.position().map(|v|v as f32);
                let mut actor=PlayerCharacter::load_job(&assets.pvf,job,position,0,0,60,1)?;
                actor.install_skills(&assets.pvf,&[[3,20],[7,20],[32,1]])?;
                actor.runtime.resources.facing=direction;
                actor.particles.quality=quality;
                actor.update(0,&Default::default(),None)?;
                let mut character=game.appearance.character.clone();character.level=60;
                game.appearance=TestAppearance::prepare(&mut assets,&mut actor,character)?;
                game.actor=actor;
                use dnf_game::jobs::gunner::GunnerState;
                for (state,arguments) in [(GunnerState::Windmill,vec![3]),(GunnerState::FastKnee,vec![])] {
                    game.actor.receive_state(&StateRequest {state:CharacterState::for_job(state),
                        arguments,priority:0,sent:false})?;
                }
                let mut retained=Canvas::mobile()?;
                let mut drawn=false;
                for now in (1..801).step_by(16) {
                    game.actor.update(now,&Default::default(),None)?;game.actor.apply_local_notifications()?;
                    let mut scene=game.scene(&mut assets,&mut font)?;
                    drawn|=scene.document.controls.iter().any(|c|c.name.starts_with("actor-afterimage-"));
                    retained.begin_frame();scene.render_frame(&mut assets,&mut font,&mut retained)?;retained.finish_frame();
                    let mut full=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut full)?;
                    assert!(full.pixels==retained.pixels,"job {job} quality {quality} {direction:?} at {now}");
                }
                assert!(drawn,"residual frames never reached renderer");
            }
        }
    }
    Ok(())
}

/// 独立爆头两层经过实际命中、地图引用排序和正式像素绘制，左右朝向与局部重绘共用同一场景。
#[test]
fn noirpera_apc_headshot_render()->Result<()> {
    use dnf_game::character::{StateRequest,state::CharacterState};
    use dnf_pvf::ui::Parameters;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets=Assets::open(&root.join("dnf-client"))?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    let mut font=Font::new(assets.font()?)?;
    for job in [2,5] {for right in [false,true] {
        let mut game=ActionTest::load(&mut assets,job)?;
        let position=game.actor.runtime.position().map(|v|v as f32);
        let mut actor=PlayerCharacter::load_job(&assets.pvf,job,position,0,0,60,1)?;
        actor.install_skills(&assets.pvf,&[[5,16]])?;
        actor.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};
        actor.skill_environment.modifier.ai=Some(Default::default());
        let mut character=game.appearance.character.clone();character.level=60;
        game.appearance=TestAppearance::prepare(&mut assets,&mut actor,character)?;game.actor=actor;
        game.enable_hit_target(&mut assets,0,true,0)?;
        let hit=game.hit.as_mut().unwrap();
        hit.target.runtime.physics.axes[0].position=position[0]+if right {140.}else{-140.};
        hit.target.runtime.hp.value=100000;
        game.actor.update(0,&Default::default(),None)?;
        game.actor.receive_state(&StateRequest{state:CharacterState::for_job(dnf_game::jobs::gunner::GunnerState::NormalAttackSkill),arguments:vec![1,5],priority:0,sent:false})?;
        let mut retained=Canvas::mobile()?;
        let mut drawn=false;let mut ended=false;
        for now in (1..801).step_by(16) {
            game.actor.update(now,&Default::default(),None)?;game.actor.apply_local_notifications()?;
            let hit=game.hit.as_mut().unwrap();hit.update(now,game.world.collision_map())?;
            hit.check_attack(&mut game.actor,game.world.collision_map())?;
            let target=&hit.target;
            let mut scene=game.world.scene_with_layers(&mut assets,
                &[game.actor.runtime.position()[1],target.runtime.position()[1]],
                |_|dnf_pvf::town::Layer::Normal,
                |i|if i==0 {game.actor.runtime.network_identity}else{target.runtime.network_identity},
                [(&game.appearance,&game.actor),(&hit.appearance,target)],[],[],
                |scene,assets,i|if i==0 {game.appearance.draw_in_map(scene,assets,&game.world,&game.actor,true)}
                    else {hit.appearance.draw_in_map(scene,assets,&game.world,target,false)})?;
            let effect=|name:&str|scene.document.controls.iter().position(|c|matches!(c.parameters(),Ok(Parameters::Animation{path}) if path.ends_with(name)));
            if let (Some(down),Some(up))=(effect("/headshotmonsterdown.ani"),effect("/headshotmonsterup.ani")) {
                let target_layers=scene.document.controls.iter().enumerate().filter(|(_,c)|c.name.starts_with("appearance-1-")).map(|(i,_)|i).collect::<Vec<_>>();
                assert!(!target_layers.is_empty());assert!(down<target_layers[0]);assert!(up>*target_layers.last().unwrap());drawn=true;
            }else if drawn {ended=true;}
            retained.begin_frame();scene.render_frame(&mut assets,&mut font,&mut retained)?;retained.finish_frame();
            let mut full=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut full)?;
            assert!(full.pixels==retained.pixels,"HeadShot job{job} right{right} t{now}");
            if drawn && !ended && now%64==1 {
                let path=root.join(format!("artifacts/noirpera/headshot-{job}-{right}-{now}.png"));
                if path.exists() {std::fs::remove_file(&path)?;}
                full.save(&path)?;
            }
        }
        assert!(drawn);assert!(ended);
    }}
    Ok(())
}

/// 用实际 X 输入、当前攻击框和目标回调分别检查挥剑声与命中声的首个非静音采样。
#[test]
fn light_sword_audio() -> Result<()> {
    use crate::audio::{AudioProcessor, Command};
    use dnf_game::character::weapon::SwordmanWeapon;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut game = ActionTest::load(&mut assets, 0)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    game.actor
        .change_weapon(&assets.pvf, &doc, SwordmanWeapon::LightSword.index())?;
    let mut scene = game.scene(&mut assets, &mut font)?;
    let mut mixer = AudioProcessor::open(&root)?;
    for hit in [false, true] {
        if hit {
            game.enable_hit_target(&mut assets, scene.elapsed_ms() as i32, true, 0)?;
        }
        let mut events = vec![];
        game.physical_key_state("KeyX", true);
        for tick in 0..60 {
            game.update(&mut scene, &mut assets, &mut font)?;
            game.physical_key_state("KeyX", false);
            for command in scene.audio.drain() {
                let Command::Play { tag, group, .. } = &command else {
                    continue;
                };
                match tag.as_str() {
                    "R_BEAMSWDA" => assert_eq!(tick, 0),
                    "R_BEAMSWDA_HIT" => assert_eq!(
                        game.hit.as_ref().unwrap().last_hit_ms,
                        Some(scene.elapsed_ms() as i32)
                    ),
                    _ => continue,
                }
                let group = *group;
                events.push(tag.clone());
                mixer.apply(command)?;
                let mut first = [[0.; 2]];
                mixer.mix(&mut first)?;
                assert_ne!(first[0], [0.; 2]);
                mixer.stop(group);
            }
            scene.advance(16);
        }
        if hit {
            assert_eq!(events, ["R_BEAMSWDA", "R_BEAMSWDA_HIT"]);
        } else {
            assert_eq!(events, ["R_BEAMSWDA"]);
        }
    }
    Ok(())
}

/// 连突刺的武器声、剑气声和受击声各自单独混音，避免同时播放的声音掩盖漏播。
#[test]
fn swordman_thrust_audio() -> Result<()> {
    use crate::audio::{AudioProcessor, Command, Group, RATE, SceneAudio};
    use dnf_game::character::{StateRequest, state::CharacterState, weapon::SwordmanWeapon::*};
    use dnf_game::jobs::swordman::state::SwordmanState;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut game = ActionTest::load(&mut assets, 0)?;
    let pos = game.actor.runtime.position();
    let mut mixer = AudioProcessor::open(&root)?;
    mixer.set_scene(&[], pos[0])?;
    for (kind, swing, impact) in [
        (ShortSword, "MINERALSWDB", "MINERAL_SWDB_HIT"),
        (Katana, "KATANAB", "KATANAB_HIT"),
        (Blunt, "STICKB_01", "STICKB_HIT_01"),
        (GreatSword, "SQUARESWDB", "SQUARESWDB_HIT"),
        (LightSword, "BEAMSWDB", "BEAMSWDB_HIT"),
    ] {
        for hit in [false, true] {
            game.actor = PlayerCharacter::load_level(&assets.pvf, pos.map(|v| v as f32), kind.index(), 0, 60, 1)?;
            game.actor.install_skills(&assets.pvf, &[[11, 1], [27, 1], [4, 3]])?;
            game.hit = None;
            if hit {
                game.enable_hit_target(&mut assets, 0, true, 0)?;
                game.hit.as_mut().unwrap().target.runtime.hp.value = 100000;
            }
            game.actor.receive_state(&StateRequest {
                state: CharacterState::for_job(SwordmanState::DashAttackMultiHit),
                arguments: vec![],
                priority: 1,
                sent: true,
            })?;
            let mut audio = SceneAudio::default();
            audio.listener = pos[0];
            let mut events = Vec::new();
            for now in (0..1000).step_by(16) {
                game.actor.update(now, &Default::default(), None)?;
                game.actor.apply_local_notifications()?;
                if let Some(target) = &mut game.hit {
                    let map = game.world.collision_map();
                    target.update(now, map)?;
                    target.check_attack(&mut game.actor, map)?;
                    audio.actor(1, &mut target.target);
                }
                game.actor.advance_particles(&assets.pvf)?;
                audio.actor(0, &mut game.actor);
                for command in audio.drain() {
                    let Command::Play { tag, group, x } = &command else { continue };
                    if tag == "THRUST_BEAMS" {
                        let beam = &game.actor.objects.instances[0];
                        assert_eq!(beam.definition.index, 20020);
                        assert_eq!(*group, Group::Object(beam.id, -1));
                        assert_eq!(*x, Some(beam.position()[0]));
                    } else if tag == impact {
                        assert_eq!(game.hit.as_ref().unwrap().last_hit_ms, Some(now));
                    } else if tag != swing {
                        continue;
                    }
                    events.push(tag.clone());
                    mixer.apply(command)?;
                    let mut pcm = vec![[0.; 2]; RATE as usize];
                    mixer.mix(&mut pcm)?;
                    assert!(pcm.iter().flatten().any(|s| s.abs() > 0.001), "{events:?}");
                }
            }
            let mut expected = vec![swing];
            if kind == LightSword {
                expected.push("THRUST_BEAMS");
            }
            if hit {
                expected.push(impact);
            }
            assert_eq!(events, expected, "{kind:?}, hit={hit}");
        }
    }
    Ok(())
}

/// 离屏加载完整鬼剑士动作表，按正常帧推进施放和武器变体。只在指定目录时保存抽帧。
#[test]
fn swordman_render() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut game = ActionTest::load(&mut assets, 0)?;
    let mut c = game.appearance.character.clone();
    c.level = 60;
    c.growth = 0x11;
    let pos = game.actor.runtime.position().map(|x| x as f32);
    game.actor = PlayerCharacter::load_job(&assets.pvf, 0, pos, 0, 0, 60, c.grow_type())?;
    game.actor.runtime.network_identity = Some([0x111, 23]);
    let rows = [
        1, 3, 4, 5, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 20, 25, 26, 27, 28, 31, 32, 41, 50, 33, 37, 38, 39, 45,
        46, 48, 49, 58, 59, 64, 65, 67, 68, 69, 72, 73, 77, 86, 91, 94,
    ]
    .map(|id| [id, 1]);
    game.actor.install_skills(&assets.pvf, &rows)?;
    game.actor.particles.quality = 2;
    game.appearance = TestAppearance::prepare(&mut assets, &mut game.actor, c)?;
    let mut now = 0;
    let mut frames = 0;
    for (state, args) in [
        (47, vec![0]),
        (40, vec![0]),
        (35, vec![]),
        (36, vec![0]),
        (32, vec![0]),
        (24, vec![20]),
        (27, vec![0, 0]),
        (26, vec![0, 31]),
        (10, vec![0, 0, 25, 300, 500, 0, 4, 0]),
        (10, vec![0, 0, 41, 400, 550, 0, 4, 0]),
        (10, vec![0, 0, 32, 0, 600, 1, 4, 4]),
    ] {
        let capture = if state == 10 { args[2] } else { state };
        let state_code = if state == 10 {
            CharacterState::Casting
        } else {
            CharacterState::JobSpecific(state)
        };
        game.actor.receive_state(&StateRequest {
            state: state_code,
            arguments: args,
            priority: 1,
            sent: true,
        })?;
        let mut phase = 0;
        for tick in 0..1000 {
            now += 20;
            game.actor.update(now, &Default::default(), None)?;
            let change = game.actor.runtime.pending_request().is_some();
            game.actor.apply_local_notifications()?;
            game.actor.advance_particles(&assets.pvf)?;
            if tick % 5 == 0 || change {
                let mut scene = game.scene(&mut assets, &mut font)?;
                scene
                    .render(&mut assets, &mut font, &mut canvas)
                    .with_context(|| format!("state {state} tick {tick}"))?;
                if state == 47 {
                    match tick {
                        40 => assert_eq!(game.actor.effects.tails.len(), 8),
                        372 | 480 => {
                            let field = game.actor.objects.instances.iter().find(|o|
                                o.definition.index == 20051 && !o.dead).unwrap();
                            let attached = &field.attached[0];
                            let mut circle = Canvas::mobile()?;
                            for (path, clock) in [
                                (field.animation_path(), field.animation.as_ref().unwrap()),
                                (attached.path.as_str(), &attached.clock),
                            ] {
                                let mut layer = crate::animation::Player::new(assets.animation(path)?);
                                assert_eq!(layer.visual().flip, 0);
                                layer.apply_game_frame(clock)?;
                                let f = layer.visual();
                                assert_eq!(f.flip, 3);
                                let (image, index) = f.image.unwrap();
                                circle.sprite_anchored(
                                    &assets.sprite(&image, index)?, [circle.width as i32 / 2, 240], f.position,
                                    crate::canvas::SpriteStyle {
                                        scale: f.scale, rgba: f.rgba, flip: f.flip, effect: f.effect,
                                        ..Default::default()
                                    },
                                );
                            }
                            assert!(circle.pixels.iter().any(|&pixel| pixel != 0));
                            for row in circle.pixels.chunks_exact(circle.width) {
                                assert!(row.iter().eq(row.iter().rev()));
                            }
                            assert!(circle.pixels.iter().eq(circle.pixels.iter().rev()));
                            if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES") {
                                circle.save(&PathBuf::from(dir).join(format!("20051-{tick}.png")))?;
                            }
                            if tick == 372 {
                                assert!(game.actor.effects.afterimages.iter().any(|trail|
                                    now - trail.start > 100 && trail.color(now).is_some()));
                            } else {
                                assert!(field.animation_path().ends_with("disappear1.ani"));
                            }
                        }
                        375 => assert!(!scene.flashes.is_empty()),
                        475 => {
                            assert_eq!(game.actor.effects.tails.len(), 7);
                            assert_eq!(game.actor.particles.particles.len(), 15);
                        }
                        _ => {}
                    }
                }
                if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES")
                    && (state == 47 && matches!(tick, 40 | 95 | 120 | 165 | 375 | 450 | 455 | 460 | 465 | 470 | 475 | 480 | 485 | 490)
                        || state == 47 && change && matches!(phase, 0 | 1 | 6 | 12 | 23 | 24)
                        || state == 40 && tick == 10
                        || state == 10 && (tick == 45 || capture == 32 && tick == 0))
                {
                    canvas.save(&PathBuf::from(dir).join(format!("{capture}-{phase}-{tick}.png")))?;
                }
                frames += 1;
            }
            if change {
                phase += 1;
            }
            if game.actor.runtime.action.state == CharacterState::Standing
                && (state != 10 || tick >= 50)
            {
                break;
            }
        }
        assert_eq!(
            game.actor.runtime.action.state,
            CharacterState::Standing,
            "state {state}"
        );
        if state == 47 {
            assert_eq!(phase, 26);
        }
    }
    assert!(frames > 24);
    Ok(())
}

/// 狱血魔神通过快捷键逐次使用技能，检查两种朝向的装备动作、附层和被动对象均可绘制。
#[test]
fn berserker_render_actions() -> Result<()> {
    use dnf_game::{character::movement::MovementDirection, input::BindingInputContext};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let mut game = ActionTest::load(&mut assets, 0)?;
        let mut c = game.appearance.character.clone();
        c.level = 60;
        c.growth = 0x13;
        let pos = game.actor.runtime.position().map(|x| x as f32);
        game.actor = PlayerCharacter::load_job(&assets.pvf, 0, pos, 0, 0, 60, c.grow_type())?;
        game.actor.runtime.network_identity = Some([0x111, 23]);
        game.actor.runtime.resources.facing = facing;
        let skills = [
            19, 23, 24, 31, 34, 40, 54, 56, 63, 66, 70, 76, 78, 79, 81, 85, 90,
        ]
        .map(|id| [id, 1]);
        game.actor.install_skills(&assets.pvf, &skills)?;
        game.actor.particles.quality = 2;
        game.appearance = TestAppearance::prepare(&mut assets, &mut game.actor, c)?;
        let mut now = 0;
        let mut device = BindingInputContext::default();
        for (skill, duration) in [
            (34, 2000),
            (23, 2000),
            (40, 2000),
            (76, 2000),
            (24, 2600),
            (79, 6800),
            (81, 4200),
            (85, 2500),
            (85, 6200),
        ] {
            let actor = &mut game.actor;
            actor.runtime.hp.value = if skill == 34 {
                1
            } else {
                actor.runtime.attributes.integer("[hp max]")?
            };
            actor
                .skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            let slots = &mut actor.runtime.skill_input.entries;
            let slot = slots
                .iter()
                .position(|s| *s == Some(skill))
                .context("skill missing")?;
            slots.swap(0, slot);
            for tick in (0..duration).step_by(20) {
                let actor = &mut game.actor;
                now += 20;
                let binding = &mut actor.skill_environment.bindings;
                device.primary.set_key(binding.shortcuts[0], tick == 0);
                let held = binding.sample(&mut device, &mut actor.runtime, true);
                actor.update(now, &held, None)?;
                actor.apply_local_notifications()?;
                actor.skill_environment.inventory.take_request();
                actor.advance_particles(&assets.pvf)?;
                if tick == 0 {
                    assert_ne!(
                        actor.runtime.action.state,
                        dnf_game::character::state::CharacterState::Standing,
                        "{skill}"
                    );
                }
                if tick % 100 == 0 {
                    game.scene(&mut assets, &mut font)?
                        .render(&mut assets, &mut font, &mut canvas)
                        .with_context(|| format!("{facing:?} skill {skill} tick {tick}"))?;
                }
            }
        }
    }
    Ok(())
}
