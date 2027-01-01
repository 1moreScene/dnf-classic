//! GuildRegistry 邀请应答，CharacterStore.ChangeGuildMember 与 BroadcastGuildDisband 的权限、事务和通知。
use super::*;

impl Store {
    /// 参战、解散和退会都先持有公会锁。只检查当前参战席位，整场积分中还包含已退战的成员。
    fn guild_fighting(&self, guild: i64, member: Option<i64>) -> bool {
        let active = self.world.fighters.lock().unwrap();
        match member {
            Some(id) => active.get(&id).is_some_and(|f| f.guild == guild),
            None => active.values().any(|f| f.guild == guild),
        }
    }

    /// 只撤销该公会发出的旧邀请，不触及已向同一角色发出的其他公会邀请。
    fn cancel_guild_invites(&self, guild: i64, inviter: Option<i64>) {
        self.world
            .invites
            .lock()
            .unwrap()
            .retain(|_, inv| inv.guild != guild || inviter.is_some_and(|id| inv.source != id));
    }

    /// 有技能的公会在离会后补同步本人技能表，个人 SP、职业和快捷栏都来自目标本人。
    fn guild_removed(&mut self, id: i64, has_skills: bool, event: &Frame) -> Result<Vec<Frame>> {
        let mut frames = vec![event.clone()];
        if has_skills {
            frames.push(self.guild_skill_frame(id)?);
        }
        frames.push(notification(GUILD_MEMBER_GRADE, vec![5]));
        Ok(frames)
    }
}

impl Session {
    /// 会长聊天指令允许全员解散。先核验会长和收件租约，提交级联删除后才广播 61 与 139。
    pub(crate) fn disband_guild(&mut self, store: &mut Store) -> Result<Option<&'static str>> {
        let denied = Some("只有公会会长才能解散公会。");
        let Some(id) = self.item_owner(store) else {
            return Ok(denied);
        };
        let tx = store.database.unchecked_transaction()?;
        let Some(guild) = tx
            .query_row(
                "SELECT guild_id FROM guild_members JOIN guild_state USING(guild_id)
             WHERE character_id=?1 AND grade=1 AND master=?1",
                [id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(denied);
        };
        if store.guild_fighting(guild, None) || !storage::empty(&tx, guild)? {
            return Ok(Some("当前状态无法解散公会。"));
        }
        let has_skills = !skills(&tx, id)?.is_empty();
        let roster = Roster::load(store, guild)?;
        if tx.execute("DELETE FROM guilds WHERE guild_id=?1", [guild])? != 1 {
            return Ok(denied);
        }
        tx.commit()?;
        store.cancel_guild_invites(guild, None);
        let event = notification(GUILD_DISMISS, vec![]);
        for (member, grade, out) in roster.online() {
            let frames = store.guild_removed(member, has_skills && grade != 0, &event)?;
            out.patch_guild(frames, Some(PublicGuild::default()));
        }
        Ok(None)
    }
}

