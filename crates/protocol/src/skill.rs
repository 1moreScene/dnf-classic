//! Citris 2009 单技能树通知 19 和换位命令 30。命令响应与同号首房通知按帧类型区分。
use crate::{Client, Reader};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub const SKILL_INFO: u16 = 19;
/// 4EF0DC 的频道命令，独立于同号的决斗场通知和对等 0x19。
pub const USE_SKILL: u16 = 0x29;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseSkill {
    pub skill: u8,
    pub cool_time: u16,
    pub random: u16,
}

impl UseSkill {
    /// 4EF0E9..4EF138 写技能编号、冷却低字和 BD3C60 的返回值。
    pub fn body(self) -> Vec<u8> {
        let mut body = vec![self.skill];
        body.extend(self.cool_time.to_le_bytes());
        body.extend(self.random.to_le_bytes());
        body
    }

    /// 只读取频道正文和原分组填充，不用低十六位重算技能实例的计时器。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let result = Self {
            skill: r.u8()?,
            cool_time: r.u16()?,
            random: r.u16()?,
        };
        ensure!(result.random <= 0x7fff, "invalid skill random");
        r.padding()?;
        Ok(result)
    }
}

pub const BUY_SKILL: u16 = 31;
pub const LETHE_RESET_SKILL: u16 = 223;
pub const LETHE_NOTICE: u16 = 194;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Learned {
    pub sp: u16,
    pub slot: u8,
    pub id: u8,
    pub level: u8,
}

impl Learned {
    /// 415BA9..415BCD 将同一次学习同步到技能栏、SP 与本机角色详情。
    pub fn install(self, data: &mut crate::player::PlayerData) -> Result<()> {
        // 公会学习回应的 0xff 不是技能栏位置，实际栏位由 GUILD_INFO 同步。
        if self.slot == u8::MAX && is_guild_skill(self.id) {
            return Ok(());
        }
        let info = data.skill_info.as_mut().context("missing skill info")?;
        ensure!(
            self.sp <= info.sp && usize::from(self.slot) < SKILL_SLOT_COUNT,
            "invalid skill result"
        );
        if let Some(old) = info.skills.iter_mut().find(|v| v[1] == self.id) {
            ensure!(
                old[0] == self.slot && old[2].checked_add(1) == Some(self.level),
                "skill changed"
            );
            old[2] = self.level;
        } else {
            ensure!(
                self.level == 1 && !info.skills.iter().any(|v| v[0] == self.slot),
                "occupied skill slot"
            );
            info.skills.push([self.slot, self.id, self.level]);
        }
        info.sp = self.sp;
        if let Some(progress) = &mut data.progress {
            progress.skill_points = self.sp;
        }
        if let Some(local) = data
            .details
            .iter_mut()
            .find(|row| Some(row.actor_id) == data.actor_id)
        {
            if let Some(old) = local.skills.iter_mut().find(|v| v[0] == self.id) {
                old[1] = self.level;
            } else {
                local.skills.push([self.id, self.level]);
            }
        }
        Ok(())
    }
}
impl Client {
    /// 9A2920 发送当前单技能树，确认前先接收技能表与人物资料。
    pub fn reset_by_lethe(&mut self) -> Result<Result<(), u8>> {
        self.send(LETHE_RESET_SKILL, &[1])?;
        match self.wait(1, LETHE_RESET_SKILL)?.body.as_slice() {
            [1] => Ok(Ok(())),
            [0, e] => Ok(Err(*e)),
            _ => anyhow::bail!("invalid lethe response"),
        }
    }

    /// 5621EC 只发技能编号，Citris 单技能树不传树号。
    pub fn buy_skill(&mut self, id: u8) -> Result<Result<Learned, u8>> {
        self.send(BUY_SKILL, &[id])?;
        let response = self.wait(1, BUY_SKILL)?;
        if matches!(response.body.as_slice(), [1, _, _, u8::MAX, key, _] if is_guild_skill(*key)) {
            self.wait(0,crate::guild::GUILD_INFO)?;
        }
        match response.body.as_slice() {
            [1, lo, hi, slot, key, level] if *key == id => {
                let learned = Learned {
                    sp: u16::from_le_bytes([*lo, *hi]),
                    slot: *slot,
                    id,
                    level: *level,
                };
                // 网络线程用自己的角色快照确认进图和领主击杀，不能只更新界面副本。
                learned.install(&mut self.player_data)?;
                Ok(Ok(learned))
            }
            [0, code] => Ok(Err(*code)),
            _ => anyhow::bail!("invalid skill result"),
        }
    }
}

