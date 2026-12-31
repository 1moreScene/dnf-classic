//! 只读取已声明、已校验的 UI 素材，不依赖来源客户端目录。
use anyhow::{Context, Result, ensure};
use dnf_game::character::equipment::EquipmentRules;
use dnf_npk::{Archive, img::Image};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[cfg(windows)]
type PackageArchive = Archive<fs::File>;
#[cfg(target_os = "macos")]
mod image_io;
mod priest_weapon;
#[cfg(target_os = "macos")]
type PackageArchive = image_io::Index;
const IMAGE_BUDGET: usize = 8 * 1024 * 1024;
#[cfg(not(any(windows, target_os = "macos")))]
type PackageArchive = Archive<std::io::Cursor<dnf_pvf::FileBytes>>;

// 独立内嵌以免与同名原帧相互覆盖，桌面和移动客户端共用。
const BACKGROUND_UPPER: &[u8] = include_bytes!("../../../dnf-client/native/wide-upper.npk");
const BACKGROUND_LEFT: &[u8] = include_bytes!("../../../dnf-client/native/wide-left.npk");
const CUTSCENE_SIDES: &[u8] = include_bytes!("../../../dnf-client/native/wide-cutscene.npk");

#[derive(Clone)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub canvas: [i32; 2],
    pub trim: [i32; 2],
    pub pixels: Arc<Vec<[u8; 4]>>,
    pub(crate) additive: Arc<OnceLock<Vec<u32>>>,
    pub(crate) raster: Arc<SpriteCache>,
}

/// 遮挡剔除只需要透明度。软件绘制首次使用时才生成 RGB 和行区段。
#[derive(Default)]
pub(crate) struct SpriteCache {
    nonopaque: OnceLock<Vec<u64>>,
    additive_coverage: OnceLock<Vec<u8>>,
    pub(crate) tinted: OnceLock<crate::canvas::TintedFrame>,
    software: OnceLock<SpriteRaster>,
}

pub(crate) struct SpriteSpan {
    pub start: usize,
    pub end: usize,
    pub opaque: bool,
    pub uniform: Option<[u8; 4]>,
}

pub(crate) struct SpriteRaster {
    pub rgb: Vec<u32>,
    pub rows: Vec<std::ops::Range<usize>>,
    pub spans: Vec<SpriteSpan>,
    pub opaque: bool,
    pub uniform: Option<[u8; 4]>,
}

impl Sprite {
    /// 17 张 TWN/DGN 原帧的画芯均为 [24,616) × [24,456)，横框花饰止于第 174 和 466 列。
    /// 左右框整列外移，补画只取靠画芯的部分。上下框各保留两端 176 列，只延长中间直木纹。
    fn with_cutscene_frame(&self, sides: &Sprite, width: usize) -> Result<Self> {
        use crate::town::{VIEW_WIDTH, mobile};
        const W: usize = VIEW_WIDTH as usize;
        const H: usize = mobile::HEIGHT as usize;
        const SIDE: usize = (mobile::WIDTH as usize - W).div_ceil(2);
        const EDGE: usize = 24;
        const CORE: usize = W - 2 * EDGE;
        const END: usize = 176;
        ensure!(
            [self.width, self.height] == [W, H] && self.trim == [0, 0]
                && [sides.width, sides.height] == [2 * SIDE + CORE, H - 2 * EDGE]
                && sides.trim == [0, 0],
            "invalid cutscene frame dimensions"
        );
        let left = (width - W) / 2;
        let right = width - W - left;
        let middle = width - 2 * END;
        let mut pixels = Vec::with_capacity(width * H);
        for (y, row) in self.pixels.chunks_exact(W).enumerate() {
            if (EDGE..H - EDGE).contains(&y) {
                let start = (y - EDGE) * sides.width + SIDE;
                pixels.extend_from_slice(&row[..EDGE]);
                pixels.extend_from_slice(&sides.pixels[start - left..start]);
                // 画芯内只有去除旧框阴影、衔接建筑轮廓等需要修订的像素不透明。
                let overlay = &sides.pixels[start..start + CORE];
                pixels.extend(row[EDGE..W - EDGE].iter().zip(overlay).map(|(&base, &patch)| {
                    if patch[3] == 0 { base } else { patch }
                }));
                pixels.extend_from_slice(&sides.pixels[start + CORE..start + CORE + right]);
                pixels.extend_from_slice(&row[W - EDGE..]);
            } else {
                pixels.extend_from_slice(&row[..END]);
                // 按目标像素中心取样，保留木纹原色及内描边的透明度。
                pixels.extend((0..middle).map(|x| {
                    row[END + (2 * x + 1) * (W - 2 * END) / (2 * middle)]
                }));
                pixels.extend_from_slice(&row[W - END..]);
            }
        }
        Ok(Self {
            width, height: H, canvas: self.canvas, trim: [-(left as i32), 0],
            pixels: Arc::new(pixels), additive: Default::default(), raster: Default::default(),
        })
    }

    /// 统计已实际分配的解码和加速缓冲，供通用资源缓存按字节预算回收。
    fn cached_bytes(&self) -> usize {
        self.pixels.capacity() * 4
            + self.additive.get().map_or(0, |v| v.capacity() * 4)
            + self.raster.nonopaque.get().map_or(0, |v| v.capacity() * 8)
            + self.raster.additive_coverage.get().map_or(0, Vec::capacity)
            + self.raster.tinted.get().map_or(0, |frame| frame.cached_bytes())
            + self.raster.software.get().map_or(0, |r| {
                r.rgb.capacity() * 4
                    + r.rows.capacity() * std::mem::size_of::<std::ops::Range<usize>>()
                    + r.spans.capacity() * std::mem::size_of::<SpriteSpan>()
            })
    }
    /// 每行按 64 位分组，不透明原图使用空表。
    fn nonopaque(&self) -> &[u64] {
        self.raster.nonopaque.get_or_init(|| {
            if self.pixels.iter().all(|p| p[3] == 255) {
                return Vec::new();
            }
            self.pixels
                .chunks_exact(self.width)
                .flat_map(|row| {
                    row.chunks(64).map(|chunk| {
                        chunk
                            .iter()
                            .enumerate()
                            .fold(0, |bits, (i, p)| bits | (u64::from(p[3] != 255) << i))
                    })
                })
                .collect()
        })
    }

    /// 共享透明度查询，避免 GPU 录制指令时触发软件光栅化缓存。
    pub(crate) fn opaque(&self) -> bool {
        self.nonopaque().is_empty()
    }

    /// IMG 解码后按行缓存非透明区段和窗口 RGB 排列；完全不透明区段可直接复制。
    pub(crate) fn raster(&self) -> &SpriteRaster {
        self.raster.software.get_or_init(|| {
            let mut raster = SpriteRaster {
                rgb: self
                    .pixels
                    .iter()
                    .map(|p| (u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2]))
                    .collect(),
                rows: Vec::with_capacity(self.height),
                spans: Vec::new(),
                opaque: self.opaque(),
                uniform: self
                    .pixels
                    .first()
                    .copied()
                    .filter(|p| self.pixels.iter().all(|v| v == p)),
            };
            for row in self.pixels.chunks_exact(self.width) {
                let first = raster.spans.len();
                let mut start = 0;
                while start < row.len() {
                    if row[start][3] == 0 {
                        start += 1;
                        continue;
                    }
                    let opaque = row[start][3] == 255;
                    let mut end = start + 1;
                    while end < row.len() && row[end][3] != 0 && (row[end][3] == 255) == opaque {
                        end += 1;
                    }
                    let uniform = Some(row[start])
                        .filter(|color| row[start..end].iter().all(|pixel| pixel == color));
                    raster.spans.push(SpriteSpan {
                        start,
                        end,
                        opaque,
                        uniform,
                    });
                    start = end;
                }
                raster.rows.push(first..raster.spans.len());
            }
            raster
        })
    }

    /// 每个源像素只存一位非不透明标志，区域遮挡查询不再反复遍历字形或背景的所有区段。
    pub(crate) fn opaque_region(&self, [left, top, width, height]: [usize; 4]) -> bool {
        let nonopaque = self.nonopaque();
        if nonopaque.is_empty() || width == 0 || height == 0 {
            return true;
        }
        debug_assert!(left + width <= self.width && top + height <= self.height);
        let pitch = self.width.div_ceil(64);
        let first = left / 64;
        let last = (left + width - 1) / 64;
        let head = u64::MAX << (left % 64);
        let tail = u64::MAX >> (63 - (left + width - 1) % 64);
        for y in top..top + height {
            let row = &nonopaque[y * pitch..(y + 1) * pitch];
            if first == last {
                if row[first] & head & tail != 0 {
                    return false;
                }
            } else if row[first] & head != 0
                || row[last] & tail != 0
                || row[first + 1..last].iter().any(|&word| word != 0)
            {
                return false;
            }
        }
        true
    }
    /// 加法混合时黑色和全透明像素不改变背景。每个 4×4 源区只记有贡献的最大通道值，
    /// 使放大、移动或淡出的环形图像无需反复重画中心的地图、角色和窗口。
    pub(crate) fn additive_visible(&self, [x, y, right, bottom]: [usize; 4], opacity: u8) -> bool {
        const BLOCK: usize = 4;
        if x >= right || y >= bottom {
            return false;
        }
        let pitch = self.width.div_ceil(BLOCK);
        let coverage = self.raster.additive_coverage.get_or_init(|| {
            let mut grid = vec![0u8; pitch * self.height.div_ceil(BLOCK)];
            for (line, row) in self.pixels.chunks_exact(self.width).enumerate() {
                for (i, part) in row.chunks(BLOCK).enumerate() {
                    let cell = &mut grid[line / BLOCK * pitch + i];
                    for &[r, g, b, a] in part {
                        if a != 0 {
                            *cell = (*cell).max(r.max(g).max(b));
                        }
                    }
                }
            }
            grid
        });
        // 两次按 255 舍入，调制后 Alpha 至多为 opacity，最大通道乘它小于 128 时三个通道全为零。
        let end = right.div_ceil(BLOCK);
        for row in y / BLOCK..bottom.div_ceil(BLOCK) {
            let start = row * pitch;
            if coverage[start + x / BLOCK..start + end].iter()
                .any(|&level| u16::from(level) * u16::from(opacity) >= 128)
            {
                return true;
            }
        }
        false
    }

    /// 未调色的 LINEARDODGE 重复使用同一张 IMG 时，仅首次合成计算源颜色乘 Alpha。
    pub(crate) fn additive_pixels(&self) -> &[u32] {
        self.additive.get_or_init(|| {
            self.pixels
                .iter()
                .map(|p| {
                    let [r, g, b] =
                        [0, 1, 2].map(|i| ((u32::from(p[i]) * u32::from(p[3]) + 127) / 255) as u8);
                    u32::from_le_bytes([b, g, r, 0])
                })
                .collect()
        })
    }
}

