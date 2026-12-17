//! 原始音频、实际 UI 输入和混音时间线的离线回归。
use super::*;
use anyhow::Context;
use crate::{
    assets::Assets,
    canvas::Canvas,
    font::Font,
    scene::{Action, EventKind, Scene},
    tabs::Tab,
};
use dnf_pvf::ui::{
    Control, Document, Parameters,
    parameters::{Button, Scroll, SpriteRef},
};

/// 所有资源均来自当前工作区已验证的客户端目录。
fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"))
}

/// 地图环境音以采样点而非字节计长。原表第十项未声明，保留其概率且不重抽。
#[test]
fn dungeon_ambient() -> Result<()> {
    let pcm = database::Pcm::Signed16(Arc::from([0, 128, 255, 255, 0, 0, 1, 0, 255, 127]));
    assert_eq!(pcm.len(), 5);
    for (i, n) in [-32768., -1., 0., 1., 32767.].into_iter().enumerate() {
        assert_eq!(pcm.sample(i), n / 32768.);
    }
    let mut audio = AudioProcessor::open(root())?;
    audio.play("ICEPALACE_AMB", Group::Map(0), None)?;
    assert!(matches!(audio.voices[0].pcm, database::Pcm::Signed16(_)));
    audio.stop(Group::Map(0));
    let mut seed = 0;
    while AudioRandom(seed).next() % 100 < 90 {
        seed += 1;
    }
    audio.random = AudioRandom(seed);
    audio.play("R_HORROR_AMB", Group::Map(0), None)?;
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    audio.random = AudioRandom(0);
    audio.play("R_HORROR_AMB", Group::Map(0), None)?;
    assert_eq!(audio.voices.len(), 1);
    Ok(())
}

