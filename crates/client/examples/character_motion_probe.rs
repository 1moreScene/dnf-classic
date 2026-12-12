//! 六项基础动作的实际装备层装载探针；不创建窗口或改变城镇原有动作限制。
use anyhow::Result;
use dnf_client::{appearance::AppearanceMotion, assets::Assets};
use dnf_protocol::Character;
use serde::Deserialize;
use std::{
    io::{self, Read},
    path::Path,
};
#[derive(Deserialize)]
struct Case {
    character: Character,
    tag: String,
    index: Option<usize>,
}
/// 主体与装备层复用生产装载器，输出实际时间轴供 Python 独立核对原 PVF。
fn main() -> Result<()> {
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    assets.mount("appearance-resources.json")?;
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        let motion =
            AppearanceMotion::load_at(&mut assets, &case.character, &case.tag, case.index)?;
        let mut layers = Vec::new();
        for path in &motion.layers {
            let clip = assets.game_animation(path)?;
            layers.push(serde_json::json!({"path":path,"clip":*clip}));
        }
        output.push(serde_json::json!({"caption_height":motion.caption_height,"layers":layers}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
