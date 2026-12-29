use std::{collections::HashMap, fs, path::Path};

use aes::{
    Aes128,
    cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray},
};
use anyhow::{Context, Result, ensure};
use md5::{Digest, Md5};
use serde::Serialize;

/// The text spelling of the key participates in IV derivation; preserve its case.
#[derive(Clone)]
pub struct KeyMaterial {
    key: [u8; 16],
    iv: [u8; 16],
    chunk_div: usize,
    mod_skip: usize,
}

impl KeyMaterial {
    /// 从密钥文本派生 AES 密钥、IV 和目录分块参数。
    pub fn from_hex(text: &str) -> Result<Self> {
        ensure!(
            text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit()),
            "AES key must contain 32 hexadecimal characters"
        );
        let mut key = [0; 16];
        for (i, byte) in key.iter_mut().enumerate() {
            *byte =
                u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).context("invalid AES key hex")?;
        }
        let iv: [u8; 16] = Md5::digest(text.as_bytes()).into();
        let iv_hex = format!("{:X}", Md5::digest(text.as_bytes()));
        Ok(Self {
            key,
            iv,
            chunk_div: iv_hex.as_bytes()[0] as usize % 20 + 10,
            mod_skip: iv_hex.as_bytes()[1] as usize % 10 + 3,
        })
    }

    /// 按 CBC 链逐块解密，保持 Citris 的 IV 重置边界。
    fn decrypt_cbc(&self, data: &mut [u8]) -> Result<()> {
        ensure!(
            data.len().is_multiple_of(16),
            "AES-CBC input is not block aligned"
        );
        let cipher = Aes128::new(GenericArray::from_slice(&self.key));
        let mut previous = self.iv;
        for block in data.as_chunks_mut::<16>().0 {
            let ciphertext = *block;
            cipher.decrypt_block(GenericArray::from_mut_slice(block));
            for (byte, iv) in block.iter_mut().zip(previous) {
                *byte ^= iv;
            }
            previous = ciphertext;
        }
        Ok(())
    }

    /// 按读取器相同的 IV 重置边界执行 CBC 加密，不增加 PKCS 填充。
    fn encrypt_cbc(&self, data: &mut [u8]) -> Result<()> {
        ensure!(
            data.len().is_multiple_of(16),
            "AES-CBC input is not block aligned"
        );
        let cipher = Aes128::new(GenericArray::from_slice(&self.key));
        let mut previous = self.iv;
        for block in data.as_chunks_mut::<16>().0 {
            for (byte, iv) in block.iter_mut().zip(previous) {
                *byte ^= iv;
            }
            cipher.encrypt_block(GenericArray::from_mut_slice(block));
            previous.copy_from_slice(block);
        }
        Ok(())
    }
}

impl Default for KeyMaterial {
    /// 构造同版本参考代码使用的默认密钥材料。
    fn default() -> Self {
        Self::from_hex("00000000000000000000000000000000").expect("constant key")
    }
}

#[derive(Debug, Serialize)]
pub struct Header {
    pub format: &'static str,
    pub guid: String,
    pub version: u32,
    pub tree_length: u32,
    pub tree_crc32: u32,
    pub file_count: u32,
    pub body_offset: usize,
    pub checksum: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub number: u32,
    pub path: String,
    pub length: u32,
    pub crc32: u32,
    pub offset: u32,
}

pub struct Archive {
    bytes: FileBytes,
    directory: Option<std::path::PathBuf>,
    pub header: Header,
    entries: Vec<Entry>,
    by_path: Vec<usize>,
    key: KeyMaterial,
}

#[derive(Debug)]
pub struct FileBytes {
    storage: FileStorage,
}

#[cfg(any(target_os = "android", target_env = "ohos"))]
static MOBILE_ASSETS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

#[derive(Debug)]
enum FileStorage {
    Owned(Vec<u8>),
    Static(&'static [u8]),
    #[cfg(any(target_os = "android", target_env = "ohos", all(target_os = "ios", not(target_abi = "sim"))))]
    Bundle(memmap2::Mmap),
    #[cfg(target_os = "macos")]
    Snapshot(memmap2::Mmap),
    #[cfg(windows)]
    Mapped {
        mapping: memmap2::Mmap,
        _file: fs::File,
    },
}

impl From<Vec<u8>> for FileBytes {
    /// 显式内存输入继续拥有独立快照。
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            storage: FileStorage::Owned(bytes),
        }
    }
}