/// 资源包和外部文件在首次挂载时已逐份校验。离线工具更新脚本引用清单不改变这些快照。
struct MountedManifest {
    raw: [u8; 32],
    resources: [u8; 32],
}

impl MountedManifest {
    /// 仅比较挂载实际消费的字段。NPK 的摘要已经覆盖目录和所有 IMG。
    fn read(raw: [u8; 32], manifest: &Value) -> Result<Self> {
        let packages: Vec<_> = manifest["packages"]
            .as_array()
            .context("packages missing")?
            .iter()
            .map(|pack| (&pack["output"], &pack["sha256"]))
            .collect();
        let fields = (
            &manifest["schema_version"],
            &manifest["files"],
            &manifest["missing_ani_images"],
            &manifest["scripts"]["missing_icons"],
            packages,
        );
        Ok(Self {
            raw,
            resources: Sha256::digest(serde_json::to_vec(&fields)?).into(),
        })
    }
}

/// 选图层和城镇场景都可能重建，按实际画幅保留最近一幅底画，避免重复解包、拼接和上传。
struct WideCutscene {
    path: String,
    frame: i32,
    width: usize,
    picture: Option<Sprite>,
}

/// 后台校验的资源快照，登记 IMG 前不持有活动场景或图形设备的引用。
pub(crate) struct PreparedManifest {
    name: String,
    mounted: MountedManifest,
    additions: BTreeMap<String, ImageLocation>,
    packages: BTreeMap<PathBuf, PackageArchive>,
    missing_ani_images: Vec<String>,
    missing_item_icons: Vec<u32>,
}

impl PreparedManifest {
    /// 后台读取清单，沿用同步挂载使用的摘要和 NPK 检查。
    pub(crate) fn read(root: &Path, name: &str) -> Result<Self> {
        let raw = fs::read(local_path(root, name)?)?;
        let manifest: Value = serde_json::from_slice(&raw)?;
        let mounted = MountedManifest::read(Sha256::digest(&raw).into(), &manifest)?;
        Self::parse(root, name, manifest, mounted)
    }

    /// 资源文件、逐包条目和原档缺失记录只解析一次。
    fn parse(root: &Path, name: &str, manifest: Value, mounted: MountedManifest) -> Result<Self> {
        ensure!(
            manifest["schema_version"] == 1,
            "unsupported resource manifest"
        );
        let mut additions = BTreeMap::new();
        let mut packages = BTreeMap::new();
        let mut missing_ani_images = Vec::new();
        let mut missing_item_icons = Vec::new();
        for pack in manifest["packages"]
            .as_array()
            .context("packages missing")?
        {
            let (file, archive, entries) = package_images(root, pack)?;
            for (name, location) in entries {
                ensure!(
                    !additions.contains_key(&name),
                    "ambiguous mounted IMG {name}"
                );
                additions.insert(name, location);
            }
            packages.insert(file, archive);
        }
        for file in manifest["files"].as_array().context("files missing")? {
            checked(root, file, "path")?;
        }
        if let Some(missing) = manifest.get("missing_ani_images") {
            let paths = serde_json::from_value::<Vec<String>>(missing.clone())?;
            missing_ani_images.extend(paths);
        }
        if let Some(missing) = manifest["scripts"]["missing_icons"].as_object() {
            for ids in missing.values() {
                missing_item_icons.extend(serde_json::from_value::<Vec<u32>>(ids.clone())?);
            }
        }
        Ok(Self {
            name: name.into(),
            mounted,
            additions,
            packages,
            missing_ani_images,
            missing_item_icons,
        })
    }
}

pub struct Assets {
    /// 由移动入口或显式离屏触控回放设置。场景生成期间也必须知道所用的界面布局。
    pub(crate) touch_controls: bool,
    pub(crate) root: PathBuf,
    font_profile: Value,
    dialog_fonts: Option<crate::font::DialogFonts>,
    images: BTreeMap<String, CachedImage>,
    image_sources: BTreeMap<String, ImageLocation>,
    #[cfg(target_os = "macos")]
    image_reads: image_io::Prefetch,
    packages: BTreeMap<PathBuf, PackageArchive>,
    sprites: BTreeMap<(String, usize), CachedSprite>,
    sprite_frame: u64,
    sprite_lookup: String,
    wide_cutscene: Option<WideCutscene>,
    portraits: Vec<Portrait>,
    animations: BTreeMap<String, Arc<crate::animation::Clip>>,
    priest_weapon_layers: BTreeMap<u32, Arc<[(i32, String)]>>,
    checked_titles: std::collections::BTreeSet<String>,
    game_animations: BTreeMap<String, Arc<dnf_game::animation::AnimationClip>>,
    armor_resources: Option<Arc<dnf_game::character::action_effects::ArmorResources>>,
    shop_language: std::cell::OnceCell<ShopLanguage>,
    price_table: std::cell::OnceCell<dnf_pvf::equipment::PriceTable>,
    upgrade_effects: std::cell::OnceCell<dnf_pvf::parameter::UpgradeEffects>,
    equipment_rules: Option<Arc<EquipmentRules>>,
    equipment_index: Option<Arc<dnf_pvf::equipment::Catalog>>,
    /// 来源全目录核验为缺失的 ANI 引用，不能将项目漏打包当成空帧。
    missing_ani_images: std::collections::BTreeSet<String>,
    pub(crate) missing_item_icons: std::collections::BTreeSet<u32>,
    pub(crate) item_icon_decorations: BTreeMap<u32, crate::game_ui::item_info::IconDecoration>,
    avatar_missing: std::collections::BTreeSet<String>,
    avatar_images: Option<BTreeMap<String, (PathBuf, String)>>,
    // 正文淘汰后仍按已读摘要判定装备图与后挂载的场景图能否共用。
    loaded_avatar_images: BTreeMap<String, [u8; 32]>,
    localized_tables: std::cell::RefCell<BTreeMap<u32, BTreeMap<String, String>>>,
    /// 同一套 PVF 的转职与觉醒名称不会随帧改变，战场轮换显示时避免反复解析 CHR。
    job_titles: std::cell::RefCell<BTreeMap<(u8, u8, u8), String>>,
    mounted_manifests: BTreeMap<String, MountedManifest>,
    pub pvf: Arc<dnf_pvf::Archive>,
    pub(crate) experience_levels: dnf_game::character::experience::ExperienceLevels,
    pub(crate) pvp_rules: Arc<dnf_pvf::pvp::Rules>,
    pub strings: crate::strings::CStringManager,
    pub options: dnf_protocol::options::GameOptions,
    /// 423B41 选择频道后更新，整个客户端共用该资源分级。
    pub age_type: dnf_game::age_type::AgeType,
    light_servers: std::collections::BTreeSet<i32>,
    pub(crate) effect_monitor: dnf_game::particle_quality::EffectMonitor,
    pub(crate) particle_random: dnf_game::particle_scene::ParticleRandom,
    pub(crate) show_rank: bool,
    pub(crate) keyboard_names: Vec<String>,
    pub(crate) option_sd: dnf_pvf::sd::Document,
}

/// 只保留已解析的 Waiting 分层。角色身份、位置、裁剪和播放实例由各窗口独立持有。
struct Portrait {
    job: u8,
    growth: u8,
    appearance: Vec<dnf_protocol::Appearance>,
    motion: Arc<crate::appearance::AppearanceMotion>,
}

struct CachedSprite {
    sprite: Sprite,
    used_frame: u64,
}

struct CachedImage {
    raw: Vec<u8>,
    used_frame: u64,
    // 只记录因离屏而推迟解码的帧。与 IMG 正文同寿命，真正解码后移除。
    deferred: BTreeMap<usize, ([i32; 2], [usize; 2])>,
}

struct ImageLocation {
    package: PathBuf,
    entry: usize,
    sha256: [u8; 32],
}

/// 只折叠素材虚拟路径的 ASCII 大小写和斜杠。
pub fn normalize(path: &str) -> String {
    let mut result = path.replace('\\', "/");
    result.make_ascii_lowercase();
    result
}

/// 检查清单相对路径，防止绝对路径、盘符和父目录逃逸。
fn local_path(root: &Path, path: &str) -> Result<PathBuf> {
    ensure!(
        !path.contains(['\\', ':']) && !path.is_empty(),
        "invalid manifest path"
    );
    ensure!(
        Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "manifest path escapes asset root"
    );
    Ok(root.join(path))
}

/// 读取清单中的完整文件并核对 SHA-256，正文变化时明确失败。
pub(crate) fn checked(root: &Path, record: &Value, field: &str) -> Result<Vec<u8>> {
    let name = record[field].as_str().context("manifest path missing")?;
    let raw = fs::read(local_path(root, name)?).with_context(|| name.to_owned())?;
    verify_hash(&raw, record, name)?;
    Ok(raw)
}

/// 资源正文共用只读映射或不可变快照，校验规则与内存读取一致。
pub(crate) fn checked_file(root: &Path, record: &Value, field: &str) -> Result<dnf_pvf::FileBytes> {
    let name = record[field].as_str().context("manifest path missing")?;
    let raw = dnf_pvf::FileBytes::open(local_path(root, name)?)?;
    // 只读映射与不可变快照直接校验切片。Windows 通过锁定句柄读取，避免提前触页。
    #[cfg(not(windows))]
    verify_hash(&raw, record, name)?;
    #[cfg(windows)]
    {
        let mut hash = Sha256::new();
        for start in (0..raw.len()).step_by(64 * 1024) {
            hash.update(raw.read_range(start..(start + 64 * 1024).min(raw.len()))?);
        }
        ensure!(
            format!("{:x}", hash.finalize())
                == record["sha256"]
                    .as_str()
                    .context("manifest SHA256 missing")?,
            "asset SHA256 mismatch: {name}"
        );
    }
    Ok(raw)
}

