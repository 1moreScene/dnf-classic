//! 角色页面与 UI 预览入口；离屏模式和窗口模式共用资源、输入和像素代码。
#![cfg_attr(all(windows, feature = "packaged"), windows_subsystem = "windows")]
#[cfg(all(feature = "packaged", any(windows, target_os = "macos")))]
mod release_log;
use dnf_client::{assets, canvas, font, scene};

use anyhow::{Context, Result, bail, ensure};
use assets::Assets;
use canvas::Canvas;
use font::Font;
use scene::Scene;
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

/// 分派角色窗口、UI 预览、离屏截图、全 UI 检查及字体样式样本命令。
fn run() -> Result<()> {
    #[cfg(all(feature = "packaged", target_os = "macos"))]
    fs::create_dir_all(dnf_protocol::macos_data_dir().context("missing HOME")?)?;
    // 窗口后端从进程参数读取 --gpu，各场景只解析自己的选项。
    #[cfg(not(target_os = "ios"))]
    let args: Vec<_> = env::args().skip(1).filter(|arg| arg != "--gpu").collect();
    // 忽略 UIKit 和调试器注入的启动参数，固定读取随应用签名的只读资源。
    #[cfg(target_os = "ios")]
    let args = vec!["--characters".to_owned(), "--assets".to_owned(),
        env::current_exe()?.with_file_name("dnf-client").to_str().context("invalid iOS bundle path")?.to_owned()];
    // 直接从资源管理器或其他目录启动安装版时，资源与可执行文件相邻。
    #[cfg(feature = "packaged")]
    if !args.iter().any(|arg| arg == "--assets") {
        let root = env::current_exe()?.with_file_name("dnf-client");
        #[cfg(target_os = "macos")]
        let root = match root.parent().and_then(|dir| dir.parent()) {
            Some(contents) if contents.ends_with("Contents") => contents.join("Resources/dnf-client"),
            _ => root,
        };
        let mut options = args;
        if options.is_empty() {
            options.push("--characters".into());
        }
        options.push("--assets".into());
        options.push(root.to_str().context("invalid installation path")?.to_owned());
        return dispatch(options);
    }
    dispatch(args)
}

/// 按原有命令行选项选择客户端运行模式。
fn dispatch(args: Vec<String>) -> Result<()> {
    #[cfg(any(not(feature = "packaged"), feature = "probe"))]
    if args
        .iter()
        .any(|value| value == "--action-test" || value == "--hit-test")
    {
        return dnf_client::action_test::run_cli(&args);
    }
    if args.iter().any(|value| value == "--town") {
        return dnf_client::town::run_cli(&args);
    }
    if args.is_empty() || args.iter().any(|value| value == "--characters") {
        return dnf_client::characters::run_cli(&args);
    }
    let mut root = PathBuf::from("dnf-client");
    let mut path = "ui/simpleid/simpleidmylimitpopup.ui".to_owned();
    let mut screenshot = None;
    let mut all = None;
    let mut font_sample = None;
    let mut smoke = false;
    let mut events = None;
    let mut inspect = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" => {
                println!(
                    "dnf-client [--gpu] [--assets dnf-client] [--ui virtual-path] [--events input.json] [--inspect | --screenshot new.png | --render-all new-directory | --font-sample new.png | --window-smoke]"
                );
                return Ok(());
            }
            "--assets" | "--ui" | "--screenshot" | "--render-all" | "--font-sample"
            | "--events" => {
                let value = args.get(i + 1).context("missing option value")?;
                match args[i].as_str() {
                    "--assets" => root = value.into(),
                    "--ui" => path = value.clone(),
                    "--screenshot" => screenshot = Some(PathBuf::from(value)),
                    "--render-all" => all = Some(PathBuf::from(value)),
                    "--events" => events = Some(PathBuf::from(value)),
                    _ => font_sample = Some(PathBuf::from(value)),
                };
                i += 1;
            }
            "--window-smoke" => smoke = true,
            "--inspect" => inspect = true,
            other => bail!("unknown option {other}"),
        }
        i += 1;
    }
    ensure!(
        usize::from(screenshot.is_some())
            + usize::from(all.is_some())
            + usize::from(font_sample.is_some())
            + usize::from(smoke)
            + usize::from(inspect)
            <= 1,
        "choose one output mode"
    );
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    if let Some(output) = font_sample {
        canvas.begin_frame();
        canvas.clear(0x51434d);
        for (i, (bold, outline)) in [(false, false), (true, false), (false, true), (true, true)]
            .into_iter()
            .enumerate()
        {
            font.draw(
                &mut canvas,
                "던전앤파이터 DNF 60 0123456789",
                30,
                35 + i as i32 * 50,
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 580,
                    alignment: 0,
                    bold,
                    outline,
                    line_limit: 1,
                    rgba: [255, 255, 255, 255],
                },
            )?;
        }
        canvas.finish_frame();
        canvas.save(&output)?;
        return Ok(());
    }
    if let Some(output) = all {
        ensure!(!output.exists(), "render output directory already exists");
        fs::create_dir_all(&output)?;
        let paths: Vec<_> = assets
            .pvf
            .entries()
            .iter()
            .filter(|e| e.path.ends_with(".ui"))
            .map(|e| e.path.clone())
            .collect();
        let mut reports = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            let mut scene = Scene::new(path, &mut assets)?;
            scene.enable_wide_preview();
            reports.push(scene.render(&mut assets, &mut font, &mut canvas)?);
            canvas.save(&output.join(format!("{i:02}.png")))?;
        }
        let mut stdout = io::stdout().lock();
        serde_json::to_writer_pretty(&mut stdout, &reports)?;
        writeln!(stdout)?;
        return Ok(());
    }
    let mut scene = Scene::new(&path, &mut assets)?;
    scene.enable_wide_preview();
    let mut clipboard = None;
    if let Some(input) = events {
        ensure!(
            screenshot.is_some() || inspect,
            "--events requires --screenshot or --inspect"
        );
        let commands: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(input)?)?;
        clipboard = Some(dnf_client::replay::execute(
            &mut scene,
            &mut assets,
            &mut font,
            &mut canvas,
            &commands,
        )?);
    }
    if screenshot.is_some() || inspect {
        let report = scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(output) = screenshot {
            canvas.save(&output)?;
        }
        let mut output = serde_json::to_value(report)?;
        if let Some(clipboard) = clipboard {
            output["clipboard"] = clipboard.into();
        }
        serde_json::to_writer_pretty(io::stdout(), &output)?;
        return Ok(());
    }
    let frames = dnf_client::window::open(assets, font, scene, canvas, smoke, None)?;
    if smoke {
        println!("window_smoke: presented {frames} frame(s)");
    }
    Ok(())
}

/// 统一报告资源、解析或窗口错误，不发生隐式字体和图片回退。
fn main() {
    #[cfg(all(feature = "packaged", any(windows, target_os = "macos")))]
    if let Err(error) = release_log::init() {
        eprintln!("无法打开客户端日志 {error}");
    }
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
