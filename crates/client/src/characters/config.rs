//! CNRDConfigFile 的角色段。只读写 SKILL COMMAND SEAL，保留同文件内其它配置。
use anyhow::{Context, Result, ensure};
use dnf_game::character::runtime::CharacterRuntime;
use dnf_protocol::{Character, nudp::crc32};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const KEY: &str = "SKILL COMMAND SEAL";
// B2DDC0 遍历技能编号，数量与快捷栏槽数无关。
const COUNT: usize = 0xde;

pub(super) struct CNRDConfigFile {
    path: PathBuf,
    section: String,
}

impl CNRDConfigFile {
    /// 425471、B2DB10 以角色名的宽字符数作为 B3C7F0 的字节数，替换方括号只影响段名。
    pub(super) fn for_character(root: &Path, account: &str, character: &Character) -> Self {
        let name = &character.name;
        let bytes: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let hash = crc32(&bytes[..bytes.len() / 2]) as i32;
        let escaped = name.replace('[', "<").replace(']', ">");
        let dir = std::env::var_os("DNF_CONFIG_DIR").map(PathBuf::from);
        Self {
            path: dir.as_deref().unwrap_or(root).join("DNF.cfg"),
            section: format!("[CH {account} {escaped} {hash} {}]", character.job),
        }
    }

    /// Windows 配置文件支持带 BOM 的宽字符和本地窄字符。拒绝破损编码，避免覆盖其它角色。
    fn read(&self) -> Result<String> {
        let raw = match fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
            Err(e) => return Err(e.into()),
        };
        if let Some(bytes) = raw.strip_prefix(&[0xff, 0xfe]) {
            ensure!(bytes.len().is_multiple_of(2), "truncated DNF.cfg");
            let wide: Vec<_> = bytes
                .chunks_exact(2)
                .map(|v| u16::from_le_bytes([v[0], v[1]]))
                .collect();
            return Ok(String::from_utf16(&wide)?);
        }
        if let Ok(text) = std::str::from_utf8(&raw) {
            return Ok(text.trim_start_matches('\u{feff}').to_owned());
        }
        let (text, errors) = encoding_rs::GBK.decode_without_bom_handling(&raw);
        ensure!(!errors, "invalid DNF.cfg encoding");
        Ok(text.into_owned())
    }

    /// 只在匹配的 CH 段内查找目标键，缺项时返回该段末尾作为插入点。
    fn find(&self, lines: &[&str]) -> Option<usize> {
        let start = lines
            .iter()
            .position(|line| line.trim().eq_ignore_ascii_case(&self.section))?;
        Some(
            lines
                .iter()
                .enumerate()
                .skip(start + 1)
                .find_map(|(i, line)| {
                    let line = line.trim();
                    (line.starts_with('[')
                        || line
                            .split_once('=')
                            .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case(KEY)))
                    .then_some(i)
                })
                .unwrap_or(lines.len()),
        )
    }

    /// B2C610 经 GetPrivateProfileStructW 读取定长字节和末尾累加校验，校验失败不套用。
    fn load_seals(&self) -> Result<Option<[u8; COUNT]>> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        let Some((_, value)) = self
            .find(&lines)
            .and_then(|i| lines.get(i))
            .filter(|line| !line.trim().starts_with('['))
            .and_then(|line| line.split_once('='))
        else {
            return Ok(None);
        };
        let value = value.trim();
        ensure!(
            value.len() == (COUNT + 1) * 2 && value.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid SKILL COMMAND SEAL encoding"
        );
        let mut seals = [0; COUNT];
        for (index, flag) in seals.iter_mut().enumerate() {
            *flag = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)?;
            ensure!(*flag <= 1, "invalid skill command flag");
        }
        ensure!(
            checksum(&seals) == u8::from_str_radix(&value[COUNT * 2..], 16)?,
            "invalid SKILL COMMAND SEAL checksum"
        );
        Ok(Some(seals))
    }

    /// 428CF8 在技能安装后静默恢复，沿用 561DE0 的空指令与重复值检查。
    pub(super) fn restore(&self, runtime: &mut CharacterRuntime) -> Result<()> {
        let seals = match self.load_seals() {
            Ok(Some(seals)) => seals,
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("{}: {error}", self.path.display());
                return Ok(());
            }
        };
        for (id, flag) in seals.into_iter().enumerate() {
            if let Some(skill) = runtime.skills.skills.get_mut(&(id as i32)) {
                skill.set_command_blocked(flag != 0, &mut runtime.checker)?;
            }
        }
        Ok(())
    }

    /// B2DDC0、B2A320 按技能编号输出 WritePrivateProfileStructW 格式，写完后原子替换。
    pub(super) fn save(&self, runtime: &CharacterRuntime) -> Result<()> {
        let seals = std::array::from_fn(|id| {
            u8::from(
                runtime
                    .skills
                    .skills
                    .get(&(id as i32))
                    .is_some_and(|skill| skill.command_blocked),
            )
        });
        let mut entry = format!("{KEY}=");
        for byte in seals.into_iter().chain([checksum(&seals)]) {
            std::fmt::Write::write_fmt(&mut entry, format_args!("{byte:02X}"))?;
        }
        // 多开客户端共享同一配置。锁住稳定的旁文件，覆盖读取、合并和替换整个过程。
        // DNF.cfg 本身会被原子替换，锁它不能保护随后打开的新文件。
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.path.with_extension("cfg.lock"))?;
        lock.lock().context("locking DNF.cfg")?;
        let text = self.read()?;
        let mut lines: Vec<_> = text.lines().collect();
        match self.find(&lines) {
            None => lines.extend([self.section.as_str(), &entry]),
            Some(i) if i == lines.len() || lines[i].trim().starts_with('[') => {
                lines.insert(i, &entry)
            }
            Some(i) => lines[i] = &entry,
        }
        let data: Vec<_> = format!("\u{feff}{}\r\n", lines.join("\r\n"))
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let temp = self
            .path
            .with_extension(format!("cfg.{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp).context("creating temporary DNF.cfg")?;
        let result = file.write_all(&data).and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = result.and_then(|()| fs::rename(&temp, &self.path)) {
            let _ = fs::remove_file(temp);
            return Err(error.into());
        }
        Ok(())
    }
}

/// WritePrivateProfileStructW 在十六进制正文之后追加所有字节之和的低八位。
fn checksum(bytes: &[u8; COUNT]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}
