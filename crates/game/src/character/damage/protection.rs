//! 944BED 的伤害回报、4C93E0 的重力修正与 4C8C10 的倒地保护。
use super::{CharacterRuntime, CharacterState, GravityMode, Result, truncate_i32};
use dnf_protocol::peer::HpDamagePacket;

// D26228、D26230。战斗结算与保护条共用原百分数。
const GRAVITY_LIMIT: f64 = 20.;
const DOWN_LIMIT: f64 = 15.;

/// 原 x87 先将累计值乘 100 写回单精度，再除以未提前舍入的最大 HP。
fn percent(damage: i32, maximum: i32) -> f64 {
    f64::from((f64::from(damage) * 100.) as f32) / f64::from(maximum)
}

impl CharacterRuntime {
    /// 4F1E9F、4BDD1F。只在决斗角色入场和复活时开启并重置，换招时保留。
    pub(crate) fn reset_pvp_protection(&mut self) -> Result<()> {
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
    pub(super) fn airborne_for_hit(&self) -> bool {
        self.floating_height <= 0 && self.position()[2] > 0
    }

    /// 4C95D0。状态 4、9 在贴地时仍累计，其他状态另查对象高度约束与世界 Z。
    fn tracks_gravity_damage(&self) -> bool {
        matches!(
            self.action.state,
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
                self.action.damage_state_started_ms = self.elapsed_ms();
            }
        }
        self.damage.reports.push(packet);
        Ok(())
    }

    /// 4CC82C、4CCAC5、4CCC0E。越线只记首次时间，空中仍须等落地。
    pub(super) fn down_recovery_due(&self) -> bool {
        let start = self.action.damage_state_started_ms;
        self.action.damage_state_marked && start != -1 && self.elapsed_ms() >= start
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
                    .set_gravity(mode, 0, &mut self.physics, &mut self.resources)?;
            }
        }
        Ok(())
    }
}
