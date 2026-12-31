//! 944BED 的伤害回报、4C93E0 的重力修正与 4C8C10 的倒地保护。
use crate::global::object::{GetObjectTime, GetState, GetZPos, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{CharacterRuntime, CharacterState, DamagePhase, GravityMode, Result, truncate_i32};
use crate::character::action_entry::CommonActionState;
use dnf_protocol::peer::{HitPacket, HpDamagePacket};
#[cfg(test)]
#[path = "protection/protection_test.rs"]
mod tests;

// D26228、D26230。战斗结算与保护条共用原百分数。
const GRAVITY_LIMIT: f64 = 20.;
const DOWN_LIMIT: f64 = 15.;
// 90cn pvp_practice_new.img 第 88 帧写明连续受到 25% 以上 HP 值的伤害时可以立即倒地。
const STANDING_LIMIT: f64 = 25.;

/// 决斗场玩家的项目扩展。受击者保存连续硬直的实扣和等待 14h 的一次普通命中。
#[derive(Clone, Debug, Default)]
pub(in crate::character) struct StandingProtection {
    damage: i32,
    contact: Option<HitPacket>,
}

impl CommonActionState {
    /// 只清本次连击，死亡、复活和动作切换不改变房间启用的规则。
    pub(in crate::character) fn clear_standing_protection(&mut self) {
        if let Some(chain) = &mut self.standing_protection {
            *chain = StandingProtection::default();
        }
    }
}

/// 原 x87 先将累计值乘 100 写回单精度，再除以未提前舍入的最大 HP。
fn percent(damage: i32, maximum: i32) -> f64 {
    f64::from((f64::from(damage) * 100.) as f32) / f64::from(maximum)
}

impl CharacterRuntime {
    /// 以实扣 HP 为单位给出下一次触发还需的伤害。未累计时没有指示点，已触发时点停在血槽末端。
    pub fn pvp_protection_remaining(&self, progress: [f64; 3]) -> Result<[Option<i32>; 3]> {
        let maximum = self.attributes.integer("[hp max]")?;
        let mut remaining = [None; 3];
        if maximum <= 0 {
            return Ok(remaining);
        }
        // 浮空和倒地严格大于上限。先定位相邻整数，再用实际结算的单精度中间值核对边界。
        for (i, limit, total) in [
            (0, GRAVITY_LIMIT, self.action.gravity_damage_total),
            (1, DOWN_LIMIT, self.action.down_damage_total),
        ] {
            if progress[i] <= 0. { continue; }
            if progress[i] >= 1. {
                remaining[i] = Some(0);
                continue;
            }
            let mut threshold = (f64::from(maximum) * limit / 100.) as i32 + 1;
            while percent(threshold, maximum) <= limit { threshold += 1; }
            while percent(threshold - 1, maximum) > limit { threshold -= 1; }
            remaining[i] = Some((threshold - total).max(0));
        }
        if progress[2] > 0. && let Some(chain) = &self.action.standing_protection {
            // 站立在达到上限的第一点实扣就触发。
            let threshold = (f64::from(maximum) * STANDING_LIMIT / 100.).ceil() as i32;
            remaining[2] = Some((threshold - chain.damage).max(0));
        }
        Ok(remaining)
    }

    /// 决斗场玩家由场景显式开启，普通地下城与 60 版独立探针默认关闭。
    pub fn set_pvp_standing_protection(&mut self, enabled: bool) {
        self.action.standing_protection = enabled.then(StandingProtection::default);
    }

    /// 地面首击从站立进入硬直，持续受击仍由同一角色累计。进度和前两条量表一样表示已用比例。
    pub fn pvp_standing_protection_progress(&self) -> Result<f64> {
        let Some(chain) = &self.action.standing_protection else {
            return Ok(0.);
        };
        if chain.damage == 0 || !self.standing_target() {
            return Ok(0.);
        }
        let maximum = self.attributes.integer("[hp max]")?;
        if maximum <= 0 {
            return Ok(0.);
        }
        Ok((f64::from(chain.damage) * 100. / (f64::from(maximum) * STANDING_LIMIT)).min(1.))
    }

    /// 9 包含抓取和异常固定姿态。即使贴地也不能作为站立首击，状态 4 的各阶段同理。
    fn standing_target(&self) -> bool {
        self.regeneration_scene.pvp_elapsed_ms.is_some()
            && !self.hp.dead
            && matches!(
                GetState(&self.action),
                CharacterState::Standing | CharacterState::Knockback
            )
            && !self.airborne_for_hit()
    }

    /// 13h 反应判定后登记原始双方身份和接触框，格挡、霸体和不产生硬直的命中不占额度。
    pub(crate) fn track_standing_contact(&mut self, hit: &HitPacket, knockback: bool) {
        if self.action.standing_protection.is_none() {
            return;
        }
        let accepted = knockback && self.standing_target();
        if let Some(chain) = &mut self.action.standing_protection {
            chain.contact = accepted.then(|| hit.clone());
        }
    }

    /// 14h 只消费已受理的接触一次。控制端达到阈值时用普通倒地恢复请求取代本击硬直。
    fn record_standing_damage(&mut self, packet: &HpDamagePacket) -> Result<()> {
        let Some(chain) = &mut self.action.standing_protection else {
            return Ok(());
        };
        let Some(hit) = chain.contact.take() else {
            return Ok(());
        };
        if hit.attacker != packet.attacker || hit.target != packet.target
            || hit.contact_x_bits != packet.contact_x_bits
            || hit.contact_remaining != packet.contact_remaining
            || packet.applied <= 0 || packet.hp <= 0
        {
            return Ok(());
        }
        chain.damage = chain.damage.saturating_add(packet.applied);
        if IsMyControlObject(self)
            && self.pending_request().is_some_and(|r| r.state == CharacterState::Knockback)
            && self.pvp_standing_protection_progress()? >= 1.
        {
            // 4CCB9C 已有的触地恢复参数，沿用受击优先级及 05h 提交，不借用本击的浮空力。
            AddSetStatePacketActiveObject(
                &mut self.queue,
                CharacterState::Damage,
                self.damage.landing_arguments(DamagePhase::Motion),
                3,
                self.controlling,
            );
        }
        Ok(())
    }

    /// 4F1E9F、4BDD1F。只在决斗角色入场和复活时开启并重置，换招时保留。
    pub(crate) fn reset_pvp_protection(&mut self) -> Result<()> {
        self.action.clear_standing_protection();
        self.action.gravity_damage_tracking = true;
        self.action.damage_state_tracking = true;
        self.action.damage_recovery_effect_enabled = true;
        self.action.gravity_damage_total = 0;
        self.action.down_damage_total = 0;
        self.action.damage_state_marked = false;
        self.action.damage_state_started_ms = -1;
        self.damage.gravity_was_active = false;
        self.set_damage_gravity(0)
    }

    /// 4BE68C、4C95F2。+210 对玩家读 +1F0，存在正高度约束时不能单凭 Z 判定浮空。
    pub(in crate::character) fn airborne_for_hit(&self) -> bool {
        self.floating_height <= 0 && GetZPos(self) > 0
    }

    /// 4C95D0。状态 4、9 在贴地时仍累计，其他状态另查对象高度约束与世界 Z。
    fn tracks_gravity_damage(&self) -> bool {
        matches!(
            GetState(&self.action),
            CharacterState::Damage | CharacterState::Down
        ) || self.airborne_for_hit()
    }

    /// 决斗场显示扩展。依次返回浮空、倒地进度。站立时存放的单次伤害只供下一次浮空带入。
    pub fn pvp_protection_progress(&self) -> Result<[f64; 2]> {
        let mut progress = [0.; 2];
        if self.hp.dead || self.regeneration_scene.pvp_elapsed_ms.is_none() {
            return Ok(progress);
        }
        let maximum = self.attributes.integer("[hp max]")?;
        if maximum <= 0 {
            return Ok(progress);
        }
        if self.action.gravity_damage_tracking && self.tracks_gravity_damage() {
            let ratio = percent(self.action.gravity_damage_total, maximum);
            progress[0] = if ratio > GRAVITY_LIMIT {
                1.
            } else {
                (ratio / GRAVITY_LIMIT).clamp(0., 1_f64.next_down())
            };
        }
        if self.action.damage_state_tracking && self.action.damage_state_marked {
            // 4C8C5E 的首次时刻一旦写入，最大 HP 后续变化不会撤销提前起身。
            progress[1] = if self.action.damage_state_started_ms != -1 {
                1.
            } else {
                (percent(self.action.down_damage_total, maximum) / DOWN_LIMIT)
                    .clamp(0., 1_f64.next_down())
            };
        }
        Ok(progress)
    }

    /// 944A37、944BED。两端只消费 14h 的第二个整数，受击状态请求和 HP 同步不重复累计。
    pub fn record_damage_report(&mut self, packet: HpDamagePacket) -> Result<()> {
        // 944B43 普通角色从同一 14 确认受体。地图 APC 的入口在 Battle::receive_damage。
        if !IsMyControlObject(self)
            && self.network_identity == Some(packet.target)
            && self.desperado_victim.is_some()
        {
            self.confirm_desperado_actor(packet.attacker);
        }
        self.observe_protection_hit(&packet);
        self.record_standing_damage(&packet)?;
        if self.action.gravity_damage_tracking {
            self.action.gravity_damage_total = if self.tracks_gravity_damage() {
                self.action
                    .gravity_damage_total
                    .wrapping_add(packet.applied)
            } else {
                packet.applied
            };
        }
        if self.action.damage_state_tracking && self.action.damage_state_marked {
            self.action.down_damage_total =
                self.action.down_damage_total.wrapping_add(packet.applied);
            let maximum = self.attributes.integer("[hp max]")?;
            if self.action.damage_state_started_ms == -1
                && maximum > 0
                && percent(self.action.down_damage_total, maximum) > DOWN_LIMIT
            {
                self.action.damage_state_started_ms = GetObjectTime(self);
            }
        }
        self.damage.reports.push(packet);
        Ok(())
    }

    /// 4CC82C、4CCAC5、4CCC0E。越线只记首次时间，空中仍须等落地。
    pub(super) fn down_recovery_due(&self) -> bool {
        let start = self.action.damage_state_started_ms;
        self.action.damage_state_marked && start != -1 && GetObjectTime(self) >= start
    }

    /// 4CC007。用当前最大 HP 重算，两次命中之间的属性变化也会影响重力。
    pub(crate) fn advance_damage_gravity(&mut self) -> Result<()> {
        if !self.action.gravity_damage_tracking {
            return Ok(());
        }
        let mut adjustment = 0;
        if self.tracks_gravity_damage() {
            self.damage.gravity_was_active = true;
            let maximum = self.attributes.integer("[hp max]")?;
            if maximum > 0 {
                let ratio = percent(self.action.gravity_damage_total, maximum);
                if ratio > GRAVITY_LIMIT {
                    adjustment = truncate_i32((ratio - GRAVITY_LIMIT) * -300.);
                }
            }
        } else if self.damage.gravity_was_active {
            self.action.gravity_damage_total = 0;
            self.damage.gravity_was_active = false;
        }
        self.set_damage_gravity(adjustment)
    }

    /// 4C947E → 4C9380。显式加速度只缓存修正，恢复常规重力后才参与物理计算。
    fn set_damage_gravity(&mut self, adjustment: i32) -> Result<()> {
        if self.resources.attributes.gravity.actor_adjustment != adjustment {
            self.resources.attributes.gravity.actor_adjustment = adjustment;
            let mode = self.action.gravity_mode;
            if matches!(mode, GravityMode::Fixed | GravityMode::WeightAdjusted) {
                self.action
                    .SetZAccel(mode, 0, &mut self.physics, &mut self.resources)?;
            }
        }
        Ok(())
    }
}
