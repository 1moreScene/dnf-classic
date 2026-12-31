//! 915668..915D6C。任务按原索引查表，前置、互斥、目标和奖励各自保留。
use crate::{
    Archive, appearance::numbered_paths, character::TextValue, equipment::ExpertJob,
    reader::Reader, script::TokenKind,
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
mod definition;
mod episode;
pub use episode::Episode;
pub use definition::*;

/// 4115A7..411611 选角完成位使用 QuestCompletionGroup 的十个分组，组七单独从 20480 起算。
pub fn completion_mapping(archive: &Archive) -> Result<BTreeMap<u16, (u8, usize)>> {
    let mut r = Reader::new(&archive.read("quest/questmappingtable.tbl")?)?;
    ensure!(
        r.tag()? == "[quest mapping table]",
        "missing quest mapping table"
    );
    let mut map = BTreeMap::new();
    let mut used = BTreeSet::new();
    while r.more() && r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
        let id = u16::try_from(r.integer()?)?;
        ensure!(
            id != u16::MAX && r.string()? == "->",
            "invalid quest mapping"
        );
        let index = usize::try_from(r.integer()?)?;
        let (group, base) = [0, 512, 1024, 1536, 2048, 2560, 3072, 20480, 3584, 4096]
            .into_iter()
            .enumerate()
            .find(|&(_, base)| (base..base + 512).contains(&index))
            .context("quest bit outside group")?;
        ensure!(
            used.insert(index) && map.insert(id, (group as u8, index - base)).is_none(),
            "duplicate quest mapping"
        );
    }
    ensure!(
        !map.is_empty() && (!r.more() || r.tag()? == "[/quest mapping table]") && !r.more(),
        "invalid quest mapping table end"
    );
    Ok(map)
}

#[derive(Debug)]
pub struct Quest {
    pub id: u16,
    pub name: TextValue,
    pub depend: TextValue,
    pub condition: TextValue,
    pub solve: TextValue,
    pub npc: u32,
    pub complete: u32,
    pub levels: [u8; 2],
    pub definition: QuestDefinition,
    pub objective: Objective,
    pub profession: Option<u8>,
    reward: BasicReward,
}
mod objective;
pub use objective::*;

/// 定长单元由读取器校验类型，列表只接受同名闭标签。
fn list<T: TryFrom<i32>>(r: &mut Reader, tag: &str) -> Result<Vec<T>> {
    let mut values = Vec::new();
    while r.peek().is_some_and(|t| t.kind != TokenKind::Tag) {
        values.push(
            T::try_from(r.integer()?)
                .ok()
                .context("invalid quest value")?,
        );
    }
    ensure!(r.tag()? == tag.replacen("[", "[/", 1), "mismatched {tag}");
    Ok(values)
}
#[derive(Default)]
struct Parameters {
    difficulty: BTreeMap<String, u32>,
    exp: Vec<u32>,
    gold: Vec<u32>,
    green: u32,
    grey: u32,
    bal_kun: u32,
}
impl Parameters {
    /// questparameter.etc 的两张表直接用等级作下标。
    fn load(a: &Archive) -> Result<Self> {
        let mut r = Reader::new(&a.read("quest/questparameter.etc")?)?;
        let mut p = Self::default();
        loop {
            let tag = r.tag()?;
            match tag.as_str() {
                "[difficulty]" => {
                    while r.peek().is_some_and(|t| t.kind == TokenKind::Quoted) {
                        let k = r.string()?;
                        p.difficulty.insert(k, r.integer()?.try_into()?);
                    }
                    ensure!(r.tag()? == "[/difficulty]", "invalid difficulty");
                }
                "[green level penalty]" => p.green = r.integer()?.try_into()?,
                "[grey level penalty]" => p.grey = r.integer()?.try_into()?,
                "[bal kun penalty]" => p.bal_kun = r.integer()?.try_into()?,
                "[exp reward table]" | "[gold reward table]" => {
                    let target = if tag == "[exp reward table]" {
                        &mut p.exp
                    } else {
                        &mut p.gold
                    };
                    while r.peek().is_some_and(|t| t.kind != TokenKind::Tag) {
                        target.push(r.integer()?.try_into()?);
                    }
                }
                "[quest parameter end]" => break,
                _ => bail!("unknown quest parameter {tag}"),
            }
        }
        ensure!(!r.more(), "trailing quest parameters");
        Ok(p)
    }
}

