//! 无窗口检查公共场景动画接口及资源引用，不操作系统桌面。
use anyhow::Result;
use dnf_client::{assets::Assets, canvas::Canvas, font::Font, scene::Scene};
use dnf_pvf::ui::{Control, Document, Parameters};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{self, Read},
    path::Path,
    sync::Arc,
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Advance {
        milliseconds: u64,
    },
    Play {
        playing: bool,
        restart: bool,
    },
    Seek {
        frame: usize,
    },
    Sync {
        path: String,
        frame: i32,
        mirrored: bool,
        scale: f32,
    },
    Destroy,
}
#[derive(Deserialize)]
struct Case {
    path: String,
    game_clock: bool,
    #[serde(default)]
    visible: bool,
    pvf_path: Option<String>,
    operations: Vec<Operation>,
}

/// 同一真实 ANI 分别驱动游戏绑定和普通 UI 实例，报告实际帧与共享声明的持有数。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut canvas = Canvas::new(4, 4)?;
    let mut output = Vec::new();
    for case in cases {
        let mut assets = Assets::open(Path::new("dnf-client"))?;
        let mut font = Font::new(assets.font()?)?;
        if let Some(path) = case.pvf_path {
            assets.pvf = dnf_pvf::Archive::open(path, &Default::default())?.into();
        }
        let clip = assets.game_animation(&case.path)?;
        let baseline = Arc::strong_count(&clip);
        let document = Document {
            encoding: "programmatic",
            controls: vec![Control::new(
                "actor-body",
                [0, 0],
                Parameters::Animation { path: case.path },
            )?],
        };
        let mut scene = Scene::from_document("animation-lifecycle", document, &mut assets)?;
        let id = scene.find("actor-body")?;
        // 普通 UI 动画在首次可见绘制时启动，游戏时钟可在隐藏时推进。
        scene.set_visible(id, case.visible)?;
        if case.game_clock {
            scene.use_game_animation(id, &mut assets, true)?;
        }
        scene.render(&mut assets, &mut font, &mut canvas)?;
        scene.drain_events();
        let mut trace = Vec::new();
        for operation in case.operations {
            let mut error = None;
            match operation {
                Operation::Advance { milliseconds } => scene.advance(milliseconds),
                Operation::Play { playing, restart } => {
                    scene.play_animation(id, playing, restart)?
                }
                Operation::Seek { frame } => scene.seek_animation(id, frame)?,
                Operation::Sync {
                    path,
                    frame,
                    mirrored,
                    scale,
                } => {
                    let mut clock =
                        dnf_game::animation::CNRDAnimation::new(assets.game_animation(&path)?, 0)?;
                    clock.seek_to_frame(frame, 0)?;
                    clock.advance(0)?;
                    error = scene
                        .sync_game_animation(id, &clock, mirrored, scale)
                        .err()
                        .map(|error| error.to_string());
                }
                Operation::Destroy => scene.destroy(id)?,
            }
            let report = scene.render(&mut assets, &mut font, &mut canvas)?;
            trace.push(json!({"alive":report.states[id.index()].alive,"animation":report.states[id.index()].animation,
                "clip_references":Arc::strong_count(&clip),"events":scene.drain_events(),"error":error}));
        }
        output.push(json!({"baseline":baseline,"trace":trace}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
