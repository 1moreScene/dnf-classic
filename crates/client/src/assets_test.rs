/// 逐行校验左补图和原图边界，防止空帧或其它原始图块被误用。
#[test]
fn left_background_join() -> anyhow::Result<()> {
    use super::{Archive, Assets, BACKGROUND_LEFT, Image};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-maps-resources.json")?;
    let mut pack = Archive::new(
        std::io::Cursor::new(BACKGROUND_LEFT),
        &dnf_npk::FILENAME_KEY,
        Default::default(),
    )?;
    let mut joined = 0;
    for i in 0..pack.entries().len() {
        let path = pack.entries()[i].path.clone();
        let data = pack.read_entry(i)?;
        let image = Image::parse(&data)?;
        for n in 0..image.frames().len() {
            let side = Assets::background_left(&path, n as i32)?;
            if image.resolve(n)?.1.empty {
                assert!(side.is_none());
                continue;
            }
            let side = side.unwrap();
            let base = assets.sprite(&path, n as i32)?;
            assert_eq!(side.height, base.height);
            for y in 0..base.height {
                assert_eq!(side.pixels[(y + 1) * side.width - 1], base.pixels[y * base.width]);
            }
            joined += 1;
        }
    }
    assert!(joined > 0);
    Ok(())
}

/// 以实际原包的首行核对补图末行，复查同名路径未覆盖原图和其它帧。
#[test]
fn upper_background_join() -> anyhow::Result<()> {
    use super::{Archive, Assets, BACKGROUND_UPPER};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-maps-resources.json")?;
    let pack = Archive::new(
        std::io::Cursor::new(BACKGROUND_UPPER),
        &dnf_npk::FILENAME_KEY,
        Default::default(),
    )?;
    assert!(!pack.entries().is_empty());
    for entry in pack.entries() {
        let original = assets.sprite(&entry.path, 0)?;
        let top = Assets::background_upper(&entry.path, 0)?.unwrap();
        assert_eq!(top.width, original.width);
        assert_eq!(top.trim, [0; 2]);
        assert!(top.height > 0 && top.height < original.height);
        let last = &top.pixels[(top.height - 1) * top.width..];
        for (a, b) in last.iter().zip(original.pixels.iter()) {
            assert!(a == b || (a[3] == 0 && b[3] == 0), "{}", entry.path);
        }
        assert!(Assets::background_upper(&entry.path, 1)?.is_none());
        assert_eq!(assets.sprite(&entry.path, 0)?.pixels, original.pixels);
    }
    Ok(())
}

/// 生成记录更新不能中断换房，实际使用的文件、包和缺图声明仍然必须匹配。
#[test]
fn vilmark_manifest() -> anyhow::Result<()> {
    use serde_json::json;
    let read = |doc: &serde_json::Value| super::MountedManifest::read([0; 32], doc).map(|m| m.resources);
    let mut doc = json!({"schema_version":1,"files":[],"packages":[{"output":"objects.npk","sha256":"abc"}]});
    let expected = read(&doc)?;
    doc["scripts"]["audit"] = json!(2);
    doc["packages"][0]["source"] = json!("other path");
    assert_eq!(read(&doc)?, expected);
    for (path, value) in [
        ("/packages/0/sha256",json!("def")), ("/packages/0/output",json!("other.npk")),
        ("/schema_version",json!(2)), ("/files",json!([{"path":"file"}])),
    ] {
        let mut changed = doc.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert_ne!(read(&changed)?, expected);
    }
    doc["missing_ani_images"] = json!(["object.img"]);
    assert_ne!(read(&doc)?, expected);
    Ok(())
}

/// 连续使用同一查询缓冲区，已有前缀、混合分隔符及非 ASCII 路径须保持旧键语义。
#[test]
fn sprite_keys_match_normalization() {
    let mut key = String::new();
    for raw in [r"SpRite\MaP/中文.IMG", "sprite/a", "abc", "A\\B", "长路径/图块", ""] {
        let normalized = super::normalize(raw);
        let expected = if normalized.starts_with("sprite/") {
            normalized
        } else {
            format!("sprite/{normalized}")
        };
        super::Assets::sprite_key(&mut key, raw);
        assert_eq!(key, expected);
    }
}

use super::*;

