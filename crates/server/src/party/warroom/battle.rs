//! 战场开战、怪物、复活及个人结算。普通迷宫的领主和翻牌状态不进入这条链。
use super::spawn::Spawns;
use super::*;
use crate::{cash_shop, db::params, dungeon::RewardRules, stamina};
use dnf_game::dungeon::LoadingValues;
use dnf_protocol::{
    Reader,
    dungeon::{self, DieMonster, GetItem, GroundItem, MonsterDied},
    town,
};

pub(super) struct Battle {
    end: Instant,
    revival: Option<Instant>,
    // 开战后不能补位。保留整场初始名册，以区分离席前已发生的击杀和从未参战的身份。
    entrants: [Option<u16>; 8],
    combat: crate::dungeon::Combat,
    kc: [u32; 8],
    exp: [u32; 8],
    spawns: Spawns,
    upcoming: std::vec::IntoIter<Vec<Spawn>>,
    loot: RewardRules,
    ground: BTreeMap<u16, GroundItem>,
}

impl Battle {
    /// 战斗时限不因全灭或复活而顺延。
    pub(super) fn deadline(&self) -> Instant {
        self.revival.map_or(self.end, |t| self.end.min(t))
    }

    /// 买币和用币都要求目标已经由频道确认阵亡，且本波及全灭倒计时均未结束。
    fn revivable(&self, target: u16, now: Instant) -> bool {
        self.combat.dead.contains(&target) && now < self.deadline()
    }

    /// 离开、阵亡和复活都用当前席位判断存活，空席不参与。
    pub(super) fn check_survivors(
        &mut self,
        room: &WarRoomInfo,
        script: &DungeonScript,
        now: Instant,
    ) {
        if room
            .members()
            .into_iter()
            .flatten()
            .any(|actor| self.combat.can_use_item(actor))
        {
            self.revival = None;
        } else {
            self.revival
                .get_or_insert(now + Duration::from_millis(script.revival_timeout_ms()));
        }
    }

    /// 项目规则取已确认击杀的类型经验和，再按个人 KC 与原 DGN 系数计算增益。
    fn earnings(&self, rules: &WarRoomRules) -> Result<[u32; 8]> {
        let mut values = [0; 8];
        for (i, value) in values.iter_mut().enumerate() {
            let rate = 1.0 + f64::from(self.kc[i]) * f64::from(rules.kill_count_const);
            let amount = f64::from(self.exp[i]) * rate;
            ensure!(
                (0.0..=f64::from(u32::MAX)).contains(&amount),
                "战场经验溢出"
            );
            *value = amount as u32;
        }
        Ok(values)
    }
}

impl PartyRegistry {
    /// 只有当前局尚未结束且存活的席位可以提交技能材料、装备耐久和消耗品。
    pub(crate) fn war_alive(&self, actor: u16) -> bool {
        let Some(key) = self.war_room(actor) else {
            return false;
        };
        matches!(&self.war_rooms[&key].phase,Phase::BattleSpawn(battle)
            if Instant::now() < battle.deadline() && battle.combat.can_use_item(actor))
    }

    /// 同一个 Combat 管理双重投掷、冷却和角色阵亡，战场不伪装成四人迷宫。
    pub(crate) fn war_combat(&mut self, actor: u16) -> Option<&mut crate::dungeon::Combat> {
        let key = self.war_room(actor)?;
        let Phase::BattleSpawn(battle) = &mut self.war_rooms.get_mut(&key)?.phase else {
            return None;
        };
        (Instant::now() < battle.deadline()).then_some(&mut battle.combat)
    }

    /// 只有本人阵亡且还有本场额度时可购买倒计时币，实际余额、价格和扣款仍由商城处理。
    /// 未入场时返回 None，让普通地下城按原路径检查。
    pub(crate) fn war_coin_offer(&self, actor: u16, now: Instant) -> Option<bool> {
        let room = &self.war_rooms[&self.war_room(actor)?];
        Some(matches!(&room.phase, Phase::BattleSpawn(battle)
            if battle.revivable(actor, now)
                && battle.combat.coins_allowed(&room.difficulty.script, false, actor)))
    }