impl FileBytes {
    /// 注册由移动端启动器维护的私有安装目录，活动重建只能复用同一目录。
    ///
    /// # Safety
    /// 调用者须保证只有本应用可写，归档更新只能原子替换，不能就地改写或截断。
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    pub unsafe fn register_mobile_assets(root: &Path) -> Result<()> {
        let root = root.canonicalize()?;
        ensure!(root.is_dir(), "移动端资源目录不存在");
        ensure!(MOBILE_ASSETS.get_or_init(|| root.clone()) == &root, "移动端资源目录已改变");
        Ok(())
    }

    /// 仅接受安装器管理的归档和只读系统分区中的字体，其他文件仍使用独立快照。
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    fn mobile_mapping(path: &Path) -> Result<Option<Self>> {
        let path = path.canonicalize()?;
        let extension = path.extension().and_then(|s| s.to_str()).unwrap_or_default();
        let installed = MOBILE_ASSETS.get().is_some_and(|root| path.starts_with(root))
            && matches!(extension, "npk" | "pvf" | "ogg");
        let system_font = path.starts_with("/system/fonts")
            && matches!(extension, "ttf" | "ttc" | "otf");
        if !installed && !system_font {
            return Ok(None);
        }
        let file = fs::File::open(&path)?;
        if file.metadata()?.len() == 0 {
            return Ok(None);
        }
        // SAFETY: 私有归档由 register_mobile_assets 的调用契约保证不可变。
        // 系统字体所在分区对应用只读。映射持有原文件引用，不依赖路径和描述符的寿命。
        let mapping = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Some(Self { storage: FileStorage::Bundle(mapping) }))
    }

    /// 摘要和目录扫描结束后允许系统回收已触及的文件页，后续读取仍按原偏移缺页调入。
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    pub fn release_scanned_pages(&mut self) {
        if let FileStorage::Bundle(mapping) = &mut self.storage {
            // SAFETY: 独占访问排除了仍被借用的切片，映射只读且原文件不能就地改变。
            // 提示不支持时仅影响回收时机，不能改变读取和校验结果。
            let _ = unsafe { mapping.unchecked_advise(memmap2::UncheckedAdvice::DontNeed) };
        }
    }

    /// macOS 允许资源工具原地写入和截断 PVF。映射仅指向私有副本，不能直接映射源文件。
    #[cfg(target_os = "macos")]
    fn pvf_snapshot(path: &Path) -> Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "dnf-pvf-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // 只操作本次独占创建的目录，失败时不碰同名目录和其中的文件。
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let copy = dir.join("snapshot");
        // Apple 平台的 std::fs::copy 优先使用 fclonefileat。同卷 APFS 可共享尚未改写的块。
        let opened = fs::copy(path, &copy).and_then(|_| fs::File::open(&copy));
        let removed = fs::remove_file(&copy);
        let _ = fs::remove_dir(&dir);
        let file = opened?;
        removed?;
        let metadata = file.metadata()?;
        ensure!(metadata.nlink() == 0 && metadata.is_file(), "PVF 快照未隔离");
        // SAFETY: 副本在私有目录中独立创建，复制端已关闭，目录项已解除，唯一保留的句柄只读。
        // 原文件的覆盖、替换、截断均无法改变该映射，最后一个映射释放时系统回收文件。
        let mapping = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Self { storage: FileStorage::Snapshot(mapping) })
    }

    /// 只映射具有不可变保障的文件，其余路径继续保留独立快照。
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        #[cfg(target_os = "macos")]
        if path.as_ref().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pvf")) {
            // 临时卷不可写或无法映射时，仍走原有独立内存快照，不降低文件保护条件。
            if let Ok(snapshot) = Self::pvf_snapshot(path.as_ref()) {
                return Ok(snapshot);
            }
        }
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        if let Some(mapped) = Self::mobile_mapping(path.as_ref())? {
            return Ok(mapped);
        }
        #[cfg(all(target_os = "ios", not(target_abi = "sim")))]
        {
            // 用真实路径判定归属，不能只根据 .app 后缀信任一个可写目录。
            let path = path.as_ref().canonicalize()?;
            let executable = std::env::current_exe()?.canonicalize()?;
            if let Some(bundle) = executable.parent()
                && bundle.extension().is_some_and(|ext| ext == "app")
                && path.starts_with(bundle.join("dnf-client"))
            {
                let file = fs::File::open(&path)?;
                if file.metadata()?.len() != 0 {
                    // SAFETY: iOS 设备上当前安装包在进程生存期内只读，更新会先终止进程。
                    // 映射独立于描述符，建立后即可关闭文件，避免大量资源耗尽句柄。
                    let mapping = unsafe { memmap2::Mmap::map(&file)? };
                    return Ok(Self {
                        storage: FileStorage::Bundle(mapping),
                    });
                }
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let file = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(path.as_ref())
                .with_context(|| format!("read {}", path.as_ref().display()))?;
            // SAFETY: FILE_SHARE_READ 排除了并发写入、截断和删除；句柄与只读映射一同持有。
            let mapping = unsafe { memmap2::MmapOptions::new().map(&file)? };
            Ok(Self {
                storage: FileStorage::Mapped {
                    mapping,
                    _file: file,
                },
            })
        }
        #[cfg(not(windows))]
        Ok(Self::from(fs::read(path.as_ref()).with_context(|| {
            format!("read {}", path.as_ref().display())
        })?))
    }

    /// 短期解析使用受同一文件锁保护的按偏移读取，避免把已解析的归档正文继续驻留在映射视图。
    pub fn read_range(&self, range: std::ops::Range<usize>) -> Result<Vec<u8>> {
        ensure!(
            range.start <= range.end && range.end <= self.len(),
            "file range is out of bounds"
        );
        #[cfg(windows)]
        if let FileStorage::Mapped { _file: file, .. } = &self.storage {
            use std::os::windows::fs::FileExt;
            let mut bytes = vec![0; range.len()];
            let mut read = 0;
            while read < bytes.len() {
                let count = match file.seek_read(&mut bytes[read..], (range.start + read) as u64) {
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    result => result?,
                };
                ensure!(count != 0, "immutable file range is truncated");
                read += count;
            }
            return Ok(bytes);
        }
        Ok(self[range].to_vec())
    }
}

