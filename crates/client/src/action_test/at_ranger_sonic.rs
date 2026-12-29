//! 漫游枪手共享实装、宽屏场景和完整/局部重绘校验。
use super::*;

/// 从实装部件构建对应枪种、精通和动作外观，角色状态由各测试实际输入驱动。
pub(super) fn setup(
    assets: &mut Assets,
    job_id: u8,
    growth: u8,
    kind: usize,
    right: bool,
    skills: &[[u8; 2]],
) -> Result<ActionTest> {
    let catalog = assets.equipment()?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
    let mut game = ActionTest::load(assets, job_id)?;
    // 西海岸第六区域取自现有宽屏回放。MAP 有五列图块，禁止在两侧补黑。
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
    let position = [f32::from(x), f32::from(y), 0.];
    // 按与换装回放相同的五件 EQU 安装数值和外观。
    let id = [31090, 31337, 31951, 32257, 31709][kind];
    let worn = [dnf_protocol::player::EquippedItem {
        slot: 9,
        id,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: id,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }];
    let mut bonuses = rules.collect(&assets.pvf, &catalog, job_id, &worn)?;
    assert_eq!(bonuses.weapon_index()?, kind);

    let mut actor = PlayerCharacter::load_job(&assets.pvf, job_id, position, kind, 0, 60, growth)?;
    bonuses.install_modifiers(&mut actor.skill_environment.modifier);
    actor.install_skills_with_equipment(&assets.pvf, skills, &bonuses.common.skills)?;
    bonuses.refresh_mastery(&mut actor)?;
    bonuses.apply(&mut actor.runtime.attributes)?;
    dnf_game::character::equipment::EquipmentRules::install_worn_weapon_data(
        &catalog, &worn, &mut actor,
    )?;
    bonuses.install_attacks(&mut actor.runtime.resources);
    actor.refresh_attributes()?;
    actor.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    actor.particles.set_effect_rate(2);
    actor.runtime.damage.clock = || 0;
    actor.runtime.network_identity = Some([0, 1]);
    actor.objects.install_scene([0, 1], false, [].into());
    let mut ch = game.appearance.character.clone();
    ch.level = 60;
    ch.growth = growth;
    let weapon = ch
        .appearance
        .iter_mut()
        .find(|a| a.slot == 9)
        .context("missing weapon")?;
    weapon.item = id;
    weapon.look = id;
    game.appearance = TestAppearance::prepare(assets, &mut actor, ch)?;
    game.actor = actor;

    game.actor
        .update(0, &Default::default(), Some(game.world.collision_map()))?;
    Ok(game)
}

/// 在同一时刻两次组帧，以完整重画校验保留缓冲区刷新，并逐列验证边缘不是填充带。
pub(super) fn frame(
    game: &mut ActionTest,
    assets: &mut Assets,
    font: &mut Font,
    retained: &mut Canvas,
) -> Result<()> {
    let mut scene = game.map_scene(assets)?;
    assert!(scene.mobile_wide);
    assert_eq!([retained.width, retained.height], [854, 480]);
    retained.begin_frame();
    scene.render_frame(assets, font, retained)?;
    retained.finish_frame();
    let mut full = Canvas::desktop()?;
    scene.render(assets, font, &mut full)?;
    assert!(
        retained.pixels == full.pixels,
        "partial t={}",
        game.actor.runtime.resources.now_ms
    );
    for x in [0, full.width - 1] {
        assert!(
            full.pixels
                .chunks_exact(full.width)
                .any(|row| row[x] != full.pixels[x])
        );
    }
    Ok(())
}

/// 以移动端 20∶9 投影再验一次同一套技能，保留缓冲区不能串用桌面画布行距。
fn phone_frame(
    game: &mut ActionTest,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
) -> Result<()> {
    let mut scene = game.map_scene(assets)?;
    assert!(scene.mobile_wide);
    assert_eq!([canvas.width, canvas.height], [1067, 480]);
    canvas.begin_frame();
    scene.render_frame(assets, font, canvas)?;
    canvas.finish_frame();
    let mut full = Canvas::mobile()?;
    scene.render(assets, font, &mut full)?;
    assert!(full.pixels == canvas.pixels);
    Ok(())
}