    /// 休战保留整场药效计时，只处理本席先前登记的到期事件，不允许在休战时使用道具。
    pub(crate) fn expire_war_blessing(&mut self, actor: u16, until: Instant) -> Option<Frame> {
        let key = self.war_room(actor)?;
        let (Phase::BattleSpawn(battle) | Phase::BattlePause(battle)) =
            &mut self.war_rooms.get_mut(&key)?.phase
        else {
            return None;
        };
        battle.combat.expire_holy_blessing(actor, until)
    }
}

impl Store {
    /// 先校验全部席位、完整怪物表及通知，再提交一次扣款。任一账户余额变化均撤销整房扣费。
    fn begin_war(&mut self, key: Key, now: Instant) -> Result<bool> {
        let room = &self.parties.war_rooms[&key];
        if !matches!(room.phase, Phase::ReadyLock(_))
            || room.actors().count() < room.difficulty.minimum
        {
            return Ok(false);
        }
        let actors: Vec<_> = room.actors().collect();
        for &actor in &actors {
            self.parties.apply_patches(actor)?;
        }
        let room = &self.parties.war_rooms[&key];
        let difficulty = &room.difficulty;
        let rules = &difficulty.rules;
        let mut rng = rand::rng();
        let (waves, next) = difficulty.waves(&mut rng, room.next_uid)?;
        let mut upcoming = waves.into_iter();
        let rows = upcoming.next().context("空战场生成表")?;
        let monsters = Notification::Monsters(rules.max_monster, rows.clone()).frame()?;
        let start = Notification::Start.frame()?;
        let battle = Battle {
            end: now + Duration::from_millis(rules.battle_spawn_time.into()),
            revival: None,
            entrants: room.info.members(),
            combat: Default::default(),
            kc: [0; 8],
            exp: [0; 8],
            spawns: Spawns::new(rows, now, rules.max_monster),
            upcoming,
            loot: self.reward_rules.war_rewards(&self.archive)?,
            ground: BTreeMap::new(),
        };
        let time = crate::avatar::now()?;
        let tx = self.database.unchecked_transaction()?;
        let mut paid = Vec::new();
        for actor in actors {
            let m = &self.parties.online[&actor];
            if !room.eligible(m) || !self.leases.contains(&m.row.id) {
                return Ok(false);
            }
            let old = m.data.inventory.currency(0).context("缺少金币余额")?;
            let gold = old.checked_sub(difficulty.fee).context("金币不足")?;
            if difficulty.fee != 0
                && tx.execute(
                    "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
                    params![gold, m.row.id, old],
                )? != 1
            {
                return Ok(false);
            }
            if !stamina::charge_character(
                &tx,
                &self.guild_rules,
                m.row.id,
                true,
                rules.fatigue,
                time,
            )? {
                return Ok(false);
            }
            let fatigue = stamina::fatigue(&tx, m.row.id)?;
            let frames = [
                cash_shop::currency(0, gold)?,
                notification(town::FATIGUE, fatigue.body()),
            ];
            let mut updated = m.data.clone();
            for frame in &frames {
                updated.receive(frame.opcode, &frame.body)?;
            }
            LoadingValues::from_player(&updated)?;
            paid.push((actor, m.row.clone(), updated, frames));
        }
        tx.commit()?;
        self.parties.war_rooms.get_mut(&key).unwrap().next_uid = next;
        for (actor, row, updated, frames) in paid {
            self.parties.forget(actor);
            self.parties
                .publish_progress(actor, row, updated, &frames, &mut self.town);
        }
        self.parties
            .war_phase(key, Phase::BattleSpawn(Box::new(battle)))?;
        self.parties.war_send(key, &start);
        self.parties.war_send(key, &monsters);
        Ok(true)
    }

