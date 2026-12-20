//! 与 tests/test_monster_height.py 的隔离原指令共享首帧测量结果。
use super::super::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct Sample {
    index: u16,
    body: String,
    top: i32,
    width: i32,
}

/// 通过完整 MOB 构造入口检查 ANI、ACT、派生覆盖与状态同步。高度和受击框分开验证。
#[test]
fn monster_height() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let resources = MonsterResources::load(&pvf)?;
    let tables = MonsterTables::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    let samples: Vec<Sample> = serde_json::from_str(include_str!(
        "../../../../../../docs/resources/evidence/monster-height.json"
    ))?;
    for sample in samples {
        let id = sample.index;
        let (_, mob) = Doc::load(&pvf, &paths, id)?;
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 10001,
            monster_index: id,
            monster_level: mob.field("[level]")?.integer(0)?.try_into()?,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        };
        let template = Arc::new(
            Template::load(
                &pvf,
                &paths,
                &info,
                &tables,
                &resources,
                Origin::Map(MonsterDifficulty::without_dungeon(), 0),
            )
            .with_context(|| format!("MOB {id}"))?,
        );
        let mut m = Monster::spawn(template.clone(), info.clone(), [100, 100, 0], true, 0)?;
        assert_eq!(m.idle_body(), sample.body, "{id}");
        assert_eq!(template.body.size.height, sample.top, "{id}");
        assert_eq!(m.idle_half_width(), Some(sample.width / 2), "{id}");
        match id {
            1 | 2 | 263 | 61700 => {
                for (i, state) in [
                    State::Moving,
                    State::Knockback(0),
                    State::Held,
                    State::Damage,
                    State::Sitting,
                    State::Waiting,
                    State::Down,
                ]
                .into_iter()
                .enumerate()
                {
                    m.switch(state, i as i32 * 100)?;
                    assert_eq!(m.hit_height(), sample.top, "{id} {state:?}");
                    assert_eq!(m.idle_half_width(), Some(sample.width / 2));
                }
            }
            3002 => assert_eq!(m.hit_height(), 200),
            60012 => {
                assert_eq!(m.hit_height(), 104);
                m.apply_summon_height();
                assert_eq!(m.hit_height(), 65);
            }
            50064 => {
                let mut other = Monster::spawn(template, info, [200, 100, 0], true, 0)?;
                for (dt, hits, expected, code) in [
                    (7400, 0, 105, 0x18),
                    (3001, 0, 125, 0x18),
                    (3001, 0, 125, 0x19),
                    (3001, 4, 105, 0x1a),
                    (3001, 4, 105, 0x1a),
                ] {
                    for _ in 0..hits {
                        m.guard_contact();
                    }
                    m.advance_guard_height(dt, true);
                    let updates = m.take_guard_states().collect::<Vec<_>>();
                    assert_eq!(updates.len(), 1);
                    assert_eq!(updates[0].state, code);
                    assert!(other.apply_guard_state(code));
                    assert_eq!(m.hit_height(), expected);
                    assert_eq!(other.hit_height(), expected);
                    assert_eq!(other.take_guard_states().count(), 0);
                }
            }
            711 | 50065..=50068 | 60109 => {
                let (deadline, expected) = if id == 711 { (20, 137) } else { (7400, 115) };
                m.advance_guard_height(deadline - 1, true);
                assert_eq!(m.hit_height(), sample.top);
                m.advance_guard_height(1, true);
                assert_eq!(m.hit_height(), expected);
                m.advance_guard_height(deadline, true);
                assert_eq!(m.hit_height(), expected);
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}
