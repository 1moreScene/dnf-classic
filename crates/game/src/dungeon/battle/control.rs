//! 50E422 房主检查控制权。50FC30 逐怪物计算，控制者与 AI 目标、攻击归属和房主席位彼此独立。
use crate::global::object::IsMyControlObject;
use super::*;
use dnf_protocol::{party::Party, peer::ObjectMessage};

/// 500902、50FE75 均写入对象时钟的下次检查时刻。
const INTERVAL: i32 = 2000;

#[derive(Default)]
pub(super) struct Master {
    actor: Option<u16>,
    next: i32,
    pub(super) target: Option<crate::action::Key>,
    /// +2438 记录对象建立后的已用时间；换主不重置，与普通 AI 的 333ms 时钟独立。
    pub(super) target_time: i32,
    /// +2434 是活动攻击归属；+22D8 的最近有效角色仍独立保存在 attacker。
    pub(super) recent_attacker: Option<crate::action::Key>,
    /// 506B54 在受击回调中捕获原归属，遍历同队时不能改用刚写入的下一次攻击者。
    pub(super) alerts: Vec<targeting::Alert>,
    /// 84737F 的 +300C，只有未能通知任何哥布林且通过退避抽签时才置位。
    pub(super) goblin_retry: bool,
    pub(super) attacker: Option<u16>,
    pub(super) changed: bool,
    pub(super) check_position: bool,
    // 清场通知到达时可能尚未分配控制者，标记只跟随当时命中的对象。
    pub(super) pending_sweep: Option<death::Sweep>,
    pub(super) path: path::Path,
    pub(super) heading: Option<walking::Heading>,
}