/// 用同一套构建和绘制路径核对三条引导、自然播完与正文滚动。
#[test]
fn review_dialog() -> Result<()> {
    let mut assets = Assets::open(root())?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    let mut mixer = AudioProcessor::open(root())?;
    let group = Group::Object(0xffff, 5);
    for (town, level, id) in [(2, 1, 19), (4, 30, 21), (4, 31, 22)] {
        let mut ui = crate::game_ui::GameUi::default();
        assert!(ui.open_gate_tutorial(&mut assets, town, level, 0)?);
        let mut scene = Scene::from_document(
            "dialog",
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        let dialog = ui.npc_dialog.as_ref().unwrap();
        assert_eq!(dialog.tutorial, id);
        let duration = (dialog.message.encode_utf16().count() as u64 * 30).clamp(400, 80000);
        dialog.build(
            &mut scene,
            &mut assets,
            &mut font,
            ui.manager.visible().next().unwrap(),
        )?;
        let fonts = assets.dialog_fonts()?;
        assert_eq!(fonts.title.height, 14);
        assert_eq!(fonts.body.height, fonts.title.height + 3);
        for name in ["npc-dialog:title", "npc-dialog:body"] {
            let Parameters::Text(style) = scene.parameters(scene.find(name)?)? else {
                panic!("missing dialog text")
            };
            assert_eq!(style.rgba, [230, 200, 155, 255]);
        }
        // 继续图标上缘有透明留白，按实际不透明像素检查长对话末两行是否被遮挡。
        let body = scene.find("npc-dialog:body")?;
        let Parameters::Text(style) = scene.parameters(body)? else {
            unreachable!()
        };
        let mut text = Canvas::new(640, 480)?;
        let [x, y] = scene.state(body)?.position;
        fonts
            .body
            .draw_scrolling(&mut text, &dialog.message, [x, y], *style, 3)?;
        let [ax, ay] = scene.state(scene.find("npc-dialog:arrow")?)?.position;
        let icon = assets.sprite("Interface/NPC_Dialog_UI.img", 16)?;
        let left = (ax + icon.trim[0]) as usize;
        let top = (ay + icon.trim[1]) as usize;
        for row in top..top + icon.height {
            let start = row * text.width + left;
            for (col, pixel) in text.pixels[start..start + icon.width].iter().enumerate() {
                assert!(
                    *pixel == 0 || icon.pixels[(row - top) * icon.width + col][3] == 0,
                    "tutorial {id} overlaps arrow at ({}, {row})",
                    left + col
                );
            }
        }
        ui.update_dialog(&mut scene, &mut font)?;
        scene.advance(duration - 1);
        ui.update_dialog(&mut scene, &mut font)?;
        assert_eq!(scene.audio.commands.len(), 1);
        mixer.apply(scene.audio.drain().pop().unwrap())?;
        mixer.apply(Command::StopObjects)?;
        mixer.set_scene(&["M_GATE_NEW".into()], 0)?;
        mixer.set_scene(&[], 0)?;
        let len = mixer.voices[0].pcm.len();
        let first = samples(&mut mixer, len)?;
        assert!(first.iter().any(|s| s[0] != 0.));
        assert_eq!(first, samples(&mut mixer, len)?);
        scene.advance(1);
        ui.update_dialog(&mut scene, &mut font)?;
        ui.update_dialog(&mut scene, &mut font)?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        assert_eq!(
            scene.audio.commands,
            [
                Command::Stop(group),
                Command::Play {
                    tag: "LETTER_FADE_IN_01".into(),
                    group: Group::Interface,
                    x: None
                }
            ]
        );
        for command in scene.audio.drain() {
            mixer.apply(command)?;
        }
        assert!(mixer.pending.is_empty());
        let len = mixer.voices[0].pcm.len();
        assert!(samples(&mut mixer, len)?.iter().any(|s| s[0] != 0.));
        assert!(mixer.voices.is_empty() && mixer.pending.is_empty());
    }
    let style = dnf_pvf::ui::TextStyle {
        width: 400,
        alignment: 0,
        bold: false,
        outline: false,
        string_id: 0,
        line_limit: 5,
        rgba: [255; 4],
    };
    let mut visible = Canvas::new(400, 100)?;
    let mut overflow = Canvas::new(400, 100)?;
    let font = &mut assets.dialog_fonts()?.body;
    font.draw_scrolling(&mut visible, "二\n三\n四\n五\n六", [0, 0], style, 3)?;
    font.draw_scrolling(
        &mut overflow,
        "一\r\n二\n三\n四\n五\n六\n",
        [0, 0],
        style,
        3,
    )?;
    assert!(visible.pixels == overflow.pixels);
    for row in visible.pixels.as_chunks::<{ 400 * 20 }>().0 {
        assert!(row.iter().any(|p| *p != row[0]));
    }
    Ok(())
}

/// 在 32 槽全满、存在空洞和横坐标相同的情况下验证有符号比较与稳定槽序。
#[test]
fn review_slots() -> Result<()> {
    let mut mixer = AudioProcessor::open(root())?;
    for slot in 0..CHANNELS {
        let x = match slot {
            2 => -500,
            6 | 18 => 100,
            _ => 0,
        };
        mixer.play("CLICK_BUTTON2", Group::Map(slot), Some(x))?;
    }
    mixer.play("CLICK_BUTTON2", Group::Interface, Some(101))?;
    assert!(
        mixer
            .voices
            .iter()
            .all(|v| v.request.group != Group::Interface)
    );
    mixer.play("CLICK_BUTTON2", Group::Interface, Some(-100))?;
    assert_eq!(mixer.voices[18].request.group, Group::Interface);
    assert_eq!(mixer.voices[18].base, -250);
    let [l, r] = mixer.voices[18].gains(0);
    assert_eq!(l, 242. / 255.);
    assert!(r < l);
    mixer.stop(Group::Map(2));
    mixer.play("CLICK_BUTTON2", Group::Map(64), Some(500))?;
    assert_eq!(mixer.voices[2].request.group, Group::Map(64));
    assert!(mixer.voices.iter().enumerate().all(|(i, v)| i == v.slot));
    mixer.apply(Command::Volume(Volume {
        effects: 70,
        music: 100,
    }))?;
    assert_eq!(mixer.voices[18].base, -3300);
    Ok(())
}

/// 导出起播基值和移动后的原始设备参数，供 Python 分段执行 EXE 指令比对。
#[test]
fn review_spatial_levels() {
    let mut rows = Vec::new();
    for initial in [-4100, -101, 0, 75, 333, 900] {
        for current in [-1700, -334, -100, -1, 0, 1, 99, 333, 500, 4020] {
            for (volume, adjust) in [(100, 0), (70, -123), (60, 5000)] {
                let base = effect_base(volume, adjust, initial, 2.5);
                let (value, pan) = spatial_levels(base, current);
                rows.push((initial, current, volume, adjust, base, value, pan));
            }
        }
    }
    println!("spatial_levels={}", serde_json::to_string(&rows).unwrap());
}

/// 原运行库的高 15 位限制实际影响艾尔文防线的河流位置和笑声间隔。
#[test]
fn review_ambient() -> Result<()> {
    let mut random = AudioRandom(1);
    assert_eq!(
        [random.next(), random.next(), random.next()],
        [41, 18467, 6334]
    );
    let mut mixer = AudioProcessor::open(root())?;
    mixer.random = AudioRandom(1);
    for _ in 0..128 {
        mixer.play("RIVER_LOOP", Group::Map(1), None)?;
        let x = mixer.voices[0].x.unwrap();
        assert!((0.0..=32.768).contains(&x));
        mixer.stop(Group::Map(1));
        let tag = &mixer.tags["LAUGH"];
        assert!(mixer.random.vary(tag.loop_delay, tag.loop_range) <= 27767);
    }
    mixer.play("RIVER_LOOP", Group::Object(1, 0), Some(500))?;
    assert_eq!(mixer.voices[0].x, Some(500.));
    Ok(())
}

/// 限次的父标签每次重新分派子项，曲目别名则要保留原流的解码位置。
#[test]
fn review_parent_and_music() -> Result<()> {
    let mut mixer = AudioProcessor::open(root())?;
    let mut alias = mixer.tags["M_GATE_NEW"].clone();
    let Kind::Music(data) = &alias.kind else {
        unreachable!()
    };
    alias = Arc::new(Tag {
        kind: Kind::Music(data.clone()),
        volume_adjust: 0,
        volume_range: 0,
        _priority: 0,
        loop_delay: 0,
        loop_range: 0,
        loop_times: 0,
    });
    mixer.tags.insert("alias".into(), alias);
    mixer.set_scene(&["M_GATE_NEW".into()], 20)?;
    samples(&mut mixer, 119)?;
    let pos = mixer.music.as_ref().unwrap().index;
    assert_ne!(pos, 0);
    mixer.set_scene(&["alias".into()], 25)?;
    assert_eq!(mixer.music.as_ref().unwrap().index, pos);
    assert!(mixer.set_scene(&["unmounted".into()], 0).is_err());
    assert_eq!(mixer.listener, 25);
    mixer.set_scene(&[], 0)?;
    let parent = Arc::get_mut(mixer.tags.get_mut("R_CRICKET_LOOP").unwrap()).unwrap();
    parent.loop_delay = 0;
    parent.loop_range = 0;
    parent.loop_times = 2;
    let Kind::Random(items) = &mut parent.kind else {
        unreachable!()
    };
    items.truncate(1);
    items[0].prob = 100;
    mixer.play("R_CRICKET_LOOP", Group::Map(0), None)?;
    let len = mixer.voices[0].pcm.len();
    samples(&mut mixer, 2 * len)?;
    assert!(mixer.voices.is_empty() && mixer.pending.is_empty());
    Ok(())
}

/// Python 隔离执行原音量函数，按档位比较实际传给 FSOUND 的整数。
#[test]
fn volume_steps() {
    let levels: Vec<_> = (0..=100)
        .map(|v| {
            Volume {
                effects: v,
                music: v,
            }
            .levels()
        })
        .collect();
    println!("audio_levels={}", serde_json::to_string(&levels).unwrap());
    assert_eq!(levels[0], [0, 0]);
    assert_eq!(levels[100], [255, 216]);
}

/// 以正常输出相同的浮点立体声采样。
fn samples(audio: &mut AudioProcessor, n: usize) -> Result<Vec<[f32; 2]>> {
    let mut data = vec![[0.; 2]; n];
    audio.mix(&mut data)?;
    assert!(
        data.iter()
            .flatten()
            .all(|x| x.is_finite() && x.abs() <= 1.)
    );
    Ok(data)
}

/// 依照重封清单逐个解码失败提示和职业语音，含随机组。
#[test]
fn use_feedback_audio() -> Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join("use-feedback-audio.json"))?)?;
    let mut audio = AudioProcessor::open(root())?;
    for tag in serde_json::from_value::<Vec<String>>(manifest["roots"].clone())? {
        audio.play(&tag, Group::Interface, None)?;
        let pcm = samples(&mut audio, RATE as usize)?;
        assert!(pcm.iter().flatten().any(|s| s.abs() > 0.001), "{tag}");
        audio.stop(Group::Interface);
    }
    Ok(())
}

