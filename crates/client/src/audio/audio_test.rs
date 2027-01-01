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

/// A7706C、A7BB81 的三号音乐从原 XML 选取，跳过或结束后回到地图音乐。
#[test]
fn class_change_video_bgm() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let map = vec!["M_NPERA".into()];
    audio.enter_scene(&map, 320, true)?;
    let mut scene = SceneAudio::default();
    scene.stage.clone_from(&map);
    scene.select_bgm(3, Some("M_JOB_GUIDE"));
    assert_eq!(scene.stage, ["M_JOB_GUIDE"]);
    audio.change_bgm(&scene.stage, 320)?;
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().any(|v| v.abs() > 0.001));
    let Kind::Music(track) = &audio.tags["M_JOB_GUIDE"].kind else {
        anyhow::bail!("转职音乐未登记");
    };
    assert!(matches!(&audio.music.as_ref().unwrap().tag.kind, Kind::Music(t) if Arc::ptr_eq(t, track)));
    audio.change_bgm(&map, 320)?;
    assert_eq!(audio.stage, map);
    Ok(())
}

/// 原七号Hell音乐切换仅停地图组；角色/被动对象声音、延迟请求及相同音乐的播放位置均保留。
#[test]
fn noirpera_darksteel_audio_scene_priority()->Result<()> {
    let mut audio=AudioProcessor::open(root())?;let map=vec!["M_NPERA".into(),"GBLARAD_AMB".into()];
    audio.enter_scene(&map,320,true)?;
    let actor=Group::Object(11,16);let passive=Group::Passive(21,44,16);
    for group in [actor,passive] {audio.play("FIRESOUL_01_LOOP",group,Some(320))?;}
    let voices=audio.voices.iter().filter(|v|v.request.group==actor||v.request.group==passive).count();
    let pending=audio.pending.iter().filter(|(_,r)|r.group==actor||r.group==passive).count();assert!(voices+pending>0);
    let mut scene=SceneAudio::default();scene.stage=map.clone();scene.select_bgm(7,Some("M_HELLMONSTER"));
    assert_eq!(scene.stage,["M_HELLMONSTER"]);audio.change_bgm(&scene.stage,320)?;
    assert_eq!(audio.voices.iter().filter(|v|v.request.group==actor||v.request.group==passive).count(),voices);
    assert_eq!(audio.pending.iter().filter(|(_,r)|r.group==actor||r.group==passive).count(),pending);
    assert!(!audio.voices.iter().any(|v|matches!(v.request.group,Group::Map(_))));
    assert!(samples(&mut audio,RATE as usize/10)?.iter().flatten().any(|sample|sample.abs()>0.001));
    let index=audio.music.as_ref().unwrap().index;audio.change_bgm(&scene.stage,320)?;assert_eq!(audio.music.as_ref().unwrap().index,index);
    let Kind::Music(expected)=&audio.tags["M_HELLMONSTER"].kind else{panic!("native Hell music")};
    assert!(matches!(&audio.music.as_ref().unwrap().tag.kind,Kind::Music(actual) if Arc::ptr_eq(actual,expected)));
    let mut base=SceneAudio::default();base.stage=map.clone();base.select_bgm(7,None);assert_eq!(base.stage,map);
    audio.change_bgm(&base.stage,320)?;assert_eq!(audio.stage,map);
    assert!(audio.voices.iter().any(|v|matches!(v.request.group,Group::Map(1)))||audio.pending.iter().any(|(_,r)|matches!(r.group,Group::Map(1))));
    assert!(audio.voices.iter().any(|v|v.request.group==actor)||audio.pending.iter().any(|(_,r)|r.group==actor));Ok(())
}

/// 原火焰精灵十六组按完整身份隔离，注销一只不会停止另一只；各原样本单独解码并混音。
#[test]
fn noirpera_ador_object_audio()->Result<()> {
    let mut audio=AudioProcessor::open(root())?;
    let mut scene=SceneAudio::default();
    let identities=[[0x211,11],[0x211,22],[0x21,11]];
    for identity in identities {scene.object_sound_group(identity,200,16,Some("FIRESOUL_01_LOOP"));}
    for command in scene.drain() {audio.apply(command)?;}
    assert!(samples(&mut audio,RATE as usize)?.iter().flatten().any(|sample|sample.abs()>0.001));
    scene.object_sound_group(identities[0],200,16,None);
    for command in scene.drain() {audio.apply(command)?;}
    for (i,identity) in identities.into_iter().enumerate() {
        let group=Group::Object(SceneAudio::apc_owner(identity),16);
        assert_eq!(audio.voices.iter().any(|voice|voice.request.group==group)
            || audio.pending.iter().any(|(_,request)|request.group==group),i!=0);
    }
    audio.apply(Command::StopObjects)?;
    for tag in ["FIRESOUL_CREATE","FIRESOUL_ATK_1_READY","FIRESOUL_ATK_2_READY","FIRESOUL_DMG","FIRESOUL_DIE"] {
        let group=Group::Object(SceneAudio::apc_owner(identities[0]),-1);
        audio.play(tag,group,Some(200))?;
        assert!(samples(&mut audio,RATE as usize*2)?.iter().flatten().any(|sample|sample.abs()>0.001),"{tag}");
        audio.stop(group);
    }
    Ok(())
}

/// 城主三组循环音按 +118 和 +11C 开停。实际解码原 NPK，检查停止后不会留下待播的循环。
#[test]
fn palace_object_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    let identity = [0x211, 11];
    for (number, tag) in [
        (0xb1fe, "ZIEG_FLOAT_LOOP"),
        (0xb1ff, "ZIEG_LASER_READY_LOOP"),
        (0xb200, "ZIEG_NOVA_READY_LOOP"),
    ] {
        let group = Group::Object(SceneAudio::apc_owner(identity), number);
        scene.object_sound_group(identity, 200, number, Some(tag));
        for command in scene.drain() {
            audio.apply(command)?;
        }
        assert!(samples(&mut audio, RATE as usize)?.iter().flatten().any(|s| s.abs() > 0.001), "{tag}");
        assert!(audio.voices.iter().any(|v| v.request.group == group)
            || audio.pending.iter().any(|(_, request)| request.group == group), "{tag}");
        scene.object_sound_group(identity, 200, number, None);
        for command in scene.drain() {
            audio.apply(command)?;
        }
        assert!(audio.voices.is_empty() && audio.pending.is_empty(), "{tag}");
    }
    Ok(())
}

/// 原样本不存在时标签与权重仍保留，失败请求没有声音槽、重抽或循环，正常标签仍能混音。
#[test]
fn noirpera_audio_original_missing_samples()->Result<()> {
    let mut audio=AudioProcessor::open(root())?;
    for id in ["EXPELLER_ALIVE_01","EXPELLER_ALIVE_02"] {
        assert!(matches!(audio.tags[id].kind,Kind::Unavailable));
        audio.play(id,Group::Object(1,16),None)?;
    }
    audio.play("R_EXPELLER_ALIVE",Group::Object(1,16),None)?;
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    assert!(audio.play("not_declared_or_mounted",Group::Object(1,16),None).is_err());
    Ok(())
}

/// 67B046 已登记但无样本，7288C6 和 5B3F0F 在查表时就结束。均不得占槽或打断别的声音。
#[test]
fn gunner_missing_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    let missing_file = "DIFFUSION_GUN_EX";
    let missing_key = "POWER_UP";
    assert!(matches!(audio.tags[missing_file].kind, Kind::Unavailable));
    assert!(!audio.undefined.contains(missing_file));
    assert!(audio.undefined.contains(missing_key) && !audio.tags.contains_key(missing_key));
    let seed = audio.random.0;
    for (identity, tag) in [
        ([0xf000, 1], missing_file),
        ([0x111, 2], missing_key),
        ([0x211, 3], missing_key),
    ] {
        scene.object_sound_group(identity, 200, -1, Some(tag));
    }
    let mut events = 0;
    for command in scene.drain() {
        audio.apply(command)?;
        events += 1;
    }
    assert_eq!(events, 3);
    assert_eq!(audio.random.0, seed);
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().all(|v| *v == 0.));

    // 67C119 反坦克炮命中后的蓄能声沿同一个 +118 入口。后续失败请求不能回退、重播或清空原声。
    let group = Group::Object(1, -1);
    audio.play("DIFFUSION_GUN_CHARGE", group, Some(200))?;
    assert_eq!(audio.voices.len(), 1);
    let seed = audio.random.0;
    for id in [missing_file, missing_key, missing_file] {
        audio.play(id, group, Some(200))?;
    }
    assert_eq!(audio.random.0, seed);
    assert_eq!(audio.voices.len(), 1);
    assert!(audio.pending.is_empty());
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().any(|v| v.abs() > 0.001));
    Ok(())
}

