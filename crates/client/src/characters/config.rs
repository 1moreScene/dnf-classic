//! CNRDConfigFile 的账号段与角色段。按原键读写定长配置，保留同文件内其它配置。
use anyhow::{Context, Result, ensure};
use crate::game_ui::options::RepeatSettings;
use dnf_game::character::runtime::CharacterRuntime;
use dnf_protocol::{Character, nudp::crc32};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const RECIPIENTS: &str = "LATEST SEND TO NAME";
const FILTER: &str = "CHATTING FILTER";
const QUEST_GUIDE: [&str; crate::game_ui::quest::TRACK_LIMIT] = [
    "ESCALADE QUEST GUIDE 1",
    "ESCALADE QUEST GUIDE 2",
    "ESCALADE QUEST GUIDE 3",
];
const KEY: &str = "SKILL COMMAND SEAL";
const FUNCTION_SEAL: &str = "SKILL FUNCTION SEAL";
// 仅桌面客户端在 [LOCAL WINDOW] 中保存，与账号选项和角色键位分开。
#[cfg(not(mobile_platform))]
const HUD_PERCENT: &str = "HUD PERCENT";
// 项目角色段扩展，首字节为总开关，其后按 BCE900 内部编号保存选择。
const REPEAT: &str = "LOCAL KEY REPEAT";
const REPEAT_SIZE: usize = 1 + dnf_game::input::KEYBOARD_SCAN_CODES.len();
// B2DDC0 遍历技能编号，数量与快捷栏槽数无关。
const COUNT: usize = 0xde;

#[derive(Clone, Debug)]
pub(crate) struct CNRDConfigFile {
    path: PathBuf,
    section: String,
}