impl AsRef<[u8]> for FileBytes {
    /// 目录读取器和音频切片持有相同的只读正文，无需转换成新的 Vec。
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl std::ops::Deref for FileBytes {
    type Target = [u8];

    /// 不同存储共用原格式解析和 CRC 校验，映射与内嵌数据均不复制归档正文。
    fn deref(&self) -> &[u8] {
        match &self.storage {
            FileStorage::Owned(bytes) => bytes,
            FileStorage::Static(bytes) => bytes,
            #[cfg(target_os = "macos")]
            FileStorage::Snapshot(mapping) => mapping,
            #[cfg(any(target_os = "android", target_env = "ohos", all(target_os = "ios", not(target_abi = "sim"))))]
            FileStorage::Bundle(mapping) => mapping,
            #[cfg(windows)]
            FileStorage::Mapped { mapping, .. } => mapping,
        }
    }
}

/// 规范化虚拟路径的斜杠及 ASCII 大小写。
pub fn normalize_path(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches('/')
        .to_ascii_lowercase()
}

/// 读取指定位置的小端 u32，并检查输入范围。
fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    let value = bytes
        .get(offset..offset.checked_add(4).context("offset overflow")?)
        .context("truncated u32 field")?;
    Ok(u32::from_le_bytes(value.try_into().expect("4-byte field")))
}

/// 检查溢出后计算向上对齐长度。
fn aligned(value: usize, boundary: usize) -> Result<usize> {
    Ok(value
        .checked_add(boundary - 1)
        .context("alignment overflow")?
        & !(boundary - 1))
}

/// 严格解码 GUID 字节，拒绝内嵌零字节。
fn ascii(bytes: &[u8]) -> Result<String> {
    ensure!(
        bytes.is_ascii() && !bytes.contains(&0),
        "invalid ASCII GUID"
    );
    Ok(String::from_utf8(bytes.to_vec())?)
}

/// 使用指定初始值计算 Classic CRC32。
fn crc32(bytes: &[u8], seed: u32) -> u32 {
    let mut crc = crc32fast::Hasher::new_with_initial(seed);
    crc.update(bytes);
    crc.finalize()
}

/// 依次对四字节字执行异或及右旋解密。
fn decrypt_words(bytes: &mut [u8], key: u32) {
    for word in bytes.as_chunks_mut::<4>().0 {
        let value = u32::from_le_bytes(*word);
        word.copy_from_slice(&(value ^ key).rotate_right(6).to_le_bytes());
    }
}

