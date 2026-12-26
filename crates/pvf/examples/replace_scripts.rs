//! 按清单一次替换已有脚本。原归档及其他条目保持不变。
use anyhow::{ensure, Context, Result};
use dnf_pvf::Archive;
use std::{env, fs, io::Write, path::PathBuf};

/// 先解包复查替换结果，输出路径必须尚不存在。
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let src = args.next().context("缺少原归档")?;
    let dir = args.next().context("缺少替换目录")?;
    let dest = args.next().context("缺少输出路径")?;
    let pvf = Archive::open(&src, &Default::default())?;
    let list = fs::read_to_string(dir.join("files.txt"))?;
    let mut changes = Vec::new();
    for (i, path) in list.lines().enumerate() {
        changes.push((path, fs::read(dir.join(i.to_string()))?));
    }
    ensure!(!changes.is_empty());
    let refs: Vec<_> = changes.iter().map(|(p,b)| (*p,b.as_slice())).collect();
    let bytes = pvf.replace(&refs)?;
    let check = Archive::from_bytes(bytes.clone(), &Default::default())?;
    for (path, raw) in refs {
        ensure!(check.read(path)? == raw, "复读不一致 {path}");
    }
    fs::OpenOptions::new().write(true).create_new(true).open(dest)?.write_all(&bytes)?;
    Ok(())
}