impl Session {
    /// GuildRegistry 绑定邀请双方的在线租约。拒绝时只通知邀请者，接受时重新校验后入会。
    pub(crate) fn guild_social(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        let fail = |code| Ok(Some(vec![0, code]));
        let Some(id) = self.item_owner(store) else {
            return fail(3);
        };
        let db = &store.database;
        let mut r = Reader::new(&f.body);
        let now = std::time::Instant::now();
        store
            .world
            .invites
            .lock()
            .unwrap()
            .retain(|_, v| now < v.expires);
        let name = &self
            .selected
            .as_ref()
            .context("missing guild actor")?
            .character
            .name;
        if f.opcode == REPLY_GUILD_INVITE {
            let Ok(yes @ 0..=1) = r.u8() else {
                return fail(3);
            };
            if r.padding().is_err() {
                return fail(3);
            }
            let Some(inv) = store.world.invites.lock().unwrap().remove(&id) else {
                return fail(103);
            };
            // 取出后再锁定受邀公会。邀请目录不参与 SQL 等待。
            let key = store.world.guilds.key(inv.guild);
            let _guard = key.lock().map_err(|_| anyhow::anyhow!("guild poisoned"))?;
            let Some((_, _, recipient)) = store.world.recipient(inv.source) else {
                return fail(103);
            };
            if std::time::Instant::now() >= inv.expires
                || !inv.sender.same(&recipient)
                || !self
                    .outbox
                    .as_ref()
                    .is_some_and(|out| out.same(&inv.recipient))
            {
                return fail(103);
            }
            let mut b = vec![yes];
            if yes == 1 {
                let tx = db.unchecked_transaction()?;
                let e = invite_error(&tx, inv.guild, inv.source, id)?;
                if e != 0 {
                    recipient.queue(&crate::town_presence::notification(
                        GUILD_INVITATION_RESULT,
                        vec![e],
                    ));
                    return fail(e);
                }
                tx.execute(
                    "INSERT INTO guild_members(character_id,guild_id,grade,joined_at) VALUES(?1,?2,0,UNIX_TIMESTAMP())",
                    params![id, inv.guild],
                )?;
                tx.commit()?;
            }
            wire_name(&mut b, name)?;
            recipient.queue(&crate::town_presence::notification(
                GUILD_INVITATION_RESULT,
                b,
            ));
            if yes == 0 {
                return Ok(None);
            }
            let roster = Roster::load(store, inv.guild)?;
            let public = crate::player_store::public_guild(db, id)?;
            // CharacterStore.Records 以职位 0 入会，不装入个人技能。70 仍包含公会技能列表。
            updates.extend(self.guild_identity(&public)?);
            updates.push(notification(GUILD_MEMBER_GRADE, vec![0]));
            updates.extend(notice(&store.database, id)?);
            updates.extend(crate::power::agit_info(&store.database, id)?);
            self.install_updates(store, updates)?;
            for (member, grade, out) in roster.online() {
                if member != id {
                    out.patch(vec![notification(GUILD_MEMBER_GRADE, vec![grade])]);
                }
            }
            roster.broadcast(None)?;
            return Ok(Some(vec![1]));
        }
        let Some((guild, grade)) = membership(db, id)? else {
            if matches!(f.opcode, CALL_GUILD_MEMBERS | CALL_GUILD_ALL_MEMBERS) {
                return Ok(Some(vec![0]));
            }
            return fail(34);
        };
        if matches!(f.opcode, CALL_GUILD_MEMBERS | CALL_GUILD_ALL_MEMBERS) {
            if r.padding().is_err() {
                return fail(3);
            }
            let all = f.opcode == CALL_GUILD_ALL_MEMBERS;
            if let Some(out) = &self.outbox {
                out.set_guild_roster_all(all);
            }
            let roster = Roster::load(store, guild)?;
            let exp = db.query_row(
                "SELECT experience FROM guild_state WHERE guild_id=?1",
                [guild],
                |r| r.get::<_, u32>(0),
            )?;
            if self
                .loading_data
                .as_ref()
                .and_then(|p| p.guild.as_ref())
                .is_some_and(|g| g.experience != exp)
            {
                updates.push(grade_notice(db, id)?);
                updates.extend(notice(db, id)?);
                self.install_updates(store, updates)?;
            }
            updates.extend(roster.pages(all)?);
            return Ok(None);
        }
        if f.opcode == WRITE_GUILD_MEMBER_MEMO {
            // 9E5993 不含成员编号，只能修改当前选角的备注。43790D 用姓名定位名册中的行。
            let Ok(memo) = r.gbk_string(20) else {
                return fail(108);
            };
            let Ok(raw) = memo_bytes(&memo) else {
                return fail(108);
            };
            if r.padding().is_err() {
                return fail(108);
            }
            let mut body = vec![];
            wire_name(&mut body, name)?;
            dnf_protocol::put_string(&mut body, &raw);
            let frame = notification(GUILD_MEMBER_MEMO, body);
            let tx = db.unchecked_transaction()?;
            if tx.execute(
                "UPDATE guild_members SET memo=?3 WHERE character_id=?1 AND guild_id=?2",
                params![id, guild, memo],
            )? != 1
            {
                return fail(34);
            }
            let roster = Roster::load(store, guild)?;
            tx.commit()?;
            for (member, _, out) in roster.online() {
                if member != id {
                    out.queue(&frame);
                }
            }
            updates.push(frame);
            return Ok(Some(vec![1]));
        }
        if f.opcode == NOTIFY_MESSAGE_TO_GUILD {
            let Ok(message) = r.gbk_string(100) else {
                return fail(108);
            };
            if message_bytes(&message).is_err() || r.padding().is_err() {
                return fail(108);
            }
            if !matches!(grade, 1 | 2) {
                return fail(36);
            }
            let tx = db.unchecked_transaction()?;
            tx.execute("INSERT INTO guild_messages VALUES(?1,?2) ON DUPLICATE KEY UPDATE message=VALUES(message)",params![guild,message])?;
            let roster = Roster::load(store, guild)?;
            tx.commit()?;
            // 153 独立广播，保留有长度前缀的原公告字节，去除命令尾部对齐填充。
            let length = u32::from_le_bytes(f.body[..4].try_into()?) as usize;
            let frame = notification(GUILD_MESSAGE, f.body[..4 + length].to_vec());
            for (member, _, out) in roster.online() {
                if member != id {
                    out.patch(vec![frame.clone()]);
                }
            }
            updates.push(frame);
            self.install_updates(store, updates)?;
            return Ok(Some(vec![1]));
        }
        let Ok(n) = r.gbk_string(29) else { return fail(3) };
        let next = if f.opcode == SET_SUB_GUILD_MASTER {
            let Ok(g) = r.u8() else { return fail(3) };
            g
        } else {
            1
        };
        if r.padding().is_err() {
            return fail(3);
        }
        let leave = f.opcode == REQUEST_GUILD_SECEDE && n.is_empty();
        if f.opcode != CALL_GUILD_INVITE && !leave && !matches!(grade, 1 | 2) {
            return fail(36);
        }
        let target_name = if leave { name } else { &n };
        let Some(target) = db
            .query_row(
                "SELECT character_id FROM characters WHERE name=?1",
                [target_name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        else {
            return fail(3);
        };
        let title = db.query_row("SELECT name FROM guilds WHERE guild_id=?1", [guild], |r| {
            r.get::<_, String>(0)
        })?;
        if f.opcode == CALL_GUILD_INVITE {
            let Some((_, _, recipient)) = store.world.recipient(target) else {
                return fail(3);
            };
            if store.world.invites.lock().unwrap().contains_key(&target) {
                return fail(35);
            }
            let error = invite_error(db, guild, id, target)?;
            if error != 0 {
                return fail(error);
            }
            let mut b = vec![];
            wire_name(&mut b, &title)?;
            wire_name(&mut b, name)?;
            let mut invites = store.world.invites.lock().unwrap();
            if invites.contains_key(&target) {
                return fail(35);
            }
            if !store
                .world
                .recipient(target)
                .is_some_and(|(_, _, out)| out.same(&recipient))
            {
                return fail(3);
            }
            let Some(sender) = self.outbox.clone() else {
                return fail(3);
            };
            if !recipient.queue(&notification(GUILD_INVITATION, b)) {
                return fail(3);
            }
            invites.insert(
                target,
                Invitation {
                    source: id,
                    sender,
                    recipient,
                    guild,
                    expires: now + std::time::Duration::from_secs(60),
                },
            );
            return Ok(Some(vec![1]));
        }
        let tx = db.unchecked_transaction()?;
        let Some((other, old)) = membership(&tx, target)? else {
            return fail(3);
        };
        if other != guild {
            return fail(3);
        }
        let mut b = vec![1];
        // TownSync 只在本人的技能列表确实发生变化时发送 19。任免 0 级成员会改变个人技能。
        let skills_changed = match f.opcode {
            REQUEST_GUILD_SECEDE => old != 0 && !skills(&tx, target)?.is_empty(),
            SET_SUB_GUILD_MASTER => (old == 0) != (next == 0) && !skills(&tx, id)?.is_empty(),
            _ => false,
        };
        let removed = store.world.recipient(target);
        let mut disband = false;
        if old == 1 {
            if !leave
                || !tx
                    .prepare("SELECT 1 FROM guild_state WHERE guild_id=?1 AND master=?2")?
                    .exists(params![guild, id])?
                || tx.query_row(
                    "SELECT count(*) FROM guild_members WHERE guild_id=?1",
                    [guild],
                    |r| r.get::<_, usize>(0),
                )? != 1
            {
                return fail(87);
            }
            disband = true;
        } else if !leave && target == id {
            return fail(85);
        }
        if f.opcode == REQUEST_GUILD_SECEDE {
            if !leave && old == 2 && grade != 1 {
                return fail(36);
            }
            b.push(if leave { 1 } else { 2 });
            wire_name(&mut b, &title)?;
            wire_name(&mut b, target_name)?;
            if disband {
                if store.guild_fighting(guild, None) || !storage::empty(&tx, guild)? {
                    return fail(87);
                }
                if tx.execute("DELETE FROM guilds WHERE guild_id=?1", [guild])? != 1 {
                    return fail(3);
                }
            } else if store.guild_fighting(guild, Some(target)) {
                return fail(36);
            } else if tx.execute(
                "DELETE FROM guild_members WHERE character_id=?1 AND guild_id=?2",
                params![target, guild],
            )? != 1
            {
                return fail(3);
            }
            tx.execute(
                "DELETE FROM character_guild_run WHERE character_id=?1",
                [target],
            )?;
        } else {
            if f.opcode == GUILD_MASTER_DELEGATE {
                if grade != 1 {
                    return fail(36);
                }
                if old != 2 {
                    return fail(86);
                }
                if tx.execute(
                    "UPDATE guild_state SET master=?1 WHERE guild_id=?2 AND master=?3",
                    params![target, guild, id],
                )?!=1 || tx.execute(
                    "UPDATE guild_members SET grade=3 WHERE character_id=?1 AND guild_id=?2 AND grade=1",
                    params![id,guild],
                )?!=1 {return fail(3);}
            } else {
                if next > 4 || next == 1 {
                    return fail(88);
                }
                if next == old {
                    return fail(101);
                }
                if (next == 2 || old == 2) && grade != 1 {
                    return fail(102);
                }
                if next == 2
                    && tx.query_row(
                        "SELECT count(*) FROM guild_members WHERE guild_id=?1 AND grade=2",
                        [guild],
                        |r| r.get::<_, usize>(0),
                    )? >= 5
                {
                    return fail(89);
                }
                b.push(0);
                wire_name(&mut b, target_name)?;
                b.push(next);
            }
            if tx.execute(
                "UPDATE guild_members SET grade=?1 WHERE character_id=?2 AND guild_id=?3 AND grade=?4",
                params![next, target, guild,old],
            )?!=1 {return fail(3);}
        }
        let roster = (!disband).then(|| Roster::load(store, guild)).transpose()?;
        tx.commit()?;
        let event = match f.opcode {
            SET_SUB_GUILD_MASTER => notification(GUILD_MEMBER_GRADE_CHANGED, vec![next]),
            GUILD_MASTER_DELEGATE => {
                let mut body = vec![];
                wire_name(&mut body, target_name)?;
                notification(GUILD_MASTER_CHANGED, body)
            }
            _ if disband => notification(GUILD_DISMISS, vec![]),
            _ => {
                let mut body = u32::try_from(guild)?.to_le_bytes().to_vec();
                body.extend(u32::try_from(target)?.to_le_bytes());
                body.extend_from_slice(&b[1..]);
                notification(GUILD_SECEDE, body)
            }
        };
        if f.opcode == REQUEST_GUILD_SECEDE {
            store.cancel_guild_invites(guild, (!disband).then_some(target));
            if let Some((_, _, out)) = removed {
                let frames = store.guild_removed(target, skills_changed, &event)?;
                if target == id {
                    out.set_guild_roster_all(false);
                    updates.extend(frames);
                    updates.extend(self.guild_identity(&PublicGuild::default())?);
                } else {
                    out.patch_guild(frames, Some(PublicGuild::default()));
                }
            }
        }
        if let Some(roster) = &roster {
            for (member, new_grade, out) in roster.online() {
                let mut frames = Vec::new();
                if f.opcode != SET_SUB_GUILD_MASTER || member == target {
                    frames.push(event.clone());
                }
                let delegate = f.opcode == GUILD_MASTER_DELEGATE;
                if delegate && member == target {
                    frames.push(notification(GUILD_MASTER_GRANTED, vec![]));
                }
                if member == target && f.opcode == SET_SUB_GUILD_MASTER && skills_changed {
                    frames.push(store.guild_skill_frame(member)?);
                }
                frames.push(notification(GUILD_MEMBER_GRADE, vec![new_grade]));
                if delegate && (member == target || member == id) {
                    frames.extend(notice(&store.database, member)?);
                }
                if member == id {
                    updates.extend(frames);
                } else {
                    out.patch(frames);
                }
            }
            roster.broadcast(None)?;
        }
        self.install_updates(store, updates)?;
        Ok(Some(b))
    }
}
