use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_pvf::{town::Map, ui::Document};

/// 组队 15 与 14 之间按双方身份保留显示来源，装备白字不能改变普通攻击和感电的归属。
#[test]
fn damage_number_equipment_source() -> Result<()> {
    use dnf_game::character::active_status::StatusAttack;
    use dnf_protocol::peer::StatusObjectPacket;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-resources.json")?;
    let path = "map/lorien/s3.map";
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let mut player = dnf_game::jobs::player::PlayerCharacter::load_job(
        &assets.pvf, 0, [0.; 3], 0, 0, 1, 0,
    )?;
    let mut numbers = Numbers::default();
    let viewer = Some([0x111, 11]);
    let mut p = StatusObjectPacket {
        keep_damage_reaction: false,
        owner: viewer,
        identity: [0xf000, 1],
        target: [0x211, 1],
        index: StatusAttack::ABSOLUTE,
        parameter: 189,
        position: [0; 3],
        contact: [0; 6],
    };
    assert_eq!(Numbers::immediate_source(&p), None);
    let mut report = HpDamagePacket {
        attacker: p.identity,
        target: p.target,
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        damage: 186,
        applied: 0,
        hp: 0,
        critical: false,
        additional: 0,
        response: 0,
    };
    let rng = &mut player.runtime.damage;
    numbers.remember(&p);
    numbers.hit(report, [0; 3], true, viewer, rng, &world, 0);
    assert!(numbers.sources.is_empty());
    assert_eq!(numbers.active[0].0.value, report.damage);
    assert_eq!(numbers.active[0].0.base(), 44);
    p.index = StatusAttack::LIGHTNING;
    assert_eq!(Numbers::immediate_source(&p), viewer);
    numbers.remember(&p);
    numbers.hit(report, [0; 3], false, viewer, rng, &world, 0);
    report.attacker = viewer.unwrap();
    numbers.hit(report, [0; 3], true, viewer, rng, &world, 0);
    assert_eq!(numbers.active[1].0.base(), 143);
    assert_eq!(numbers.active[2].0.base(), 143);
    Ok(())
}

/// 使用同版 MAP、Combo.img、CriticalHit.ani 和 NPK 进行离屏渲染，检查两种生命周期。
#[test]
fn damage_number_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-resources.json")?;
    let path = "map/lorien/s3.map";
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let mut font = Font::new(assets.font()?)?;
    let mut numbers = Numbers::default();
    for (i, flags) in [1, 2, 0, 17, 33, 34, 32, 16].into_iter().enumerate() {
        let [x, y] =
            world.ground_position([100 + 150 * (i % 4) as i32, 120 + 100 * (i / 4) as i32]);
        numbers.insert(
            DamageNumber {
                position: [x, y, 0],
                value: 12345,
                flags,
            },
            0,
        );
    }
    numbers.bonus = Some(Bonus {
        position: [240, 310],
        value: 789,
        start: 0,
        scale: 1.,
    });
    for t in [0, 50, 100, 250, 350, 450, 500, 800, 1500] {
        numbers.advance(&mut assets, t)?;
        let mut scene = Scene::from_document(
            "damage",
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        numbers.draw(&mut scene, &mut assets, &world)?;
        let mut canvas = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        assert_eq!(
            canvas.pixels.iter().any(|p| *p != canvas.pixels[0]),
            t < 1500
        );
        assert_eq!(numbers.active.len(), if t < 500 { 8 } else { 0 });
        if let Some(out) = std::env::var_os("DNF_DAMAGE_OUTPUT") {
            canvas.save(&std::path::Path::new(&out).join(format!("damage-{t}.png")))?;
        }
    }
    Ok(())
}
