//! 离线检查声音标签或台词。仅使用客户端混音器和宽屏画布，不打开设备或窗口。
use dnf_client::audio::{AudioProcessor, Group, RATE};
use std::{io, path::Path};

// 直接引用游戏的私有气泡实现，沿用原有接口可见性和公共绘制方法。
#[cfg(not(test))]
use dnf_client::{assets, font, layout, scene};
#[cfg(not(test))]
#[path = "../src/game_ui/balloon.rs"]
mod balloon;

/// 检查两类气泡的词条、首帧绘制、三秒回收。每句在独立场景中显示。
#[cfg(not(test))]
fn balloons() -> anyhow::Result<()> {
    use dnf_client::{assets::Assets, canvas::Canvas, font::Font, scene::Scene};
    use dnf_pvf::{character::TextValue, ui::Document};
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut blank = Canvas::desktop()?;
    anyhow::ensure!((blank.width, blank.height) == (854, 480));
    let mut baseline = false;
    let requests: Vec<(String, String, String)> = serde_json::from_reader(io::stdin().lock())?;
    for (kind, key, expected) in requests {
        let value = if key.starts_with('<') {
            TextValue::reference(&key)?
        } else {
            TextValue::Literal { text: key }
        };
        let line = assets.optional_script_text(&value)?;
        anyhow::ensure!(
            line.as_deref().unwrap_or("") == expected,
            "词条不一致 {value:?}"
        );
        let Some(text) = line.filter(|s| !s.is_empty()) else {
            println!("无正文");
            continue;
        };
        let mut scene = Scene::from_document(
            "balloon",
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        if !baseline {
            scene.render(&mut assets, &mut font, &mut blank)?;
            baseline = true;
        }
        // 局部重绘依赖画布已有的绘制记录，每个首帧都用新画布和同一空场景对比。
        let mut frame = Canvas::desktop()?;
        let mut bubble = balloon::MessageBalloon::default();
        bubble.show(&text);
        anyhow::ensure!(bubble.update(0));
        let head = [frame.width as i32 / 2, frame.height as i32 / 2];
        let name = if kind == "APC" {
            bubble.draw(&mut scene, &mut assets, &mut font, 1, head)?;
            "balloon:1:text:0"
        } else {
            bubble.draw_object(&mut scene, &mut assets, &mut font, [1, 1], head)?;
            "balloon:1:1:text:0"
        };
        scene.render(&mut assets, &mut font, &mut frame)?;
        if scene.find_all(name).is_empty() || frame.pixels == blank.pixels {
            println!("未绘制");
        } else {
            println!("已绘制");
        }
        anyhow::ensure!(!bubble.update(2999) && bubble.update(3000) && bubble.empty());
    }
    Ok(())
}

/// 每个标签使用独立的对象组，记录两秒窗口内首个非零样本，保留错误原文。
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(test))]
    if std::env::args().nth(1).as_deref() == Some("--balloons") {
        return Ok(balloons()?);
    }
    let mut audio = AudioProcessor::open(Path::new("dnf-client"))?;
    let mut pcm = [[0.; 2]; 1024];
    for (index, line) in io::stdin().lines().enumerate() {
        let name = line?;
        let group = Group::Object(index.try_into()?, -1);
        let result = audio.play(&name, group, None).and_then(|_| {
            let limit = RATE as usize * 2;
            for start in (0..limit).step_by(pcm.len()) {
                let length = (limit - start).min(pcm.len());
                audio.mix(&mut pcm[..length])?;
                if let Some(i) = pcm[..length].iter().position(|p| *p != [0.; 2]) {
                    return Ok(Some(start + i));
                }
            }
            Ok(None)
        });
        match result {
            Err(e) => println!("{name}\t错误\t{e:#}"),
            Ok(Some(start)) => println!("{name}\t有信号\t{start}"),
            Ok(None) => println!("{name}\t窗口内无信号\t"),
        }
        audio.stop(group);
    }
    Ok(())
}
