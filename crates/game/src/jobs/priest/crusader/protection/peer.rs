//! 5DD8D0、75FB81 和 761603。施法者与受体分别由自己的控制端请求 HP，旁观席只维护附加和显示。
use crate::global::attack::GetAttackType;
use crate::global::object::{GetState, IsMyControlObject};
use super::*;
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{HpDamagePacket, ReadSkillEffect, SkillEffectData, SkillEffectPacket},
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Notifications {
    // 5DEBD5 本地演出已结束，但另一席的 4CC016 合并同步可能仍在途中。不再持有光环或保护。
    pub(super) awaiting_restore: Option<Id>,
    messages: Vec<PeerMessage>,
    payments: Vec<Payment>,
    source: Option<Id>,
    pub(super) bolts: Vec<lightning::Bolt>,
    pub(super) received: BTreeSet<Id>,
    shares: BTreeSet<(Id, u32)>,
}

/// 同一个控制席还可能控制 APC。收到网络消息或同席分摊时只由施法者执行一次。
struct Payment {
    source: Id,
    paid: i32,
    info: Option<(Id, u8, u32)>,
}

impl Payment {
    /// 75FD56 与 75FF88 衔接真实生命请求和可选的魔法反击。
    fn settle(
        &self,
        caster: &mut CharacterRuntime,
        position: impl FnOnce(Id) -> Option<[i32; 3]>,
    ) -> Result<()> {
        if caster.network_identity == Some(self.source) && !caster.hp.dead {
            if caster.hp.value > 1 {
                // 75FD0A…75FD1A 收包时再验一次上界。+40C 由实际控制席请求，表现两端共用。
                let amount = if self.paid > caster.hp.value {
                    caster.hp.value - 1
                } else {
                    self.paid
                };
                caster.instant_change_hp(-amount, false)?;
                // 75FE01 核对施法者自己挂的同来源徽章，不扣第二份额度。
                if caster
                    .common_skills
                    .protection(|p| p.emblem.as_ref())
                    .is_some_and(|v| v.source == Some(self.source))
                {
                    let p = &mut caster.common_skills.priest_protection;
                    if let Some(res) = p.resources.as_deref() {
                        p.current.as_mut().unwrap().layers.guard(
                            res,
                            caster.resources.now_ms,
                            caster.height,
                        )?;
                    }
                }
                caster.resources.play("EOS_CROSS");
            }
            if let Some((root, 1, roll)) = self.info
                && let Some(pos) = position(root)
            {
                caster.roll_lightning(false, pos, roll)?;
            }
        }
        Ok(())
    }
}

impl Notifications {
    /// 5DD17F 写入 +48 的合并标识。408890 将网络号置高字，物件号置低字。
    pub(super) fn break_shield(&mut self, source: Option<Id>, target: Option<Id>) {
        if let (Some(identity), Some([net, object])) = (source, target) {
            let data = (crate::global::network::GetObjectId([net, object])).to_le_bytes();
            self.messages.push(
                SkillEffectPacket {
                    identity,
                    skill: LIGHT as u8,
                    data,
                }
                .message(),
            );
        }
    }

    /// 命中回调保存坐标和种子时刻，物件统一在产生者的场景中登记。
    pub(super) fn create_bolts(
        &mut self,
        world: &mut ObjectWorld,
        res: &Resources,
        controlling: bool,
    ) -> Result<()> {
        for bolt in self.bolts.drain(..) {
            if controlling {
                bolt.install(world, res, None)?;
            }
        }
        Ok(())
    }
}

impl ProtectionState {
    /// 换房释放旧场景的通知和待生成物件，仍有效的个人附加保留原计时。
    pub(in crate::jobs) fn leave_room(&mut self) {
        if let Some(v) = &mut self.current {
            v.replay_shield = v.shield.is_some();
            v.peer = Default::default();
        }
    }
}

