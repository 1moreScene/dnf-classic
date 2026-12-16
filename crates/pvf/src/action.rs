//! ACT 的动作、触发器和行为分别按原声明顺序编号，保留嵌套检查和执行参数。
use crate::passive_object::{Declaration, declarations};
use anyhow::Result;
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct ActionDocument {
    pub motion: Vec<Declaration>,
    pub triggers: Vec<Vec<Declaration>>,
    pub behaviors: Vec<Vec<Declaration>>,
    pub other: Vec<Declaration>,
    pub declarations: Vec<Declaration>,
}
impl ActionDocument {
    /// 原 AF438C、AF6033、AF4D8F 分派；同一文件允许多组交错触发器和行为。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::read(raw, false)
    }
    /// AF4DE0 在行为内读到重复 BEHAVIOR 时，已将它作为未知标签取走，下一条由外层处理。
    pub fn parse_for_playback(raw: &[u8]) -> Result<Self> {
        Self::read(raw, true)
    }
    /// 保留原声明，运行时才应用原版的组终止规则。
    fn read(raw: &[u8], playback: bool) -> Result<Self> {
        let mut doc = Self::default();
        let fields = declarations(raw)?;
        let mut block = &mut doc.other;
        let mut behavior = false;
        for d in &fields {
            match d.tag.as_str() {
                "[MOTION]" => block = &mut doc.motion,
                "[BASE ANI]" if !behavior => {
                    block = &mut doc.motion;
                    block.push(d.clone());
                }
                "[TRIGGER]" if !behavior => {
                    doc.triggers.push(Vec::new());
                    block = doc.triggers.last_mut().unwrap();
                }
                "[BEHAVIOR]" if behavior && playback => {
                    behavior = false;
                    block = &mut doc.other;
                }
                "[BEHAVIOR]" => {
                    behavior = true;
                    doc.behaviors.push(Vec::new());
                    block = doc.behaviors.last_mut().unwrap();
                }
                "[/MOTION]" | "[/TRIGGER]" | "[/BEHAVIOR]" => {
                    behavior = false;
                    block = &mut doc.other;
                }
                _ => block.push(d.clone()),
            }
        }
        doc.declarations = fields;
        Ok(doc)
    }
    /// 主体路径相对 ACT 文件，而非相对创建该动作的 OBJ。
    pub fn base_animation(&self) -> Option<&str> {
        self.motion
            .iter()
            .find(|d| d.tag == "[BASE ANI]")
            .and_then(|d| d.values.first().map(String::as_str))
    }
}
