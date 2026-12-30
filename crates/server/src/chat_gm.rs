//! 仅本机开发频道编译。CHAT 只传命令文本，执行对象始终取自已登录会话。
use super::*;
use crate::town_presence::notification;
use dnf_protocol::chat::gm::{Command, Effect};
use dnf_pvf::quest::RewardType;
use crate::db::Transaction;
use std::net::IpAddr;

/// 局域网启动器仅为本次绑定的私网地址启用同机调试。部署映射和通配监听均不接受该授权。
pub(super) fn listener(
    host: IpAddr,
    advertised: Option<IpAddr>,
    development: Option<&str>,
) -> Option<IpAddr> {
    let local = host.is_loopback() && advertised.is_none_or(|ip| ip.is_loopback());
    let lan = advertised.is_none()
        && matches!(host, IpAddr::V4(v4) if v4.is_private())
        && development.and_then(|s| s.parse().ok()) == Some(host);
    (local || lan).then_some(host)
}

/// 只认 TLS 连接的 TCP 对端，不用客户端上报的 IP 或角色编号授权。
pub(super) fn permitted(listener: Option<IpAddr>, peer: IpAddr) -> bool {
    listener.is_some_and(|host| host == peer || (host.is_loopback() && peer.is_loopback()))
}

/// 回环、同机私网、其他设备和部署监听分别核验，测试不实际开放外部端口。
#[test]
fn gm_local_only() {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let local = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let remote = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    assert!(permitted(listener(local, None, None), local));
    assert!(permitted(listener(v6, None, None), v6));
    assert!(!permitted(listener(local, None, None), remote));
    assert!(!permitted(listener(local, Some(remote), None), local));
    let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2));
    let other = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 3));
    let enabled = |ip: IpAddr, mapped| listener(ip, mapped, Some(&ip.to_string()));
    assert!(permitted(enabled(lan, None), lan));
    assert!(!permitted(enabled(lan, None), other));
    assert!(!permitted(enabled(lan, Some(remote)), lan));
    assert!(!permitted(listener(lan, None, None), lan));
    assert!(!permitted(listener(lan, None, Some(&other.to_string())), lan));
    for ip in [remote, Ipv4Addr::UNSPECIFIED.into(), Ipv6Addr::UNSPECIFIED.into()] {
        assert!(enabled(ip, None).is_none());
    }
}