impl CNRDConfigFile {
    /// 横屏触控属于项目本地扩展，只读取当前角色的区域，不修改技能栏或服务器键位。
    pub(super) fn load_touch(&self) -> Result<crate::touch_pad::Settings> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        let value = self.find(&lines, "LOCAL TOUCH V1")
            .and_then(|index| lines.get(index))
            .and_then(|line| line.split_once('='))
            .filter(|(key, _)| key.trim().eq_ignore_ascii_case("LOCAL TOUCH V1"))
            .and_then(|(_, value)| serde_json::from_str::<crate::touch_pad::Settings>(value).ok())
            .filter(|settings| settings.valid());
        Ok(value.unwrap_or_default())
    }

    /// 与原配置共用文件锁及原子替换，避免多开时覆盖其他角色。
    pub(super) fn save_touch(&self, settings: &crate::touch_pad::Settings) -> Result<()> {
        ensure!(settings.valid(), "invalid touch settings");
        self.save_entries(&[format!("LOCAL TOUCH V1={}", serde_json::to_string(settings)?)])
    }

    /// B2DAB0、B2C5A0 将编号 1..29 的配置从 ID 段读写，同账号角色共用。
    pub(super) fn for_account(root: &Path, account: &str) -> Self {
        Self::in_section(root, format!("[ID {account}]"))
    }

    /// 本机、账号与角色配置共用同一目录和文件锁。
    fn in_section(root: &Path, section: String) -> Self {
        let dir = std::env::var_os("DNF_CONFIG_DIR").map(PathBuf::from);
        #[cfg(all(target_os = "macos", feature = "packaged"))]
        let dir = dir.or_else(dnf_protocol::macos_data_dir);
        #[cfg(target_env = "ohos")]
        let dir = dir.or_else(crate::window::ohos::files_dir);
        // iOS 的应用包只读，设置、按键和锁文件共用应用沙箱已有的 Library。
        #[cfg(target_os = "ios")]
        let dir = dir.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library")));
        Self {
            path: dir.as_deref().unwrap_or(root).join("DNF.cfg"),
            section,
        }
    }

    /// 项目本机扩展，登录前即可读取，不放入账号配置或网络选项。
    pub(super) fn for_window(root: &Path) -> Self {
        Self::in_section(root, "[LOCAL WINDOW]".into())
    }

    /// 旧版配置可能只有窗口坐标，缺失或非法的比例由设置页恢复为默认值。
    #[cfg(not(mobile_platform))]
    pub(super) fn load_hud_scale(&self) -> Result<crate::game_ui::options::HudScale> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        Ok(crate::game_ui::options::HudScale::restored(self.integer(&lines, HUD_PERCENT)))
    }

    /// 只合并本次确认的本机比例，使用与窗口坐标相同的锁和原子替换。
    #[cfg(not(mobile_platform))]
    pub(super) fn save_hud_percent(&self, percent: u8) -> Result<()> {
        self.save_entries(&[format!("{HUD_PERCENT}={percent}")])
    }

    /// 按物理像素保存外框左上角，副屏可以使用负坐标。
    pub(super) fn save_position(&self, [x, y]: [i32; 2]) -> Result<()> {
        self.save_entries(&[format!("X={x}"), format!("Y={y}")])
    }

    /// 缺少任一坐标或数值越界时由桌面决定初始位置。
    pub(super) fn load_position(&self) -> Result<Option<[i32; 2]>> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        Ok(self
            .integer(&lines, "X")
            .zip(self.integer(&lines, "Y"))
            .map(|(x, y)| [x, y]))
    }

    /// 425471、B2DB10 以角色名的宽字符数作为 B3C7F0 的字节数，替换方括号只影响段名。
    pub(super) fn for_character(root: &Path, account: &str, character: &Character) -> Self {
        let name = &character.name;
        let bytes: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let hash = crc32(&bytes[..bytes.len() / 2]) as i32;
        let escaped = name.replace('[', "<").replace(']', ">");
        Self {
            section: format!("[CH {account} {escaped} {hash} {}]", character.job),
            ..Self::for_account(root, account)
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

    /// 只在匹配的段内查找目标键，缺项时返回该段末尾作为插入点。
    fn find(&self, lines: &[&str], name: &str) -> Option<usize> {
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
                            .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case(name)))
                    .then_some(i)
                })
                .unwrap_or(lines.len()),
        )
    }

    /// 从指定配置段读取带符号整数，不能越过下一段。
    fn integer(&self, lines: &[&str], name: &str) -> Option<i32> {
        let (key, v) = lines.get(self.find(lines, name)?)?.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| v.trim().parse().ok())
            .flatten()
    }

    /// 555FBC 对应角色配置 36..38，负值为空位。
    pub(super) fn load_quest_guide(&self) -> Result<Vec<u16>> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        Ok(QUEST_GUIDE
            .iter()
            .filter_map(|key| self.integer(&lines, key)?.try_into().ok())
            .collect())
    }

    /// 553110 保持追踪次序，取消的槽必须覆盖为 -1。
    pub(super) fn save_quest_guide(&self, ids: &[u16]) -> Result<()> {
        let entries: Vec<_> = QUEST_GUIDE
            .iter()
            .enumerate()
            .map(|(i, key)| format!("{key}={}", ids.get(i).copied().map_or(-1, i32::from)))
            .collect();
        self.save_entries(&entries)
    }

    /// 从当前账号段恢复大区、页号与选中位置。统一列表不按原 SELECT CHANNEL TYPE 筛选。
    pub(super) fn load_channel(&self, group: u8, per_page: usize) -> Result<Option<i32>> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        let value = |name: &str| self.integer(&lines, name);
        if value("SELECT SERVER") != Some(i32::from(group)) {
            return Ok(None);
        }
        let Some(page) = value("SELECT CHANNEL PAGE").filter(|&n| n >= 0) else {
            return Ok(None);
        };
        let size = i32::try_from(per_page)?;
        Ok(value("SELECT CHANNEL COUNT").and_then(|n| {
            if n < 0 {
                Some(n)
            } else {
                page.checked_mul(size)?.checked_add(n % size)
            }
        }))
    }

    /// B0BC 的选中位置共用原 DNF.cfg 账号段的锁和原子替换，不改写旧版分类键。
    pub(super) fn save_channel(
        &self,
        group: u8,
        kind: u8,
        index: usize,
        per_page: usize,
    ) -> Result<()> {
        let count = if matches!(kind, 2 | 3 | 11) {
            -i32::from(kind)
        } else {
            index as i32
        };
        self.save_entries(&[
            format!("SELECT SERVER={group}"),
            format!("SELECT CHANNEL PAGE={}", index / per_page),
            format!("SELECT CHANNEL COUNT={count}"),
        ])
    }

    /// B2C610 经 GetPrivateProfileStructW 读取定长字节和末尾累加校验，校验失败不套用。
    fn load_struct<const N: usize>(&self, name: &str) -> Result<Option<[u8; N]>> {
        let text = self.read()?;
        let lines: Vec<_> = text.lines().collect();
        let Some((_, value)) = self
            .find(&lines, name)
            .and_then(|i| lines.get(i))
            .filter(|line| !line.trim().starts_with('['))
            .and_then(|line| line.split_once('='))
        else {
            return Ok(None);
        };
        let value = value.trim();
        ensure!(
            value.len() == (N + 1) * 2 && value.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid {name} encoding"
        );
        let mut flags = [0; N];
        for (index, flag) in flags.iter_mut().enumerate() {
            *flag = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)?;
        }
        ensure!(
            checksum(&flags) == u8::from_str_radix(&value[N * 2..], 16)?,
            "invalid {name} checksum"
        );
        Ok(Some(flags))
    }

    /// A93F6E 从角色段读取四个 AVATAR_CODY 结构。首字节是使用标记，随后有三个对齐字节。
    pub(crate) fn load_avatar_cody(&self, index: usize) -> Result<Option<[u32; 9]>> {
        ensure!(index < 4, "invalid AVATAR_CODY index");
        let Some(raw) = self.load_struct::<40>(&format!("AVATAR_CODY_{}", index + 1))? else {
            return Ok(None);
        };
        let mut slots = [u32::MAX; 9];
        for (id, bytes) in slots.iter_mut().zip(raw[4..].chunks_exact(4)) {
            *id = u32::from_le_bytes(bytes.try_into()?);
        }
        Ok((raw[0] == 1).then_some(slots))
    }

    /// A88780..A8883D 向键号 30..33 保存九个装扮编号，空部位写 -1。
    pub(crate) fn save_avatar_cody(&self, index: usize, slots: &[u32; 9]) -> Result<()> {
        ensure!(index < 4, "invalid AVATAR_CODY index");
        let mut raw = [0; 40];
        raw[0] = 1;
        for (bytes, id) in raw[4..].chunks_exact_mut(4).zip(slots) {
            bytes.copy_from_slice(&id.to_le_bytes());
        }
        self.save_struct(&format!("AVATAR_CODY_{}", index + 1), &raw)
    }

    /// 聊天筛选和技能封印的每一字节只能取 0 或 1。
    fn load_flags<const N: usize>(&self, name: &str) -> Result<Option<[u8; N]>> {
        let value = self.load_struct::<N>(name)?;
        ensure!(
            value.as_ref().is_none_or(|v| v.iter().all(|&b| b <= 1)),
            "invalid {name} flag"
        );
        Ok(value)
    }

    /// 9FD78E 读账号键 22，十个 32 宽字符的槽，空槽不进入候选框。
    pub(super) fn load_recipients(&self) -> Result<Vec<String>> {
        let Some(bytes) = self.load_struct::<0x280>(RECIPIENTS)? else {
            return Ok(Vec::new());
        };
        let mut names = Vec::new();
        for row in bytes.chunks_exact(0x40) {
            let wide: Vec<_> = row
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .take_while(|&u| u != 0)
                .collect();
            if !wide.is_empty() {
                names.push(String::from_utf16(&wide)?);
            }
        }
        Ok(names)
    }

    /// 9FE1E1..9FE261 清空整个结构后依次写回宽字符姓名，保留行尾零。
    pub(super) fn save_recipients(&self, names: &[String]) -> Result<()> {
        let mut bytes = [0; 0x280];
        for (row, name) in bytes.chunks_exact_mut(0x40).zip(names) {
            for (pair, unit) in row.chunks_exact_mut(2).zip(name.encode_utf16().take(31)) {
                pair.copy_from_slice(&unit.to_le_bytes());
            }
        }
        self.save_struct(RECIPIENTS, &bytes)
    }

    /// A66E90 从账号段读取按消息类别排列的六列筛选值。
    pub(super) fn load_filter(&self) -> Result<Option<[u8; 126]>> {
        self.load_flags(FILTER)
    }

    /// A67010 将六列筛选值作为同一份定长结构保存。
    pub(super) fn save_filter(&self, flags: &[u8; 126]) -> Result<()> {
        self.save_struct(FILTER, flags)
    }

    /// B2C610、B2C680 在技能安装后分别静默恢复指令和功能封印，不要求两份配置同时存在。
    pub(super) fn restore(&self, runtime: &mut CharacterRuntime) -> Result<()> {
        for key in [KEY, FUNCTION_SEAL] {
            let seals = match self.load_flags::<COUNT>(key) {
                Ok(Some(seals)) => seals,
                Ok(None) => continue,
                Err(error) => {
                    eprintln!("{}: {error}", self.path.display());
                    continue;
                }
            };
            for (id, flag) in seals.into_iter().enumerate() {
                if let Some(skill) = runtime.skills.skills.get_mut(&(id as i32)) {
                    if key == KEY {
                        skill.set_command_blocked(flag != 0, &mut runtime.checker)?;
                    } else {
                        skill.set_function_sealed(flag != 0);
                    }
                }
            }
        }
        Ok(())
    }

    /// B2DDC0、B2A320 按技能编号输出 WritePrivateProfileStructW 格式，写完后原子替换。
    pub(super) fn save(&self, runtime: &CharacterRuntime) -> Result<()> {
        let seals: [u8; COUNT] = std::array::from_fn(|id| {
            u8::from(
                runtime
                    .skills
                    .skills
                    .get(&(id as i32))
                    .is_some_and(|skill| skill.command_blocked),
            )
        });
        let mut entries = vec![Self::encode_struct(KEY, &seals)?];
        // B2DE30 单独遍历 0xDE 个技能编号。仅有普通指令的角色无须写第二份配置。
        if runtime.skills.skills.values().any(|s| s.data.seal_enable == Some(true)) {
            let functions: [u8; COUNT] = std::array::from_fn(|id| {
                u8::from(runtime.skills.skills.get(&(id as i32)).is_some_and(|s| s.sealed))
            });
            entries.push(Self::encode_struct(FUNCTION_SEAL, &functions)?);
        }
        self.save_entries(&entries)
    }

    /// 缺少角色记录默认关闭。物理键的选择独立于账号键位表。
    pub(super) fn load_repeat(&self) -> Result<RepeatSettings> {
        let Some(flags) = self.load_flags::<REPEAT_SIZE>(REPEAT)? else {
            return Ok(RepeatSettings::default());
        };
        Ok(RepeatSettings {
            enabled: flags[0] != 0,
            keys: RepeatSettings::selectable()
                .filter(|&key| flags[1 + usize::from(key)] != 0)
                .collect(),
        })
    }

    /// 总开关与所有页签一次写入，关闭时保留勾选。
    pub(super) fn save_repeat(&self, settings: &RepeatSettings) -> Result<()> {
        let mut flags = [0; REPEAT_SIZE];
        flags[0] = u8::from(settings.enabled);
        for &key in &settings.keys {
            flags[1 + usize::from(key)] = 1;
        }
        self.save_struct(REPEAT, &flags)
    }

    /// 定长结构共用原有校验、文件锁和原子写回流程。
    fn save_struct(&self, name: &str, flags: &[u8]) -> Result<()> {
        self.save_entries(&[Self::encode_struct(name, flags)?])
    }

    /// 先编码同次提交的所有结构，两组封印只持有一次文件锁。
    fn encode_struct(name: &str, flags: &[u8]) -> Result<String> {
        let mut entry = format!("{name}=");
        for byte in flags.iter().copied().chain([checksum(flags)]) {
            std::fmt::Write::write_fmt(&mut entry, format_args!("{byte:02X}"))?;
        }
        Ok(entry)
    }
    /// B2D7C0 的字段次序与 1076BF0 表。跳过协议常量和保留字段。
    pub(super) fn save_game(&self, game: dnf_protocol::options::GameSettings) -> Result<()> {
        const NAMES: [&str; 21] = [
            "VISIBLE SHADOW",
            "ZOOM EFFECT",
            "",
            "EFFECT LEVEL",
            "SOUND VOLUME",
            "MUSIC VOLUME",
            "DENY PARTY INVITE",
            "DENY PVP INVITE",
            "DENY WARROOM INVITE",
            "DENY WARROOM NOTICE MSG",
            "AUTOCHANGE ID INFORMATION OFF",
            "SHOW_LEVEL_ID_INFO",
            "DUNGEON PROCESS INFO",
            "SKILL_CUTSCENE",
            "USE EXTENDED SKILL SLOT",
            "AMPLIFY_EFFECT_QUALITY",
            "",
            "SHOW ALL QUEST",
            "SCREEN MODE",
            "VERTICAL SYNCHRONIZATION OFF",
            "CAPTURE MOVING PICTURE",
        ];
        let entries = NAMES
            .into_iter()
            .zip(game.0)
            .filter(|(k, _)| !k.is_empty())
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>();
        self.save_entries(&entries)
    }

    /// 44AF00 对 UTF-16 账号和终止符做 33 倍累加，9A2AD0 写 B47AD0 的 65 个三位十进制键。
    pub(super) fn save_keyboard(
        &self,
        account: &str,
        keys: dnf_protocol::options::KeyMap,
    ) -> Result<()> {
        let hash = account.encode_utf16().chain([0]).fold(0x1505u32, |v, k| {
            v.wrapping_mul(33).wrapping_add(u32::from(k))
        });
        let path = self.path.with_file_name(format!("{hash:x}.keyset"));
        let mut body = String::new();
        for key in keys.0 {
            std::fmt::Write::write_fmt(&mut body, format_args!("{key:03}"))?;
        }
        Self::replace(&path, body.as_bytes())
    }

    /// 合并一个或多个键时只取得一次文件锁，保留其它账号和角色配置。
    fn save_entries(&self, entries: &[String]) -> Result<()> {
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
        for entry in entries {
            let name = entry.split_once('=').context("invalid DNF.cfg entry")?.0;
            match self.find(&lines, name) {
                None => lines.extend([self.section.as_str(), entry.as_str()]),
                Some(i) if i == lines.len() || lines[i].trim().starts_with('[') => {
                    lines.insert(i, entry)
                }
                Some(i) => lines[i] = entry,
            }
        }
        let data: Vec<_> = format!("\u{feff}{}\r\n", lines.join("\r\n"))
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        Self::replace(&self.path, &data)
    }

    /// 先落盘后替换，写入失败不损坏原有内容。
    fn replace(path: &Path, data: &[u8]) -> Result<()> {
        let temp = path.with_extension(format!(
            "{}.{}.tmp",
            path.extension().unwrap_or_default().to_string_lossy(),
            std::process::id()
        ));
        let mut file = fs::File::create_new(&temp).context("creating temporary DNF.cfg")?;
        let result = file.write_all(data).and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = result.and_then(|()| fs::rename(&temp, path)) {
            let _ = fs::remove_file(temp);
            return Err(error.into());
        }
        Ok(())
    }
}

