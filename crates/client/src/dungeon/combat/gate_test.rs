use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::party::Party;
use dnf_pvf::ui::Parameters;

const OUT: Option<[i32; 2]> = Some([400, 200]);
const AT: Option<[i32; 2]> = Some([100, 200]);

/// 使用同一平面点及原左门半开区间，不依赖地图随机抽选。
fn left() -> PathGate {
    PathGate {
        direction: Direction::Left,
        position: AT.unwrap(),
        object: 0,
        destination: Some([0, 0]),
    }
}

/// 按原版逐帧用例复核入场、平票、失去多数、两段时钟和状态 4 重选方向。
#[test]
fn wait_and_loot() {
    let gates = [
        left(),
        PathGate {
            direction: Direction::Right,
            position: [800, 200],
            destination: Some([2, 0]),
            object: 0,
        },
    ];
    let mut p = Passage::default();
    let right = Some([750, 200]);
    let partial = [AT, AT, AT, OUT];
    p.advance(&gates, partial, 0, |_| false);
    assert!(p.locked());
    assert_eq!(p.directions, [None; 4]);
    p.advance(&gates, [OUT; 4], 1, |_| false);
    p.advance(&gates, [AT, AT, right, right], 2, |_| false);
    assert_eq!(p.phase, Phase::Ready);
    assert_eq!(p.directions[2], Some(Direction::Right));
    p.advance(&gates, partial, 3, |_| true);
    assert_eq!(p.countdown(3), Some(5));
    p.advance(&gates, [AT, OUT, None, None], 6000, |_| false);
    assert_eq!(p.phase, Phase::Ready);
    p.advance(&gates, partial, 6100, |_| true);
    p.advance(&gates, partial, 11100, |_| true);
    assert_eq!(p.countdown(11100), Some(0));
    p.advance(&gates, partial, 11101, |_| true);
    assert_eq!(p.countdown(11101), None);
    p.advance(&gates, partial, 13101, |_| true);
    assert_eq!(p.phase, Phase::Loot(11101));
    assert!(p.advance(&gates, partial, 13102, |_| true).is_none());
    assert_eq!(p.phase, Phase::Leaving);
    assert!(p.advance(&gates, [OUT; 4], 13103, |_| true).is_none());
    let g = p
        .advance(&gates, [OUT, right, None, None], 13104, |_| true)
        .unwrap();
    assert_eq!(g.direction, Direction::Right);
}

/// 用实际地图与角色图层检查气泡、数字和提交席位，两个绘制区域均须产生像素。
#[test]
fn party_gate_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, _active) = crate::dungeon::room_fixture_test::setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let gates = [left()];
    let local = OUT.unwrap();
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(1), Some(2), None, Some(4)],
        leader: 0,
    };
    room.combat.battle.monsters.clear();
    room.combat.battle.install_control(2, Some(party), 0);
    let partial = [OUT, AT, None, AT];
    let combat = &mut room.combat;
    combat.gate_request(&gates, [OUT, OUT, None, OUT], local, 0);
    combat.gate_request(&gates, partial, local, 1);
    for (now, digit, bubble) in [
        (1, 128, 75),
        (251, 128, 76),
        (1001, 127, 75),
        (5001, 123, 75),
    ] {
        let mut scene = room
            .world
            .scene_with_objects(&mut assets, &[], |_, _, _| Ok(()))?;
        combat.draw_gate_direction(&mut scene, &mut assets, 1, [100, 130], now - 1)?;
        combat.draw_gate_countdown(&mut scene, &mut assets, now)?;
        let mut canvas = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        for (name, frame, pos, w, h) in [
            ("gate-countdown", digit, [285, 220], 66, 62),
            ("gate-direction-1", bubble, [110, 120], 23, 18),
        ] {
            let id = scene.find(name)?;
            assert_eq!(scene.state(id)?.position, pos);
            assert!(
                matches!(&scene.specs[id.index()], Parameters::Image(img) if img.sprite.frame == frame)
            );
            scene.set_visible(id, false)?;
            let mut without = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            let [x, y] = pos.map(|v| v as usize);
            assert!((y..y + h).any(|row| {
                let a = row * canvas.width + x + canvas.ime_origin_x() as usize;
                canvas.pixels[a..a + w] != without.pixels[a..a + w]
            }));
            scene.set_visible(id, true)?;
        }
    }
    for now in 5002..=5004 {
        assert!(combat.gate_request(&gates, partial, local, now).is_none());
    }
    combat
        .battle
        .retain_control(Some(Party { leader: 1, ..party }));
    assert!(combat.gate_request(&gates, [OUT; 4], local, 5005).is_none());
    assert!(
        combat
            .gate_request(&gates, [AT, OUT, None, AT], local, 6004)
            .is_none()
    );
    let cmd = combat
        .gate_request(&gates, [AT, OUT, None, AT], local, 6005)
        .unwrap();
    assert_eq!(cmd.actor_position, [400, 200]);
    assert_eq!(cmd.position, [0, 0]);
    assert!(combat.gate_request(&gates, partial, local, 7006).is_none());
    Ok(())
}
