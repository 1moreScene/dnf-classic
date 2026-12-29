//! 5B5FC0 的登记条件和生命周期。头顶动画、技能冷却及属性重算不参与登记。
use super::{ChangeStatus, CharacterRuntime, CommonSkills, TimedEffect};

impl CharacterRuntime {
    /// 汇合受体持有的 ACT、职业技能和受击附加，场地和装备另由战斗场景提供。
    pub fn status_changes(
        &self,
        now: i32,
    ) -> impl Iterator<Item = (&ChangeStatus, Option<i32>, Option<i32>)> {
        self.appendages
            .status_changes(now)
            .map(|(change, left)| (change, left, None))
            .chain(self.common_skills.status_changes(now))
            .chain(self.damage.brawler.status_changes(now).map(|(change, left)| {
                (change, Some(left), None)
            }))
    }
}

/// 一份游戏效果可同时投影几种原附加，仅记录 CNChangeStatus 对应的行。
pub(super) struct RegisteredChanges {
    /// A56872 → A570E0 复制挂接时的属性，后续 +98 只改变游戏结算值。
    rows: Box<[ChangeStatus]>,
    skill: Option<i32>,
}

impl TimedEffect {
    /// 5790A1 将挂接分类写到 +5C，独立于头顶图像 +54 和构造参数 +84。
    pub(in crate::jobs) fn register_skill(&mut self, category: i32) {
        self.category = category;
        self.register_status(category, Some(self.skill), 0);
    }

    /// 5B6020..5B6061 只在挂接时检查属性表、期限和分类。外来技能不借用受体的技能名。
    pub(in crate::jobs) fn register_status(
        &mut self,
        category: i32,
        skill: Option<i32>,
        first: usize,
    ) {
        // D20144、DB9AEC、DCFEFC +40 均为 9A00B0，死亡回调不撤销属性。
        self.clear_on_death = false;
        let rows = &self.changes[first..];
        self.status = (!rows.is_empty() && (self.duration != 0 || category != 0)).then(|| {
            RegisteredChanges {
                rows: rows.into(),
                skill,
            }
        });
    }
}

impl CommonSkills {
    /// 578FFE..579054 数有效对象，达到上限时解除最早的一份。
    pub(super) fn make_category_room(&mut self, category: i32, limit: usize, now: i32) {
        if limit == 0 {
            return;
        }
        let mut same = self.active.iter().enumerate().filter(|(_, e)| {
            e.category == category && (e.duration == 0 || now.wrapping_sub(e.start) < e.duration)
        });
        if let Some((first, _)) = same.next()
            && same.count() + 1 >= limit
        {
            self.active.remove(first);
        }
    }

    /// 7864A1、786652 的同类上限由技能静态列提供，每一层有各自的解除序号。
    pub(in crate::jobs) fn capped_skill_change(
        &mut self,
        category: i32,
        limit: usize,
        skill: i32,
        now: i32,
        duration: i32,
        change: ChangeStatus,
    ) {
        self.make_category_room(category, limit, now);
        let effect = self.append_projection(skill, now, duration, vec![change]);
        effect.register_skill(category);
        effect.dispellable = true;
    }

