use std::{
    env, fs,
    io::{self, Write},
};

use anyhow::{Context, Result, bail, ensure};
use dnf_npk::{Archive, img::Image, normalize_path};
use serde::Serialize;
use sha2::{Digest, Sha256};

mod npk_report;

const USAGE: &str = "npk-tool <command> <npk-or-directory> [arguments]\n\
  info <npk>                         Archive length and entry count\n\
  list <npk> [prefix]                 Directory JSON, preserving original name bytes\n\
  extract <npk> <virtual-path> <out>   Exact entry bytes, never overwrite\n\
  img <npk> <virtual-path>            IMG metadata and all frame records\n\
  frame <npk> <virtual-path> <index>   Resolve/decode one frame and report pixel SHA256\n\
  pixels <npk> <virtual-path> <index> <out>  Raw source-format pixels, never overwrite\n\
  scan <directory>                   All NPK entries and IMG metadata; per-pack pixel samples\n\
scan prints complete JSON and exits 1 if any source entry fails. No repairs.\n";

/// 处理命令行错误并返回非零状态，不把解析错误变成 panic。
fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

/// 向标准输出写入可供 Python 独立比较的 UTF-8 JSON。
fn json(value: &impl Serialize) -> Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer_pretty(&mut output, value)?;
    writeln!(output)?;
    Ok(())
}

/// 创建用户指定的单一输出文件，禁止覆盖或按虚拟名称自动创建磁盘路径。
fn write_new(path: &str, data: &[u8]) -> Result<()> {
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .context("create output (existing files are not overwritten)")?;
    output.write_all(data)?;
    Ok(())
}

/// 分派 NPK 与 IMG 命令，所有解析失败均保持原始错误。
fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] || args == ["-h"] {
        print!("{USAGE}");
        return Ok(());
    }
    let expected = match args[0].as_str() {
        "info" | "scan" => 2..=2,
        "list" => 2..=3,
        "img" => 3..=3,
        "extract" | "frame" => 4..=4,
        "pixels" => 5..=5,
        command => bail!("unknown command: {command}\n{USAGE}"),
    };
    ensure!(
        expected.contains(&args.len()),
        "invalid command arguments\n{USAGE}"
    );
    if args[0] == "scan" {
        let report = npk_report::scan(std::path::Path::new(&args[1]))?;
        json(&report)?;
        ensure!(
            report.errors.is_empty(),
            "{} source diagnostics; no compatibility applied",
            report.errors.len()
        );
        return Ok(());
    }
    let mut archive = Archive::open(&args[1])?;
    match args[0].as_str() {
        "info" => json(
            &serde_json::json!({"bytes":archive.length(),"entries":archive.entries().len(),"filename_encoding":"cp949"}),
        ),
        "list" => {
            let prefix = normalize_path(args.get(2).map_or("", String::as_str));
            json(
                &archive
                    .entries()
                    .iter()
                    .filter(|e| normalize_path(&e.path).starts_with(&prefix))
                    .collect::<Vec<_>>(),
            )
        }
        "extract" => write_new(&args[3], &archive.read(&args[2])?),
        "img" | "frame" | "pixels" => {
            let raw = archive.read(&args[2])?;
            let image = Image::parse(&raw)?;
            if args[0] == "img" {
                return json(&image);
            }
            let index: usize = args[3]
                .parse()
                .context("frame index must be an unsigned integer")?;
            let (resolved, frame) = image.resolve(index)?;
            let pixels = image.decode_frame(index)?;
            if args[0] == "pixels" {
                return write_new(
                    &args[4],
                    &pixels.context("empty frame has no drawable pixel body")?,
                );
            }
            json(
                &serde_json::json!({"index":index,"resolved":resolved,"frame":image.frames()[index],
                "color":frame.color,"empty":frame.empty,"pixel_bytes":pixels.as_ref().map(Vec::len),
                "pixel_sha256":pixels.as_ref().map(|data| format!("{:x}", Sha256::digest(data)))}),
            )
        }
        _ => unreachable!(),
    }
}
