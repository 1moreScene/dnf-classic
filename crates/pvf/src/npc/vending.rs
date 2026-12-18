//! vendingmachine.lst 和 VM 的有序奖池。重复奖项各占自己的区间。
use super::*;
#[derive(Debug, Clone)]
pub struct VendingGroup {
    pub machine: u32,
    pub id: u32,
    pub material: u32,
    pub cost: u32,
    pub choices: Vec<[u32; 4]>,
    pub total: u64,
}
impl VendingGroup {
    /// 96D07E 发送从一开始的机器号，96D094 固定选用第一组。
    pub fn load(a: &Archive, machine: u32, id: u32) -> Result<Self> {
        let paths = numbered_paths(&a.read("etc/vendingmachine.lst")?)?;
        let path = paths.get(&machine).context("unknown vending machine")?;
        let doc = ItemFields::parse(&a.read(&format!("etc/{path}"))?)?;
        for group in &doc.0 {
            ensure!(
                group.tag == "[item group]" && group.closed,
                "invalid item group"
            );
            let f = &group.children;
            if f.value("[group num]").parse::<u32>()? != id {
                continue;
            }
            let material = f.args("[material]");
            ensure!(material.len() == 2, "invalid vending material");
            let output = f.field("[output]").context("missing vending rewards")?;
            ensure!(
                output.closed && output.values.len() % 4 == 0,
                "invalid vending rows"
            );
            let mut choices = vec![];
            let mut total = 0u64;
            for row in output.values.chunks_exact(4) {
                let choice: [u32; 4] = [
                    row[0].parse()?,
                    row[1].parse()?,
                    row[2].parse()?,
                    row[3].parse()?,
                ];
                ensure!(choice[2] > 0 && choice[3] <= 1, "invalid vending choice");
                total = total
                    .checked_add(choice[1].into())
                    .context("weight overflow")?;
                choices.push(choice);
            }
            let cost = material[1].parse()?;
            ensure!(total > 0 && cost > 0, "invalid vending cost or weight");
            return Ok(Self {
                machine,
                id,
                material: material[0].parse()?,
                cost,
                choices,
                total,
            });
        }
        bail!("unknown vending group")
    }
    /// 不合并同编号的不同数量或公告标志。
    pub fn select(&self, mut roll: u64) -> Option<[u32; 4]> {
        for row in &self.choices {
            if roll < u64::from(row[1]) {
                return Some(*row);
            }
            roll -= u64::from(row[1]);
        }
        None
    }
}
/// 遍历每条权重区间的两个边界，不依赖随机样本覆盖低概率奖品。
#[test]
fn vending_ranges() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let g = VendingGroup::load(&a, 1, 1)?;
    assert_eq!((g.material, g.cost), (7454, 1));
    let mut i = 0;
    for row in &g.choices {
        if row[1] == 0 {
            continue;
        }
        assert_eq!(g.select(i), Some(*row));
        i += u64::from(row[1]);
        assert_eq!(g.select(i - 1), Some(*row));
    }
    assert_eq!(i, g.total);
    assert!(g.select(i).is_none());
    Ok(())
}