/// 在选角预览先读装备图，再按场景挂载同名图。淘汰正文后也必须拒绝不同的摘要。
#[test]
fn cold_equipment_then_scene() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (path, manifest) in [
        ("sprite/item/weapon/swordman/sswd.img", "game-ui-resources.json"),
        ("sprite/item/fieldimage.img", "dungeon-monsters-resources.json"),
        ("sprite/character/mage/equipment/weapon/spear/mg_spear0301d.img", "dungeon-entry-resources.json"),
    ] {
        let frames = assets.sprite_count(path)?;
        assert!(assets.loaded_avatar_images.contains_key(path));
        if manifest != "game-ui-resources.json" {
            assets.images.remove(path);
        }
        let mut changed = PreparedManifest::read(&root, manifest)?;
        changed.additions.get_mut(path).unwrap().sha256[0] ^= 1;
        assert!(assets.install_manifest(changed).is_err());
        assets.mount(manifest)?;
        assert_eq!(assets.sprite_count(path)?, frames);
    }
    Ok(())
}

/// 头像复用只取决于外观。更换职业、转职或穿戴必须重新组合，轮换名册不能无限保留旧角色。
#[test]
fn portrait_motion_follows_appearance() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    let mut actor = dnf_protocol::Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: Vec::new(),
    };
    let base = assets.portrait_motion(&actor)?;
    actor.slot = 1;
    actor.name.push('乙');
    assert!(Arc::ptr_eq(&base, &assets.portrait_motion(&actor)?));
    actor.job = 1;
    assert_ne!(assets.portrait_motion(&actor)?.layers, base.layers);
    actor.job = 0;
    actor.growth = 17;
    let career = assets.portrait_motion(&actor)?;
    assert_eq!(career.career, Some((0, 1)));
    actor.appearance.push(dnf_protocol::Appearance {
        slot: 9,
        item: 27082,
        look: 0,
        attribute: 0,
        enchant: 0,
    });
    let equipped = assets.portrait_motion(&actor)?;
    assert_ne!(equipped.layers, career.layers);
    for n in 1..=dnf_protocol::nudp::PEER_COUNT {
        actor.appearance[0].enchant = n as u32;
        assets.portrait_motion(&actor)?;
        actor.appearance[0].enchant = 0;
        assert!(Arc::ptr_eq(&equipped, &assets.portrait_motion(&actor)?));
    }
    assert_eq!(assets.portraits.len(), dnf_protocol::nudp::PEER_COUNT);
    assert_eq!(Arc::strong_count(&base), 1);
    Ok(())
}

/// 1050、1052 的倒地装备第 4 帧缺少来源，缺图前后的帧仍使用各自的图集。
#[test]
fn hellparty_equipment_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-sealed-resources.json")?;
    for variant in ["braze", "overgrowth"] {
        let body = format!("monster/cosmofiend/animation_{variant}/down.ani");
        let path = format!("equipment/{body}");
        let varied = assets.varied_animation(&path, [0, 0], &body)?;
        let clip = assets.animation(&varied)?;
        let timing = assets.animation(&body)?;
        assert_eq!(clip.frames.len(), 8);
        for (i, frame) in clip.frames.iter().enumerate() {
            assert_eq!(frame.delay, timing.frames[i].delay);
            assert_eq!(frame.image.is_none(), i == 3);
            if let Some((name, index)) = &frame.image {
                assets.sprite(name, *index)?;
            }
        }
        assert!(assets.animation(&path)?.frames[3].image.is_some());
    }
    // 正常 IMG 没有挂载时继续报错，不能将遗漏的资源都当作空图。
    assert!(assets.sprite("interface/selectdungeonhell.img", 0).is_err());
    Ok(())
}

/// 按树木受击粒子实际选用的动画解码每一帧，覆盖空字符串之后的 PTL 引用。
#[test]
fn breakable_tree_particles() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-breakable-resources.json")?;
    for area in ["grakkarak", "lorien", "mirkwood", "sunderland"] {
        for index in 1..=2 {
            let path = format!(
                "passiveobject/mapobject/breakableobject/animation/actiontree/{area}/actiontreeparticle{index}.ani"
            );
            let clip = assets.animation(&path)?;
            let mut images = clip.frames.iter().filter_map(|frame| frame.image.as_ref()).peekable();
            assert!(images.peek().is_some(), "{path}");
            for (image, frame) in images {
                assets.sprite(image, *frame)?;
            }
        }
    }
    Ok(())
}

/// 入场后第一次绘制装备和消耗品时，不再装入新的物品词条表或重建装备规则。
#[test]
fn first_item_description_reuses_session_tables() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut assets)?;
    let mut font = crate::font::Font::new(assets.font()?)?;
    let rules = assets.equipment_rules()?;
    assert!(assets.price_table.get().is_some());
    let before = assets.localized_tables.borrow().len();
    for id in [27000, 1000] {
        let item = dnf_protocol::inventory::Item {
            id,
            ..Default::default()
        };
        crate::game_ui::render_item_info(&mut assets, &mut font, &item, 0, None, false)?;
        assert_eq!(assets.localized_tables.borrow().len(), before);
        assert!(Arc::ptr_eq(&rules, &assets.equipment_rules()?));
    }
    Ok(())
}

