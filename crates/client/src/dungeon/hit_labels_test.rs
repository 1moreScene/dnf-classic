use super::*;
use crate::{canvas::Canvas, dungeon::room_fixture_test::setup, font::Font};

/// 洛兰实景同时绘制敌我两组图片，校验位置、同击分行及回收前后的实际像素。
#[test]
fn hit_labels_scene() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, mut active) = setup(&mut assets, 0)?;
    let [mx, my, _] = dungeon.combat.battle.monsters[0].position();
    dungeon.world.follow_world([mx, my]);
    let player = &mut active.player.runtime;
    let [sx, sy] = dungeon.world.screen_position([mx, my, 0], Layer::Normal);
    let near = if sx < 320 { sx + 160 } else { sx - 160 };
    let point = dungeon.world.ground_position([near, sy]);
    player.physics.axes[0].position = point[0] as f32;
    player.physics.axes[1].position = point[1] as f32;
    let id = player.network_identity.unwrap();
    let [x, y] = dungeon
        .world
        .screen_position(player.position(), Layer::Normal);
    let top = y - player.height - 64;
    player.damage.labels.hit(0, true, true);
    let m = &mut dungeon.combat.battle.monsters[0];
    let mob = m.identity();
    m.state = dnf_game::dungeon::battle::State::Attack(0);
    m.right = false;
    player.resources.facing = dnf_game::character::movement::MovementDirection::Right;
    player
        .resources
        .install_attack(Some(&dnf_game::attack::AttackInfo {
            attack_enemy: true,
            hit_direction: 2,
            absolute_damage: m.max_hp() * 10,
            ..Default::default()
        }));
    let packet = dnf_protocol::peer::HitPacket {
        attacker: id,
        target: mob,
        contact_x_bits: (m.position()[0] as f32).to_bits(),
        contact_remaining: [m.position()[1] as i16, 0, 1, 1, 1],
        stuck: false,
        random_seed: 0,
    };
    assert!(
        dungeon
            .combat
            .battle
            .receive_hit(&mut active.player, packet)?
    );
    let mut baseline = None;
    for t in [900, 0, 100, 250, 800] {
        active.player.runtime.resources.now_ms = t;
        let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
        let key =
            |target: [u16; 2], frame| format!("hit-label-{}-{}-{frame}", target[0], target[1]);
        for (target, frame) in [(id, 85), (id, 86), (mob, 85), (mob, 86), (mob, 87)] {
            assert_eq!(
                scene.find_all(&key(target, frame)).len(),
                usize::from(t < 900)
            );
        }
        if t == 250 {
            for frame in 85..=87 {
                let [left, top] = scene.states[scene.find(&key(mob, frame))?.index()].position;
                let view = scene.screen_view();
                assert!((view.left..view.left + view.width).contains(&left) && (0..480).contains(&top));
            }
            let state = &scene.states[scene.find(&key(id, 85))?.index()];
            assert_eq!((state.position, state.alpha), ([x - 36, top], 255));
            let back = &scene.states[scene.find(&key(id, 86))?.index()];
            assert_eq!(back.position, [x - 56, top - 15]);
        }
        let mut canvas = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(out) = std::env::var_os("DNF_HIT_LABEL_OUTPUT") {
            canvas.save(&std::path::Path::new(&out).join(format!("labels-{t}.png")))?;
        }
        if let Some(before) = &baseline {
            assert_eq!(&canvas.pixels != before, t > 0);
        } else {
            baseline = Some(canvas.pixels);
        }
    }
    Ok(())
}
