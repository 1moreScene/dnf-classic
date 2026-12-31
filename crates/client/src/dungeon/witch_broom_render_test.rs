//! 扫把的斜飞、平飞、漂浮、二段起跳与粉末同时挂接，按真实地下城的场景排序检查。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;
use dnf_protocol::peer::SkillEffectPacket;

/// 通过网络动作入口切换姿势，保留法师 CHR 及已装备层。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: arguments.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 地图物件、粒子和角色共用宽屏离屏画布。两侧都比较启程、横向、飘浮、二段弹跳和落地。
#[test]
fn witch_broom_desktop() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut poses = Vec::new();
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let mut pos = active.player.runtime.position();
        pos[0] = room.world.collision_map().columns() as i32 * 8;
        room.world.follow_world([pos[0], pos[1]]);
        let mut p = PlayerCharacter::load_job(&assets.pvf, 3, pos.map(|v| v as f32), 4, 0, 60, 4)?;
        let identity = [0x111, active.actor_id];
        p.runtime.network_identity = Some(identity);
        // 三份原 PTL 的 [display effect rate] 均为 0、50、100，离屏回放显式选用 100% 档。
        p.particles.set_effect_rate(2);
        p.runtime.controlling = false;
        p.runtime.resources.facing = facing;
        p.install_skills(&assets.pvf, &[[91, 1], [89, 1], [90, 1], [85, 1]])?;
        let mut c = room.view.character.clone();
        c.job = 3;
        c.growth = 0x14;
        c.level = 60;
        c.appearance = vec![dnf_protocol::Appearance {
            slot: 9,
            item: 34236,
            look: 0,
            attribute: 0,
            enchant: 0,
        }];
        room.view = ActorView::prepare(&mut assets, &mut p, c)?;
        enter(&mut p, CharacterState::Buff, &[89])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        p.runtime.physics.axes[2].position = 70.;
        enter(&mut p, CharacterState::Jump, &[1, 0, 0, 3])?;
        active.player = p;
        let mut retained = Canvas::desktop()?;
        let mut seen = [false; 3];
        for now in (0..=2400).step_by(20) {
            let p = &mut active.player;
            p.update(now, &Default::default(), None)?;
            match now {
                220 => assert!(p.receive_skill_effect(SkillEffectPacket {
                    identity,
                    skill: 91,
                    data: [2]
                })?),
                580 => assert!(p.receive_skill_effect(SkillEffectPacket {
                    identity,
                    skill: 91,
                    data: [0]
                })?),
                640 => assert!(p.receive_mage_effect(SkillEffectPacket {
                    identity,
                    skill: 91,
                    data: [1, 1]
                })?),
                800 => enter(p, CharacterState::JumpAttack, &[0])?,
                1080 => enter(p, CharacterState::JumpAttack, &[1])?,
                1480 => {
                    p.runtime.physics.axes[2].position = 0.;
                    enter(p, CharacterState::Standing, &[])?;
                }
                _ => (),
            }
            p.advance_particles(&assets.pvf)?;
            // 400 毫秒后斜飞粒子已经过期，二段起跳时两种飞行的粒子都已经过期。
            let count = p.particles.particles.len();
            match now {
                0..=200 => seen[0] |= count > 0,
                640..=780 => seen[1] |= count > 0,
                1080..=1400 => seen[2] |= count > 0,
                2400 => assert_eq!(count, 0),
                _ => (),
            }
            if !matches!(
                now,
                0 | 120
                    | 240
                    | 460
                    | 600
                    | 680
                    | 840
                    | 1000
                    | 1080
                    | 1200
                    | 1460
                    | 1500
                    | 1760
                    | 2400
            ) {
                continue;
            }
            let mut full = Canvas::desktop()?;
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            scene.render(&mut assets, &mut font, &mut full)?;
            assert_eq!(full.pixels.len(), 854 * 480);
            assert!(retained.pixels == full.pixels, "{facing:?} {now}");
            if now == 120 {
                poses.push(full.pixels.to_vec());
            }
        }
        assert_eq!(seen, [true; 3], "missing broom particles {facing:?}");
        assert!(
            active
                .player
                .effects
                .animations
                .iter()
                .all(|e| !e.attached || !e.path.contains("equipbroom"))
        );
    }
    assert!(poses[0] != poses[1]);
    Ok(())
}
