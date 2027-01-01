use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use dnf_pvf::{
    Archive, KeyMaterial,
    script::{self, Content, TokenKind},
};
use serde::Serialize;
use sha2::{Digest, Sha256};

mod ani_report;

const USAGE: &str = "pvf-tool [--key-hex HEX] <command> <archive> [arguments]\n\
Commands:\n\
  info <archive>                       Header JSON (directory CRC verified)\n\
  list <archive> [prefix]              Entry JSON; ASCII case-insensitive prefix\n\
  read <archive> <virtual-path>        Decoded text, no character replacement\n\
  extract <archive> <virtual-path> <output-file>  Exact decrypted entry bytes\n\
  tokens <archive> <virtual-path>      Script token JSON; fails on lexical errors\n\
  ani <archive> <virtual-path>         Binary or text ANI structure JSON\n\
  ui <archive> <virtual-path>          UI controls and all counted arguments JSON\n\
  lay <archive> <virtual-path>         Complete LAY motion declarations JSON\n\
  lay-path <archive> <virtual-path> <tag> <folder> [index]  Resolved equipment-layer motion\n\
  chr <archive> <virtual-path>         Current EXE CHR declarations JSON\n\
  atk <archive> <virtual-path>         Current EXE ATK declarations JSON\n\
  atk-verify <archive>                Parse every ATK and report diagnostics\n\
  skl <archive> <virtual-path>         Current EXE SKL declarations JSON\n\
  skl-verify <archive>                Parse every SKL and report diagnostics\n\
  wdm <archive> <virtual-path>         World map and dungeon conditions JSON\n\
  dgn <archive> <virtual-path>         Dungeon and maze declarations JSON\n\
  dungeon-verify <archive>             Check DGN and MAP scripts and registered paths\n\
  twn <archive> <virtual-path>         Town declarations and gate area JSON\n\
  map <archive> <virtual-path>         Town and dungeon MAP declarations JSON\n\
  til <archive> <virtual-path>         Complete TIL declarations JSON\n\
  town-verify <archive>              Parse all TWN and TIL entries\n\
  chr-path <archive> <virtual-path> <motion|attack> <tag> [index]  Resolve declared path\n\
  equipment-verify <archive>          Validate equipment.lst, declarations and direct abilities\n\
  equipment <archive> <virtual-path>   Read an equipment declaration\n\
  equipment-appearance <archive> <virtual-path>  Equipment appearance fields JSON\n\
  ui-verify <archive>                 Parse every .ui and report all controls\n\
  ui-parameters <archive> <virtual-path>  Typed parameters for every UI control\n\
  ui-reencode <archive> <virtual-path> <output-file>  Canonical UI in original encoding\n\
  replace <archive> <virtual-path> <input-file> <output-pvf>  Same-format PVF replacement, never overwrite\n\
  ani-verify <archive>                 Parse nonempty ANI, re-encode binary ANI; fail on errors\n\
  verify <archive>                     Verify every entry CRC32\n\
  inventory <archive> <output-dir>     All file types, textual tags and diagnostics\n\
Only Classic CRC32 PVF is supported. Citris AES key defaults to 32 zeroes.\n";

/// 处理命令行入口并返回明确的成功或失败状态。
fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

/// 将结构以 UTF-8 JSON 输出至标准输出。
fn json(value: &impl Serialize) -> Result<()> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)?;
    Ok(())
}

