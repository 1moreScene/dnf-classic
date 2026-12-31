//! 5DA180、5E4AA0、751249：由直接来源选择召唤物，控制者只决定 HP 和对象的结算权。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::{job, mage as skill_id};
use crate::global::animation::IsEnd;
use crate::global::object::{GetDirection, GetObjectHeight, IsMyControlObject, getJob};
use crate::global::skill::{GetLevelData, GetSkill, GetSkillLevel};
use super::*;
use crate::character::state::CharacterState;

/// 8295C6 下级精灵的献祭通知，参数包括等级和目标名单。
pub(super) const SACRIFICE_STATE: u8 = 21;
use crate::{
    action::{Identity, Key},
    jobs::mage::summoner_support::{Frenzy, Sacrifice, flat},
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        ObjectMessage, ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, SetStatePacket,
    },
};

#[derive(Default)]
pub(super) struct Orders {
    follow: Option<(u64, i32)>,
    flag: Option<(u64, bool)>,
    anger: Option<u64>,
    last_contact: Option<(i32, Key)>,
    target: Option<Key>,
    marked: Option<Key>,
    frenzy: Option<(u64, Frenzy)>,
    cooldown: Option<(i32, i32)>,
    release: Option<Sacrifice>,
    outgoing: Option<SetStatePacket>,
    incoming: Option<SetStatePacket>,
    grant: Option<SacrificeCreation>,
    hits: Vec<(Identity, crate::collision::CollisionBox)>,
}

/// 05 状态 21 固定发送席和两项等级。每个下级精灵各自核验其创建次数。
struct SacrificeCreation {
    controller: u16,
    levels: [i32; 2],
    used: std::collections::BTreeSet<i32>,
}

/// 5AF846 从每个原冷却值扣除截断后的百分比，不改变正在运行的计时起点。
pub(super) fn cooltime(base: i32, reduction: i32) -> i32 {
    base - (base as f32 * reduction as f32 * 0.01) as i32
}

impl Orders {
    /// 5D97B0 由被标记者的控制端保留真实接触区域，发射者和角色分别以直接来源匹配。
    pub(super) fn record_mark_contact(
        &mut self,
        target: Identity,
        contact: crate::collision::CollisionBox,
    ) {
        if matches!(self.marked,Some(Key::Monster(id)|Key::Character(id)) if id==target) {
            self.hits.push((target, contact));
        }
    }
}

impl Monster {
    /// 5DA180 由 AI 在处理状态和视野时读取直接来源，席位迁移不改变来源。
    pub(super) fn summoner_follow(&self, now: i32) -> Option<Identity> {
        let (order, _) = self.summoner_support.as_ref()?.follow?;
        self.source().filter(|_| self.has_timed_change(order, now))
    }

    /// 本帧重建的目标已按存活、所属和距离裁剪，索敌读取完整的对象种类和双标识。
    pub(super) fn summoner_mark(&self, _now: i32) -> Option<Key> {
        self.summoner_support.as_ref()?.target
    }

    /// 5AF77A 在附加结束时还原各槽冷却，使用原值计算可避免多次取整。
    pub(super) fn summoner_cooldown(&self, now: i32) -> i32 {
        self.summoner_support
            .as_ref()
            .and_then(|s| s.cooldown)
            .filter(|(end, _)| now.wrapping_sub(*end) < 0)
            .map_or(0, |(_, v)| v)
    }

