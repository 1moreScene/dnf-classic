//! 5069B0 的同队目标通知。原包携带受令者、受令者控制席与攻击归属，无发令者对象号。
use crate::global::object::{IsBoss, IsInCategory};
use super::*;
use crate::passive_object::native_rtti;
use dnf_protocol::peer::MonsterMessagePacket;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::dungeon::battle) enum Alert {
    Revenge([u16; 2]),
    Kinol([u16; 2]),
    Friendship([u16; 2]),
    Goblin { attacker: [u16; 2], retreat: bool, observer_death: bool },
}
impl Alert {
    /// 506B54、8472E6 和 7B15E6 分别取发送当时的 +2434，不能读取下一次受击的归属。
    fn attacker(self) -> [u16; 2] {
        match self {
            Self::Revenge(id) | Self::Kinol(id) | Self::Friendship(id) | Self::Goblin { attacker: id, .. } => id,
        }
    }
    /// 8472DB 与普通复仇都是 0Bh，只有 7B1380 的同族通知使用 0Eh。
    fn friendship(self) -> bool {
        matches!(self, Self::Friendship(_))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Range {
    radius: i32,
    limit: usize,
}
impl Range {
    /// 7B13FB、8470EA 同用 800 和 1200 的等级端点。两个循环都在发送后严格大于计数上限才停。
    fn load(doc: &Doc, info: &MapMonster, counts: [f32; 2]) -> Result<Self> {
        let [low, high] = doc.field("[level]")?.numbers()?;
        let scale = |a, b| {
            crate::random::interpolate_range(a, b, i32::from(info.monster_level) - low, high - low)
        };
        Ok(Self {
            radius: scale(800., 1200.) as i32,
            limit: scale(counts[0], counts[1]) as usize + 1,
        })
    }
    /// 7B5425 和 7B6584 同样打开 +300D，但只在状态 5 抽取求援，不参加 84E5C5 的受击抽取。
    fn kinol_death(id: u16) -> bool {
        native_rtti::ai_mode_callback(id) == 0x84C430 || native_rtti::lightning_kinol(id)
    }

    /// 7B5B85 与 7B5EC4 打开 +300D。847158 对编号至少 5 且不是 63 的对象覆盖上限。
    pub(super) fn goblin(doc: &Doc, info: &MapMonster) -> Result<Option<Self>> {
        let id = info.monster_index;
        if !native_rtti::sharedo(id) && !native_rtti::island_gab(id) && !Self::kinol_death(id) {
            return Ok(None);
        }
        let mut r = Self::load(doc, info, [3., 6.])?;
        if id >= 5 && id != 63 {
            r.limit = 6 + 1;
        }
        Ok(Some(r))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Family {
    Tau,
    StarFish,
    Zealot,
}

#[derive(Clone, Copy)]
pub(super) struct Friendship {
    family: Family,
    range: Range,
    chance: u32,
}

impl Friendship {
    /// 50CC56、50CC63 保存 MOB 等级两端。7B13FB 和 7B1459 按等级分别插值距离和数量。
    pub(super) fn load(doc: &Doc, info: &MapMonster) -> Result<Option<Self>> {
        let id = info.monster_index;
        let (family, chance) = if native_rtti::tau_friendship(id) {
            (Family::Tau, 10)
        } else if native_rtti::starfish(id) {
            (Family::StarFish, 10)
        } else if native_rtti::zealot_friendship(id) {
            // 835082 初始化，8341B2 和 8331BA 在自身登记时覆盖。
            (
                Family::Zealot,
                if native_rtti::zealot_father(id) {
                    20
                } else if native_rtti::zealot_pope(id) {
                    30
                } else {
                    10
                },
            )
        } else {
            return Ok(None);
        };
        Ok(Some(Self {
            family,
            chance,
            range: Range::load(doc, info, [4., 8.])?,
        }))
    }

    /// 7B1537 的次虚表 +C 依次对应 7B1350、7B1320、7B12F0，408580 取公共平面距离。
    fn accepts(self, source: &Monster, receiver: &Monster) -> bool {
        let family = match self.family {
            Family::Tau => IsInCategory(&receiver.display().categories, 22),
            Family::StarFish => native_rtti::starfish(receiver.info.monster_index),
            Family::Zealot => native_rtti::zealot_friendship(receiver.info.monster_index),
        };
        family && crate::global::motion::GetDistanceObject(source.position(), receiver.position(), false) <= self.range.radius
    }
}

impl Monster {
    /// 82E36C 在父受击前调用，牛头怪和 833E20 在其后调用，分别取该时点的 +2434。
    fn roll_friendship(&mut self, before: bool, roll: &mut impl FnMut() -> u32) {
        let Some(f) = self.data.targeting.friendship else {
            return;
        };
        if before != (f.family == Family::StarFish) {
            return;
        }
        let id = self.info.monster_index;
        if (f.family == Family::Zealot && !matches!(self.ai_condition(), Some([_, 2])))
            || (native_rtti::tau_guard_friendship(id) && self.state_packet().state == 17)
            || (native_rtti::tau_meta_friendship(id) && self.control.recent_attacker.is_none())
        {
            return;
        }
        if roll() % 100 < f.chance
            && let Some(Key::Character(attacker) | Key::Monster(attacker)) =
                self.control.recent_attacker
        {
            self.control.alerts.push(Alert::Friendship(attacker));
        }
    }

    /// 50A9D9 在 84B1DE 检查控制权之前记录来袭者。84B481 进入死亡时仍需观察席的这份归属。
    pub(in crate::dungeon::battle) fn observe_goblin_attacker(&mut self, source: Option<[u16;2]>, attack: &AttackInfo) {
        if (native_rtti::island_gab(self.info.monster_index) || Range::kinol_death(self.info.monster_index))
            && self.hp > 0 && self.state != State::Down && attack.has_damage()
        {
            self.record_active_attacker(source);
        }
    }

    /// 847074 清退避标志，再由 501600 登记的活动攻击归属提供双标识。
    fn call_goblins(&mut self, observer_death: bool) {
        self.control.goblin_retry = false;
        if let Some(Key::Character(attacker) | Key::Monster(attacker)) =
            self.control.recent_attacker
        {
            let retreat =
                self.native_ai_mode.mode != 6 && !matches!(self.ai_condition(), Some([_, 0]));
            self.control
                .alerts
                .push(Alert::Goblin { attacker, retreat, observer_death });
        }
    }

    /// 84F084、84B46A 进入死亡动作前以余数小于 50 请求同伴帮助，状态重发不再次取样。
    pub(in crate::dungeon::battle) fn goblin_death_alert(&mut self) {
        if self.data.targeting.goblin.is_some() && !Range::kinol_death(self.info.monster_index)
            && self.reaction.runtime.random_value() % 100 < 50 {
            // 84B46A 没有 84F09D 的本机控制检查。
            self.call_goblins(native_rtti::island_gab(self.info.monster_index));
        }
    }

    /// 84C5BE、852DF6 在 50EF20 之后抽取，两者均未调用 4A8E70。只有十夫长在求援后另选一句。
    pub(in crate::dungeon::battle) fn kinol_death_alert(&mut self) {
        if Range::kinol_death(self.info.monster_index) && self.reaction.runtime.random_value() % 100 < 50 {
            self.call_goblins(true);
            if !native_rtti::lightning_kinol(self.info.monster_index) {
                self.request_etc_choice(5, 2, None, true); // 84C615
            }
        }
    }

    /// 84E610、84B220 接收旧模式。在离开 6 的回调里再次通知时仍为 6，不会递归进入退避。
    pub(in crate::dungeon::battle) fn retry_goblin_alert(&mut self) {
        if self.native_ai_mode.mode == 6 && self.control.goblin_retry {
            self.call_goblins(false);
        }
    }

    /// 84733B 的条件与模式在发令时取样。无人收到时 500F50 尝试退避，随后 501530 取 ETC 台词之一。
    pub(in crate::dungeon::battle) fn goblin_unanswered(
        &mut self,
        target: Option<[i32; 3]>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        if roll() % 100 < 50 {
            if let Some(goal) = target {
                self.retreat_from(goal, now)?;
            }
            self.control.goblin_retry = true;
            self.request_speech(24, Some((roll() & 1) as usize), true); // 8473AE
        }
        Ok(())
    }

    /// 500990 的 +61C 同时控制 503C70 的换目标和 50634B 的好战性检查。
    pub(in crate::dungeon::battle) fn target_mode_exempt(mode: i32) -> bool {
        matches!(mode, 5..=7 | 9..=12 | 24)
    }

    /// 7ABF2B 从模板首项写入 +2D68，7ABDE0 判非零，与攻击 AI 子树是否成功装载无关。
    fn uses_script_ai(&self) -> bool {
        native_rtti::ai_monster(self.info.monster_index.into()) && self.info.monster_index != 0
    }

    /// 507A19 在 5069B0 检查 +2434 以前就已取样。保留每次通知各自的双标识。
    fn roll_alert(&mut self, roll: &mut impl FnMut() -> u32) {
        if roll() % 100 < 50
            && let Some(Key::Character(id) | Key::Monster(id)) = self.control.recent_attacker
        {
            self.control.alerts.push(Alert::Revenge(id));
        }
    }

    /// 控制席执行 +274。86EB28 额外调用一次，50A257 仅在类型 3、8 调用。此时尚未到 50A9D9。
    pub(in crate::dungeon::battle) fn begin_alert(&mut self, mut roll: impl FnMut() -> u32) {
        if self.uses_script_ai() {
            return;
        }
        self.roll_friendship(true, &mut roll);
        if native_rtti::alert_before_hit(self.info.monster_index) {
            self.roll_alert(&mut roll);
        }
        if IsBoss(self.info.monster_type) {
            self.roll_alert(&mut roll);
            self.kinol_hit_command(&mut roll);
            // 7F9B90 的第二次抽样与仇恨通知无关。
            if self.info.monster_index==40 && roll()%100<5 && let Some(d)=&mut self.doll_master {d.pending_fields+=1;}
        }
    }

    /// 50A9F2 受击打断模式 11。7F9459 在父回调之后使用更新后的 +2434，旧条件 −1 也非零。
    pub(in crate::dungeon::battle) fn finish_alert(
        &mut self,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        if self.native_ai_mode.mode == 11 {
            self.change_native_ai_mode(4, now)?;
        }
        self.roll_friendship(false, &mut roll);
        // 84E5C5、84B1D5 在控制端执行父受击回调后，另取一次 10% 的样本。
        if self.data.targeting.goblin.is_some() && !Range::kinol_death(self.info.monster_index)
            && roll() % 100 < 10 {
            self.call_goblins(false);
        }
        if self.doll_master.is_some(){self.doll_master_hit(now)?;}
        let id = self.info.monster_index;
        if matches!(self.ai_condition(), Some([0, 1 | 2]))
            && (native_rtti::golem_alert(id) || native_rtti::dogri_alert(id))
        {
            self.roll_alert(&mut roll);
        }
        Ok(())
    }

    /// 503CF9 和 50B31D 顺序检查类别，近战优先，未声明这两类时保持原模式。
    fn combat_mode(&mut self, now: i32) -> Result<()> {
        if IsInCategory(&self.display().categories, 11) {
            self.change_native_ai_mode(9, now)?;
        } else if IsInCategory(&self.display().categories, 12) {
            self.change_native_ai_mode(10, now)?;
        }
        Ok(())
    }

    /// 503D50 在 +650 之后读取当前目标。+265C 是越过目标半个视野的横坐标，最后整体截断。
    pub(in crate::dungeon::battle) fn choose_alert_mode(
        &mut self,
        x: Option<i32>,
        now: i32,
        roll: u32,
        friendship: bool,
    ) -> Result<()> {
        if let Some(x) = x
            && roll % 100 < 50
            && !IsInCategory(&self.display().categories, 12)
        {
            let half = f64::from(self.sight.unwrap_or(0)) * 0.5;
            self.native_ai_mode.crossing_x = crate::numeric::truncate_i32(
                f64::from(x) + if self.position()[0] < x { half } else { -half },
            );
            self.change_native_ai_mode(11, now)
        } else if friendship {
            // 7B12AD 忽略 +63C 的返回值，只有 503CF9 补选模式 9、10。
            Ok(())
        } else {
            self.combat_mode(now)
        }
    }

    /// 50B2C5 比较原运动方向和边界，50B489 严格超过十秒退出追击。
    pub(in crate::dungeon::battle) fn advance_alert_mode(&mut self, now: i32) -> Result<()> {
        if !self.native_ai_mode_due(now) {
            return Ok(());
        }
        match self.native_ai_mode.mode {
            11 if self.control.target.is_none() => self.change_native_ai_mode(13, now),
            11 => {
                let x = self.position()[0];
                let goal = self.native_ai_mode.crossing_x;
                let velocity = self.walking_velocity[0];
                if (velocity < 0. && x <= goal) || (velocity > 0. && x >= goal) {
                    self.combat_mode(now)?;
                }
                Ok(())
            }
            9 | 10 if now.wrapping_sub(self.native_ai_mode.entered) > 10000 => {
                self.change_native_ai_mode(13, now)
            }
            _ => Ok(()),
        }
    }
}

impl Battle {
    /// 51CC50 只查仍登记的活动实例。远端角色也使用当前房间的实体与伪装状态。
    pub(super) fn alert_target<'a>(
        &'a self,
        id: [u16; 2],
        player: &'a PlayerCharacter,
        others: &[&'a PlayerCharacter],
    ) -> Option<Target<'a>> {
        if let Some(p) = std::iter::once(player)
            .chain(others.iter().copied())
            .find(|p| p.runtime.network_identity == Some(id))
        {
            return Some(Target::Actor(p, p.runtime.combat_team()));
        }
        if let Some(a) = self
            .apcs
            .iter()
            .find(|a| !a.acknowledged && a.identity() == id)
        {
            return Some(Target::Actor(&a.player, a.team));
        }
        self.monsters
            .iter()
            .find(|m| !m.acknowledged && m.identity() == id)
            .map(Target::Monster)
    }

    /// 501AA0 校验头部后调用 503C70。501B7F 位于回调之外，未能换目标也可请求复仇台词。
    pub(in crate::dungeon::battle) fn accept_alert(
        &mut self,
        p: &MonsterMessagePacket,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<bool> {
        let [a, b] = p.arguments.as_slice() else {
            return Ok(false);
        };
        let (Ok(a), Ok(b)) = (u16::try_from(*a), u16::try_from(*b)) else {
            return Ok(false);
        };
        if !matches!(p.command, 0x0b | 0x0e) || !self.roster.members.contains(&Some(p.controller)) {
            return Ok(false);
        }
        let Some(i) = self.monsters.iter().position(|m| {
            m.identity() == p.object && !m.acknowledged && m.master() == Some(p.controller)
        }) else {
            return Ok(false);
        };
        self.apply_alert(
            i,
            if p.command == 0x0e {
                Alert::Friendship([a, b])
            } else {
                Alert::Revenge([a, b])
            },
            player,
            others,
            now,
        )
    }

    /// 单机发令已持有受体下标，避免每个同伴再从头查找一次。两端在同一入口检查 +38。
    fn apply_alert(
        &mut self,
        i: usize,
        alert: Alert,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<bool> {
        let m = &self.monsters[i];
        let reject = if alert.friendship() {
            m.data.targeting.friendship.is_none()
        } else {
            m.uses_script_ai()
        };
        if reject {
            return Ok(false);
        }
        let old = m.control.target;
        let (changed, x) = if !Monster::target_mode_exempt(m.native_ai_mode.mode)
            && let Some(target) = self.alert_target(alert.attacker(), player, others)
        {
            let current = match old {
                Some(Key::Monster(id) | Key::Character(id)) => {
                    self.alert_target(id, player, others)
                }
                _ => None,
            };
            let change = current.is_some()
                && !IsInCategory(&m.display().categories, 25)
                && target.visible_to(m)
                && old != target.key();
            let x = if change {
                Some(target.position()[0])
            } else {
                current.map(|t| t.position()[0])
            };
            let next = target.key();
            let m = &mut self.monsters[i];
            if change {
                m.assign_ai_target(next, now, false);
            }
            (change, Some(x))
        } else {
            (false, None)
        };
        let m = &mut self.monsters[i];
        if let Some(x) = x {
            m.choose_alert_mode(
                x,
                now,
                player.runtime.damage.random_value(),
                alert.friendship(),
            )?;
        } else if alert.friendship() {
            // 7B1254 和 7B128E 在发言前返回。
            return Ok(true);
        }
        if changed {
            let (id, pos, height) = (m.identity(), m.position(), m.hit_height());
            self.monster_resources.feedback.play(
                true,
                &mut m.objects,
                id,
                pos,
                height,
                m.data.floating_height,
                [0; 2],
                now,
            )?;
        }
        m.request_speech(23, None, true);
        Ok(true)
    }

    /// 5069C9 按世界登记顺序遍历同队。包头控制者属于受体。单机也执行同一个接收回调。
    pub(in crate::dungeon::battle) fn dispatch_alerts(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<()> {
        for i in 0..self.monsters.len() {
            // 7F9D50 只点名已关联的石巨人，接收端仍走 506B24 的通用 0Bh。
            let m=&mut self.monsters[i];
            if let Some(d)=&mut m.doll_master
                && let Some(attacker)=d.last_target.take()
                && let Some(object)=d.linked
                && m.master()==Some(self.roster.local)
                && let Some(j)=self.monsters.iter().position(|g|g.identity()==object&&g.hp>0&&!g.acknowledged&&g.native_ai_mode.mode!=9)
                && let Some(controller)=self.monsters[j].master() {
                let m=&mut self.monsters[i];
                m.doll_master.as_mut().unwrap().command=now.wrapping_sub(m.created);
                m.native.sounds.push("DOLL_COMMAND");
                m.control.recent_attacker=None;
                if self.roster.members.iter().flatten().count()>1 {
                    self.summons.created.push(MonsterMessagePacket{object,controller,command:0x0b,arguments:attacker.map(i32::from).to_vec()}.message()?);
                }
                self.apply_alert(j,Alert::Revenge(attacker),player,others,now)?;
            }
            if self.monsters[i].control.alerts.is_empty() {
                continue;
            }
            let mut requests = std::mem::take(&mut self.monsters[i].control.alerts);
            let source = &self.monsters[i];
            if source.master() != Some(self.roster.local) {
                requests.retain(|a| matches!(a, Alert::Goblin { observer_death: true, .. }));
            }
            if source.acknowledged || requests.is_empty() {
                continue;
            }
            let boss = IsBoss(source.info.monster_type);
            let mut receivers = self
                .monsters
                .iter()
                .enumerate()
                .filter_map(|(j, m)| {
                    if i == j
                        || m.acknowledged
                        || source.team() != m.team()
                        || IsBoss(m.info.monster_type)
                    {
                        return None;
                    }
                    let rank = source
                        .target_order
                        .get(&Key::Monster(m.identity()))
                        .copied()
                        .unwrap_or(usize::MAX);
                    Some((rank, j, m.identity(), m.master()?))
                })
                .collect::<Vec<_>>();
            receivers.sort_by_key(|row| row.0);
            let multiplayer = self.roster.members.iter().flatten().count() > 1;
            for alert in requests {
                if let Alert::Kinol(target) = alert {
                    self.dispatch_kinol(i, target, player, others, multiplayer, now)?;
                    continue;
                }
                let [a, b] = alert.attacker();
                let f = if alert.friendship() {
                    self.monsters[i].data.targeting.friendship
                } else {
                    None
                };
                let mut count = 0;

                for &(_, j, object, controller) in &receivers {
                    let source = &self.monsters[i];
                    let receiver = &self.monsters[j];
                    if let Some(f) = f {
                        if count >= f.range.limit {
                            break;
                        }
                        if !f.accepts(source, receiver) {
                            continue;
                        }
                    } else if matches!(alert, Alert::Goblin { .. }) {
                        // 84723B、847253：按类别 21 和平面距离判断，复仇的可见性检查不适用于这一发送器。
                        let Some(r) = source.data.targeting.goblin else {
                            continue;
                        };
                        if count >= r.limit {
                            break;
                        }
                        if !IsInCategory(&receiver.display().categories, 21)
                            || crate::global::motion::GetDistanceObject(source.position(), receiver.position(), false) > r.radius
                        {
                            continue;
                        }
                    } else if !boss && !Target::Monster(receiver).visible_to(source) {
                        continue;
                    }
                    count += 1;
                    if multiplayer {
                        let packet = MonsterMessagePacket {
                            object,
                            controller,
                            command: if alert.friendship() { 0x0e } else { 0x0b },
                            arguments: vec![a.into(), b.into()],
                        };
                        self.summons.created.push(packet.message()?);
                    }
                    self.apply_alert(j, alert, player, others, now)?;
                }
                if let Alert::Goblin { retreat, .. } = alert {
                    if count == 0 && retreat {
                        let goal = match self.monsters[i].control.target {
                            Some(Key::Character(id) | Key::Monster(id)) => {
                                self.alert_target(id, player, others).map(|t| t.position())
                            }
                            _ => None,
                        };
                        self.monsters[i].goblin_unanswered(goal, now, || {
                            player.runtime.damage.random_value()
                        })?;
                    }
                    continue;
                }
                if alert.friendship() {
                    continue;
                }
                let m = &mut self.monsters[i];
                let (id, pos, height) = (m.identity(), m.position(), m.hit_height());
                self.monster_resources.feedback.exclamation(
                    &mut m.objects,
                    id,
                    pos,
                    height,
                    m.data.floating_height,
                    now,
                )?;
            }
        }
        Ok(())
    }
}