/// 对照 artifacts/nen-master/audio/verification.json 的原包和原 EXE 记录，分验缺样本、缺标签及可播语音。
#[test]
fn fighter_nen_audio_availability() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let group = Group::Object(11, -1);
    for id in ["BUFF_FASTFIST", "BUFF_SUNCURTAIN", "BUFF_SPIRAL_NEN"] {
        assert!(matches!(audio.tags[id].kind, Kind::Unavailable), "{id}");
        assert!(!audio.undefined.contains(id), "{id}");
        audio.play(id, group, Some(200))?;
    }
    // 6F60E0 传的是 R；XML 只有 T 项，查找失败不能回退到 T 或随机普通段。
    let finish = "NEN_RIGERATK_FIN";
    assert!(audio.undefined.contains(finish) && !audio.tags.contains_key(finish));
    audio.play(finish, group, Some(200))?;
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().all(|s| *s == 0.));

    // 每项单独解码，排除上一项残音；龙虎啸同时核验两个子项和随机入口。
    for id in [
        "FT_FAST_FIST_BUFF", "FT_SUN_CURTAIN", "FT_SPIRAL_NEN", "FT_NEN_TIGER",
        "NEN_TIGERATK_01", "NEN_TIGERATK_02", "R_NEN_TIGERATK",
    ] {
        audio.play(id, group, Some(200))?;
        let mixed = samples(&mut audio, RATE as usize * 2)?;
        assert!(mixed.iter().flatten().any(|s| s.abs() > 0.001), "{id}");
        audio.stop(group);
        assert!(audio.voices.is_empty() && audio.pending.is_empty(), "{id}");
    }
    Ok(())
}

/// 60010 的重名 SHU_DIE 必须实际解码首条 Wizard 样本，并进入正式混音器。
#[test]
fn noirpera_audio_doll_duplicate_sample()->Result<()> {
    let mut audio=AudioProcessor::open(root())?;
    let Kind::Effect(pcm)=&audio.tags["SHU_DIE"].kind else {panic!("original EFFECT")};
    let pcm = pcm.read()?;
    let manifest:serde_json::Value=serde_json::from_slice(&std::fs::read(root().join("noirpera-apc-audio.json"))?)?;
    let path="sounds/char/wizard/effect/shu_die.wav";
    let record=manifest["packages"].as_array().unwrap().iter().find(|record|
        record["entries"].as_array().unwrap().iter().any(|entry|entry==path)).context("original SHU_DIE package")?;
    let bytes=std::fs::read(root().join(record["path"].as_str().unwrap()))?;
    let mut archive=dnf_npk::Archive::new(Cursor::new(bytes),&dnf_npk::FILENAME_KEY,Default::default())?;
    let index=archive.entries().iter().position(|entry|crate::assets::normalize(&entry.path)==path).context("SHU_DIE WAV")?;
    let original=database::wave(&archive.read_entry(index)?)?;
    assert_eq!(pcm.len(),original.len());
    assert!((0..pcm.len()).all(|i|pcm.sample(i)==original.sample(i)));
    audio.play("SHU_DIE",Group::Object(3,-1),Some(100))?;
    assert!(samples(&mut audio,RATE as usize*2)?.iter().flatten().any(|sample|sample.abs()>0.001));
    Ok(())
}