/// 不同存储共用清单摘要比较，任何正文变化都明确失败。
fn verify_hash(raw: &[u8], record: &Value, name: &str) -> Result<()> {
    let expected = record["sha256"]
        .as_str()
        .context("manifest SHA256 missing")?;
    ensure!(
        format!("{:x}", Sha256::digest(raw)) == expected,
        "asset SHA256 mismatch: {name}"
    );
    Ok(())
}

/// 完整流式校验 NPK 后只保留文件、目录和条目摘要，不常驻包内全部压缩正文。
fn package_images(
    root: &Path,
    record: &Value,
) -> Result<(PathBuf, PackageArchive, BTreeMap<String, ImageLocation>)> {
    let name = record["output"]
        .as_str()
        .context("manifest NPK path missing")?;
    let path = local_path(root, name)?;
    #[cfg(windows)]
    let mut archive = {
        use std::io::{Read, Seek, SeekFrom};
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        options.share_mode(1);
        let mut file = options.open(&path)?;
        let mut hash = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        loop {
            let size = file.read(&mut buffer)?;
            if size == 0 {
                break;
            }
            hash.update(&buffer[..size]);
        }
        ensure!(
            format!("{:x}", hash.finalize())
                == record["sha256"]
                    .as_str()
                    .context("manifest SHA256 missing")?,
            "asset SHA256 mismatch: {name}"
        );
        file.seek(SeekFrom::Start(0))?;
        Archive::new(file, &dnf_npk::FILENAME_KEY, Default::default())?
    };
    // 移动端使用受保护资源的只读映射，目录和条目与快照共用相同验证。
    #[cfg(not(windows))]
    let archive = Archive::new(
        std::io::Cursor::new(checked_file(root, record, "output")?),
        &dnf_npk::FILENAME_KEY,
        Default::default(),
    )?;
    let entries: Vec<_> = archive
        .entries()
        .iter()
        .map(|e| (e.index, normalize(&e.path)))
        .collect();
    let mut images = BTreeMap::new();
    for (entry, name) in entries {
        #[cfg(windows)]
        let raw = archive.read_entry(entry)?;
        #[cfg(not(windows))]
        let raw = archive.entry_bytes(entry)?;
        ensure!(
            images
                .insert(
                    name.clone(),
                    ImageLocation {
                        package: path.clone(),
                        entry,
                        sha256: Sha256::digest(raw).into()
                    }
                )
                .is_none(),
            "ambiguous mounted IMG {name}"
        );
    }
    #[cfg(mobile_install)]
    let archive = {
        let mut archive = archive;
        archive.storage_mut().release_scanned_pages();
        archive
    };
    #[cfg(target_os = "macos")]
    let archive = image_io::Index::new(archive.entries());
    Ok((path, archive, images))
}

/// BB7E30 读取 GetTickCount，和 44B480、92B830 的 timeGetTime 分开。
pub(crate) fn effect_tick() -> u32 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            /// 读取启动后的毫秒低 32 位。
            fn GetTickCount() -> u32;
        }
        // 此接口无指针参数，仅查询系统时钟。
        unsafe { GetTickCount() }
    }
    #[cfg(not(windows))]
    {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u32
    }
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ShopLanguage {
    exact: BTreeMap<String, String>,
    prefixes: BTreeMap<String, String>,
    suffixes: BTreeMap<String, String>,
}

impl ShopLanguage {
    /// 67108F54、6710D0D0 与 6710D19F 按完整键、带款式前缀的顺序查词条。
    pub(crate) fn lookup(&self, key: &str) -> Option<String> {
        if let Some(text) = self.exact.get(key) {
            return Some(text.clone());
        }
        let (stem, suffix) = key.rsplit_once('[')?;
        let translated = self
            .prefixes
            .get(stem.trim_end())
            .or_else(|| self.exact.get(stem.trim_end()))?;
        Some(format!(
            "{}{}",
            translated,
            self.suffixes.get(&format!("[{suffix}"))?
        ))
    }
}
/// 47D066 按金币实例的实际金额一并设置地面图与落地声，1199 仍由 STK 提供。
pub(crate) fn gold_field(amount: u32) -> (i32, &'static str) {
    match amount {
        0..100 => (26, "GOLD_DROP1"),
        100..500 => (27, "GOLD_DROP2"),
        _ => (25, "GOLD_DROP2"),
    }
}

impl Assets {
    /// 423890、423B41 依据 CHANNELINFO 的大区号选择分级。换线重算，不沿用上个大区。
    pub(crate) fn apply_channel_age(&mut self, account: &str, group: u8) {
        use dnf_game::age_type::AgeType;
        self.age_type =
            AgeType::for_channel(AgeType::CITRIS_USER_AGE, account, group, &self.light_servers);
    }

    /// 417153、A77C90 只播放回包末项的移动音。编号零同样由 gold.stk 决定。
    pub(crate) fn play_reward_item(&self, scene: &mut crate::scene::Scene, rows: &[[u32; 2]]) -> Result<()> {
        if let Some(&[id, _]) = rows.last()
            && let Some(tag) = self.item_move_wav(id)?
        {
            scene.audio.play(&tag);
        }
        Ok(())
    }

    /// 487221 和 A77CA5 取物品虚表 +40。480605..48060F 把 STK 的 [move wav] 转到 +6C。
    pub(crate) fn item_move_wav(&self, id: u32) -> Result<Option<String>> {
        let catalog = self.equipped_catalog()?;
        if let Some(stk) = catalog.1.stackables.get(&id) {
            return Ok(stk.move_wav.clone().filter(|tag| !tag.is_empty()));
        }
        let fields = catalog.item_info(&self.pvf, id)?;
        let wav = fields.value("[move wav]");
        Ok((!wav.is_empty()).then(|| wav.to_owned()))
    }

    /// 商品、装扮实例和试穿共用 Citris.dll 的完整词条与款式前缀。
    pub(crate) fn shop_language(&self) -> Result<&ShopLanguage> {
        if self.shop_language.get().is_none() {
            let raw = fs::read(self.root.join("native/cash-shop-zh.json"))?;
            let _ = self.shop_language.set(serde_json::from_slice(&raw)?);
        }
        self.shop_language.get().context("missing shop language")
    }

    /// 仅供诊断输出实际缓冲区容量及条目数，不把估算容器开销混入进程内存指标。
    pub fn cache_memory(&self) -> Value {
        let tables = self.localized_tables.borrow();
        #[cfg(target_os = "macos")]
        let prefetch = [self.image_reads.hits, self.image_reads.misses];
        #[cfg(not(target_os = "macos"))]
        let prefetch = [0usize;2];
        serde_json::json!({"img_prefetch_hits":prefetch[0],"img_demand_reads":prefetch[1],"img_bytes":self.images.values().map(|v|v.raw.capacity()).sum::<usize>(),
            "img_count":self.images.len(),"decoded_sprite_bytes":self.sprites.values().map(|v|v.sprite.cached_bytes()).sum::<usize>(),
            "decoded_sprite_count":self.sprites.len(),"localized_table_count":tables.len(),
            "localized_string_count":tables.values().map(|v|v.len()).sum::<usize>(),
            "localized_string_bytes":tables.values().flat_map(|v|v.iter()).map(|(k,v)|k.capacity()+v.capacity()).sum::<usize>(),
            "game_animation_count":self.game_animations.len(),"ui_animation_count":self.animations.len()})
    }
    /// 在公共窗口帧边界标记本帧真正使用的贴图，不依赖场景名称或职业特判。
    pub(crate) fn begin_frame(&mut self) {
        self.sprite_frame = self.sprite_frame.wrapping_add(1);
        if let Some(fonts) = &mut self.dialog_fonts {
            fonts.title.begin_frame();
            fonts.body.begin_frame();
        }
    }

    /// 解码缓存采用 16 MiB 软预算；当前帧仍可超预算，旧场景和旧动画帧按最近使用顺序释放。
    pub(crate) fn finish_frame(&mut self) {
        if !self.sprite_frame.is_multiple_of(64) {
            return;
        }
        const BUDGET: usize = 16 * 1024 * 1024;
        let mut bytes: usize = self.sprites.values().map(|v| v.sprite.cached_bytes()).sum();
        if bytes > BUDGET {
            let mut old: Vec<_> = self
                .sprites
                .iter()
                .filter(|(_, v)| v.used_frame != self.sprite_frame)
                .map(|(k, v)| (v.used_frame, k.clone()))
                .collect();
            old.sort_unstable();
            for (_, key) in old {
                if bytes <= BUDGET {
                    break;
                }
                if let Some(entry) = self.sprites.remove(&key) {
                    bytes = bytes.saturating_sub(entry.sprite.cached_bytes());
                }
            }
        }
        // 压缩正文与解码帧采用独立预算；条目位置和摘要始终保留，可安全再次读取。
        #[cfg(target_os = "macos")]
        self.image_reads.clear();
        let mut bytes: usize = self.images.values().map(|v| v.raw.capacity()).sum();
        if bytes > IMAGE_BUDGET {
            let mut old: Vec<_> = self
                .images
                .iter()
                .filter(|(_, v)| v.used_frame != self.sprite_frame)
                .map(|(k, v)| (v.used_frame, k.clone()))
                .collect();
            old.sort_unstable();
            for (_, key) in old {
                if bytes <= IMAGE_BUDGET {
                    break;
                }
                if let Some(entry) = self.images.remove(&key) {
                    bytes = bytes.saturating_sub(entry.raw.capacity());
                }
            }
        }
    }
    /// 同一套外观不随 HUD 重建反复解析 CHR、EQU 和 LAY。按最近使用顺序保留一场满员对局。
    pub(crate) fn portrait_motion(
        &mut self,
        character: &dnf_protocol::Character,
    ) -> Result<Arc<crate::appearance::AppearanceMotion>> {
        let growth = character.grow_type();
        if let Some(index) = self.portraits.iter().position(|entry| {
            entry.job == character.job
                && entry.growth == growth
                && entry.appearance == character.appearance
        }) {
            self.portraits[..=index].rotate_right(1);
            return Ok(self.portraits[0].motion.clone());
        }
        let motion = Arc::new(crate::appearance::AppearanceMotion::load(
            self,
            character,
            "[waiting motion]",
        )?);
        self.portraits.insert(
            0,
            Portrait {
                job: character.job,
                growth,
                appearance: character.appearance.clone(),
                motion: motion.clone(),
            },
        );
        self.portraits.truncate(dnf_protocol::nudp::PEER_COUNT);
        Ok(motion)
    }

