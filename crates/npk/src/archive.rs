use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use encoding_rs::EUC_KR;
use serde::Serialize;

use crate::{Limits, buffer};

/// 按本地 EXE 0x0107D714 指向的 UTF-16 表低字节构造固定名称密钥。
const fn filename_key() -> [u8; 256] {
    let prefix = b"puchikon@neople dungeon and fighter ";
    let mut key = [0; 256];
    let mut index = 0;
    while index < 255 {
        key[index] = if index < prefix.len() {
            prefix[index]
        } else {
            b"DNF"[(index - prefix.len()) % 3]
        };
        index += 1;
    }
    key
}

pub const FILENAME_KEY: [u8; 256] = filename_key();

#[derive(Debug, Serialize)]
pub struct Entry {
    pub index: usize,
    pub path: String,
    /// 解码后的名称原始字节，不包括结尾 NUL，避免文字解码丢失信息。
    pub name_bytes: Vec<u8>,
    pub offset: u32,
    pub length: u32,
}

pub struct Archive<R = File> {
    reader: R,
    length: u64,
    entries: Vec<Entry>,
    by_path: HashMap<String, usize>,
    limits: Limits,
}

/// 只规范化斜杠和 ASCII 大小写，不猜测客户端区域设置的非 ASCII 折叠规则。
pub fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

impl Archive<File> {
    /// 使用默认名称密钥与资源上限打开本地 NPK，只读取目录。
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::new(File::open(path)?, &FILENAME_KEY, Limits::default())
    }
}

impl<R: Read + Seek> Archive<R> {
    /// 从可定位读取器建立目录，验证所有条目范围并保留后插入的同名记录。
    pub fn new(mut reader: R, key: &[u8; 256], limits: Limits) -> Result<Self> {
        let length = reader.seek(SeekFrom::End(0))?;
        reader.seek(SeekFrom::Start(0))?;
        let mut header = [0; 20];
        reader
            .read_exact(&mut header)
            .context("NPK header truncated")?;
        ensure!(
            &header[..16] == b"NeoplePack_Bill\0",
            "invalid NPK signature"
        );
        let count = i32::from_le_bytes(header[16..20].try_into()?);
        ensure!(count >= 0, "negative NPK entry count");
        let count = count as usize;
        ensure!(
            count <= limits.max_entries,
            "NPK entry count exceeds configured limit"
        );
        let index_end = 20 + (count as u64) * 264;
        ensure!(index_end <= length, "NPK directory exceeds archive");
        let mut entries = Vec::new();
        entries.try_reserve_exact(count)?;
        let mut by_path = HashMap::new();
        by_path.try_reserve(count)?;
        for index in 0..count {
            let mut record = [0; 264];
            reader
                .read_exact(&mut record)
                .context("NPK directory truncated")?;
            let offset = u32::from_le_bytes(record[..4].try_into()?);
            let entry_length = u32::from_le_bytes(record[4..8].try_into()?);
            ensure!(
                u64::from(offset) >= index_end
                    && u64::from(offset) + u64::from(entry_length) <= length,
                "entry {index}: body range outside archive"
            );
            let mut name_bytes = Vec::new();
            let mut terminated = false;
            for (encoded, mask) in record[8..].iter().zip(key) {
                let decoded = encoded ^ mask;
                if decoded == 0 {
                    terminated = true;
                    break;
                }
                name_bytes.push(decoded);
            }
            ensure!(terminated, "entry {index}: no decoded filename terminator");
            // CP949 是本读取器的明确选择；原 EXE 的代码页尚未完整调研，故同时保留原始字节。
            let path = EUC_KR
                .decode_without_bom_handling_and_without_replacement(&name_bytes)
                .with_context(|| format!("entry {index}: invalid CP949 filename"))?
                .into_owned();
            by_path.insert(normalize_path(&path), index);
            entries.push(Entry {
                index,
                path,
                name_bytes,
                offset,
                length: entry_length,
            });
        }
        Ok(Self {
            reader,
            length,
            entries,
            by_path,
            limits,
        })
    }

    /// 返回归档总字节长度。
    pub fn length(&self) -> u64 {
        self.length
    }

    /// 按磁盘顺序返回全部目录记录，包括同名记录。
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 查询归档内最后插入的同名路径，不推测多个 NPK 的挂载顺序。
    pub fn find(&self, path: &str) -> Option<usize> {
        self.by_path.get(&normalize_path(path)).copied()
    }

    /// 映射切片与文件读取共用同一条目范围、索引和长度限制。
    fn entry_range(&self, index: usize) -> Result<std::ops::Range<usize>> {
        let entry = self
            .entries
            .get(index)
            .context("NPK entry index out of range")?;
        let length = usize::try_from(entry.length).context("entry length does not fit usize")?;
        ensure!(length <= self.limits.max_entry_bytes, "NPK entry exceeds configured byte limit");
        let start = usize::try_from(entry.offset)?;
        let end = start.checked_add(length).context("NPK entry range overflow")?;
        ensure!(end as u64 <= self.length, "NPK entry exceeds archive");
        Ok(start..end)
    }

    /// 按索引读取正文，每次重新验证读取长度，来源被截断时返回错误。
    pub fn read_entry(&mut self, index: usize) -> Result<Vec<u8>> {
        let range = self.entry_range(index)?;
        let mut data = buffer(range.len(), self.limits.max_entry_bytes, "NPK entry")?;
        self.reader.seek(SeekFrom::Start(range.start as u64))?;
        self.reader
            .read_exact(&mut data)
            .with_context(|| format!("entry {index}: body truncated"))?;
        Ok(data)
    }

    /// 根据虚拟路径读取精确正文，不将虚拟路径用作输出磁盘路径。
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        self.read_entry(self.find(path).context("NPK virtual path not found")?)
    }
}

impl<R: AsRef<[u8]>> Archive<std::io::Cursor<R>> {
    /// 独占访问归档存储以回收校验用的映射页。调用者须保持目录及正文不变。
    pub fn storage_mut(&mut self) -> &mut R {
        self.reader.get_mut()
    }

    /// 从不可变正文直接借用条目，使用与流式读取相同的边界校验。
    pub fn entry_bytes(&self, index: usize) -> Result<&[u8]> {
        self.reader
            .get_ref()
            .as_ref()
            .get(self.entry_range(index)?)
            .context("NPK entry body truncated")
    }
}
