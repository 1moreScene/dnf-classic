//! 使用同版的全部怪物 EQU 和实际战斗模板验证构造器、分层及原动作下标。
use super::*;

/// 普通装备和装扮都应保留每份 LAYER，不能把末层的攻击配到第一层。
#[test]
fn monster_equipment_layers() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut counts = [0; 2];
    for entry in pvf.entries() {
        let path = entry.path.to_ascii_lowercase();
        if path.starts_with("equipment/monster/") && path.ends_with(".equ") {
            let (_, _, layers) = dnf_pvf::equipment::monster_layers(&pvf.read_entry(entry)?)
                .with_context(|| path.clone())?;
            counts[0] += 1;
            counts[1] += layers.len();
        }
    }
    assert_eq!(counts, [289, 301]);
    let resources = MonsterResources::load(&pvf)?;
    let tables = MonsterTables::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    for id in [
        2, 11, 16, 21, 31, 32, 34, 35, 402, 700, 702, 711, 760, 761, 762, 50064, 50065, 50071,
    ] {
        let (_, mob) = Doc::load(&pvf, &paths, id)?;
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10000,
            monster_index: id,
            monster_level: mob.field("[level]")?.integer(0)?.try_into()?,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        };
        let data = Template::load(
            &pvf,
            &paths,
            &info,
            &tables,
            &resources,
            Origin::Map(MonsterDifficulty::without_dungeon(), 0),
        )
        .with_context(|| format!("MOB {id}"))?;
        for motion in std::iter::once(&data.idle)
            .chain(&data.walk)
            .chain(&data.down)
            .chain(&data.sitting)
            .chain(data.damage.iter().flatten())
            .chain(data.skills.iter().map(|skill| &skill.motion))
        {
            assert_eq!(motion.layers.len(), motion.variations.len());
            assert_eq!(
                motion.layers.iter().filter(|p| **p == motion.body).count(),
                1
            );
            for path in &motion.layers {
                Animation::parse_for_playback(&pvf.read(path)?).with_context(|| path.clone())?;
            }
            if matches!(id, 31 | 32 | 35) {
                assert_eq!(motion.layers.len(), 5, "{}", motion.body);
            }
        }
        match id {
            2 => {
                let layers = &data.skills[0].motion.layers;
                assert!(layers.iter().any(|p| p.ends_with("throw__100.ani")));
                assert!(layers.iter().any(|p| p.ends_with("throw_400.ani")));
            }
            11 => assert_eq!(data.idle.layers.len(), 3),
            16 => assert_eq!(data.idle.layers.len(), 4),
            34 => assert_eq!(data.idle.layers.len(), 2),
            50064 | 50065 => assert!(
                data.idle
                    .variations
                    .contains(&Some([0, if id == 50064 { 0 } else { 4 }]))
            ),
            _ => {}
        }
    }
    Ok(())
}