/// 物品拾取和换位按场景实际命令播放，逐个验证已声明的 EQU、STK 声音能解码并混音。
#[test]
fn item_move_audio() -> Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join("item-drag-audio.json"))?)?;
    let roots: Vec<String> = serde_json::from_value(manifest["roots"].clone())?;
    assert!(roots.iter().any(|name| name == "SQUARESWD_TOUCH"));
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    for tag in roots {
        scene.play(&tag);
        audio.apply(scene.drain().pop().unwrap())?;
        assert_eq!(audio.voices.len(), 1, "{tag}");
        let len = audio.voices[0].pcm.len();
        assert!(samples(&mut audio, len + 1)?.iter().any(|s| s[0] != 0.), "{tag}");
        assert!(audio.voices.is_empty(), "{tag}");
    }
    Ok(())
}

/// 组队与选图各阶段的声音通过实际清单和混音器，各自必须产生非静音的立体声。
#[test]
fn dungeon_selection_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    for tag in [
        "COMMAND_SHOW",
        "COMMAND_SELECT",
        "PARTY_JOIN",
        "PARTY_LEAVE",
        "SP_GET",
        "STAMINA_RECOVER",
        "MAP_COUNTDOWN",
        "MAP_SELECT",
        "CLICK_BUTTON2",
        "MAP_DISAPPEAR",
    ] {
        scene.play(tag);
        audio.apply(scene.drain().pop().unwrap())?;
        assert_eq!(audio.voices.len(), 1, "{tag}");
        let len = audio.voices[0].pcm.len();
        let data = samples(&mut audio, len + 1)?;
        assert!(data.iter().any(|[l, r]| l == r && l.abs() > 0.01), "{tag}");
        assert!(audio.voices.is_empty(), "{tag}");
    }
    Ok(())
}

