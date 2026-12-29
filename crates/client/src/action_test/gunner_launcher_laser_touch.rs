//! 通过移动端技能环验证提前抬手、满蓄反馈和真实攻击。仅使用新版桌面宽屏画布做离屏对照。
use super::*;
use crate::{
    touch_pad::{Mode, Pad},
    window::TouchPhase::{Ended, Moved, Started},
};
use dnf_game::character::state::CharacterState;
use dnf_protocol::skill::QUICK_SLOTS;

/// 取技能环的实际槽位及几何，不假定触控布局原点或分辨率。
fn press(pad: &mut Pad, id: i32) -> Result<[i32; 2]> {
    let ([x, y, size], dir) = pad
        .rings
        .groups()
        .iter()
        .find_map(|g| {
            g.slots.iter().enumerate().find_map(|(i, s)| {
                s.as_ref()
                    .filter(|s| s.id == id && s.charge && s.reason.is_none())
                    .map(|_| (g.geometry, i))
            })
        })
        .with_context(|| format!("缺少可用的蓄力槽 {id}，当前环为 {:?}", pad.inspect()))?;
    let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][dir];
    let point = [x + dx * size / 3, y + dy * size / 3];
    assert!(pad.event(1, Started, Some([x, y])));
    assert!(pad.event(1, Moved, Some(point)));
    Ok(point)
}

/// 同一帧复用正式图层、快捷栏、手机操作叠层和场景渲染，整帧与增量结果须一致。
pub(super) fn draw(
    game: &mut ActionTest,
    assets: &mut Assets,
    font: &mut Font,
    pad: &mut Pad,
    canvas: &mut Canvas,
    tag: &str,
) -> Result<()> {
    let mut scene = game.map_scene(assets)?;
    // 与 game_ui::hud 的战斗分支相同。触控配置页才显示两行可编辑快捷槽，
    // 实战技能环从角色绑定表同步，不能把配置页覆盖在准星和蓄力层上。
    assert!(scene.touch_controls);
    // controls.rs 在 hud_layout.end 绘制触控层。此回放不创建面板，插入点必须在场景最前景之后。
    scene.hud_layout.first = scene.states.len();
    scene.hud_layout.end = scene.states.len();
    let job = u8::try_from(game.actor.skill_environment.job)?;
    pad.prepare(&scene, Some(Mode::Battle(job)), false, job);
    // 首帧绘制时就同步角色技能和布局，保证第一个实际触点能选中技能环。
    let (order, geo) = pad.ring_layout();
    pad.rings.sync(&mut game.actor, true, order, geo);
    pad.sync_context(&scene, &mut game.actor, true);
    scene.touch_pad = pad.overlay()?;
    assert!(scene.touch_pad.is_some() && scene.hud_layout.end > 0);
    canvas.begin_frame();
    scene.render_frame(assets, font, canvas)?;
    canvas.finish_frame();
    let mut full = Canvas::desktop()?;
    assert_eq!((full.width, full.height), (854, 480));
    scene.render(assets, font, &mut full)?;
    assert!(canvas.pixels == full.pixels, "retained frame {tag}");
    let output = if job == 5 {
        std::env::var_os("DNF_AT_LAUNCHER_FRAMES").map(|p| PathBuf::from(p).join("touch"))
    } else {
        std::env::var_os("DNF_LAUNCHER_TOUCH_FRAMES").map(PathBuf::from)
    };
    if let Some(path) = output {
        fs::create_dir_all(&path)?;
        full.save(&path.join(format!("{tag}.png")))?;
    }
    Ok(())
}

/// 真实触屏事件进入快捷槽。每个方向各覆盖一种松手时机，检查同一份 OBJ 的攻击及消失。
#[test]
fn gunner_launcher_laser_touch() -> Result<()> {
    launcher_touch(2)
}

/// 女枪的激光炮和压缩量子炮分别保留短按和满蓄的触控画面与物件判定。
#[test]
fn at_launcher_laser_touch() -> Result<()> {
    launcher_touch(5)
}

