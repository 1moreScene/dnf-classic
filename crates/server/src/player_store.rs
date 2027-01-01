//! 角色入场数据：持久化库存与进度、原紧凑属性记录及原生通知同步。
use crate::{Store, Stored};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    self as wire, Frame,
    inventory::{Item, ItemList, Progress},
    player::{CharacterDetails, CharacterStats, CurrentCharacterInfo, EquippedItem},
};
use crate::db::params;

/// 变身和个人商店只重写 USERINFO0 的相应字段。穿戴、称号、宠物及副职业仍取同一已确认的身份。
pub(super) fn update_public_profile(
    actor: u16,
    current: &Frame,
    change: impl FnOnce(&mut wire::player::PublicProfile),
) -> Result<Frame> {
    update_presence(actor, current, None, change)
}

/// 436270 恢复本人和同街参战角色的体力，仍由同一份可变长身份重新编码。
pub(super) fn update_presence(
    actor: u16,
    current: &Frame,
    stamina_override: Option<u8>,
    change: impl FnOnce(&mut wire::player::PublicProfile),
) -> Result<Frame> {
    let mut public = wire::player::PublicProfile::default();
    let mut users = CurrentCharacterInfo::read_users(&current.body, |id, profile| {
        if actor == id {
            public = profile;
        }
    })?;
    let (character, stamina) = users.remove(&actor).context("missing town identity")?;
    change(&mut public);
    Ok(crate::town_presence::notification(
        wire::USERINFO,
        CurrentCharacterInfo::body_with_profile(
            actor,
            &character,
            &character.appearance,
            stamina_override.unwrap_or(stamina),
            crate::SERVER_GROUP,
            public,
        )?,
    ))
}

/// 每次构造公开身份都取同一事务内的公会记录，退会后无记录即清空原公会。
pub(super) fn public_guild(db: &crate::db::Connection, id: i64) -> Result<wire::guild::PublicGuild> {
    use crate::db::OptionalExtension;
    Ok(db.query_row(
        "SELECT m.guild_id,g.name,s.level,COALESCE(p.power,0) FROM guild_members m JOIN guilds g USING(guild_id)
         JOIN guild_state s USING(guild_id) LEFT JOIN guild_power p USING(guild_id) WHERE m.character_id=?1",
        [id],
        |r| Ok(wire::guild::PublicGuild {
            id: r.get(0)?, name: r.get(1)?, level: r.get(2)?, power: r.get(3)?,
        }),
    ).optional()?.unwrap_or_default())
}

/// 入场校验和拾取合堆使用相同的库存行投影，保留全部实例字段。
pub(super) fn inventory_item(row: &crate::db::Row) -> crate::db::Result<Item> {
    Ok(Item {
        slot: row.get(1)?,
        id: row.get(2)?,
        additional: row.get(3)?,
        attribute: row.get(4)?,
        durability: row.get(5)?,
        sealed: row.get(6)?,
        enchant: row.get(7)?,
        enhance_type: row.get(8)?,
        enhance_value: row.get(9)?,
        avatar_sockets: row.get(10)?,
    })
}

impl Store {
    /// 建角和首次选角共用频道缓存的 CHR，避免重复解析出生技能。
    pub(super) fn load_character_document(&mut self, job: u8) -> Result<()> {
        if let std::collections::btree_map::Entry::Vacant(entry) =
            self.character_documents.entry(job)
        {
            entry.insert(std::sync::Arc::new(dnf_pvf::character::Document::for_job(&self.archive, job)?.1));
        }
        Ok(())
    }

    /// 旧角色首次选中与离线管理只补建缺失的进度和出生技能，不补发建角胜点。
    pub(super) fn initialize_progress(
        tx: &crate::db::Transaction<'_>,
        stored: &Stored,
        document: &dnf_pvf::character::Document,
    ) -> Result<()> {
        Self::insert_progress(tx, stored.id, document, 0)
    }