impl CharacterRuntime {
    /// 13h 与 14h 的普通攻击入口同时提供攻击源的实际所有者，区域和持续伤害不伪造来源。
    pub(crate) fn apply_damage_from(
        &mut self,
        attack: &AttackInfo,
        damage: i32,
        root: Option<Id>,
    ) -> Result<i32> {
        if let Some(v) = self.common_skills.priest_protection.current.as_mut() {
            v.peer.source = root;
        }
        self.apply_hit_damage_value(attack, damage)
    }

    /// 5DD9BC 在分摊后对来源查询防御百分比，不再次扣除护盾次数。
    pub(super) fn shared_defense(&self) -> [i32; 2] {
        if self.protected() {
            return [0, 0];
        }
        [0, 1].map(|attack_type| {
            let attack = AttackInfo {
                attack_type,
                ..Default::default()
            };
            if self.absorbs_hit(&attack) {
                0
            } else {
                self.common_skills.barrier_percent(&attack, 100)
            }
        })
    }

    /// 5DD8D0、5DD490 需要实时访问其他角色，未挂接相关附加时跳过场景快照。
    pub fn needs_protection_source(&self) -> bool {
        self.common_skills
            .priest_protection
            .current
            .as_ref()
            .is_some_and(|p| {
                !p.peer.payments.is_empty()
                    || p.emblem.is_some()
                    || p.shield
                        .as_ref()
                        .is_some_and(|s| s.effect.wind || s.source != self.network_identity)
            })
    }

    /// 按原对象身份公布当前生命、两种防御和圣愈之风状态，受体不借用其他角色的技能模板。
    pub fn protection_source(&self) -> Option<(Id, i32, [i32; 2], bool)> {
        Some((
            self.network_identity?,
            if self.hp.dead { 0 } else { self.hp.value },
            self.shared_defense(),
            !self.hp.dead
                && GetState(&self.action)
                    == CharacterState::for_job(crate::jobs::priest::PriestState::HealWind),
        ))
    }

    /// 5DD483…5DD4A1 两种屏障都检查原施法者是否仍在场景，模式一另查是否仍为状态 52。
    pub fn sync_protection_sources(&mut self, sources: &[(Id, i32, [i32; 2], bool)]) -> Result<()> {
        let Some(p) = self.common_skills.priest_protection.current.as_mut() else {
            return Ok(());
        };
        if let Some(e) = p.emblem.as_mut() {
            let source = sources.iter().find(|v| Some(v.0) == e.source);
            e.effect.source_hp = source.map_or(0, |v| v.1);
            e.effect.source_defense = source.map_or([0, 0], |v| v.2);
        }
        if p.shield.as_ref().is_some_and(|s| {
            s.source.is_some()
                && !sources
                    .iter()
                    .any(|v| Some(v.0) == s.source && (!s.effect.wind || v.3))
        }) {
            self.break_shield(false)?;
        }
        Ok(())
    }

