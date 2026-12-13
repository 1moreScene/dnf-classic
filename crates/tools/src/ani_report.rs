//! 文本及二进制 ANI 的统计与结构摘要，不隐藏读取失败的条目。
use anyhow::{Result, ensure};
use dnf_pvf::ani::{Animation, Parameter};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
pub struct AniReport {
    pub files: usize,
    pub parsed_files: usize,
    pub frames: usize,
    pub tags: BTreeMap<String, TagCount>,
    pub errors: Vec<Issue>,
    pub model_sha256: String,
    #[serde(skip)]
    digest: Sha256,
}

#[derive(Default, Serialize)]
pub struct TagCount {
    pub code: i16,
    pub tag: &'static str,
    pub scope: &'static str,
    pub occurrences: usize,
    pub files: usize,
    pub first_path: String,
    pub first_offset: usize,
}

#[derive(Serialize)]
pub struct Issue {
    pub path: String,
    pub sha256: String,
    pub error: String,
}

impl AniReport {
    /// 两种格式共用结构统计，仅对二进制校验逐字节重编码。
    pub fn record(&mut self, path: &str, raw: &[u8]) -> Result<bool> {
        self.files += 1;
        let animation = match Animation::parse(raw) {
            Ok(animation) => animation,
            Err(error) => {
                self.errors.push(Issue {
                    path: path.into(),
                    sha256: format!("{:x}", Sha256::digest(raw)),
                    error: format!("{error:#}"),
                });
                return Ok(false);
            }
        };
        if animation.text_encoding.is_none() {
            ensure!(
                animation.to_bytes()? == raw,
                "ANI re-encoding differs from source: {path}"
            );
        }
        self.parsed_files += 1;
        self.frames += animation.frames.len();
        let canonical = serde_json::to_vec(&serde_json::to_value(&animation)?)?;
        self.digest.update((path.len() as u32).to_le_bytes());
        self.digest.update(path.as_bytes());
        self.digest.update(Sha256::digest(canonical));
        let mut in_file = std::collections::BTreeSet::new();
        for (scope, parameter) in animation
            .global_parameters
            .iter()
            .map(|p| ("global", p))
            .chain(animation.frames.iter().flat_map(|f| {
                f.boxes
                    .iter()
                    .map(|p| ("box", p))
                    .chain(f.parameters.iter().map(|p| ("frame", p)))
            }))
        {
            self.record_tag(scope, parameter, path, &mut in_file);
        }
        Ok(true)
    }

    /// 按区段及原始编号统计参数，保留第一处可复核位置。
    fn record_tag(
        &mut self,
        scope: &'static str,
        parameter: &Parameter,
        path: &str,
        in_file: &mut std::collections::BTreeSet<String>,
    ) {
        let key = format!("{scope}:{}", parameter.code);
        let tag = self.tags.entry(key.clone()).or_insert_with(|| TagCount {
            code: parameter.code,
            tag: parameter.tag,
            scope,
            first_path: path.into(),
            first_offset: parameter.offset,
            ..Default::default()
        });
        tag.occurrences += 1;
        if in_file.insert(key) {
            tag.files += 1;
        }
    }

    /// 固化已按目录顺序累计的结构摘要。
    pub fn finish(&mut self) {
        self.model_sha256 = format!("{:x}", self.digest.clone().finalize());
    }
}
