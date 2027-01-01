//! 期望值由 tests/test_item_sets.py 从原始 EQU、ETC 和中文表独立生成。
use super::*;
use anyhow::ensure;
use serde::Deserialize;
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Deserialize)]
struct Reference {
    equipment: usize,
    groups: Vec<Group>,
    excluded: Vec<u32>,
}

#[derive(Deserialize)]
struct Group {
    source: String,
    title: String,
    members: Vec<(u8, String, Vec<Gear>)>,
    effects: Vec<(usize, String, String, String, bool, String, usize)>,
    targets: Vec<Gear>,
}

#[derive(Deserialize, Clone, Copy)]
struct Gear(u32, u8, u16);

impl Gear {
    /// 相同物品从背包或穿戴区域进入悬停时使用不同空间。
    fn hover(self, equipped: bool) -> ItemHover {
        let slot = if equipped { self.1.into() } else { 9 };
        ItemHover {
            cash_slot: None,
            store_price: None,
            position: [334, 206],
            after: 0,
            another: false,
            pending: false,
            context: 1,
            space: if equipped { 3 } else { 0 },
            slot,
            item: Some(Item {
                id: self.0,
                slot,
                durability: self.2,
                ..Default::default()
            }),
        }
    }

    /// 按脚本最大耐久构造穿戴记录，装扮选择项为零。
    fn worn(self) -> WornItem {
        WornItem {
            id: self.0,
            slot: self.1,
            durability: self.2,
        }
    }
}