    /// 5DD8D0 在附加队列原位分担，顺序早于或晚于网、慢速光环和其他减伤时各自截断。
    pub(crate) fn distributed_damage(&mut self, attack: &AttackInfo, damage: i32) -> Result<i32> {
        let c = &mut self.common_skills;
        let root = c
            .priest_protection
            .current
            .as_mut()
            .and_then(|p| p.peer.source.take());
        let Some(v) = c.protection(|p| p.emblem.as_ref()).filter(|v| {
            self.controlling
                && !self.hp.dead
                && v.source.is_some()
                && self.network_identity.is_some()
                && v.source != self.network_identity
                && v.effect.source_hp > 1
                && v.effect.remaining > 0
                && damage > 0
        }) else {
            return Ok(if self.damage.has_ordered_damage() {
                self.damage.adjust_damage_with(damage, c.damage_reductions(), |_, v| v)
            } else {
                c.adjust_damage(damage)
            });
        };
        let order = v.order;
        let source = v.source.unwrap();
        let effect = v.effect;
        let mut taken = None;
        let damage = self
            .damage
            .adjust_damage_with(damage, c.damage_reductions(), |at, value| {
                if at <= order || taken.is_some() {
                    return value;
                }
                let amount = truncate_i32(f64::from(value) * f64::from(effect.rate))
                    .min(effect.remaining)
                    .min(effect.source_hp - 1)
                    .max(0);
                taken = Some(amount);
                value.wrapping_sub(amount)
            });
        if let Some(amount) = taken.filter(|&a| a > 0) {
            let percent = effect
                .source_defense
                .get(GetAttackType(attack) as usize)
                .copied()
                .unwrap_or(100);
            let paid = amount.wrapping_mul(percent) / 100;
            let [net, object] = self.network_identity.unwrap();
            let mut data = [0u8; 12];
            data[..2].copy_from_slice(&net.to_le_bytes());
            data[2..4].copy_from_slice(&object.to_le_bytes());
            data[4..8].copy_from_slice(&amount.to_le_bytes());
            data[8..].copy_from_slice(&paid.to_le_bytes());
            let info =
                root.map(|root| (root, GetAttackType(attack) as u8, self.damage.random_value()));
            let message = if let Some(([net, id], kind, roll)) = info {
                let mut more = [0u8; 21];
                more[..12].copy_from_slice(&data);
                more[12..14].copy_from_slice(&net.to_le_bytes());
                more[14..16].copy_from_slice(&id.to_le_bytes());
                more[16] = kind;
                more[17..].copy_from_slice(&roll.to_le_bytes());
                SkillEffectPacket {
                    identity: source,
                    skill: EMBLEM as u8,
                    data: more,
                }
                .message()
            } else {
                SkillEffectPacket {
                    identity: source,
                    skill: EMBLEM as u8,
                    data,
                }
                .message()
            };
            let peer = &mut c.priest_protection.current.as_mut().unwrap().peer;
            peer.messages.push(message);
            peer.payments.push(Payment { source, paid, info });
            self.debit_emblem(amount, paid)?;
        }
        Ok(damage)
    }

    /// 5DDE10 以未乘防御的值累计上限，扣掉的实际生命只影响剩余的来源生命。
    fn debit_emblem(&mut self, amount: i32, paid: i32) -> Result<()> {
        let c = &mut self.common_skills;
        let p = &mut c.priest_protection;
        let current = p.current.as_mut().unwrap();
        let v = current.emblem.as_mut().unwrap();
        v.effect.remaining -= amount;
        v.effect.source_hp = v.effect.source_hp.saturating_sub(paid);
        if let Some(res) = p.resources.as_deref() {
            current
                .layers
                .guard(res, self.resources.now_ms, self.height)?;
        }
        self.resources.play("EOS_CROSS");
        if v.effect.remaining <= 0 {
            let order = v.order;
            c.detach_order(order);
        }
        Ok(())
    }

    /// 14h 的真实伤害与实际扣减不同且剩一点时，远端进入等待状态，不自行扣血。
    pub(crate) fn observe_protection_hit(&mut self, p: &HpDamagePacket) {
        if IsMyControlObject(self)
            || self.network_identity != Some(p.target)
            || p.hp != 1
            || p.damage <= p.applied
        {
            return;
        }
        let c = &mut self.common_skills;
        if let Some(order) = c.protection(|s| s.fountain.as_ref()).map(|f| f.order) {
            c.clear_order_changes(order);
            c.priest_protection
                .current
                .as_mut()
                .unwrap()
                .fountain
                .as_mut()
                .unwrap()
                .effect
                .lock
                .pending = true;
        }
    }

