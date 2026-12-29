//! 逐行对照 Citris-60 男女神枪手原始登记、转职与觉醒列，以及依赖的每一项等级门槛。
use crate::skill::learning;
use anyhow::{Context, Result};
use dnf_protocol::{Character, skill::SkillInfo};
use dnf_pvf::Archive;

/// 读取原件核对表的整列，不用当前加载器自身作为期望值。
fn values(col: &str) -> Result<Vec<i32>> {
    col.split_whitespace().map(|s| Ok(s.parse()?)).collect()
}

/// 男枪原始登记与全职业学习门槛。
#[test]
fn gunner_all_growth_and_prerequisites() -> Result<()> {
    check_growth(2, "gunner-launcher.tsv", "skill/gunnerskill.lst")
}

/// 女枪使用独立的原档快照，逐个职业测试同一套学习接口。
#[test]
fn at_gunner_all_growth_and_prerequisites() -> Result<()> {
    check_growth(5, "at_launcher_roster.tsv", "skill/atgunnerskill.lst")
}

/// 98B55D、98B768 和 98A6FE 分别检查两级上限、偷学与前置。模拟每个前置单独少一级的情形。
fn check_growth(job: u8, source: &str, registry: &str) -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
    let original = std::fs::read_to_string(root.join("docs/pvf-script/evidence").join(source))?;
    let mut seen = std::collections::BTreeSet::new();
    let mut gates = 0;
    for row in original.lines().skip(1) {
        let columns: Vec<_> = row.split('\t').collect();
        let id = columns[0].parse::<u8>()?;
        assert!(seen.insert(id));
        let normal = values(columns[4])?;
        let awakened = values(columns[5])?;
        let fit = values(columns[6])?;
        let second_fit = values(columns[7])?;
        let steal = values(columns[8])?.first() == Some(&1);
        let prereqs = values(columns[12])?;
        let data = learning::load(&pvf, job, id)?;
        let d = &data.learning;
        assert_eq!(
            normal.as_slice(),
            d.growtype_maximum_level.as_ref().unwrap(),
            "{id}"
        );
        assert_eq!(
            awakened,
            d.second_growtype_maximum_level
                .iter()
                .flatten()
                .flatten()
                .copied()
                .collect::<Vec<_>>(),
            "{id}"
        );
        assert_eq!(d.skill_fitness_growtype, fit, "{id}");
        assert_eq!(d.skill_fitness_second_growtype, second_fit, "{id}");
        assert_eq!(d.pre_required_skill.as_flattened(), prereqs, "{id}");
        let mut info = SkillInfo {
            sp: u16::MAX,
            ..Default::default()
        };
        for (slot, pair) in prereqs.chunks_exact(2).enumerate() {
            info.skills
                .push([slot.try_into()?, pair[0].try_into()?, pair[1].try_into()?]);
        }
        assert!(learning::has_prereqs(&data, &info));
        for i in 0..info.skills.len() {
            info.skills[i][2] -= 1;
            assert!(
                !learning::has_prereqs(&data, &info),
                "前置 {id} {:?}",
                info.skills[i]
            );
            info.skills[i][2] += 1;
            gates += 1;
        }
        for growth in [0u8, 1, 2, 3, 4, 0x11, 0x12, 0x13, 0x14] {
            let who = Character {
                slot: 0,
                name: String::new(),
                job,
                growth,
                level: 60,
                pvp_grade: 0,
                appearance: vec![],
            };
            let branch = usize::from(who.grow_type());
            let second = who.awakening_type();
            let extra = if second == 1 && !awakened.is_empty() {
                awakened[2 * branch]
            } else {
                0
            };
            let maximum = normal[branch].max(extra);
            let teacher = if fit.contains(&(branch as i32)) {
                normal[branch]
            } else if second_fit.contains(&i32::from(second)) {
                extra
            } else {
                0
            };
            assert_eq!(
                learning::teacher_limit(&data, growth).unwrap_or(0),
                teacher,
                "导师 {growth} {id}"
            );
            let other = steal && teacher == 0 && normal[branch] > 0;
            assert_eq!(
                learning::steal_limit(&data, growth),
                other.then_some(normal[branch]),
                "偷学 {growth} {id}"
            );
            if other {
                assert!(
                    learning::steal_offered(&pvf, job, id)?,
                    "阿尔伯特 {growth} {id}"
                );
            }
            if id < 191 && data.skill_class.is_some() {
                assert_eq!(
                    learning::maximum(&data, id, &who),
                    Ok(maximum),
                    "上限 {growth} {id}"
                );
                if !prereqs.is_empty() && maximum > 0 {
                    let first = learning::prepare(&data, id, &who, &info)
                        .map_err(|err| anyhow::anyhow!("技能 {id} 成长 {growth} 学习失败 {err}"))?;
                    assert_eq!(first.level, 1);
                    for i in 0..info.skills.len() {
                        info.skills[i][2] -= 1;
                        assert_eq!(
                            learning::prepare(&data, id, &who, &info).err(),
                            Some(13060),
                            "前置错误码 {growth} {id}"
                        );
                        info.skills[i][2] += 1;
                    }
                }
            }
        }
    }
    let list = dnf_pvf::appearance::numbered_paths(&pvf.read(registry)?)?;
    assert_eq!(seen.len(), list.len());
    for skill in list.keys() {
        assert!(seen.contains(&u8::try_from(*skill).context("技能登记编号溢出")?));
    }
    println!(
        "职业 {job} 登记 {} 项，逐项复核前置 {} 对",
        seen.len(),
        gates
    );
    Ok(())
}