    /// 7819B0、781B10 读取同类附加的层数和最后一层的时钟。
    pub(in crate::jobs) fn category_clocks(
        &self,
        category: i32,
    ) -> impl DoubleEndedIterator<Item = (i32, i32)> + '_ {
        self.active
            .iter()
            .filter(move |e| e.category == category)
            .map(|e| (e.start, e.duration))
    }

    /// 5B6429 → A56830 对应本机界面登记的属性、剩余毫秒和可确认的本职技能。
    /// 按现有附加读取，不另存计时器。5B6520 → 5B5E00 随解除、替换或驱散撤销。
    pub fn status_changes(
        &self,
        now: i32,
    ) -> impl Iterator<Item = (&ChangeStatus, Option<i32>, Option<i32>)> {
        self.active
            .iter()
            .filter_map(move |effect| {
                let status = effect.status.as_ref()?;
                let remaining = (effect.duration != 0).then(|| {
                    effect
                        .duration
                        .saturating_sub(now.wrapping_sub(effect.start))
                });
                if remaining.is_some_and(|time| time <= 0) {
                    return None;
                }
                Some(
                    status
                        .rows
                        .iter()
                        .map(move |change| (change, remaining, status.skill)),
                )
            })
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        character::{StateRequest, state::CharacterState},
        jobs::player::PlayerCharacter,
    };
    use anyhow::Result;
    use dnf_pvf::{Archive, KeyMaterial};

    /// 按职业分别把原表含 BUFF 的技能装入角色，用站立状态的实际技能允许位交叉检查清单。
    #[test]
    fn skill_status_command_inventory() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let a = Archive::open(root.join("dnf-client/Script.pvf"), &KeyMaterial::default())?;
        let list = std::fs::read_to_string(root.join("docs/resources/status-skill-audit.tsv"))?;
        let mut total = 0;
        let mut mismatches = Vec::new();
        for (job, label) in ["鬼剑士", "格斗家", "男神枪手", "魔法师", "圣职者", "女神枪手"]
            .into_iter().enumerate()
        {
            let commands = list.lines().skip(1).map(|s| s.split('\t').collect::<Vec<_>>())
                .filter(|row| row[0] == label).collect::<Vec<_>>();
            let skills = commands.iter().map(|row| Ok([row[1].parse::<u8>()?, 1]))
                .collect::<Result<Vec<_>>>()?;
            let mut p = PlayerCharacter::load_job(&a, job as u8, [300., 230., 0.], 0, 0, 60, 0)?;
            p.install_skills(&a, &skills)?;
            p.update(0, &Default::default(), None)?;
            let available = |actor: &PlayerCharacter, id: u8| {
                actor.runtime.skills.skills[&i32::from(id)].enabled_for_state
            };
            let full = skills.iter().map(|[id, _]| available(&p, *id)).collect::<Vec<_>>();
            // 78D92A 仅在存活且低于死亡抗拒的 HP 门槛时允许发动，满血样本不能覆盖本项。
            p.runtime.hp.value = 1;
            p.update(1, &Default::default(), None)?;
            for ((row, [id, _]), normal) in commands.iter().zip(skills).zip(full) {
                let low = available(&p, id);
                if (job, id) == (0, 34) {
                    assert_eq!((normal, low), (false, true));
                }
                let enabled = normal || low;
                if enabled != (row[3] != "未实装") {
                    mismatches.push((label, id, row[2], enabled));
                }
                total += 1;
            }
        }
        assert_eq!(total, 109);
        assert!(mismatches.is_empty(), "{mismatches:?}");
        Ok(())
    }

    /// 角色与场景身份由界面调用方保证，属性行、期限与分类交给登记入口。
    #[test]
    fn skill_status_registration() {
        let mut c = CommonSkills::default();
        let mut gates = String::new();
        for has_rows in [false, true] {
            for duration in [0, 100] {
                for category in [0, 0x41] {
                    let changes = if has_rows {
                        vec![ChangeStatus {
                            kind: 1,
                            value: 7.,
                            percent: false,
                        }]
                    } else {
                        vec![]
                    };
                    c.timed_projection(1, 0, duration, changes)
                        .register_skill(category);
                    let row = c.status_changes(1).next();
                    gates.push(if row.is_some() { '1' } else { '0' });
                    assert_eq!(row.is_some(), has_rows && (duration != 0 || category != 0));
                    if let Some((change, left, source)) = row {
                        assert_eq!((change.kind, source), (1, Some(1)));
                        assert_eq!(left, (duration > 0).then_some(99));
                    }
                }
            }
        }
        if let Ok(native) = std::env::var("DNF_SKILL_ICON_GATES") {
            assert_eq!(gates, native);
        }
        assert_eq!(c.status_changes(100).count(), 0);
    }

    /// 同一编号的外来附加不能借用受体技能名，也不能随其刷新或驱散。
    #[test]
    fn skill_status_foreign_clock() {
        let mut c = CommonSkills::default();
        let change = ChangeStatus {
            kind: 1,
            value: 5.,
            percent: false,
        };
        let start = i32::MAX - 20;
        let now = |dt| start.wrapping_add(dt);
        c.timed_change(41, start, 150, change.clone());
        c.foreign_changes(0xb1, 41, now(10), 60, vec![change.clone()]);
        c.timed_change(41, now(20), 100, change.clone());
        c.active.last_mut().unwrap().dispellable = true;
        c.passive.push(change);
        c.leave_room();
        assert_eq!(c.changes().count(), 3);
        assert_eq!(
            c.status_changes(now(30))
                .map(|(_, left, source)| (left, source))
                .collect::<Vec<_>>(),
            [(Some(40), None), (Some(90), Some(41))]
        );
        c.disenchant();
        assert_eq!(c.status_changes(now(69)).count(), 1);
        assert_eq!(c.status_changes(now(70)).count(), 0);
        c.clear();
        assert_eq!(c.status_changes(now(30)).count(), 0);
    }

    /// FD63D8 的 36h 和 B1h 各只容一份。受益者本身的同号异类技能必须保留。
    #[test]
    fn skill_status_personal_categories() {
        let mut c = CommonSkills::default();
        let changes = || {
            vec![ChangeStatus {
                kind: 1,
                value: 8.,
                percent: false,
            }]
        };
        c.timed_projection(40, 0, 100, vec![]);
        c.personal_changes(0x36, 23, 1, 100, changes(), false);
        assert!(c.active(40));
        assert!(!c.active(23));
        c.personal_changes(0xb1, 41, 2, 100, changes(), true)
            .dispellable = false;
        assert!(c.active(41));
        c.personal_changes(0xb1, 41, 3, 100, changes(), false)
            .dispellable = false;
        assert!(!c.active(41));
        assert_eq!(c.changes().count(), 2);
        c.disenchant();
        assert_eq!(
            c.status_changes(4).next().map(|(_, t, id)| (t, id)),
            Some((Some(99), None))
        );
        c.personal_changes(0xb1, 41, 5, 0, changes(), true)
            .dispellable = false;
        c.tick(5000, 0, true).unwrap();
        assert_eq!(c.changes().count(), 1);
        assert_eq!(
            c.status_changes(5000).next().map(|(_, t, id)| (t, id)),
            Some((None, Some(41)))
        );
    }

    /// 78649D 与 78664C 均设置可驱散位，同类替换、单次驱散与全部驱散须共用顺序。
    #[test]
    fn skill_status_mind_flash_dispel() {
        let mut c = CommonSkills::default();
        for (start, category, kind) in [(0, 0x10, 1), (1, 0xa0, 29), (2, 0x10, 1)] {
            let change = ChangeStatus {
                kind,
                percent: false,
                value: 12.,
            };
            c.capped_skill_change(category, 1, 53, start, 100, change);
        }
        assert_eq!(c.mind_flash_count(), 1);
        assert_eq!(c.status_changes(5).count(), 2);
        assert!(c.remove_one_dispellable(&mut vec![]));
        assert_eq!(c.changes().count(), 1);
        assert_eq!(c.mind_flash_count(), 1);
        assert_eq!(c.status_changes(5).next().unwrap().1, Some(97));
        c.disenchant();
        assert_eq!(c.status_changes(5).count(), 0);
        assert_eq!(c.mind_flash_count(), 0);
    }

    /// 六职业叠加三种公共增益。受体只展示跃翔和远古记忆，不屈意志的命中判定另查活跃附加。
    #[test]
    fn skill_status_common_six_jobs() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &KeyMaterial::default(),
        )?;
        for job in 0..6 {
            let mut p = PlayerCharacter::load_job(&a, job, [300., 230., 0.], 0, 0, 60, 0)?;
            p.install_skills(&a, &[[175, 1], [176, 1], [180, 1]])?;
            for controlling in [true, false] {
                p.runtime.controlling = controlling;
                let before = p.usage.mp.value;
                let now = if controlling { 100 } else { 50000 };
                p.runtime.resources.now_ms = now;
                for (id, frame, duration) in [(175, 4, 10000), (176, 5, 20000), (180, 21, 10000)] {
                    for (state, arguments) in [
                        (CharacterState::Buff, vec![id]), (CharacterState::Standing, vec![]),
                    ] {
                        p.receive_state(&StateRequest { state, arguments, priority: 1, sent: true })?;
                    }
                    let c = &p.runtime.common_skills;
                    assert!(c.visuals().any(|v| v.icon == Some(frame)));
                    assert_eq!(c.effect_clock(id, now), Some((0, duration)));
                }
                assert_eq!(p.usage.mp.value, before);
                p.leave_room_objects(now + 10)?;
                let c = &mut p.runtime.common_skills;
                c.tick(now + 20, 0, true)?;
                let rows = c.status_changes(now + 20)
                    .map(|(v, left, source)| (v.kind, v.value, left.unwrap(), source.unwrap()))
                    .collect::<Vec<_>>();
                assert_eq!(rows, [(8, 200., 9980, 175), (1, 15., 19980, 176)]);
                for seed in 0..100 {
                    assert_eq!(c.resist(seed), crate::random::room_random(seed, 0x53a8c8a, 10000) < 1000);
                }
                if controlling {
                    c.tick(now + 10000, 0, false)?;
                    assert!(!c.active(175) && c.active(176) && !c.active(180));
                    assert_eq!(c.status_changes(now + 10000).count(), 1);
                }
                c.disenchant();
                assert!(!c.active(175) && !c.active(176) && !c.active(180));
                assert!(!(0..100).any(|seed| c.resist(seed)));
                c.clear();
            }
        }
        Ok(())
    }

    /// 用真实 PVF 从状态十四进入和退出，分别检查本机、接收端、跨房及解除。
    #[test]
    fn skill_status_cast() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &KeyMaterial::default(),
        )?;
        let cases: &[(u8, u8, &[i32])] = &[
            (0, 175, &[8]),
            (0, 176, &[1]),
            (0, 180, &[]),
            (0, 3, &[]),
            (0, 38, &[4, 15]),
            (0, 40, &[]),
            (1, 20, &[]),
            (1, 37, &[10, 0, 30]),
            (1, 39, &[15, 33]),
            (1, 91, &[]),
            (1, 43, &[]),
            (2, 33, &[]),
            (5, 37, &[]),
            (3, 2, &[12]),
            (3, 29, &[]),
            (3, 30, &[5, 32, 3]),
            (3, 37, &[]),
            (3, 40, &[]),
        ];
        for &(job, id, expected) in cases {
            let skill = i32::from(id);
            let mut p = PlayerCharacter::load_job(&a, job, [300., 230., 0.], 0, 0, 60, 0)?;
            p.install_skills(&a, &[[id, 1]])?;
            for controlling in [true, false] {
                p.runtime.controlling = controlling;
                p.runtime.resources.now_ms = 100;
                let arguments = if (job, id) == (3, 30) {
                    vec![skill, 1]
                } else {
                    vec![skill]
                };
                p.receive_state(&StateRequest {
                    state: CharacterState::Buff,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
                assert_eq!(p.runtime.common_skills.status_changes(100).count(), 0);
                p.runtime.resources.now_ms = 200;
                p.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
                assert!(p.runtime.common_skills.active(skill), "job={job} id={id}");
                p.leave_room_objects(210)?;
                let c = &mut p.runtime.common_skills;
                let rows = c
                    .status_changes(210)
                    .map(|(change, left, source)| {
                        assert_eq!(source, Some(skill));
                        assert_eq!(left, Some(c.effect_clock(skill, 210).unwrap().1 - 10));
                        change.kind
                    })
                    .collect::<Vec<_>>();
                assert_eq!(rows, expected, "job={job} id={id}");
                c.tick(211, 0, true)?;
                assert_eq!(c.status_changes(211).count(), expected.len());
                c.disenchant();
                assert_eq!(c.status_changes(210).count(), 0);
                c.clear();
            }
        }
        Ok(())
    }
}
