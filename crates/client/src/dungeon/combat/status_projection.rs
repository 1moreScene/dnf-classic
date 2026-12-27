//! 真实房间的装备异常、第一受击图和两遍状态绘制。
use super::*;
use crate::{actor_view::status::Projection, canvas::Canvas, font::Font};
use dnf_game::{
    age_type::AgeType,
    character::active_status::{ActiveStatus::*, ActiveStatusSource},
};

/// 从 523DDB 实际选用的 IMG 独立复算三张冰层，轮换左右朝向后检查画面像素和前后关系。
#[test]
fn monster_status_projection() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, mut active) = super::super::meteor_test::setup(&mut assets, 0)?;
    let source = ActiveStatusSource::character(&active.player.runtime)?;
    let m = &mut dungeon.combat.battle.monsters[0];
    let damage = assets.animation(m.first_damage_body().context("缺少第一受击动作")?)?;
    let frame = &damage.frames[0];
    let (path, index) = frame.image.as_ref().unwrap();
    let sprite = assets.sprite(path, *index)?;
    let expected = [sprite.width, sprite.height].map(|v| v as f64);
    let rate = [1_f32 / 130., 1_f32 / 140.];
    let expected = std::array::from_fn(|i| {
        (expected[i] * f64::from(frame.scale[i] * m.motion_scale()) * f64::from(rate[i])) as f32
    });
    let [owner, uid] = m.identity();
    for kind in [Hold, Freeze] {
        let slot = kind.parameters(&active.player.runtime.resources.statuses.table, 60, 0x211);
        m.equipment_status(&assets.pvf, active.actor_id, slot, source, 0, 3)?
            .with_context(|| format!("房间控制端未安装 {kind:?}"))?;
    }
    dungeon.advance_battle(&mut active, 1, &mut assets)?;
    let [x, y, _] = dungeon.combat.battle.monsters[0].position();
    dungeon.world.follow_world([x, y]);
    for right in [false, true] {
        dungeon.combat.battle.monsters[0].right = right;
        let states = dungeon.combat.battle.monsters[0].statuses.as_ref().unwrap();
        let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
        let first = scene.find(&format!("mob-{owner}-{uid}-0"))?.index();
        let mut ice = vec![];
        let mut holds = 0;
        for (n, layer) in states.layers().enumerate() {
            let id = scene
                .find(&format!("mob-status-{owner}-{uid}-{n}"))?
                .index();
            let frozen = layer.owner == Some(Freeze);
            assert_eq!(id < first, layer.back);
            assert_eq!(scene.mirrored_animations.contains(&id), frozen && !right);
            if frozen {
                assert_eq!(
                    scene.players[id].as_ref().unwrap().scaled_visual().scale,
                    expected
                );
                ice.push(id);
            } else if layer.owner == Some(Hold) {
                assert_eq!(ice.len(), 3);
                holds += 1;
            }
        }
        assert_eq!((ice.len(), holds), (3, 3));
        let mut baseline = Canvas::desktop()?;
        let mut removed = Canvas::desktop()?;
        scene.render_frame(&mut assets, &mut font, &mut baseline)?;
        for id in ice {
            scene.states[id].visible = false;
        }
        scene.render_frame(&mut assets, &mut font, &mut removed)?;
        assert!(
            baseline.pixels != removed.pixels,
            "冰层未在宽屏画面产生任何像素"
        );
    }
    // 额外用同一批实际 ANI 与 Python 捕获的原 AD9230 参数逐条比对。
    let Some(input) = std::env::var_os("DNF_STATUS_PROJECTION") else {
        return Ok(());
    };
    let m = &mut dungeon.combat.battle.monsters[0];
    for kind in [
        Slow,
        Stun,
        Blind,
        Lightning,
        Stone,
        Burn,
        Bleeding,
        Haste,
        Confuse,
        ArmorBreak,
        WeaponBreak,
    ] {
        let slot = kind.parameters(&active.player.runtime.resources.statuses.table, 60, 0x211);
        m.equipment_status(&assets.pvf, active.actor_id, slot, source, 1, 3)?
            .with_context(|| format!("缺少 {kind:?}"))?;
    }
    let pos = m.position();
    let states = m.statuses.as_mut().unwrap();
    states.advance_visuals(&assets.pvf, &mut active.player.particles, pos, m.right, 1)?;
    let cases: Vec<(i32, bool, bool, i32, Vec<[i32; 3]>)> =
        serde_json::from_slice(&std::fs::read(input)?)?;
    let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
    let states = dungeon.combat.battle.monsters[0].statuses.as_ref().unwrap();
    let mut attached = vec![];
    let mut ordinary = false;
    for (n, layer) in states.layers().enumerate().filter(|(_, layer)| !layer.back) {
        if !matches!(layer.owner, Some(ArmorBreak | WeaponBreak)) {
            ordinary = true;
            continue;
        }
        assert!(!ordinary);
        let id = scene
            .find(&format!("mob-status-{owner}-{uid}-{n}"))?
            .index();
        let y = dungeon.world.screen_position(pos, Layer::Normal)[1];
        assert_eq!(
            scene.states[id].position[1],
            y - dungeon.combat.battle.monsters[0].hit_height() - 35
        );
        attached.push((
            layer.owner.unwrap(),
            layer.path.ends_with("lineardodge.ani"),
        ));
    }
    assert_eq!(
        attached,
        [
            (ArmorBreak, false),
            (WeaponBreak, false),
            (ArmorBreak, true),
            (WeaponBreak, true),
        ]
    );
    for (case, (kind, front, left, age, expected)) in cases.into_iter().enumerate() {
        assets.age_type = if age == 2 {
            AgeType::Teen
        } else {
            AgeType::Adult
        };
        let projection = Projection {
            screen: [420, 277],
            height: 93,
            z: 37,
            mirrored: left,
            damage: false,
            alpha: 255,
        };
        let start = scene.states.len();
        for (i, layer) in states.layers().enumerate() {
            if layer.owner.map(|v| v as i32) == Some(kind) && layer.back != front {
                projection.draw(
                    &mut scene,
                    &mut assets,
                    format!("status-test-{case}-{i}"),
                    layer,
                    None,
                )?;
            }
        }
        let actual: Vec<_> = (start..scene.states.len())
            .map(|i| {
                let [x, y] = scene.states[i].position;
                [x, y, i32::from(scene.mirrored_animations.contains(&i))]
            })
            .collect();
        assert_eq!(
            actual, expected,
            "槽 {kind} 前层 {front} 左 {left} 分级 {age}"
        );
    }
    Ok(())
}