/// 解析命令行参数并调用对应的资源读取或验证功能。
fn run() -> Result<()> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] || args == ["-h"] {
        print!("{USAGE}");
        return Ok(());
    }
    let key = if args.first().is_some_and(|s| s == "--key-hex") {
        ensure!(args.len() >= 2, "--key-hex needs a value");
        let key = KeyMaterial::from_hex(&args[1])?;
        args.drain(..2);
        key
    } else {
        KeyMaterial::default()
    };
    ensure!(args.len() >= 2, "{USAGE}");
    let expected = match args[0].as_str() {
        "info" | "verify" | "ani-verify" | "ui-verify" | "town-verify" | "atk-verify"
        | "skl-verify" | "equipment-verify" | "dungeon-verify" => 2..=2,
        "list" => 2..=3,
        "read"
        | "tokens"
        | "inventory"
        | "ani"
        | "ui"
        | "ui-parameters"
        | "lay"
        | "chr"
        | "atk"
        | "skl"
        | "wdm"
        | "dgn"
        | "twn"
        | "map"
        | "til"
        | "equipment"
        | "equipment-appearance" => 3..=3,
        "extract" | "ui-reencode" => 4..=4,
        "replace" => 5..=5,
        "chr-path" | "lay-path" => 5..=6,
        command => bail!("unknown command: {command}\n{USAGE}"),
    };
    ensure!(
        expected.contains(&args.len()),
        "invalid command arguments\n{USAGE}"
    );
    let archive = Archive::open(&args[1], &key)?;
    match args[0].as_str() {
        "atk-verify" | "skl-verify" => {
            let attack = args[0] == "atk-verify";
            let extension = if attack { ".atk" } else { ".skl" };
            let mut count = 0;
            let mut declarations = 0;
            let mut tags = BTreeMap::<String, usize>::new();
            let mut diagnostics = Vec::new();
            let mut warnings = Vec::new();
            for entry in archive
                .entries()
                .iter()
                .filter(|v| v.path.ends_with(extension))
            {
                count += 1;
                let raw = archive.read(&entry.path)?;
                let parsed = if attack {
                    dnf_pvf::attack::AttackDocument::parse(&raw).map(|v| {
                        v.declarations
                            .into_iter()
                            .map(|v| v.tag)
                            .collect::<Vec<_>>()
                    })
                } else {
                    dnf_pvf::skill::SkillDocument::parse(&raw).map(|v| {
                        if !v.warnings.is_empty() {
                            warnings.push(
                                serde_json::json!({"path": entry.path, "warnings": v.warnings}),
                            );
                        }
                        v.declarations
                            .into_iter()
                            .map(|v| v.tag)
                            .collect::<Vec<_>>()
                    })
                };
                match parsed {
                    Ok(rows) => {
                        declarations += rows.len();
                        for tag in rows {
                            *tags.entry(tag).or_default() += 1;
                        }
                    }
                    Err(error) => diagnostics.push(
                        serde_json::json!({"path": entry.path, "error": format!("{error:#}")}),
                    ),
                }
            }
            let mut report = serde_json::json!({
                "count": count, "declarations": declarations,
                "tags": tags, "diagnostics": diagnostics
            });
            if !attack {
                report["warnings"] = warnings.into();
            }
            json(&report)
        }
        "dungeon-verify" => verify_dungeons(&archive),
        "town-verify" => {
            let mut towns = 0;
            let mut tiles = 0;
            let mut diagnostics = Vec::new();
            for entry in archive.entries() {
                if entry.path.ends_with(".twn") {
                    towns += 1;
                    if let Err(error) = dnf_pvf::town::Town::parse(&archive.read(&entry.path)?) {
                        diagnostics.push(
                            serde_json::json!({"path":entry.path,"error":format!("{error:#}")}),
                        );
                    }
                } else if entry.path.ends_with(".til") {
                    tiles += 1;
                    if let Err(error) = dnf_pvf::town::Tile::parse(&archive.read(&entry.path)?) {
                        diagnostics.push(
                            serde_json::json!({"path":entry.path,"error":format!("{error:#}")}),
                        );
                    }
                }
            }
            json(&serde_json::json!({"towns":towns,"tiles":tiles,"diagnostics":diagnostics}))?;
            ensure!(diagnostics.is_empty(), "town script diagnostics");
            Ok(())
        }
        "ui-parameters" => {
            let doc = dnf_pvf::ui::Document::parse(&archive.read(&args[2])?)?;
            json(
                &doc.controls
                    .iter()
                    .map(|c| c.parameters())
                    .collect::<Result<Vec<_>>>()?,
            )
        }
        "ui-reencode" => {
            let doc = dnf_pvf::ui::Document::parse(&archive.read(&args[2])?)?;
            let bytes = doc.encode()?;
            dnf_pvf::ui::Document::parse(&bytes)?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[3])?
                .write_all(&bytes)?;
            Ok(())
        }
        "replace" => {
            let raw = fs::read(&args[3])?;
            let output = archive.replace(&[(&args[2], &raw)])?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[4])?
                .write_all(&output)?;
            Ok(())
        }
        "ui" => json(&dnf_pvf::ui::Document::parse(&archive.read(&args[2])?)?),
        "wdm" => json(&dnf_pvf::town::WorldMap::parse(&archive.read(&args[2])?)?),
        "dgn" => json(&dnf_pvf::town::dungeon::DungeonScript::parse(
            &archive.read(&args[2])?,
        )?),
        "twn" => json(&dnf_pvf::town::Town::parse(&archive.read(&args[2])?)?),
        "map" => json(&dnf_pvf::town::Map::parse(&archive.read(&args[2])?)?),
        "til" => json(&dnf_pvf::town::Tile::parse(&archive.read(&args[2])?)?),
        "lay" => json(&dnf_pvf::appearance::LayerDocument::parse(
            &archive.read(&args[2])?,
        )?),
        "lay-path" => {
            let document = dnf_pvf::appearance::LayerDocument::parse(&archive.read(&args[2])?)?;
            json(&document.motion_at(
                &args[3],
                &args[4],
                args.get(5).map(|value| value.parse()).transpose()?,
            )?)
        }
        "chr" => json(&dnf_pvf::character::Document::parse(
            &archive.read(&args[2])?,
        )?),
        "atk" => json(&dnf_pvf::attack::AttackDocument::parse(
            &archive.read(&args[2])?,
        )?),
        "skl" => json(&dnf_pvf::skill::SkillDocument::parse(
            &archive.read(&args[2])?,
        )?),
        "chr-path" => {
            let document = dnf_pvf::character::Document::parse(&archive.read(&args[2])?)?;
            let index = args
                .get(5)
                .map(|value| value.parse::<usize>())
                .transpose()?;
            let path = match args[3].as_str() {
                "motion" => document.motion(&args[4], index)?,
                "attack" => document.attack(&args[4], index)?,
                _ => bail!("expected motion or attack"),
            };
            let resolved = path
                .map(|path| dnf_pvf::character::resolve_path(&args[2], path))
                .transpose()?
                .flatten();
            json(&resolved)
        }
        "equipment" => json(&dnf_pvf::equipment::Equipment::parse(
            args[2].clone(),
            &archive.read(&args[2])?,
        )?),
        "equipment-verify" => {
            let catalog = dnf_pvf::equipment::Catalog::load(&archive)?;
            let registered: BTreeSet<_> =
                catalog.0.values().map(|item| item.path.as_str()).collect();
            let mut unregistered = 0;
            for entry in archive.entries() {
                let path = dnf_pvf::normalize_path(&entry.path);
                if path.ends_with(".equ")
                    && !registered.contains(path.as_str())
                    && dnf_pvf::equipment::Equipment::unregistered_avatar(
                        path.clone(),
                        &archive.read_entry(entry)?,
                    )
                    .with_context(|| path.clone())?
                    .is_some()
                {
                    unregistered += 1;
                }
            }
            let mut counts = BTreeMap::new();
            let mut ability_tags = BTreeMap::new();
            let mut retained_tags = BTreeMap::new();
            for item in catalog.0.values() {
                *counts
                    .entry(dnf_pvf::equipment::TYPES[item.slot as usize])
                    .or_insert(0usize) += 1;
                if let Some(parameters) = &item.parameters {
                    for field in &parameters.fields.0 {
                        let counts = if dnf_pvf::equipment::Ability::direct_tag(&field.tag) {
                            &mut ability_tags
                        } else {
                            &mut retained_tags
                        };
                        *counts.entry(&field.tag).or_insert(0usize) += 1;
                    }
                }
            }
            json(
                &serde_json::json!({"jewels":catalog.1.jewels.len(),"part_sets":catalog.1.sets.keys().collect::<Vec<_>>(),"equipment":catalog.0.len(),"avatars":catalog.0.values().filter(|i|i.avatar.is_some()).count(),"types":counts,"unregistered_avatars":unregistered,
                    "parameters": catalog.0.values().filter(|i|i.parameters.is_some()).count(),
                    "ability_tags": ability_tags, "retained_tags": retained_tags}),
            )
        }
        "equipment-appearance" => json(&dnf_pvf::appearance::EquipmentAppearance::parse(
            &archive.read(&args[2])?,
        )?),
        "ui-verify" => {
            let mut documents = BTreeMap::new();
            for entry in archive
                .entries()
                .iter()
                .filter(|e| extension(&e.path) == ".ui")
            {
                documents.insert(
                    &entry.path,
                    dnf_pvf::ui::Document::parse(&archive.read_entry(entry)?)
                        .with_context(|| entry.path.clone())?,
                );
            }
            json(&documents)
        }
        "ani" => json(&dnf_pvf::ani::Animation::parse(&archive.read(&args[2])?)?),
        "ani-verify" => {
            let mut report = ani_report::AniReport::default();
            for entry in archive
                .entries()
                .iter()
                .filter(|e| extension(&e.path) == ".ani")
            {
                let raw = archive.read_entry(entry)?;
                if !raw.is_empty() {
                    report.record(&entry.path, &raw)?;
                }
            }
            report.finish();
            json(&report)?;
            ensure!(
                report.errors.is_empty(),
                "{} ANI files do not match the supported baseline format",
                report.errors.len()
            );
            Ok(())
        }
        "info" => json(&archive.header),
        "list" => {
            let prefix = dnf_pvf::normalize_path(args.get(2).map(String::as_str).unwrap_or(""));
            json(
                &archive
                    .entries()
                    .iter()
                    .filter(|e| dnf_pvf::normalize_path(&e.path).starts_with(&prefix))
                    .collect::<Vec<_>>(),
            )
        }
        "extract" => {
            let data = archive.read(&args[2])?;
            // A single explicit output path; virtual PVF paths never become disk paths.
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[3])
                .context("create extraction file (existing files are not overwritten)")?;
            out.write_all(&data)?;
            Ok(())
        }
        "read" => {
            let raw = archive.read(&args[2])?;
            match script::decode_content(&raw) {
                Content::Empty => Ok(()),
                Content::Text { text, .. } => {
                    io::stdout().lock().write_all(text.as_bytes())?;
                    Ok(())
                }
                Content::Binary => bail!("binary entry; use extract for exact bytes"),
                Content::UndecodableText => bail!("undecodable text; use extract for exact bytes"),
            }
        }
        "tokens" => {
            ensure!(
                !matches!(extension(&args[2]).as_str(), ".str" | ".txt" | ".log"),
                "localization tables, documentation and logs are not bracket-tag scripts"
            );
            let (_, encoding, lexed) = script::text_and_tokens(&archive.read(&args[2])?)?;
            json(
                &serde_json::json!({"encoding":encoding,"offset_unit":"decoded_utf8_bytes","tokens":lexed.tokens}),
            )
        }
        "verify" => {
            for entry in archive.entries() {
                archive.read_entry(entry)?;
            }
            json(
                &serde_json::json!({"verified_entries":archive.entries().len(),"header":archive.header}),
            )
        }
        "inventory" => inventory(&archive, Path::new(&args[2])),
        _ => unreachable!(),
    }
}