    /// 4BE190 保留了发起请求前的 HP。只吸收锁在一点时已发出的旧请求，新的实扣仍可正常致死。
    pub(crate) fn prior_fountain_request(&mut self, packet: &dnf_protocol::peer::HpPacket) -> bool {
        let Some(p) = self.common_skills.priest_protection.current.as_mut() else {
            return false;
        };
        if p.peer.awaiting_restore.is_none() {
            return false;
        }
        if !self.controlling
            && !self.hp.dead
            && self.hp.value == 1
            && p.peer.awaiting_restore == Some(packet.identity)
            && packet.requested.wrapping_add(packet.decrease) == 1
        {
            return true;
        }
        p.peer.awaiting_restore = None;
        false
    }

    /// 4CC016…4CC05C 合并通知重提当前 HP，差值为零。只在已触发的远端附加上对齐完成帧。
    /// 4BE190 即时治疗仍有原始差值，须由尚有效的 +34 截获，不能借此提前撤销。
    pub(crate) fn sync_fountain_hp(&mut self, packet: &dnf_protocol::peer::HpPacket) {
        if IsMyControlObject(self) || packet.requested <= 1 || packet.decrease != 0 {
            return;
        }
        let c = &mut self.common_skills;
        if let Some(v) = c
            .protection(|s| s.fountain.as_ref())
            .filter(|v| v.effect.lock.pending)
        {
            c.detach_order(v.order);
            self.resources.play("FOL_OUT_02");
        }
    }

    /// 命中通知由被攻击角色控制席发出，外层身份保留施法者。
    pub(crate) fn take_protection_notifications(&mut self) -> Vec<PeerMessage> {
        self.common_skills
            .priest_protection
            .current
            .as_mut()
            .map_or_else(Vec::new, |p| std::mem::take(&mut p.peer.messages))
    }
}

/// 75FB81 的两个 WORD 均为小端，与 408890 的合并值不同。
fn identity(data: &[u8]) -> Id {
    [
        u16::from_le_bytes([data[0], data[1]]),
        u16::from_le_bytes([data[2], data[3]]),
    ]
}

impl PlayerCharacter {
    /// 合并普通成员与实际控制的 APC，不单独更新未进入场景的名册。
    pub fn sync_priest_protection(
        players: &mut [&mut Self],
        monster: impl Fn(Id) -> Option<[i32; 3]>,
    ) -> Result<()> {
        if !players.iter().any(|p| p.runtime.needs_protection_source()) {
            return Ok(());
        }
        let mut payments = Vec::new();
        for p in &mut *players {
            if let Some(v) = p.runtime.common_skills.priest_protection.current.as_mut() {
                payments.append(&mut v.peer.payments);
            }
        }
        for payment in payments {
            let target = payment.info.and_then(|(root, kind, _)| {
                if kind != 1 {
                    return None;
                }
                players
                    .iter()
                    .find(|p| p.runtime.network_identity == Some(root))
                    .map(|p| p.runtime.position())
                    .or_else(|| monster(root))
            });
            if let Some(caster) = players
                .iter_mut()
                .find(|p| p.runtime.network_identity == Some(payment.source))
            {
                payment.settle(&mut caster.runtime, |_| target)?;
            }
        }
        // 5DD9BC 重查当前施法者的 +32C。只查询仍需分摊的实际来源，避免每个单位都遍历附加。
        use crate::combat::character_hit::HitCharacter;
        let casters: BTreeSet<_> = players
            .iter()
            .filter_map(|p| {
                p.runtime
                    .common_skills
                    .protection(|s| s.emblem.as_ref())
                    .and_then(|e| e.source)
                    .filter(|id| Some(*id) != p.runtime.network_identity)
            })
            .collect();
        let mut sources = Vec::with_capacity(players.len());
        for p in &mut *players {
            let Some(mut source) = p.runtime.protection_source() else {
                continue;
            };
            if source.1 > 1 && casters.contains(&source.0) {
                for (kind, percent) in source.2.iter_mut().enumerate() {
                    let attack = AttackInfo {
                        attack_type: kind as i32,
                        ..Default::default()
                    };
                    *percent = p.defense_against(1, &attack)?.damage_percent;
                }
            }
            sources.push(source);
        }
        for player in players {
            player.runtime.sync_protection_sources(&sources)?;
        }
        Ok(())
    }