/// 与虚拟路径规范化完全相同地逐字节比较，排序索引无需再长期保存一份路径字符串。
fn path_bytes(path: &str) -> impl Iterator<Item = u8> + '_ {
    path.bytes()
        .skip_while(|b| matches!(b, b'/' | b'\\'))
        .map(|b| {
            if b == b'\\' {
                b'/'
            } else {
                b.to_ascii_lowercase()
            }
        })
}

impl Archive {
    /// 按平台的文件保护条件选择映射或快照，目录与正文使用同一份字节。
    pub fn open(path: impl AsRef<Path>, key: &KeyMaterial) -> Result<Self> {
        let path = std::path::absolute(path)?;
        let mut archive = Self::from_storage(FileBytes::open(&path)?, key)?;
        archive.directory = path.parent().map(Path::to_owned);
        Ok(archive)
    }

    /// 同目录的配套资源随归档定位。内存或内嵌输入没有磁盘来源。
    pub fn source_directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    /// 解密并校验 PVF 头部、目录、路径和条目范围。
    pub fn from_bytes(bytes: Vec<u8>, key: &KeyMaterial) -> Result<Self> {
        Self::from_storage(FileBytes::from(bytes), key)
    }

    /// 直接读取程序内嵌的只读归档，避免启动时再分配一份完整 PVF。
    pub fn from_static(bytes: &'static [u8], key: &KeyMaterial) -> Result<Self> {
        let storage = FileStorage::Static(bytes);
        Self::from_storage(FileBytes { storage }, key)
    }

    /// 内存输入与只读文件映射必须经过完全相同的目录、范围与 CRC 校验。
    fn from_storage(bytes: FileBytes, key: &KeyMaterial) -> Result<Self> {
        let (header, tree) = Self::directory(&bytes, key)?;
        let mut entries = Vec::with_capacity(header.file_count as usize);
        let mut cursor = 0;
        for _ in 0..header.file_count {
            let number = u32_at(&tree, cursor)?;
            let path_length = u32_at(&tree, cursor + 4)? as usize;
            ensure!(
                (1..=8192).contains(&path_length),
                "invalid entry path length at {cursor:#x}"
            );
            cursor += 8;
            let path_raw = tree
                .get(cursor..cursor + path_length)
                .context("entry path is truncated")?;
            let path_raw = path_raw.trim_ascii_end_matches_zero();
            ensure!(
                !path_raw.is_empty() && !path_raw.contains(&0),
                "empty path or embedded NUL"
            );
            let path = encoding_rs::EUC_KR
                .decode_without_bom_handling_and_without_replacement(path_raw)
                .context("entry path is not valid CP949")?
                .into_owned();
            cursor += path_length;
            let length = u32_at(&tree, cursor)?;
            let crc32 = u32_at(&tree, cursor + 4)?;
            let offset = u32_at(&tree, cursor + 8)?;
            cursor += 12;
            let start = header
                .body_offset
                .checked_add(offset as usize)
                .context("entry offset overflow")?;
            let end = start
                .checked_add(aligned(length as usize, 4)?)
                .context("entry length overflow")?;
            ensure!(end <= bytes.len(), "entry data is truncated: {path}");
            entries.push(Entry {
                number,
                path,
                length,
                crc32,
                offset,
            });
        }
        ensure!(
            tree.len() - cursor <= 3 && tree[cursor..].iter().all(|b| *b == 0),
            "invalid directory padding"
        );
        let mut by_path: Vec<_> = (0..entries.len()).collect();
        by_path.sort_unstable_by(|&a, &b| {
            path_bytes(&entries[a].path).cmp(path_bytes(&entries[b].path))
        });
        for pair in by_path.windows(2) {
            ensure!(
                path_bytes(&entries[pair[0]].path).cmp(path_bytes(&entries[pair[1]].path))
                    != std::cmp::Ordering::Equal,
                "duplicate PVF path: {}",
                entries[pair[1]].path
            );
        }
        Ok(Self {
            bytes,
            directory: None,
            header,
            entries,
            by_path,
            key: key.clone(),
        })
    }