/// 站立、首次受击、技能动作和空中退场都在场景内执行；用真实角色碰撞激活 35。
#[test]
fn at_ranger_sonic_widescreen() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    use dnf_game::jobs::gunner::GunnerState;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let out = std::env::var_os("DNF_AT_RANGER_SONIC_FRAMES").map(PathBuf::from);
    if let Some(path) = &out {
        fs::create_dir_all(path)?;
    }
    for (job, id, state) in [
        (5, 35, 38),
        (2, 35, 38),
        (5, 10, 25),
        (5, 26, 40),
        (5, 51, 41),
    ] {
        for (right, phone) in [(false, false), (true, false), (true, true)] {
            let mut retained = if phone {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()?
            } else {
                Canvas::desktop()?
            };
            let mut game = setup(
                &mut assets,
                job,
                1,
                0,
                right,
                &[[3, 5], [35, 6], [10, 2], [26, 3], [51, 4]],
            )?;
            if id == 35 {
                game.enable_hit_target(&mut assets, 0, true, 0)?;
                let t = &mut game.hit.as_mut().unwrap().target.runtime;
                t.attributes.set_base("[hp max]", 100000)?;
                t.assign_hp(100000, true);
                t.physics.axes[0].position =
                    game.actor.runtime.physics.axes[0].position + if right { 40. } else { -40. };
            } else if id == 26 {
                game.actor.receive_state(&StateRequest {
                    state: CharacterState::Knockback,
                    arguments: vec![4, 100, 0, 2, 0],
                    priority: 3,
                    sent: true,
                })?;
            } else if id == 51 {
                game.actor
                    .skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        slot: 169,
                        id: 3037,
                        additional: 9,
                        ..Default::default()
                    });
            }
            for (slot, skill) in [(0, if id == 35 { 3 } else { id }), (1, 35)] {
                let entries = &mut game.actor.runtime.skill_input.entries;
                let source = entries
                    .iter()
                    .position(|v| *v == Some(skill))
                    .context("missing skill")?;
                entries.swap(slot, source);
            }
            let mut input = BindingInputContext::default();
            let mut active = 0;
            let mut hits = 0;
            let mut triggered = false;
            let mut done = false;
            let mut fired = false;
            let mut returning = 0;
            let mut launched = 0;
            let mut flying = false;
            for t in (1..12001).step_by(10) {
                let p = &mut game.actor;
                let b = &mut p.skill_environment.bindings;
                // 51 必须等接枪帧开启，站立而回旋枪仍在飞行时不能当作结束。
                let follow = id == 51
                    && p.runtime.action.state.job::<GunnerState>()
                        == Some(GunnerState::DoubleGunhawk)
                    && p.runtime.skills.skills[&51].enabled_for_state;
                input.primary.set_key(b.shortcuts[0], t == 1 || follow);
                // 成功接触即开窗，角色在全停时不采纳技能。等到解停后采样按下沿。
                let press = id == 35
                    && !triggered
                    && p.runtime.hit_pause.is_none()
                    && p.runtime.skills.skills[&35].enabled_for_state
                    && hits > 0;
                triggered |= press;
                input.primary.set_key(b.shortcuts[1], press);
                let held = b.sample(&mut input, &mut p.runtime, true);
                p.update(t, &held, Some(game.world.collision_map()))?;
                p.apply_local_notifications()?;
                if let Some(hit) = &mut game.hit {
                    hit.update(t, game.world.collision_map())?;
                    hit.check_attack(p, game.world.collision_map())?;
                    hits = hit.notifications.iter().filter(|v| !v.stuck).count();
                    hit.advance_effects(&mut assets, t)?;
                }
                p.advance_particles(&assets.pvf)?;
                let action = p.runtime.action.state;
                if action.native_code() == state {
                    active += 1;
                }
                if id == 35 && active == 1 {
                    assert_eq!(action.job::<GunnerState>(), Some(GunnerState::AirRaid));
                    assert!(hits > 0);
                    assert!(
                        p.effects
                            .animations
                            .iter()
                            .any(|e| e.attached && e.path.ends_with("airraid.ani"))
                    );
                }
                // 26 的最初几帧都属于准备段，以实际两个枪口图形为准截取开火阶段。
                let shot = id == 26
                    && !fired
                    && p.objects
                        .effects
                        .iter()
                        .filter(|fx| fx.path.ends_with("countershoot/shoot.ani"))
                        .count()
                        == 2;
                fired |= shot;
                let present = id == 51
                    && p.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 22254);
                let release = !flying && present;
                flying = present;
                launched += i32::from(release);
                returning += i32::from(follow);
                let ended = active > 0 && action == CharacterState::Standing && !flying;
                if t == 1
                    || active == 1
                    || active == 9
                    || active == 18
                    || shot
                    || follow
                    || release
                    || ended
                    || action == CharacterState::Jump && t % 150 == 1
                {
                    if phone {
                        phone_frame(&mut game, &mut assets, &mut font, &mut retained)?;
                    } else {
                        frame(&mut game, &mut assets, &mut font, &mut retained)?;
                    }
                    if let Some(dir) = &out {
                        retained.save(
                            &dir.join(format!("{job}-{id}-{right}-{}-{t}.png", retained.width)),
                        )?;
                    }
                }
                if ended {
                    // 51F090 的开火和接枪动画应由场景回收，不能在站立后永远保留第一帧。
                    for path in ["countershoot/shoot.ani", "doublegunhawk/catch.ani"] {
                        assert!(!game.actor.objects.effects.iter().any(|fx| fx.path.ends_with(path)));
                        assert!(!game.actor.effects.stationary.iter().any(|fx| fx.path.ends_with(path)));
                    }
                    done = true;
                    break;
                }
            }
            if id == 26 {
                assert!(fired);
            }
            if id == 51 {
                assert_eq!([launched, returning], [3, 2]);
            }
            assert!(
                done && active > 1,
                "job={job} id={id} right={right} hits={hits} action={:?}",
                game.actor.runtime.action.state
            );
            assert!(
                !game
                    .actor
                    .effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.ends_with("airraid.ani"))
            );
        }
    }
    Ok(())
}