impl Session {
    /// 在频道锁内重新核对角色，避免换角、切频道或退图时借用旧租约。
    pub(super) fn chat_gm(
        &mut self,
        store: &mut Store,
        action: Command<'_>,
        out: &mut Vec<Frame>,
    ) -> Result<()> {
        use Command::*;
        let account = self.account.context("missing account")?;
        let mut row = self.selected.clone().context("missing character")?;
        let (id, actor) = (row.id, self.actor_id);
        ensure!(
            store.leases.contains(&id)
                && store.parties.connected_character(id) == Some((actor, self.channel)),
            "inactive character"
        );
        if let Kick(name) = action {
            return store.parties.gm_kick(actor, self.channel, name);
        }
        ensure!(
            store.parties.pvp_room(actor).is_none() && !store.channels.pvp(self.channel),
            "invalid scene"
        );
        if matches!(action, Kill | Revive | Score { .. }) {
            return self.gm_dungeon(store, action, out);
        }
        let town = self.item_owner(store) == Some(id);
        ensure!(town || matches!(action, Fatigue(_, false)), "not in town");
        match action {
            Move(town, area) => {
                ensure!(town != 8 && self.agit_origin.is_none(), "guild base");
                return self.enter_area(
                    store,
                    wire::town::AreaState {
                        actor_id: actor,
                        town,
                        area,
                        position: [300, 300],
                        direction: 1,
                    },
                    out,
                );
            }
            Quest(key, choice) => return self.gm_quest(store, key, choice, out),
            CompleteQuests => return self.gm_complete_quests(store, out),
            PrepareQuests => return self.gm_prepare_quests(store, out),
            _ => {}
        }
        let tx = store.database.unchecked_transaction()?;
        ensure!(!Store::read_growth(&tx, &mut row)?, "stale character");
        let doc = store
            .character_documents
            .get(&row.character.job)
            .context("missing CHR")?;
        let mut frames = vec![];
        let mut refresh = false;
        match action {
            Level(_) | Step(_) => {
                let level = match action {
                    Level(n) => n,
                    Step(true) => row.character.level + 1,
                    _ => row.character.level - 1,
                };
                let target = store.progression.required_for_level(level, 0)?;
                if level > row.character.level {
                    let old: u32 = tx.query_row(
                        "SELECT experience FROM character_progress WHERE character_id=?1",
                        [id],
                        |r| r.get(0),
                    )?;
                    frames = store
                        .stage_experience(
                            &tx,
                            &mut row,
                            actor,
                            target.checked_sub(old).context("invalid experience")?,
                            0,
                            None,
                        )?
                        .1;
                    ensure!(row.character.level == level, "level mismatch");
                } else {
                    // 降级不回拨已发放等级，避免反复升降领取 SP。
                    tx.execute(
                        "UPDATE character_progress SET experience=?2 WHERE character_id=?1",
                        params![id, target],
                    )?;
                    tx.execute(
                        "UPDATE characters SET level=?2 WHERE character_id=?1",
                        params![id, level],
                    )?;
                    row.character.level = level;
                    refresh = true;
                }
            }
            Reset | Career(..) => {
                let (grow, awakening) = if let Career(g, a) = action {
                    // 与补任务共用转职奖励口径。回到未转职角色不要求存在对应任务。
                    ensure!(
                        g == 0 || store.quests.values().any(|q| q.grants_growth(row.character.job, g)),
                        "missing career"
                    );
                    (g, a)
                } else {
                    (row.character.grow_type(), row.character.awakening_type())
                };
                let expert = crate::enchant::expert(&tx, id)?.0;
                frames = store
                    .apply_career(&tx, &mut row, actor, RewardType::GrowType, grow, expert)?
                    .context("missing career")?
                    .1;
                for stage in 1..=awakening {
                    frames = store
                        .apply_career(
                            &tx,
                            &mut row,
                            actor,
                            RewardType::AwakeningType,
                            stage,
                            expert,
                        )?
                        .context("missing awakening")?
                        .1;
                }
            }
            Skill(key, level) => {
                let skill =
                    dnf_game::skill::learning::load(&store.archive, row.character.job, key)?;
                let max = dnf_game::skill::learning::maximum(&skill, key, &row.character)
                    .ok()
                    .context("invalid skill")?;
                ensure!(max > 0 && skill.skill_class != Some(4), "invalid skill");
                if level == 0 {
                    tx.execute(
                        "DELETE FROM character_skills WHERE character_id=?1 AND skill_id=?2",
                        params![id, key],
                    )?;
                } else {
                    tx.execute(
                        "INSERT INTO character_skills(character_id,skill_id,level) VALUES(?1,?2,?3)
                        ON CONFLICT(character_id,skill_id) DO UPDATE SET level=excluded.level",
                        params![id, key, level.min(max.try_into()?)],
                    )?;
                }
                let info = store.skill_info(&tx, &row, doc)?;
                frames = store.character_frames(&tx, &row, actor, doc, false)?;
                frames.push(notification(wire::skill::SKILL_INFO, info.body()?));
            }
            Currency(slot, n) => {
                let field = ["gold", "revival_coins", "win_points"][usize::from(slot)];
                let value:u32=tx.update_value(&format!("UPDATE character_progress SET {field}={field}+?2 WHERE character_id=?1"),params![id,n],&format!("SELECT {field} FROM character_progress WHERE character_id=?1"), id, |r|r.get(0))?;
                ensure!(value <= i32::MAX as u32, "currency overflow");
                frames.push(crate::cash_shop::currency(slot, value)?);
                refresh = slot == 2;
            }
            Cera(n) => {
                let value: u32 = tx.update_value(
                    "UPDATE account_currency SET cera=cera+?2 WHERE account_id=?1",
                    params![account, n],
                    "SELECT cera FROM account_currency WHERE account_id=?1", account, |r| r.get(0),
                )?;
                ensure!(value <= i32::MAX as u32, "cera overflow");
                let mut body = vec![1];
                body.extend(value.to_le_bytes());
                frames.push(notification(wire::cash_shop::CERA, body));
            }
            Rank(grade) => {
                let (lower, _) = store.pvp.bounds(grade).context("unknown grade")?;
                tx.execute(
                    "UPDATE characters SET pvp_grade=?2,pvp_exp=?3 WHERE character_id=?1",
                    params![id, grade, lower],
                )?;
                row.character.pvp_grade = grade;
                refresh = true;
            }
            Item(key, n) => frames.extend(
                store
                    .grant_requested_item(&tx, &row, key, n, 0, false)?
                    .context("inventory full")?,
            ),
            AdminTitle => {
                // HandlePlayerShortcutAdminTitle 的 DnfAdminTitleItemId。全空间去重并解除封装。
                const TITLE: u32 = 26058;
                ensure!(
                    !tx.prepare_cached(
                        "SELECT 1 FROM character_items WHERE character_id=?1 AND item_id=?2"
                    )?
                    .exists(params![id, TITLE])?,
                    "already owned"
                );
                let (_, mut item) =
                    dnf_game::inventory::template(&store.equipment, &store.archive, TITLE, 0, 0)?;
                item.sealed = 0;
                frames.push(
                    store
                        .store_template_until(&tx, &row, item, 1, 0)?
                        .context("inventory full")?,
                );
            }
            Avatar(key, selection, days) => {
                ensure!(
                    store
                        .equipment
                        .0
                        .get(&key)
                        .and_then(|e| e.avatar.as_ref())
                        .is_some(),
                    "invalid avatar"
                );
                let (_, item) = dnf_game::inventory::template(
                    &store.equipment,
                    &store.archive,
                    key,
                    0,
                    selection,
                )?;
                let until = if days == 0 {
                    0
                } else {
                    crate::avatar::now()? + i64::from(days) * 86400
                };
                frames.push(
                    store
                        .store_template_until(&tx, &row, item, 1, until)?
                        .context("inventory full")?,
                );
            }
            Fatigue(..) | BlackDiamond(_) => {
                let now = crate::avatar::now()?;
                if let BlackDiamond(days) = action {
                    tx.execute("INSERT INTO account_premiums(account_id,service_id,expires_at) VALUES(?1,256,?2+?3)
                    ON CONFLICT(account_id,service_id) DO UPDATE SET expires_at=max(expires_at,?2)+?3",params![account,now,i64::from(days)*86400])?;
                }
                let phase = if town {
                    stamina::Phase::Town
                } else {
                    stamina::Phase::Dungeon
                };
                let status = stamina::update(&tx, id, phase, now)?;
                if let Fatigue(remaining, restore) = action {
                    let limit = status.fatigue.maximum;
                    let value = remaining.unwrap_or(limit);
                    ensure!(restore || value <= limit, "invalid fatigue");
                    tx.execute(
                        "UPDATE characters SET used_fatigue=?2 WHERE character_id=?1",
                        params![id, limit.saturating_sub(value)],
                    )?;
                    if restore {
                        tx.execute("UPDATE character_progress SET stamina=100,stamina_updated_at=?2 WHERE character_id=?1",params![id,now])?;
                    }
                }
                let value = if matches!(action, Fatigue(_, true)) {
                    100
                } else {
                    status.stamina
                };
                frames.push(notification(wire::town::CITRIS_NOTIFICATION_4, vec![value]));
                frames.push(notification(
                    wire::town::FATIGUE,
                    stamina::fatigue(&tx, id)?.body(),
                ));
                refresh = true;
            }
            Expert(n) => {
                let (job, _) = crate::enchant::expert(&tx, id)?;
                ensure!(job != 0, "missing expert job");
                tx.execute("UPDATE character_expert_jobs SET experience=min(experience+?2,?3) WHERE character_id=?1",params![id,n,i32::MAX])?;
                refresh = true;
            }
            CreatureExp(_) | CreatureFill(_) | Evolve => {
                let pet = store.creature(&tx, id)?.context("no equipped creature")?;
                match action {
                    CreatureExp(n) => {
                        store.set_creature_exp(
                            &tx,
                            pet,
                            pet.exp.saturating_add(n).min(i32::MAX as u32),
                        )?;
                    }
                    CreatureFill(n) => {
                        tx.execute(
                            "UPDATE character_creatures SET stomach=?2 WHERE creature_uid=?1",
                            params![pet.uid, f64::from(n)],
                        )?;
                    }
                    _ => {
                        // UpdateGmEquippedCreature.evolveToMax 仅取本形态最高等级的经验起点。
                        let index = pet
                            .maximum
                            .checked_sub(1)
                            .context("missing creature level")?;
                        let exp = store
                            .creature_growth
                            .thresholds
                            .get(usize::from(index))
                            .context("missing creature threshold")?;
                        store.set_creature_exp(&tx, pet, *exp)?;
                    }
                }
                refresh = true;
            }
            Guild(up) => {
                let (guild, _) =
                    crate::guild::membership(&tx, id)?.context("not a guild member")?;
                let current: usize = tx.query_row(
                    "SELECT level FROM guild_state WHERE guild_id=?1",
                    [guild],
                    |r| r.get(0),
                )?;
                let delta = if up { 1 } else { -1 };
                let target = current
                    .checked_add_signed(delta)
                    .context("minimum guild level")?;
                ensure!(
                    target < store.guild_rules.levels.len() && target <= 16,
                    "maximum guild level"
                );
                let threshold = store.guild_rules.levels[current.min(target)][1];
                tx.execute("UPDATE guild_state SET level=?2,skill_points=min(65535,max(0,skill_points+?3)),
                    experience=CASE WHEN ?3>0 THEN max(experience,?4) ELSE min(experience,?4) END WHERE guild_id=?1",params![guild,target,delta,threshold])?;
                tx.commit()?;
                return store.publish_guild(id, None, false);
            }
            Upgrade(effect) => set_upgrade(&tx, id, effect)?,
            _ => unreachable!(),
        }
        if refresh {
            frames.extend(store.character_frames(&tx, &row, actor, doc, false)?);
        }
        if matches!(action, Level(_) | Step(_) | Career(..) | Reset) {
            frames.push(crate::quest::available(
                store,
                &tx,
                id,
                row.character.level,
            )?);
        }
        // 通知可被当前加载快照正常接收后才提交，失败时不向本人或队友发半套数据。
        let mut preview = self.loading_data.clone().context("missing player data")?;
        for f in &frames {
            preview.receive(f.opcode, &f.body)?;
        }
        tx.commit()?;
        self.selected = Some(row);
        if matches!(action, AdminTitle | Item(..) | Avatar(..) | Currency(..)) {
            self.install_grant(store, id, &frames)?;
        } else {
            self.install_updates(store, &frames)?;
        }
        if matches!(action, Rank(_)) {
            store
                .parties
                .load_record(actor, &store.database, &store.pvp)?;
            frames.push(store.parties.pvp_record(actor));
        }
        if matches!(action, Fatigue(..) | BlackDiamond(_)) {
            self.next_status = 0;
        }
        out.extend(frames);
        Ok(())
    }
}

/// 本机服务进程结束后丢弃待生效效果。强化与增幅分别占一行。
fn set_upgrade(tx: &Transaction<'_>, id: i64, effect: Effect) -> Result<()> {
    if matches!(effect, Effect::Fail | Effect::Random) {
        tx.execute("DELETE FROM temp.gm_upgrade WHERE character_id=?1", [id])?;
    }
    if effect != Effect::Random {
        tx.execute(
            "INSERT OR REPLACE INTO temp.gm_upgrade VALUES(?1,?2,?3)",
            params![id, effect == Effect::Amplify, effect != Effect::Fail],
        )?;
    }
    Ok(())
}

/// 与扣款处在同一个事务，强化回滚时保留下次效果。
pub(super) fn take_upgrade(tx: &Transaction<'_>, id: i64, amp: bool) -> Result<Option<bool>> {
    let value=tx.query_row("SELECT success FROM temp.gm_upgrade WHERE character_id=?1 AND amplify=?2",
        params![id,amp],|r|r.get(0)).optional()?;
    if value.is_some() {
        tx.execute("DELETE FROM temp.gm_upgrade WHERE character_id=?1 AND amplify=?2",params![id,amp])?;
    }
    Ok(value)
}