    /// 5DBB10、5DB760 的三项常驻变化与受击后的短时变化分别计时。
    fn sync_follow(
        &mut self,
        orders: &mut Orders,
        owner: Option<&PlayerCharacter>,
        now: i32,
    ) -> Result<()> {
        let current = owner
            .filter(|p| getJob(&p.skill_environment) == job::MAGE)
            .and_then(|p| {
                let r = &p.runtime;
                let (age, life) = r.common_skills.effect_clock(skill_id::FOLLOW, now)?;
                let s = GetSkill(&r.skills, crate::jobs::mage::buffs::FOLLOW).filter(|s| s.level > 0)?;
                Some((s, life - age, r.common_skills.follow_contact))
            });
        if orders.follow.is_some_and(|(_, end)| {
            current.is_none_or(|(_, left, _)| end != now.wrapping_add(left))
        }) {
            let (old, _) = orders.follow.take().unwrap();
            self.changes
                .retain(|c| c.order != old && Some(c.order) != orders.anger);
            orders.anger = None;
            orders.last_contact = None;
            if let Some((id, _)) = orders.flag.take() {
                self.objects.effects.retain(|f| f.registration != id);
            }
        }
        let Some((s, left, contact)) = current else {
            return Ok(());
        };
        let level = |col| GetLevelData(s, col, s.level, None);
        let clips = owner.and_then(|p| p.summon_layers().0);
        if orders.follow.is_none() {
            self.attach_stat_group(
                vec![
                    flat(stat::PHYSICAL_DEFENSE, level(7)),
                    flat(stat::MAGICAL_DEFENSE, level(8)),
                    flat(stat::VITALITY, level(9)),
                ],
                left,
                now,
                true,
                Some((12, 1)),
            );
            orders.follow = self
                .changes
                .last()
                .map(|c| (c.order, now.wrapping_add(left)));
            if let Some(clips) = clips {
                // 5DBB10 启动的图形独立于头顶旗帜。缩放常数 D49580=1/105。
                let height = self.hit_height();
                let mut a = clips[2].AddDrawOnlyAniFromParent(now, self.position(), [0, 1, 0], true)?;
                a.scale = (height + 30 + self.position()[2]) as f32 * (1. / 105.);
                self.objects.effects.push(a);
                let flag = clips[0].AddDrawOnlyAniFromParent(now, self.position(), [0, 0, height], true)?;
                orders.flag = Some((flag.registration, false));
                self.objects.effects.push(flag);
            }
        } else if let Some((id, false)) = orders.flag
            && let Some(clips) = clips
            && self
                .objects
                .effects
                .iter()
                .all(|fx| fx.registration != id || IsEnd(&fx.animation))
        {
            let flag = clips[1].AddDrawOnlyAniFromParent(now, self.position(), [0, 0, self.hit_height()], true)?;
            orders.flag = Some((flag.registration, true));
            self.objects.effects.push(flag);
        }
        if let Some((at, key)) = contact
            && orders.last_contact != contact
            && at.wrapping_sub(self.created) >= 0
            && now.wrapping_sub(at) < level(1)
            && level(1) > 0
            && orders
                .follow
                .is_some_and(|(id, _)| self.has_timed_change(id, now))
        {
            orders.last_contact = contact;
            self.assign_ai_target(Some(key), at, false);
            self.changes.retain(|c| Some(c.order) != orders.anger);
            self.attach_stat_group(
                vec![flat(stat::MOVE_SPEED, level(2)), flat(stat::ATTACK_SPEED, level(3))],
                level(1).min(left + now.wrapping_sub(at)),
                at,
                true,
                None,
            );
            if let Some(c) = self.changes.last_mut() {
                c.behavior = Some((level(4), level(5), 1. + level(6) as f32 * 0.001));
                orders.anger = Some(c.order);
            }
        }
        Ok(())
    }

    /// 5E4EC0 退出光环后，只有控制席扣一次当前 HP。新加入光环的怪物只获得剩余时长。
    fn sync_frenzy(
        &mut self,
        orders: &mut Orders,
        active: Option<&Frenzy>,
        local: bool,
        now: i32,
    ) -> Result<()> {
        if orders.frenzy.as_ref().is_some_and(|(_, f)| {
            active.is_none_or(|a| a.start != f.start) || now.wrapping_sub(f.end) >= 0
        }) {
            let (order, f) = orders.frenzy.take().unwrap();
            self.changes.retain(|c| c.order != order);
            if now.wrapping_sub(f.end) >= 0 {
                orders.cooldown = Some((f.end.wrapping_add(f.penalty_ms), f.penalty));
                if local && self.hp > 0 {
                    let hp = self.hp as f32;
                    self.assign_act_hp((hp - hp * f.hp_cost as f32 * 0.01) as i32, now)?;
                }
            }
        }
        if orders.frenzy.is_none()
            && let Some(f) = active
            && f.end.wrapping_sub(now) > 0
        {
            self.attach_stat_group(f.changes.to_vec(), f.end.wrapping_sub(now), now, true, None);
            orders.frenzy = self.changes.last().map(|c| (c.order, f.clone()));
        }
        Ok(())
    }
}