    /// 截止时刻和阶段必须都属于本局。先到的连接推进后，其余席位的旧回调即失效。
    pub(crate) fn tick_war(&mut self, actor: u16, at: Instant, now: Instant) -> Result<()> {
        let Some(key) = self.parties.war_room(actor) else {
            return Ok(());
        };
        let room = &self.parties.war_rooms[&key];
        if now < at || room.deadline() != Some(at) {
            return Ok(());
        }
        match room.phase {
            Phase::Wait => {}
            Phase::Ready(_) => {
                // A7EDFD 对应 READY_LOCK 的 0xBB8 毫秒。
                let lock = Duration::from_secs(3);
                self.parties.war_phase(key, Phase::ReadyLock(now + lock))?;
            }
            Phase::ReadyLock(_) => {
                if !self.begin_war(key, now)? {
                    self.parties.clear_war(key)?;
                }
            }
            Phase::BattleSpawn(_) | Phase::BattlePause(_) => self.advance_wave(key, now)?,
            Phase::Result(_) => self.parties.clear_war(key)?,
        }
        Ok(())
    }

    /// B287A0 和 B291D0 交替休战和开战。只清当波怪物，保留整场的掉落、积分、复活和冷却。
    fn advance_wave(&mut self, key: Key, now: Instant) -> Result<()> {
        let room = self.parties.war_rooms.get_mut(&key).unwrap();
        let rules = &room.difficulty.rules;
        let (phase, frame) = match &room.phase {
            // 末波提前清场时仍有最后一只怪的掉落，先保留一次休战供玩家拾取。
            Phase::BattleSpawn(battle)
                if battle.revival.is_some()
                    || (battle.upcoming.len() == 0 && now >= battle.end) =>
            {
                return self.finish_war(key, now);
            }
            Phase::BattlePause(battle)
                if battle.revival.is_some() || battle.upcoming.len() == 0 =>
            {
                return self.finish_war(key, now);
            }
            Phase::BattleSpawn(_) => {
                let Phase::BattleSpawn(mut battle) =
                    std::mem::replace(&mut room.phase, Phase::Wait)
                else {
                    unreachable!()
                };
                battle.spawns = Spawns::new(Vec::new(), now, rules.max_monster);
                // 此版本 DGN 无休战标签；项目复用 READY 窗口等待下一波。
                battle.end = now + Duration::from_secs(30);
                (Phase::BattlePause(battle), None)
            }
            Phase::BattlePause(battle) => {
                let rows = battle
                    .upcoming
                    .as_slice()
                    .first()
                    .context("战场剩余波次为空")?;
                let frame = Notification::Monsters(rules.max_monster, rows.clone()).frame()?;
                let Phase::BattlePause(mut battle) =
                    std::mem::replace(&mut room.phase, Phase::Wait)
                else {
                    unreachable!()
                };
                battle.spawns =
                    Spawns::new(battle.upcoming.next().unwrap(), now, rules.max_monster);
                battle.end = now + Duration::from_millis(rules.battle_spawn_time.into());
                (Phase::BattleSpawn(battle), Some(frame))
            }
            _ => return Ok(()),
        };
        self.parties.war_phase(key, phase)?;
        if let Some(frame) = frame {
            self.parties.war_send(key, &frame);
        }
        Ok(())
    }

    /// 50B9C2 的怪物死亡报告仅由当前控制席发送，击杀者另从同房演员表核对。
    fn war_monster(&mut self, key: Key, actor: u16, cmd: DieMonster, now: Instant) -> Result<()> {
        let room = self.parties.war_rooms.get_mut(&key).unwrap();
        if room.actors().next() != Some(actor) {
            return Ok(());
        }
        let killer = room.seat(cmd.killer);
        let Phase::BattleSpawn(battle) = &mut room.phase else {
            return Ok(());
        };
        // 控制端可能在死亡动作结束时才发 42。原击杀者已离席时仍须清怪和生成掉落，
        // 但不再给离席者或控制席增加经验、KC。陌生角色仍拒绝。
        if now >= battle.deadline()
            || (cmd.killer != u16::MAX && !battle.entrants.contains(&Some(cmd.killer)))
        {
            return Ok(());
        }
        let Some(row) = battle.spawns.active(cmd.uid, now) else {
            return Ok(());
        };
        let rules = &room.difficulty.rules;
        // 地面编号跨波、跨局推进。38 最多带 255 项，保留 FF FF 的空值。
        let mut next = if u16::MAX - room.next_drop <= u16::from(u8::MAX) {
            0
        } else {
            room.next_drop
        };
        let drops =
            battle
                .loot
                .war_drops(&self.archive, rules, row, &mut next, &mut rand::rng())?;
        ensure!(
            drops
                .iter()
                .all(|item| !battle.ground.contains_key(&item.uid)),
            "战场地面物品编号已占用"
        );
        let died = MonsterDied {
            uid: cmd.uid,
            drops,
            marks: u8::MAX,
            boss: None,
        };
        let packet = notification(dungeon::MONSTER_DIED, died.body()?);
        let mut kc = None;
        if let Some(seat) = killer {
            battle.exp[seat] = battle.exp[seat]
                .checked_add(rules.exp_const[usize::from(row.kind)])
                .context("战场击杀经验溢出")?;
            battle.kc[seat] += 1;
            kc = Some(Notification::Kc(seat as u8, 1).frame()?);
        }
        battle.spawns.retire(cmd.uid, now);
        room.next_drop = next;
        battle
            .ground
            .extend(died.drops.into_iter().map(|item| (item.uid, item)));
        let cleared = battle.spawns.cleared();
        self.parties.war_send(key, &packet);
        if let Some(frame) = kc {
            self.parties.war_send(key, &frame);
        }
        if cleared {
            self.advance_wave(key, now)?;
        }
        Ok(())
    }

