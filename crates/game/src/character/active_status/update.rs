//! CNRDActiveStatus 的属性、命中、到期及控制端数值消费者。
use crate::global::attack::GetCurrentAttackeDamageAct;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus, ReleaseActiveStatus};
use super::{ActiveStatus::*, *};
use crate::attack::AttackInfo;
use crate::character::attributes::AttributeValue;
use dnf_pvf::character::STATUS_RESISTANCE_TAGS;

#[derive(Clone, Debug, Default)]
pub struct StatusModifiers {
    speed: [f32; 2],
    primary: [i32; 4],
    fire: i32,
    resistance: [bool; STATUS_RESISTANCE_TAGS.len()],
    broken: [bool; 2],
}
impl StatusModifiers {
    /// 在装备和成长的最终值上应用 525F40，不反写来源，解除时不会丢失期间的穿戴变化。
    pub(crate) fn apply(&self, tag: &str, mut value: AttributeValue) -> AttributeValue {
        use dnf_pvf::character::ATTRIBUTE_TAGS;
        match tag {
            "[move speed]" => value.multiplier += self.speed[0],
            "[attack speed]" => value.multiplier += self.speed[1],
            "[fire resistance]" => value.add_base(self.fire),
            _ => {
                if let Some(i) = ATTRIBUTE_TAGS[2..6].iter().position(|&s| s == tag) {
                    value.add_base(self.primary[i]);
                    if self.broken[i % 2] {
                        value.multiplier = 0.;
                    }
                } else if let Some(i) = STATUS_RESISTANCE_TAGS.iter().position(|&s| s == tag)
                    && self.resistance[i]
                {
                    value.base = 1000;
                }
            }
        }
        value
    }
}
impl ActiveStatuses {
    /// 526018..52640D，抗性槽与四维按 CHR 内存次序处理，破坏倍率仅用于 211 对象。
    pub(crate) fn modifiers(&self, flags: u32) -> StatusModifiers {
        let mut m = StatusModifiers::default();
        for (kind, s) in self.active() {
            for v in &s.instances {
                let p = &v.parameters;
                if matches!(kind, Freeze | Stun | Stone | Sleep | Hold)
                    && let Some(i) = kind.resistance_index()
                {
                    m.resistance[i] = true;
                }
                match kind {
                    Slow | Haste => {
                        for (speed, &amount) in m.speed.iter_mut().zip(p) {
                            let sign = if kind == Slow { -1. } else { 1. };
                            *speed = (f64::from(*speed)
                                + f64::from(amount) * f64::from(0.01_f32) * sign)
                                as f32;
                        }
                    }
                    Curse | Bless => {
                        for (stat, &amount) in m.primary.iter_mut().zip(p) {
                            *stat = if kind == Curse {
                                stat.wrapping_sub(amount)
                            } else {
                                stat.wrapping_add(amount)
                            };
                        }
                    }
                    Freeze => m.fire = -20,
                    Stone => m.primary[1] = m.primary[1].wrapping_add(100),
                    WeaponBreak | ArmorBreak if flags & 0x211 == 0x211 => {
                        m.broken[usize::from(kind == ArmorBreak)] = true
                    }
                    _ => {}
                }
            }
        }
        m
    }
}
impl CharacterRuntime {
    /// 52AA0E/52AB83 → 4DEF10 → 45C950，只为本地角色输出逐次成功的部位请求。
    pub(super) fn request_status_wear(&mut self, kind: ActiveStatus, count: i32) {
        let status = &mut self.resources.statuses;
        let slot = if kind == WeaponBreak {
            9
        } else {
            // 93F9D0 使用房间随机基准加调用点给定编号的十倍。
            11 + crate::random::room_random(status.room_seed, 0x14a6c9a, 4) as u8
        };
        for _ in 0..count {
            self.request_wear(slot, -1);
        }
    }
    /// 4C0150 消费当前碰撞源的已安装 ATK，火属性先解冻，再按三个槽顺序尝试附加。
    pub fn apply_attack_statuses(
        &mut self,
        attack: &AttackInfo,
        source: ActiveStatusSource,
    ) -> Result<()> {
        if !IsMyControlObject(self) || self.hp.dead {
            return Ok(());
        }
        // 472480 遍历当前攻击的整组元素，混合属性含火也生效。无属性和其它元素不解除。
        let fire = dnf_pvf::attack::elemental_property("[fire element]");
        if IsValidActiveStatus(self, Freeze) && attack.elemental_properties.contains(&fire) {
            ReleaseActiveStatus(self, Freeze, true)?;
        }
        let phase =
            (GetState(&self.action) == CharacterState::Damage).then_some(crate::global::state::GetDownState(&self.action));
        if self
            .resources
            .statuses
            .wakes_on_attack(phase, GetCurrentAttackeDamageAct(attack))
        {
            ReleaseActiveStatus(self, Sleep, true)?;
        }
        // 与 DamageEvent::initial_character 一致，当前角色接收者属于 [human armor]。
        let human =
            self.resources.statuses.uses_human_rate() && self.queue.object_flags & 0x111 == 0x111;
        for slot in &attack.active_status {
            if human && !slot.is_empty() {
                let kind = ActiveStatus::from_id(slot.status)?;
                IsSetActiveStatus(
                    self,
                    &kind.human_attack(slot, attack.human_active_status_rate),
                    source,
                )?;
            } else {
                IsSetActiveStatus(self, slot, source)?;
            }
        }
        Ok(())
    }
    /// 4C2328 → 526D10，睡眠有二百毫秒保护，感电只在合格命中时消耗次数。
    pub fn on_status_hit(
        &mut self,
        attack: &AttackInfo,
        stuck: bool,
        enemy: bool,
        contact: crate::collision::CollisionBox,
        attacker: [u16; 2],
    ) -> Result<()> {
        if self.resources.statuses.get(Sleep).elapsed(None) > 200 {
            ReleaseActiveStatus(self, Sleep, false)?;
        }
        if stuck {
            return Ok(());
        }
        if IsValidActiveStatus(self, Stone) {
            self.resources.play("STONE_CUT");
        }
        if !IsMyControlObject(self)
            || !enemy
            || self.hp.dead
            || !(attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0)
        {
            return Ok(());
        }
        self.resources.statuses.lightning_hit(attacker, contact, || self.damage.random_value());
        Ok(())
    }
}
impl ActiveStatuses {
    /// 526D10 按每条感电的剩余次数合并本次即时攻击。
    pub(crate) fn lightning_hit(
        &mut self,
        attacker: [u16; 2],
        contact: crate::collision::CollisionBox,
        random: impl FnMut() -> u32,
    ) {
        let states = self;
        let mut damage = 0i32;
        let slot = &mut states.slots[Lightning as usize];
        for v in &mut slot.instances {
            let limit = v.duration / states.table.lightning_time_per_number;
            if v.hits <= limit {
                damage = damage.saturating_add(v.parameters[0]);
                v.hits += 1;
                if v.hits > limit {
                    v.elapsed = v.duration;
                }
            }
        }
        if damage > 0 {
            states.attacks.push(StatusAttack::lightning(damage, attacker, contact, random));
        }
    }
}
impl CharacterRuntime {
    /// 529810 先消费本帧数值，再移除到期记录。持续伤害以累计值之差结算，帧率不改变总量。
    pub(crate) fn update_active_statuses(&mut self) -> Result<()> {
        if self.hp.dead { self.resources.statuses.emp.clear(); }
        else { self.resources.statuses.expire_emp(self.resources.now_ms); }
        if self.resources.statuses.active().next().is_none() {
            return Ok(());
        }
        if self.hp.dead {
            return self.clear_active_statuses(false);
        }
        self.update_status_actions();
        let now = self.resources.now_ms;
        let moving = self.physics.axes[..2].iter().any(|a| a.velocity != 0.);
        let fire = self.attributes.integer("[fire resistance]")?;
        let poison = self.attributes.integer("[poison resistance]")?;
        let burn = self.attributes.integer("[burn resistance]")?;
        let states = &mut self.resources.statuses;
        let StatusTick {
            dirty,
            damage,
            immediate,
            blood,
            removed,
            ..
        } = states.advance_slots(now, moving, self.controlling, fire, poison, burn);
        if blood {
            // 528A9A 为本轮出血播放声音。循环 ANI 的寿命跟随槽，不跟随扣血次数。
            self.resources.play("BLOOD_DROP_LOOP");
        }
        for kind in removed {
            self.end_status(kind);
        }
        if dirty {
            self.refresh_active_statuses()?;
        }
        if damage > 0 && IsMyControlObject(self) {
            self.request_hp(self.hp.value.saturating_sub(damage), immediate)?;
        }
        if self.hp.dead {
            self.clear_active_statuses(false)?;
        }
        Ok(())
    }
}