/// 频道和客户端都从角色当前快照提取任务条件，不以客户端提交值代替。
#[derive(Clone, Copy, Default, Debug)]
pub struct QuestCharacter {
    pub level: u8,
    pub job: u8,
    pub growth: u8,
    pub expert: u8,
    pub pvp_grade: u8,
    pub creature: Option<(i32, u8)>,
}
#[derive(Debug)]
struct BasicReward {
    gold: u32,
    exp: u32,
    weight: u32,
    multiple: u32,
    green: u32,
    grey: u32,
}
impl Quest {
    /// 915798 的种类与等级条件同时作用于出战宠物，背包中的其他实例不能替代。
    pub fn creature_matches(&self, pet: Option<(i32, u8)>) -> bool {
        let q = &self.definition;
        q.creature_kind
            .is_none_or(|kind| pet.is_some_and(|p| p.0 == kind))
            && q.creature_level
                .is_none_or(|level| pet.is_some_and(|p| i32::from(p.1) >= level))
    }
    /// 逐项校验运行时所需字段。未接通的外部条件或奖励不开放领取，避免创建无法交付的任务。
    pub fn catalog(a: &Archive) -> Result<BTreeMap<u16, Self>> {
        let params = Parameters::load(a)?;
        let mut result = BTreeMap::new();
        for (id, q) in QuestDefinition::catalog(a)? {
            if let Some(row) =
                Self::from_definition(q, &params).with_context(|| format!("quest {id}"))?
            {
                result.insert(id, row);
            }
        }
        Ok(result)
    }

    /// EXJ 清理表仅用于副职业一致性检查，不决定通用目录的范围。
    pub fn professions(a: &Archive) -> Result<BTreeMap<u16, Self>> {
        let mut catalog = Self::catalog(a)?;
        let mut result = BTreeMap::new();
        for (job, exj) in ExpertJob::load_all(a)? {
            for id in exj.quests {
                let id = id.try_into()?;
                let q = catalog.remove(&id).context("missing profession quest")?;
                ensure!(
                    q.definition.job_change == Some(20)
                        && q.profession.is_none_or(|n| u32::from(n) == job),
                    "EXJ quest mismatch"
                );
                result.insert(id, q);
            }
        }
        Ok(result)
    }
    /// 从声明构造有正文、目标和可结算奖励的委托。禁止空收集直接交付。
    fn from_definition(mut q: QuestDefinition, params: &Parameters) -> Result<Option<Self>> {
        let objective = Objective::read(&q)?;
        let (Some([lo, hi]), Some(npc), Some(name), Some(depend), Some(condition), Some(solve)) = (
            q.levels,
            q.npc,
            q.name.take(),
            q.depend.take(),
            q.condition.take(),
            q.solve.take(),
        ) else {
            return Ok(None);
        };
        if q.event == Some(true)
            || q.account == Some(true)
            || q.character == Some(true)
            || q.only_payed_account == Some(true)
            || q.account_var.is_some()
            || q.mail_time.is_some_and(|t| t != 1)
            || q.exposed == Some(false)
            || !matches!(
                q.reward_type,
                RewardType::Item
                    | RewardType::HellChallenge
                    | RewardType::CreatureEvolution
                    | RewardType::ExpertJob
                    | RewardType::GrowType
                    | RewardType::AwakeningType
            )
            || matches!(&objective,Objective::Seeking(items) if items.is_empty())
            || !matches!(
                objective,
                Objective::Seeking(_)
                    | Objective::Meet(_)
                    | Objective::PvpRank(_)
                    | Objective::ClearMap { .. }
                    | Objective::Hunt(_)
                    | Objective::ConditionUnderClear {
                        condition: ClearCondition::Seconds(_)
                            | ClearCondition::NoRevival
                            | ClearCondition::Hits(_)
                            | ClearCondition::Technique(_)
                            | ClearCondition::Style(_)
                            | ClearCondition::Rank(_)
                            | ClearCondition::Party(_)
                            | ClearCondition::Clear,
                        ..
                    }
            )
        {
            return Ok(None);
        }
        // 建筑破坏经过 0x10/0x20/0x40 触发，不得当成怪物死亡。
        if matches!(&objective,Objective::Hunt(rows) if rows.iter().any(|t| !matches!(t.enemy_type,1..=3)))
        {
            return Ok(None);
        }
        let complete = match q.complete {
            None | Some(-1) => npc,
            Some(n) => n,
        };
        let profession = if q.reward_type == RewardType::ExpertJob {
            Some(q.reward_data[0].try_into()?)
        } else {
            None
        };
        let index = usize::try_from(lo)?;
        let weight = match &q.difficulty {
            // CalculateQuestBasicReward 遍历难度表，未命中时保留初始百分比。
            Some(key) => params.difficulty.get(key).copied().unwrap_or(100),
            None => 100,
        };
        let reward = BasicReward {
            exp: *params.exp.get(index).context("quest exp")?,
            gold: *params.gold.get(index).context("quest gold")?,
            weight,
            multiple: q.gold_multiple.unwrap_or(100),
            green: params.green,
            grey: params.grey,
        };
        Ok(Some(Self {
            id: q.id,
            npc: npc.try_into()?,
            complete: complete.try_into()?,
            name,
            depend,
            condition,
            solve,
            profession,
            levels: [lo.try_into()?, hi.try_into()?],
            definition: q,
            objective,
            reward,
        }))
    }