    /// 一件物品只允许在同一局拾取一次，容量不足或事务失败时仍保留在地面。
    fn war_pickup(&mut self, key: Key, actor: u16, uid: u16, now: Instant) -> Result<Vec<u8>> {
        let fail = || Ok(vec![0, 0x15]);
        let room = self.parties.war_rooms.get_mut(&key).unwrap();
        ensure!(room.seat(actor).is_some(), "未入座");
        let (Phase::BattleSpawn(battle) | Phase::BattlePause(battle)) = &mut room.phase else {
            return fail();
        };
        if !battle.combat.can_use_item(actor) || now >= battle.deadline() {
            return fail();
        }
        let Some(&item) = battle.ground.get(&uid) else {
            return fail();
        };
        let m = &self.parties.online[&actor];
        ensure!(self.leases.contains(&m.row.id), "战场拾取租约已失效");
        let tx = self.database.unchecked_transaction()?;
        let Some((gain, frame)) = battle.loot.war_grant(&tx, m.row.id, item)? else {
            return Ok(vec![0, 4]);
        };
        let mut data = m.data.clone();
        data.receive(frame.opcode, &frame.body)?;
        LoadingValues::from_player(&data)?;
        let personal = Notification::GetItem {
            uid,
            actor,
            gain: Some(gain),
        }
        .frame()?;
        let other = Notification::GetItem {
            uid,
            actor,
            gain: None,
        }
        .frame()?;
        tx.commit()?;
        battle.ground.remove(&uid);
        self.parties
            .publish_progress(actor, m.row.clone(), data, &[frame], &mut self.town);
        for peer in self.parties.war_rooms[&key].actors() {
            self.parties
                .whisper(peer, if peer == actor { &personal } else { &other });
        }
        Ok(vec![1])
    }

    /// 95 只允许死者本人申报。攻击者为 FF 时没有玩家归属，队友或本人不能领取击杀奖励。
    pub(super) fn war_death(&mut self, actor: u16, attacker: u8, now: Instant) -> Result<u8> {
        let Some(key) = self.parties.war_room(actor) else {
            return Ok(19);
        };
        let room = self.parties.war_rooms.get_mut(&key).unwrap();
        let i = room.seat(actor).unwrap();
        let Phase::BattleSpawn(battle) = &mut room.phase else {
            return Ok(19);
        };
        if now >= battle.deadline() || !battle.combat.can_use_item(actor) {
            return Ok(19);
        }
        let index = usize::from(attacker);
        let (id, kp) = if let Some(&Some(id)) = room.info.members().get(index) {
            let group = dnf_game::dungeon::warroom::seat_group;
            if group(&room.info, i as u8) == group(&room.info, attacker) {
                return Ok(19);
            }
            let kp = room.difficulty.rules.player_kc;
            battle.kc[index] = battle.kc[index]
                .checked_add(kp.into())
                .context("战场击杀数溢出")?;
            (id, kp)
        } else if attacker == war::OPEN || battle.entrants.get(index).is_some_and(Option::is_some) {
            // 退席通知和死者的 95 可在途中交错。只对本局确已离席的攻击者取消归属。
            (u16::MAX, 0)
        } else {
            return Ok(19);
        };
        // 95 自带攻击者及加点，不能再发一次 94。
        battle.combat.dead.insert(actor);
        let blessed = battle.combat.use_blessing(actor, now);
        battle.check_survivors(&room.info, &room.difficulty.script, now);
        let notice = Notification::Death {
            seat: i as u8,
            live: 0,
            coin: 0,
            kp,
            attacker: id,
        }
        .frame()?;
        self.parties.war_send(key, &notice);
        if blessed {
            self.parties.war_send(
                key,
                &Notification::Death {
                    seat: i as u8,
                    live: 1,
                    coin: 0,
                    kp: 0,
                    attacker: u16::MAX,
                }
                .frame()?,
            );
        }
        self.parties.schedule_war(key);
        Ok(0)
    }