    /// 角色选择和离屏回放使用相同的职业动作资源清单。
    pub(crate) fn mount_swordman(&mut self)->Result<()> {
        for name in ["mastery", "masteryimpact", "masteryblunt", "masteryguard", "masteryrush", "moonlight", "illusion", "hundredsword", "gorecross", "wavehop", "vanekhazan", "steal",
            "standalonewave",
            "wavearea", "waveeye", "berserker", "frenzy", "bloodblast", "bloodskills", "giveblood", "bloodball", "personalcast", "bloodcolumn", "saya", "wavemark", "reflectguard", "asurawave", "ghost"] {
            self.mount(&format!("{name}-resources.json"))?;
        }
        Ok(())
    }
    /// 一次会话中各动作共用同一份转职图包清单，避免逐动作重读清单并重复计算哈希。
    pub(crate) fn mount_career(&mut self) -> Result<()> {
        if !self.mounted_manifests.contains_key("career-resources.json") {
            self.mount("career-resources.json")?;
        }
        Ok(())
    }

    /// 个人信息与组队请求按同一个成长和觉醒索引读取职业名称。
    pub fn job_title(&self, character: &dnf_protocol::Character) -> Result<String> {
        self.growth_title(character.job, character.grow_type(), character.awakening_type())
    }

    /// 4E4EA0 → 4E4BE0 组队与公会成员共用转职、觉醒名称。
    pub(crate) fn growth_title(&self, job: u8, growth: u8, awakening: u8) -> Result<String> {
        let key = (job, growth, awakening);
        if let Some(title) = self.job_titles.borrow().get(&key) {
            return Ok(title.clone());
        }
        let (_, declaration) = dnf_pvf::character::Document::for_job(&self.pvf, job)?;
        let title = match awakening {
            0 => declaration.growtype_names.get(usize::from(growth)),
            1 => declaration
                .growtypes
                .get(&(growth + 1))
                .and_then(|group| group.awakening_names.as_ref())
                .map(|names| &names[0]),
            _ => None,
        }
        .context("job name outside native table")?;
        let title = self.script_text(title)?;
        self.job_titles.borrow_mut().insert(key, title.clone());
        Ok(title)
    }

