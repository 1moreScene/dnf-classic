/// 按真实 IMG 和字体绘制五行、四席、十张牌及空牌，再核对右上角权限窗口。
#[test]
fn apc_tower_result_frames() -> Result<()> {
    use crate::{canvas::Canvas, scene::Scene};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    for manifest in crate::dungeon::combat::COMBAT_RESOURCES {
        assets.mount(manifest)?;
    }
    assets.mount("dungeon-maps-resources.json")?;
    assets.mount("dungeon-tower.json")?;
    let mut font = Font::new(assets.font()?)?;
    let who = dnf_protocol::Character {
        slot: 0,
        name: "冒险家".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut ranking = TowerRanking {
        floor: 45,
        milliseconds: 712345,
        rank: 1,
        new_best: true,
        ..Default::default()
    };
    for (i, r) in ranking.top.iter_mut().enumerate() {
        r.floor = 45 - i as u16;
        r.rank = i as u32 + 1;
        r.milliseconds = 712345;
        r.members[0].0 = who.name.clone();
    }
    ranking.best = Some(ranking.top[0].clone());
    let mut w = TowerWindow::new(ranking);
    w.rights(1);
    assert!(w.actions.rights.is_none());
    for stage in 0..3 {
        let mut scene = Scene::from_document(
            "tower",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        let mut panel = Panel {
            scene: &mut scene,
            assets: &mut assets,
            opacity: 255,
        };
        if stage == 1 {
            let mut rewards = TowerRewards {
                experience: 1_100_000,
                ..Default::default()
            };
            for seat in &mut rewards.seats {
                *seat = vec![(0, 12345); 10];
                seat[4] = (u32::MAX, 0);
            }
            w.reward(rewards);
        }
        if stage == 2 {
            w.rights(0);
            assert_eq!(w.actions.rights, Some(false));
            panel.eplp(&w.actions, true)?;
        } else {
            panel.tower(&w, &mut font, [Some(&who); 4], 1)?;
        }
        let mut canvas = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_TOWER_FRAMES") {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("tower-{stage}.png")))?;
        }
    }
    Ok(())
}