    /// 44 共用角色复活币余额和 DGN 的整场次数上限。战场只允许为本人或同队席位付款。
    fn war_revive(&mut self, key: Key, actor: u16, target: u16, now: Instant) -> Result<Vec<u8>> {
        let fail = || Ok(vec![0, 19]);
        let room = self.parties.war_rooms.get_mut(&key).unwrap();
        let payer = room.seat(actor).unwrap();
        let Some(i) = room.seat(target) else {
            return fail();
        };
        let Phase::BattleSpawn(battle) = &mut room.phase else {
            return fail();
        };
        let group = dnf_game::dungeon::warroom::seat_group;
        if !battle.revivable(target, now)
            || group(&room.info, payer as u8) != group(&room.info, i as u8)
        {
            return fail();
        }
        if !battle
            .combat
            .coins_allowed(&room.difficulty.script, false, actor)
        {
            return Ok(vec![0, 22]);
        }
        let m = &self.parties.online[&actor];
        ensure!(self.leases.contains(&m.row.id), "复活租约失效");
        let Some(balance) =
            crate::dungeon::consume_revival_coin(&self.database, m.account, m.row.id)?
        else {
            return fail();
        };
        let mut data = m.data.clone();
        data.receive(balance.opcode, &balance.body)?;
        battle.combat.revive(actor, target);
        battle.check_survivors(&room.info, &room.difficulty.script, now);
        self.parties
            .publish_progress(actor, m.row.clone(), data, &[balance], &mut self.town);
        let notice = Notification::Death {
            seat: i as u8,
            live: 1,
            coin: 1,
            kp: 0,
            attacker: u16::MAX,
        }
        .frame()?;
        self.parties.war_send(key, &notice);
        self.parties.schedule_war(key);
        let [lo, hi] = target.to_le_bytes();
        Ok(vec![1, lo, hi])
    }

    /// 复用原 42、44、46 命令，战场只替换其房间状态、权限和通知。
    pub(crate) fn war_play(
        &mut self,
        actor: u16,
        frame: &Frame,
        now: Instant,
    ) -> Result<Option<Vec<u8>>> {
        let key = self.parties.war_room(actor).context("战场席位已释放")?;
        match frame.opcode {
            dungeon::DIE_MONSTER => {
                if let Ok(cmd) = DieMonster::parse(&frame.body) {
                    self.war_monster(key, actor, cmd, now)?;
                }
                Ok(None)
            }
            dungeon::USE_COIN => {
                let mut r = Reader::new(&frame.body);
                if let Ok(target) = r.u16()
                    && r.padding().is_ok()
                {
                    return self.war_revive(key, actor, target, now).map(Some);
                }
                Ok(Some(vec![0, 19]))
            }
            dungeon::GET_ITEM => {
                if let Ok(cmd) = GetItem::parse(&frame.body) {
                    return self.war_pickup(key, actor, cmd.uid, now).map(Some);
                }
                Ok(Some(vec![0, 0x15]))
            }
            _ => Ok(Some(vec![0, 19])),
        }
    }

