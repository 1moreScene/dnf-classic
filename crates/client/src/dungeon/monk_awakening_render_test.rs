//! 泯灭神击和极速飓风拳经实际技能环施放，检查两种宽屏的附层、重绘和收招。
use super::{monk_apparition::drag, monk_driver::advance, *};
use crate::touch_pad::{Mode, Pad};
use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};

/// 桌面 854×480 和手机 20:9 分别比对完整画布与局部重绘，按实际宽度保存可选的离屏帧。
#[test]
fn monk_awakening_render() -> Result<()> {
    render_combo(90, "DNF_MONK_AWAKENING_FRAMES", "punch")
}

/// 连续输入后松手，检查四份不同附层、双轴翻转、循环、上勾拳和真实解除时刻。
#[test]
fn monk_hurricane_roll_render() -> Result<()> {
    render_combo(4, "DNF_MONK_HURRICANE_FRAMES", "roll")
}

/// 在相同地图和技能环布局中记录各阶段，宽屏一侧面对左边，另一侧面对右边。
fn render_combo(skill: i32, variable: &str, name: &str) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "priest_monk",
        "skill-cutscene",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    // 技能环的图标与物品栏共用 GameUi 的 skill-quickslot 清单。
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    assets.touch_controls = true;
    let mut font = Font::new(assets.font()?)?;
    for phone in [false, true] {
        if phone {
            crate::town::mobile::configure(20, 9);
        }
        let canvas = || {
            if phone {
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let mut retained = canvas()?;
        assert_eq!(
            [retained.width, retained.height],
            [if phone { 1067 } else { 854 }, 480]
        );
        let (mut room, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 0x12;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(4)?;
        let owner = [0x111, active.actor_id];
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 4, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, false, [].into());
        p.runtime.resources.facing = if phone {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        p.install_skills(&assets.pvf, &[[13, 1], [87, 1], [skill as u8, 1]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        let slots = &mut p.runtime.skill_input.entries;
        for (i, id) in [13, skill].into_iter().enumerate() {
            let slot = slots.iter().position(|&v| v == Some(id)).unwrap();
            slots.swap(slot, usize::from(dnf_protocol::skill::QUICK_SLOTS[i]));
        }
        p.particles.configure(
            dnf_game::particle_quality::EffectFrame {
                local_owner: true,
                ..Default::default()
            },
            &Default::default(),
        );
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        active.player = p;
        let mut pad = Pad::default();
        let mut keys = BindingInputContext::default();
        pad.prepare(
            &room.scene(&mut assets, &mut font, &active)?,
            Some(Mode::Battle(4)),
            false,
            4,
        );
        advance(&mut pad, &mut keys, &mut active.player, 0)?;
        drag(&mut pad, 13, false);
        for now in (10..=1200).step_by(10) {
            advance(&mut pad, &mut keys, &mut active.player, now)?;
        }
        assert!(!active.player.runtime.resources.motions.isCarryWeapon());
        drag(&mut pad, skill, false);
        let mut seen = [false; 7];
        let mut pressed = [false; 4];
        let mut args = vec![];
        let mut last_frame = 0;
        let mut wrapped = false;
        let final_stage = if skill == 4 { 4 } else { 6 };
        for now in (1210..=9000).step_by(10) {
            let p = &mut active.player;
            if p.runtime.action.state.native_code() == 50 {
                let phase = p.runtime.action.first_state_argument.unwrap() as usize;
                let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
                if phase < 4 && !pressed[phase] && frame >= [10, 3, 2, 4][phase] {
                    drag(&mut pad, 90, false);
                    pressed[phase] = true;
                }
            }
            if skill == 4
                && now > 1210
                && now <= 1990
                && now % 80 == 0
                && p.runtime.action.state.native_code() == 37
                && p.runtime.action.first_state_argument == Some(0)
            {
                drag(&mut pad, 4, false);
            }
            advance(&mut pad, &mut keys, p, now)?;
            let stage = if skill == 4 {
                let mut areas = p
                    .effects
                    .animations
                    .iter()
                    .filter(|e| {
                        e.attached && e.path.to_ascii_lowercase().contains("hurricaneroll/area")
                    })
                    .collect::<Vec<_>>();
                if p.runtime.action.state.native_code() == 37 {
                    let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
                    areas.sort_by(|a, b| a.path.cmp(&b.path));
                    assert_eq!(areas.len(), 4);
                    assert_eq!(areas[3].animation.flip_type, Some(3));
                    assert_eq!(
                        areas.iter().map(|a| a.ground).collect::<Vec<_>>(),
                        [false, false, true, true]
                    );
                    assert_eq!(areas[2].scale, areas[3].scale);
                    assert_eq!(areas[0].scale, areas[1].scale);
                    if p.runtime.action.first_state_argument == Some(1) {
                        if frame < 2 {
                            continue;
                        }
                        3
                    } else {
                        wrapped |= frame < last_frame;
                        last_frame = frame;
                        if wrapped {
                            2
                        } else if frame >= 7 {
                            1
                        } else {
                            0
                        }
                    }
                } else if seen[3] && p.runtime.action.state == CharacterState::Standing {
                    assert!(areas.is_empty());
                    4
                } else {
                    continue;
                }
            } else if p.runtime.action.state.native_code() == 50 {
                let phase = p.runtime.action.first_state_argument.unwrap() as usize;
                let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
                if phase == 0 && frame < 5 {
                    0
                } else if frame >= [6, 1, 0, 1, 2][phase] {
                    phase + 1
                } else {
                    continue;
                }
            } else if p.runtime.action.state == CharacterState::Standing && seen[5] {
                6
            } else {
                continue;
            };
            if seen[stage] {
                continue;
            }
            seen[stage] = true;
            args.push(stage);
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            super::monk_driver::overlay(
                phone,
                &room,
                &active,
                &mut pad,
                &mut scene,
                &mut assets,
                &mut font,
            )?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = canvas()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(
                retained.pixels == full.pixels,
                "phone={phone} stage={stage} t={now}"
            );
            if let Some(base) = std::env::var_os(variable) {
                let dir = std::path::PathBuf::from(base);
                std::fs::create_dir_all(&dir)?;
                retained.save(&dir.join(format!("{name}-{}-{stage}.png", retained.width)))?;
            }
            if stage == final_stage {
                break;
            }
        }
        assert_eq!(args, (0..=final_stage).collect::<Vec<_>>());
        if skill == 90 {
            assert_eq!(pressed, [true; 4]);
        }
    }
    Ok(())
}