/// 波动刻印与鬼印珠按真实快捷栏执行，经过角色、粒子、场景和混音器，验证同帧双声与第十四组退出。
#[test]
fn asura_skill_audio() -> Result<()> {
    use dnf_game::{input::BindingInputContext, jobs::player::PlayerCharacter};
    let pvf = dnf_pvf::Archive::open(root().join("Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.install_skills(&pvf, &[[47, 5], [2, 1]])?;
    let slots = &mut p.runtime.skill_input.entries;
    for (n, id) in [47, 2].into_iter().enumerate() {
        let index = slots.iter().position(|v| *v == Some(id)).context("missing skill")?;
        slots.swap(n, index);
    }
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    scene.listener = 180;
    let mut device = BindingInputContext::default();
    let mut events = vec![];
    let mut launches = 0;
    for now in (10..=2900).step_by(10) {
        let keys = &mut p.skill_environment.bindings;
        for (i, at) in [10, 1600].into_iter().enumerate() {
            device.primary.set_key(keys.shortcuts[i], now == at);
        }
        let held = keys.sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        p.advance_particles(&pvf)?;
        scene.actor(11, &mut p);
        let mut fired = false;
        for cmd in scene.drain() {
            match &cmd {
                Command::Play { tag, group: Group::Object(11, g), .. } if
                    tag.contains("WAVE_CARVING") || tag == "GHOST_BALL" || tag == "SM_RETURN_DISK" => {
                    events.push((tag.clone(), *g));
                    fired |= tag == "SM_RETURN_DISK";
                }
                Command::Stop(Group::Object(11, 14)) => events.push((String::new(), 14)),
                _ => {}
            }
            audio.apply(cmd)?;
        }
        if fired {
            launches += 1;
            assert!(audio.voices.iter().filter(|v|v.request.group == Group::Object(11, -1)).count() >= 2);
        }
        audio.mix(&mut [[0.; 2]; RATE as usize / 100])?;
    }
    assert_eq!(launches, 1);
    assert_eq!(events, [
        ("SM_WAVE_CARVING".to_owned(), -1), ("WAVE_CARVING_GET".to_owned(), -1),
        ("WAVE_CARVING".to_owned(), -1), ("WAVE_CARVING_LOOP".to_owned(), 14),
        (String::new(), 14), ("GHOST_BALL".to_owned(), -1), ("SM_RETURN_DISK".to_owned(), -1),
    ]);
    assert!(!audio.voices.iter().any(|v| v.request.group == Group::Object(11, 14)));
    assert!(!audio.pending.iter().any(|(_, r)| r.group == Group::Object(11, 14)));
    // 同号的 APC 在独立对象上播放。退席只回收离场者的循环声。
    let apc = SceneAudio::apc_owner([0x111, 11]);
    for id in [11, apc] {
        p.runtime.resources.outputs.push(dnf_game::character::runtime_resources::ActionOutput::StatusLoop(
            "WAVE_CARVING_LOOP".into(), 14,
        ));
        scene.actor(id, &mut p);
    }
    scene.stop_actor_loops(apc);
    for cmd in scene.drain() {
        audio.apply(cmd)?;
    }
    assert!(audio.voices.iter().any(|v| v.request.group == Group::Object(11, 14)));
    assert!(!audio.voices.iter().any(|v| v.request.group == Group::Object(apc, 14)));
    // 每个实际标签单独解码和混音。不能让同时存在的语音掩盖静音或缺失的效果文件。
    let group = Group::Object(11, -1);
    audio.apply(Command::StopObjects)?;
    for name in ["SM_WAVE_CARVING", "WAVE_CARVING_GET", "WAVE_CARVING", "WAVE_CARVING_LOOP",
        "WAVE_CARVING_END", "GHOST_BALL", "SM_RETURN_DISK", "BECK_HIT", "FIRE_EXPLOSION_CREATE",
        "SM_KILL_WAVE", "KILL_WAVE_LOOP", "QUAKE_WAVE_LOOP", "HOOP_SHIELD", "SM_MUSSANG_START",
        "SM_JAKYEOL_WAVE_01", "BUDD_LIGHTBALL", "SM_BOODONG_START", "BOODONG_CIRCLE_LOOP",
        "BOODONG_BALL", "BOODONG_EXPLOSION", "A_DARK", "A_WING_CREATION", "DRAWING_SWORD",
        "A_EYE_FLASH", "A_WHEEL_CREATION", "A_WHEEL", "A_GLASS_BREAK", "A_FINISH"] {
        audio.play(name, group, None)?;
        assert!(samples(&mut audio, RATE as usize * 2)?.iter().flatten().any(|s|s.abs()>0.001), "{name}");
        audio.stop(group);
    }
    Ok(())
}

/// 地图环境音以采样点而非字节计长。原表第十项未声明，保留其概率且不重抽。
#[test]
fn dungeon_ambient() -> Result<()> {
    let pcm = database::Pcm::Signed16(bytes::Bytes::from_static(&[0, 128, 255, 255, 0, 0, 1, 0, 255, 127]));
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
    let mut canvas = Canvas::mobile()?;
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
        let mut text = Canvas::mobile()?;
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
        weapon: false,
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
    mixer.enter_scene(&["alias".into()], 25, true)?;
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

/// 42B95D 的复活音效应能从独立增量包读出，并在角色组实际输出非静音样本。
#[test]
fn revival_coin_insert() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    audio.play("COIN_INSERT", Group::Object(0, -1), None)?;
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().any(|sample| *sample != 0.));
    Ok(())
}

/// 每个脚步标签都用实装 NPK 输出立体声，再验证停组能清空随机重播和延迟子音轨。
#[test]
fn review_movement_audio() -> Result<()> {
    use dnf_game::character::character_entry::ShadowType;
    use dnf_pvf::town::Map;
    let mut mixer = AudioProcessor::open(root())?;
    let owner = Group::Object(3, 16);
    for tag in [
        "WALK_STONE_LOOP", "WALK_SOIL_LOOP", "R_WALK_SNOW_LOOP", "G_WALK_FLOOR_LOOP",
        "RUN_STONE_LOOP", "RUN_SOIL_LOOP", "RUN_GRASS_LOOP", "R_RUN_SNOW_LOOP", "G_RUN_FLOOR_LOOP",
    ] {
        mixer.play(tag, owner, None)?;
        for _ in 0..2 {
            assert!(samples(&mut mixer, RATE as usize * 2)?.iter().flatten().any(|v| *v != 0.), "{tag}");
        }
        mixer.stop(owner);
        assert!(mixer.voices.is_empty() && mixer.pending.is_empty(), "{tag}");
    }
    for town in 1..=8 {
        for area in 0..=2 {
            let tag = dnf_game::town::walking_loop(town, area);
            assert_eq!(tag, if town == 5 && area != 1 { "R_WALK_SNOW_LOOP" } else { "WALK_STONE_LOOP" });
        }
    }
    let archive = dnf_pvf::Archive::open(root().join("Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let map = Map::parse(&archive.read("map/hendonmyre/hendon_pub_pvp v2.map")?)?;
    assert_eq!(ShadowType::from_map(&map), ShadowType::Mirror);
    for grade in 0..=3 {
        let actual = ShadowType::from_map(&map).activate(grade);
        assert_eq!(actual, if grade == 2 { ShadowType::Mirror } else { ShadowType::Normal });
        assert_eq!(ShadowType::MoreDarker.activate(grade), ShadowType::MoreDarker);
    }
    Ok(())
}

/// 城镇两名玩家独立启停，移动过程中重绘不打断循环，候场离席只清理退出者的组。
#[test]
fn review_movement_owners() {
    let mut old = SceneAudio::default();
    let mut first = SceneAudio::default();
    first.town_step(1, "WALK_STONE_LOOP", 0);
    first.town_step(2, "WALK_STONE_LOOP", 200);
    first.inherit(&mut old);
    assert_eq!(first.drain().len(), 2);
    let mut next = SceneAudio::default();
    next.town_step(2, "WALK_STONE_LOOP", 175);
    next.inherit(&mut first);
    assert_eq!(next.drain(), [Command::Stop(Group::Object(1, 0))]);
    let mut empty = SceneAudio::default();
    empty.inherit(&mut next);
    assert_eq!(empty.drain(), [Command::Stop(Group::Object(2, 0))]);
    empty.fighter(3);
    empty.fighter(4);
    let mut kept = SceneAudio::default();
    kept.fighter(4);
    kept.inherit(&mut empty);
    let stopped = kept.drain();
    for group in [1, 16, 7, 8, 14, 15, 18, 19, 24, 25] {
        assert!(stopped.contains(&Command::Stop(Group::Object(3, group))));
    }
    assert!(stopped.iter().all(|cmd| matches!(cmd,
        Command::Stop(Group::Object(3, _)) | Command::StopPassive(3)
    )));
}

/// 用场景入口逐个验证待机及战场音频，两个随机音乐分支均需实际解码出非静音样本。
#[test]
fn pvp_scene_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    for name in ["RM_PVP", "M_PVP_01", "M_PVP_02", "RM_EVILTOWER_PVP"] {
        audio.set_scene(&[name.to_owned()], 0)?;
        assert!(samples(&mut audio, RATE as usize * 3)?.iter().flatten().any(|s|s.abs()>0.001), "{name}");
    }
    audio.set_scene(&["RM_PVP".into(),"DRG_CRY_03".into(),"WIND_AMB_02".into()],0)?;
    audio.set_scene(&["RM_EVILTOWER_PVP".into(),"EVILTOWER_AMB_DAWN".into()],0)?;
    Ok(())
}

/// 从赫顿玛尔赛丽亚房间沿实际门过街、折返并进酒馆，逐样本对照不间断播放的音乐。
#[test]
fn hendonmyre_gate_music() -> Result<()> {
    use dnf_game::town::{Destination, destination};

    let mut assets = Assets::open(root())?;
    for bundle in ["town", "town-object", "town-area"] {
        assets.mount(&format!("{bundle}-resources.json"))?;
    }
    let mut town = crate::town::TownScene::load(&mut assets, 2, 1)?;
    let mut mixer = AudioProcessor::open(root())?;
    let mut reference = AudioProcessor::open(root())?;
    let mut previous = town.scene(&mut assets)?.audio;
    mixer.enter_scene(&previous.stage, previous.listener, !previous.map.path.is_empty())?;
    reference.set_scene(&["M_HENDONMYRE".into()], 0)?;
    for area in [2, 0, 1, 0, 4] {
        let gate = *town
            .map
            .town_movable_area
            .iter()
            .find(|gate| gate[4..] == [2, area])
            .context("missing HendonMyre gate")?;
        let Destination::Area(entry) = destination(&assets.pvf, &town.entry, gate, |_| true)? else {
            anyhow::bail!("missing HendonMyre destination");
        };
        town.change_area(&mut assets, entry)?;
        let next = town.scene(&mut assets)?.audio;
        assert_ne!(previous.map, next.map);
        mixer.play("WALK_STONE_LOOP", Group::Object(1, 0), None)?;
        mixer.play("G_WALK_FLOOR_LOOP", Group::Map(1), None)?;
        assert!(!mixer.voices.is_empty() && !mixer.pending.is_empty());
        mixer.enter_scene(&next.stage, next.listener, !next.map.path.is_empty())?;
        assert!(mixer.voices.is_empty() && mixer.pending.is_empty());
        if area == 4 {
            reference.set_scene(&["M_TAVERN_01".into()], 0)?;
        }
        let actual = samples(&mut mixer, RATE as usize)?;
        let expected = samples(&mut reference, actual.len())?;
        assert!(expected.iter().flatten().any(|s| s.abs() > 0.001));
        assert!(
            actual == expected,
            "music discontinuity entering {}",
            next.map.path
        );
        previous = next;
    }
    Ok(())
}

/// 幽暗密林按实际迷宫从首房折返，再走到领主房。静音环境声后逐样本核对音乐进度。
#[test]
fn dungeon_room_music() -> Result<()> {
    use crate::town::MapScene;
    use dnf_game::dungeon::{DungeonEntry, MapCatalog};
    use dnf_protocol::dungeon::{
        DungeonInfo, MapCreateInfo, MapInfo, Notification, SelectDungeon, StartMap,
    };
    use dnf_pvf::town::WorldMap;

    let mut assets = Assets::open(root())?;
    for bundle in ["town", "town-object", "town-area", "dungeon"] {
        assets.mount(&format!("{bundle}-resources.json"))?;
    }
    let maps = MapCatalog::load(&assets.pvf)?;
    let world = WorldMap::load(&assets.pvf, 2)?;
    let request = SelectDungeon {
        dungeon_index: 3,
        dungeon_difficulty: 0,
        mode: 0,
    };
    let mut entry = DungeonEntry::select(&assets.pvf, &world, 50, request)?;
    let info = DungeonInfo {
        dungeon_index: 3,
        dungeon_difficulty: 0,
        maze_index: 0,
        boss_position: [0, 3],
        seal_door_position: Default::default(),
    };
    let layout = maps.layout(entry.script(), info.clone())?;
    entry.notify(&assets.pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
    let mut mixer = AudioProcessor::open(root())?;
    mixer.apply(Command::Volume(Volume {
        effects: 0,
        music: 100,
    }))?;
    let mut reference = AudioProcessor::open(root())?;
    reference.set_scene(&["M_FOREST_01".into()], 0)?;
    let mut previous = SceneAudio::default();
    let route = [
        [0, 0], [1, 0], [0, 0], [1, 0], [1, 1], [1, 2], [0, 2], [0, 3],
    ];
    for position in route {
        let info = if entry.loaded_room(position).is_some() {
            MapInfo::Reuse
        } else {
            let row = layout.rooms.iter().find(|r| r.position == position).unwrap();
            let map_index = if previous.map.path.is_empty() {
                layout.starts[0].1[0]
            } else {
                row.maps[0]
            };
            MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: vec![],
                items: vec![],
                hell_enabled: 0,
            })
        };
        let start = StartMap {
            position,
            map_random_seed: 1,
            dungeon_flags: 0,
            info,
        };
        entry.notify(&assets.pvf, &maps, &Notification::StartMap(start).frame()?)?;
        let room = MapScene::load_dungeon(&mut assets, &maps, entry.loading_room()?)?;
        let mut next = room.scene(&mut assets)?.audio;
        entry.await_finish()?;
        entry.notify(&assets.pvf, &maps, &Notification::FinishLoading.frame()?)?;
        assert_ne!(previous.map, next.map);
        assert_eq!(next.map.room, Some(position));
        previous.map_object(None, 1, 0, dnf_game::action::Command::Sound("WALK_STONE_LOOP".into()));
        next.inherit(&mut previous);
        assert!(next.drain().is_empty());
        mixer.enter_scene(&next.stage, next.listener, !next.map.path.is_empty())?;
        if position == layout.info.boss_position {
            reference.set_scene(&["M_FOREST_02".into()], 0)?;
        }
        let actual = samples(&mut mixer, RATE as usize)?;
        let expected = samples(&mut reference, actual.len())?;
        assert!(
            actual == expected,
            "music discontinuity at {position:?} in {}",
            next.map.path
        );
        previous = next;
    }
    Ok(())
}

/// 直接标签、随机标签及未声明 [sound] 的 MAP 均保留当前曲目，离开地图到空界面才停止。
#[test]
fn dungeon_music_without_new_file() -> Result<()> {
    let assets = Assets::open(root())?;
    let mut mixer = AudioProcessor::open(root())?;
    let mut reference = AudioProcessor::open(root())?;
    reference.set_scene(&["DARKELF_AMB".into()], 0)?;
    mixer.apply(Command::Volume(Volume { effects: 0, music: 100 }))?;
    for path in [
        "map/darkelfcemetary/s5401.map",
        "map/darkelfcemetary/e5401.map",
        "map/mirkwoodfrost/h1407.map",
    ] {
        let map = dnf_pvf::town::Map::parse(&assets.pvf.read(path)?)?;
        mixer.enter_scene(&map.sounds, 0, true)?;
        let frames = RATE as usize;
        assert!(samples(&mut mixer, frames)? == samples(&mut reference, frames)?, "{path}");
    }
    mixer.enter_scene(&[], 0, false)?;
    assert!(mixer.music.is_none());
    Ok(())
}

/// 酒馆和沼泽共用 RM_PVP。换图重新抽取，选中同文件续播，选中另一文件才从头播放。
#[test]
fn pvp_stage_transition() -> Result<()> {
    let mut mixer = AudioProcessor::open(root())?;
    let tags = ["RM_PVP".into()];
    mixer.random = AudioRandom(0);
    mixer.enter_scene(&tags, 0, true)?;
    samples(&mut mixer, 119)?;
    let offset = mixer.music.as_ref().unwrap().index;
    assert_ne!(offset, 0);
    mixer.set_scene(&tags, 42)?;
    assert_eq!(mixer.music.as_ref().unwrap().index, offset);
    mixer.apply(Command::Volume(Volume { effects: 0, music: 100 }))?;
    mixer.random = AudioRandom(0);
    mixer.enter_scene(&tags, 0, true)?;
    assert_eq!(mixer.music.as_ref().unwrap().index, offset);
    let other = (0..).find(|&seed| AudioRandom(seed).next() % 100 >= 50).unwrap();
    mixer.random = AudioRandom(other);
    mixer.enter_scene(&tags, 0, true)?;
    assert_eq!(mixer.music.as_ref().unwrap().index, 0);
    assert!(samples(&mut mixer, RATE as usize)?.iter().flatten().any(|x| x.abs() > 0.001));
    mixer.enter_scene(&[], 0, false)?;
    assert!(samples(&mut mixer, 512)?.iter().flatten().all(|x| *x == 0.));
    Ok(())
}

/// 任务音和用例 101、102 末项的物品音必须能独立解码并混出非静音样本。
#[test]
fn quest_audio() -> Result<()> {
    for tag in [
        "QUEST_ACCEPT", "QUEST_ABANDON", "QUEST_COMPLETE1", "QUEST_COMPLETE2",
        "IRON_TOUCH", "CLOTH_TOUCH",
    ] {
        let mut audio = AudioProcessor::open(root())?;
        audio.play(tag, Group::Interface, None)?;
        let pcm = samples(&mut audio, RATE as usize)?;
        assert!(pcm.iter().flatten().any(|s| s.abs() > 0.001), "{tag}");
    }
    Ok(())
}

/// 逐个播放清单中已挂载的根标签，停止前一项以免残留样本影响下一项。
fn check_manifest_audio(name: &str) -> Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join(name))?)?;
    let mut audio = AudioProcessor::open(root())?;
    for tag in serde_json::from_value::<Vec<String>>(manifest["roots"].clone())? {
        audio.play(&tag, Group::Interface, None)?;
        let pcm = samples(&mut audio, RATE as usize)?;
        assert!(pcm.iter().flatten().any(|s| s.abs() > 0.001), "{tag}");
        audio.stop(Group::Interface);
    }
    Ok(())
}