#[derive(Default, Serialize)]
struct Tag {
    occurrences: usize,
    files: usize,
    closing: bool,
    samples: Vec<Sample>,
}

#[derive(Serialize)]
struct Sample {
    path: String,
    line: usize,
    utf8_offset: usize,
}

#[derive(Default, Serialize)]
struct FileType {
    files: usize,
    decrypted_bytes: u64,
    content: BTreeMap<String, usize>,
    encodings: BTreeMap<String, usize>,
    roots: BTreeMap<String, usize>,
    samples: BTreeMap<String, Vec<String>>,
    files_with_lexical_errors: usize,
    tags: BTreeMap<String, Tag>,
}

#[derive(Serialize)]
struct Issue {
    path: String,
    kind: String,
    diagnostics: Vec<script::Diagnostic>,
}

#[derive(Serialize)]
struct Inventory<'a> {
    schema_version: u32,
    archive_sha256: String,
    header: &'a dnf_pvf::Header,
    verified_entries: usize,
    entry_content_sha256: String,
    unique_text_tags: usize,
    lexical_error_files: usize,
    undecodable_files: usize,
    types: BTreeMap<String, FileType>,
    issues: Vec<Issue>,
    binary_ani: ani_report::AniReport,
    text_ani: ani_report::AniReport,
}

