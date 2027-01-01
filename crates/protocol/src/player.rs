//! 原生 USERINFO 的身份和详细属性快照，窗口只消费会话中的真实数据。
use crate::{
    Reader,
    inventory::{CNRDInventory, Progress},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// USERINFO0 中随公开身份一起下发的角色页字段。
#[derive(Clone, Debug, Default)]
pub struct PublicProfile {
    /// USERINFO0 公会编号后的个人商店资格。
    pub private_store_enabled: bool,
    pub guild: crate::guild::PublicGuild,
    /// 424CDB..424D01 的 join power 属于本人，不能随同会成员的势力归属一起复制。
    pub join_power: bool,
    pub expert_job: u8,
    pub expert_experience: u32,
    pub blacklist_points: u32,
    /// 424B24 的城镇宠物装备号，独立于穿戴表中的 19 号槽。
    pub creature_item: u32,
    pub creature_alive: bool,
    pub creature_name: String,
    pub disguise: crate::town::Disguise,
}

/// USERINFO0 中的本机身份。成长字节保留原位模式，交给 Character 分离转职和觉醒。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentCharacterInfo {
    pub actor_id: u16,
    pub job: u8,
    pub growth: u8,
    pub level: u8,
    #[serde(default)]
    pub expert_job: u8,
    #[serde(default)]
    pub expert_experience: u32,
}
impl CurrentCharacterInfo {
    /// 对照 BuildCurrentCharacterInfo 和 AdaptUserInfo 写出本版本城镇身份。
    /// 无副职业的身份仍沿用空字段。
    pub fn body(
        actor_id: u16,
        character: &crate::Character,
        appearance: &[crate::Appearance],
        stamina: u8,
        server_group: u8,
    ) -> Result<Vec<u8>> {
        Self::body_with_expert(actor_id, character, appearance, stamina, server_group, (0,0))
    }

    /// 424D13、424D1F 的副职业与熟练经验，位于变身字段之前。
    pub fn body_with_expert(
        actor_id: u16, character: &crate::Character, appearance: &[crate::Appearance],
        stamina: u8, server_group: u8, expert: (u8, u32),
    ) -> Result<Vec<u8>> {
        Self::town_body(actor_id, character, appearance, stamina, server_group, expert, Default::default())
    }

    /// 变身只覆盖公开身份的专用字段，保持等级、职业和真实穿戴不变。
    pub fn town_body(
        actor_id: u16, character: &crate::Character, appearance: &[crate::Appearance],
        stamina: u8, server_group: u8, expert: (u8, u32), disguise: crate::town::Disguise,
    ) -> Result<Vec<u8>> {
        Self::body_with_profile(actor_id, character, appearance, stamina, server_group, PublicProfile {
            expert_job: expert.0,
            expert_experience: expert.1,
            disguise,
            ..Default::default()
        })
    }

    /// 424B24、424BF5。城镇身份更新与原快照共用字段顺序，变身或升段不丢失宠物和称号资料。
    pub fn body_with_profile(
        actor_id: u16, character: &crate::Character, appearance: &[crate::Appearance],
        stamina: u8, server_group: u8, profile: PublicProfile,
    ) -> Result<Vec<u8>> {
        let mut out = vec![0, 1, 0];
        out.extend(actor_id.to_le_bytes());
        crate::put_string(&mut out, &crate::name_bytes(&character.name)?);
        out.extend([
            character.job,
            character.growth,
            character.level,
            character.pvp_grade,
            0,
            0,
        ]);
        crate::put_appearance(&mut out, appearance)?;
        out.push(0);
        out.extend(profile.guild.id.to_le_bytes());
        out.push(u8::from(profile.private_store_enabled));
        out.extend(profile.creature_item.to_le_bytes());
        crate::put_string(&mut out, &crate::creature::encoded_name(&profile.creature_name)?);
        out.push(profile.creature_alive.into());
        out.extend([0; 5]);
        out.extend(profile.blacklist_points.to_le_bytes());
        profile.guild.write_name(&mut out)?;
        // 424C83、424CA4 后分别为势力及个人参战标记，紧接 424D13 的副职业。
        out.extend([0; 5]);
        out.extend([profile.guild.power, profile.join_power.into()]);
        out.push(profile.expert_job);
        out.extend(profile.expert_experience.to_le_bytes());
        out.extend(profile.disguise.body());
        out.push(1);
        // 424F90 后紧跟体力。旧版四字节占位不进入角色资料。
        out.extend([0; 4]);
        out.extend([stamina, 0, 0, server_group, 0, 0, 0]);
        Ok(out)
    }