/// 召唤物索敌使用受体原坐标，周期附伤才沿当前朝向偏移到半身高。
struct MarkTarget {
    id: Identity,
    position: [i32; 3],
    right: bool,
    height: i32,
    master: Option<u16>,
}

impl MarkTarget {
    /// 5D9BFB…5D9C73 在 4A8E70 确认受体控制权后取朝向、水平距离和半高。
    fn contact(&self) -> (Identity, [i32; 3]) {
        let [x, y, z] = self.position;
        let x = crate::global::motion::GetDistancePos(x, self.right, 10);
        (self.id, [x, y, z + self.height / 2])
    }
}

impl Battle {
    /// 按原双标识查找仍存活的印记受体。索敌要求活动怪物，跨席交付则核对实际控制者。
    fn mark_target<'a>(
        &self,
        key: Key,
        mut players: impl Iterator<Item = &'a PlayerCharacter>,
        eligible: impl Fn(&Monster) -> bool,
    ) -> Option<MarkTarget> {
        match key {
            Key::Monster(id) => {
                let m = self.monsters.iter().find(|m| {
                    m.identity() == id && !m.acknowledged && m.hp > 0 && eligible(m)
                })?;
                Some(MarkTarget {
                    id,
                    position: m.position(),
                    right: m.right,
                    height: m.hit_height(),
                    master: m.master(),
                })
            }
            Key::Character(id) => {
                let p = players.find(|p| p.runtime.network_identity == Some(id) && !p.runtime.hp.dead)?;
                let r = &p.runtime;
                Some(MarkTarget {
                    id,
                    position: r.position(),
                    right: GetDirection(&r.resources) == crate::character::movement::MovementDirection::Right,
                    height: GetObjectHeight(r),
                    master: None,
                })
            }
            _ => None,
        }
    }

    /// 5D9BDB 跨席只处理本机角色和本机控制的怪物，决斗可命中性继续由场景决定。
    pub fn controlled_mark_position(
        &self,
        key: Key,
        local: &PlayerCharacter,
        actor_id: u16,
    ) -> Option<(Identity, [i32; 3])> {
        self.mark_target(key, std::iter::once(local), |m| m.master() == Some(actor_id))
            .map(|target| target.contact())
    }

    /// 在目标控制端按直接施法者及目标领取一次附伤。施法者更换目标后不复用旧碰撞。
    pub fn take_mark_hits(
        &mut self,
        owner: Identity,
        target: Identity,
    ) -> Vec<crate::collision::CollisionBox> {
        let mut result = Vec::new();
        for m in self
            .monsters
            .iter_mut()
            .filter(|m| m.source() == Some(owner))
        {
            if let Some(orders) = &mut m.summoner_support {
                result.extend(
                    orders
                        .hits
                        .drain(..)
                        .filter_map(|(id, hit)| (id == target).then_some(hit)),
                );
            }
        }
        result
    }
    /// 新房间只恢复仍存在的主人附加。房间内的目标每帧先验证一次，多个召唤物共用结果。
    pub(super) fn advance_summoner_support(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        let mut marks = Vec::new();
        let mut tick = None;
        let participants = std::iter::once(&*player)
            .chain(others.iter().copied())
            .chain(self.apcs.iter().map(|a| &a.player));
        for p in participants.clone() {
            let Some(mark) = p.summoner_orders().0 else {
                continue;
            };
            if let Some(target) = self.mark_target(mark.target, participants.clone(), Monster::active) {
                marks.push((p.runtime.network_identity, mark.target, target.position, mark.radius));
                if crate::global::object::IsMyCharacter(p, player)
                    && target.master == Some(self.roster.local)
                {
                    tick = Some(target.contact());
                }
            }
        }
        for m in self.monsters.iter_mut().filter(|m| {
            m.active()
                && !m.acknowledged
                && m.hp > 0
                && (m.source().is_some() || m.summoner_support.is_some())
        }) {
            let source = m.source();
            let owner = participants.clone().find(|p| {
                source.is_some() && p.runtime.network_identity == source && !p.runtime.hp.dead
            });
            if m.summoner_support.is_none()
                && owner.is_none_or(|p| {
                    let (mark, frenzy) = p.summoner_orders();
                    mark.is_none() && frenzy.is_none() && !p.runtime.common_skills.active(skill_id::FOLLOW)
                })
            {
                continue;
            }
            let mut orders = m.summoner_support.take().unwrap_or_default();
            let mark = marks.iter().find(|(id, ..)| source == *id);
            let marked = mark.map(|v| v.1);
            if orders.marked != marked {
                orders.hits.clear();
                orders.marked = marked;
            }
            orders.target = mark
                .filter(|(_, _, pos, radius)| crate::global::motion::GetDistanceObject(m.position(), *pos, false) <= *radius)
                .map(|v| v.1);
            m.sync_follow(&mut orders, owner, now)?;
            let frenzy = owner.and_then(|p| {
                p.summoner_orders()
                    .1
                    .filter(|f| crate::global::motion::GetDistanceObject(p.runtime.position(), m.position(), false) <= f.radius)
            });
            if orders.frenzy.is_none()
                && frenzy.is_some()
                && let Some(clips) = owner.and_then(|p| p.summon_layers().1)
            {
                for clip in clips {
                    m.objects.effects.push(clip.AddDrawOnlyAniFromParent(
                        now,
                        m.position(),
                        [0, 0, m.hit_height()],
                        m.right,
                    )?);
                }
            }
            m.sync_frenzy(
                &mut orders,
                frenzy,
                m.master() == Some(self.roster.local),
                now,
            )?;
            m.summoner_support = Some(orders);
        }
        if let Some((id, pos)) = tick {
            player.mark_attack(id, pos, None, now)?;
        } else {
            player.advance_mark_timer(now);
        }
        Ok(())
    }
}