/// 穷举跨 64 位边界的源矩形，位图遮挡必须与逐像素 Alpha 判断相同。
#[test]
fn opacity_regions_match_source_pixels() {
    for mode in 0..3 {
        let sprite = Sprite {
            width: 193,
            height: 7,
            canvas: [193, 7],
            trim: [0; 2],
            pixels: Arc::new(
                (0..193 * 7)
                    .map(|i| {
                        [
                            37,
                            99,
                            171,
                            if mode == 0 {
                                255
                            } else if mode == 1 {
                                if i % 193 == 63 || i % 193 == 128 || i % 251 == 0 {
                                    128
                                } else {
                                    255
                                }
                            } else {
                                0
                            },
                        ]
                    })
                    .collect(),
            ),
            additive: Default::default(),
            raster: Default::default(),
        };
        assert_eq!(sprite.opaque(), mode == 0);
        for left in 0..193 {
            for right in left + 1..=193 {
                for top in 0..7 {
                    for bottom in top + 1..=7 {
                        let expected = (top..bottom).all(|y| {
                            sprite.pixels[y * 193 + left..y * 193 + right]
                                .iter()
                                .all(|p| p[3] == 255)
                        });
                        assert_eq!(
                            sprite.opaque_region([left, top, right - left, bottom - top]),
                            expected,
                            "{mode} {left} {right} {top} {bottom}"
                        );
                    }
                }
            }
        }
        assert!(sprite.raster.software.get().is_none());
        assert_eq!(sprite.raster().opaque, mode == 0);
    }
}

/// 离屏重复提交不能续用缓存。压缩正文和像素都被清理后，再入屏仍按原 NPK 解码。
#[test]
fn jungle_effect_cache_lifetime() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("dungeon-monster-objects-resources.json")?;
    let path = "sprite/monster/hunter/sonic.img";
    let key = (path.to_owned(), 0);
    assets.begin_frame();
    assert!(assets.sprite_if_visible(path, 0, |_, _| false)?.is_none());
    let geometry = assets.images[path].deferred[&0];
    assert!(!assets.sprites.contains_key(&key));
    assets.begin_frame();
    assert!(assets.sprite_if_visible(path, 0, |_, _| false)?.is_none());
    assert_eq!(assets.images[path].used_frame, 1);
    let expected = assets.sprite(path, 0)?;
    assert_eq!(geometry, (expected.trim, [expected.width, expected.height]));
    assert!(!expected.pixels.is_empty() && assets.images[path].deferred.is_empty());
    let mut current = expected.clone();
    current.pixels = Arc::new(Vec::with_capacity(16 * 1024 * 1024 / 4 + 1));
    assets.sprites.insert(("pressure".into(), 0), CachedSprite {sprite: current, used_frame: 64});
    assets.images.insert("pressure".into(), CachedImage {
        raw: Vec::with_capacity(8 * 1024 * 1024 + 1),
        used_frame: 64,
        deferred: BTreeMap::new(),
    });
    assets.sprite_frame = 64;
    assert!(assets.sprite_if_visible(path, 0, |_, _| false)?.is_none());
    assert_eq!(assets.images[path].used_frame, 2);
    assert_eq!(assets.sprites[&key].used_frame, 2);
    assets.finish_frame();
    assert!(!assets.sprites.contains_key(&key) && !assets.images.contains_key(path));
    let actual = assets.sprite(path, 0)?;
    assert!(actual.pixels == expected.pixels);
    assert!(!Arc::ptr_eq(&actual.pixels, &expected.pixels));
    Ok(())
}

/// 压缩正文回收后必须能从已校验的原条目恢复完全相同的像素与几何。
#[test]
fn evicted_images_reload_original_pixels() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let path = assets
        .image_sources
        .keys()
        .next()
        .context("UI image missing")?
        .clone();
    let expected = assets.sprite(&path, 0)?;
    assets.images.insert(
        "cache-pressure".into(),
        CachedImage {
            raw: vec![0; 9 * 1024 * 1024],
            used_frame: 63,
            deferred: BTreeMap::new(),
        },
    );
    assets.sprite_frame = 64;
    assets.finish_frame();
    assert!(!assets.images.contains_key(&path));
    assets.sprites.clear();
    let actual = assets.sprite(&path, 0)?;
    assert_eq!(actual.width, expected.width);
    assert_eq!(actual.height, expected.height);
    assert_eq!(actual.canvas, expected.canvas);
    assert_eq!(actual.trim, expected.trim);
    assert!(actual.pixels == expected.pixels);
    Ok(())
}