/// 对战斗清单的每个入口执行实际对象组播放和混音，组内可包含多条样本或延迟请求。
#[test]
fn combat_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    audio.random = AudioRandom(1);
    let owner = Group::Object(1, -1);
    for name in ["combat-audio.json", "equipment-weapon-audio.json"] {
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root().join(name))?)?;
        let tags: Vec<String> = serde_json::from_value(manifest["roots"].clone())?;
        assert!(!tags.is_empty());
        for tag in tags {
            audio.play(&tag, owner, None)?;
            let data = samples(&mut audio, RATE as usize)?;
            assert!(data.iter().flatten().any(|v| v.abs() > 0.001), "{tag}");
            audio.stop(owner);
        }
    }
    Ok(())
}

/// 标准控件触发音和背景流可以同时存在，静音音乐期间保留原流位置。
#[test]
fn independent_volume_and_continuity() -> Result<()> {
    let mut a = AudioProcessor::open(root())?;
    let mut b = AudioProcessor::open(root())?;
    let select = ["M_CHARACTER_SELECT".to_string()];
    a.set_scene(&select, 0)?;
    b.set_scene(&select, 0)?;
    let first = samples(&mut a, 88200)?;
    assert!(first[..44100].iter().flatten().all(|s| *s == 0.));
    assert!(first.iter().flatten().any(|s| s.abs() > 0.01));
    assert_eq!(first, samples(&mut b, 88200)?);
    a.apply(Command::Volume(Volume {
        music: 30,
        effects: 100,
    }))?;
    assert_eq!(samples(&mut a, 1024)?, vec![[0.; 2]; 1024]);
    a.play("CLICK_BUTTON2", Group::Interface, None)?;
    let click = samples(&mut a, 44100)?;
    assert!(click.iter().any(|[l, r]| l == r && l.abs() > 0.01));
    a.apply(Command::Volume(Volume {
        music: 100,
        effects: 0,
    }))?;
    a.play("CLICK_BUTTON2", Group::Interface, None)?;
    a.play("M_CHARACTER_SELECT", Group::Interface, None)?;
    a.set_scene(&select, 40)?;
    assert_eq!(samples(&mut a, 12000)?, samples(&mut b, 12000)?);
    a.set_scene(&["M_GATE_NEW".into()], 0)?;
    assert_ne!(samples(&mut a, 44100)?, samples(&mut b, 44100)?);
    a.set_scene(&[], 0)?;
    assert!(a.music.is_none());
    Ok(())
}

