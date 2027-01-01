use super::*;
use crate::{
    audio::{Command, Group},
    canvas::Canvas,
    font::Font,
    game_ui::{CNRDChatting, MessageBalloon},
};
use dnf_protocol::{
    Appearance, Frame,
    chat::{CHAT, Channel, ChatCommand},
};
use dnf_pvf::ui::Document;

/// 真实命令 17 → 频道 12，不依赖输入法、网络延时和聊天页签。
fn echo(who: &Character, text: &str, channel: Channel) -> Result<String> {
    let body = channel.command(1, text)?;
    let command = ChatCommand::parse(&body)?;
    assert_eq!(command.text, text);
    let frame = Frame {
        kind: 0,
        opcode: CHAT,
        body: command.notification(who.slot),
    };
    let mut chat = CNRDChatting::default();
    let notice = chat
        .receive(&frame, &[(who.slot, who.clone())].into(), 1, &mut crate::audio::SceneAudio::default())
        .unwrap();
    assert_eq!(notice.actor_id, who.slot);
    assert_eq!(notice.text, text);
    Ok(notice.text.clone())
}

/// 全称号逐触发词走频道回显、装备门、声音交付、底图与内容 ANI、过期和重复发言。
#[test]
fn equipment_title_chat_emoticons() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let rows = EmoticonTypeTags::load(&assets.pvf)?;
    let mut who = Character {
        slot: 19,
        name: "队员".into(),
        job: 0,
        level: 60,
        growth: 0,
        pvp_grade: 0,
        appearance: vec![Appearance {
            item: 26001,
            slot: 10,
            attribute: 0,
            enchant: 0,
            look: 0,
        }],
    };
    let mut audio = SceneAudio::default();
    let mut count = 0;
    let mut canvas = Canvas::desktop()?;
    for (&id, item) in &assets.equipment()?.0 {
        let Some(n) = item.chat_emoticon_index().filter(|_| item.slot == 10) else {
            continue;
        };
        let row = &rows.entries[n as usize];
        who.appearance[0].item = id;
        for (k, text) in row.tags.iter().enumerate() {
            assert!(text.chars().all(|ch| font.accepts_input(ch)), "{text}");
            let channel = if k == 0 {
                Channel::Nearby
            } else {
                Channel::Party
            };
            let message = echo(&who, text, channel)?;
            let mut balloon = MessageBalloon::default();
            balloon.show_chat(&mut assets, &mut audio, &who, &message)?;
            assert_eq!(
                audio.drain(),
                [Command::Play {
                    tag: row.sound.clone(),
                    group: Group::Interface,
                    x: None
                }],
                "{id} {text}"
            );
            for age in [0, 199, 200, 2999, 3000, 3279, 3280] {
                balloon.update(37 + age);
                let mut scene = Scene::from_document(
                    "title",
                    Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                scene.enable_wide_preview();
                balloon.draw_with_reserve(
                    &mut scene,
                    &mut assets,
                    &mut font,
                    who.slot,
                    [290, 252],
                    30,
                )?;
                let visual = !row.animation.is_empty() && age < 3280;
                assert_eq!(scene.find("balloon:19:text:0").is_ok(), age < 3000);
                assert_eq!(scene.find("emoticon:19:balloon").is_ok(), visual);
                let content = scene.find("emoticon:19:content");
                assert_eq!(content.is_ok(), visual && age >= 200);
                if let Ok(control) = content {
                    assert_eq!(scene.state(control)?.position, [290, 252]);
                    assert_eq!(
                        scene.players[control.index()].as_ref().unwrap().clip.frames[0].image,
                        assets.animation(&row.animation)?.frames[0].image
                    );
                }
                canvas.begin_frame();
                canvas.clear(0x112233);
                scene.render(&mut assets, &mut font, &mut canvas)?;
                canvas.finish_frame();
                assert!(audio.drain().is_empty());
            }
            count += 1;
        }
    }
    assert_eq!(count, 24);
    assert_eq!(assets.game_animation(BALLOON)?.frames[3].delay_ms, 10000);
    assert_eq!(Emoticon::find(&rows, "서현"), Some(31));
    assert_eq!(Emoticon::find(&rows, "서현!!"), None);
    let mut balloon = MessageBalloon::default();
    for (id, text) in [
        (26001, "서현"),
        (26212, "/수영"),
        (26212, "闲聊"),
        (26212, "시작/서현"),
    ] {
        who.appearance[0].item = id;
        balloon.show_chat(&mut assets, &mut audio, &who, text)?;
        assert!(audio.drain().is_empty());
    }
    who.appearance.clear();
    balloon.show_chat(&mut assets, &mut audio, &who, "/서현")?;
    assert!(audio.drain().is_empty());
    Ok(())
}