/// WritePrivateProfileStructW 在十六进制正文之后追加所有字节之和的低八位。
fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}

/// B2C680 独立还原被动封印，不借指令键假装被动拥有指令。
#[test]
fn battle_mage_chaser_seal_config() -> Result<()> {
    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = dnf_game::jobs::player::PlayerCharacter::load_job(
        &archive, 3, [350., 230., 0.], 0, 0, 60, 3,
    )?;
    p.install_skills(&archive, &[[5, 1], [6, 1]])?;
    let root = std::env::temp_dir().join(format!("battle-mage-chaser-seal-{}", std::process::id()));
    fs::create_dir_all(&root)?;
    let cfg = CNRDConfigFile { path: root.join("DNF.cfg"), section: "[battle_mage]".into() };
    let s = &mut p.runtime.skills.skills;
    assert!(s.get_mut(&5).unwrap().set_function_sealed(true));
    cfg.save(&p.runtime)?;
    assert_eq!(cfg.load_flags::<COUNT>(FUNCTION_SEAL)?.unwrap()[5], 1);
    assert_eq!(cfg.load_flags::<COUNT>(KEY)?.unwrap()[5], 0);
    p.runtime.skills.skills.get_mut(&5).unwrap().set_function_sealed(false);
    cfg.restore(&mut p.runtime)?;
    assert!(p.runtime.skills.skills[&5].sealed);
    assert!(!p.runtime.skills.skills[&6].sealed);
    fs::remove_file(&cfg.path)?;
    fs::remove_file(cfg.path.with_extension("cfg.lock"))?;
    fs::remove_dir(root)?;
    Ok(())
}