/// 使用真实流读到尾部，再检查下一块能否从同一首音乐的开头继续。
#[test]
fn music_eof() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    audio.set_scene(&["M_GATE_NEW".into()], 0)?;
    let head = samples(&mut audio, RATE as usize * 2)?;
    let music = audio.music.as_mut().unwrap();
    while music.reader.read_dec_packet_itl()?.is_some() {}
    music.index = music.packet.len();
    assert_eq!(samples(&mut audio, head.len())?, head);
    Ok(())
}

/// 每首 Ogg 独立解码两秒，覆盖选角曲开头的静音。
#[test]
fn mounted_music_and_effects() -> Result<()> {
    let mut a = AudioProcessor::open(root())?;
    for (id, tag) in a.tags.clone() {
        match &tag.kind {
            Kind::Music(_) => {
                a.set_scene(std::slice::from_ref(&id), 0)?;
                let data = samples(&mut a, 2 * RATE as usize)?;
                assert!(data.iter().flatten().any(|s| s.abs() > 0.00001), "{id}");
            }
            Kind::Effect(pcm) | Kind::Ambient(pcm, ..) => {
                assert!((0..pcm.len()).any(|i| pcm.sample(i) != 0.), "{id}")
            }
            _ => {}
        }
    }
    assert!(a.play("missing", Group::Interface, None).is_err());
    Ok(())
}

/// 对象组必须跨样本尾和延迟队列可靠取消，另一个对象和 UI 不受影响。
#[test]
fn loops_groups_and_overlap() -> Result<()> {
    let mut a = AudioProcessor::open(root())?;
    let owner = Group::Object(1, 1);
    let other = Group::Object(2, 1);
    a.play("WALK_STONE_LOOP", owner, None)?;
    let len = a.voices[0].pcm.len();
    let first = samples(&mut a, len)?;
    assert_eq!(first, samples(&mut a, len)?);
    a.play("G_WALK_FLOOR_LOOP", other, None)?;
    assert!(a.pending.iter().any(|(_, r)| r.group == other));
    a.stop(other);
    assert!(!a.pending.iter().any(|(_, r)| r.group == other));
    a.play("CLICK_BUTTON2", Group::Interface, None)?;
    a.play("CLICK_BUTTON2", Group::Interface, None)?;
    a.stop(owner);
    assert_eq!(a.voices.len(), 2);
    let pcm = a.voices[0].pcm.clone();
    let database::Pcm::Unsigned8(pcm) = pcm else {
        unreachable!()
    };
    let data = samples(&mut a, pcm.len())?;
    assert!(
        pcm.iter()
            .zip(data)
            .all(|(s, [l, r])| l == r && l == (((f32::from(*s) - 128.) / 128.) * 2.).clamp(-1., 1.))
    );
    assert!(a.voices.is_empty() && a.pending.is_empty());
    a.set_scene(&["M_FOREST_TOWN".into(), "G_ELVENGARD".into()], 0)?;
    assert!(a.voices.len() >= 4 && !a.pending.is_empty());
    let counts = (a.voices.len(), a.pending.len());
    a.play("G_RUN_FLOOR_LOOP", owner, None)?;
    a.apply(Command::StopObjects)?;
    assert_eq!(counts, (a.voices.len(), a.pending.len()));
    a.set_scene(&["M_GATE_NEW".into()], 0)?;
    assert!(a.voices.is_empty() && a.pending.is_empty() && a.music.is_some());
    Ok(())
}