/// 按虚拟路径的最后一个扩展名分类文件。
fn extension(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .rsplit_once('.')
        .map_or_else(
            || "(no extension)".to_owned(),
            |(_, ext)| format!(".{}", ext.to_ascii_lowercase()),
        )
}

/// 转义表格中可能影响 Markdown 结构的字符。
fn markdown(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('|', "&#124;")
        .replace('`', "&#96;")
        .replace(['\r', '\n'], " ")
}

/// 校验全部条目并生成文件类型、文本标签和两种 ANI 的清单。
fn inventory(archive: &Archive, output: &Path) -> Result<()> {
    let source_hash = format!("{:x}", Sha256::digest(archive.raw_bytes()));
    let mut report = Inventory {
        schema_version: 1,
        archive_sha256: source_hash,
        header: &archive.header,
        verified_entries: 0,
        entry_content_sha256: String::new(),
        unique_text_tags: 0,
        lexical_error_files: 0,
        undecodable_files: 0,
        types: BTreeMap::new(),
        issues: Vec::new(),
        binary_ani: ani_report::AniReport::default(),
        text_ani: ani_report::AniReport::default(),
    };
    let mut entry_hash = Sha256::new();
    let mut all_tags = BTreeSet::new();
    for entry in archive.entries() {
        let raw = archive.read_entry(entry)?;
        // Reproducible digest in directory order: path byte length, UTF-8 path,
        // file number, original data length, SHA256 of exact decrypted bytes.
        entry_hash.update((entry.path.len() as u32).to_le_bytes());
        entry_hash.update(entry.path.as_bytes());
        entry_hash.update(entry.number.to_le_bytes());
        entry_hash.update(entry.length.to_le_bytes());
        entry_hash.update(Sha256::digest(&raw));
        report.verified_entries += 1;
        let group = report.types.entry(extension(&entry.path)).or_default();
        group.files += 1;
        group.decrypted_bytes += raw.len() as u64;
        *group
            .roots
            .entry(entry.path.split('/').next().unwrap_or("").to_owned())
            .or_default() += 1;
        let kind = match script::decode_content(&raw) {
            Content::Empty => "empty",
            Content::Binary if extension(&entry.path) == ".ani" => {
                if report.binary_ani.record(&entry.path, &raw)? {
                    "binary_ani_parsed"
                } else {
                    "binary_ani_error"
                }
            }
            Content::Binary => "binary_not_parsed",
            Content::UndecodableText => {
                if extension(&entry.path) == ".ani" {
                    report.text_ani.record(&entry.path, &raw)?;
                }
                report.undecodable_files += 1;
                report.issues.push(Issue {
                    path: entry.path.clone(),
                    kind: "undecodable_text".into(),
                    diagnostics: Vec::new(),
                });
                "undecodable_text"
            }
            Content::Text { encoding, .. }
                if matches!(extension(&entry.path).as_str(), ".str" | ".txt" | ".log") =>
            {
                // Localization key>value tables, supplied documentation and tool
                // logs contain bracketed prose which is not script syntax.
                *group.encodings.entry(encoding.into()).or_default() += 1;
                "text_not_script"
            }
            Content::Text { text, encoding } => {
                if extension(&entry.path) == ".ani" {
                    report.text_ani.record(&entry.path, &raw)?;
                }
                *group.encodings.entry(encoding.into()).or_default() += 1;
                let lexed = script::lex(&text);
                if !lexed.diagnostics.is_empty() {
                    group.files_with_lexical_errors += 1;
                    report.lexical_error_files += 1;
                    report.issues.push(Issue {
                        path: entry.path.clone(),
                        kind: "lexical_error".into(),
                        diagnostics: lexed.diagnostics,
                    });
                }
                let mut in_file = BTreeSet::new();
                for token in lexed.tokens.iter().filter(|t| t.kind == TokenKind::Tag) {
                    all_tags.insert(token.value.clone());
                    let tag = group.tags.entry(token.value.clone()).or_default();
                    tag.occurrences += 1;
                    tag.closing = token.value.starts_with("[/");
                    if in_file.insert(&token.value) {
                        tag.files += 1;
                    }
                    if tag.samples.len() < 3 {
                        tag.samples.push(Sample {
                            path: entry.path.clone(),
                            line: token.line,
                            utf8_offset: token.utf8_start,
                        });
                    }
                }
                "text_lexed"
            }
        };
        *group.content.entry(kind.to_owned()).or_default() += 1;
        let examples = group.samples.entry(kind.to_owned()).or_default();
        if examples.len() < 3 {
            examples.push(entry.path.clone());
        }
    }
    report.unique_text_tags = all_tags.len();
    report.binary_ani.finish();
    report.text_ani.finish();
    report.entry_content_sha256 = format!("{:x}", entry_hash.finalize());
    fs::create_dir_all(output.join("types"))?;
    let mut encoded = serde_json::to_vec_pretty(&report)?;
    encoded.push(b'\n');
    fs::write(output.join("inventory.json"), encoded)?;
    write_markdown(&report, output)?;
    json(
        &serde_json::json!({"verified_entries":report.verified_entries,"file_types":report.types.len(),
        "unique_text_tags":report.unique_text_tags,"lexical_error_files":report.lexical_error_files,
        "undecodable_files":report.undecodable_files,"binary_ani_parsed":report.binary_ani.parsed_files,
        "binary_ani_errors":report.binary_ani.errors.len(),"text_ani_parsed":report.text_ani.parsed_files,
        "text_ani_errors":report.text_ani.errors.len(),"output":output}),
    )
}