    /// 75FE62 转移通知中的攻击所有者用于落雷定位，区别于施法者和受体。
    pub fn protection_attack_owner(effect: SkillEffectData<'_>) -> Option<Id> {
        let (h, data) = effect.parts();
        (i32::from(h.skill) == EMBLEM && data.len() == 21).then(|| identity(&data[12..]))
    }

    /// 1Ah 使用受体的网络标识核对发送席。护盾破裂使用合并标识。
    pub fn protection_recipient<'a>(body: impl ReadSkillEffect<'a>) -> Option<Id> {
        let (h, data) = body.read_skill_effect().ok()?.parts();
        match (i32::from(h.skill), data.len()) {
            (LIGHT, 4) => {
                let [object, net] = identity(data);
                Some([net, object])
            }
            (EMBLEM, 12 | 21) => Some(identity(data)),
            _ => None,
        }
    }

    /// 75FC97、761603 双向核对发送者和附加来源。只有消息里的施法者本机扣血，其他席等待 0Ch。
    pub fn receive_protection_event<'a>(
        &mut self,
        local: &mut Self,
        body: impl ReadSkillEffect<'a>,
        position: impl FnOnce(Id) -> Option<[i32; 3]>,
    ) -> Result<Option<bool>> {
        let victim = &mut self.runtime;
        if IsMyControlObject(victim) {
            return Ok(None);
        }
        let Some(id) = victim.network_identity else {
            return Ok(None);
        };
        let Ok(body) = body.read_skill_effect() else { return Ok(None) };
        if let Some(p) = body.fixed::<4>()
            && p.skill == LIGHT as u8
            && let Some(s) = victim.common_skills.protection(|s| s.shield.as_ref())
        {
            if Some(p.identity) != s.source || identity(&p.data) != [id[1], id[0]] {
                return Ok(Some(false));
            }
            victim.break_shield(true)?;
            return Ok(Some(true));
        }
        let (source, data, info) = if let Some(p) = body.fixed::<21>()
            && p.skill == EMBLEM as u8
        {
            (
                p.identity,
                <[u8; 12]>::try_from(&p.data[..12])?,
                Some((
                    identity(&p.data[12..]),
                    p.data[16],
                    u32::from_le_bytes(p.data[17..].try_into()?),
                )),
            )
        } else if let Some(p) = body.fixed::<12>()
            && p.skill == EMBLEM as u8
        {
            (p.identity, p.data, None)
        } else {
            return Ok(None);
        };
        let Some(e) = victim.common_skills.protection(|s| s.emblem.as_ref()) else {
            return Ok(Some(false));
        };
        let amount = i32::from_le_bytes(data[4..8].try_into()?);
        let paid = i32::from_le_bytes(data[8..].try_into()?);
        if source == id
            || Some(source) != e.source
            || identity(&data) != id
            || !(1..=e.effect.remaining).contains(&amount)
            || !(0..=amount).contains(&paid)
            || info.is_some_and(|(_, ty, _)| ty > 1)
        {
            return Ok(Some(false));
        }
        let caster = &mut local.runtime;
        let own =
            IsMyControlObject(caster) && caster.network_identity == Some(source) && !caster.hp.dead;
        let peer = &mut victim
            .common_skills
            .priest_protection
            .current
            .as_mut()
            .unwrap()
            .peer;
        if let Some((root, _, seed)) = info
            && !peer.shares.insert((root, seed))
        {
            return Ok(Some(false));
        }
        victim.debit_emblem(amount, paid)?;
        let payment = Payment { source, paid, info };
        if own {
            payment.settle(caster, position)?;
        } else {
            victim
                .common_skills
                .priest_protection
                .current
                .as_mut()
                .unwrap()
                .peer
                .payments
                .push(payment);
        }
        Ok(Some(true))
    }
}
