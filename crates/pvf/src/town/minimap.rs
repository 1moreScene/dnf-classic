//! Region/MiniMap 的 MM 区域、投影、地下城和 NPC 声明。
use super::Reader;
use crate::character::TextValue;
use anyhow::{Result, bail, ensure};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Area {
    pub kind: i32,
    pub real: [i32; 4],
    pub project: [i32; 4],
    pub npcs: Vec<[i32; 3]>,
}
#[derive(Clone, Debug)]
pub struct Npc {
    pub name: TextValue,
    pub roles: Vec<String>,
    pub shops: Vec<(i32, [i32; 2], Vec<i32>)>,
    pub skills: Vec<i32>,
}
#[derive(Clone, Debug, Default)]
pub struct MiniMap {
    pub image: Option<[(String, i32); 2]>,
    pub areas: BTreeMap<(i32, i32), Area>,
    pub worlds: BTreeMap<i32, ([i32; 2], [i32; 2])>,
    pub npcs: BTreeMap<i32, Npc>,
}

/// 字段顺序与源文件一致。缺少闭标签或数值时不跨记录取值。
fn expect(r: &mut Reader, tag: &str) -> Result<()> {
    ensure!(r.tag()? == tag, "expected minimap {tag}");
    Ok(())
}
/// 可嵌套标签的段落只消耗自身闭标签，其他标签留给子记录逐一校验。
fn closed(r: &mut Reader, tag: &str) -> Result<bool> {
    if r.values.get(r.at).is_some_and(|t| t.value == tag) {
        expect(r, tag)?;
        return Ok(true);
    }
    Ok(false)
}
impl MiniMap {
    /// 区域内的 npc 为坐标三元组，顶层 npc 则带名字和功能。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut map = Self::default();
        while r.more() {
            match r.tag()?.as_str() {
                "[image]" => {
                    expect(&mut r, "[map]")?;
                    let layer = (r.string()?, r.integer()?);
                    expect(&mut r, "[background]")?;
                    map.image = Some([layer, (r.string()?, r.integer()?)]);
                    expect(&mut r, "[/image]")?;
                }
                "[town]" => {
                    expect(&mut r, "[index]")?;
                    let town = r.integer()?;
                    while !closed(&mut r, "[/town]")? {
                        expect(&mut r, "[area]")?;
                        expect(&mut r, "[index]")?;
                        let index = r.integer()?;
                        expect(&mut r, "[type]")?;
                        let kind = r.integer()?;
                        expect(&mut r, "[real rect]")?;
                        let real = r.integers()?;
                        expect(&mut r, "[project rect]")?;
                        let project = r.integers()?;
                        let mut npcs = Vec::new();
                        while !closed(&mut r, "[/area]")? {
                            expect(&mut r, "[npc]")?;
                            npcs.push(r.integers()?);
                        }
                        map.areas.insert(
                            (town, index),
                            Area {
                                kind,
                                real,
                                project,
                                npcs,
                            },
                        );
                    }
                }
                "[world]" => {
                    expect(&mut r, "[index]")?;
                    let index = r.integer()?;
                    expect(&mut r, "[level]")?;
                    let level = r.integers()?;
                    expect(&mut r, "[point]")?;
                    map.worlds.insert(index, (level, r.integers()?));
                    expect(&mut r, "[/world]")?;
                }
                "[npc]" => {
                    expect(&mut r, "[index]")?;
                    let index = r.integer()?;
                    expect(&mut r, "[name]")?;
                    let name = TextValue::from_token(r.next()?)?;
                    let mut npc = Npc {
                        name,
                        roles: vec![],
                        shops: vec![],
                        skills: vec![],
                    };
                    while !closed(&mut r, "[/npc]")? {
                        match r.tag()?.as_str() {
                            "[role]" => {
                                while !r.ended("[/role]")? {
                                    npc.roles.push(r.string()?);
                                }
                            }
                            "[shop]" => {
                                let shop = r.integer()?;
                                expect(&mut r, "[level]")?;
                                let levels = r.integers()?;
                                expect(&mut r, "[job]")?;
                                let mut jobs = Vec::new();
                                while !r.ended("[/job]")? {
                                    jobs.push(r.integer()?);
                                }
                                expect(&mut r, "[/shop]")?;
                                npc.shops.push((shop, levels, jobs));
                            }
                            "[skill]" => npc.skills.push(r.integer()?),
                            tag => bail!("invalid minimap NPC field {tag}"),
                        }
                    }
                    map.npcs.insert(index, npc);
                }
                tag => bail!("invalid minimap tag {tag}"),
            }
        }
        Ok(map)
    }
}

/// 同版本四份 MM 的标签总数与教程条目数独立取自归档清单。
#[test]
fn navigation_scripts() -> Result<()> {
    let archive = crate::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut counts = [0; 3];
    for path in [
        "etc/minimap.mm",
        "region/minimap/arad.mm",
        "region/minimap/heaven.mm",
        "region/minimap/warfare.mm",
    ] {
        let map = MiniMap::parse(&archive.read(path)?)?;
        assert_eq!(map.image.is_some(), path.starts_with("region/"));
        counts[0] += map.areas.len();
        counts[1] += map.worlds.len();
        counts[2] += map.npcs.len();
    }
    assert_eq!(counts, [75, 23, 80]);
    assert_eq!(
        super::tutorial::book(&archive.read("etc/tutorialbook.etc")?)?.len(),
        22
    );
    Ok(())
}
