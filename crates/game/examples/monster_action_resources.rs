//! 从怪物和召唤物清单的 ACT 中读取战斗回放实际登记的附加动画和声音。
use anyhow::{Context, Result};
use dnf_game::action::Motion;
use dnf_pvf::{Archive, action::ActionDocument, passive_object::relative};
use serde_json::json;
use std::{collections::BTreeSet, io};

/// 复用战斗的 MOTION 读取器。与 AttachedClip 一样，目录缺失的附件不参与绘制。
fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("PVF path required")?;
    let pvf = Archive::open(path, &Default::default())?;
    let actions: Vec<String> = serde_json::from_reader(io::stdin().lock())?;
    let mut animations = BTreeSet::new();
    let mut sounds = BTreeSet::new();
    let mut missing = BTreeSet::new();
    for owner in actions {
        let doc = ActionDocument::parse_for_playback(&pvf.read(&owner)?)
            .with_context(|| owner.clone())?;
        if doc.base_animation().is_none_or(str::is_empty) {
            continue;
        }
        let motion = Motion::playback(&doc).with_context(|| owner.clone())?;
        for sub in &motion.sub {
            let path = relative(&owner, &sub.path)?;
            if pvf.find(&path).is_ok() {
                animations.insert(path);
            } else {
                missing.insert(path);
            }
        }
        sounds.extend(
            motion
                .sound_tags()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        );
    }
    let result = json!({"animations": animations, "sounds": sounds, "missing": missing});
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}