    /// 进度与出生技能在同一事务中初始化一次，重进不会覆盖已消费的胜点或已学技能。
    pub(super) fn insert_progress(
        tx: &crate::db::Transaction<'_>,
        id: i64,
        document: &dnf_pvf::character::Document,
        win_points: u32,
    ) -> Result<()> {
        let created = tx.insert_if_absent(
            "INSERT INTO character_progress(character_id,win_points) VALUES(?1,?2)",
            params![id, win_points],
        )?;
        if created != 0
            && let Some(skills) = document
                .initial
                .as_ref()
                .and_then(|initial| initial.skills.as_ref())
        {
            for skill in skills {
                tx.execute(
                    "INSERT INTO character_skills(character_id,skill_id,level) VALUES(?1,?2,?3)",
                    params![
                        id,
                        u8::try_from(skill.skill)?,
                        u8::try_from(skill.level)?
                    ],
                )?;
            }
        }
        Ok(())
    }
    /// 参考 WorldAndPvpPackets 的角色列表，只发真实穿戴行。空列表保留原适配层默认外观。
    pub(super) fn roster_equipment(&self, stored: &mut Stored) -> Result<()> {
        if !self.leases.contains(&stored.id) {
            let tx=self.database.unchecked_transaction()?;
            self.return_equipment(&tx,stored.id,stored.character.level)?;
            tx.commit()?;
        }
        let equipped = self.inventory(&self.database, stored, false)?;
        if !equipped.is_empty() {
            stored.character.appearance = equipped
                .iter()
                .map(|(_, item, look)| appearance(item, *look))
                .collect();
        }
        Ok(())
    }

    /// 选角、入场和在线重算在同一条读取路径校验，坏行不能进入任何通知。
    pub(super) fn inventory(
        &self,
        db: &crate::db::Connection,
        stored: &Stored,
        entering: bool,
    ) -> Result<Vec<(u8, Item, u32)>> {
        // CharacterItem.ItemAdditionalInfo 优先发送宠物实例号，蛋、宠物装备保留原品质字段。
        let inventory=db.prepare("SELECT space,slot,item_id,CASE WHEN creature_uid<>0 THEN creature_uid ELSE additional END,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at FROM character_items WHERE character_id=?1 AND (?2 OR space=3) ORDER BY space,slot")?
            .query_map(params![stored.id,entering],|row|Ok((row.get::<_,u8>(0)?,inventory_item(row)?,row.get::<_,u32>(11)?,row.get::<_,i64>(12)?,row.get::<_,i64>(13)?)))?
            .collect::<crate::db::Result<Vec<_>>>()?;

        let now = crate::avatar::now()?;
        let monarch = crate::premium::active(db, stored.id, dnf_pvf::equipment::MONARCH)?;
        let mut active = Vec::new();
        for (space, mut item, look, acquired, expires) in inventory {
            if let Some(a) = self
                .equipment
                .0
                .get(&item.id)
                .and_then(|e| e.avatar.as_ref())
            {
                let end = crate::avatar::deadline(&a.integers, acquired, expires)?;
                if end != 0 && end <= now {
                    continue;
                }
                item.additional = crate::avatar::remaining_seconds(end, now);
            }
            let end = self.stack_deadline(item.id, acquired, expires)?;
            if end != 0 && end <= now {
                continue;
            }
            self.check_item(&stored.character, space, &item, look, monarch)
                .with_context(|| {
                    format!(
                        "character {} space {space} slot {} item {}",
                        stored.id, item.slot, item.id
                    )
                })?;
            active.push((space, item, look));
        }
        Ok(active)
    }

    /// 物品类型由 PVF 注册决定。只有穿戴行检查角色职业与等级，仓库存放不视为穿戴。
    pub(super) fn check_item(
        &self,
        character: &wire::Character,
        space: u8,
        item: &Item,
        look: u32,
        monarch: bool,
    ) -> Result<()> {
        ensure!(
            matches!(space, 0 | 1 | 2 | 3 | 7),
            "unknown inventory space"
        );
        let Some(equ) = self.equipment.0.get(&item.id) else {
            ensure!(
                matches!(space, 0 | 2 | 7)
                    && self.stackables.contains(&item.id)
                    && look == 0
                    && item.avatar_sockets.is_empty(),
                "unregistered or misplaced item"
            );
            let stk = self.equipment.1.stackables.get(&item.id).context("missing STK")?;
            if space == 7 || matches!(stk.kind.as_str(), "[feed]" | "[creature]")
                || stk.material.is_some() || self.equipment.1.jewels.contains_key(&item.id)
            {
                let dest = dnf_game::inventory::stackable_destination(stk)?;
                ensure!(
                    (space == 2 || dest.accepts(space, item.slot))
                        && (1..=dest.stack_limit).contains(&item.additional),
                    "invalid inventory stack"
                );
            }
            return Ok(());
        };
        ensure!(
            item.avatar_sockets.is_empty()
                || (equ.avatar.is_some() && item.avatar_sockets.len() == 30),
            "invalid avatar sockets"
        );
        self.equipment.1.enchanter.resolve(equ.slot, item.enchant)?;
        if let Some(a) = &equ.avatar {
            self.equipment
                .1
                .validate(a, item.durability, &item.avatar_sockets)?;
        }
        match space {
            0 => ensure!(
                (9..19).contains(&equ.slot),
                "invalid main inventory equipment"
            ),
            1 => ensure!(
                equ.avatar.is_some() && item.slot <= 104,
                "invalid avatar inventory"
            ),
            3 => {
                if equ.slot == 19 {
                    ensure!(equ.parameters.as_ref().and_then(|p| p.sub_type) == Some(0),
                        "creature egg cannot be equipped");
                }
                dnf_game::inventory::check_worn(
                    equ,
                    item.slot,
                    character.job,
                    self.equipment
                        .1
                        .premium
                        .equip_level(equ.slot, character.level, monarch),
                )?;
            }
            7 => ensure!(
                dnf_game::inventory::destination(&self.equipment, &self.archive, item.id)?
                    .accepts(space, item.slot),
                "invalid creature inventory"
            ),
            _ => {}
        }
        if look != 0 {
            let visual = self.equipment.get(look)?;
            ensure!(
                equ.clear_avatar() && equ.slot == visual.slot && !visual.clear_avatar(),
                "incompatible avatar look"
            );
            if space == 3 {
                self.equipment.visual(item.id, look, character.job)?;
            }
        }
        Ok(())
    }

