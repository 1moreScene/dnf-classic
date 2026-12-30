//! 用实际地图绘制圣骑士角色层。宽屏裁剪和局部更新都走正式场景。
use super::*;
use dnf_game::{character::casting::Casting, jobs::player::PlayerCharacter};

/// 原始投掷动作播放准备、出手、消退，反向与正向分别用手机宽屏和桌面画布。
#[test]
fn priest_crusader_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for package in [
        "equipment-apc",
        "career",
        "character-effects",
        "common-skill",
        "dungeon-monster-objects",
        "job",
        "throw",
        "personalcast",
        "skill-quickslot",
        "priest_common",
        "elementalist",
        "crusader-blessings",
    ] {
        assets.mount(&format!("{package}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for (index, item) in [35001, 35300, 35600, 35900, 36200, 0]
        .into_iter()
        .enumerate()
    {
        let mobile = index % 2 == 1;
        assets.touch_controls = mobile;
        let canvas = || {
            if mobile {
                crate::town::mobile::configure(20, 9);
                Canvas::mobile()
            } else {
                Canvas::desktop()
            }
        };
        let facing = if mobile {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        let mut retained = canvas()?;
        assert_eq!(
            [retained.width, retained.height],
            [if mobile { 1067 } else { 854 }, 480]
        );
        let (mut room, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 4;
        ch.growth = 1;
        ch.level = 60;
        ch.appearance = dnf_protocol::default_appearance(ch.job)?;
        let weapon = if item == 0 {
            ch.appearance.retain(|v| v.slot != 9);
            0
        } else {
            let held = ch.appearance.iter_mut().find(|v| v.slot == 9).unwrap();
            held.item = item;
            held.look = item;
            assets.equipment()?.0[&item]
                .parameters
                .as_ref()
                .unwrap()
                .sub_type
                .unwrap() as usize
        };
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 4, [x as f32, y as f32, 0.], weapon, 0, 60, 1)?;
        let owner = [0x111, active.actor_id];
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.runtime.resources.facing = facing;
        p.install_skills(&assets.pvf, &[[19, 5], [24, 1], [45, 1]])?;
        p.objects.install_scene(owner, false, [].into());
        room.view = ActorView::prepare(&mut assets, &mut p, ch.clone())?;
        active.player = p;
        let mut clock = 0;
        for id in [19, 24, 45] {
            let p = &mut active.player;
            let s = &p.runtime.skills.skills[&id];
            let m = &mut p.skill_environment.modifier;
            let mut args = Casting::arguments(
                id,
                s.casting_time(m),
                s.static_data(i32::from(id != 24), Some(m)),
                if id == 19 { 2 } else { 3 },
            )
            .to_vec();
            if id == 19 {
                args.extend([1000, 1000, s.static_data(0, Some(m)) / 2]);
            }
            let mut changed = false;
            for (elapsed, arguments) in [
                (0, Some(args)),
                (50, None),
                (100, Some(vec![1])),
                (180, None),
                (290, None),
                (1900, None),
            ] {
                let p = &mut active.player;
                let now = clock + elapsed;
                if let Some(arguments) = arguments {
                    p.runtime.resources.now_ms = now;
                    p.receive_state(&StateRequest {
                        state: CharacterState::Casting,
                        arguments,
                        priority: 1,
                        sent: true,
                    })?;
                }
                p.update(now, &Default::default(), None)?;
                p.apply_local_notifications()?;
                let attached = p
                    .effects
                    .animations
                    .iter()
                    .enumerate()
                    .filter_map(|(i, e)| e.attached.then_some(i))
                    .collect::<Vec<_>>();
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                retained.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut retained)?;
                retained.finish_frame();
                let mut full = canvas()?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(full.pixels == retained.pixels, "{weapon} {id} {elapsed}");
                if !changed && !attached.is_empty() {
                    for i in attached {
                        if let Ok(layer) =
                            scene.find(&format!("action-test-effect-{}-{i}", ch.slot))
                        {
                            scene.set_visible(layer, false)?;
                        }
                    }
                    let mut off = canvas()?;
                    scene.render(&mut assets, &mut font, &mut off)?;
                    changed = full.pixels != off.pixels;
                }
            }
            assert!(changed, "{weapon} {id}");
            clock += 1900;
        }
    }
    Ok(())
}
