//! 角色入场数据：持久化库存与进度、原紧凑属性记录及原生通知同步。
use crate::{Store, Stored};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    self as wire, Frame,
    inventory::{Item, ItemList, Progress},
    player::{CharacterDetails, CharacterStats, CurrentCharacterInfo, EquippedItem},
};
use crate::db::params;

/// 建立持久化表。旧角色补建进度时胜点仍为零，新角色只在建角事务中领取初始胜点。
pub fn schema(database: &crate::db::Connection) -> Result<()> {
    database.execute_batch("CREATE TABLE IF NOT EXISTS character_progress(
        character_id INTEGER PRIMARY KEY REFERENCES characters(character_id) ON DELETE CASCADE,
        experience INTEGER NOT NULL DEFAULT 0,gold INTEGER NOT NULL DEFAULT 0,revival_coins INTEGER NOT NULL DEFAULT 0,
        win_points INTEGER NOT NULL DEFAULT 0,skill_points INTEGER NOT NULL DEFAULT 0,stamina INTEGER NOT NULL DEFAULT 100,
        cargo_capacity INTEGER NOT NULL DEFAULT 8,sp_awarded_level INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS character_permanent_items(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        item_id INTEGER NOT NULL,effect INTEGER NOT NULL,amount INTEGER NOT NULL CHECK(amount>0),
        used_count INTEGER NOT NULL CHECK(used_count>0),PRIMARY KEY(character_id,item_id));
        CREATE TABLE IF NOT EXISTS tower_records(
            character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
            dungeon INTEGER NOT NULL,floor INTEGER NOT NULL,milliseconds INTEGER NOT NULL,PRIMARY KEY(character_id,dungeon));
        CREATE TABLE IF NOT EXISTS tower_reward_runs(
            run INTEGER PRIMARY KEY AUTOINCREMENT,character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
            dungeon INTEGER NOT NULL,awarded INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS dungeon_permissions(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        dungeon_id INTEGER NOT NULL,difficulty INTEGER NOT NULL,PRIMARY KEY(character_id,dungeon_id));
        CREATE TABLE IF NOT EXISTS character_entry_usage(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        entry_group INTEGER NOT NULL CHECK(entry_group>0),game_day INTEGER NOT NULL,
        used_count INTEGER NOT NULL CHECK(used_count>=0),PRIMARY KEY(character_id,entry_group));
        CREATE TABLE IF NOT EXISTS account_currency(
        account_id INTEGER PRIMARY KEY REFERENCES accounts(account_id) ON DELETE CASCADE,cera INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS character_items(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        space INTEGER NOT NULL,slot INTEGER NOT NULL,item_id INTEGER NOT NULL,additional INTEGER NOT NULL DEFAULT 1,
        attribute INTEGER NOT NULL DEFAULT 0,durability INTEGER NOT NULL DEFAULT 0,sealed INTEGER NOT NULL DEFAULT 0,
        enchant INTEGER NOT NULL DEFAULT 0,enhance_type INTEGER NOT NULL DEFAULT 0,enhance_value INTEGER NOT NULL DEFAULT 0,
        avatar_sockets BLOB NOT NULL DEFAULT X'',look INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(character_id,space,slot));
        CREATE TABLE IF NOT EXISTS character_timed_items(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        item_id INTEGER NOT NULL,kind INTEGER NOT NULL,group_id INTEGER NOT NULL,expires_at INTEGER NOT NULL,
        PRIMARY KEY(character_id,item_id,kind));
        CREATE TABLE IF NOT EXISTS character_expert_giveups(
        character_id INTEGER PRIMARY KEY REFERENCES characters(character_id) ON DELETE CASCADE,
        count INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS character_expert_jobs(
        character_id INTEGER PRIMARY KEY REFERENCES characters(character_id) ON DELETE CASCADE,
        job INTEGER NOT NULL,experience INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS character_disjoint_machines(
        character_id INTEGER PRIMARY KEY REFERENCES character_expert_jobs(character_id) ON DELETE CASCADE,
        level INTEGER NOT NULL, endurance INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS character_expert_recipes(
        character_id INTEGER NOT NULL REFERENCES character_expert_jobs(character_id) ON DELETE CASCADE,
        recipe INTEGER NOT NULL,PRIMARY KEY(character_id,recipe));
        CREATE TABLE IF NOT EXISTS character_skills(
        character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
        skill_id INTEGER NOT NULL,level INTEGER NOT NULL,PRIMARY KEY(character_id,skill_id));
        CREATE TABLE IF NOT EXISTS character_skill_slots(
        character_id INTEGER NOT NULL,skill_id INTEGER NOT NULL,slot_index INTEGER NOT NULL,
        PRIMARY KEY(character_id,skill_id),UNIQUE(character_id,slot_index),
        FOREIGN KEY(character_id,skill_id) REFERENCES character_skills(character_id,skill_id) ON DELETE CASCADE);")?;
    crate::item_attr::schema(database)?;
    // 旧库只有可用余额，不能从余额反推已发等级。保留现有等级，选角时再补齐遗漏区间。
    if !database
        .prepare(
            "SELECT 1 FROM pragma_table_info('character_progress') WHERE name='sp_awarded_level'",
        )?
        .exists([])?
    {
        let tx = database.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE character_progress ADD COLUMN sp_awarded_level INTEGER NOT NULL DEFAULT 0;
            UPDATE character_progress SET sp_awarded_level=(SELECT level FROM characters
            WHERE characters.character_id=character_progress.character_id);",
        )?;
        tx.commit()?;
    }
    for column in ["acquired_at", "expires_at", "creature_uid"] {
        let exists: bool = database.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('character_items') WHERE name=?1)",
            [column],
            |r| r.get(0),
        )?;
        if !exists {
            database.execute_batch(&format!(
                "ALTER TABLE character_items ADD COLUMN {column} INTEGER NOT NULL DEFAULT 0"
            ))?;
        }
    }
    database.execute_batch("CREATE TRIGGER IF NOT EXISTS item_acquired AFTER INSERT ON character_items WHEN NEW.acquired_at=0 BEGIN
        UPDATE character_items SET acquired_at=unixepoch() WHERE rowid=NEW.rowid; END;
        UPDATE character_items SET acquired_at=unixepoch() WHERE acquired_at=0;")?;
    Ok(())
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
        let created = tx.execute(
            "INSERT INTO character_progress(character_id,win_points) VALUES(?1,?2)
             ON CONFLICT(character_id) DO NOTHING",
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
        let inventory=db.prepare("SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at FROM character_items WHERE character_id=?1 AND (?2 OR space=3) ORDER BY space,slot")?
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
                item.additional = if end == 0 {
                    0
                } else {
                    (end - now).min(i64::from(i32::MAX)) as u32
                };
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
            if stk.material.is_some() || self.equipment.1.jewels.contains_key(&item.id) {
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
            7 => ensure!(equ.slot >= 19, "invalid creature inventory"),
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
        transaction.execute("INSERT OR IGNORE INTO account_currency(account_id) SELECT account_id FROM characters WHERE character_id=?1",[stored.id])?;
        let cera=transaction.query_row("SELECT cera FROM account_currency JOIN characters USING(account_id) WHERE character_id=?1",[stored.id],|row|row.get::<_,u32>(0))?;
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
        let mut frames = self.character_frames(&transaction, stored, actor_id, document, true)?;
        match crate::enchant::expert(&transaction, stored.id)?.0 {
            0 => {}
            3 => frames.push(crate::production::machine_info(&transaction,stored.id)?),
            _ => frames.push(crate::enchant::recipes(&transaction,stored.id)?),
        }
        let info = self.load_skill_info(&transaction, stored, document, true)?;
        frames.push(Frame {
            kind: 0,
            opcode: wire::skill::SKILL_INFO,
            body: info.body()?,
        });
        if restored {frames.push(crate::premium::lethe_notice(1));}
        if let Some(guild)=crate::guild::notice(&transaction,stored.id)? {
            frames.push(crate::guild::grade_notice(&transaction,stored.id)?);
            frames.push(guild);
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
        self.load_skill_info(tx, stored, document, false)
    }

    /// 选角时修复旧版跨分类交换遗留的错页主动技能，保留快捷键和同页的自定义排序。
    fn load_skill_info(
        &self,
        tx: &crate::db::Transaction<'_>,
        stored: &Stored,
        document: &dnf_pvf::character::Document,
        repair_pages: bool,
    ) -> Result<wire::skill::SkillInfo> {
        use anyhow::Context;
        use dnf_game::skill::{SkillDataTables, SkillType, slots};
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
            let lists = numbered_paths(&self.archive.read("skill/skilllist.lst")?)?;
            let list = lists
                .get(&u32::from(stored.character.job))
                .context("job skill list missing")?;
            let paths = numbered_paths(&self.archive.read(&format!("skill/{list}"))?)?;
            let load = |id: u8| -> Result<SkillDataTables> {
                let path = paths.get(&u32::from(id)).context("unknown learned skill")?;
                let source = dnf_pvf::skill::SkillDocument::parse(
                    &self.archive.read(&format!("skill/{path}"))?,
                )?;
                SkillDataTables::from_document(&source, usize::from(stored.character.job), 0)
            };
            if repair_pages {
                for [slot, id, _] in &mut info.skills {
                    let Some(page) = slots::panel_page(*slot) else { continue };
                    if *id >= 200 { continue; }
                    let data = load(*id)?;
                    if data.skill_type != SkillType::Active || slots::panel_class(*id, &data) == page {
                        continue;
                    }
                    // 满页时保留原位置，不能覆盖其他技能或阻断选角。
                    let Ok(next) = slots::allocate_panel_slot(*id, &data, &occupied) else {
                        continue;
                    };
                    tx.execute("UPDATE character_skill_slots SET slot_index=?1 WHERE character_id=?2 AND skill_id=?3",
                        params![next, stored.id, *id])?;
                    occupied[usize::from(*slot)] = false;
                    occupied[usize::from(next)] = true;
                    *slot = next;
                }
            }
            for (id, level) in missing {
                let slot = slots::allocate_slot(id, &load(id)?, &occupied)?;
                occupied[usize::from(slot)] = true;
                tx.execute("INSERT INTO character_skill_slots(character_id,skill_id,slot_index) VALUES(?1,?2,?3)",
                    params![stored.id,id,slot])?;
                info.skills.push([slot, id, level]);
            }
        }
        for [id,n] in crate::guild::skills(tx,stored.id)? {
            anyhow::ensure!((200..=211).contains(&id),"invalid guild skill");
            info.skills.push([204+(id-200),id,n]);
        }
        info.validate()?;
        info.skills.sort_by_key(|row| row[0]);
        Ok(info)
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
            .transaction_with_behavior(crate::db::TransactionBehavior::Immediate)?;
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
        let document = self
            .character_documents
            .get(&stored.character.job)
            .context("missing selected CHR")?;
        let mut frames = self.character_frames(&transaction, stored, actor_id, document, false)?;
        let info = self.skill_info(&transaction, stored, document)?;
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
        let mut skills=transaction.prepare("SELECT skill_id,level FROM character_skills WHERE character_id=?1 ORDER BY skill_id")?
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
        // 先发送同时携带等级和转职的身份，避免按旧转职和新等级临时钳制 HP。
        frames.push(Frame {
            kind: 0,
            opcode: wire::USERINFO,
            body: CurrentCharacterInfo::town_body(
                actor_id,
                &stored.character,
                &appearance,
                stamina,
                crate::SERVER_GROUP,
                crate::enchant::expert(transaction, stored.id)?,
                stored.public_disguise(),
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
            creature_level: self
                .creature(transaction, stored.id)?
                .map_or(0, |pet| pet.level),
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