/// 验证觉醒和双鹰发射、回收由正式声音库挂载。
#[test]
fn gunner_ranger_awakening_audio() -> Result<()> {
    check_manifest_audio("gunner-ranger-awakening-audio.json")?;
    check_manifest_audio("gunner-ranger-hawk-audio.json")
}

/// 移动射击和多重爆头的动作音效和原生声音都经过正式资源清单。
#[test]
fn gunner_ranger_rapid_audio() -> Result<()> {
    check_manifest_audio("gunner_ranger_rapid-audio.json")
}

/// 快速拔枪、回头一击、左轮精通与死亡左轮的声音必须经正式音频库解码。
#[test]
fn gunner_ranger_shot_audio() -> Result<()> {
    check_manifest_audio("gunner-ranger-shot-audio.json")
}

/// 乱射与枪舞的语音、循环音和命中音使用已挂载的原版音频路径。
#[test]
fn at_ranger_dance_audio() -> Result<()> {
    check_manifest_audio("at_ranger_dance-audio.json")
}

/// 男女神枪手通用技能的声音使用实际客户端清单和混音器验证。
#[test]
fn gunner_skill_audio() -> Result<()> {
    check_manifest_audio("gunner-skill-audio.json")
}

/// 女枪炮师的武器、榴弹、远古粒子炮与施放语音通过正式数据库逐项混音。
#[test]
fn at_launcher_audio() -> Result<()> {
    check_manifest_audio("at_launcher-audio.json")
}

/// 女机械师人物语音、G-0 机枪循环与爆炸均由正式音频库解码。
#[test]
fn at_mechanic_audio() -> Result<()> {
    check_manifest_audio("at_mechanic-audio.json")
}

/// 魔法师增量包中的施放、循环、命中与召唤音均用正式混音入口解码和播放。
#[test]
fn mage_skill_audio() -> Result<()> {
    check_manifest_audio("mage-audio.json")
}