    /// 单人城镇身份的异步更新保留本人参战状态、变身、宠物和称号，离会或脱离势力时撤下旧标记。
    pub fn replace_guild(body: &[u8], guild: &crate::guild::PublicGuild) -> Result<Vec<u8>> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 0 && r.u16()? == 1, "expected one USERINFO0");
        r.u16()?;
        r.gbk_string(30)?;
        r.take(6)?;
        crate::read_appearance(&mut r)?;
        r.u8()?;
        let id_offset = r.at;
        let previous_id = r.u32()?;
        r.take(1 + 4)?;
        crate::creature::read_name(&mut r, 256)?;
        r.take(1 + 5 + 4)?;
        let mut out = body[..r.at].to_vec();
        out[id_offset..id_offset + 4].copy_from_slice(&guild.id.to_le_bytes());
        r.u8()?;
        r.gbk_string(64)?;
        guild.write_name(&mut out)?;
        out.extend_from_slice(r.take(5)?);
        r.u8()?;
        let joined = r.u8()?;
        out.push(guild.power);
        out.push(if guild.id != 0 && previous_id == guild.id && guild.power != 0 {
            joined
        } else {
            0
        });
        // 副职业、变身、激活位之后的旧值不随公会资料更新转发。
        out.extend_from_slice(r.take(5 + 3 + 1)?);
        r.take(4)?;
        out.extend([0; 4]);
        out.extend_from_slice(r.take(7)?);
        r.finish()?;
        Self::characters(&out)?;
        Ok(out)
    }

    /// 子类型 0 的行键是连接 ActorId，子类型 2 同位置才是选角槽号。完整解码后才交给场景。
    pub fn characters(body: &[u8]) -> Result<std::collections::BTreeMap<u16, crate::Character>> {
        Ok(Self::characters_with_stamina(body)?
            .into_iter()
            .map(|(id, (character, _))| (id, character))
            .collect())
    }

    /// 424F56..424FD8 在激活字节和四字节字段之后读取 CNUser+1F0 的城镇体力百分比。
    pub fn characters_with_stamina(
        body: &[u8],
    ) -> Result<std::collections::BTreeMap<u16, (crate::Character, u8)>> {
        Self::read_users(body, |_, _| {})
    }

    /// 同一次有界读取中提取副职业和无法倾向，避免按报文尾偏移猜测多人行的边界。
    pub fn read_users(body: &[u8], mut profile: impl FnMut(u16, PublicProfile))
        -> Result<std::collections::BTreeMap<u16, (crate::Character, u8)>> {
        let mut reader = Reader::new(body);
        ensure!(reader.u8()? == 0, "not current character info");
        let mut users = std::collections::BTreeMap::new();
        for _ in 0..reader.u16()? {
            let actor_id = reader.u16()?;
            let name = reader.gbk_string(30)?;
            let job = reader.u8()?;
            let growth = reader.u8()?;
            let level = reader.u8()?;
            let pvp_grade = reader.u8()?;
            reader.take(2)?;
            let appearance = crate::read_appearance(&mut reader)?;
            reader.u8()?;
            let guild_id = reader.u32()?;
            let private_store_enabled = reader.u8()? != 0;
            let creature_item = reader.u32()?;
            let creature_name = crate::creature::read_name(&mut reader, 256)?;
            let creature_alive = reader.u8()? != 0;
            reader.take(5)?;
            let blacklist_points = reader.u32()?;
            let guild_level = reader.u8()?;
            let guild_name = reader.gbk_string(64)?;
            reader.take(5)?;
            let guild = crate::guild::PublicGuild {
                id: guild_id,
                level: guild_level,
                name: guild_name,
                power: reader.u8()?,
            };
            let join_power = reader.u8()? != 0;
            let expert_job = reader.u8()?;
            let expert_experience = reader.u32()?;
            let disguise = crate::town::Disguise::read(&mut reader)?;
            reader.u8()?;
            reader.take(4)?;
            let stamina = reader.u8()?;
            reader.take(6)?;
            ensure!(
                actor_id != 0 && job < crate::PLAYABLE_JOB_COUNT && growth & 15 < 5,
                "invalid character identity"
            );
            ensure!((1..=127).contains(&level), "invalid character level");
            let user = crate::Character {
                slot: actor_id,
                name,
                job,
                growth,
                level,
                pvp_grade,
                appearance,
            };
            ensure!(
                users.insert(actor_id, (user, stamina)).is_none(),
                "duplicate character info"
            );
            profile(actor_id, PublicProfile {
                private_store_enabled,
                guild,
                join_power,
                expert_job,
                expert_experience,
                blacklist_points,
                creature_item,
                creature_alive,
                creature_name,
                disguise,
            });
        }
        reader.finish()?;
        Ok(users)
    }

    /// 本机成长只接受完整 ActorId 匹配的行，其他用户不能覆盖本人的详情。
    fn local(body: &[u8], actor: Option<u16>) -> Result<Option<(Self, u32)>> {
        let mut job = (0,0,0);
        let users = Self::read_users(body, |id, p| {
            if Some(id)==actor { job=(p.expert_job,p.expert_experience,p.guild.id); }
        })?;
        Ok(actor.and_then(|id| {
            users.get(&id).map(|(user,_)| (Self {
                expert_job: job.0,
                expert_experience: job.1,
                actor_id: id,
                job: user.job,
                growth: user.growth,
                level: user.level,
            }, job.2))
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterStats {
    /// 原八十三字节属性段，保留未解释字段，避免未来消费者丢失原文。
    pub raw: Vec<u8>,
}
impl CharacterStats {
    /// 固定版本的属性段来自 BuildCharacterDetails，不接受不同版本静默填充。
    pub fn new(raw: Vec<u8>) -> Result<Self> {
        ensure!(raw.len() == 83, "unsupported character stats size");
        Ok(Self { raw })
    }
    /// 原属性段的无符号四字节字段；调用方必须使用已核实的字段偏移。
    pub fn u32(&self, offset: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.raw
                .get(offset..)
                .and_then(|bytes| bytes.get(..4))
                .ok_or_else(|| anyhow::anyhow!("stats field outside record"))?
                .try_into()?,
        ))
    }
    /// 原属性段的有符号两字节字段。
    pub fn i16(&self, offset: usize) -> Result<i16> {
        Ok(i16::from_le_bytes(
            self.raw
                .get(offset..)
                .and_then(|bytes| bytes.get(..2))
                .ok_or_else(|| anyhow::anyhow!("stats field outside record"))?
                .try_into()?,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquippedItem {
    pub slot: u8,
    pub id: u32,
    pub additional: u32,
    pub attribute: u8,
    pub durability: u16,
    pub look: u32,
    pub enchant: u32,
    pub enhance_type: u8,
    pub enhance_value: u16,
    pub avatar_sockets: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterDetails {
    pub actor_id: u16,
    pub experience: u32,
    pub stats: CharacterStats,
    pub equipment: Vec<EquippedItem>,
    pub skills: Vec<[u8; 2]>,
    pub creature_level: u8,
    pub extensions: [u8; 3],
}
impl CharacterDetails {
    /// 428C15 由本人的技能表提供学习等级。详情与技能通知可先后抵达，槽号只归技能栏持有。
    fn install_skill_info(&mut self, info: &crate::skill::SkillInfo) {
        self.skills.clear();
        self.skills.extend(info.skills.iter().map(|&[_, id, level]| [id, level]));
    }

    /// USERINFO 1 和 3 的宠物等级位于穿戴行之外，同模板不同等级仍会改变装备说明。
    pub fn same_equipment(&self, other: &Self) -> bool {
        self.equipment == other.equipment && self.creature_level == other.creature_level
    }

    /// USERINFO1 的技能行不带槽号，按 FB59F4 的编号顺序比较公会技能，忽略普通技能换位。
    pub fn guild_skill_levels(&self) -> [u8; crate::skill::GUILD_SKILL_COUNT] {
        let mut levels = [0; crate::skill::GUILD_SKILL_COUNT];
        for &[id, level] in &self.skills {
            if crate::skill::is_guild_skill(id) {
                levels[usize::from(id - crate::skill::GUILD_SKILL_FIRST)] = level;
            }
        }
        levels
    }

    /// 在快照交给活动角色前验证技能索引唯一，避免同一技能的两种等级先写入缓存再被执行器拒绝。
    fn validate_skills(skills: &[[u8; 2]]) -> Result<()> {
        let mut known = [false; u8::MAX as usize + 1];
        for &[index, _] in skills {
            ensure!(!known[usize::from(index)], "duplicate learned skill");
            known[usize::from(index)] = true;
        }
        Ok(())
    }
    /// 读取原子类型一的完整角色数组，处理每个装备槽和单技能树尾部，不只取前缀。
    pub fn parse(body: &[u8]) -> Result<Vec<Self>> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "not character details");
        let result = Self::read_rows(&mut r)?;
        r.finish()?;
        Ok(result)
    }
    /// 子类型 1 与 3 共用变长穿戴、装扮插槽和单技能树，尾部由各消息自己消费。
    fn read_rows(r: &mut Reader<'_>) -> Result<Vec<Self>> {
        let count = r.u16()?;
        let mut result = Vec::new();
        for _ in 0..count {
            let actor_id = r.u16()?;
            let experience = r.u32()?;
            let bytes = r.u32()? as usize;
            let stats = CharacterStats::new(r.take(bytes)?.to_vec())?;
            let equipment_count = r.u8()?;
            let mut equipment = Vec::new();
            for _ in 0..equipment_count {
                let mut item = EquippedItem {
                    slot: r.u8()?,
                    id: r.u32()?,
                    additional: r.u32()?,
                    attribute: r.u8()?,
                    durability: r.u16()?,
                    look: r.u32()?,
                    enchant: r.u32()?,
                    enhance_type: r.u8()?,
                    enhance_value: r.u16()?,
                    avatar_sockets: Vec::new(),
                };
                ensure!(item.slot < 23, "equipped item slot outside fixed version");
                if item.slot < 9 {
                    let bytes = r.u32()? as usize;
                    item.avatar_sockets = r.take(bytes)?.to_vec();
                }
                ensure!(
                    !equipment
                        .iter()
                        .any(|old: &EquippedItem| old.slot == item.slot),
                    "duplicate equipped item slot"
                );
                equipment.push(item);
            }
            let count = r.u8()?;
            let mut skills = Vec::new();
            for _ in 0..count {
                skills.push([r.u8()?, r.u8()?]);
            }
            Self::validate_skills(&skills)?;
            let creature_level = r.u8()?;
            let extensions = [r.u8()?, r.u8()?, r.u8()?];
            result.push(Self {
                actor_id,
                experience,
                stats,
                equipment,
                skills,
                creature_level,
                extensions,
            });
        }
        Ok(result)
    }
    /// 写出同版本单角色快照；二十三字节穿戴行与背包行是不同布局。
    pub fn body(&self) -> Result<Vec<u8>> {
        ensure!(
            self.stats.raw.len() == 83,
            "unsupported character stats size"
        );
        let mut b = vec![1, 1, 0];
        b.extend(self.actor_id.to_le_bytes());
        b.extend(self.experience.to_le_bytes());
        b.extend(83u32.to_le_bytes());
        b.extend(&self.stats.raw);
        b.push(u8::try_from(self.equipment.len())?);
        let mut occupied = [false; 23];
        for item in &self.equipment {
            ensure!(item.slot < 23, "equipped item slot outside fixed version");
            let slot = usize::from(item.slot);
            ensure!(!occupied[slot], "duplicate equipped item slot");
            occupied[slot] = true;
            b.push(item.slot);
            b.extend(item.id.to_le_bytes());
            b.extend(item.additional.to_le_bytes());
            b.push(item.attribute);
            b.extend(item.durability.to_le_bytes());
            b.extend(item.look.to_le_bytes());
            b.extend(item.enchant.to_le_bytes());
            b.push(item.enhance_type);
            b.extend(item.enhance_value.to_le_bytes());
            if item.slot < 9 {
                b.extend(u32::try_from(item.avatar_sockets.len())?.to_le_bytes());
                b.extend(&item.avatar_sockets);
            } else {
                ensure!(
                    item.avatar_sockets.is_empty(),
                    "sockets outside avatar slot"
                );
            }
        }
        b.push(u8::try_from(self.skills.len())?);
        Self::validate_skills(&self.skills)?;
        for skill in &self.skills {
            b.extend(skill);
        }
        b.push(self.creature_level);
        b.extend(self.extensions);
        Ok(b)
    }
}

/// BuildCharacterInspection 的公开详情。子类型 3 不写入登录角色的属性缓存。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterInspection {
    pub details: CharacterDetails,
    pub wins: u32,
    pub losses: u32,
    pub grade: u32,
    pub power: crate::guild::power::PowerWarInfo,
}

impl CharacterInspection {
    /// CitrisCompat 已经去掉账号计数，保留技能树后的三个扩展字节。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut body = self.details.body()?;
        body[0] = 3;
        for value in [self.wins, self.losses, self.grade, 0, 0] {
            body.extend(value.to_le_bytes());
        }
        self.power.write(&mut body)?;
        Ok(body)
    }

    /// 严格限定单一对象，完整读取统计和签名后才允许窗口替换目标。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 3, "not character inspection");
        let [details] = <[_; 1]>::try_from(CharacterDetails::read_rows(&mut r)?)
            .map_err(|_| anyhow::anyhow!("invalid inspection count"))?;
        let wins = r.u32()?;
        let losses = r.u32()?;
        let grade = r.u32()?;
        r.take(8)?; // 4244F7..42467A 段位和势力资料之间两个固定字段。
        let power = crate::guild::power::PowerWarInfo::read(&mut r)?;
        r.finish()?;
        Ok(Self { details, wins, losses, grade, power })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlayerData {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub creatures: std::collections::BTreeMap<u32,crate::creature::Record>,
    #[serde(skip)]
    pub creature_feed: Option<(u32,i32,std::time::Instant)>,
    /// 通知 48 只更新当前角色的决斗进度，和普通角色经验分别保存。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pvp_record: Option<crate::pvp::PvpRecord>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub acceptable_quests:Vec<u16>,
    /// 通知 21 自带角色等级，区分未收到、空表和升级前的旧列表。
    #[serde(skip)]
    pub acceptable_quest_level: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild: Option<crate::guild::GuildInfo>,
    /// 424AC7、4318EC 写入本人角色 +1B8，公会邮件在 9FF862 取作命令 97 的尾字段。
    #[serde(default)]
    pub guild_id: u32,
    /// 70 只有存在标志，205 才给出基地阶段。收到同公会的重复快照时保留阶段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_agit_stage: Option<u8>,
    /// 项目公会仓库由独立快照持有，不能覆盖角色空间 2 的个人金库。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_storage: Option<crate::guild::storage::Snapshot>,
    /// 频道势力战由 171、172 控制，每次选角依据收到的通知重建，不进角色存档。
    #[serde(skip)]
    pub power_war: crate::guild::power::PowerWar,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub guild_grade:Option<u8>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub guild_invitation:Option<(String,String)>,
    #[serde(default,skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub npc_favor:std::collections::BTreeMap<u16,u16>,
    #[serde(default,skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub npc_mood:std::collections::BTreeMap<u16,u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_locks: Vec<crate::item_attr::ItemLockState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expert_recipes: Vec<u32>,
    #[serde(default)]
    pub expert_giveups: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expert_machine: Option<[u32; 2]>,
    #[serde(default)]
    pub fatigue: Option<crate::town::Fatigue>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub permissions: std::collections::BTreeMap<i32, u8>,
    #[serde(default)]
    pub skill_info: Option<crate::skill::SkillInfo>,
    #[serde(default)]
    pub cera: Option<u32>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub premiums: std::collections::BTreeMap<u8, u32>,
    #[serde(skip)]
    pub premium_started: std::collections::BTreeMap<u8, std::time::Instant>,
    #[serde(default)]
    pub actor_id: Option<u16>,
    pub inventory: CNRDInventory,
    pub progress: Option<Progress>,
    #[serde(default)]
    pub current: Option<CurrentCharacterInfo>,
    /// 入场合并时区分旧详情和最后一次成长后下发的完整数值。
    #[serde(default)]
    pub stats_outdated: bool,
    pub details: Vec<CharacterDetails>,
}
impl PlayerData {
    /// 见习会员仍能查看公会技能，但个人技能栏与角色详情只装入普通及以上会员可用的技能。
    fn install_guild_skills(&mut self) -> Result<()> {
        let skills = self.guild.as_ref().filter(|_| self.guild_grade != Some(0))
            .map_or(&[][..], |guild| guild.skills.as_slice());
        if let Some(info) = &mut self.skill_info {
            info.skills.retain(|row| !crate::skill::is_guild_skill(row[1]));
            for &[id, n] in skills {
                let slot = crate::skill::guild_skill_slot(id).context("invalid guild skill")?;
                info.skills.push([slot, id, n]);
            }
            info.validate()?;
        }
        if let Some(local) = self.details.iter_mut().find(|row| Some(row.actor_id) == self.actor_id) {
            local.skills.retain(|row| !crate::skill::is_guild_skill(row[0]));
            local.skills.extend_from_slice(skills);
        }
        Ok(())
    }


    /// 441910 按各权益独立起算，续期不会重置其他契约的倒计时。
    pub fn premium_seconds(&self, kind: u8) -> u32 {
        let seconds = self.premiums.get(&kind).copied().unwrap_or(0);
        let elapsed = self
            .premium_started
            .get(&kind)
            .map_or(0, |t| t.elapsed().as_secs());
        seconds.saturating_sub(elapsed.min(u64::from(u32::MAX)) as u32)
    }

    /// 选角列表与 66 的期限共用同一计时入口。
    pub fn set_premium(&mut self, kind: u8, seconds: u32) {
        if seconds == 0 {
            self.premiums.remove(&kind);
            self.premium_started.remove(&kind);
        } else {
            self.premiums.insert(kind, seconds);
            self.premium_started.insert(kind, std::time::Instant::now());
        }
    }

    /// 普通通关解锁下一难度，城镇传送门只查询是否已有通关记录。
    pub fn cleared(&self, index: i32) -> bool {
        self.permissions.get(&index).is_some_and(|&v| v > 0)
    }
    /// 保留原生资料，返回本帧是否更新本机消费者，远端详情和无关通知不触发本机重装。
    pub fn receive(&mut self, opcode: u16, body: &[u8]) -> Result<bool> {
        if let Some(notice) = crate::guild::power::Notice::parse(opcode, body)? {
            self.power_war.apply(notice);
            return Ok(true);
        }
        match opcode {
            crate::creature::CREATURE_DIE | crate::creature::CREATURE_REVIVAL
            | crate::creature::CREATURE_RENAMED | crate::creature::CREATURE_ITEM_LIST
            | crate::creature::CREATURE_STATE | crate::creature::CREATURE_EXPERIENCE =>
                return self.receive_creature(opcode,body),
            crate::pvp::RECORD => self.pvp_record = Some(crate::pvp::PvpRecord::parse(body)?),
            crate::npc::NPC_FAVOR => {
                let mut r=Reader::new(body);
                let mut values=std::collections::BTreeMap::new();
                for _ in 0..r.u16()?{
                    ensure!(values.insert(r.u16()?,r.u16()?).is_none(),"duplicate NPC favor");
                }
                r.finish()?;
                self.npc_favor=values;
            }
            crate::npc::NPC_MOOD => {
                let mut r=Reader::new(body);
                let mut changes=std::collections::BTreeMap::new();
                for _ in 0..r.u16()?{
                    let (npc,value)=(r.u16()?,r.u8()?);
                    ensure!(value<=2 && changes.insert(npc,value).is_none(),"invalid NPC mood");
                }
                r.finish()?;
                self.npc_mood.extend(changes);
            }
            crate::item_attr::ITEM_LOCK_LIST => {
                self.item_locks = crate::item_attr::ItemLockState::parse(body)?;
            }
            crate::enchant::EXPERT_JOB_INFO => {
                // 437D81..437DF4 先读放弃次数和副职业，分解师携带机器等级和耐久。
                let mut r = Reader::new(body);
                let giveups = r.u8()?;
                let job = r.u8()?;
                ensure!(job <= 4, "unknown expert job");
                let machine = if job == 3 { Some([r.u32()?, r.u32()?]) } else { None };
                let mut recipes = Vec::new();
                let count = if matches!(job, 0|3) { 0 } else { r.u8()? };
                for _ in 0..count {
                    let id = r.u32()?;
                    ensure!(id != 0 && !recipes.contains(&id), "invalid expert recipe");
                    recipes.push(id);
                }
                r.finish()?;
                if let Some(current) = &mut self.current { current.expert_job = job; }
                self.expert_giveups = giveups;
                self.expert_machine = machine;
                self.expert_recipes = recipes;
            }
            crate::town::FATIGUE => self.fatigue = Some(crate::town::Fatigue::parse(body)?),
            crate::town::CITRIS_NOTIFICATION_4 | crate::town::CITRIS_NOTIFICATION_33 => {
                let &[value] = body else {
                    anyhow::bail!("invalid stamina length")
                };
                ensure!(value <= 100, "invalid stamina");
                let Some(details) = self
                    .details
                    .iter_mut()
                    .find(|d| Some(d.actor_id) == self.actor_id)
                else {
                    return Ok(false);
                };
                *details
                    .stats
                    .raw
                    .get_mut(82)
                    .ok_or_else(|| anyhow::anyhow!("missing stamina"))? = value;
            }
            crate::dungeon::DUNGEON_PERMISSIONS => {
                let mut r = crate::Reader::new(body);
                let mut permissions = self.permissions.clone();
                for _ in 0..r.u16()? {
                    let d = i32::from(r.u16()?);
                    let difficulty = r.u8()?;
                    let old = permissions.entry(d).or_default();
                    *old = (*old).max(difficulty);
                }
                r.finish()?;
                self.permissions = permissions;
            }
            crate::quest::ACCEPTABLE_QUEST_LIST => {
                let mut r=Reader::new(body);
                let level=r.u8()?;
                let mut ids=Vec::new();
                for _ in 0..r.u16()? {ids.push(r.u16()?);}
                r.finish()?;
                self.acceptable_quest_level=Some(level);
                self.acceptable_quests=ids;
            }
            crate::guild::GUILD_MEMBER_GRADE | crate::guild::GUILD_DISMISS => {
                let grade = match (opcode, body) {
                    (crate::guild::GUILD_DISMISS, []) => 5,
                    (crate::guild::GUILD_MEMBER_GRADE, [grade @ 0..=5]) => *grade,
                    _ => anyhow::bail!("invalid guild membership"),
                };
                self.guild_grade=(grade!=5).then_some(grade);
                if !matches!(grade, 1..=3) {
                    self.guild_storage = None;
                }
                if grade==5 {
                    self.guild=None;
                    self.guild_id=0;
                    self.guild_agit_stage = None;
                    self.guild_invitation = None;
                }
                // 登入可先收到 19，随后才有职位与公会资料。升降职则立即刷新已有资料。
                if grade == 0 || grade == 5 || self.guild.is_some() {
                    self.install_guild_skills()?;
                }
            }
            crate::guild::GUILD_INVITATION=>{
                let mut r=Reader::new(body);
                let invitation=(r.gbk_string(49)?,r.gbk_string(30)?);
                r.finish()?;
                if self.guild.is_none() { self.guild_invitation=Some(invitation); }
            }
            crate::guild::GUILD_MESSAGE => {
                let mut r = Reader::new(body);
                let message = r.gbk_string(255)?;
                r.finish()?;
                if let Some(info) = &mut self.guild { info.message = message; }
            }
            crate::guild::GUILD_MEMBER_GRADE_CHANGED => {
                let [grade @ 0..=4] = body else { anyhow::bail!("invalid guild grade") };
                if self.guild.is_some() {
                    self.guild_grade = Some(*grade);
                    if !matches!(*grade, 1..=3) {
                        self.guild_storage = None;
                    }
                    self.install_guild_skills()?;
                }
            }
            crate::guild::GUILD_INVITATION_RESULT=>{
                let mut r=Reader::new(body);
                if r.u8()?<=1{r.gbk_string(30)?;}
                r.finish()?;
            }
            crate::guild::GUILD_CREATED => {
                let mut r=Reader::new(body);
                let id = r.u32()?;
                r.gbk_string(64)?;
                r.finish()?;
                self.guild_id = id;
            }
            crate::guild::GUILD_AGIT_CREATED|crate::guild::GUILD_AGIT_DELETED=>{
                ensure!(body.is_empty(),"invalid guild agit notification");
                self.guild_storage = None;
                if let Some(info)=&mut self.guild {info.agit=opcode==crate::guild::GUILD_AGIT_CREATED;}
                self.guild_agit_stage = (opcode == crate::guild::GUILD_AGIT_CREATED).then_some(1);
            }
            crate::guild::GUILD_AGIT_INFO => {
                let &[stage] = body else { anyhow::bail!("invalid guild agit info") };
                ensure!(stage > 0, "invalid guild agit stage");
                // 437B08 允许先建基地对象再写阶段，但收包者必须已有公会记录。
                if let Some(info) = &mut self.guild {
                    info.agit = true;
                    self.guild_agit_stage = Some(stage);
                }
            }
            crate::guild::storage::GUILD_STORAGE => {
                let snapshot = crate::guild::storage::Snapshot::parse(body)?;
                if self.guild_id == snapshot.guild_id && matches!(self.guild_grade, Some(1..=3))
                    && self.guild.as_ref().is_some_and(|g| g.agit)
                    && self.guild_storage.as_ref().is_none_or(|old| old.revision <= snapshot.revision) {
                    self.guild_storage = Some(snapshot);
                }
            }
            crate::guild::GUILD_INFO => {
                let guild=crate::guild::GuildInfo::parse(body)?;
                if !guild.agit || self.guild.as_ref().is_some_and(|old| old.name != guild.name) {
                    self.guild_storage = None;
                }
                self.guild_invitation = None;
                self.guild_agit_stage = guild.agit.then(|| self.guild_agit_stage
                    .filter(|_| self.guild.as_ref().is_some_and(|old| old.name == guild.name))
                    .unwrap_or(1));
                self.guild=Some(guild);
                self.install_guild_skills()?;
            }
            crate::skill::SKILL_INFO => {
                // 单次遗忘道具只回 19。同步本人的技能与余额，避免沿用洗点前的角色详情。
                let mut info = crate::skill::SkillInfo::parse(body)?;
                if self.guild_grade == Some(0) {
                    info.skills.retain(|row| !crate::skill::is_guild_skill(row[1]));
                }
                if let Some(progress) = &mut self.progress {
                    progress.skill_points = info.sp;
                }
                if let Some(local) = self.details.iter_mut().find(|row| Some(row.actor_id) == self.actor_id) {
                    local.install_skill_info(&info);
                }
                self.skill_info = Some(info);
            }
            crate::private_store::SOLD => {
                // PrivateStores.Buy 的 82 直接携带摊主成交后的持金。买家另收 85 和背包全量。
                if let Ok(sale) = crate::private_store::Sale::parse(body)? {
                    sale.apply(&mut self.inventory)?;
                }
            }
            crate::cash_shop::CERA => {
                let mut r = Reader::new(body);
                let kind = r.u8()?;
                let amount = r.u32()?;
                r.finish()?;
                if kind == 1 { self.cera = Some(amount); }
            }
            crate::inventory::PREMIUM => {
                let mut reader = Reader::new(body);
                let subtype = reader.u16()?;
                if subtype == 2 {
                    let kind = reader.u8()?;
                    let seconds = reader.u32()?;
                    reader.finish()?;
                    self.set_premium(kind, seconds);
                    return Ok(true);
                }
                if subtype != 7 {
                    return Ok(false);
                }
                let capacity = reader.u16()?;
                reader.finish()?;
                if self
                    .inventory
                    .cargo_capacity
                    .is_none_or(|old| capacity > old)
                {
                    self.inventory.cargo_capacity = Some(capacity);
                }
            }
            crate::inventory::ITEM_LIST => self.inventory.apply(body, true)?,
            crate::inventory::UPDATE_ITEM_LIST => self.inventory.apply(body, false)?,
            crate::inventory::PROGRESS => {
                let progress = Progress::parse(body)?;
                ensure!(
                    (1..=127).contains(&progress.level),
                    "invalid progress level"
                );
                self.update_level(progress.level);
                if let Some(info) = &mut self.skill_info {
                    info.sp = progress.skill_points;
                }
                if let Some(details) = self
                    .details
                    .iter_mut()
                    .find(|row| Some(row.actor_id) == self.actor_id)
                {
                    details.experience = progress.experience;
                }
                self.progress = Some(progress);
            }
            crate::USERINFO if body.first() == Some(&0) => {
                let Some((info, guild_id)) = CurrentCharacterInfo::local(body, self.actor_id)? else {
                    return Ok(false);
                };
                if let Some(old) = &self.current {
                    ensure!(old.job == info.job, "local job changed");
                    self.stats_outdated |= (old.growth ^ info.growth) & 15 != 0;
                }
                self.update_level(info.level);
                if self.guild_id != guild_id {
                    self.guild_storage = None;
                }
                self.guild_id = guild_id;
                self.current = Some(info);
            }
            crate::USERINFO if body.first() == Some(&1) => {
                let details = CharacterDetails::parse(body)?;
                let mut local = false;
                for mut incoming in details {
                    if Some(incoming.actor_id) == self.actor_id {
                        local = true;
                        // 4242C1、42435C、424387 对本人跳过技能写入。详情仍须完整解码和校验。
                        if let Some(info) = &self.skill_info {
                            incoming.install_skill_info(info);
                        }
                    }
                    if let Some(old) = self
                        .details
                        .iter_mut()
                        .find(|old| old.actor_id == incoming.actor_id)
                    {
                        *old = incoming;
                    } else {
                        self.details.push(incoming);
                    }
                }
                if local {
                    self.stats_outdated = false;
                }
                return Ok(local);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// PROGRESS 和 USERINFO0 都带等级，以最后到达的本机记录为准，保留经验与 SP。
    fn update_level(&mut self, level: u8) {
        if let Some(current) = &mut self.current {
            self.stats_outdated |= current.level != level;
            current.level = level;
        }
        if let Some(progress) = &mut self.progress {
            self.stats_outdated |= progress.level != level;
            progress.level = level;
        }
    }

    /// 将入场与后续通知合并到同一个选中角色，基础职业不能通过转职通知替换。
    pub fn apply_growth(&self, character: &mut crate::Character) -> Result<()> {
        if let Some(info) = &self.current {
            ensure!(
                Some(info.actor_id) == self.actor_id && info.job == character.job,
                "local character identity mismatch"
            );
            character.growth = info.growth;
            character.level = info.level;
        } else if let Some(progress) = &self.progress {
            character.level = progress.level;
        }
        Ok(())
    }
    /// 当前角色身份来自选择回应，不以数组第一个角色代替本机角色。
    pub fn local_details(&self) -> Option<&CharacterDetails> {
        self.details
            .iter()
            .find(|details| Some(details.actor_id) == self.actor_id)
    }
}