    /// 同一个角色资料装载过程生成完整通知快照，发送次序沿用 SELECT 回应后的原同步流程。
    pub fn player_frames(
        &mut self,
        stored: &mut Stored,
        actor_id: u16,
        phase:crate::stamina::Phase,
    ) -> Result<(Vec<Frame>, u32, i64, crate::stamina::Status)> {
        let job = stored.character.job;
        self.load_character_document(job)?;
        let document = &self.character_documents[&job];
        let transaction = self.database.unchecked_transaction()?;
        // 清除到期物品与生成首次穿戴、属性和库存快照共同提交。
        let next_expiry = self.expire(&transaction, stored.id)?.0;
        transaction.insert_if_absent("INSERT INTO account_currency(account_id) SELECT account_id FROM characters WHERE character_id=?1",[stored.id])?;
        // 选角已确认没有其他租约。断线收摊若曾回滚，须先回收旧托管，不能混入新建摊位。
        let (cera, unsold): (u32, bool) = transaction.query_row(
            "SELECT cera,EXISTS(SELECT 1 FROM private_store_items WHERE character_id=?1)
             FROM account_currency JOIN characters USING(account_id) WHERE character_id=?1",
            [stored.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if unsold {
            crate::private_store::recover_owner(&transaction, stored.id)?;
        }
        Self::initialize_progress(&transaction, stored, document)?;
        Self::read_growth(&transaction, stored)?;
        self.progression.add_experience(&transaction, stored, 0)?;
        self.return_equipment(&transaction,stored.id,stored.character.level)?;
        let (_,restored)=self.reconcile_skills(&transaction,stored.id,stored.character.level)?;
        let status = crate::stamina::update(
            &transaction,
            stored.id,
            phase,
            crate::avatar::now()?,
        )?;
        let creatures = self.ensure_creature_inventory(&transaction, stored.id)?;
        // 先补齐并修正技能槽，确保首次 USERINFO 1 和随后通知 19 读取同一份槽位。
        let info = self.load_skill_info(&transaction, stored.id, stored.character.job, document, true)?;
        let mut frames = self.character_frames(&transaction, stored, actor_id, document, true)?;
        if let Some(list) = creatures {
            frames.insert(0, list);
        }
        match crate::enchant::expert(&transaction, stored.id)?.0 {
            0 => {}
            3 => frames.push(crate::production::machine_info(&transaction,stored.id)?),
            _ => frames.push(crate::enchant::recipes(&transaction,stored.id)?),
        }
        frames.push(Frame {
            kind: 0,
            opcode: wire::skill::SKILL_INFO,
            body: info.body()?,
        });
        if restored {frames.push(crate::premium::lethe_notice(1));}
        if let Some(guild)=crate::guild::notice(&transaction,stored.id)? {
            frames.push(crate::guild::grade_notice(&transaction,stored.id)?);
            frames.push(guild);
            frames.extend(crate::power::agit_info(&transaction, stored.id)?);
        }
        if stored.character.level >= self.favor.settings.begin {
            frames.extend(crate::npc::initial(&transaction,stored.id,&self.favor)?);
        }
        transaction.commit()?;
        Ok((frames, cera, next_expiry, status))
    }

    /// 在线重算沿用已有槽号，只补齐没有位置的技能。
    pub(super) fn skill_info(
        &self,
        tx: &crate::db::Transaction<'_>,
        stored: &Stored,
        document: &dnf_pvf::character::Document,
    ) -> Result<wire::skill::SkillInfo> {
        self.load_skill_info(tx, stored.id, stored.character.job, document, false)
    }

    /// 选角时修复旧版跨分类交换遗留的错页主动技能，保留快捷键和同页的自定义排序。
    fn load_skill_info(
        &self,
        tx: &crate::db::Transaction<'_>,
        character_id: i64,
        job: u8,
        document: &dnf_pvf::character::Document,
        repair_pages: bool,
    ) -> Result<wire::skill::SkillInfo> {
        use anyhow::Context;
        use dnf_game::skill::{SkillDataTables, SkillDocuments, SkillType, slots};
        let mut info = wire::skill::SkillInfo {
            sp: tx.query_row(
                "SELECT skill_points FROM character_progress WHERE character_id=?1",
                [character_id],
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
        let mut rows = query.query([character_id])?;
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
        if !missing.is_empty()
            || repair_pages && info.skills.iter().any(|r| slots::panel_page(r[0]).is_some())
        {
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
            let mut docs = SkillDocuments::for_job(&self.archive, job.into())?
                .context("job skill list missing")?;
            let mut load = |id: u8| -> Result<SkillDataTables> {
                SkillDataTables::from_document(docs.get(id.into())?, job.into(), 0)
            };
            if repair_pages {
                for [slot, id, _] in &mut info.skills {
                    let Some(page) = slots::panel_page(*slot) else { continue };
                    if *id >= dnf_protocol::skill::GUILD_SKILL_FIRST { continue; }
                    let data = load(*id)?;
                    if data.skill_type != SkillType::Active || slots::panel_class(*id, &data) == page {
                        continue;
                    }
                    // 满页时保留原位置，不能覆盖其他技能或阻断选角。
                    let Ok(next) = slots::allocate_panel_slot(*id, &data, &occupied) else {
                        continue;
                    };
                    tx.execute("UPDATE character_skill_slots SET slot_index=?1 WHERE character_id=?2 AND skill_id=?3",
                        params![next, character_id, *id])?;
                    occupied[usize::from(*slot)] = false;
                    occupied[usize::from(next)] = true;
                    *slot = next;
                }
            }
            for (id, level) in missing {
                let slot = slots::allocate_slot(id, &load(id)?, &occupied)?;
                occupied[usize::from(slot)] = true;
                tx.execute("INSERT INTO character_skill_slots(character_id,skill_id,slot_index) VALUES(?1,?2,?3)",
                    params![character_id,id,slot])?;
                info.skills.push([slot, id, level]);
            }
        }
        for [id,n] in crate::guild::skills(tx,character_id)? {
            let slot = dnf_protocol::skill::guild_skill_slot(id).context("invalid guild skill")?;
            info.skills.push([slot, id, n]);
        }
        info.validate()?;
        info.skills.sort_by_key(|row| row[0]);
        Ok(info)
    }

    /// 跨频道公会技能变更只重读目标自己的技能槽与 SP，不借用会长的职业或技能栏。
    pub(super) fn guild_skill_frame(&mut self, id: i64) -> Result<Frame> {
        let job = self.database.query_row("SELECT job FROM characters WHERE character_id=?1", [id], |r| r.get(0))?;
        self.load_character_document(job)?;
        let tx = self.database.unchecked_transaction()?;
        let info = self.load_skill_info(&tx, id, job, &self.character_documents[&job], false)?;
        tx.commit()?;
        Ok(crate::town_presence::notification(wire::skill::SKILL_INFO, info.body()?))
    }

    /// 对应 MoveSkillSlot 的事务交换，面板与快捷栏共用唯一槽号，公会保留区不参与。
    pub fn move_skill_slot(&mut self, id: i64, [from, to]: [u8; 2]) -> Result<bool> {
        if !self.leases.contains(&id)
            || ![from, to]
                .iter()
                .all(|v| wire::skill::movable_slot(*v))
        {
            return Ok(false);
        }
        let tx = self
            .database
            .unchecked_transaction()?;
        // 零级记录不显示，但仍受唯一键约束。移动到该空位时也要换走旧记录。
        use crate::db::OptionalExtension;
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
    pub(super) fn read_growth(
        transaction: &crate::db::Transaction<'_>,
        stored: &mut Stored,
    ) -> Result<bool> {
        let (level, growth) = transaction
            .prepare_cached("SELECT level,grow_type FROM characters WHERE character_id=?1")?
            .query_row([stored.id], |row| {
                Ok((row.get::<_, u8>(0)?, row.get::<_, u8>(1)?))
            })?;
        ensure!(
            (1..=127).contains(&level) && growth & 15 < 5 && growth >> 4 <= 2
                && (growth >> 4 == 0 || growth & 15 != 0),
            "invalid stored character growth"
        );
        let character = &mut stored.character;
        let changed = (character.level, character.growth) != (level, growth);
        character.level = level;
        character.growth = growth;
        Ok(changed)
    }

    /// 入场和在线重算共享原紧凑记录和通知顺序，动态更新只查询穿戴空间。
    pub(super) fn character_frames(
        &self,
        transaction: &crate::db::Transaction<'_>,
        stored: &Stored,
        actor_id: u16,
        document: &dnf_pvf::character::Document,
        entering: bool,
    ) -> Result<Vec<Frame>> {
        let (experience,gold,coins,win_points,skill_points,stamina,cargo_capacity)=transaction.query_row(
            "SELECT experience,gold,revival_coins,win_points,skill_points,stamina,cargo_capacity FROM character_progress WHERE character_id=?1",[stored.id],
            |row|Ok((row.get::<_,u32>(0)?,row.get::<_,u32>(1)?,row.get::<_,u32>(2)?,row.get::<_,u32>(3)?,row.get::<_,u16>(4)?,row.get::<_,u8>(5)?,row.get::<_,u16>(6)?)))?;
        // 所有身份快照（包括换装和升级后的刷新）在决斗频道使用满体力，不修改数据库。
        let stamina=if self.channels.connected.lock().unwrap().get(&actor_id).is_some_and(|&number|self.channels.pvp(number)){
            100
        }else{stamina};
        let inventory = self.inventory(transaction, stored, entering)?;
        // CharacterStore.ReadSkills 按树和槽位读取，BuildCharacterDetails 跳过零级，最后追加公会技能。
        let mut skills=transaction.prepare("SELECT skill_id,level FROM character_skills
            LEFT JOIN character_skill_slots USING(character_id,skill_id)
            WHERE character_id=?1 AND level>0 ORDER BY slot_index,skill_id")?
            .query_map([stored.id],|row|Ok([row.get::<_,u8>(0)?,row.get::<_,u8>(1)?]))?.collect::<crate::db::Result<Vec<_>>>()?;
        skills.extend(crate::guild::skills(transaction,stored.id)?);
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
        let appearance = inventory
            .iter()
            .filter(|(space, _, _)| *space == 3)
            .map(|(_, item, look)| appearance(item, *look))
            .collect::<Vec<_>>();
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
        // BuildCurrentCharacterInfo 只下发实际出战实例的装备号，与详情中的等级来自同一查询。
        let creature = self.creature(transaction, stored.id)?;
        let (expert_job, expert_experience) = crate::enchant::expert(transaction, stored.id)?;
        // 先发送同时携带等级和转职的身份，避免按旧转职和新等级临时钳制 HP。
        frames.push(Frame {
            kind: 0,
            opcode: wire::USERINFO,
            body: CurrentCharacterInfo::body_with_profile(
                actor_id,
                &stored.character,
                &appearance,
                stamina,
                crate::SERVER_GROUP,
                wire::player::PublicProfile {
                    private_store_enabled: crate::private_store::enabled(transaction, stored.id)?,
                    guild: public_guild(transaction, stored.id)?,
                    join_power: self.world.fighters.lock().unwrap().contains_key(&stored.id),
                    blacklist_points: crate::blacklist::points(transaction, stored.id)?,
                    expert_job,
                    expert_experience,
                    creature_item: creature.map_or(0, |pet| pet.item),
                    creature_alive: creature.is_some_and(|pet| pet.fed),
                    creature_name: self.creature_name(transaction, creature)?,
                    disguise: stored.public_disguise(),
                    ..Default::default()
                },
            )?,
        });
        let progress = Progress::new(stored.character.level, experience, skill_points, win_points);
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
        let mut stats = CharacterStats::new(record.wire(stamina))?;
        crate::experience::install_stones(transaction, stored.id, &mut stats)?;
        let details = CharacterDetails {
            actor_id,
            experience,
            stats,
            equipment,
            skills,
            creature_level: creature.map_or(0, |pet| pet.level),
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

/// 角色列表和 USERINFO0 使用相同的已验证槽位、外观和紧凑属性。
fn appearance(item: &Item, look: u32) -> wire::Appearance {
    wire::Appearance {
        slot: item.slot as u8,
        item: item.id,
        attribute: ((item.attribute & 31) << 1) | u8::from(item.enhance_type != 0),
        look,
        enchant: item.enchant,
    }
}
