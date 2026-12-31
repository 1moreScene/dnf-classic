//! 仅供开发阶段的建角种子。编号来自仓库固定 Script.pvf，组合和发放策略只用于本项目测试。
//! 仅在 --dev-seed-items 启用时构造，不改变职业出生数据、默认穿戴或既有角色。
use dnf_game::jobs::constants::{fighter, gunner, mage, priest, swordman};
use anyhow::{Context, Result, ensure};
use dnf_protocol::inventory::Item;
use dnf_pvf::equipment::{Catalog, JOBS};
use crate::db::{Transaction, params};
use std::collections::BTreeSet;

struct Samples {
    // 普通帽、皮肤、限时装扮、透明帽。
    singles: [u32; 4],
    // 按 EQU 部位 0..7 排列。高级套的腰部使用带展开动画的装扮。
    upper: [u32; 8],
    rare: [u32; 8],
    // 整套从主件的 [set item] 展开。S 孔徽章按技能所属职业选择。
    master: u32,
    skill_jewel: u32,
    // 一级可穿的普通上衣及目标初始技能，具体选项下标由 EQU 查得。
    skill_coat: (u32, i32),
}

// 顺序与 JOBS 相同。启动时逐项校验职业、孔位和选择项。
const SAMPLES: [Samples; JOBS.len()] = [
    Samples {
        singles: [39000, 42200, 39072, 42600],
        upper: [39020, 39452, 39816, 40661, 41057, 41836, 40212, 41525],
        rare: [39028, 39476, 39804, 40681, 41081, 41860, 40220, 41420],
        master: 40730,
        skill_jewel: 2054,
        skill_coat: (40601, swordman::UPPER_SLASH),
    },
    Samples {
        singles: [43000, 46200, 43067, 46600],
        upper: [43014, 43452, 43812, 44662, 45062, 45848, 44210, 45526],
        rare: [43022, 43476, 43820, 44686, 45086, 45868, 44218, 45420],
        master: 44735,
        skill_jewel: 2054,
        skill_coat: (44601, fighter::SINGLE_KICK),
    },
    Samples {
        singles: [47000, 50200, 47073, 50600],
        upper: [47020, 47452, 47812, 48661, 49061, 49840, 48212, 49523],
        rare: [47028, 47476, 47820, 48610, 49015, 49864, 48220, 49420],
        master: 48730,
        skill_jewel: 2540037,
        skill_coat: (48601, gunner::LIFT_SHOT),
    },
    Samples {
        singles: [51000, 54200, 51060, 54600],
        upper: [51008, 51424, 51805, 52625, 53025, 53824, 52208, 53521],
        rare: [51016, 51436, 51810, 52637, 53037, 53836, 52216, 53416],
        master: 52686,
        skill_jewel: 2540050,
        skill_coat: (52601, mage::UPPER_SWING),
    },
    Samples {
        singles: [55000, 58200, 55026, 58600],
        upper: [55030, 55458, 55906, 56626, 57026, 57826, 56254, 57474],
        rare: [55024, 55425, 55818, 56625, 57025, 57825, 56224, 57424],
        master: 56662,
        skill_jewel: 2540069,
        skill_coat: (56601, priest::ANTIAIR_UPPER),
    },
    Samples {
        singles: [1600001, 1680000, 1600039, 1690000],
        upper: [
            1600035, 1610054, 1620050, 1640034, 1650054, 1670034, 1630032, 1660046,
        ],
        rare: [
            1600033, 1610031, 1620031, 1640031, 1650031, 1670031, 1630030, 1660030,
        ],
        master: 1640025,
        skill_jewel: 2540038,
        skill_coat: (1640001, gunner::LIFT_SHOT),
    },
];

pub(super) struct DevSeed(Vec<Vec<(u8, Item)>>);

impl DevSeed {
    /// 开发模式开启时在监听前校验全部职业，避免角色创建到一半才发现种子失效。
    pub(super) fn load(catalog: &Catalog) -> Result<Self> {
        let mut jobs = Vec::new();
        for (job, sample) in SAMPLES.iter().enumerate() {
            jobs.push(
                sample
                    .items(catalog, job as u8)
                    .with_context(|| format!("开发阶段物品种子无效 {}", JOBS[job]))?,
            );
        }
        Ok(Self(jobs))
    }