    /// 目录解密与 CRC 校验共用同一入口；索引建立后释放正文副本，写回时从不可变来源恢复。
    fn directory(bytes: &[u8], key: &KeyMaterial) -> Result<(Header, Vec<u8>)> {
        ensure!(bytes.len() >= 20, "PVF header is truncated");
        let guid_length = u32_at(bytes, 0)? as usize;
        let (header, mut tree) = if (1..=256).contains(&guid_length) {
            let meta = 4 + guid_length;
            let guid = ascii(bytes.get(4..meta).context("GUID is truncated")?)?;
            let version = u32_at(bytes, meta)?;
            let tree_length = u32_at(bytes, meta + 4)?;
            let tree_crc32 = u32_at(bytes, meta + 8)?;
            let file_count = u32_at(bytes, meta + 12)?;
            let tree_start = meta + 16;
            let body_offset = tree_start
                .checked_add(tree_length as usize)
                .context("tree offset overflow")?;
            let tree = bytes
                .get(tree_start..body_offset)
                .context("directory tree is truncated")?
                .to_vec();
            (
                Header {
                    format: "standard_guid",
                    guid,
                    version,
                    tree_length,
                    tree_crc32,
                    file_count,
                    body_offset,
                    checksum: "crc32_classic",
                },
                tree,
            )
        } else {
            let mut raw = bytes
                .get(..64)
                .context("Citris header is truncated")?
                .to_vec();
            key.decrypt_cbc(&mut raw)?;
            ensure!(
                &raw[32..38] == b"foealg",
                "unsupported PVF header or incorrect Citris AES key"
            );
            let guid_length = u32_at(&raw, 40)? as usize;
            ensure!(
                (1..=256).contains(&guid_length),
                "invalid Citris GUID length"
            );
            let version = u32_at(&raw, 44)?;
            let tree_length = u32_at(&raw, 48)?;
            let file_count = u32_at(&raw, 52)?;
            let tree_crc32 = u32_at(&raw, 56)?;
            let guid_pad = aligned(guid_length, 16)?;
            let tree_start = 64 + guid_pad;
            let body_offset = tree_start
                .checked_add(aligned(tree_length as usize, 16)?)
                .context("tree offset overflow")?;
            let mut guid_raw = bytes
                .get(64..tree_start)
                .context("Citris GUID is truncated")?
                .to_vec();
            key.decrypt_cbc(&mut guid_raw)?;
            let guid = ascii(guid_raw[..guid_length].trim_ascii_end_matches_zero())?;
            let mut tree = bytes
                .get(tree_start..body_offset)
                .context("Citris tree is truncated")?
                .to_vec();
            let chunk_size = aligned(tree.len() / key.chunk_div, 16)?.max(16);
            for (index, chunk) in tree.chunks_mut(chunk_size).enumerate() {
                if index % key.mod_skip == 0 {
                    key.decrypt_cbc(chunk)?;
                }
            }
            tree.truncate(tree_length as usize);
            (
                Header {
                    format: "citris_encrypted",
                    guid,
                    version,
                    tree_length,
                    tree_crc32,
                    file_count,
                    body_offset,
                    checksum: "crc32_classic",
                },
                tree,
            )
        };
        ensure!(
            !tree.is_empty() && tree.len().is_multiple_of(4),
            "invalid PVF directory length"
        );
        ensure!(
            header.file_count > 0 && header.file_count as usize <= tree.len() / 21,
            "invalid PVF file count"
        );
        decrypt_words(&mut tree, header.tree_crc32);
        ensure!(
            crc32(&tree, header.file_count) == header.tree_crc32,
            "PVF directory CRC32 mismatch (damaged file, wrong key, or unsupported checksum format)"
        );
        Ok((header, tree))
    }

    /// 返回保留目录顺序的全部条目。
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The same immutable snapshot used to parse the directory and entry data.
    /// 返回与目录和正文使用的相同原始归档快照。
    pub fn raw_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// 目录索引和登录校验都已得到独立结果，无需继续驻留整份 PVF。
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    pub fn release_scanned_pages(&mut self) {
        self.bytes.release_scanned_pages();
    }

    /// 按规范化虚拟路径查找条目，缺失时返回错误。
    pub fn find(&self, path: &str) -> Result<&Entry> {
        self.by_path
            .binary_search_by(|&i| path_bytes(&self.entries[i].path).cmp(path_bytes(path)))
            .ok()
            .map(|i| &self.entries[self.by_path[i]])
            .with_context(|| format!("PVF path not found: {path}"))
    }