/// 元素师的独立语音、持续音及命中声通过正式音频入口验证。
#[test]
fn elementalist_skill_audio() -> Result<()> {
    check_manifest_audio("elementalist-audio.json")
}

/// 魔道学者独立增量包中有样本的原声音组经过实际混音器。
#[test]
fn witch_skill_audio() -> Result<()> {
    check_manifest_audio("witch-audio.json")
}

/// 战斗法师和贝亚娜形态共用正式数据库，逐组核对增量声音可解码且能混出样本。
#[test]
fn battle_mage_skill_audio() -> Result<()> {
    check_manifest_audio("battle-mage-audio.json")
}

/// 召唤师语音、精灵和契约召唤物的音效组均由正式混音器解码。
#[test]
fn summoner_skill_audio() -> Result<()> {
    check_manifest_audio("summoner-audio.json")
}

/// 鬼剑士技能的语音、挥砍和随机组都必须产生非静音样本。
#[test]
fn swordman_skill_audio() -> Result<()> {
    check_manifest_audio("swordman-skill-audio.json")
}

/// 确认封印门、深渊派对成员和房内攻击物件的声音能从实际挂载目录混出非静音样本。
#[test]
fn hellparty_audio() -> Result<()> {
    check_manifest_audio("sealed-audio.json")
}

/// 破军冲撞、拔刀斩和觉醒终结斩的命中声。固定随机种子分别命中原表的两个半区。
#[test]
fn swordman_hit_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let owner = Group::Object(1, -1);
    for (name, seed, expected) in [
        ("CHASERP_HIT", 1, "CHASERP_HIT"),
        ("R_DRAWING_SWORD_HIT", 1, "DRAWING_SWORD_HIT_01"),
        ("R_DRAWING_SWORD_HIT", 4, "DRAWING_SWORD_HIT_02"),
    ] {
        audio.random = AudioRandom(seed);
        audio.play(name, owner, Some(0))?;
        assert_eq!(audio.voices.len(), 1);
        let voice = &audio.voices[0];
        assert!(Arc::ptr_eq(&voice.request.tag, &audio.tags[expected]));
        let len = voice.pcm.len();
        let mixed = samples(&mut audio, len)?;
        assert!(mixed.iter().flatten().any(|s| s.abs() > 0.001), "{expected}");
        audio.stop(owner);
    }
    Ok(())
}

/// 依照重封清单逐个解码失败提示和职业语音，含随机组。
#[test]
fn use_feedback_audio() -> Result<()> {
    check_manifest_audio("use-feedback-audio.json")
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

/// 逐一验证光剑随机分支。共享 WAV 的非武器入口仍从原首帧开始。
#[test]
fn light_sword_audio_samples() -> Result<()> {
    use database::Pcm;
    assert_eq!(Pcm::Unsigned8(bytes::Bytes::from_static(&[128, 128, 127])).onset(), 2);
    assert_eq!(Pcm::Signed16(bytes::Bytes::from_static(&[0, 0, 1, 0])).onset(), 1);
    assert_eq!(Pcm::Unsigned8(bytes::Bytes::from_static(&[128, 128])).onset(), 0);
    let mut audio = AudioProcessor::open(root())?;
    let owner = Group::Object(1, -1);
    for name in ["R_BEAMSWDA", "R_BEAMSWDA_HIT", "BEAMSWDB", "BEAMSWDB_HIT"] {
        let count = match &audio.tags[name].kind {
            Kind::Random(items) => items.len(),
            Kind::Effect(_) => 1,
            _ => unreachable!(),
        };
        for index in 0..count {
            // 在测试实例中逐项固定权重，使共享同一份 PCM 的两项也各执行一次。
            let tag = Arc::get_mut(audio.tags.get_mut(name).unwrap()).unwrap();
            if let Kind::Random(items) = &mut tag.kind {
                for (i, item) in items.iter_mut().enumerate() {
                    item.prob = if i == index { 100 } else { 0 };
                }
            }
            audio.play(name, owner, None)?;
            let voice = &audio.voices[0];
            let pcm = voice.pcm.clone();
            let first = (0..pcm.len()).find(|&i| pcm.sample(i) != 0.).unwrap();
            assert_eq!(voice.cursor, first);
            let mixed = samples(&mut audio, pcm.len() - first)?;
            for (i, frame) in mixed.iter().enumerate() {
                assert_eq!(*frame, [pcm.sample(i + first); 2]);
            }
            assert!(audio.voices.is_empty() && audio.pending.is_empty());
        }
    }
    audio.play("BEAMSWDA_HIT_01", owner, None)?;
    assert_eq!(audio.voices[0].cursor, 0);
    assert_eq!(samples(&mut audio, 1)?, [[0.; 2]]);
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

/// 原版 48 kHz 地图音乐应按源时钟推进，分块、同曲换房和暂停不改变输出。
#[test]
fn dungeon_music_rate() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let tag = String::from("M_VILMARK");
    audio.set_scene(std::slice::from_ref(&tag), 0)?;
    let music = audio.music.as_mut().unwrap();
    assert_eq!(music.rate, 48_000);
    let mut original = Music::new(music.tag.clone(), match &music.tag.kind {
        Kind::Music(data) => data.clone(),
        _ => unreachable!(),
    })?;
    let mut source = Vec::new();
    for _ in 0..original.rate {
        source.push(original.read_frame()?.unwrap());
    }
    let gain = f32::from(music_level(100, music.tag.volume_adjust)) / 255. / 32768.;
    let mut out = vec![[0.; 2]; RATE as usize];
    for chunk in out.chunks_mut(317) {
        audio.enter_scene(std::slice::from_ref(&tag), 0, true)?;
        let music = audio.music.as_mut().unwrap();
        music.mix(chunk, 0)?;
        music.mix(chunk, 100)?;
    }
    assert!(out.iter().flatten().any(|v| v.abs() > 0.00001));
    for (i, frame) in out.iter().enumerate() {
        let pos = i * original.rate as usize;
        let (index, part) = (pos / RATE as usize, pos % RATE as usize);
        for (channel, actual) in frame.iter().enumerate() {
            let a = source[index][channel];
            let b = source[index + 1][channel];
            let expected = (a + (b - a) * (part as f32 / RATE as f32)) * gain;
            assert_eq!(*actual, expected);
        }
    }
    assert!(audio.set_scene(&["unmounted_test_tag".into()], 0).is_err());
    Ok(())
}

/// 用左右声道不同的源帧检查静音边界、声道顺序和尾部半帧，防止把双声道当作单声道。
#[test]
fn stereo_pcm8_frame_layout() -> Result<()> {
    let mut wav = b"RIFF*\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x08\0data\x06\0\0\0".to_vec();
    wav.extend_from_slice(&[128, 128, 128, 255, 0, 129]);
    let pcm = database::wave(&wav)?;
    assert_eq!((pcm.len(), pcm.onset()), (3, 1));
    assert_eq!(pcm.stereo_frame(0), [0.; 2]);
    assert_eq!(pcm.stereo_frame(1), [0., 127. / 128.]);
    assert_eq!(pcm.stereo_frame(2), [-1., 1. / 128.]);
    wav[40] = 5;
    assert!(database::wave(&wav).is_err());
    wav[40] = 6;
    wav[32] = 1;
    assert!(database::wave(&wav).is_err());
    Ok(())
}

/// 从两塔翻牌的随机组进入真实音频库，核对第三项的原始双声道数据、输出和播放结束时间。
#[test]
fn tower_stereo_effect() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let id = "EVILTOWER_UI_OPEN_03";
    let Kind::Effect(sample) = &audio.tags[id].kind else {
        anyhow::bail!("缺少翻牌音效");
    };
    assert_eq!((sample.frames, sample.onset), (11730, 9));
    let database::Pcm::Stereo8(body) = sample.read()? else {
        anyhow::bail!("翻牌音效的双声道 PCM8 格式未保留");
    };
    let database::Pcm::Stereo8(head) = &sample.head else {
        anyhow::bail!("起音的声道数或位深发生变化");
    };
    assert!(head.len() < body.len() && body.starts_with(head));
    assert_eq!(sample.head.stereo_frame(9), [1. / 128.; 2]);
    // 原 XML 三个分支的权重依次为 35、35、30。按原随机数算法选择第三项。
    let seed = (0..100).find(|&s| AudioRandom(s).next() % 100 >= 70).unwrap();
    audio.random = AudioRandom(seed);
    audio.play("R_EVILTOWER_UI_OPEN", Group::Interface, None)?;
    assert_eq!(audio.voices.len(), 1);
    assert!(Arc::ptr_eq(&audio.voices[0].request.tag, &audio.tags[id]));
    let mixed = samples(&mut audio, body.len() / 2)?;
    for (frame, raw) in mixed.iter().zip(body.chunks_exact(2)) {
        assert_eq!(*frame, [raw[0], raw[1]].map(|v| (f32::from(v) - 128.) / 128.));
    }
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    Ok(())
}