/// 72BA90、DDBDA4 的有序表，仅接受 72BA40 判定的四种下级精灵。
fn sacrifice_skill(index: u16) -> Option<i32> {
    [52, 51, 53, 54]
        .get(index.checked_sub(60006)? as usize)
        .copied()
}

impl Monster {
    /// 75150B 在状态十三和 17 之前提交状态二十一；同一物件退场只能发送一次。
    pub(super) fn take_sacrifice_state(&mut self) -> Option<SetStatePacket> {
        self.summoner_support.as_mut()?.outgoing.take()
    }

    /// 751437…75150D 的整数向量，不从收到的技能等级构造能力。角色与精灵各自的 05 可分帧到达。
    pub(super) fn receive_sacrifice_state(&mut self, p: SetStatePacket) -> Option<bool> {
        let id = sacrifice_skill(self.info.monster_index)?;
        if self.source().is_none()
            || self.hp <= 0
            || self.acknowledged
            || self.state_packet().state == CharacterState::Down.native_code() as u8
            || [p.network_id, p.object_id] != self.identity()
            || p.state != SACRIFICE_STATE
        {
            return Some(false);
        }
        let [skill, derived, count, tail @ ..] = p.arguments.as_slice() else {
            return Some(false);
        };
        if *skill <= 0 || *derived < 0 || *count < 0 || tail.len() != *count as usize * 2 {
            return Some(false);
        }
        let mut seen = std::collections::BTreeSet::new();
        for pair in tail.chunks_exact(2) {
            if pair.iter().any(|v| u16::try_from(*v).is_err()) || !seen.insert([pair[0], pair[1]]) {
                return Some(false);
            }
        }
        let controller = self.master()?;
        let orders = self.summoner_support.get_or_insert_with(Default::default);
        if orders.incoming.is_some()
            || orders.grant.is_some()
            || orders.outgoing.is_some()
            || orders
                .release
                .is_some_and(|s| [s.level, s.derivatives[(id - 51) as usize]] != [*skill, *derived])
        {
            return Some(false);
        }
        if *derived > 0 {
            orders.grant = Some(SacrificeCreation {
                controller,
                levels: [*skill, *derived],
                used: Default::default(),
            });
        }
        orders.incoming = Some(p);
        Some(true)
    }
}