/// 忽略自动折行引入的空白，百分号在实际显示前只转义一次。
fn compact(s: &str) -> String {
    s.replace("%%", "%")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

impl Group {
    /// 逐行消费成员和效果，标题及每一档正文分别核对颜色。
    fn check(
        &self,
        page: &InfoPage,
        visible: usize,
        count: usize,
        worn: bool,
        detailed: bool,
    ) -> Result<()> {
        let mut rows = page.lines().peekable();
        for (text, color) in
            std::iter::once((&self.title, 0xff1eff78)).chain(self.members.iter().enumerate().map(
                |(index, (_, name, _))| {
                    (
                        name,
                        if visible & (1 << index) != 0 {
                            0xff1eff78
                        } else {
                            0xff808080
                        },
                    )
                },
            ))
        {
            let mut actual = String::new();
            let expected = compact(text);
            while actual.len() < expected.len() {
                let (line, rgb) = rows.next().context("missing title/member")?;
                ensure!(rgb == color, "{line}: {rgb:x}, expected {color:x}");
                actual.push_str(&compact(line));
            }
            ensure!(actual == expected, "expected {expected}, found {actual}");
        }
        for (i, (n, label, brief, detail, blank, extra, negative)) in
            self.effects.iter().enumerate()
        {
            let active = if *n == 0 {
                worn && visible == (1 << self.members.len()) - 1
            } else {
                count >= *n
            };
            if *n != 0 {
                let color = if active { 0xff1eff96 } else { 0xff808080 };
                ensure!(
                    rows.next() == Some((label.as_str(), color)),
                    "wrong tier {n}"
                );
            }
            let color = if active { 0xffedd568 } else { 0xff808080 };
            let mut body = String::new();
            let mut hints = 0;
            let mut penalties = 0;
            while let Some(&(line, rgb)) = rows.peek() {
                if self.effects.get(i + 1).is_some_and(|next| next.1 == line) {
                    break;
                }
                rows.next();
                if rgb == 0xffffffff {
                    hints += 1;
                    continue;
                }
                if rgb == 0xffac8faf {
                    ensure!(line.contains('-'), "tier {n}: {line}");
                    penalties += 1;
                } else {
                    ensure!(
                        rgb == color,
                        "tier {n}, {line}: {rgb:x}, expected {color:x}"
                    );
                }
                body.push_str(&compact(line));
            }
            ensure!(
                penalties == *negative,
                "tier {n}: {penalties} negative rows, expected {negative}"
            );
            ensure!(body.is_empty() == *blank, "tier {n} body: {body:?}");
            ensure!(
                body.contains(&compact(extra)),
                "tier {n}: missing {extra:?} in {body:?}"
            );
            let expected = compact(if detailed { detail } else { brief });
            ensure!(
                body.ends_with(&expected),
                "tier {n}: expected {expected:?}, found {body:?}"
            );
            ensure!(
                (hints > 0) == (brief != detail),
                "tier {n}: toggle mismatch"
            );
        }
        ensure!(rows.next().is_none(), "extra rows");
        Ok(())
    }
}

/// 从每种来源实际构造说明。每件覆盖所有件数，再对每份脚本遍历全部部位子集。
#[test]
#[ignore = "由 tests/test_item_sets.py 提供独立 PVF 期望值"]
fn verify_set_windows() -> Result<()> {
    let expected: Reference =
        serde_json::from_slice(&fs::read(std::env::var("DNF_SET_REFERENCE")?)?)?;
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut a = Assets::open(root)?;
    a.load_chinese_numbered_strings()?;
    GameUi::mount(&mut a)?;
    let c = a.equipment()?;
    ensure!(c.0.len() == expected.equipment);
    let mut font = Font::new(a.font()?)?;
    let mut viewer = Viewer {
        level: 1,
        ..Default::default()
    };
    let mut targets = BTreeSet::new();
    let (mut masks, mut cases, mut broken, mut copies) = (0, 0, 0, 0);
    for g in &expected.groups {
        let size = g.members.len();
        let all = (1usize << size) - 1;
        let part = g.source.starts_with("part ");
        let base: Vec<_> = g.members.iter().map(|m| m.2[0]).collect();
        for (j, &target) in g.targets.iter().enumerate() {
            ensure!(targets.insert(target.0));
            let f = c.item_info(&a.pvf, target.0)?;
            let index = g
                .members
                .iter()
                .position(|m| m.2.iter().any(|v| v.0 == target.0));
            let mut gear = base.clone();
            if let Some(i) = index {
                gear[i] = target;
            }
            viewer.equipped.clear();
            let hit = target.hover(false);
            let item = hit.item.as_ref().unwrap();
            let report = populate(&mut a, &mut font, item, &hit, &viewer, false)?;
            // 地灵绑腿单件 [stuck] 为正，显示负命中，整套的负 [stuck] 则使用激活色。
            if matches!(target.0, 12912 | 12889) {
                let penalty = number(a.strings.getStr(0x44b)?, -1.)?;
                ensure!(
                    report
                        .page
                        .lines()
                        .any(|(s, c)| s == penalty && c == 0xffac8faf)
                );
            }
            g.check(
                report.set.as_ref().context("missing set window")?,
                0,
                0,
                false,
                false,
            )
            .with_context(|| format!("{} id={} empty", g.source, target.0))?;
            let mut verify = |viewer: &Viewer, mask, count, equipped, detailed| -> Result<()> {
                let page = build(
                    &a,
                    &mut font,
                    &c,
                    &f,
                    &target.hover(equipped),
                    viewer,
                    detailed,
                )?
                .context("missing set page")?;
                cases += 1;
                g.check(&page, mask, count, equipped, detailed)
                    .with_context(|| format!("{} id={} mask={mask:b} count={count} worn={equipped} detailed={detailed}", g.source, target.0))
            };
            for count in 0..=size {
                let start = g.members.iter().position(|m| m.0 == target.1).unwrap_or(0);
                viewer.equipped = (0..count)
                    .map(|i| gear[(start + i) % size].worn())
                    .collect();
                let mut mask = (0..count).fold(0, |m, i| m | 1 << ((start + i) % size));
                // 同索引但 ETC 未列出的部位仍参与 9D3ACA 计件。旧版主件清单外的替代品则不参与。
                let extra = count > 0 && index.is_none();
                if extra {
                    viewer.equipped[0] = target.worn();
                    mask &= !(1 << start);
                }
                let matched = count - usize::from(extra && !part);
                for detailed in [false, true] {
                    verify(&viewer, mask, matched, count > 0, detailed)?;
                }
            }
            viewer.equipped = gear.iter().map(|g| g.worn()).collect();
            verify(&viewer, all, size, false, false)?;
            copies += 1;
            if let Some(i) = index
                && target.2 > 0
            {
                viewer.equipped[i].durability = 0;
                verify(&viewer, all ^ (1 << i), size, true, false)?;
                broken += 1;
            }
            if j == 0 {
                for mask in 0..=all {
                    viewer.equipped = gear
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, g)| g.worn())
                        .collect();
                    let equipped = index.is_some_and(|i| mask & (1 << i) != 0);
                    verify(&viewer, mask, mask.count_ones() as usize, equipped, false)?;
                    masks += 1;
                }
                // 共享称号在穿戴新主件时也应列出实际激活的一套。
                if g.source == "EQU 11316" {
                    viewer.equipped = gear.iter().map(|g| g.worn()).collect();
                    let title = gear
                        .iter()
                        .find(|e| e.0 == 26027)
                        .context("missing title")?;
                    let f = c.item_info(&a.pvf, title.0)?;
                    let page = build(&a, &mut font, &c, &f, &title.hover(true), &viewer, false)?
                        .context("missing shared title set")?;
                    g.check(&page, all, size, true, false)?;
                }
            }
        }
    }
    // 对其余每件 EQU 验证不会误开附窗，包含显式 -1 和未声明套装的脚本。
    viewer.equipped.clear();
    for &id in c.0.keys().filter(|id| !targets.contains(id)) {
        let f = c.item_info(&a.pvf, id)?;
        let hit = Gear(id, c.get(id)?.slot, 0).hover(false);
        ensure!(
            build(&a, &mut font, &c, &f, &hit, &viewer, false)?.is_none(),
            "unexpected set {id}"
        );
    }
    ensure!(expected.excluded.iter().all(|id| !targets.contains(id)));
    println!(
        "sets={} items={} masks={masks} cases={cases} broken={broken} copies={copies} negative={}",
        expected.groups.len(),
        targets.len(),
        c.0.len() - targets.len()
    );
    Ok(())
}
