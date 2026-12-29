//! 只共享一次角色装配内不可变的 CHR、LAY。逐个独立读取与成组读取应生成相同的有序图层。
use super::*;

/// 男女枪等待与普攻、女枪觉醒的两套动作，同时校验挂载、图层顺序、身体及武器层位置。
#[test]
fn at_launcher_actor_script_batch() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "character",
        "appearance",
        "job",
        "character-action",
        "gunner-skill",
        "gunner-launcher",
        "at_launcher",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    for job in [5, 2] {
        let character = Character {
            slot: 0,
            name: String::new(),
            job,
            growth: 0x12,
            level: 60,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(job)?,
        };
        let mut src = AppearanceScripts::load(&assets, &character)?;
        let mut motions = vec![("[waiting motion]", None), ("[attack motion]", Some(0))];
        if job == 5 {
            motions.extend([("[etc motion]", Some(64)), ("[etc motion]", Some(65))]);
        }
        let mut count = None;
        for (tag, index) in motions {
            let one = AppearanceMotion::load_runtime_at(&mut assets, &character, tag, index)?;
            let group = src.motion(&mut assets, &character, tag, index)?;
            assert_eq!(one.layers, group.layers);
            assert_eq!(one.body_layer, group.body_layer);
            assert_eq!(one.weapon_layers, group.weapon_layers);
            assert_eq!(one.priorities, group.priorities);
            assert_eq!(one.timing_path, group.timing_path);
            assert_eq!(one.caption_height, group.caption_height);
            assert!(!src.layers.is_empty());
            assert_eq!(*count.get_or_insert(src.layers.len()), src.layers.len());
        }
    }
    Ok(())
}