impl Battle {
    /// 8295C6 的控制席与 +37C 归属不一致时，必须已有同一精灵发送的状态 21。
    pub fn receive_sacrifice_creation(
        &mut self,
        sender: u16,
        player: &mut PlayerCharacter,
        body: &[u8],
    ) -> Result<bool> {
        let header = PassiveObjectHeader::decode(body)?;
        let Some(owner) = player.runtime.network_identity else {
            return Ok(false);
        };
        let Some(seat) = self.roster.members.iter().position(|&s| s == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.roster.local
            || owner == [0x111, sender]
            || header.owner != Some(owner)
            || header.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || self.has_object(header.identity)
        {
            return Ok(false);
        }
        let (id, part) = match header.index {
            30550 => (51, 0),
            30551 => (53, 0),
            30552 => {
                let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(body)?;
                (52, i32::from(p.motion.rotation[0]))
            }
            48012 => {
                // 82A1D3 逐个敌方对象创建，叠在同一点的敌人各有预警。用物件号而非坐标去重。
                (54, i32::from(header.identity[1]))
            }
            _ => return Ok(false),
        };
        let levels = [49, id].map(|skill| {
            GetSkillLevel(&player.runtime.skills, skill)
        });
        // 预警未传受体 ID，允许两席看到略有差异的位置，但次数不能超过房间可选敌方数。
        let targets = (id == 54).then(|| {
            let team = player.runtime.combat_team();
            self.monsters.iter().filter(|m| m.team() != team).count()
                + self
                    .apcs
                    .iter()
                    .filter(|a| a.player.runtime.combat_team() != team)
                    .count()
                + self
                    .roster
                    .members
                    .iter()
                    .flatten()
                    .filter(|&&actor| self.roster.group(actor).is_some_and(|g| g != team))
                    .count()
        });
        let Some(grant) = self
            .monsters
            .iter_mut()
            .filter(|m| {
                m.source() == Some(owner) && sacrifice_skill(m.info.monster_index) == Some(id)
            })
            .filter_map(|m| m.summoner_support.as_mut()?.grant.as_mut())
            .find(|g| {
                g.controller == sender
                    && g.levels == levels
                    && !g.used.contains(&part)
                    && targets.is_none_or(|count| g.used.len() < count)
            })
        else {
            return Ok(false);
        };
        if !player.receive_sacrifice_object(body, seat as u8, header.index)? {
            return Ok(false);
        }
        grant.used.insert(part);
        Ok(true)
    }

    /// 控制席发出的精灵 05 可能晚于角色 05，只在二者齐备时触发公共范围结算。
    pub fn has_pending_sacrifice(&self) -> bool {
        self.monsters.iter().any(|m| {
            m.summoner_support
                .as_ref()
                .is_some_and(|s| s.incoming.is_some() && s.release.is_some())
        })
    }
}

/// 751249 由精灵控制者筛选敌方，使用对象完整双标识。目标列表可为空，仍须结算派生与退场。
fn enemies(
    monsters: &[Monster],
    players: &[&mut PlayerCharacter],
    team: u16,
    sac: Sacrifice,
) -> Vec<Identity> {
    monsters
        .iter()
        .filter(|m| {
            m.active()
                && !m.acknowledged
                && m.hp > 0
                && m.team() != team
                && crate::global::motion::GetDistanceObject(sac.center, m.position(), false) <= sac.radius
        })
        .map(|m| m.identity())
        .chain(
            players
                .iter()
                .filter(|p| {
                    !p.runtime.hp.dead
                        && p.runtime.combat_team() != team
                        && crate::global::motion::GetDistanceObject(sac.center, p.runtime.position(), false) <= sac.radius
                })
                .filter_map(|p| p.runtime.network_identity),
        )
        .collect()
}

/// 751249、829110…82A1D3。范围减抗与各属性派生共用一次精灵退场，未学派生仍结算减抗。
pub(super) fn deliver(
    monsters: &mut [Monster],
    players: &mut [&mut PlayerCharacter],
    local: u16,
    seat: Option<u8>,
    out: &mut Vec<PeerMessage>,
) -> Result<()> {
    for i in 0..players.len() {
        let release = players[i].runtime.common_skills.sacrifice.take();
        let Some(owner) = players[i]
            .runtime
            .network_identity
            .filter(|_| !players[i].runtime.hp.dead)
        else {
            continue;
        };
        let team = players[i].runtime.combat_team();
        let mut selected = None;
        for slot in 0..monsters.len() {
            let m = &monsters[slot];
            let Some(id) = sacrifice_skill(m.info.monster_index) else {
                continue;
            };
            if m.source() != Some(owner) || !m.active() || m.acknowledged {
                continue;
            }
            let col = id - 51;
            let controls = m.master() == Some(local);
            let (sac, targets) = if controls {
                let Some(sac) = release else { continue };
                if m.hp <= 0
                    || m.state_packet().state == CharacterState::Down.native_code() as u8
                    || crate::global::motion::GetDistanceObject(sac.center, m.position(), false) > sac.radius
                {
                    continue;
                }
                let ids = selected.get_or_insert_with(|| enemies(monsters, players, team, sac));
                let mut arguments =
                    vec![sac.level, sac.derivatives[col as usize], ids.len() as i32];
                arguments.extend(ids.iter().flat_map(|pair| pair.map(i32::from)));
                let [network_id, object_id] = m.identity();
                monsters[slot]
                    .summoner_support
                    .get_or_insert_with(Default::default)
                    .outgoing = Some(SetStatePacket {
                    network_id,
                    object_id,
                    state: SACRIFICE_STATE,
                    arguments,
                });
                (
                    sac,
                    ids.iter()
                        .copied()
                        .collect::<std::collections::BTreeSet<_>>(),
                )
            } else {
                let orders = monsters[slot]
                    .summoner_support
                    .get_or_insert_with(Default::default);
                if let Some(sac) = release {
                    orders.release = Some(sac);
                }
                let Some(sac) = orders.release else { continue };
                let Some(packet) = orders.incoming.take() else {
                    continue;
                };
                if packet.arguments[..2] != [sac.level, sac.derivatives[col as usize]] {
                    continue;
                }
                orders.release = None;
                (
                    sac,
                    packet.arguments[3..]
                        .chunks_exact(2)
                        .map(|pair| [pair[0] as u16, pair[1] as u16])
                        .collect(),
                )
            };
            let mut pos = monsters[slot].position();
            let right = monsters[slot].right;
            let change = flat(stat::FIRE_RESISTANCE + col, -sac.resist[col as usize]);
            let thunder = (id == 54 && controls)
                .then(|| GetSkill(&players[i].runtime.skills, id))
                .flatten()
                .filter(|s| s.level > 0)
                .map(|s| GetLevelData(s, 0, s.level, None));
            let mut strikes = Vec::new();
            for target in monsters
                .iter_mut()
                .filter(|m| m.active() && m.hp > 0 && !m.acknowledged && m.team() != team)
            {
                if targets.contains(&target.identity()) {
                    target.attach_stat_group(
                        vec![change.clone()],
                        sac.duration,
                        sac.start,
                        true,
                        Some((19 + col, sac.limit)),
                    );
                }
                if thunder.is_some_and(|r| crate::global::motion::GetDistanceObject(pos, target.position(), false) <= r) {
                    strikes.push(target.position());
                }
            }
            for p in players
                .iter_mut()
                .filter(|p| !p.runtime.hp.dead && p.runtime.combat_team() != team)
            {
                if p.runtime
                    .network_identity
                    .is_some_and(|uid| targets.contains(&uid))
                {
                    p.runtime.common_skills.capped_foreign_changes(
                        19 + col,
                        sac.limit,
                        id,
                        sac.start,
                        sac.duration,
                        vec![change.clone()],
                    );
                }
                if thunder.is_some_and(|r| crate::global::motion::GetDistanceObject(pos, p.runtime.position(), false) <= r) {
                    strikes.push(p.runtime.position());
                }
            }
            pos[2] += monsters[slot].hit_height() / 2;
            if controls && sac.derivatives[col as usize] > 0 {
                if IsMyControlObject(&players[i].runtime) {
                    players[i].sacrifice_attack(id, pos, right, &strikes)?;
                } else if let Some(seat) = seat
                    && let Some(j) = players
                        .iter()
                        .position(|p| p.runtime.network_identity == Some([0x111, local]))
                    && let Ok([caster, controller]) = players.get_disjoint_mut([i, j])
                {
                    let start = caster.objects.instances.len();
                    caster.sacrifice_attack(id, pos, right, &strikes)?;
                    if let Some(state) = monsters[slot].take_sacrifice_state() {
                        out.push(ObjectMessage::State(state).message()?);
                    }
                    caster
                        .objects
                        .publish_from(seat, out, start, Some(&mut controller.objects))?;
                }
            }
            monsters[slot].exit_summon(sac.start)?;
        }
    }
    Ok(())
}