    /// 沿用创建角色的事务与库存获得时间触发器，写入失败时连同新角色一起回滚。
    pub(super) fn grant(&self, tx: &Transaction<'_>, character: i64, job: u8) -> Result<()> {
        let items = self.0.get(usize::from(job)).context("unknown seed job")?;
        let mut insert = tx.prepare("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets) VALUES(?1,?2,?3,?4,?5,?6,?7)")?;
        for (space, item) in items {
            insert.execute(params![
                character,
                space,
                item.slot,
                item.id,
                item.additional,
                item.durability,
                item.avatar_sockets
            ])?;
        }
        Ok(())
    }
}

impl Samples {
    /// 只发库存实例，保留原始等级要求。按完整的 EQU 孔位方案初始化空孔。
    fn items(&self, catalog: &Catalog, job: u8) -> Result<Vec<(u8, Item)>> {
        let master = catalog
            .get(self.master)?
            .avatar
            .as_ref()
            .context("missing set master")?;
        ensure!(
            master.set_items.contains(&self.master),
            "invalid avatar set"
        );
        let mut items = Vec::new();
        let mut sockets = Vec::new();
        let mut seen = BTreeSet::new();
        for &id in self
            .singles
            .iter()
            .chain(&self.upper)
            .chain(&self.rare)
            .chain(&master.set_items)
            .chain(std::iter::once(&self.skill_coat.0))
        {
            ensure!(seen.insert(id), "duplicate seed item {id}");
            let equ = catalog.get(id)?;
            equ.check_job(job)?;
            let a = equ.avatar.as_ref().context("missing seed avatar")?;
            let mut item = Item {
                id,
                slot: items.len().try_into()?,
                ..Default::default()
            };
            ensure!(
                item.slot <= 104 && equ.icon.is_some(),
                "invalid avatar seed {id}"
            );
            // 首件帽子采用第二项魔法防御，与镶嵌和穿脱测试共用同一件装备。
            item.durability = if id == self.skill_coat.0 {
                a.select_ability.iter().position(|option| {
                    matches!(option, dnf_pvf::equipment::SelectAbility::SkillLevel { job: owner, skill, level }
                        if owner == JOBS[usize::from(job)] && *skill == self.skill_coat.1 && *level > 0)
                }).context("missing initial skill on seed coat")?.try_into()?
            } else {
                u16::from(id == self.singles[0])
            };
            let plan = a
                .socket_plans()?
                .into_iter()
                .max_by_key(|p| p.iter().filter(|&&m| m != 0).count())
                .unwrap_or_default();
            item.avatar_sockets = dnf_pvf::equipment::empty_avatar_sockets(plan);
            sockets.extend(plan.into_iter().filter(|&mask| mask != 0));
            catalog
                .1
                .validate(a, item.durability, &item.avatar_sockets)?;
            items.push((1, item));
        }
        // A/B/C/D、职业 S 和三种混色徽章。每种数量均按实际可用孔位统计。
        for (slot, id) in (169u16..232).zip([
            2050,
            2051,
            2052,
            2053,
            self.skill_jewel,
            2055,
            2056,
            2550000,
        ]) {
            let jewel = catalog.1.jewels.get(&id).context("missing seed jewel")?;
            let additional =
                u32::try_from(sockets.iter().filter(|&&m| m & jewel.mask != 0).count())?;
            ensure!(
                additional > 0
                    && additional
                        <= dnf_game::inventory::stack_limit(
                            jewel.numbers.get("[stack limit]").copied()
                        )?,
                "invalid seed jewel count {id}"
            );
            ensure!(
                id != self.skill_jewel
                    || jewel
                        .enchant
                        .skill_levelup
                        .iter()
                        .any(|(owner, _, _)| owner == JOBS[usize::from(job)]),
                "wrong skill jewel {id}"
            );
            items.push((
                0,
                Item {
                    id,
                    slot,
                    additional,
                    ..Default::default()
                },
            ));
        }
        Ok(items)
    }
}