/// 走真实命中与键盘入口。悬停、拖出取消、禁用、标签切换与程序赋值互相独立。
#[test]
fn controls_once() -> Result<()> {
    let mut assets = Assets::open(root())?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::new(640, 480)?;
    let mut scene = Scene::from_document(
        "audio",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let mut ids = vec![];
    for i in 0..3 {
        ids.push(scene.add_control(
            Control::new(
                format!("b{i}"),
                [20 + 90 * i, 20],
                Parameters::Button(Button {
                    path: "interface/windowcommon.img".into(),
                    frames: [12, 13, 14, 15],
                }),
            )?,
            &mut assets,
        )?);
    }
    let group = scene.add_tab_group(
        ids[1..]
            .iter()
            .map(|&button| Tab {
                button,
                controls: vec![],
            })
            .collect(),
    )?;
    scene.set_button_audio(ids[0], "CLICK_BUTTON2", Some("MOUSE_OVER"))?;
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    let rect = report
        .hits
        .iter()
        .find(|h| h.control == ids[0].index() && matches!(h.action, Action::Activate))
        .unwrap()
        .rect;
    let p = Some([rect[0] + 1, rect[1] + 1]);
    scene.pointer_move(p, &mut font)?;
    scene.pointer_move(p, &mut font)?;
    scene.mouse(true, &mut font)?;
    scene.pointer_move(None, &mut font)?;
    scene.mouse(false, &mut font)?;
    scene.set_disabled(ids[0], true)?;
    scene.pointer_move(p, &mut font)?;
    scene.mouse(true, &mut font)?;
    scene.mouse(false, &mut font)?;
    scene.set_disabled(ids[0], false)?;
    scene.mouse(true, &mut font)?;
    scene.mouse(false, &mut font)?;
    scene.key("Space", false, false)?;
    scene.select_tab(group, 0)?;
    scene.focus(Some(ids[2]))?;
    scene.key("Enter", false, false)?;
    scene.key("Enter", false, false)?;
    scene.drain_events();
    let played: Vec<_> = scene
        .audio
        .drain()
        .into_iter()
        .filter_map(|cmd| {
            if let Command::Play { tag, .. } = cmd {
                Some(tag)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        played,
        ["MOUSE_OVER", "CLICK_BUTTON2", "CLICK_BUTTON2", "TAB_SELECT"]
    );
    assert!(scene.audio.drain().is_empty());
    Ok(())
}

/// 校验初始化赋值、滚动边界、键盘勾选及与业务并行交付的帧声音。
#[test]
fn control_changes_and_frame_sound() -> Result<()> {
    let mut assets = Assets::open(root())?;
    let mut scene = Scene::from_document(
        "audio",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let check = scene.add_control(
        Control::new(
            "check",
            [0, 0],
            Parameters::BasicCheckBox { checked: false },
        )?,
        &mut assets,
    )?;
    let button = Button {
        path: "interface/windowcommon.img".into(),
        frames: [12, 13, 14, 15],
    };
    let scroll = scene.add_control(
        Control::new(
            "scroll",
            [40, 0],
            Parameters::VScroll(Scroll {
                track: SpriteRef {
                    path: button.path.clone(),
                    frame: 12,
                },
                up: button.clone(),
                down: button,
                thumb_frame: 13,
                range_max: 1,
            }),
        )?,
        &mut assets,
    )?;
    scene.set_checked(check, true)?;
    scene.focus(Some(check))?;
    scene.key("Space", false, false)?;
    scene.focus(Some(scroll))?;
    for key in ["ArrowUp", "ArrowDown", "ArrowDown", "ArrowUp"] {
        scene.key(key, false, false)?;
    }
    scene.emit(check.index(), EventKind::Sound("JUMP_START".into()));
    assert!(
        scene
            .drain_events()
            .iter()
            .any(|event| matches!(&event.kind, EventKind::Sound(s) if s == "JUMP_START"))
    );
    let mut next = SceneAudio::default();
    next.inherit(&mut scene.audio);
    next.inherit(&mut scene.audio);
    let commands = next.drain();
    let tags: Vec<_> = commands
        .iter()
        .map(|c| match c {
            Command::Play { tag, .. } => tag.as_str(),
            _ => panic!("unexpected command {c:?}"),
        })
        .collect();
    assert_eq!(
        tags,
        [
            "CLICK_BUTTON2",
            "SCROLL_ARROW",
            "SCROLL_ARROW",
            "JUMP_START"
        ]
    );
    Ok(())
}

/// 用真实窗口提交入口验证音乐、点击和怪物命中音都能到达本机设备回调。采样后清零，不向扬声器播放。
#[test]
#[ignore]
fn silent_device() -> Result<()> {
    use std::sync::atomic::Ordering;
    let mut assets = Assets::open(root())?;
    let mut scene = Scene::from_document(
        "audio",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    for tag in [
        "CLICK_BUTTON2",
        "MAP_SELECT",
        "MAP_DISAPPEAR",
        "MAP_COUNTDOWN",
        "STAFF_HIT",
        "M_CHARACTER_SELECT",
    ] {
        let mut output = Output::open(root())?;
        device::SIGNAL.store(false, Ordering::Relaxed);
        if tag == "M_CHARACTER_SELECT" {
            scene.audio.stage = vec![tag.into()];
        } else {
            scene.audio.play(tag);
        }
        output.submit(&mut scene);
        assert!(scene.audio.drain().is_empty());
        let start = std::time::Instant::now();
        while !device::SIGNAL.load(Ordering::Relaxed)
            && start.elapsed() < std::time::Duration::from_secs(5)
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        drop(output);
        assert!(device::SIGNAL.load(Ordering::Relaxed), "{tag}");
    }
    Ok(())
}

/// 陨石消耗真实命中样本，犬类原脚本未定义的标签不产生声音，也不替换为太刀音效。
#[test]
fn attack_hit_audio() -> Result<()> {
    use dnf_game::attack::AttackInfo;
    use dnf_pvf::attack::AttackDocument;
    let assets = Assets::open(root())?;
    let mut audio = AudioProcessor::open(root())?;
    let owner = Group::Object(1, -1);
    for (path, expected, audible) in [
        ("monster/dog/attackinfo/attack.atk", "R_KATANA_HIT", false),
        (
            "passiveobject/common/attackinfo/shootingstaritem.atk",
            "SSTAR_DMG",
            true,
        ),
        (
            "passiveobject/common/attackinfo/shootingstaritemhit.atk",
            "SSTAR_DMG",
            true,
        ),
    ] {
        let attack = AttackInfo::from_document(&AttackDocument::parse(&assets.pvf.read(path)?)?)?;
        assert_eq!(attack.hit_wav, expected);
        audio.play(&attack.hit_wav, owner, None)?;
        let pcm = samples(&mut audio, RATE as usize)?;
        assert_eq!(
            pcm.iter().flatten().any(|s| s.abs() > 0.001),
            audible,
            "{path}"
        );
        audio.stop(owner);
    }
    // XML 已有声明但原包缺样本，以及未登记的调用错误，均不能被静默吞掉。
    assert!(audio.play("HEXA_BREAK", owner, None).is_err());
    assert!(audio.play("missing", owner, None).is_err());
    Ok(())
}

/// 使用哥布林当前实际攻击资料和公共处理器检查漏挂载，再遍历地图与召唤物的全部有效引用。
#[test]
fn monster_hit_audio() -> Result<()> {
    use dnf_game::attack::AttackInfo;
    use dnf_pvf::{attack::AttackDocument, monster::MonsterDocument};
    let assets = Assets::open(root())?;
    let pvf = &assets.pvf;
    let (path, mob) = MonsterDocument::load(pvf, &MonsterDocument::paths(pvf)?, 1)?;
    let attack = mob
        .resource(&path, "[attack info]", 0)?
        .context("missing goblin attack")?;
    let data = AttackInfo::from_document(&AttackDocument::parse(&pvf.read(&attack)?)?)?;
    assert_eq!(data.hit_wav, "STAFF_HIT");
    let mut audio = AudioProcessor::open(root())?;
    let owner = Group::Object(1, -1);
    audio.play(&data.hit_wav, owner, None)?;
    let pcm = samples(&mut audio, RATE as usize)?;
    assert!(pcm.iter().flatten().any(|s| s.abs() > 0.001));
    audio.stop(owner);
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join("monster-hit-audio.json"))?)?;
    for tag in serde_json::from_value::<Vec<String>>(manifest["roots"].clone())? {
        audio.play(&tag, owner, None)?;
        audio.stop(owner);
    }
    Ok(())
}