pub const CHANGE_SKILLSLOT: u16 = 30;
/// 公会技能编号和公会栏位是两个独立区间，学习响应的 0xff 不参与栏位换算。
pub const GUILD_SKILL_FIRST: u8 = 200;
pub const GUILD_SKILL_LAST: u8 = 211;
/// 415C50..415C78 遍历 FB59F4 的全部十二个编号，与 FB59C4 的保留槽逐项配对。
pub const GUILD_SKILL_COUNT: usize = (GUILD_SKILL_LAST - GUILD_SKILL_FIRST + 1) as usize;
pub const GUILD_SLOT_FIRST: u8 = 204;
const GUILD_SLOT_LAST: u8 = GUILD_SLOT_FIRST + (GUILD_SKILL_LAST - GUILD_SKILL_FIRST);

/// 同一编号检查用于学习、入会、退会和角色详情。
pub const fn is_guild_skill(id: u8) -> bool {
    matches!(id, GUILD_SKILL_FIRST..=GUILD_SKILL_LAST)
}

/// 仅将有效公会技能映射到保留栏位，拒绝普通技能及扩展快捷键。
pub fn guild_skill_slot(id: u8) -> Option<u8> {
    is_guild_skill(id).then(|| GUILD_SLOT_FIRST + (id - GUILD_SKILL_FIRST))
}

pub const SKILL_SLOT_COUNT: usize = 222;
pub const QUICK_SLOTS: [u8; 12] = [0, 1, 2, 3, 4, 5, 216, 217, 218, 219, 220, 221];

/// 56AFF5..56B001 排除公会技能保留区。槽号不是技能编号。
pub fn movable_slot(slot: u8) -> bool {
    usize::from(slot) < SKILL_SLOT_COUNT && !(GUILD_SLOT_FIRST..=GUILD_SLOT_LAST).contains(&slot)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillInfo {
    pub sp: u16,
    /// 428B5F..428BC1 依次读取槽号、技能号、等级。
    pub skills: Vec<[u8; 3]>,
    pub bonus_sp: Vec<(u8, u16)>,
}

impl SkillInfo {
    /// 限定管理器表长，同一槽不能安装两份技能。
    pub fn validate(&self) -> Result<()> {
        let mut occupied = [false; SKILL_SLOT_COUNT];
        let mut learned = [false; 256];
        for &[slot, id, level] in &self.skills {
            let entry = occupied
                .get_mut(slot as usize)
                .context("invalid skill slot")?;
            ensure!(
                !*entry && !learned[id as usize] && level > 0,
                "invalid learned skill slot"
            );
            *entry = true;
            learned[id as usize] = true;
        }
        Ok(())
    }

    /// 参考服 AdaptCitrisSkillInfo 只保留第一棵树，附加 SP 项有独立计数。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let mut info = Self {
            sp: reader.u16()?,
            ..Default::default()
        };
        for _ in 0..reader.u8()? {
            info.skills.push(reader.take(3)?.try_into()?);
        }
        for _ in 0..reader.u8()? {
            info.bonus_sp.push((reader.u8()?, reader.u16()?));
        }
        reader.finish()?;
        info.validate()?;
        Ok(info)
    }

    /// 原 428A3C 单树正文，未携带副树或技能树序号。
    pub fn body(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut body = self.sp.to_le_bytes().to_vec();
        body.push(self.skills.len().try_into()?);
        body.extend_from_slice(self.skills.as_flattened());
        body.push(self.bonus_sp.len().try_into()?);
        for &(id, points) in &self.bonus_sp {
            body.push(id);
            body.extend_from_slice(&points.to_le_bytes());
        }
        Ok(body)
    }

    /// 56AB70 只交换引用，允许其中一端为空。
    pub fn swap(&mut self, [from, to]: [u8; 2]) {
        for [slot, _, _] in &mut self.skills {
            if *slot == from {
                *slot = to;
            } else if *slot == to {
                *slot = from;
            }
        }
        // 和持久化快照保持同一槽序，后续成长可以直接比较整份通知。
        self.skills.sort_by_key(|row| row[0]);
    }
}

impl Client {
    /// 56B080 仍用两条命令 30。逐条确认，失败时只同步已经成功的交换。
    pub fn change_skill_slots(&mut self, moves: &[[u8; 2]]) -> Result<usize> {
        for (index, &slots) in moves.iter().enumerate() {
            if !self.change_skill_slot(slots)? {
                return Ok(index);
            }
        }
        Ok(moves.len())
    }

    /// 56AF40 发源和目标，4159D9 成功分支读回目标和源。失败释放捕获，保留旧槽位。
    pub fn change_skill_slot(&mut self, slots: [u8; 2]) -> Result<bool> {
        ensure!(
            slots.into_iter().all(movable_slot),
            "invalid skill slot"
        );
        self.send(CHANGE_SKILLSLOT, &slots)?;
        let response = self.wait(1, CHANGE_SKILLSLOT)?;
        match response.body.as_slice() {
            [0, _] => Ok(false),
            [1, to, from] if [*from, *to] == slots => {
                self.player_data
                    .skill_info
                    .as_mut()
                    .context("missing SKILL_INFO")?
                    .swap(slots);
                Ok(true)
            }
            _ => anyhow::bail!("invalid CHANGE_SKILLSLOT response"),
        }
    }
}
