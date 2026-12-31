//! AE2530 读取 Animation Layer Script。脚本名称是完整 ANI 路径再加 .als。
use crate::town::Reader;
use anyhow::{Result, bail, ensure};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Operation {
    Add(i32),
    Remove(i32),
    CreateDrawOnlyObject([i16; 3]),
    CreateDrawOnlyObjectRandom([i16; 7]),
    AddOption {
        layer: i32,
        option: String,
        values: Vec<i32>,
    },
}

#[derive(Debug)]
pub struct Command {
    pub frame: u16,
    pub name: String,
    pub operation: Operation,
}

#[derive(Debug, Default)]
pub struct AnimationLayerScript {
    pub animations: BTreeMap<String, String>,
    pub commands: Vec<Command>,
}

impl AnimationLayerScript {
    /// AE2610..AE28EE 先读完整个声明表，再验证命令中的名称，允许先引用后声明。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut result = Self::default();
        while r.more() {
            let tag = r.tag()?;
            if tag == "[use animation]" {
                let path = r.string()?;
                let name = r.string()?;
                ensure!(
                    !name.is_empty() && !path.is_empty(),
                    "empty ALS declaration"
                );
                ensure!(
                    result.animations.insert(name, path).is_none(),
                    "duplicate ALS name"
                );
                continue;
            }
            let frame = r.integer()?.try_into()?;
            let (name, operation) = match tag.as_str() {
                "[add]" | "[remove]" | "[add option]" => {
                    let layer = r.integer()?;
                    let name = r.string()?;
                    let op = match tag.as_str() {
                        "[remove]" => Operation::Remove(layer),
                        "[add]" => Operation::Add(layer),
                        _ => {
                            let option = r.string()?;
                            let values = if option == "random size add" {
                                r.integers::<2>()?.to_vec()
                            } else {
                                Vec::new()
                            };
                            Operation::AddOption {
                                layer,
                                option,
                                values,
                            }
                        }
                    };
                    (name, op)
                }
                "[create draw only object]" => (
                    r.string()?,
                    Operation::CreateDrawOnlyObject(offsets(&mut r)?),
                ),
                "[create draw only object random]" => (
                    r.string()?,
                    Operation::CreateDrawOnlyObjectRandom(offsets(&mut r)?),
                ),
                _ => bail!("unknown ALS tag {tag}"),
            };
            result.commands.push(Command {
                frame,
                name,
                operation,
            });
        }
        for cmd in &result.commands {
            ensure!(
                result.animations.contains_key(&cmd.name),
                "unknown ALS name {}",
                cmd.name
            );
        }
        Ok(result)
    }

    /// 教学窗口的附加动画都在首帧挂接。其他时刻的命令须由对应父对象驱动，不能提前绘制。
    pub fn initial_layers(&self) -> Result<Vec<(i32, &str, &str)>> {
        let mut layers = Vec::new();
        for cmd in &self.commands {
            ensure!(cmd.frame == 0, "ALS requires frame dispatch");
            match cmd.operation {
                Operation::Add(layer) => layers.push((
                    layer,
                    cmd.name.as_str(),
                    self.animations[&cmd.name].as_str(),
                )),
                Operation::Remove(_) => layers.retain(|(_, name, _)| *name != cmd.name),
                _ => bail!("ALS requires an object owner"),
            }
        }
        Ok(layers)
    }
}

/// AE27A6 和 AE27FA 将坐标及随机参数依次写入有符号短整数字段。
fn offsets<const N: usize>(r: &mut Reader) -> Result<[i16; N]> {
    let mut result = [0; N];
    for value in &mut result {
        *value = r.integer()?.try_into()?;
    }
    Ok(result)
}

#[cfg(test)]
#[path = "als_test.rs"]
mod tests;