impl Master {
    /// A175 5008F0 先推迟复查。同一控制者保留朝向和警戒，不重启运动同步。
    #[allow(non_snake_case)]
    fn setMaster(&mut self, actor: Option<u16>, now: i32) -> bool {
        self.next = now.wrapping_add(INTERVAL);
        if self.actor == actor {
            return false;
        }
        self.actor = actor;
        self.alerts.clear();
        self.check_position = true;
        self.heading = None;
        true
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Roster {
    pub(super) local: u16,
    pub(super) host: u16,
    pub(super) members: [Option<u16>; 8],
    pub(super) groups: Option<[u16; 8]>,
    pub(super) separate_teams: bool,
}

impl Roster {
    /// 频道下发房主席位，离开队伍的成员不再作为控制候选。
    fn new(local: u16, party: Option<Party>) -> Self {
        Self {
            local,
            host: party.map_or(local, |p| p.host()),
            members: {
                let mut seats = [None; 8];
                seats[..4].copy_from_slice(&party.map_or([Some(local), None, None, None], |p| p.members));
                seats
            },
            groups: None,
            separate_teams: false,
        }
    }

    /// 56BF10、56C5AA 给参战角色分组。地下城本队仍使用 4954EE 的零组。
    pub(super) fn group(&self, actor: u16) -> Option<u16> {
        let seat = self.members.iter().position(|a| *a == Some(actor))?;
        if self.groups.is_none() && self.separate_teams {return Some(seat as u16);}
        let group = self.groups.map_or(0, |groups| groups[seat]);
        (group != 2).then_some(group)
    }
}

impl Monster {
    /// 4A9980 沿普通物件的 +528 取 +16C。4ADBA3 在怪物退场时清指针，之后转取房主。
    fn projectile_controller(&self, host: u16) -> Option<u16> {
        if self.acknowledged && self.death_ready() {
            Some(host)
        } else {
            self.master()
        }
    }

    /// 06 与离队只改变发送资格，保留原飞行时钟、命中表和 15h 登记号。
    pub(super) fn sync_projectile_control(&mut self, roster: &Roster) {
        if !self.objects.instances.is_empty() {
            let local = self.projectile_controller(roster.host) == Some(roster.local);
            self.objects.transfer_projectiles(self.identity(), local);
        }
    }

    /// 4BB110 对象的 +4C8。未分配时不允许任何一端推进决策。
    pub fn master(&self) -> Option<u16> {
        self.control.actor
    }

    /// 5008F0 和 4BB0D0 只在归属改变时撤销旧基准。保持命中历史、动作进度和已经投出的物件。
    pub(super) fn set_master(&mut self, master: Option<u16>, now: i32) {
        if !self.control.setMaster(master, now) {
            return;
        }
        // 836FBD 只允许控制席起读条，06 没有传递未完成投放的方式和时钟。
        if let Some(flight) = self.zepplin.as_mut() {
            flight.pending_return = false;
            flight.pending_unload = false;
            self.cancel_zepplin_unload();
            self.finish_zepplin_delivery();
        }
        self.pending_get_up = None;
        // 4FC5C4 仅原控制端可请求闭眼，交接不把尚未提交的请求移给新控制端。
        self.native.eye_pending = false;
        self.publish_condition = self.condition.is_some();
        self.sync.reset();
        self.sync.resuming = self.last.is_some();
        self.state_changed = true;
    }

    /// 06 必须先于新控制周期的首个基准。旧控制周期尚未提交的生命和 MP 按原顺序先发。
    pub(super) fn publish_master(&mut self, out: &mut Vec<dnf_protocol::nudp::PeerMessage>) -> Result<()> {
        if std::mem::take(&mut self.control.changed)
            && (!self.acknowledged || !self.is_map_monster())
            && let Some(actor) = self.master()
        {
            if let Some(change) = self.sync.outgoing_hp.take() {
                out.push(change.message());
            }
            // 只提交 4CC05C 已经触发的通知。06 正文没有 MP 或效果计时字段。
            if let Some(change) = self.sync.outgoing_mp.take() {
                out.push(change.message());
            }
            out.push(
                ObjectMessage::SetMaster {
                    object: self.identity(),
                    actor,
                }
                .message()?,
            );
        }
        Ok(())
    }

    /// 501BB0 只允许状态零、二重新分配。失去原控制者时不受动作和两秒门限制。
    fn needs_master(&self, now: i32) -> bool {
        !self.acknowledged
            && self.killer.is_none()
            && self.pending_blast.is_none()
            && (self.master().is_none()
                || (self.hp > 0
                    && now.wrapping_sub(self.control.next) >= 0
                    && matches!(self.state_packet().state, 0 | 2)))
    }
}

/// 408580→4A6CE0 先将 Y 差除以深度倍率并向零取整，再开平方取整。保留原 32 位回绕。
pub(super) fn distance([x, y, _]: [i32; 3], [tx, ty, _]: [i32; 3]) -> i32 {
    crate::global::motion::GetDistance([x, y], [tx, ty], false)
}

#[derive(Clone, Copy)]
struct Candidate {
    actor: u16,
    position: Option<[i32; 3]>,
    count: i32,
}
impl Candidate {
    /// 50FE10…50FE50 两个关联可以同时命中。51C4D0 查询失败时使用原分支的 640。
    fn cost(self, position: [i32; 3], master: &Master) -> i32 {
        let distance = self.position.map_or(640, |p| distance(position, p));
        let associated = i32::from(
            matches!(master.target, Some(crate::action::Key::Character([_, id])) if id == self.actor),
        ) + i32::from(master.attacker == Some(self.actor));
        distance
            .wrapping_sub(50 * associated)
            .wrapping_add(100 * self.count)
    }
}

/// 50FE52 相同代价保留首个候选。固定座次遍历，掉线不压缩名册。
fn choose(position: [i32; 3], master: &Master, candidates: &[Candidate]) -> Option<u16> {
    candidates
        .iter()
        .min_by_key(|c| c.cost(position, master))
        .map(|c| c.actor)
}

impl Battle {
    /// 09、17、33 收包先按实际登记的攻击 PTL 查当前控制席。未涉及的对象继续核对原发射席。
    pub fn monster_projectile_sender(&self, sender: u16, id: [u16; 2]) -> Option<bool> {
        let m = self.monsters.iter().find(|m| m.objects.instances.iter().any(|o| {
            o.peer_id == Some(id) && o.follows_monster_control(m.identity())
        }))?;
        Some(sender != self.roster.local && self.roster.members.contains(&Some(sender))
            && m.projectile_controller(self.roster.host) == Some(sender))
    }

    /// 异常状态由目标的当前控制席位发布；已退出、已回收和本地控制的目标不接受回放。
    pub fn remote_apc(&mut self, sender: u16, id: [u16; 2]) -> Option<&mut super::Apc> {
        if sender == self.roster.local || !self.roster.members.contains(&Some(sender)) {
            return None;
        }
        self.apcs.iter_mut().find(|a| {
            a.identity() == id
                && a.master == Some(sender)
                && !a.acknowledged
                && !IsMyControlObject(&a.player.runtime)
        })
    }
    /// 494899、4953C1 在进房时按已占用席位增加视野和好战性。控制权转移和中途离队不重算。
    fn install_map_monsters(&mut self, now: i32) {
        for a in &mut self.apcs {a.setMaster(self.roster.host,self.roster.local);}
        let extra = self
            .roster
            .members
            .iter()
            .flatten()
            .count()
            .saturating_sub(1) as i32;
        for m in &mut self.monsters {
            if m.is_map_monster() {
                m.apply_map_party(extra);
            }
            m.set_master(Some(self.roster.host), now);
        }
        self.register_party_targets();
    }

    /// 495634 生成时统一从 HOST_INFO 解析角色，随后每只怪物独立更换归属。
    pub fn install_control(&mut self, local: u16, party: Option<Party>, now: i32) {
        self.roster = Roster::new(local, party);
        self.install_map_monsters(now);
    }

    /// B29030…B29061 按战场八席登记，保留空席。B28C8E 的网络房主在本频道取第一个有效席。
    pub fn install_war_control(
        &mut self,
        info: &dnf_protocol::warroom::WarRoomInfo,
        now: i32,
    ) -> Result<()> {
        let members = info.members();
        let local = self.roster.local;
        ensure!(self.monster_difficulty.war_room, "not a war map");
        let host = members.iter().flatten().next().copied().context("missing war host")?;
        ensure!(members.contains(&Some(local)), "missing local war seat");
        let mut present = std::collections::BTreeSet::new();
        ensure!(members.iter().flatten().all(|&id|present.insert(id)), "duplicate war actor");
        let groups = std::array::from_fn(|seat| {
            crate::dungeon::warroom::seat_group(info, seat as u8).unwrap_or(2)
        });
        self.roster = Roster { local, host, members, groups: Some(groups), separate_teams: false };
        self.retain_members();
        for monster in &mut self.monsters {
            if !monster.acknowledged && (monster.master().is_none()
                || (monster.is_map_monster() && monster.master() != Some(host)))
            {
                monster.set_master(Some(host), now);
                monster.control.changed = false;
                monster.sync_projectile_control(&self.roster);
            }
        }
        self.refresh_target_order();
        Ok(())
    }

    /// 4A998C 仍由房主控制 MAP。按原八席保留空位，观察者不能分配召唤物或接管 AI。
    pub fn install_pvp_control(&mut self, info: &dnf_protocol::pvp::PvpRoomInfo) -> Result<()> {
        let mut groups = [0; 8];
        let mut members = [None; 8];
        let mut host = None;
        for &s in &info.seats.changes {
            if s.actor == dnf_protocol::pvp::EMPTY { continue; }
            let i = usize::from(s.seat);
            ensure!(i < members.len(), "invalid PVP control seat");
            if s.seat == info.state.host { host = Some(s.actor); }
            // 观察席也要解码 04、05 及重放，但不能作为 06 的受让者。
            groups[i] = s.group().context("invalid PVP control group")?.into();
            members[i] = Some(s.actor);
        }
        self.roster.host = host.context("missing PVP map host")?;
        self.roster.members = members;
        self.roster.groups = Some(groups);
        Ok(())
    }

    /// 切换地图只携带有效成员和房主，不能把旧图的对象归属带到新 UID。
    pub fn enter_from(&mut self, previous: &Battle, now: i32) {
        self.roster = previous.roster;
        self.roster.separate_teams=false;
        self.install_map_monsters(now);
    }

    /// 需要角色本人槽表的频道命令始终携带本机角色编号。
    pub fn local_actor(&self) -> u16 {
        self.roster.local
    }

    /// 4A998C 没有父对象的机关由当前房主控制。
    pub fn host_actor(&self) -> u16 {
        self.roster.host
    }

    /// 房主负责选择控制者，与单只怪物是否由本机控制无关。
    pub fn is_host(&self) -> bool {
        self.roster.local == self.roster.host
    }

    /// 505D99…505DD4 只解除指向离线对象的引用。房主交接不会收回其他队员仍控制的怪物。
    pub fn retain_control(&mut self, party: Option<Party>) -> bool {
        let previous = self.roster.host;
        self.roster = Roster::new(self.roster.local, party);
        self.retain_members();
        previous != self.roster.host
    }

    /// 普通队伍和战场名册共用离席清理，按实际网络身份解除索敌、攻击来源、弹体和召唤控制。
    fn retain_members(&mut self) {
        for a in &mut self.apcs {
            if !self.roster.members.contains(&a.master){a.setMaster(self.roster.host,self.roster.local);}
        }
        let actor_ids: std::collections::BTreeSet<_> = self.roster.members.iter().flatten()
            .map(|id| [0x111, *id]).chain(self.apcs.iter().filter(|a|!a.acknowledged).map(Apc::identity)).collect();
        for m in &mut self.monsters {
            let present = |id: &u16| self.roster.members.contains(&Some(*id));
            m.retain_script_targets(|key| match key {
                crate::action::Key::Character(id) => actor_ids.contains(&id),
                _ => true,
            });
            m.control.target = m.control.target.filter(|target| match target {
                crate::action::Key::Character(id) => actor_ids.contains(id),
                _ => true,
            });
            m.control.recent_attacker = m.control.recent_attacker.filter(|target| match target {
                crate::action::Key::Character(id) => actor_ids.contains(id),
                _ => true,
            });
            m.control.attacker = m.control.attacker.filter(present);
            if m.master().is_some_and(|a| !present(&a)) {
                m.set_master(None, m.last.unwrap_or(m.created));
                m.control.changed = false;
            }
            m.sync_projectile_control(&self.roster);
        }
        self.drop_missing_sources();
    }

    /// 942E5A 从本房间注册表同时解析对象与控制角色。旧房、越权、已删除对象均不能改变归属。
    pub fn receive_master(&mut self, sender: u16, object: [u16; 2], actor: u16) -> bool {
        if sender != self.roster.host
            || sender == self.roster.local
            || self.roster.group(actor).is_none()
        {
            return false;
        }
        if let Some(a)=self.apcs.iter_mut().find(|a|a.identity()==object && !a.acknowledged){
            if a.master==Some(actor){return false;}
            a.setMaster(actor,self.roster.local);
            return true;
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == object && !m.acknowledged)
        else {
            self.defer_summon_master(object, actor);
            return false;
        };
        if self.monster_difficulty.war_room && m.is_map_monster() || m.master() == Some(actor) {
            return false;
        }
        // 已收到房主的 06，前一控制周期排队的 0D 不能在再次接管时发送。
        m.sync.outgoing_mp = None;
        m.set_master(Some(actor), m.last.unwrap_or(m.created));
        m.sync_projectile_control(&self.roster);
        true
    }

    /// 50FC80 收集本房的真实玩家。50FD33 统计 +2C(11) 对象，排除待选怪物自身。
    pub(super) fn distribute(
        &mut self,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) {
        // 本频道仅接受战场房主对通知 91 怪物的击杀报告，普通地图的两秒复查不得改走另一席。
        // 角色召唤物仍有自己的归属和 06 交接流程。
        let war_room = self.monster_difficulty.war_room;
        let needs = |m: &Monster| !(war_room && m.is_map_monster()) && m.needs_master(now);
        if !self.is_host() || !self.monsters.iter().any(needs) {
            return;
        }
        let mut candidates: Vec<_> = self
            .roster
            .members
            .into_iter()
            .flatten()
            .filter_map(|actor| {
                let p = std::iter::once(player)
                    .chain(others.iter().copied())
                    .find(|p| p.runtime.network_identity == Some([0x111, actor]))?;
                if self.roster.groups.is_some() && (p.runtime.pvp_hit_group().is_none() || self.roster.group(actor).is_none()) {
                    return None;
                }
                // 4CDBE0 普通玩家本体的 +16C 指回本人。
                Some(Candidate {
                    actor,
                    position: Some(p.runtime.position()),
                    count: 1,
                })
            })
            .collect();
        for m in &self.monsters {
            if !m.acknowledged
                && let Some(c) = candidates.iter_mut().find(|c| Some(c.actor) == m.master())
            {
                c.count += 1;
            }
        }
        for m in &mut self.monsters {
            if !needs(m) {
                continue;
            }
            if let Some(c) = candidates.iter_mut().find(|c| Some(c.actor) == m.master()) {
                c.count -= 1;
            }
            // 7FE813、7FE824 在分身结束前将两者置于场景外。分配用原坐标，04 仍保留场景锚点。
            let position = if m.dragon_hidden() { [-10000, 0, 0] } else { m.position() };
            let next = choose(position, &m.control, &candidates);
            m.control.next = now.wrapping_add(INTERVAL);
            if next.is_some() && next != m.master() {
                if m.master() == Some(self.roster.local) && m.active() {
                    m.sync.outgoing_hp = m.hp_change().filter(|p| p.decrease != 0);
                }
                m.set_master(next, now);
                m.control.changed = true;
            }
            if let Some(c) = candidates.iter_mut().find(|c| Some(c.actor) == m.master()) {
                c.count += 1;
            }
        }
    }

    /// 50FF2E 只由房主发送 06。先发布控制权，再发送新控制者的完整运动基准。
    pub(super) fn publish_masters(
        &mut self,
        out: &mut Vec<dnf_protocol::nudp::PeerMessage>,
    ) -> Result<()> {
        if self.is_host() {
            for m in &mut self.monsters {
                m.publish_master(out)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "control_test.rs"]
mod tests;
