//! 915199..91668C 的 QST 声明。保留未声明、空段和有序多段之间的差异。
use super::{Archive, Reader, TextValue, TokenKind, list, numbered_paths};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Grade {
    NormalyRepeat,
    CommonUnique,
    Epic,
    Achievement,
    Daily,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum QuestType {
    Seeking,
    ConditionUnderClear,
    HuntMonster,
    ClearMap,
    MeetNpc,
    PvpRank,
    HuntEnemy,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum RewardType {
    #[default]
    Item,
    GrowType,
    AwakeningType,
    HellChallenge,
    CreatureEvolution = 10,
    ExpertJob = 20,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetCharacter {
    pub job: Option<u8>,
    pub grow: i32,
    pub awakening: i32,
}
#[derive(Debug, Default)]
pub struct CollisionReward {
    pub quests: Vec<u16>,
    pub any: bool,
    pub items: Vec<[u32; 2]>,
}
#[derive(Debug, Default)]
pub struct QuestDefinition {
    pub id: u16,
    pub grade: Option<Grade>,
    pub kind: Option<QuestType>,
    pub subtype: Option<i32>,
    pub name: Option<TextValue>,
    pub depend: Option<TextValue>,
    pub condition: Option<TextValue>,
    pub first_condition: Option<TextValue>,
    pub solve: Option<TextValue>,
    pub substitutions: Vec<TextValue>,
    pub npc: Option<i32>,
    pub complete: Option<i32>,
    pub delete_npc: Option<i32>,
    pub exposed: Option<bool>,
    pub first_exposed: Option<bool>,
    pub event: Option<bool>,
    pub job_change: Option<i32>,
    pub grow_number: Option<i32>,
    pub job: Option<u8>,
    pub grow: Option<i32>,
    pub awakening: Option<i32>,
    pub targets: Vec<TargetCharacter>,
    pub levels: Option<[i32; 2]>,
    pub pvp_rank: Option<i32>,
    pub creature_kind: Option<i32>,
    pub creature_level: Option<i32>,
    pub prerequisites: Vec<Vec<u16>>,
    pub collision: Vec<u16>,
    pub relation: Option<i32>,
    pub effect_after_clear: Option<bool>,
    pub cant_giveup: Option<bool>,
    pub searching_information: Option<bool>,
    pub appear_map: Option<[i32; 4]>,
    pub clear_items: Vec<[i32; 6]>,
    pub monster_items: Vec<[i32; 7]>,
    pub enemy_items: Vec<[i32; 8]>,
    pub acceptance: Vec<[u32; 2]>,
    pub data: Vec<i32>,
    pub first_data: Option<Vec<i32>>,
    pub reward_type: RewardType,
    pub reward_data: Vec<i32>,
    pub choices: Vec<[u32; 2]>,
    pub collision_reward: Option<CollisionReward>,
    pub difficulty: Option<String>,
    pub gold_multiple: Option<u32>,
    pub dialogs: Vec<([i32; 7], TextValue)>,
    pub mail_time: Option<i32>,
    pub mail_title: Option<TextValue>,
    pub mail_sender: Option<TextValue>,
    pub mail_contents: Option<TextValue>,
    pub mail_enclose: Vec<[u32; 2]>,
    pub account: Option<bool>,
    pub character: Option<bool>,
    pub only_payed_account: Option<bool>,
    pub account_var: Option<[String; 2]>,
}

/// 复用职业编号表，[all] 保留为无职业限制。
fn job(r: &mut Reader) -> Result<Option<u8>> {
    let tag = r.string()?;
    if tag == "[all]" {
        return Ok(None);
    }
    let index = crate::equipment::JOBS
        .iter()
        .position(|&t| t == tag)
        .with_context(|| format!("unknown quest job {tag}"))?;
    Ok(Some(index.try_into()?))
}
/// 仅接受原表两种标记，避免截断整数。
fn flag(r: &mut Reader) -> Result<Option<bool>> {
    match r.integer()? {
        0 => Ok(Some(false)),
        1 => Ok(Some(true)),
        v => bail!("invalid quest flag {v}"),
    }
}
/// 校验奖励、掉落和物品行的长度，空段允许零行。
fn rows<T: Copy + TryFrom<i32>, const N: usize>(r: &mut Reader, tag: &str) -> Result<Vec<[T; N]>> {
    let nums = list::<T>(r, tag)?;
    let (rows, tail) = nums.as_chunks::<N>();
    ensure!(tail.is_empty(), "truncated {tag}");
    Ok(rows.to_vec())
}
/// 915F49 按 -1 分隔任务表与逻辑运算符，后半段为替代奖励。
fn collision_reward(r: &mut Reader, tag: &str) -> Result<CollisionReward> {
    let mut group = CollisionReward::default();
    if r.peek().is_some_and(|t| t.kind != TokenKind::Tag) {
        loop {
            let v = r.integer()?;
            if v == -1 {
                break;
            }
            group.quests.push(v.try_into()?);
        }
        group.any = match r.string()?.as_str() {
            "[and]" => false,
            "[or]" => true,
            t => bail!("invalid collision operator {t}"),
        };
    }
    group.items = rows(r, tag)?;
    Ok(group)
}
impl QuestDefinition {
    /// 严格使用 quest.lst 的编号与路径，不能由归档内的样例、废弃文件创建任务。
    pub fn catalog(a: &Archive) -> Result<BTreeMap<u16, Self>> {
        let paths = numbered_paths(&a.read("quest/quest.lst")?)?;
        paths
            .into_iter()
            .map(|(id, path)| {
                let id = id.try_into()?;
                ensure!(id != u16::MAX, "reserved quest id");
                let q = Self::parse(id, &a.read(&format!("quest/{path}"))?)
                    .with_context(|| format!("quest {id} {path}"))?;
                Ok((id, q))
            })
            .collect()
    }
    /// 按顺序读入原始字段。保留独立的前置组、对白和首次条件。
    pub fn parse(id: u16, raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut q = Self {
            id,
            ..Default::default()
        };
        let mut seen = BTreeSet::new();
        while r.more() {
            let tag = r.exact_tag()?;
            ensure!(
                matches!(tag.as_str(), "[pre required quest]" | "[dialog]")
                    || seen.insert(tag.clone()),
                "duplicate QST tag {tag}"
            );
            match tag.as_str() {
                "[grade]" => {
                    q.grade = Some(match r.string()?.as_str() {
                        "[normaly repeat]" => Grade::NormalyRepeat,
                        "[common unique]" => Grade::CommonUnique,
                        "[epic]" => Grade::Epic,
                        "[achievement]" => Grade::Achievement,
                        "[daily]" => Grade::Daily,
                        other => bail!("invalid quest grade {other}"),
                    })
                }
                "[type]" => {
                    q.kind = Some(match r.string()?.as_str() {
                        "[seeking]" => QuestType::Seeking,
                        "[condition under clear]" => QuestType::ConditionUnderClear,
                        "[hunt monster]" => QuestType::HuntMonster,
                        "[clear map]" => QuestType::ClearMap,
                        "[meet npc]" => QuestType::MeetNpc,
                        "[pvp rank]" => QuestType::PvpRank,
                        "[hunt enemy]" => QuestType::HuntEnemy,
                        other => bail!("invalid quest type {other}"),
                    })
                }
                "[reward type]" => {
                    q.reward_type = match r.string()?.as_str() {
                        "[item]" => RewardType::Item,
                        "[grow type]" => RewardType::GrowType,
                        "[awakening type]" => RewardType::AwakeningType,
                        "[hell challenge]" => RewardType::HellChallenge,
                        "[creature evolution]" => RewardType::CreatureEvolution,
                        "[expert job]" => RewardType::ExpertJob,
                        other => bail!("invalid reward type {other}"),
                    }
                }
                "[name]" => q.name = Some(r.text()?),
                "[depend message]" => q.depend = Some(r.text()?),
                "[condition message]" => q.condition = Some(r.text()?),
                "[first condition message]" => q.first_condition = Some(r.text()?),
                "[solve message]" => q.solve = Some(r.text()?),
                "[substitutive names]" => {
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        q.substitutions.push(r.text()?);
                    }
                    ensure!(
                        r.exact_tag()? == "[/substitutive names]",
                        "invalid name list"
                    );
                }
                "[npc index]" => q.npc = Some(r.integer()?),
                "[complete npc index]" => q.complete = Some(r.integer()?),
                "[delete npc index]" => q.delete_npc = Some(r.integer()?),
                "[exposed by npc]" => q.exposed = flag(&mut r)?,
                "[first exposed by npc]" => q.first_exposed = flag(&mut r)?,
                "[event]" => q.event = flag(&mut r)?,
                "[job change quest]" => q.job_change = Some(r.integer()?),
                "[grow number]" => q.grow_number = Some(r.integer()?),
                "[job]" => q.job = job(&mut r)?,
                "[grow type]" => q.grow = Some(r.integer()?),
                "[awakening type]" => q.awakening = Some(r.integer()?),
                "[target character]" => {
                    while r.peek().is_some_and(|t| t.kind == TokenKind::Quoted) {
                        q.targets.push(TargetCharacter {
                            job: job(&mut r)?,
                            grow: r.integer()?,
                            awakening: r.integer()?,
                        });
                    }
                    ensure!(
                        r.exact_tag()? == "[/target character]" && !q.targets.is_empty(),
                        "invalid target character"
                    );
                }
                "[level]" => q.levels = Some(r.integers()?),
                "[PVP RANK]" => q.pvp_rank = Some(r.integer()?),
                "[creature kind]" => q.creature_kind = Some(r.integer()?),
                "[creature level]" => q.creature_level = Some(r.integer()?),
                "[pre required quest]" => q.prerequisites.push(list(&mut r, &tag)?),
                "[collision quest]" => q.collision = list(&mut r, &tag)?,
                "[relation quest]" => q.relation = Some(r.integer()?),
                "[effect after clear quest]" => q.effect_after_clear = flag(&mut r)?,
                "[cant giveup]" => q.cant_giveup = flag(&mut r)?,
                "[searching information]" => q.searching_information = flag(&mut r)?,
                "[appear map]" => q.appear_map = Some(r.integers()?),
                "[clear reward item]" => q.clear_items = rows(&mut r, &tag)?,
                "[monster reward item]" => q.monster_items = rows(&mut r, &tag)?,
                "[enemy reward item]" => q.enemy_items = rows(&mut r, &tag)?,
                "[depend give item]" => q.acceptance = rows(&mut r, &tag)?,
                "[sub type]" => q.subtype = Some(r.integer()?),
                "[int data]" => q.data = list(&mut r, &tag)?,
                "[first int data]" => q.first_data = Some(list(&mut r, &tag)?),
                "[reward int data]" => q.reward_data = list(&mut r, &tag)?,
                "[reward selection int data]" => q.choices = rows(&mut r, &tag)?,
                "[collision reward int data]" => {
                    q.collision_reward = Some(collision_reward(&mut r, &tag)?)
                }
                "[difficulty]" => q.difficulty = Some(r.string()?),
                "[gold multiple]" => q.gold_multiple = Some(r.integer()?.try_into()?),
                "[dialog]" => {
                    q.dialogs.push((r.integers()?, r.text()?));
                    ensure!(r.exact_tag()? == "[/dialog]", "invalid dialog");
                }
                "[mail time]" => q.mail_time = Some(r.integer()?),
                "[mail title]" => q.mail_title = Some(r.text()?),
                "[mail sender]" => q.mail_sender = Some(r.text()?),
                "[mail contents]" => q.mail_contents = Some(r.text()?),
                "[mail enclose]" => {
                    // 916364..91639F 持续读取整数直到失败，允许正文恰好在最后一对整数结束。
                    while r.peek().is_some_and(|t| t.kind == TokenKind::Atom) {
                        let [key, count] = r.integers()?;
                        q.mail_enclose.push([key.try_into()?, count.try_into()?]);
                    }
                    if r.more() {
                        ensure!(
                            r.exact_tag()? == "[/mail enclose]",
                            "invalid mail enclosure"
                        );
                    }
                }
                "[account quest]" => q.account = flag(&mut r)?,
                "[character quest]" => q.character = flag(&mut r)?,
                "[only payed account]" => q.only_payed_account = flag(&mut r)?,
                "[required account var]" => {
                    let key = r.string()?;
                    let value = if r.peek().is_some_and(|t| t.kind == TokenKind::Quoted) {
                        r.string()?
                    } else {
                        r.integer()?.to_string()
                    };
                    q.account_var = Some([key, value]);
                }
                _ => bail!("unknown QST tag {tag}"),
            }
        }
        ensure!(
            q.grade.is_some()
                && q.kind.is_some()
                && q.npc.is_some()
                && seen.contains("[int data]")
                && seen.contains("[reward int data]"),
            "incomplete QST"
        );
        ensure!(
            match q.reward_type {
                RewardType::Item => q.reward_data.len().is_multiple_of(2),
                _ => q.reward_data.len() == 1,
            },
            "invalid reward data"
        );
        ensure!(
            q.reward_data.iter().all(|&v| v >= 0),
            "negative quest reward"
        );
        Ok(q)
    }
}