/// 角色请求 HP 与怪物死亡归属分别消费同一轮结算。
pub(crate) struct StatusTick {
    dirty: bool,
    pub damage: i32,
    pub owner: Option<[u16; 2]>,
    immediate: bool,
    blood: bool,
    pub(crate) removed: Vec<ActiveStatus>,
}
impl ActiveStatuses {
    /// 529810 的时间与分段伤害，非控制端也推进时间，绝不主动扣血。
    pub(crate) fn advance_slots(
        &mut self,
        now: i32,
        moving: bool,
        controlling: bool,
        fire: i32,
        poison: i32,
        burn: i32,
    ) -> StatusTick {
        let states = self;
        let mut dirty = false;
        let mut damage = 0i32;
        let mut owner = None;
        let mut immediate = false;
        let mut blood = false;
        let mut removed = vec![];
        for kind in ActiveStatus::ALL {
            let slot = &mut states.slots[kind as usize];
            if !slot.is_active() || slot.paused_at.is_some() || slot.waiting_at.is_some() {
                continue;
            }
            let before = slot.instances.len();
            // 5280AA、5280BD 跳到 5282E7，跳过宿主扣血与数字，仍处理扩散和正常到期。
            let burn_resisted = kind == Burn && (burn >= 100 || fire >= 150);
            let mut contributions = Vec::new();
            for (index,v) in slot.instances.iter_mut().enumerate() {
                let persistent = slot.persistent && index == 0;
                let elapsed = now.wrapping_sub(v.started).max(0).saturating_add(v.shake);
                v.elapsed = elapsed.max(v.elapsed);
                let previous_damage = damage;
                let scale = if v.source.user {
                    states.table.user_damage_rate
                } else {
                    1.
                };
                let intel = 1.
                    + f64::from(v.source.intelligence.max(0))
                        / f64::from(states.damage_constants[6]);
                match kind {
                    Poison | Burn => {
                        if kind == Poison && poison >= 100 {
                            v.elapsed = v.duration;
                            continue;
                        }
                        if controlling
                            && kind == Burn
                            && v.next_burn > 0
                            && v.elapsed.min(v.duration) >= v.next_burn
                        {
                            states.attacks.push(StatusAttack::Burn {
                                damage: v.parameters[1],
                                filter_team: v.parameters[2] != 0,
                            });
                            v.next_burn = v.elapsed.saturating_add(v.parameters[3]);
                        }
                        if burn_resisted {
                            continue;
                        }
                        let ratio = f64::from(v.elapsed.min(v.duration)) / f64::from(v.duration);
                        let base = (f64::from(v.parameters[0]) * ratio) as f32;
                        let factor = if kind == Poison {
                            f64::from(200 - poison.max(0)) * f64::from(0.005_f32)
                        } else {
                            (f64::from(states.damage_constants[12]) - f64::from(fire))
                                * f64::from(0.01_f32)
                        };
                        let total =
                            truncate_i32(f64::from(base) * intel * f64::from(scale) * factor);
                        damage = damage.saturating_add(total.saturating_sub(v.accounted).max(0));
                        v.accounted = total;
                    }
                    Bleeding => {
                        // CFB850 的间隔为 500，5284B9 使用严格大于。
                        if v.elapsed.min(v.duration) > v.next_bleed {
                            let ticks = 1 + (v.elapsed.min(v.duration) - v.next_bleed - 1) / 500;
                            v.next_bleed = v.next_bleed.saturating_add(ticks.saturating_mul(500));
                            let each = truncate_i32(
                                f64::from(v.parameters[0]) / f64::from((v.duration / 500).max(1))
                                    * intel,
                            );
                            let amount =
                                truncate_i32(f64::from(each) * if moving { 1.5 } else { 1. });
                            damage = damage.saturating_add(
                                truncate_i32(f64::from(amount) * f64::from(scale))
                                    .saturating_mul(ticks),
                            );
                            blood = true;
                            immediate = true;
                        }
                    }
                    Stone if controlling && !persistent && v.elapsed >= v.duration => {
                        states.attacks.push(StatusAttack::Stone {
                            damage: v.parameters[0],
                            owner: v.source.parent.or(v.source.identity),
                        });
                    }
                    _ => {}
                }
                if damage > previous_damage {
                    let amount = damage - previous_damage;
                    owner = v.source.parent.or(v.source.identity);
                    contributions.push((v.source.identity, amount));
                    slot.pending_number = slot.pending_number.saturating_add(amount);
                }
            }
            // 52A27A、52A2D7 各槽独立计时。中毒含等号，灼伤严格越界，出血随实际跳数。
            let elapsed = now.wrapping_sub(slot.next_number);
            if match kind {
                Poison => elapsed >= 0,
                Burn => !burn_resisted && elapsed > 0,
                Bleeding => !contributions.is_empty(),
                _ => false,
            } {
                if slot.pending_number > 0 {
                    states.numbers.push((slot.pending_number, contributions));
                }
                slot.pending_number = 0;
                slot.next_number = now.wrapping_add(500);
            }
            // 练习异常按原周期续接同一槽，不中断动画，不把持续伤害稀释到一个极大时长。
            if slot.persistent && let Some(first)=slot.instances.first() && first.remaining()==0 {
                let duration=first.duration;
                slot.set_duration(0,duration,now);
                slot.instances[0].hits=0;
            }
            if slot.instances.iter().all(|v| v.remaining() == 0) {
                states.visuals.end(kind, now, slot.instances.first());
                removed.push(kind);
            }
            slot.instances.retain(|v| v.remaining() > 0);
            dirty |= slot.instances.len() != before;
        }

        StatusTick {
            dirty,
            damage: if controlling { damage } else { 0 },
            owner,
            immediate,
            blood,
            removed,
        }
    }
}