/// 复用真实手炮 32257 的装备属性、外观、角色资源、技能栏和微粒设置，保留各自的职业技能表。
pub(super) fn hand_cannon(
    assets: &mut Assets,
    catalog: &dnf_pvf::equipment::Catalog,
    rules: &dnf_game::character::equipment::EquipmentRules,
    job: u8,
    id: i32,
    skills: &[[u8; 2]],
    face: MovementDirection,
) -> Result<ActionTest> {
    let worn = [dnf_protocol::player::EquippedItem {
        slot: 9, id: 32257, look: 32257, additional: 0, attribute: 0, durability: 1, enchant: 0,
        enhance_type: 0, enhance_value: 0, avatar_sockets: vec![],
    }];
    assets.reset_replay_particles();
    let mut game = ActionTest::load(assets, job)?;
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
    let [x, y] = game.world.entry.position;
    let mut bonuses = rules.collect(&assets.pvf, catalog, job, &worn)?;
    let kind = bonuses.weapon_index()?;
    assert_eq!(kind, 3);
    let mut p =
        PlayerCharacter::load_job(&assets.pvf, job, [x as f32, y as f32, 0.], kind, 0, 60, 2)?;
    bonuses.install_modifiers(&mut p.skill_environment.modifier);
    p.install_skills_with_equipment(&assets.pvf, skills, &bonuses.common.skills)?;
    bonuses.refresh_mastery(&mut p)?;
    bonuses.apply(&mut p.runtime.attributes)?;
    dnf_game::character::equipment::EquipmentRules::install_worn_weapon_data(
        catalog, &worn, &mut p,
    )?;
    bonuses.install_attacks(&mut p.runtime.resources);
    p.refresh_attributes()?;
    let entries = &mut p.runtime.skill_input.entries;
    let source = entries
        .iter()
        .position(|v| *v == Some(id))
        .context("missing launcher shortcut")?;
    entries.swap(source, usize::from(QUICK_SLOTS[0]));
    p.runtime.network_identity = Some([0x111, 10000]);
    p.objects.install_scene([0x111, 10000], false, [].into());
    p.runtime.resources.facing = face;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    let mut info = game.appearance.character.clone();
    info.growth = 2;
    let weapon = info.appearance.iter_mut().find(|a| a.slot == 9).context("missing launcher weapon")?;
    weapon.item = worn[0].id;
    weapon.look = worn[0].look;
    info.level = 60;
    game.appearance = TestAppearance::prepare(assets, &mut p, info)?;
    // 角色更新会将粒子绑定到伤害运行时，和地图使用同一测试时钟与随机流。
    p.runtime.damage.clock = assets.particle_random.clock;
    p.runtime.damage.random = assets.particle_random.state.clone();
    p.update(0, &Default::default(), Some(game.world.collision_map()))?;
    p.particles.configure(
        dnf_game::particle_quality::EffectFrame {
            grade: 2,
            local_owner: true,
            ..game.world.particle_frame(assets, 0)
        },
        &assets.particle_random,
    );
    game.actor = p;
    Ok(game)
}

/// 角色 CHR、SKL、职业图标和语音均按本次职业号选择。
fn launcher_touch(job: u8) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    for name in [
        "dungeon-noirpera-apc",
        "town-area",
        "game-ui",
        "skill-quickslot",
        "gunner-launcher",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let catalog = assets.equipment()?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?;
    let mut cases = vec![(39, 22017), (71, 22237)];
    if job == 2 { cases.push((73, 22238)); }
    for (id, index) in cases {
        for full in [false, true] {
            // 6005B0 满蓄加农炮的 22238 只负责引爆，实际伤害在 22239。
            let index = if id == 73 && full { 22239 } else { index };
            let mut skills = vec![[39, 5], [41, 1], [71, 3]];
            if job == 5 { skills.push([93, 1]); }
            if job == 2 { skills.push([73, 5]); }
            let face = if full {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            };
            let mut game = hand_cannon(&mut assets, &catalog, &rules, job, id, &skills, face)?;
            let mut pad = Pad::default();
            let mut canvas = Canvas::desktop()?;
            let mut dev = BindingInputContext::default();
            let prefix = format!("{id}-{}", if full { "left-full" } else { "right-early" });
            draw(
                &mut game,
                &mut assets,
                &mut font,
                &mut pad,
                &mut canvas,
                &format!("{prefix}-ready"),
            )?;
            let point = press(&mut pad, id)?;
            let mut fired = false;
            let mut released = false;
            let mut charging = false;
            for t in (10..=6000).step_by(10) {
                let p = &mut game.actor;
                let (order, geo) = pad.ring_layout();
                pad.rings.sync(p, true, order, geo);
                let mut event = pad.sample();
                event.bind(&mut dev, &p.skill_environment.bindings);
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                event.apply_context(p, dev.primary.window_active);
                p.runtime.set_stick(event.stick.filter(|_| !held.is_empty()));
                p.update(t, &held, Some(game.world.collision_map()))?;
                p.apply_local_notifications()?;
                p.advance_particles(&assets.pvf)?;
                pad.rings.sync(p, true, order, geo);
                if !released
                    && pad
                        .rings
                        .groups()
                        .iter()
                        .any(|g| g.locked && (!full || g.full))
                    && p.skill_hold(id).is_some_and(|h| h.active)
                {
                    charging = true;
                    draw(
                        &mut game,
                        &mut assets,
                        &mut font,
                        &mut pad,
                        &mut canvas,
                        &format!("{prefix}-charge"),
                    )?;
                    assert!(pad.event(1, Ended, Some(point)));
                    released = true;
                    continue;
                }
                if !fired
                    && p.objects.instances.iter().any(|o| {
                        o.definition.index == index
                            && o.attack_enabled
                            && !o.attack_boxes().is_empty()
                            && (id != 71 || o.received_state == Some(4))
                    })
                {
                    fired = true;
                    draw(
                        &mut game,
                        &mut assets,
                        &mut font,
                        &mut pad,
                        &mut canvas,
                        &format!("{prefix}-attack"),
                    )?;
                    continue;
                }
                if fired
                    && p.objects.instances.is_empty()
                    && p.runtime.action.state == CharacterState::Standing
                {
                    break;
                }
            }
            assert!(
                charging && released && fired,
                "{prefix} charging={charging} released={released} fired={fired}"
            );
            assert_eq!(game.actor.runtime.action.state, CharacterState::Standing);
            assert!(game.actor.objects.instances.is_empty());
            assert!(!pad.rings.groups().iter().any(|g| g.locked));
            draw(
                &mut game,
                &mut assets,
                &mut font,
                &mut pad,
                &mut canvas,
                &format!("{prefix}-end"),
            )?;
        }
    }
    Ok(())
}