    /// 旧职业元组与目标表取并集。已转职角色回查本分支前置时使用转职前的身份。
    pub fn matches_character(&self, c: QuestCharacter) -> bool {
        let q = &self.definition;
        // 旧职业元组和目标表共用不限转职、觉醒的标记。
        const ANY: i32 = -1;
        let matches = |job: Option<u8>, grow: i32, awakening: i32| {
            job.is_none_or(|job| job == c.job)
                && (grow == ANY || grow == i32::from(c.growth & 15))
                && (awakening == ANY || awakening == i32::from((c.growth >> 4) & 7))
        };
        let legacy = (q.targets.is_empty() || q.job.is_some() || q.grow.is_some_and(|g| g != ANY))
            && matches(q.job, q.grow.unwrap_or(ANY), q.awakening.unwrap_or(ANY));
        legacy || q.targets.iter().any(|t| matches(t.job, t.grow, t.awakening))
    }
    /// 对照转职任务的目标职业和实际奖励。CHR 里保留的成长列本身不能证明开放。
    pub fn grants_growth(&self, job: u8, growth: u8) -> bool {
        growth != 0
            && self.definition.reward_type == RewardType::GrowType
            && self.definition.reward_data.first() == Some(&i32::from(growth))
            && self.matches_character(QuestCharacter { job, ..Default::default() })
    }
    /// 前置组内全部满足，组间任选。普通接取只传入已完成记录的查询。
    pub fn prerequisites_met(&self, satisfied: impl Fn(u16) -> bool) -> bool {
        let groups = &self.definition.prerequisites;
        groups.is_empty() || groups.iter().any(|group| group.iter().copied().all(&satisfied))
    }
    /// QuestAvailable 与样例的分组逻辑，职业、进度、前置和互斥同时生效。
    pub fn available(
        &self,
        c: QuestCharacter,
        done: &BTreeSet<u16>,
        active: impl Fn(u16) -> bool,
    ) -> bool {
        let q = &self.definition;
        (self.levels[0]..=self.levels[1]).contains(&c.level)
            && self.creature_matches(c.creature)
            && (q.job_change != Some(20) || c.expert == 0)
            && (q.job_change != Some(1) || c.growth & 15 == 0)
            && (q.job_change != Some(2) || (c.growth & 15 != 0 && c.growth >> 4 == 0))
            && self.matches_character(c)
            && q.pvp_rank.is_none_or(|p| i32::from(c.pvp_grade) >= p)
            && (q.grade == Some(Grade::NormalyRepeat) || !done.contains(&self.id))
            && self.prerequisites_met(|k| done.contains(&k))
            && !q.collision.iter().any(|k| done.contains(k) || active(*k))
    }
    /// 5522E0 → 5524A0 的分类优先级与 Quest_tag 图集下标。
    pub fn tag_frame(&self) -> i32 {
        match (
            self.definition.event,
            self.definition.job_change,
            self.definition.grade,
        ) {
            (Some(true), _, _) => 9,
            (_, Some(1), _) => 4,
            (_, Some(10), _) => 8,
            (_, _, Some(Grade::Daily)) => 11,
            (_, _, Some(Grade::Epic)) => 0,
            (_, _, Some(Grade::Achievement)) => 7,
            (_, _, Some(Grade::NormalyRepeat)) => 2,
            _ => 1,
        }
    }
    /// QuestRewardsForCharacter 以完成记录选择替代组，零号为金币标记。
    pub fn items(&self, done: &BTreeSet<u16>) -> Vec<[u32; 2]> {
        if self.definition.reward_type != RewardType::Item {
            return Vec::new();
        }
        if let Some(group) = &self.definition.collision_reward
            && !group.quests.is_empty()
            && if group.any {
                group.quests.iter().any(|k| done.contains(k))
            } else {
                group.quests.iter().all(|k| done.contains(k))
            }
        {
            return group.items.clone();
        }
        self.definition
            .reward_data
            .chunks_exact(2)
            .map(|pair| [pair[0] as u32, pair[1] as u32])
            .collect()
    }
    /// CalculateQuestBasicReward 先对经验乘难度，对金币先乘等级惩罚，逐步整除。重复任务不发经验。
    pub fn basic_reward(&self, level: u8, items: &[[u32; 2]]) -> Result<(u32, u32)> {
        let r = &self.reward;
        let penalty = u64::from(match level.saturating_sub(self.levels[0]) {
            0..=6 => 100,
            7..=11 => r.green,
            _ => r.grey,
        });
        let exp = if self.definition.grade == Some(Grade::NormalyRepeat) {
            0
        } else {
            (u64::from(r.exp) * u64::from(r.weight) / 100)
                .checked_mul(penalty)
                .context("quest exp overflow")?
                / 100
        };
        let money = if items.iter().any(|v| v[0] == 0) {
            (u64::from(r.gold) * penalty / 100)
                .checked_mul(u64::from(r.multiple))
                .context("quest gold overflow")?
                / 100
        } else {
            0
        };
        Ok((exp.try_into()?, money.try_into()?))
    }
}
