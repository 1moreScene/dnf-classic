//! 角色入场数据：持久化库存与进度、原紧凑属性记录及原生通知同步。
use crate::{Store, Stored};
use anyhow::{Result, ensure};
use dnf_protocol::{
    self as wire, Frame,
    inventory::{Item, ItemList, Progress},
    player::{CharacterDetails, CharacterStats, CurrentCharacterInfo, EquippedItem},
};
use rusqlite::params;

/// 建立角色所有的持久化数据；初值来自参考 CharacterRecord，不赠送测试物品或测试货币。
pub fn schema(database: &rusqlite::Connection) -> Result<()> {
    database.execute_batch("CREATE TABLE IF NOT EXISTS character_progress(
        character_id INTEGER PRIMARY KEY REFERENCES characters(character_id) ON DELETE CASCADE,
        experience INTEGER NOT NULL DEFAULT 0,gold INTEGER NOT NULL DEFAULT 0,revival_coins INTEGER NOT NULL DEFAULT 0,
        win_points INTEGER NOT NULL DEFAULT 0,skill_points INTEGER NOT NULL DEFAULT 0,stamina INTEGER NOT NULL DEFAULT 100,
        cargo_capacity INTEGER NOT NULL DEFAULT 8);
        CREATE TABLE IF NOT EXISTS account_currency(
        account_id INTEGER PRIMARY KEY REFERENCES accounts(account_id) ON DELETE CASCADE,cera INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS character_items(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        space INTEGER NOT NULL,slot INTEGER NOT NULL,item_id INTEGER NOT NULL,additional INTEGER NOT NULL DEFAULT 1,
        attribute INTEGER NOT NULL DEFAULT 0,durability INTEGER NOT NULL DEFAULT 0,sealed INTEGER NOT NULL DEFAULT 0,
        enchant INTEGER NOT NULL DEFAULT 0,enhance_type INTEGER NOT NULL DEFAULT 0,enhance_value INTEGER NOT NULL DEFAULT 0,
        avatar_sockets BLOB NOT NULL DEFAULT X'',look INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(character_id,space,slot));
        CREATE TABLE IF NOT EXISTS character_skills(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        skill_id INTEGER NOT NULL,level INTEGER NOT NULL,PRIMARY KEY(character_id,skill_id));
        CREATE TABLE IF NOT EXISTS character_skill_slots(
        character_id INTEGER NOT NULL,skill_id INTEGER NOT NULL,slot_index INTEGER NOT NULL,
        PRIMARY KEY(character_id,skill_id),UNIQUE(character_id,slot_index),
        FOREIGN KEY(character_id,skill_id) REFERENCES character_skills(character_id,skill_id) ON DELETE CASCADE);")?;
    Ok(())
}

impl Store {
    /// 同一个角色资料装载过程生成完整通知快照，发送次序沿用 SELECT 回应后的原同步流程。
    pub fn player_frames(&self, stored: &mut Stored, actor_id: u16) -> Result<(Vec<Frame>, u32)> {
        let (_, document) =
            dnf_pvf::character::Document::for_job(&self.archive, stored.character.job)?;
        let transaction = self.database.unchecked_transaction()?;
        transaction.execute("INSERT OR IGNORE INTO account_currency(account_id) SELECT account_id FROM characters WHERE character_id=?1",[stored.id])?;
        let cera=transaction.query_row("SELECT cera FROM account_currency JOIN characters USING(account_id) WHERE character_id=?1",[stored.id],|row|row.get::<_,u32>(0))?;
        let created = transaction.execute(
            "INSERT OR IGNORE INTO character_progress(character_id) VALUES(?1)",
            [stored.id],
        )?;
        if created != 0
            && let Some(skills) = document
                .initial
                .as_ref()
                .and_then(|initial| initial.skills.as_ref())
        {
            for skill in skills {
                transaction.execute(
                    "INSERT INTO character_skills(character_id,skill_id,level) VALUES(?1,?2,?3)",
                    params![
                        stored.id,
                        u8::try_from(skill.skill)?,
                        u8::try_from(skill.level)?
                    ],
                )?;
            }
        }
        Self::read_growth(&transaction, stored)?;
        let mut frames = Self::character_frames(&transaction, stored, actor_id, &document, true)?;
        let info = self.skill_info(&transaction, stored, &document)?;
        frames.push(Frame {
            kind: 0,
            opcode: wire::skill::SKILL_INFO,
            body: info.body()?,
        });
        transaction.commit()?;
        Ok((frames, cera))
    }

    /// 新旧角色都只为缺少槽号的已学技能分配位置。重进时不能用 CHR 覆盖已经移动的技能。
    fn skill_info(
        &self,
        tx: &rusqlite::Transaction<'_>,
        stored: &Stored,
        document: &dnf_pvf::character::Document,
    ) -> Result<wire::skill::SkillInfo> {
        use anyhow::Context;
        use dnf_pvf::appearance::numbered_paths;
        let mut info = wire::skill::SkillInfo {
            sp: tx.query_row(
                "SELECT skill_points FROM character_progress WHERE character_id=?1",
                [stored.id],
                |r| r.get(0),
            )?,
            ..Default::default()
        };
        let mut occupied = [false; wire::skill::SKILL_SLOT_COUNT];
        let mut missing = Vec::new();
        let mut query = tx.prepare(
            "SELECT skill_id,level,slot_index FROM character_skills
            LEFT JOIN character_skill_slots USING(character_id,skill_id)
            WHERE character_id=?1 ORDER BY skill_id",
        )?;
        let mut rows = query.query([stored.id])?;
        while let Some(row) = rows.next()? {
            let (id, level) = (row.get::<_, u8>(0)?, row.get::<_, u8>(1)?);
            if let Some(slot) = row.get::<_, Option<u8>>(2)? {
                *occupied
                    .get_mut(usize::from(slot))
                    .context("invalid stored skill slot")? = true;
                if level > 0 {
                    info.skills.push([slot, id, level]);
                }
            } else if level > 0 {
                missing.push((id, level));
            }
        }
        if !missing.is_empty() {
            let initial = document
                .initial
                .as_ref()
                .and_then(|v| v.skills.as_deref())
                .unwrap_or_default();
            missing.sort_by_key(|&(id, _)| {
                initial
                    .iter()
                    .position(|s| s.skill == i32::from(id))
                    .unwrap_or(usize::MAX)
            });
            let lists = numbered_paths(&self.archive.read("skill/skilllist.lst")?)?;
            let list = lists
                .get(&u32::from(stored.character.job))
                .context("job skill list missing")?;
            let paths = numbered_paths(&self.archive.read(&format!("skill/{list}"))?)?;
            for (id, level) in missing {
                let path = paths.get(&u32::from(id)).context("unknown learned skill")?;
                let source = dnf_pvf::skill::SkillDocument::parse(
                    &self.archive.read(&format!("skill/{path}"))?,
                )?;
                let data = dnf_game::skill::SkillDataTables::from_document(&source, 0, 0)?;
                let slot = dnf_game::skill::slots::allocate_slot(id, &data, &occupied)?;
                occupied[usize::from(slot)] = true;
                tx.execute("INSERT INTO character_skill_slots(character_id,skill_id,slot_index) VALUES(?1,?2,?3)",
                    params![stored.id,id,slot])?;
                info.skills.push([slot, id, level]);
            }
        }
        info.skills.sort_by_key(|row| row[0]);
        Ok(info)
    }

    /// 对应 MoveSkillSlot 的事务交换。只接受当前选中角色的两排技能栏，禁止操作面板及公会槽。
    pub fn move_skill_slot(&mut self, id: i64, [from, to]: [u8; 2]) -> Result<bool> {
        if !self.leases.contains(&id)
            || ![from, to]
                .iter()
                .all(|v| wire::skill::QUICK_SLOTS.contains(v))
        {
            return Ok(false);
        }
        let tx = self
            .database
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // 零级记录不显示，但仍受唯一键约束。移动到该空位时也要换走旧记录。
        use rusqlite::OptionalExtension;
        let occupied = |slot| {
            tx.query_row(
            "SELECT level FROM character_skill_slots JOIN character_skills USING(character_id,skill_id)
            WHERE character_id=?1 AND slot_index=?2", params![id,slot], |r| r.get::<_,u8>(0)).optional()
        };
        let (source, destination) = (occupied(from)?, occupied(to)?);
        if source.unwrap_or_default() == 0 && destination.unwrap_or_default() == 0 {
            return Ok(false);
        }
        if from != to {
            let move_one = |old: i32, new: i32| -> Result<()> {
                ensure!(tx.execute("UPDATE character_skill_slots SET slot_index=?1 WHERE character_id=?2 AND slot_index=?3",
                    params![new,id,old])? == 1, "stale skill slot");
                Ok(())
            };
            if source.is_some() {
                move_one(from.into(), -1)?;
            }
            if destination.is_some() {
                move_one(to.into(), from.into())?;
            }
            if source.is_some() {
                move_one(-1, to.into())?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// 成长只接受当前租约角色的持久化值，客户端不能指定等级或转职。
    fn read_growth(transaction: &rusqlite::Transaction<'_>, stored: &mut Stored) -> Result<bool> {
        let (level, growth) = transaction
            .prepare_cached("SELECT level,grow_type FROM characters WHERE character_id=?1")?
            .query_row([stored.id], |row| {
                Ok((row.get::<_, u8>(0)?, row.get::<_, u8>(1)?))
            })?;
        ensure!(
            (1..=127).contains(&level) && growth < 5,
            "invalid stored character growth"
        );
        let character = &mut stored.character;
        let changed = (character.level, character.growth) != (level, growth);
        character.level = level;
        character.growth = growth;
        Ok(changed)
    }

    /// 成长时从同一事务组装身份、进度和详情，只有技能槽、等级或 SP 变化才补发通知 19。
    pub fn updated_stats(
        &self,
        stored: &mut Stored,
        actor_id: u16,
        previous: Option<&wire::skill::SkillInfo>,
    ) -> Result<Vec<Frame>> {
        let transaction = self.database.unchecked_transaction()?;
        if !Self::read_growth(&transaction, stored)? {
            return Ok(Vec::new());
        }
        let (_, document) =
            dnf_pvf::character::Document::for_job(&self.archive, stored.character.job)?;
        let mut frames = Self::character_frames(&transaction, stored, actor_id, &document, false)?;
        let info = self.skill_info(&transaction, stored, &document)?;
        if Some(&info) != previous {
            frames.push(Frame {
                kind: 0,
                opcode: wire::skill::SKILL_INFO,
                body: info.body()?,
            });
        }
        transaction.commit()?;
        Ok(frames)
    }

    /// 入场和在线重算共享原紧凑记录和通知顺序，动态更新只查询穿戴空间。
    fn character_frames(
        transaction: &rusqlite::Transaction<'_>,
        stored: &Stored,
        actor_id: u16,
        document: &dnf_pvf::character::Document,
        entering: bool,
    ) -> Result<Vec<Frame>> {
        let (experience,gold,coins,win_points,skill_points,stamina,cargo_capacity)=transaction.query_row(
            "SELECT experience,gold,revival_coins,win_points,skill_points,stamina,cargo_capacity FROM character_progress WHERE character_id=?1",[stored.id],
            |row|Ok((row.get::<_,u32>(0)?,row.get::<_,u32>(1)?,row.get::<_,u32>(2)?,row.get::<_,u32>(3)?,row.get::<_,u16>(4)?,row.get::<_,u8>(5)?,row.get::<_,u16>(6)?)))?;
        let inventory=transaction.prepare("SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,look FROM character_items WHERE character_id=?1 AND (?2 OR space=3) ORDER BY space,slot")?
            .query_map(params![stored.id,entering],|row|Ok((row.get::<_,u8>(0)?,Item{slot:row.get(1)?,id:row.get(2)?,additional:row.get(3)?,attribute:row.get(4)?,durability:row.get(5)?,sealed:row.get(6)?,enchant:row.get(7)?,enhance_type:row.get(8)?,enhance_value:row.get(9)?,avatar_sockets:row.get(10)?},row.get::<_,u32>(11)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let skills=transaction.prepare("SELECT skill_id,level FROM character_skills WHERE character_id=?1 ORDER BY skill_id")?
            .query_map([stored.id],|row|Ok([row.get::<_,u8>(0)?,row.get::<_,u8>(1)?]))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut frames = Vec::new();
        for &space in if entering { &[0, 1, 2, 7][..] } else { &[] } {
            let mut items = Vec::new();
            if space == 0 {
                for (slot, value) in [gold, coins, win_points].into_iter().enumerate() {
                    items.push(Item {
                        slot: slot as u16,
                        id: slot as u32,
                        additional: value,
                        ..Default::default()
                    });
                }
            }
            for (item_space, item, _) in &inventory {
                if *item_space != space {
                    continue;
                }
                ensure!(
                    space != 0 || item.slot >= 3,
                    "inventory item collides with currency slot"
                );
                let mut item = item.clone();
                if space == 1 && item.avatar_sockets.is_empty() {
                    item.avatar_sockets = vec![0; 30];
                }
                items.push(item);
            }
            let list = ItemList {
                space,
                cargo_capacity: (space == 2).then_some(cargo_capacity),
                items,
            };
            frames.push(Frame {
                kind: 0,
                opcode: wire::inventory::ITEM_LIST,
                body: list.body(true)?,
            });
        }
        let mut equipment = Vec::new();
        for (space, item, look) in inventory {
            if space != 3 {
                continue;
            }
            let slot = u8::try_from(item.slot)?;
            ensure!(slot < 23, "equipped slot outside native record");
            let mut sockets = item.avatar_sockets;
            if slot < 9 && sockets.is_empty() {
                sockets = vec![0; 30];
            }
            equipment.push(EquippedItem {
                slot,
                id: item.id,
                additional: item.additional,
                attribute: item.attribute,
                durability: item.durability,
                look,
                enchant: item.enchant,
                enhance_type: item.enhance_type,
                enhance_value: item.enhance_value,
                avatar_sockets: sockets,
            });
        }
        let appearance = equipment
            .iter()
            .map(|item| wire::Appearance {
                slot: item.slot,
                item: item.id,
                attribute: ((item.attribute & 31) << 1) | u8::from(item.enhance_type != 0),
                look: item.look,
                enchant: item.enchant,
            })
            .collect::<Vec<_>>();
        // 先发送同时携带等级和转职的身份，避免按旧转职和新等级临时钳制 HP。
        frames.push(Frame {
            kind: 0,
            opcode: wire::USERINFO,
            body: CurrentCharacterInfo::body(
                actor_id,
                &stored.character,
                &appearance,
                stamina,
                crate::SERVER_GROUP,
            )?,
        });
        let progress = Progress {
            level: stored.character.level,
            experience,
            party_experience: 0,
            master_apprentice_experience: 0,
            skill_points,
            win_points,
            reward_experience: 0,
        };
        frames.push(Frame {
            kind: 0,
            opcode: wire::inventory::PROGRESS,
            body: progress.body(),
        });
        let record = dnf_game::character::attribute_record::AttributeRecord::for_level(
            document,
            stored.character.level.try_into()?,
            stored.character.grow_type(),
        )?;
        let details = CharacterDetails {
            actor_id,
            experience,
            stats: CharacterStats::new(record.wire(stamina))?,
            equipment,
            skills,
            creature_level: 0,
            extensions: [0; 3],
        };
        frames.push(Frame {
            kind: 0,
            opcode: wire::USERINFO,
            body: details.body()?,
        });
        Ok(frames)
    }
}