    /// 96 的次序由频道排定，92 每人独立。全部成长与公会记录成功提交后再结束战斗并发通知。
    fn finish_war(&mut self, key: Key, now: Instant) -> Result<()> {
        let actors: Vec<_> = self.parties.war_rooms[&key].actors().collect();
        for &actor in &actors {
            self.parties.apply_patches(actor)?;
        }
        let room = &self.parties.war_rooms[&key];
        let (Phase::BattleSpawn(battle) | Phase::BattlePause(battle)) = &room.phase else {
            return Ok(());
        };
        let basic = battle.earnings(&room.difficulty.rules)?;
        let mut order = Vec::new();
        let mut recipients = [None; 8];
        for &actor in &actors {
            let i = room.seat(actor).unwrap();
            recipients[i] = Some((actor, self.parties.online[&actor].row.id));
            order.push((i as u8, battle.kc[i]));
        }
        order.sort_by_key(|(_, fp)| std::cmp::Reverse(*fp));
        let ranking = Notification::Fp(order).frame()?;
        let channel = self.channels.script.channel(crate::SERVER_GROUP, key.0)?;
        let rate = self
            .channels
            .script
            .clear_rate(channel, room.difficulty.dungeon);
        let tx = self.database.unchecked_transaction()?;
        let bonuses = self.reward_rules.war_bonuses(
            &tx,
            &self.equipment,
            recipients,
            basic,
            rate,
            crate::avatar::now()?,
        )?;
        // 同一公会的不同席位先累计贡献，待该公会全部提交后才读取最终经验给本人。
        let mut guild_changed = std::collections::BTreeSet::new();
        let mut fatigue = BTreeMap::new();
        for (_, id) in recipients.into_iter().flatten() {
            let amount = room.difficulty.rules.fatigue_result;
            if amount > 0 {
                ensure!(
                    stamina::charge_character(
                        &tx,
                        &self.guild_rules,
                        id,
                        false,
                        amount,
                        crate::avatar::now()?
                    )?,
                    "战场结算疲劳更新失败"
                );
                fatigue.insert(id, stamina::fatigue(&tx, id)?);
            }
            if crate::guild::settle(&tx, &self.guild_rules, id, true)? {
                guild_changed.insert(id);
            }
        }
        let mut paid = Vec::new();
        for actor in actors {
            let i = room.seat(actor).unwrap();
            let m = &self.parties.online[&actor];
            let (mut row, mut data) = (m.row.clone(), m.data.clone());
            let [avatar, premium, channel] = bonuses[i];
            let member = self
                .guild_rates
                .bonus(&tx, row.id, row.character.job, basic[i])?;
            let exp = [basic[i], avatar, premium, channel, member]
                .into_iter()
                .try_fold(0u32, u32::checked_add)
                .context("战场总经验溢出")?;
            let (award, mut frames) =
                self.stage_experience(&tx, &mut row, actor, exp, [0; 2], None)?;
            if let Some(value) = fatigue.get(&row.id) {
                frames.push(notification(town::FATIGUE, value.body()));
            }
            if guild_changed.contains(&row.id) {
                frames.extend(crate::guild::notice(&tx, row.id)?);
            }
            for frame in &frames {
                data.receive(frame.opcode, &frame.body)?;
            }
            LoadingValues::from_player(&data)?;
            let result = Notification::Result(WarRoomResult {
                finish_point: battle.kc[i].min(u32::from(u8::MAX)) as u8,
                sp: award.points.into(),
                original: basic[i],
                avatar,
                premium,
                channel,
                member,
            })
            .frame()?;
            paid.push((actor, row, data, frames, result));
        }
        tx.commit()?;
        // 结果窗口的分阶段动画约 22.76 秒，项目沿用决斗场的 30 秒回房期限。
        self.parties
            .war_phase(key, Phase::Result(now + Duration::from_secs(30)))?;
        self.parties.war_send(key, &ranking);
        for (actor, row, data, frames, result) in paid {
            let identity = crate::town_presence::identity(&frames);
            self.parties
                .publish_progress(actor, row, data, &frames, &mut self.town);
            if let Some(identity) = identity {
                // 私人区域不登记街道视野，补发本人身份。同场角色按公开资料刷新等级。
                if !self.town.contains(actor) {
                    self.parties.whisper(actor, identity);
                }
                self.parties.war_details(key, actor)?;
                self.parties.publish_identity(actor);
            }
            self.parties.whisper(actor, &result);
        }
        Ok(())
    }
}