/// 为扩展名生成稳定的类型文档路径。
fn type_file(ext: &str) -> PathBuf {
    PathBuf::from("types").join(format!(
        "{}.md",
        if ext == "(no extension)" {
            "no-extension"
        } else {
            ext.trim_start_matches('.')
        }
    ))
}

/// 按实测统计生成类型索引及标签位置文档。
fn write_markdown(report: &Inventory<'_>, output: &Path) -> Result<()> {
    let atk: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/atk-meanings.json"))?;
    let exj: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/exj-meanings.json"))?;
    let stk: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/stk-meanings.json"))?;
    let skl: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/skl-meanings.json"))?;
    // 只采用带普通装备字段或条件证据的分类型释义，避免将同名的 STK 或旧样例解释写进 EQU。
    let meanings: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/pvf-script/items/meanings.json"))?;
    let ptl: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/ptl-meanings.json"))?;
    let obj: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/obj-meanings.json"))?;
    let mm_meanings: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/mm-meanings.json"))?;
    let map_meanings: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/map-meanings.json"))?;
    let wdm_meanings: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/wdm-meanings.json"))?;
    let dgn_meanings: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/dgn-meanings.json"))?;
    let tbl_meanings: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/tbl-meanings.json"))?;
    let etc_meanings: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/etc-meanings.json"))?;
    let mob: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/mob-meanings.json"))?;
    let ai: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/ai-meanings.json"))?;
    let act: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/act-meanings.json"))?;
    let aic: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/aic-meanings.json"))?;
    let key: BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../docs/pvf-script/key-meanings.json"))?;
    let mut index = format!(
        "# PVF 文件类型与文本标签清单\n\n本目录由 `pvf-tool inventory` 生成。\n\n\
来源 SHA-256：`{}`。目录及全部 {} 个条目均通过 Classic CRC32 校验。\n\n\
按最后一个文件扩展名统计，共 {} 类；扩展名不等同于已经证实的脚本类型。\n\n\
文本中发现 {} 种原始标签拼写（包含结束标签，区分大小写）。反引号字符串、注释中的方括号不计作标签。\n\n\
存在 {} 个词法诊断文件、{} 个无法严格解码的文件；详情见 `inventory.json`。带诊断文件只统计已解析前缀，不计作完整解析。\n\n\
文本 ANI 计入脚本文本候选。两种 ANI 的结构统计和失败条目分别见 `inventory.json` 的 `text_ani` 和 `binary_ani`。二进制 ANI 另行校验重编码。具体参数见 `types/ani.md`。\n\n\
| 扩展名 | 文件数 | 脚本文本候选 | 非脚本文本 | 二进制 ANI 已解析 | 二进制 ANI 格式诊断 | 其他二进制未解析 | 空文件 | 无法解码 | 文本标签种数 |\n\
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n",
        report.archive_sha256,
        report.verified_entries,
        report.types.len(),
        report.unique_text_tags,
        report.lexical_error_files,
        report.undecodable_files
    );
    for (ext, group) in &report.types {
        let file = type_file(ext);
        let value = |key: &str| group.content.get(key).copied().unwrap_or(0);
        index.push_str(&format!(
            "| [{}]({}) | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            markdown(ext),
            file.to_string_lossy().replace('\\', "/"),
            group.files,
            value("text_lexed"),
            value("text_not_script"),
            value("binary_ani_parsed"),
            value("binary_ani_error"),
            value("binary_not_parsed"),
            value("empty"),
            value("undecodable_text"),
            group.tags.len()
        ));
        let mut doc = format!(
            "# {} 文件与文本标签\n\n来源：同目录上级 `inventory.json` 的归档 SHA-256。\n\n文件数：{}；解密后总字节数：{}；带词法诊断文件：{}。\n\n\
{}\n\n",
            markdown(ext),
            group.files,
            group.decrypted_bytes,
            group.files_with_lexical_errors,
            if ext == ".als" {
                "七份 ALS 均由 AnimationLayerScript 读取。首帧图层播放与其他命令的执行范围见[开场漫画与教学副本](../../../resources/opening.md)。"
            } else if ext == ".wdm" {
                "选图入口的实际读取范围见 [WDM 与地下城选择](../../wdm.md)。下表包含归档中未登记的文件。"
            } else if ext == ".mm" {
                "四份 MM 由 MiniMap 读取。区域投影和名称查询的使用范围见[底栏菜单和窗口](../../../resources/hud-navigation.md)。"
            } else if ext == ".mob" {
                "下表区分声明读取、实际消费及待核对的标签。版本、原始地址、支持范围和缺口见 [MOB 核对记录](../../mob.md)。"
            } else if ext == ".ai" {
                "下表区分脚本读取与场景执行。角色按键表、怪物动作槽及尚未接入的事件见 [AI 与 ACT 核对记录](../../ai-act.md)。"
            } else if ext == ".act" {
                "下表区分动作声明、通用执行器和怪物实例的实际支持范围。详见 [AI 与 ACT 核对记录](../../ai-act.md)。"
            } else if ext == ".key" {
                "按键流的控制转移、创建指令及异常源文件见 [AI 与 ACT 核对记录](../../ai-act.md)。"
            } else if ext == ".aic" {
                concat!(
                    "下表区分模板读取与实际消费。角色入场、控制端和未覆盖的场景见 [AI 与 ACT 核对记录](../../ai-act.md)。\n\n",
                    "[armor subtype] 由 8A0088 读取，4D92BC…4D92F8 的初值为 2。4CF8A0 按类型查防具系数。原档未使用此标签，不计入下表。见 [APC 战斗接入](../../apc-coverage.md)。\n\n",
                    "[attack stuck rate] 由 8A00E5 读取单精度数，4D4462 复制到属性记录末项。本档没有声明，只验证读取，未把它叠加到攻击数据的 STUCK 概率。\n\n",
                    "[overhead gauge type] 由 8A016C 写入模板 +B44，读取一个整数。普通地下城中同队 APC 默认显示头顶 HP、MP 条，值为 1 时允许非同队 APC 显示。该版本 214 个 AIC 没有使用此标签，故不计入下表。见[召唤与换房](../../item-summons.md)。"
                )
            } else if ext == ".atk" {
                "下表按原始拼写统计。声明安装、运行时消费和严格诊断的范围见 [ATK 攻击信息](../../atk.md)。数值类型、大小写与失败读取规则按同版本 8A19D0。"
            } else if ext == ".skl" {
                "表中区分声明、按模式装载和实际消费。原程序地址、源文件警告及未接入的前置功能见 [SKL 技能声明](../../skl.md)。"
            } else if ext == ".ptl" {
                "本表列出 PTL 的参数与消费位置。旧韩文拼写按归档配对，原版执行证据与资源缺口见 [PTL 核对记录](../../ptl.md)。"
            } else if ext == ".obj" {
                "本表区分声明读取、运行时消费与仅保留原文的字段。原版入口和未覆盖的场景见 [OBJ 核对记录](../../obj.md)。"
            } else if ext == ".equ" {
                "次数涵盖所有 EQU 文件。标为普通装备条件的释义限于 [if] 和 [then] 及套装对应区段，不能外推到同名根标签。依据和验证边界见[普通装备条件](../../equipment-conditions.md)和[普通装备字段](../../equipment-fields.md)。"
            } else if ext == ".cre" {
                "种类定义由 `CreatureSkillInfo` 解析，共用参数由 `CreatureCommonDocument` 解析。运行时支持范围见[宠物动作与技能](../../creature-runtime.md)。"
            } else if ext == ".pet" {
                "样例的标签含义见 [PET](../../items/pet.md)。该表的 Falcon 与装备栏的 CRE 是不同脚本类型。"
            } else if ext == ".stk" {
                "本表的附魔释义限于[怪物卡片、徽章和附魔配方](../../enchant.md)。冷却字段的解析、判定、维持和绘制见[物品与技能使用反馈](../../../resources/use-feedback.md)。其他标签的统计不代表已实现对应行为。"
            } else if ext == ".exj" {
                "本表的释义限于[附魔师](../../enchant.md)，其他副职业未核对。"
            } else if ext == ".ui" {
                "本表统计标签拼写与位置。UI 的完整计数记录、15 种控件参数和格式验证已实现，见 [UI 格式与证据](../../ui.md)。控件运行时消费者的覆盖范围另行列明。"
            } else if ext == ".ani" {
                "本表统计文本标签拼写与位置。`[FLIP TYPE]` 的 1、2、3 分别沿水平、垂直、双轴展开纹理，实例可在运行时覆盖。两种 ANI 的字段、参数与验证范围见 [ANI 格式与证据](../../ani.md)。"
            } else {
                "以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。"
            }
        );
        for (kind, samples) in &group.samples {
            doc.push_str(&format!(
                "内容分类 `{kind}`：{} 个文件。示例：\n\n",
                group.content[kind]
            ));
            for sample in samples {
                doc.push_str(&format!("- {}\n", markdown(sample)));
            }
            doc.push('\n');
        }
        doc.push_str("| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |\n| --- | ---: | ---: | --- | --- |\n");
        for (name, tag) in &group.tags {
            let sample = &tag.samples[0];
            let explanation = (ext == ".equ").then(|| &meanings["equ"][name]).and_then(|row| {
                let label = row["sources"].as_array()?.iter().find_map(|s| match s.as_str()? {
                    "docs/pvf-script/creature-inventory.md" | "docs/pvf-script/creature.md" => Some("宠物装备"),
                    "docs/pvf-script/equipment-conditions.md" => Some("普通装备条件"),
                    "docs/pvf-script/equipment-fields.md" => Some("普通装备"),
                    "docs/pvf-script/item-info.md" => Some("物品说明"),
                    "docs/pvf-script/mastery.md" => Some("职业精通"),
                    _ => None,
                })?;
                Some(format!("{label} · {}", markdown(row["meaning"].as_str()?)))
            }).or_else(|| {
                // 单件与套装共用的技能修正保存在 common，沿用物品条目中的原证据与含义。
                let row = (ext == ".equ").then(|| &meanings["common"][name])?;
                if row[1].as_str()? != "equipment-sets" {
                    return None;
                }
                Some(format!("装备与套装 · {}", markdown(row[0].as_str()?)))
            }).or_else(|| {
                // CRE 与 PET 都含动作和数值向量，用各自脚本族的释义，避免互相套用参数布局。
                let family = match ext.as_str() {
                    ".cre" => "cre",
                    ".pet" => "pet",
                    _ => return None,
                };
                if let Some(end) = name.strip_prefix("[/") {
                    return Some(format!("结束 [{} 列表", markdown(end)));
                }
                Some(markdown(meanings[family][name][0].as_str()?))
            });
            doc.push_str(&format!(
                "| {} | {} | {} | {}:{} | {} |\n",
                markdown(name),
                tag.occurrences,
                tag.files,
                markdown(&sample.path),
                sample.line,
                if let Some(text) = explanation.as_deref() {
                    text
                } else if ext == ".als" {
                    match name.as_str() {
                        "[add]" => "父帧号、图层、动画别名。教学窗口按层号挂接首帧子动画。",
                        "[create draw only object]" => "父帧号、动画别名、三个有符号坐标偏移。保留命令，教学窗口不创建场景对象。",
                        "[remove]" => "父帧号、图层、动画别名。移除对应的附加动画。",
                        "[use animation]" => "相对 ANI 路径和别名。命令通过别名查找动画。",
                        _ => "待验证",
                    }
                } else if ext == ".lst" && sample.path == "quest/epicquest.lst" {
                    match name.as_str() {
                        "[episode]" => "新章节，后接等级下限和上限。上限为零时标题仅显示下限。",
                        "[episode_name]" => "章节标题文本，保留语言表引用。",
                        "[epic_index]" => "按手册顺序排列的任务编号。章节进度从第一项起计数。",
                        "[/epic_index]" => "结束本章任务编号列表。",
                        "[complete_text]" => "整章任务完成后，事件页打开的章节故事文本。",
                        "[/episode]" => "结束当前章节。",
                        _ => "词法识别；语义待验证",
                    }
                } else if ext == ".mm" {
                    mm_meanings.get(name).map(String::as_str).unwrap_or("未核对的新标签")
                } else if ext == ".etc" {
                    etc_meanings.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".map" {
                    map_meanings.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".wdm" {
                    wdm_meanings.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".dgn" {
                    dgn_meanings.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".tbl" {
                    tbl_meanings.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".atk" {
                    atk.get(name).map(String::as_str).unwrap_or("未核对的新标签")
                } else if ext == ".mob" {
                    mob.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".ai" {
                    ai.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".act" {
                    act.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".key" {
                    key.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".aic" {
                    aic.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".stk" {
                    stk.get(&name.to_ascii_lowercase()).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".exj" {
                    exj.get(name).map(String::as_str).unwrap_or("词法识别；语义待验证")
                } else if ext == ".chr" && name == "[weapon hit info]" {
                    "按武器位置保存命中资料。三个数值中的第二、第三项分别修正物理、魔法类型技能的耐久消耗率。"
                } else if ext == ".chr" && name == "[/weapon hit info]" {
                    "结束按武器位置排列的命中资料。"
                } else if ext == ".skl" {
                    skl.get(name).map(String::as_str).unwrap_or("未核对的新标签")
                } else if ext == ".ptl" {
                    ptl.get(name).map(String::as_str).unwrap_or("未核对的新标签")
                } else if ext == ".obj" {
                    obj.get(name).map(String::as_str).unwrap_or("未核对的新标签")
                } else if ext == ".exj" {
                "本表的释义限于[附魔师](../../enchant.md)，其他副职业未核对。"
            } else if ext == ".ui" {
                    "完整控件记录解析"
                } else if ext == ".ani" && name == "[SHADOW]" {
                    "全局默认开启。帧内的 0 或 1 从进入该帧开始切换阴影，未声明时沿用实例状态。见[角色投影](../../../resources/options.md#角色阴影和地面倒影)。"
                } else if ext == ".ani" {
                    "见文本 ANI 结构统计"
                } else {
                    "词法识别；语义待验证"
                }
            ));
        }
        if ext == ".atk" && !group.tags.contains_key("[human active status rate]") {
            doc.push_str("\n原入口还识别来源中未出现的 `[human active status rate]`。单精度百分比乘 0.01f 存入 +E4，在模式允许且目标含 human armor 时缩放异常概率、时长及对应参数。\n");
        }
        if ext == ".ani" {
            let text = &report.text_ani;
            doc.push_str(&format!("\n## 文本 ANI\n\n扫描 {} 个文本 ANI，{} 个完整解析，共 {} 帧，{} 个记录格式诊断。词法分类 `text_lexed` 与结构统计分开保存，详见上级 `inventory.json` 的 `text_ani`。\n", text.files, text.parsed_files, text.frames, text.errors.len()));
            let ani = &report.binary_ani;
            doc.push_str(&format!("\n## 二进制 ANI\n\n扫描 {} 个二进制 ANI；{} 个完整解析并重编码逐字节一致，{} 个记录格式诊断；已解析帧数 {}。\n\n编号和载荷布局的同版本 EXE 证据见 [ani.md](../../ani.md)。浮点数保留原始 IEEE 754 位，参数顺序和重复记录均保留。\n\n| 区段 | 编号 | 原始标签 | 次数 | 文件数 | 首个位置（原始字节偏移） |\n| --- | --- | --- | ---: | ---: | --- |\n", ani.files, ani.parsed_files, ani.errors.len(), ani.frames));
            for tag in ani.tags.values() {
                doc.push_str(&format!(
                    "| {} | 0x{:02X} | {} | {} | {} | {}:0x{:X} |\n",
                    tag.scope,
                    tag.code,
                    markdown(tag.tag),
                    tag.occurrences,
                    tag.files,
                    markdown(&tag.first_path),
                    tag.first_offset
                ));
            }
            doc.push_str("\n所有格式诊断保留路径、条目 SHA-256 和错误位置，见上级 `inventory.json` 的 `binary_ani.errors`；这些条目不计作已支持，也不自动修复或套用其他版本布局。\n");
        }
        fs::write(output.join(file), doc)?;
    }
    fs::write(output.join("README.md"), index)?;
    Ok(())
}

/// 分开报告登记脚本、未登记样例和登记表中的非文件值，任何登记脚本失败均返回错误。
fn verify_dungeons(archive: &Archive) -> Result<()> {
    use dnf_pvf::{
        appearance::numbered_paths,
        town::{Map, dungeon::DungeonScript, resolve},
    };
    let mut output = BTreeMap::new();
    let mut failed = false;
    for (ext, list) in [(".dgn", "dungeon/dungeon.lst"), (".map", "map/map.lst")] {
        let mut registered = BTreeMap::new();
        let mut non_files = Vec::new();
        for (id, path) in numbered_paths(&archive.read(list)?)? {
            if !path.ends_with(ext) {
                non_files.push((id, path));
                continue;
            }
            let path = resolve(list, &path)?;
            registered.insert(archive.find(&path)?.path.as_str(), id);
        }
        let mut diagnostics = Vec::new();
        let mut count = 0;
        let mut mazes = 0;
        for entry in archive.entries() {
            let suffix = entry.path.as_bytes().last_chunk::<4>();
            if !suffix.is_some_and(|v| v.eq_ignore_ascii_case(ext.as_bytes())) {
                continue;
            }
            count += 1;
            let raw = archive.read_entry(entry)?;
            let result = if ext == ".dgn" {
                DungeonScript::parse(&raw).map(|d| mazes += d.mazes.len())
            } else {
                Map::parse(&raw).map(|_| ())
            };
            if let Err(e) = result {
                let id = registered.get(entry.path.as_str());
                failed |= id.is_some();
                diagnostics
                    .push(serde_json::json!({"path":entry.path,"id":id,"error":format!("{e:#}")}));
            }
        }
        output.insert(
            ext,
            serde_json::json!({"total":count,"registered":registered.len(),
            "non_files":non_files,"mazes":mazes,"diagnostics":diagnostics}),
        );
    }
    json(&output)?;
    ensure!(!failed, "registered dungeon script diagnostics");
    Ok(())
}