    /// 读取指定虚拟路径的条目并验证完整性。
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        self.read_entry(self.find(path)?)
    }

    /// 解密条目并在裁回原长度前验证对齐数据 CRC32。
    pub fn read_entry(&self, entry: &Entry) -> Result<Vec<u8>> {
        let start = self
            .header
            .body_offset
            .checked_add(entry.offset as usize)
            .context("entry offset overflow")?;
        let end = start
            .checked_add(aligned(entry.length as usize, 4)?)
            .context("entry length overflow")?;
        let mut data = self
            .bytes
            .read_range(start..end)
            .context("entry body is out of bounds")?;
        decrypt_words(&mut data, entry.crc32);
        ensure!(
            crc32(&data, entry.number) == entry.crc32,
            "entry CRC32 mismatch: {}",
            entry.path
        );
        data.truncate(entry.length as usize);
        Ok(data)
    }

    /// 替换已有条目并按原封装写回内存；保留路径字节、编号、未知头、间隔及未改正文。
    pub fn replace(&self, replacements: &[(&str, &[u8])]) -> Result<Vec<u8>> {
        let mut changes = HashMap::new();
        for &(path, raw) in replacements {
            let entry = self.find(path)?;
            ensure!(
                u32::try_from(raw.len()).is_ok(),
                "replacement exceeds PVF u32 length"
            );
            ensure!(
                changes.insert(normalize_path(&entry.path), raw).is_none(),
                "duplicate replacement path"
            );
        }
        // 全部条目都先校验；写出不能掩盖原归档中已有的 CRC 错误。
        for entry in &self.entries {
            let raw = self.read_entry(entry)?;
            let path = normalize_path(&entry.path);
            if changes.get(&path).is_some_and(|new| *new == raw) {
                changes.remove(&path);
            }
        }
        if changes.is_empty() {
            return Ok(self.bytes.to_vec());
        }
        let mut order: Vec<_> = self.entries.iter().enumerate().collect();
        order.sort_by_key(|(index, e)| (e.offset, e.length, *index));
        let mut body = Vec::new();
        let mut metadata = vec![(0u32, 0u32, 0u32); self.entries.len()];
        let original_body = &self.bytes[self.header.body_offset..];
        let mut cursor = 0;
        for (index, entry) in order {
            let start = entry.offset as usize;
            let end = start + aligned(entry.length as usize, 4)?;
            ensure!(start >= cursor, "cannot write overlapping PVF entry bodies");
            body.extend_from_slice(&original_body[cursor..start]);
            let offset = u32::try_from(body.len()).context("PVF body offset exceeds u32")?;
            let (length, checksum) = if let Some(new) = changes.get(&normalize_path(&entry.path)) {
                let mut padded = new.to_vec();
                padded.resize(aligned(new.len(), 4)?, 0);
                let checksum = crc32(&padded, entry.number);
                for word in padded.as_chunks_mut::<4>().0 {
                    let value = u32::from_le_bytes(*word);
                    word.copy_from_slice(&(value.rotate_left(6) ^ checksum).to_le_bytes());
                }
                body.extend_from_slice(&padded);
                (new.len() as u32, checksum)
            } else {
                body.extend_from_slice(&original_body[start..end]);
                (entry.length, entry.crc32)
            };
            metadata[index] = (length, checksum, offset);
            cursor = end;
        }
        body.extend_from_slice(&original_body[cursor..]);
        ensure!(
            u32::try_from(body.len()).is_ok(),
            "PVF body exceeds u32 address space"
        );
        let mut tree = Self::directory(&self.bytes, &self.key)?.1;
        let mut cursor = 0;
        for (length, checksum, offset) in metadata {
            let path_len = u32_at(&tree, cursor + 4)? as usize;
            cursor += 8 + path_len;
            for (i, value) in [length, checksum, offset].iter().enumerate() {
                tree[cursor + 4 * i..cursor + 4 * i + 4].copy_from_slice(&value.to_le_bytes());
            }
            cursor += 12;
        }
        let checksum = crc32(&tree, self.header.file_count);
        for word in tree.as_chunks_mut::<4>().0 {
            let value = u32::from_le_bytes(*word);
            word.copy_from_slice(&(value.rotate_left(6) ^ checksum).to_le_bytes());
        }
        let mut output = self.bytes[..self.header.body_offset].to_vec();
        if self.header.format == "standard_guid" {
            let meta = 4 + u32_at(&output, 0)? as usize;
            output[meta + 8..meta + 12].copy_from_slice(&checksum.to_le_bytes());
            output[meta + 16..].copy_from_slice(&tree);
        } else {
            let mut header = output[..64].to_vec();
            self.key.decrypt_cbc(&mut header)?;
            let start = 64 + aligned(u32_at(&header, 40)? as usize, 16)?;
            let stored = &mut output[start..];
            let chunk_size = aligned(stored.len() / self.key.chunk_div, 16)?.max(16);
            for (i, chunk) in stored.chunks_mut(chunk_size).enumerate() {
                if i % self.key.mod_skip == 0 {
                    self.key.decrypt_cbc(chunk)?;
                }
            }
            stored[..tree.len()].copy_from_slice(&tree);
            for (i, chunk) in stored.chunks_mut(chunk_size).enumerate() {
                if i % self.key.mod_skip == 0 {
                    self.key.encrypt_cbc(chunk)?;
                }
            }
            header[56..60].copy_from_slice(&checksum.to_le_bytes());
            self.key.encrypt_cbc(&mut header)?;
            output[..64].copy_from_slice(&header);
        }
        output.extend_from_slice(&body);
        // 再用同一格式重新打开并逐条校验输出，避免输出半正确归档。
        let verified = Self::from_bytes(output.clone(), &self.key)?;
        for entry in verified.entries() {
            verified.read_entry(entry)?;
        }
        Ok(output)
    }
}