/// 遍历背包图标入口，原包越界的帧必须使用图像管理器的同一缺图帧。
#[test]
fn equipment_title_icons() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("item-info-resources.json")?;
    let mut scene = Scene::from_document(
        "titles",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.enable_wide_preview();
    let catalog = assets.equipment()?;
    let mut count = 0;
    for (&item, equ) in &catalog.0 {
        if equ.slot != 10 {
            continue;
        }
        let key = format!("title-icon-{item}");
        let pos = [25 + 26 * (count % 22), 30 + 26 * (count / 22)];
        crate::game_ui::item_inventory::item_icon(&mut scene, &mut assets, &key, item, pos)?;
        let id = scene.find(&key)?;
        let dnf_pvf::ui::Parameters::Image(image) = &scene.specs[id.index()] else {
            panic!()
        };
        let icon = catalog.icon(item)?;
        let expected = if item == 26495 {
            ("interface/base.img".to_owned(), 91)
        } else {
            (normalize(&icon.path), icon.frame)
        };
        assert_eq!(
            (normalize(&image.sprite.path), image.sprite.frame),
            expected
        );
        count += 1;
    }
    assert_eq!(count, 201);
    let mut font = Font::new(assets.font()?)?;
    scene.render(&mut assets, &mut font, &mut Canvas::desktop()?)?;
    Ok(())
}

/// 城镇角色换上第 31 组称号，使用真实回送和场景重排检查气球、头顶、表情分别消失。
#[cfg(not(mobile_platform))]
#[test]
fn equipment_title_town_chat() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for pack in [
        "character",
        "appearance",
        "job",
        "town",
        "town-player",
        "town-object",
        "town-area",
        "option",
        "ui",
    ] {
        assets.mount(&format!("{pack}-resources.json"))?;
    }
    crate::town::mobile::configure_desktop();
    let mut canvas = Canvas::desktop()?;
    let mut font = Font::new(assets.font()?)?;
    let mut town = crate::town::TownScene::enter(
        &mut assets,
        dnf_protocol::town::AreaState {
            actor_id: 1,
            town: 1,
            area: 0,
            position: [785, 158],
            direction: 5,
        },
    )?;
    let mut who = Character {
        slot: 1,
        name: "剑士".into(),
        job: 0,
        level: 60,
        growth: 0,
        pvp_grade: 0,
        appearance: dnf_protocol::default_appearance(0)?,
    };
    who.appearance.retain(|entry| entry.slot != 10);
    who.appearance.push(Appearance {
        slot: 10,
        item: 26212,
        attribute: 0,
        enchant: 0,
        look: 0,
    });
    town.prepare_player(&mut assets, &who)?;
    let mut audio = SceneAudio::default();
    let message = echo(&who, "서현", Channel::Nearby)?;
    let mut prior = None;
    let mut time = 0;
    for (now, name) in [
        (0, "town"),
        (500, "start"),
        (850, "emoticon"),
        (3500, "ending"),
        (3780, "restored"),
    ] {
        if now == 500 {
            town.balloon
                .show_chat(&mut assets, &mut audio, &who, &message)?;
        }
        town.balloon.update(now);
        let mut scene = town.scene_with_character(&mut assets, &mut font, &who)?;
        if let Some(old) = &prior {
            scene.inherit_animations(old)?;
        }
        scene.advance(now - time);
        time = now;
        let main = scene.find("town-player-title-26212")?;
        assert!(scene.state(main)?.visible);
        assert_eq!(
            scene.find("balloon:1:text:0").is_ok(),
            (500..3500).contains(&now)
        );
        assert_eq!(
            scene.find("emoticon:1:balloon").is_ok(),
            (500..3780).contains(&now)
        );
        assert_eq!(
            scene.find("emoticon:1:content").is_ok(),
            (700..3780).contains(&now)
        );
        canvas.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut canvas)?;
        canvas.finish_frame();
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        assert!(full.pixels == canvas.pixels, "{name}");
        if let Some(dir) = std::env::var_os("DNF_TITLE_FRAMES") {
            std::fs::create_dir_all(&dir)?;
            canvas.save(&std::path::Path::new(&dir).join(format!("{name}.png")))?;
        }
        prior = Some(scene);
    }
    assert_eq!(audio.drain().len(), 1);
    Ok(())
}