    /// 按原 string.lst 的表编号与 Citris StringPack 同名词条包解析脚本文本引用，不把键当作显示名。
    pub fn script_text(&self, value: &dnf_pvf::character::TextValue) -> Result<String> {
        self.optional_script_text(value)?
            .with_context(|| format!("localized string {value:?} missing"))
    }
    /// 物品的副名、描述等可选词条可能未翻译；整张表缺失仍须报告。
    pub fn optional_script_text(
        &self,
        value: &dnf_pvf::character::TextValue,
    ) -> Result<Option<String>> {
        use dnf_pvf::character::TextValue;
        match value {
            TextValue::Literal { text } => Ok(Some(text.clone())),
            TextValue::Reference { table, key } => {
                // 同一档案内的技能名、说明、属性等引用共享原编号表，悬停不反复解码整个词条包。
                let mut cache = self.localized_tables.borrow_mut();
                if let std::collections::btree_map::Entry::Vacant(entry) = cache.entry(*table) {
                    let tables =
                        dnf_pvf::appearance::numbered_paths(&self.pvf.read("string.lst")?)?;
                    let path = tables.get(table).context("script string table missing")?;
                    entry.insert(self.script_strings(path)?);
                }
                Ok(cache[table].get(key).cloned())
            }
        }
    }
    /// 按 string.lst 的文件名定位中文词条，入场加载和按需查询共用同一映射。
    fn script_strings(&self, path: &str) -> Result<BTreeMap<String, String>> {
        let name = path
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix(".kor.str"))
            .context("unsupported localized string table")?;
        self.chinese_strings(&format!("Strings/{}.txt",name.to_ascii_lowercase()))
    }

    /// 角色入场和离屏说明共用当前 PVF 的装备规则。解析规则期间并行准备物品词条和回收价。
    pub(crate) fn equipment_rules(&mut self) -> Result<Arc<EquipmentRules>> {
        if let Some(rules) = &self.equipment_rules {
            return Ok(rules.clone());
        }
        let archive = &self.pvf;
        let rules = std::thread::scope(|scope| -> Result<_> {
            let rules = std::thread::Builder::new()
                .spawn_scoped(scope, || EquipmentRules::load(archive))?;
            self.price_table()?;
            // item-info-resources.json 已校验这三张表，编号按本次挂载的 string.lst 解析。
            let paths = dnf_pvf::appearance::numbered_paths(&archive.read("string.lst")?)?;
            let mut cache = self.localized_tables.borrow_mut();
            for (id, path) in paths {
                if matches!(
                    path.as_str(),
                    "equipment/equipment.kor.str"
                        | "stackable/stackable.kor.str"
                        | "creature/creature.kor.str"
                ) && let std::collections::btree_map::Entry::Vacant(entry) = cache.entry(id)
                {
                    entry.insert(self.script_strings(&path)?);
                }
            }
            rules
                .join()
                .map_err(|_| anyhow::anyhow!("equipment rules worker panicked"))?
        })?;
        let rules = Arc::new(rules);
        self.equipment_rules = Some(rules.clone());
        Ok(rules)
    }

    /// 同一 PVF 只解析一次两张光晕表。424A53 右移一位取得等级，最低位决定是否增幅。
    pub(crate) fn weapon_effect(&self, attribute: u8) -> Result<Option<&dnf_pvf::parameter::UpgradeEffect>> {
        if self.upgrade_effects.get().is_none() {
            let doc = dnf_pvf::parameter::EtcParameterDocument::parse(&self.pvf.read("etc/etcparameter.etc")?)?;
            let _ = self.upgrade_effects.set(doc.upgrade_effects()?);
        }
        let effects = self.upgrade_effects.get().context("missing upgrade effects")?;
        Ok(effects.get(attribute >> 1, attribute & 1 != 0))
    }

    /// 单独预览消耗品时只需要价格表，不必建立角色的装备规则。
    pub(crate) fn price_table(&self) -> Result<&dnf_pvf::equipment::PriceTable> {
        if self.price_table.get().is_none() {
            let _ = self
                .price_table
                .set(dnf_pvf::equipment::PriceTable::load(&self.pvf)?);
        }
        self.price_table.get().context("missing PriceTable")
    }

    /// 同一份当前 PVF 只建立一次装备注册表，图标与动作读取同一份声明。
    pub fn equipment(&mut self) -> Result<Arc<dnf_pvf::equipment::Catalog>> {
        if self.equipment_index.is_none() {
            self.equipment_index = Some(Arc::new(dnf_pvf::equipment::Catalog::load_runtime(
                &self.pvf,
            )?));
        }
        Ok(self.equipment_index.as_ref().unwrap().clone())
    }
    /// 界面事件只能借用绘制阶段已载入的注册表。
    pub fn equipped_catalog(&self) -> Result<&dnf_pvf::equipment::Catalog> {
        self.equipment_index
            .as_deref()
            .context("equipment catalog not loaded")
    }
    /// 仅跳过本机原始资源目录已确认缺失的装扮层，包损坏及非清单缺失继续报告错误。
    pub fn missing_avatar_layer(&mut self, path: &str, variation: [u32; 2]) -> Result<bool> {
        if self.avatar_images.is_none() {
            self.load_avatar_image("")?;
        }
        if self.avatar_missing.contains(path) {
            return Ok(true);
        }
        for frame in &self.animation(path)?.frames {
            if let Some((image, _)) = &frame.image {
                let name = normalize(&crate::appearance::image_path(image, variation)?);
                let name = if name.starts_with("sprite/") {
                    name
                } else {
                    format!("sprite/{name}")
                };
                if self.avatar_missing.contains(&name) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    /// 先读取装扮清单，命中时才打开对应 NPK 并核对该 IMG，避免一次装入全部职业。
    fn load_avatar_image(&mut self, path: &str) -> Result<()> {
        if self.avatar_images.is_none() {
            let manifest: Value = serde_json::from_slice(
                &fs::read(self.root.join("avatar-equipment-runtime.json"))
                    .context("build avatar images with tools/avatar_resources.py --pack")?,
            )?;
            let equipment: Value = serde_json::from_slice(
                &fs::read(self.root.join("equipment-runtime.json"))
                    .context("build equipment images with tools/equipment_resources.py")?,
            )?;
            ensure!(manifest["schema_version"] == 1, "invalid avatar manifest");
            ensure!(
                equipment["schema_version"] == 1,
                "invalid equipment manifest"
            );
            let mut images = BTreeMap::new();
            for package in manifest["packages"]
                .as_array()
                .context("missing avatar packages")?
                .iter()
                .chain(
                    equipment["packages"]
                        .as_array()
                        .context("missing equipment packages")?,
                )
            {
                let file = local_path(
                    &self.root,
                    package["output"].as_str().context("missing avatar NPK")?,
                )?;
                for (name, hash) in package["entries"]
                    .as_object()
                    .context("missing avatar image hashes")?
                {
                    ensure!(
                        images
                            .insert(
                                normalize(name),
                                (
                                    file.clone(),
                                    hash.as_str().context("invalid IMG hash")?.to_owned()
                                )
                            )
                            .is_none(),
                        "ambiguous avatar image {name}"
                    );
                }
            }
            for key in ["missing_ani", "unresolved_images"] {
                self.avatar_missing.extend(
                    manifest[key]
                        .as_object()
                        .context("missing avatar audit")?
                        .keys()
                        .map(|s| normalize(s)),
                );
                self.avatar_missing.extend(
                    equipment[key]
                        .as_object()
                        .context("missing equipment audit")?
                        .keys()
                        .map(|s| normalize(s)),
                );
            }
            self.avatar_images = Some(images);
        }
        if let Some((file, hash)) = self
            .avatar_images
            .as_ref()
            .and_then(|images| images.get(path))
        {
            let raw = Archive::open(file)?.read(path)?;
            let digest = Sha256::digest(&raw);
            ensure!(
                format!("{digest:x}") == *hash,
                "avatar IMG SHA256 mismatch: {path}"
            );
            self.images.insert(
                path.to_owned(),
                CachedImage {
                    raw,
                    used_frame: self.sprite_frame,
                    deferred: BTreeMap::new(),
                },
            );
            self.loaded_avatar_images.insert(path.to_owned(), digest.into());
        }
        Ok(())
    }
    /// 为公共播放实例注册已解析的原始 ANI 及其 IMG 变化索引，不生成伪造 PVF 文件。
    pub fn varied_animation(
        &mut self,
        path: &str,
        variation: [u32; 2],
        timing_path: &str,
    ) -> Result<String> {
        let key = format!(
            "instance/{}/{}/{}/{}",
            normalize(path),
            variation[0],
            variation[1],
            normalize(timing_path)
        );
        if !self.animations.contains_key(&key) {
            let mut clip = (*self.animation(path)?).clone();
            let timing = self.animation(timing_path)?;
            let mut game_clip = (*self.game_animation(path)?).clone();
            game_clip.copy_frame_delays_from(self.game_animation(timing_path)?.as_ref());
            // 4DBD90 逐帧把主体延迟写入附加层，只覆盖双方均存在的帧。
            for (frame, reference) in clip.frames.iter_mut().zip(&timing.frames) {
                frame.delay = reference.delay;
            }
            for frame in &mut clip.frames {
                if let Some((image, _)) = &mut frame.image {
                    *image = crate::appearance::image_path(image, variation)?;
                    // ADBD76..ADBD9E、AD5C82：装备帧没有图像时仍然推进时钟。
                    if !self.missing_ani_images.is_empty() {
                        let key = Self::sprite_path(image);
                        if self.missing_ani_images.contains(&key)
                            && !self.image_sources.contains_key(&key)
                        {
                            frame.image = None;
                        }
                    }
                }
            }
            self.animations.insert(key.clone(), Arc::new(clip));
            self.game_animations
                .insert(key.clone(), Arc::new(game_clip));
        }
        Ok(key)
    }
    /// 为游戏对象读取保留原循环、标志与攻击框的共享 ANI，不让 UI 时间轴决定角色动作。
    pub fn game_animation(
        &mut self,
        path: &str,
    ) -> Result<Arc<dnf_game::animation::AnimationClip>> {
        let key = normalize(path);
        if let Some(clip) = self.game_animations.get(&key) {
            return Ok(clip.clone());
        }
        let source = dnf_pvf::ani::Animation::parse_for_playback(&self.pvf.read(&key)?)?;
        let clip = Arc::new(dnf_game::animation::AnimationClip::from_animation(&source)?);
        #[cfg(target_os = "macos")]
        for image in source.image_paths.iter().filter_map(|item| item.text.as_deref()) {
            self.prefetch_image(image);
        }
        self.game_animations.insert(key, clip.clone());
        Ok(clip)
    }
    /// 同一资源根的全部活动角色共享霸体受击声明，独立播放时钟留在各角色上。
    pub(crate) fn armor_resources(
        &mut self,
    ) -> Result<Arc<dnf_game::character::action_effects::ArmorResources>> {
        use dnf_game::character::action_effects::{ARMOR_DAMAGE, ArmorResources};
        if let Some(resources) = &self.armor_resources {
            return Ok(resources.clone());
        }
        let light = self.game_animation(ARMOR_DAMAGE)?;
        let resources = Arc::new(ArmorResources::load(&self.pvf, light)?);
        self.armor_resources = Some(resources.clone());
        Ok(resources)
    }
    /// 从本地清单加载键盘名称表和设置窗口布局，不把 EXE 地址当成运行时路径。
    pub(crate) fn mount_options(&mut self) -> Result<()> {
        self.mount("option-resources.json")?;
        if self.keyboard_names.is_empty() {
            let bytes = fs::read(local_path(&self.root, "native/keyboard.json")?)?;
            ensure!(
                format!("{:x}", Sha256::digest(&bytes))
                    == "4fd2f9213fdf26f8673dedae8146ce2cb2e7a4aa60666e7117caf2486b195a58",
                "keyboard name table mismatch"
            );
            let names: Vec<String> = serde_json::from_slice(&bytes)?;
            ensure!(
                names.len() == usize::from(dnf_protocol::options::NOT_USE) + 1,
                "keyboard name table length"
            );
            self.option_sd =
                dnf_pvf::sd::Document::parse(&self.pvf.read("data/ui/option_extend.sd")?)?;
            self.keyboard_names = names;
        }
        Ok(())
    }

    /// 94E7F0 以当前绑定查名称，未分配使用 336 号词条。
    pub(crate) fn key_name(&self, action: usize) -> Result<&str> {
        let key = self.options.keys.0[action];
        if key == dnf_protocol::options::NOT_USE {
            return self.strings.getStr(336);
        }
        self.keyboard_names
            .get(usize::from(key))
            .map(String::as_str)
            .context("missing keyboard name")
    }
    /// 完整校验后挂载清单。跨清单同名且正文相同的 IMG 复用首次登记的位置。
    pub fn mount(&mut self, manifest_name: &str) -> Result<()> {
        let raw = fs::read(local_path(&self.root, manifest_name)?)?;
        let digest: [u8; 32] = Sha256::digest(&raw).into();
        if self
            .mounted_manifests
            .get(manifest_name)
            .is_some_and(|m| m.raw == digest)
        {
            return Ok(());
        }
        let manifest: Value = serde_json::from_slice(&raw)?;
        let mounted = MountedManifest::read(digest, &manifest)?;
        if let Some(previous) = self.mounted_manifests.get_mut(manifest_name) {
            ensure!(
                previous.resources == mounted.resources,
                "mounted resource manifest changed: {manifest_name}"
            );
            *previous = mounted;
            return Ok(());
        }
        self.install_manifest(PreparedManifest::parse(
            &self.root,
            manifest_name,
            manifest,
            mounted,
        )?)
    }

    /// 预备工作不接触场景、渲染器和图像缓存，只验证尚未挂载的清单。
    pub(crate) fn missing_manifests(&self, groups: &[&[&'static str]]) -> Vec<&'static str> {
        let mut names = Vec::new();
        for &name in groups.iter().flat_map(|group| group.iter()) {
            if !self.mounted_manifests.contains_key(name) && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// 在主线程对照当前已挂载的虚拟路径，整份检查成功才发布新资源。
    pub(crate) fn install_manifest(&mut self, prepared: PreparedManifest) -> Result<()> {
        let PreparedManifest {
            name: manifest_name,
            mounted,
            mut additions,
            packages,
            missing_ani_images,
            missing_item_icons,
        } = prepared;
        if let Some(existing) = self.mounted_manifests.get(&manifest_name) {
            ensure!(
                existing.resources == mounted.resources,
                "mounted resource manifest changed: {manifest_name}"
            );
            return Ok(());
        }
        for (name, location) in &additions {
            let existing = self.image_sources.get(name).map(|source| &source.sha256)
                .or_else(|| self.loaded_avatar_images.get(name));
            let compatible = existing.map_or_else(
                || !self.images.contains_key(name),
                |hash| *hash == location.sha256,
            );
            ensure!(compatible, "ambiguous mounted IMG {name}");
        }
        self.missing_ani_images.extend(missing_ani_images);
        self.missing_item_icons.extend(missing_item_icons);
        additions.retain(|name, _| !self.image_sources.contains_key(name));
        self.image_sources.extend(additions);
        self.packages.extend(packages);
        self.mounted_manifests.insert(manifest_name, mounted);
        Ok(())
    }

    /// 读取清单已校验的本地 GBK 词条包，不访问系统或原客户端目录。
    pub fn chinese_strings(&self, path: &str) -> Result<BTreeMap<String, String>> {
        let raw = fs::read(local_path(&self.root, path)?)?;
        dnf_pvf::channel::strings(&raw)
    }

    /// 挂载本机 Citris 原始中文编号词条，角色窗口与公共弹窗按相同编号取文案。
    pub fn load_chinese_numbered_strings(&mut self) -> Result<()> {
        self.mount("character-language.json")?;
        let raw = fs::read(local_path(&self.root, "native/ui-numbered-zh.str")?)?;
        let text = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(&raw)
            .context("invalid Chinese numbered strings")?;
        self.strings.install_numbered(&text)?;
        // 覆盖表随 Git 分发，原版两张表仍独立接受来源清单校验。
        let path = self.root.join("native/ui-numbered-override.str");
        let overrides = fs::read_to_string(&path)
            .with_context(|| format!("无法读取 UTF-8 词条覆盖表 {}", path.display()))?;
        self.strings.install_overrides(&overrides)
            .with_context(|| format!("词条覆盖表无效 {}", path.display()))
    }

    /// 从当前 PVF 加载动画并缓存不可变帧，各控件持有各自播放实例。
    pub fn animation(&mut self, path: &str) -> Result<Arc<crate::animation::Clip>> {
        // 地图和外观已持有规范路径，重建控件时直接借用键，不再逐层分配临时字符串。
        if let Some(clip) = self.animations.get(path) {
            return Ok(clip.clone());
        }
        let path = normalize(path);
        if let Some(clip) = self.animations.get(&path) {
            return Ok(clip.clone());
        }
        let clip = Arc::new(crate::animation::Clip::parse(&self.pvf.read(&path)?)?);
        #[cfg(target_os = "macos")]
        {
            let mut last = None;
            for (image, _) in clip.frames.iter().filter_map(|frame| frame.image.as_ref()) {
                if last != Some(image) {
                    self.prefetch_image(image);
                    last = Some(image);
                }
            }
        }
        self.animations.insert(path, clip.clone());
        Ok(clip)
    }
    /// 离屏回放装入地图前重置本场随机流和毫秒来源，让两次进程可按相同输入比较粒子。
    #[cfg(test)]
    pub(crate) fn reset_replay_particles(&mut self) {
        self.particle_random = dnf_game::particle_scene::ParticleRandom {
            clock: || 0,
            ..Default::default()
        };
    }

    /// 按明确清单挂载选取后的 NPK，拒绝任何跨包重复虚拟名称。
    pub fn open(root: &Path) -> Result<Self> {
        let manifest_raw = fs::read(root.join("ui-resources.json"))?;
        let manifest: Value = serde_json::from_slice(&manifest_raw)?;
        ensure!(
            manifest["schema_version"] == 1,
            "unsupported UI resource manifest"
        );
        let mut image_sources = BTreeMap::new();
        let mut packages = BTreeMap::new();
        for pack in manifest["packages"]
            .as_array()
            .context("packages missing")?
        {
            let (file, archive, entries) = package_images(root, pack)?;
            for (name, location) in entries {
                ensure!(
                    !image_sources.contains_key(&name),
                    "ambiguous mounted IMG {name}"
                );
                image_sources.insert(name, location);
            }
            packages.insert(file, archive);
        }
        // PVF 是可编辑归档；来源 SHA 仅记录 provenance，运行时以目录和条目 CRC 校验当前版本。
        let pvf = dnf_pvf::Archive::open(root.join("Script.pvf"), &Default::default())?;
        for font in manifest["fonts"].as_array().context("fonts missing")? {
            checked(root, font, "path")?;
        }
        let font_profile: Value = serde_json::from_slice(
            &fs::read(root.join("ui-font.json"))
                .context("configure UI font with tools/configure_ui_font.py")?,
        )?;
        ensure!(
            font_profile["schema_version"] == 1,
            "unsupported UI font configuration"
        );
        let raw = checked(root, &manifest["native_strings"], "path")?;
        let text = encoding_rs::EUC_KR
            .decode_without_bom_handling_and_without_replacement(&raw)
            .context("invalid CP949 numbered strings")?;
        let mut strings = crate::strings::CStringManager::default();
        strings.install_numbered(&text)?;
        Ok(Self {
            root: root.to_owned(),
            touch_controls: false,
            font_profile,
            dialog_fonts: None,
            images: BTreeMap::new(),
            image_sources,
            #[cfg(target_os = "macos")]
            image_reads: Default::default(),
            packages,
            sprites: BTreeMap::new(),
            sprite_frame: 0,
            sprite_lookup: String::new(),
            wide_cutscene: None,
            portraits: Default::default(),
            animations: BTreeMap::new(),
            priest_weapon_layers: BTreeMap::new(),
            checked_titles: Default::default(),
            game_animations: BTreeMap::new(),
            armor_resources: None,
            shop_language: Default::default(),
            equipment_index: None,
            price_table: Default::default(),
            upgrade_effects: Default::default(),
            equipment_rules: None,
            missing_item_icons: Default::default(),
            missing_ani_images: Default::default(),
            item_icon_decorations: Default::default(),
            avatar_missing: Default::default(),
            avatar_images: None,
            loaded_avatar_images: Default::default(),
            localized_tables: Default::default(),
            job_titles: Default::default(),
            mounted_manifests: [(
                "ui-resources.json".into(),
                MountedManifest::read(Sha256::digest(&manifest_raw).into(), &manifest)?,
            )]
            .into(),
            experience_levels: dnf_game::character::experience::ExperienceLevels::load(&pvf)?,
            pvp_rules: Arc::new(dnf_pvf::pvp::Rules::load(&pvf)?),
            light_servers: dnf_pvf::channel::light_servers(&pvf)?,
            age_type: Default::default(),
            pvf: Arc::new(pvf),
            strings,
            options: Default::default(),
            effect_monitor: dnf_game::particle_quality::EffectMonitor::new(effect_tick()),
            particle_random: Default::default(),
            show_rank: false,
            keyboard_names: Vec::new(),
            option_sd: Default::default(),
        })
    }

    /// 移动端优先使用系统字面。iOS 上系统查询可能只返回西文字面，按字形回退到随包字体。
    #[cfg(mobile_platform)]
    pub fn font(&self) -> Result<crate::font::FontSource> {
        let size = self.font_profile["faces"][0]["pixel_size"].as_f64().context("UI font pixel size missing")?;
        let source = crate::font::FontSource::mobile(size as f32)?;
        #[cfg(any(target_os = "ios", target_env = "ohos"))]
        let source = source.with_bundled_fallback(self.bundled_font()?, size as f32);
        Ok(source)
    }

    /// 桌面按随包配置保留点阵模式和字符优先范围。
    #[cfg(not(mobile_platform))]
    pub fn font(&self) -> Result<crate::font::FontSource> {
        self.bundled_font()
    }

    /// 统一校验随包字体正文并读取清单指定的字面序号。
    #[cfg(not(target_os = "android"))]
    pub(crate) fn bundled_font(&self) -> Result<crate::font::FontSource> {
        let faces = self.font_profile["faces"]
            .as_array()
            .context("UI font faces missing")?;
        let mut sources = Vec::new();
        for face in faces {
            let raw = checked_file(&self.root, face, "path")?;
            sources.push(crate::font::FontFaceSource {
                raw: Arc::new(raw),
                index: usize::try_from(
                    face["face_index"]
                        .as_u64()
                        .context("UI font face index missing")?,
                )?,
                pixel_size: face["pixel_size"]
                    .as_f64()
                    .context("UI font pixel size missing")? as f32,
                preferred_ranges: face
                    .get("preferred_ranges")
                    .map(|ranges| serde_json::from_value(ranges.clone()))
                    .transpose()
                    .context("invalid UI font character ranges")?
                    .unwrap_or_default(),
            });
        }
        Ok(crate::font::FontSource {
            faces: sources,
            monochrome: self.font_profile["monochrome"]
                .as_bool()
                .context("UI font monochrome setting missing")?,
        })
    }

    /// 首次打开对话框时按平台选取字体，普通界面继续使用原配置。
    pub(crate) fn dialog_fonts(&mut self) -> Result<&mut crate::font::DialogFonts> {
        if self.dialog_fonts.is_none() {
            #[cfg(windows)]
            let fonts = {
                let record: Value = serde_json::from_slice(
                    &fs::read(self.root.join("npc-dialog-font.json"))
                        .context("configure NPC font with tools/configure_ui_font.py --npc-dialog")?,
                )?;
                let raw = checked_file(&self.root, &record, "path")?;
                let index = usize::try_from(
                    record["face_index"]
                        .as_u64()
                        .context("dialog font face missing")?,
                )?;
                crate::font::DialogFonts::new(raw, index, serde_json::from_value(record)?)?
            };
            #[cfg(not(windows))]
            let fonts = crate::font::DialogFonts::system(|| self.font())?;
            self.dialog_fonts = Some(fonts);
        }
        self.dialog_fonts.as_mut().context("missing dialog fonts")
    }

    /// 统一 ANI 相对路径与 Sprite 完整路径，缓存与索引检查使用同一键。
    fn sprite_path(path: &str) -> String {
        let mut key = String::new();
        Self::sprite_key(&mut key, path);
        key
    }

    /// 复用查询缓冲区，折叠斜杠和 ASCII 大小写。UTF-8 的其它字节保持原样。
    fn sprite_key(key: &mut String, path: &str) {
        key.clear();
        let body = if path.as_bytes().get(..6).is_some_and(|s| s.eq_ignore_ascii_case(b"sprite"))
            && matches!(path.as_bytes().get(6), Some(b'/' | b'\\'))
        {
            &path[7..]
        } else {
            path
        };
        key.push_str("sprite/");
        for (i, part) in body.split('\\').enumerate() {
            if i != 0 { key.push('/'); }
            key.push_str(part);
        }
        key[7..].make_ascii_lowercase();
    }

    /// 原包部分称号的末帧越过 IMG 索引。只清空对应帧的图像，保留时间轴和事件。
    pub(crate) fn check_title_frames(&mut self, path: &str) -> Result<()> {
        let path = normalize(path);
        if self.checked_titles.contains(&path) {
            return Ok(());
        }
        let clip = self.animation(&path)?;
        let mut counts = BTreeMap::new();
        for (i, frame) in clip.frames.iter().enumerate() {
            let Some((image, index)) = &frame.image else {
                continue;
            };
            let count = match counts.entry(image) {
                std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    *e.insert(self.sprite_image(Self::sprite_path(image))?.frames().len())
                }
            };
            if *index as usize >= count {
                let visual = self
                    .animations
                    .get_mut(&path)
                    .context("title ANI missing")?;
                Arc::make_mut(visual).frames[i].image = None;
            }
        }
        self.checked_titles.insert(path);
        Ok(())
    }

    /// 读取并校验原始 IMG，检查帧号时无需提前解压全部像素。
    pub(crate) fn sprite_count(&mut self, path: &str) -> Result<i32> {
        Ok(self.sprite_image(Self::sprite_path(path))?.frames().len().try_into()?)
    }

    /// 预读是可取消的提示，未挂载、装扮变化和缺图仍由正常路径处理。
    #[cfg(target_os = "macos")]
    fn prefetch_image(&mut self, image: &str) {
        let name = Self::sprite_path(image);
        if self.images.contains_key(&name) { return; }
        if let Some(location) = self.image_sources.get(&name)
            && let Some(archive) = self.packages.get(&location.package)
            && let Ok(entry) = archive.entry(location)
        {
            self.image_reads.enqueue(name, entry);
        }
    }

    /// 按规范化后的路径装入 IMG。
    fn sprite_image(&mut self, path: String) -> Result<Image<'_>> {
        if !self.images.contains_key(&path) {
            if let Some(location) = self.image_sources.get(&path) {
                let archive = self.packages.get_mut(&location.package).context("mounted NPK missing")?;
                #[cfg(target_os = "macos")]
                let raw = self.image_reads.read(&path, archive.entry(location)?)?;
                #[cfg(not(target_os = "macos"))]
                let raw = {
                    let raw = archive.read_entry(location.entry)?;
                    ensure!(
                        <[u8; 32]>::from(Sha256::digest(&raw)) == location.sha256,
                        "IMG SHA256 mismatch: {path}"
                    );
                    raw
                };
                self.images.insert(
                    path.clone(),
                    CachedImage {
                        raw,
                        used_frame: self.sprite_frame,
                        deferred: BTreeMap::new(),
                    },
                );
            } else {
                self.load_avatar_image(&path)?;
            }
        }
        let raw = self
            .images
            .get(&path)
            .with_context(|| format!("IMG not packaged: {path}"))?;
        Image::parse(&raw.raw)
    }

    /// 将 IMG 原始颜色转换为 RGBA 并缓存，保留裁剪位置和逻辑画布尺寸。
    pub fn sprite(&mut self, path: &str, index: i32) -> Result<Sprite> {
        self.sprite_if_visible(path, index, |_, _| true)?.context("missing requested sprite")
    }

    /// 先解析 IMG 引用帧的裁剪边和实际尺寸，只有需要绘制时才解压像素、续用解码缓存。
    pub(crate) fn sprite_if_visible(
        &mut self,
        path: &str,
        index: i32,
        visible: impl Fn([i32; 2], [usize; 2]) -> bool,
    ) -> Result<Option<Sprite>> {
        ensure!(index >= 0, "negative IMG frame index");
        Self::sprite_key(&mut self.sprite_lookup, path);
        let path = std::mem::take(&mut self.sprite_lookup);
        let key = (path, index as usize);
        if let Some(entry) = self.sprites.get_mut(&key) {
            if !visible(entry.sprite.trim, [entry.sprite.width, entry.sprite.height]) {
                self.sprite_lookup = key.0;
                return Ok(None);
            }
            entry.used_frame = self.sprite_frame;
            if let Some(image) = self.images.get_mut(&key.0) {
                image.used_frame = self.sprite_frame;
            }
            self.sprite_lookup = key.0;
            return Ok(Some(entry.sprite.clone()));
        }
        let path = &key.0;
        if let Some(&(trim, size)) = self.images.get(path).and_then(|img| img.deferred.get(&key.1))
            && !visible(trim, size)
        {
            self.sprite_lookup = key.0;
            return Ok(None);
        }
        let image = self.sprite_image(path.clone())?;
        let (_, frame) = image
            .resolve(index as usize)
            .with_context(|| format!("IMG {path} frame {index}"))?;
        let trim = [frame.trim_x as i32, frame.trim_y as i32];
        let size = [frame.width as usize, frame.height as usize];
        if !visible(trim, size) {
            self.images.get_mut(path).unwrap().deferred.insert(key.1, (trim, size));
            self.sprite_lookup = key.0;
            return Ok(None);
        }
        let sprite = Self::decode_sprite(&image, key.1, frame)?;
        let stored = self.images.get_mut(path).unwrap();
        stored.used_frame = self.sprite_frame;
        stored.deferred.remove(&key.1);
        self.sprites.insert(
            key,
            CachedSprite {
                sprite: sprite.clone(),
                used_frame: self.sprite_frame,
            },
        );
        Ok(Some(sprite))
    }

    /// 静态背景的上沿独立查询，不能将同名补图挂进普通 IMG 的查找表。
    pub(crate) fn background_upper(path: &str, index: i32) -> Result<Option<Sprite>> {
        Self::background_part(BACKGROUND_UPPER, path, index)
    }

    /// 用左边界原图帧号查找独立左边列，透明占位帧不参与地形绘制。
    pub(crate) fn background_left(path: &str, index: i32) -> Result<Option<Sprite>> {
        Self::background_part(BACKGROUND_LEFT, path, index)
    }

    /// TWN 和 DGN 使用同一套带框插图。原始 640 画幅或缺少配套补图时沿用原控件。
    pub(crate) fn wide_cutscene(
        &mut self, path: &str, frame: i32, original: &Sprite, width: usize,
    ) -> Result<Option<&Sprite>> {
        use crate::town::{VIEW_WIDTH, mobile};
        if width <= VIEW_WIDTH as usize || width > mobile::WIDTH as usize {
            return Ok(None);
        }
        if !self.wide_cutscene.as_ref().is_some_and(|entry| {
            entry.width == width && entry.frame == frame && entry.path == path
        }) {
            let picture = Self::background_part(CUTSCENE_SIDES, path, frame)?
                .map(|sides| original.with_cutscene_frame(&sides, width))
                .transpose()?;
            self.wide_cutscene = Some(WideCutscene { path: path.into(), frame, width, picture });
        }
        Ok(self.wide_cutscene.as_ref().and_then(|entry| entry.picture.as_ref()))
    }

    /// 复用标准 NPK 目录和 IMG 引用解析，仅在准备场景时读取补图。
    fn background_part(bytes: &[u8], path: &str, index: i32) -> Result<Option<Sprite>> {
        let mut package = Archive::new(
            std::io::Cursor::new(bytes),
            &dnf_npk::FILENAME_KEY,
            Default::default(),
        )?;
        let mut key = String::new();
        Self::sprite_key(&mut key, path);
        let Some(entry) = package.find(&key) else {
            return Ok(None);
        };
        let raw = package.read_entry(entry)?;
        let image = Image::parse(&raw)?;
        let index = usize::try_from(index)?;
        if index >= image.frames().len() {
            return Ok(None);
        }
        let (_, frame) = image.resolve(index)?;
        if frame.empty {
            return Ok(None);
        }
        Ok(Some(Self::decode_sprite(&image, index, frame)?))
    }

    /// 普通素材和背景上沿共用相同的色深展开、透明度及裁剪规则。
    fn decode_sprite(
        image: &Image<'_>,
        index: usize,
        frame: &dnf_npk::img::PixelFrame,
    ) -> Result<Sprite> {
        let mut pixels = Vec::new();
        if let Some(raw) = image.decode_frame(index)? {
            let chunks = raw.chunks_exact(if frame.color == 16 { 4 } else { 2 });
            pixels.reserve_exact(chunks.len());
            for chunk in chunks {
                let rgba = match frame.color {
                    14 => {
                        let p = u16::from_le_bytes(chunk.try_into()?);
                        let cv = |v: u16| ((v << 3) | (v >> 2)) as u8;
                        [
                            cv((p >> 10) & 31),
                            cv((p >> 5) & 31),
                            cv(p & 31),
                            if p & 0x8000 != 0 { 255 } else { 0 },
                        ]
                    }
                    15 => {
                        let p = u16::from_le_bytes(chunk.try_into()?);
                        [
                            ((p >> 8) & 15) as u8 * 17,
                            ((p >> 4) & 15) as u8 * 17,
                            (p & 15) as u8 * 17,
                            (p >> 12) as u8 * 17,
                        ]
                    }
                    16 => [chunk[2], chunk[1], chunk[0], chunk[3]],
                    _ => unreachable!(),
                };
                pixels.push(rgba);
            }
        }
        Ok(Sprite {
            width: frame.width as usize,
            height: frame.height as usize,
            canvas: [frame.canvas_width as i32, frame.canvas_height as i32],
            trim: [frame.trim_x as i32, frame.trim_y as i32],
            pixels: Arc::new(pixels),
            additive: Default::default(),
            raster: Default::default(),
        })
    }
}

#[cfg(test)]
mod cache_tests {
    /// 逐行校验左补图和原图边界，防止空帧或其它原始图块被误用。
    #[test]
    fn left_background_join() -> anyhow::Result<()> {
        use super::{Archive, Assets, BACKGROUND_LEFT, Image};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-maps-resources.json")?;
        let mut pack = Archive::new(
            std::io::Cursor::new(BACKGROUND_LEFT),
            &dnf_npk::FILENAME_KEY,
            Default::default(),
        )?;
        let mut joined = 0;
        for i in 0..pack.entries().len() {
            let path = pack.entries()[i].path.clone();
            let data = pack.read_entry(i)?;
            let image = Image::parse(&data)?;
            for n in 0..image.frames().len() {
                let side = Assets::background_left(&path, n as i32)?;
                if image.resolve(n)?.1.empty {
                    assert!(side.is_none());
                    continue;
                }
                let side = side.unwrap();
                let base = assets.sprite(&path, n as i32)?;
                assert_eq!(side.height, base.height);
                for y in 0..base.height {
                    assert_eq!(side.pixels[(y + 1) * side.width - 1], base.pixels[y * base.width]);
                }
                joined += 1;
            }
        }
        assert!(joined > 0);
        Ok(())
    }

    /// 以实际原包的首行核对补图末行，复查同名路径未覆盖原图和其它帧。
    #[test]
    fn upper_background_join() -> anyhow::Result<()> {
        use super::{Archive, Assets, BACKGROUND_UPPER};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-maps-resources.json")?;
        let pack = Archive::new(
            std::io::Cursor::new(BACKGROUND_UPPER),
            &dnf_npk::FILENAME_KEY,
            Default::default(),
        )?;
        assert!(!pack.entries().is_empty());
        for entry in pack.entries() {
            let original = assets.sprite(&entry.path, 0)?;
            let top = Assets::background_upper(&entry.path, 0)?.unwrap();
            assert_eq!(top.width, original.width);
            assert_eq!(top.trim, [0; 2]);
            assert!(top.height > 0 && top.height < original.height);
            let last = &top.pixels[(top.height - 1) * top.width..];
            for (a, b) in last.iter().zip(original.pixels.iter()) {
                assert!(a == b || (a[3] == 0 && b[3] == 0), "{}", entry.path);
            }
            assert!(Assets::background_upper(&entry.path, 1)?.is_none());
            assert_eq!(assets.sprite(&entry.path, 0)?.pixels, original.pixels);
        }
        Ok(())
    }

    /// 生成记录更新不能中断换房，实际使用的文件、包和缺图声明仍然必须匹配。
    #[test]
    fn vilmark_manifest() -> anyhow::Result<()> {
        use serde_json::json;
        let read = |doc: &serde_json::Value| super::MountedManifest::read([0; 32], doc).map(|m| m.resources);
        let mut doc = json!({"schema_version":1,"files":[],"packages":[{"output":"objects.npk","sha256":"abc"}]});
        let expected = read(&doc)?;
        doc["scripts"]["audit"] = json!(2);
        doc["packages"][0]["source"] = json!("other path");
        assert_eq!(read(&doc)?, expected);
        for (path, value) in [
            ("/packages/0/sha256",json!("def")), ("/packages/0/output",json!("other.npk")),
            ("/schema_version",json!(2)), ("/files",json!([{"path":"file"}])),
        ] {
            let mut changed = doc.clone();
            *changed.pointer_mut(path).unwrap() = value;
            assert_ne!(read(&changed)?, expected);
        }
        doc["missing_ani_images"] = json!(["object.img"]);
        assert_ne!(read(&doc)?, expected);
        Ok(())
    }

    /// 连续使用同一查询缓冲区，已有前缀、混合分隔符及非 ASCII 路径须保持旧键语义。
    #[test]
    fn sprite_keys_match_normalization() {
        let mut key = String::new();
        for raw in [r"SpRite\MaP/中文.IMG", "sprite/a", "abc", "A\\B", "长路径/图块", ""] {
            let normalized = super::normalize(raw);
            let expected = if normalized.starts_with("sprite/") {
                normalized
            } else {
                format!("sprite/{normalized}")
            };
            super::Assets::sprite_key(&mut key, raw);
            assert_eq!(key, expected);
        }
    }

    use super::*;

    /// 头像复用只取决于外观。更换职业、转职或穿戴必须重新组合，轮换名册不能无限保留旧角色。
    #[test]
    fn portrait_motion_follows_appearance() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        for manifest in [
            "character-resources.json",
            "appearance-resources.json",
            "job-resources.json",
        ] {
            assets.mount(manifest)?;
        }
        let mut actor = dnf_protocol::Character {
            slot: 0,
            name: String::new(),
            job: 0,
            growth: 0,
            level: 60,
            pvp_grade: 0,
            appearance: Vec::new(),
        };
        let base = assets.portrait_motion(&actor)?;
        actor.slot = 1;
        actor.name.push('乙');
        assert!(Arc::ptr_eq(&base, &assets.portrait_motion(&actor)?));
        actor.job = 1;
        assert_ne!(assets.portrait_motion(&actor)?.layers, base.layers);
        actor.job = 0;
        actor.growth = 17;
        let career = assets.portrait_motion(&actor)?;
        assert_eq!(career.career, Some((0, 1)));
        actor.appearance.push(dnf_protocol::Appearance {
            slot: 9,
            item: 27082,
            look: 0,
            attribute: 0,
            enchant: 0,
        });
        let equipped = assets.portrait_motion(&actor)?;
        assert_ne!(equipped.layers, career.layers);
        for n in 1..=dnf_protocol::nudp::PEER_COUNT {
            actor.appearance[0].enchant = n as u32;
            assets.portrait_motion(&actor)?;
            actor.appearance[0].enchant = 0;
            assert!(Arc::ptr_eq(&equipped, &assets.portrait_motion(&actor)?));
        }
        assert_eq!(assets.portraits.len(), dnf_protocol::nudp::PEER_COUNT);
        assert_eq!(Arc::strong_count(&base), 1);
        Ok(())
    }

    /// 1050、1052 的倒地装备第 4 帧缺少来源，缺图前后的帧仍使用各自的图集。
    #[test]
    fn hellparty_equipment_frames() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-sealed-resources.json")?;
        for variant in ["braze", "overgrowth"] {
            let body = format!("monster/cosmofiend/animation_{variant}/down.ani");
            let path = format!("equipment/{body}");
            let varied = assets.varied_animation(&path, [0, 0], &body)?;
            let clip = assets.animation(&varied)?;
            let timing = assets.animation(&body)?;
            assert_eq!(clip.frames.len(), 8);
            for (i, frame) in clip.frames.iter().enumerate() {
                assert_eq!(frame.delay, timing.frames[i].delay);
                assert_eq!(frame.image.is_none(), i == 3);
                if let Some((name, index)) = &frame.image {
                    assets.sprite(name, *index)?;
                }
            }
            assert!(assets.animation(&path)?.frames[3].image.is_some());
        }
        // 正常 IMG 没有挂载时继续报错，不能将遗漏的资源都当作空图。
        assert!(assets.sprite("interface/selectdungeonhell.img", 0).is_err());
        Ok(())
    }

    /// 按树木受击粒子实际选用的动画解码每一帧，覆盖空字符串之后的 PTL 引用。
    #[test]
    fn breakable_tree_particles() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-breakable-resources.json")?;
        for area in ["grakkarak", "lorien", "mirkwood", "sunderland"] {
            for index in 1..=2 {
                let path = format!(
                    "passiveobject/mapobject/breakableobject/animation/actiontree/{area}/actiontreeparticle{index}.ani"
                );
                let clip = assets.animation(&path)?;
                let mut images = clip.frames.iter().filter_map(|frame| frame.image.as_ref()).peekable();
                assert!(images.peek().is_some(), "{path}");
                for (image, frame) in images {
                    assets.sprite(image, *frame)?;
                }
            }
        }
        Ok(())
    }

    /// 入场后第一次绘制装备和消耗品时，不再装入新的物品词条表或重建装备规则。
    #[test]
    fn first_item_description_reuses_session_tables() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.load_chinese_numbered_strings()?;
        crate::game_ui::GameUi::mount(&mut assets)?;
        let mut font = crate::font::Font::new(assets.font()?)?;
        let rules = assets.equipment_rules()?;
        assert!(assets.price_table.get().is_some());
        let before = assets.localized_tables.borrow().len();
        for id in [27000, 1000] {
            let item = dnf_protocol::inventory::Item {
                id,
                ..Default::default()
            };
            crate::game_ui::render_item_info(&mut assets, &mut font, &item, 0, None, false)?;
            assert_eq!(assets.localized_tables.borrow().len(), before);
            assert!(Arc::ptr_eq(&rules, &assets.equipment_rules()?));
        }
        Ok(())
    }

    /// 穷举跨 64 位边界的源矩形，位图遮挡必须与逐像素 Alpha 判断相同。
    #[test]
    fn opacity_regions_match_source_pixels() {
        for mode in 0..3 {
            let sprite = Sprite {
                width: 193,
                height: 7,
                canvas: [193, 7],
                trim: [0; 2],
                pixels: Arc::new(
                    (0..193 * 7)
                        .map(|i| {
                            [
                                37,
                                99,
                                171,
                                if mode == 0 {
                                    255
                                } else if mode == 1 {
                                    if i % 193 == 63 || i % 193 == 128 || i % 251 == 0 {
                                        128
                                    } else {
                                        255
                                    }
                                } else {
                                    0
                                },
                            ]
                        })
                        .collect(),
                ),
                additive: Default::default(),
                raster: Default::default(),
            };
            assert_eq!(sprite.opaque(), mode == 0);
            for left in 0..193 {
                for right in left + 1..=193 {
                    for top in 0..7 {
                        for bottom in top + 1..=7 {
                            let expected = (top..bottom).all(|y| {
                                sprite.pixels[y * 193 + left..y * 193 + right]
                                    .iter()
                                    .all(|p| p[3] == 255)
                            });
                            assert_eq!(
                                sprite.opaque_region([left, top, right - left, bottom - top]),
                                expected,
                                "{mode} {left} {right} {top} {bottom}"
                            );
                        }
                    }
                }
            }
            assert!(sprite.raster.software.get().is_none());
            assert_eq!(sprite.raster().opaque, mode == 0);
        }
    }

    /// 离屏重复提交不能续用缓存。压缩正文和像素都被清理后，再入屏仍按原 NPK 解码。
    #[test]
    fn jungle_effect_cache_lifetime() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-monster-objects-resources.json")?;
        let path = "sprite/monster/hunter/sonic.img";
        let key = (path.to_owned(), 0);
        assets.begin_frame();
        assert!(assets.sprite_if_visible(path, 0, |_, _| false)?.is_none());
        let geometry = assets.images[path].deferred[&0];
        assert!(!assets.sprites.contains_key(&key));
        assets.begin_frame();
        assert!(assets.sprite_if_visible(path, 0, |_, _| false)?.is_none());
        assert_eq!(assets.images[path].used_frame, 1);
        let expected = assets.sprite(path, 0)?;
        assert_eq!(geometry, (expected.trim, [expected.width, expected.height]));
        assert!(!expected.pixels.is_empty() && assets.images[path].deferred.is_empty());
        let mut current = expected.clone();
        current.pixels = Arc::new(Vec::with_capacity(16 * 1024 * 1024 / 4 + 1));
        assets.sprites.insert(("pressure".into(), 0), CachedSprite {sprite: current, used_frame: 64});
        assets.images.insert("pressure".into(), CachedImage {
            raw: Vec::with_capacity(8 * 1024 * 1024 + 1),
            used_frame: 64,
            deferred: BTreeMap::new(),
        });
        assets.sprite_frame = 64;
        assert!(assets.sprite_if_visible(path, 0, |_, _| false)?.is_none());
        assert_eq!(assets.images[path].used_frame, 2);
        assert_eq!(assets.sprites[&key].used_frame, 2);
        assets.finish_frame();
        assert!(!assets.sprites.contains_key(&key) && !assets.images.contains_key(path));
        let actual = assets.sprite(path, 0)?;
        assert!(actual.pixels == expected.pixels);
        assert!(!Arc::ptr_eq(&actual.pixels, &expected.pixels));
        Ok(())
    }

    /// 压缩正文回收后必须能从已校验的原条目恢复完全相同的像素与几何。
    #[test]
    fn evicted_images_reload_original_pixels() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        let path = assets
            .image_sources
            .keys()
            .next()
            .context("UI image missing")?
            .clone();
        let expected = assets.sprite(&path, 0)?;
        assets.images.insert(
            "cache-pressure".into(),
            CachedImage {
                raw: vec![0; 9 * 1024 * 1024],
                used_frame: 63,
                deferred: BTreeMap::new(),
            },
        );
        assets.sprite_frame = 64;
        assets.finish_frame();
        assert!(!assets.images.contains_key(&path));
        assets.sprites.clear();
        let actual = assets.sprite(&path, 0)?;
        assert_eq!(actual.width, expected.width);
        assert_eq!(actual.height, expected.height);
        assert_eq!(actual.canvas, expected.canvas);
        assert_eq!(actual.trim, expected.trim);
        assert!(actual.pixels == expected.pixels);
        Ok(())
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/wide_audit/source.rs"));