trait TrimNul {
    /// 移除字节串末尾的零字节填充。
    fn trim_ascii_end_matches_zero(&self) -> &[u8];
}
impl TrimNul for [u8] {
    /// 移除字节串末尾的零字节填充。
    fn trim_ascii_end_matches_zero(&self) -> &[u8] {
        let end = self.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
        &self[..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        /// 测试失败时也清理本次独占文件，先创建的守卫最后释放。
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    /// 首次访问前截断源文件并原子替换，跨页读取仍应取得原始副本。第二次打开读取新内容。
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_pvf_survives_truncation_and_replacement() -> Result<()> {
        let name = format!(
            "dnf-pvf-test-{}-{}.PVF",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
        );
        let fixture = Fixture(std::env::temp_dir().join(name));
        let replacement = Fixture(fixture.0.with_extension("new"));
        let original = vec![17; 1024 * 1024];
        fs::write(&fixture.0, &original)?;
        let bytes = FileBytes::open(&fixture.0)?;
        assert!(matches!(&bytes.storage, FileStorage::Snapshot(_)));
        fs::write(&fixture.0, b"x")?;
        fs::write(&replacement.0, b"replacement")?;
        fs::rename(&replacement.0, &fixture.0)?;
        assert_eq!(&*bytes, original);
        assert_eq!(&*FileBytes::open(&fixture.0)?, b"replacement");
        fs::remove_file(&fixture.0)?;
        assert_eq!(bytes.read_range(1024..4096)?, original[1024..4096]);
        Ok(())
    }

    /// Windows 映射期必须拒绝写入和删除；其它平台的独立快照必须不受外部写入影响。
    #[test]
    fn file_bytes_keep_immutable_snapshot() -> Result<()> {
        use std::io::Write;
        let name = format!(
            "dnf-file-bytes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        );
        let fixture = Fixture(std::env::temp_dir().join(name));
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&fixture.0)?
            .write_all(b"original bytes")?;
        let bytes = FileBytes::open(&fixture.0)?;
        assert_eq!(&*bytes, b"original bytes");
        assert_eq!(bytes.read_range(1..9)?, b"riginal ");
        assert!(bytes.read_range(14..14)?.is_empty());
        assert!(bytes.read_range(14..15).is_err());
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let bytes = &bytes;
                scope.spawn(move || {
                    for _ in 0..100 {
                        assert_eq!(bytes.read_range(2..13).unwrap(), b"iginal byte");
                    }
                });
            }
        });
        #[cfg(windows)]
        {
            assert!(fs::OpenOptions::new().write(true).open(&fixture.0).is_err());
            assert!(fs::remove_file(&fixture.0).is_err());
        }
        #[cfg(not(windows))]
        fs::write(&fixture.0, b"changed")?;
        assert_eq!(&*bytes, b"original bytes");
        drop(bytes);
        fs::write(&fixture.0, b"changed")?;
        assert_eq!(fs::read(&fixture.0)?, b"changed");
        Ok(())
    }
}