/// 原包两条 22050 Hz 音效在奇数帧处分块，核对插值、完整时长和播放槽回收。
#[test]
fn half_rate_effects() -> Result<()> {
    // 最弱的单个非零采样在插值后仍应可见，末尾没有下一个采样可读。
    let pcm = database::Pcm::Unsigned8HalfRate(bytes::Bytes::from_static(&[128, 128, 127]));
    assert_eq!(pcm.onset(), 3);
    assert_eq!(pcm.sample(3), -1. / 256.);
    assert_eq!(pcm.sample(5), -1. / 128.);

    let mut audio = AudioProcessor::open(root())?;
    for (tag, frames, first, second) in [
        ("DRAGONMAN_DIE", 31021, 125., 123.),
        ("DRAGONMAN_JAIL", 24255, 143., 132.),
    ] {
        audio.play(tag, Group::Object(1, 1), None)?;
        assert_eq!(audio.voices[0].pcm.len(), frames * 2);
        assert_eq!(samples(&mut audio, 1)?[0], [(first - 128.) / 128.; 2]);
        let rest = samples(&mut audio, frames * 2 - 2)?;
        assert_eq!(rest[0], [((first + second) * 0.5 - 128.) / 128.; 2]);
        assert_eq!(rest[1], [(second - 128.) / 128.; 2]);
        assert_eq!(audio.voices.len(), 1);
        assert_eq!(samples(&mut audio, 1)?[0], [0.; 2]);
        assert!(audio.voices.is_empty() && audio.pending.is_empty());
    }
    Ok(())
}

/// 每首 Ogg 独立解码两秒，覆盖选角曲开头的静音。
#[test]
fn mounted_music_and_effects() -> Result<()> {
    let mut a = AudioProcessor::open(root())?;
    for id in ["COKE_BUTTON", "S_BOXER_LOOP"] {
        assert!(matches!(a.tags[id].kind, Kind::Effect(_) | Kind::Ambient(..)), "{id}");
    }
    for (id, tag) in a.tags.clone() {
        match &tag.kind {
            Kind::Music(_) => {
                a.set_scene(std::slice::from_ref(&id), 0)?;
                let data = samples(&mut a, 2 * RATE as usize)?;
                assert!(data.iter().flatten().any(|s| s.abs() > 0.00001), "{id}");
            }
            Kind::Effect(pcm) | Kind::Ambient(pcm, ..) => {
                let pcm = &pcm.read()?;
                // Citris-60 的 sounds/npc/coke_button.wav 原件为 128 个无符号静音样本。
                // WAV SHA-256 f543d5d2f406b08b9fc91a620ac8c69b4b4b0be4c93625dcf89312d66847e9b4。
                if id == "COKE_BUTTON" {
                    assert!(matches!(pcm, database::Pcm::Unsigned8(data) if data.as_ref() == [128; 128]));
                    assert!((0..pcm.len()).all(|i| pcm.sample(i) == 0.));
                } else if id == "S_BOXER_LOOP" {
                    // Citris-60 的 sounds/char/priest/effect/sboxer.wav 为单声道 16 位静音一帧。
                    // WAV SHA-256 48f304b4730189540fb9a2b9c8d05d6aba5e55b1375efbd9e2ef28ed544a9743。
                    assert_eq!(tag.loop_delay, 0);
                    assert!(matches!(pcm, database::Pcm::Signed16(data) if data.as_ref() == [0, 0]));
                    assert_eq!(pcm.len(), 1);
                    assert_eq!(pcm.sample(0), 0.);
                } else {
                    assert!((0..pcm.len()).any(|i| pcm.sample(i) != 0.), "{id}");
                }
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
    let mut canvas = Canvas::mobile()?;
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

// 两个设备测试共用静音回调的信号，禁止同时采集。
static DEVICE_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 用真实窗口提交入口验证音乐、点击和怪物命中音都能到达本机设备回调。采样后清零，不向扬声器播放。
#[test]
#[ignore]
fn silent_device() -> Result<()> {
    use std::sync::atomic::Ordering;
    let _guard = DEVICE_TEST.lock().unwrap();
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
        "DRAGONMAN_DIE",
        "EVILTOWER_UI_OPEN_03",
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

/// 在已持续输出静音的设备上测量命令到达回调的耗时，保留设备本身的调度差异。
#[test]
#[ignore]
fn weapon_device_latency() -> Result<()> {
    use std::{
        sync::atomic::Ordering,
        thread::sleep,
        time::{Duration, Instant},
    };
    let _guard = DEVICE_TEST.lock().unwrap();
    let mut assets = Assets::open(root())?;
    let mut scene = Scene::from_document(
        "audio",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let mut output = Output::open(root())?;
    for tag in ["R_BEAMSWDA", "R_BEAMSWDA_HIT"] {
        let mut elapsed = vec![];
        for _ in 0..5 {
            // 等待上个样本完全播完，不让尾音触发下一次测量。
            sleep(Duration::from_millis(500));
            device::SIGNAL.store(false, Ordering::Relaxed);
            scene.audio.commands.push(Command::Play {
                tag: tag.into(),
                group: Group::Object(1, -1),
                x: None,
            });
            let start = Instant::now();
            output.submit(&mut scene);
            while !device::SIGNAL.load(Ordering::Relaxed) {
                ensure!(start.elapsed() < Duration::from_secs(5), "{tag}");
                sleep(Duration::from_millis(1));
            }
            elapsed.push(start.elapsed().as_micros());
        }
        println!("{tag} callback_us={elapsed:?}");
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
        ("passiveobject/monster/evileye/attackinfo/evileyequake.atk", "LASER_HIT", true),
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
    // BEAD70 的原包缺项仍有 XML 声明，结束请求时不占用声音槽，也不影响后续播放。
    assert!(matches!(audio.tags["HEXA_BREAK"].kind, Kind::Unavailable));
    audio.play("HEXA_BREAK", owner, None)?;
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().all(|&v| v == 0.));
    audio.play("SSTAR_DMG", owner, None)?;
    assert!(samples(&mut audio, RATE as usize)?.iter().flatten().any(|s| s.abs() > 0.001));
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

/// 堕落之殿的原始样本逐个交给混音器，随机组中的每个已定义子项均单独验证。
#[test]
fn fallen_gbl_audio() -> Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join("gbl-audio.json"))?)?;
    let mut audio = AudioProcessor::open(root())?;
    let owner = Group::Object(1, -1);
    let mut count = 0;
    for id in serde_json::from_value::<Vec<String>>(manifest["tags"].clone())? {
        let tag = audio.tags.get(&id).with_context(|| format!("未挂载 {id}"))?;
        let frames = match &tag.kind {
            Kind::Random(_) | Kind::Group(_) => continue,
            Kind::Effect(pcm) | Kind::Ambient(pcm, ..) => {
                let pcm = pcm.read()?;
                pcm.len()
            }
            _ => anyhow::bail!("无效的堕落之殿音效 {id}"),
        };
        audio.play(&id, owner, None)?;
        let pcm = samples(&mut audio, frames)?;
        assert!(pcm.iter().flatten().any(|s| *s != 0.), "{id}");
        audio.stop(owner);
        count += 1;
    }
    assert!(count > 0);
    Ok(())
}

/// 读取 BloodLink 动作中的原始标签，逐个核对混音，并验证整组动作声音均能挂载。
#[test]
fn monster_action_audio() -> Result<()> {
    let assets = Assets::open(root())?;
    let raw = assets.pvf.read("monster/newmonsters/gbl/ladyzealot/action/bloodlink.act")?;
    let doc = dnf_game::action::playback_document(&raw)?;
    let motion = dnf_game::action::Motion::playback(&doc)?;
    let mut audio = AudioProcessor::open(root())?;
    let owner = Group::Object(1, -1);
    assert!(motion.sound_tags().any(|s| s == "RESERCHER_SKILL"));
    // 5E8919 和 5E7C78 分别在附加建立及到期伤害时播放。
    for tag in motion.sound_tags().chain(["AURA_ICE_SET", "AURA_ICE_DMG"]) {
        audio.play(tag, owner, None)?;
        assert!(samples(&mut audio, RATE as usize)?.iter().flatten().any(|s| s.abs() > 0.001), "{tag}");
        audio.stop(owner);
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join("monster-action-audio.json"))?)?;
    for tag in serde_json::from_value::<Vec<String>>(manifest["roots"].clone())? {
        audio.play(&tag, owner, None)?;
        audio.stop(owner);
    }
    Ok(())
}

/// 对两名施法者的同号血柱分别停止，离线混音中不再重启已停止声组。
#[test]
fn berserker_column_sound() -> Result<()> {
    // Cast2 与 CompleteSword2 的标签必须分别成功解码，并在角色组混出非静音样本。
    for tag in ["B_START", "W_SPIRITS_FLASH"] {
        let mut mixer = AudioProcessor::open(root())?;
        mixer.play(tag, Group::Object(1, -1), None)?;
        assert!(samples(&mut mixer, RATE as usize)?.iter().flatten().any(|v| v.abs() > 0.001), "{tag}");
    }
    let mut mixer = AudioProcessor::open(root())?;
    let a = Group::Passive(1, 1, 10000);
    let b = Group::Passive(2, 1, 10000);
    for group in [a, b] {
        mixer.play("B_FIRE_COLUMN_LOOP", group, Some(0))?;
    }
    let active = |m: &AudioProcessor, group| {
        m.voices.iter().any(|v| v.request.group == group)
            || m.pending.iter().any(|(_, r)| r.group == group)
    };
    assert!(active(&mixer, a) && active(&mixer, b));
    mixer.apply(Command::Stop(a))?;
    assert!(!active(&mixer, a) && active(&mixer, b));
    mixer.apply(Command::StopPassive(2))?;
    assert!(!active(&mixer, b));
    assert!(samples(&mut mixer, RATE as usize)?.iter().flatten().all(|&v| v == 0.));
    Ok(())
}

/// 6802 的入场动作在第 0、1、3 帧播放三个事件，走客户端实际声音库及随机子项。
#[test]
fn screaming_cave_buffalo_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    for tag in ["R_ROBBER_ATK", "R_ROBBER_HOE", "ROBBER_HOE_STUCK"] {
        audio.play(tag, Group::Passive(21, 44, 16), Some(320))?;
    }
    Ok(())
}

/// 两只机器人的十七组独立，十九组只播一次，最后一只注销和切房都清空延迟项。
#[test]
fn vilmark_alarm_audio() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    let ids = [[0x211, 11], [0x211, 22]];
    for id in ids {
        scene.object_sound_group(id, 200, 17, Some("ROBOT_CLICK_LOOP"));
    }
    assert!(scene.room_loop(19, Some("ROBOT_ALERT_LOOP")));
    assert!(!scene.room_loop(19, Some("ROBOT_ALERT_LOOP")));
    for command in scene.drain() {
        audio.apply(command)?;
    }
    let active = |audio: &AudioProcessor, group| {
        audio.voices.iter().any(|v| v.request.group == group)
            || audio.pending.iter().any(|(_, r)| r.group == group)
    };
    assert!(
        samples(&mut audio, RATE as usize)?
            .iter()
            .flatten()
            .any(|s| s.abs() > 0.001)
    );
    for (i, id) in ids.into_iter().enumerate() {
        let group = Group::Object(SceneAudio::apc_owner(id), 17);
        assert!(active(&audio, group));
        assert!(active(&audio, Group::Room(19)));
        scene.object_sound_group(id, 200, 17, None);
        if i == 1 {
            assert!(scene.room_loop(19, None));
        }
        for command in scene.drain() {
            audio.apply(command)?;
        }
        assert!(!active(&audio, group));
    }
    assert!(!active(&audio, Group::Room(19)));
    scene.room_loop(19, Some("ROBOT_ALERT_LOOP"));
    scene.object_sound_group(ids[0], 200, 17, Some("ROBOT_CLICK_LOOP"));
    for command in scene.drain() {
        audio.apply(command)?;
    }
    audio.enter_scene(&[], 200, true)?;
    assert!(!active(&audio, Group::Room(19)));
    assert!(!active(
        &audio,
        Group::Object(SceneAudio::apc_owner(ids[0]), 17)
    ));
    Ok(())
}

/// 魔剑受击声经带对象身份、横坐标和非循环组号的实际播放入口混音。
#[test]
fn screaming_cave_sword_damage_mix() -> Result<()> {
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    scene.object_sound_group([0x211, 11], 320, -1, Some("SWD_GUARDED"));
    for command in scene.drain() {
        audio.apply(command)?;
    }
    assert!(
        samples(&mut audio, RATE as usize)?
            .iter()
            .flatten()
            .any(|v| v.abs() > 0.001)
    );
    Ok(())
}

/// 8116 风暴和雪域其他资源中没有定义的名称应走查表失败，未挂载的有效声音仍须报错。
#[test]
fn charnak_missing_audio() -> Result<()> {
    let assets = Assets::open(root())?;
    let raw = assets
        .pvf
        .read("passiveobject/actionobject/monster/action/storm.act")?;
    let doc = dnf_game::action::playback_document(&raw)?;
    let motion = dnf_game::action::Motion::playback(&doc)?;
    assert!(motion.sound_tags().any(|s| s == "WINDSHIELD"));
    let mut audio = AudioProcessor::open(root())?;
    let group = Group::Object(11, -1);
    for name in motion.sound_tags().chain([
        "TREBUCHET",
        "R_BOMB_HITT",
        "R_STICK_HIT",
        "ESIL_DIE",
        "R_RIKU_ATK",
        "SKASA_MEET",
    ]) {
        audio.play(name, group, None)?;
        assert!(
            audio.voices.is_empty() && audio.pending.is_empty(),
            "{name}"
        );
    }
    assert!(audio.play("CHARNAK_UNKNOWN_TEST", group, None).is_err());
    // BEB950 先抽签后查子项。保持 XML 的 34、33、33，最后一段不能重抽前两个 WAV。
    for roll in [1, 34, 35, 67, 68, 100] {
        let seed = (0..10000)
            .find(|&s| AudioRandom(s).next() % 100 + 1 == roll)
            .unwrap();
        audio.random = AudioRandom(seed);
        audio.play("R_SLOTUR_DIE", group, None)?;
        if roll <= 67 {
            let name = if roll <= 34 {
                "SLOTUR_DIE_01"
            } else {
                "SLOTUR_DIE_02"
            };
            assert_eq!(audio.voices.len(), 1);
            assert!(Arc::ptr_eq(&audio.voices[0].request.tag, &audio.tags[name]));
            assert!(
                samples(&mut audio, RATE as usize)?
                    .iter()
                    .flatten()
                    .any(|v| v.abs() > 0.001)
            );
        } else {
            assert!(audio.voices.is_empty() && audio.pending.is_empty());
        }
        audio.stop(group);
    }
    // 48053 的落雪有独立有效声音，缺失的其他名称不能干扰该对象的混音。
    audio.play("R_SNOW_SLIDE", group, None)?;
    assert!(
        samples(&mut audio, RATE as usize)?
            .iter()
            .flatten()
            .any(|v| v.abs() > 0.001)
    );
    Ok(())
}

/// 用原始循环样本跨过首轮播放，核对角色停组、物件停组及同号物件所属玩家退出。
#[test]
fn fighter_grappler_loop_audio() -> Result<()> {
    use dnf_game::{
        action::Command as ObjectCommand, character::runtime_resources::ActionOutput,
        jobs::player::PlayerCharacter,
    };
    let pvf = dnf_pvf::Archive::open(root().join("Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [180., 60., 0.], 0, 0, 60, 4)?;
    let mut audio = AudioProcessor::open(root())?;
    let mut scene = SceneAudio::default();
    scene.listener = 180;
    for storm in [false, true] {
        let group = |owner| {
            if storm {
                Group::Passive(owner, 7, 10000)
            } else {
                Group::Object(owner, 19)
            }
        };
        for owner in [11, 12] {
            if storm {
                p.objects.outputs.push((
                    7,
                    p.runtime.position(),
                    true,
                    ObjectCommand::MotionSound(10000, Some("GIGANTIC_TYPHOON_LOOP".into())),
                ));
            } else {
                p.runtime
                    .resources
                    .outputs
                    .push(ActionOutput::StatusLoop("SPIRE_SPIN_LOOP".into(), 19));
            }
            scene.actor(owner, &mut p);
            for cmd in scene.drain() {
                audio.apply(cmd)?;
            }
        }
        let mixed = samples(&mut audio, RATE as usize * 5)?;
        assert!(
            mixed
                .iter()
                .rev()
                .take(RATE as usize)
                .flatten()
                .any(|s| s.abs() > 0.001)
        );
        if storm {
            p.objects.outputs.push((
                7,
                p.runtime.position(),
                true,
                ObjectCommand::MotionSound(10000, None),
            ));
        } else {
            p.runtime
                .resources
                .outputs
                .push(ActionOutput::StopSoundGroup(19));
        }
        scene.actor(11, &mut p);
        for cmd in scene.drain() {
            audio.apply(cmd)?;
        }
        let playing = |g| {
            audio.voices.iter().any(|v| v.request.group == g)
                || audio.pending.iter().any(|(_, r)| r.group == g)
        };
        assert!(!playing(group(11)) && playing(group(12)));
        scene.stop_actor_loops(12);
        for cmd in scene.drain() {
            audio.apply(cmd)?;
        }
        assert!(audio.voices.is_empty() && audio.pending.is_empty());
        assert!(
            samples(&mut audio, RATE as usize)?
                .iter()
                .flatten()
                .all(|s| *s == 0.)
        );
    }
    Ok(())
}

/// 故意扣住预读结果，覆盖单、双声道 8 位、半速插值和 16 位环境音，比较起音、接缝和结尾每个采样。
#[test]
fn realtime_wave_handoff() -> Result<()> {
    use std::time::{Duration, Instant};
    let mut expected = AudioProcessor::open(root())?;
    let mut live = AudioProcessor::open(root())?;
    live.realtime()?;
    for tag in ["SHU_DIE", "DRAGONMAN_DIE", "ICEPALACE_AMB", "EVILTOWER_UI_OPEN_03"] {
        let group = Group::Object(17, 3);
        for mixer in [&mut expected, &mut live] {
            mixer.random = AudioRandom(0);
            mixer.play(tag, group, None)?;
        }
        let tail = live.voices[0].tail.take().context("测试要求长音效")?;
        let first = RATE as usize / 10;
        let rest = live.voices[0].frames - live.voices[0].cursor - first;
        assert_eq!(samples(&mut live, first)?, samples(&mut expected, first)?, "{tag}");
        let start = Instant::now();
        while tail.ready().is_none() {
            ensure!(start.elapsed() < Duration::from_secs(5), "{tag}");
            std::thread::sleep(Duration::from_millis(1));
        }
        live.voices[0].tail = Some(tail);
        let actual = samples(&mut live, rest)?;
        let reference = samples(&mut expected, rest)?;
        assert_eq!(actual.iter().position(|v| v != &[0.; 2]), reference.iter().position(|v| v != &[0.; 2]));
        assert!(actual == reference, "{tag}");
        assert_eq!(live.late_samples, 0);
        live.stop(group);
        expected.stop(group);
    }
    Ok(())
}

/// 快速切图和退出不能让旧曲目的异步结果覆盖新场景，同曲继续播放，恢复时不补播短音。
#[test]
fn realtime_music_and_cancellation() -> Result<()> {
    use std::time::{Duration, Instant};
    let mut audio = AudioProcessor::open(root())?;
    audio.realtime()?;
    let select = ["M_CHARACTER_SELECT".to_owned()];
    let other = ["M_HELLMONSTER".to_owned()];
    audio.set_scene(&other, 0)?;
    audio.set_scene(&select, 0)?;
    audio.set_scene(&[], 0)?;
    assert!(audio.next_music.is_none() && audio.music.is_none());
    audio.set_scene(&other, 0)?;
    audio.set_scene(&select, 0)?;
    let start = Instant::now();
    while audio.next_music.is_some() {
        audio.mix(&mut [[0.; 2]; 64])?;
        ensure!(start.elapsed() < Duration::from_secs(5), "预读超时");
        std::thread::sleep(Duration::from_millis(1));
    }
    let tag = &audio.tags[&select[0]];
    assert!(Arc::ptr_eq(&audio.music.as_ref().context("换曲失败")?.tag, tag));
    let index = audio.music.as_ref().unwrap().index;
    audio.set_scene(&other, 0)?;
    audio.set_scene(&select, 0)?;
    assert!(audio.next_music.is_none());
    assert_eq!(audio.music.as_ref().unwrap().index, index);
    audio.play("DRAGONMAN_DIE", Group::Interface, None)?;
    audio.play("FIRESOUL_01_LOOP", Group::Object(1, 16), None)?;
    audio.discard_transients();
    assert!(audio.voices.len() + audio.pending.len() > 0);
    audio.stop(Group::Object(1, 16));
    assert!(audio.voices.is_empty() && audio.pending.is_empty());
    Ok(())
}

/// 本机设备反复挂起与重建，重复通知保持幂等，挂起时的单次声音不能留到恢复后才响。
#[cfg(not(target_env = "ohos"))]
#[test]
#[ignore]
fn silent_device_reconnect() -> Result<()> {
    use std::{sync::atomic::Ordering, thread::sleep, time::{Duration, Instant}};
    let _guard = DEVICE_TEST.lock().unwrap();
    let mut assets = Assets::open(root())?;
    let mut scene = Scene::from_document(
        "audio",
        Document { encoding: "utf-8-bom", controls: vec![] },
        &mut assets,
    )?;
    let mut output = Output::open(root())?;
    for _ in 0..3 {
        output.set_active(false);
        output.set_active(false);
        device::SIGNAL.store(false, Ordering::Relaxed);
        scene.audio.play("DRAGONMAN_DIE");
        output.submit(&mut scene);
        assert!(scene.audio.drain().is_empty());
        output.set_active(true);
        output.set_active(true);
        sleep(Duration::from_millis(150));
        assert!(!device::SIGNAL.load(Ordering::Relaxed));
        scene.audio.play("CLICK_BUTTON2");
        output.submit(&mut scene);
        let start = Instant::now();
        while !device::SIGNAL.load(Ordering::Relaxed) {
            ensure!(start.elapsed() < Duration::from_secs(2), "重建设备后没有信号");
            sleep(Duration::from_millis(1));
        }
    }
    Ok(())
}

/// 对称号表情的随机组和每个实际子项分别走离线混音，避免仅有标签或命令而没有声音。
#[test]
fn equipment_title_mixer() -> Result<()> {
    let mut mixer = AudioProcessor::open(root())?;
    let assets = Assets::open(root())?;
    let table = dnf_pvf::emoticon::EmoticonTypeTags::load(&assets.pvf)?;
    let mut children = std::collections::BTreeSet::new();
    for row in &table.entries[30..40] {
        let Kind::Random(items) = &mixer.tags[&row.sound].kind else {
            anyhow::bail!("missing title sound group {}", row.sound);
        };
        children.extend(items.iter().map(|item| item.tag.clone()));
        let mut events = SceneAudio::default();
        events.play(&row.sound);
        for command in events.drain() {
            mixer.apply(command)?;
        }
        let n = mixer.voices.first().context("missing title voice")?.frames;
        assert!(samples(&mut mixer, n)?.iter().flatten().any(|v| v.abs() > 0.001), "{}", row.sound);
        assert!(mixer.voices.is_empty());
    }
    assert_eq!(children.len(), 31);
    for tag in children {
        mixer.play(&tag, Group::Interface, None)?;
        let n = mixer.voices.first().with_context(|| tag.clone())?.frames;
        assert!(samples(&mut mixer, n)?.iter().flatten().any(|v| v.abs() > 0.001), "{tag}");
        assert!(mixer.voices.is_empty());
    }
    Ok(())
}
