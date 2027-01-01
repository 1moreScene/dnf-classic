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
    marker: Option<(i32, i32)>,
    contact: Option<HitPacket>,
}

impl CommonActionState {
    /// 浮空累计归零后，下一次有效实扣才能确定新的血槽指示点。
    pub(in crate::character) fn reset_gravity_damage(&mut self) {
        self.gravity_damage_total = 0;
        self.gravity_marker = None;
    }

    /// 只清本次连击，死亡、复活和动作切换不改变房间启用的规则。
    pub(in crate::character) fn clear_standing_protection(&mut self) {
        if let Some(chain) = &mut self.standing_protection {
            *chain = StandingProtection::default();
        }
    }

    /// +1F1A、+1F1C、+1F20 共用一次倒地记录，撤销时必须一并清除提前起身时刻。
    fn reset_down_protection(&mut self, marked: bool) {
        self.damage_state_marked = marked;
        self.down_damage_total = 0;
        self.down_marker = None;
        self.damage_state_started_ms = -1;
    }

    /// 4CBC92。进入恢复阶段才开始累计，随后在受击和被抓间切换仍保留同一份记录。
    pub(in crate::character) fn update_down_protection(&mut self) {
        if !self.damage_state_tracking {
            return;
        }
        let marked = match GetState(self) {
            CharacterState::Damage => {
                self.damage_state_marked || self.damage_phase == DamagePhase::Recovery
            }
            CharacterState::Down => self.damage_state_marked,
            _ => false,
        };
        if marked != self.damage_state_marked {
            self.reset_down_protection(marked);
        }
    }
}

/// 原 x87 先将累计值乘 100 写回单精度，再除以未提前舍入的最大 HP。
fn percent(damage: i32, maximum: i32) -> f64 {
    f64::from((f64::from(damage) * 100.) as f32) / f64::from(maximum)
}

/// 决斗场三类伤害保护共用同一套血槽定位和整数边界。
enum Protection {
    Air,
    Down,
    Standing,
}

impl Protection {
    /// 站立在达到上限时触发。浮空和倒地必须严格越线，用结算的单精度中间值核对边界。
    fn threshold(self, maximum: i32) -> i32 {
        let limit = match self {
            Self::Air => GRAVITY_LIMIT,
            Self::Down => DOWN_LIMIT,
            Self::Standing => return (f64::from(maximum) * STANDING_LIMIT / 100.).ceil() as i32,
        };
        let mut threshold = (f64::from(maximum) * limit / 100.) as i32 + 1;
        while percent(threshold, maximum) <= limit {
            threshold += 1;
        }
        while percent(threshold - 1, maximum) > limit {
            threshold -= 1;
        }
        threshold
    }

    /// 从本轮首个有效 14h 还原受击前 HP。一次越线也按原触发点定位，低血量时止于槽底。
    fn marker(self, packet: &HpDamagePacket, maximum: i32) -> Option<(i32, i32)> {
        if maximum <= 0 || packet.applied <= 0 {
            return None;
        }
        let before = packet.hp.saturating_add(packet.applied);
        Some((before.saturating_sub(self.threshold(maximum)).max(0), maximum))
    }
}

impl CharacterRuntime {
    /// 前三项按保护条顺序返回浮空、倒地、站立，后两项为硬直恢复和回避率加成。
    pub fn pvp_protection(&self) -> [bool; 5] {
        let [stuck, recovery] = self
            .damage
            .protection
            .as_ref()
            .map_or([false; 2], |(_, state)| state.enabled());
        [
            self.action.gravity_damage_tracking,
            self.action.damage_state_tracking,
            self.action.standing_protection.is_some(),
            recovery,
            stuck,
        ]
    }

    /// 练习决斗只清变更项。起身无敌、基础属性、技能和装备加成仍走原结算。
    pub fn set_pvp_protection(
        &mut self,
        [air, down, standing, recovery, stuck]: [bool; 5],
    ) -> Result<()> {
        let [was_air, was_down, was_standing, ..] = self.pvp_protection();
        let now = GetObjectTime(self);
        if let Some((_, state)) = &mut self.damage.protection {
            state.set_enabled([stuck, recovery], now);
        }
        if air != was_air {
            self.clear_gravity_protection()?;
            self.action.gravity_damage_tracking = air;
        }
        if down != was_down {
            self.action.damage_state_tracking = down;
            self.action.reset_down_protection(false);
            // 已倒地时重新开启也从零计，沿用状态入口的阶段判断。
            self.action.update_down_protection();
        }
        if standing != was_standing {
            self.set_pvp_standing_protection(standing);
        }
        Ok(())
    }

    /// 以实扣 HP 为单位给出下一次触发还需的伤害，已触发时返回零。
    pub fn pvp_protection_remaining(&self, progress: [f64; 3]) -> Result<[Option<i32>; 3]> {
        let maximum = self.attributes.integer("[hp max]")?;
        let mut remaining = [None; 3];
        if maximum <= 0 {
            return Ok(remaining);
        }
        let enabled = self.pvp_protection();
        for (i, kind, total) in [
            (0, Protection::Air, self.action.gravity_damage_total),
            (1, Protection::Down, self.action.down_damage_total),
        ] {
            if !enabled[i] || progress[i] <= 0. {
                continue;
            }
            if progress[i] >= 1. {
                remaining[i] = Some(0);
                continue;
            }
            let threshold = kind.threshold(maximum);
            remaining[i] = Some((threshold - total).max(0));
        }
        if progress[2] > 0. && let Some(chain) = &self.action.standing_protection {
            let threshold = Protection::Standing.threshold(maximum);
            remaining[2] = Some((threshold - chain.damage).max(0));
        }
        Ok(remaining)
    }

    /// 按浮空、倒地、站立返回各自首击确定的触发 HP 和上限。当前进度只控制可见性。
    pub fn pvp_protection_markers(&self, progress: [f64; 3]) -> [Option<(i32, i32)>; 3] {
        let markers = [
            self.action.gravity_marker,
            self.action.down_marker,
            self.action.standing_protection.as_ref().and_then(|chain| chain.marker),
        ];
        std::array::from_fn(|i| if progress[i] > 0. { markers[i] } else { None })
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
        if chain.damage == 0 {
            chain.marker = Protection::Standing.marker(packet, self.attributes.integer("[hp max]")?);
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

    /// 4F1E9F。入场启用原版两项，站立保护由决斗场景单独指定。
    pub(crate) fn reset_pvp_protection(&mut self) -> Result<()> {
        self.action.gravity_damage_tracking = true;
        self.action.damage_state_tracking = true;
        self.action.damage_recovery_effect_enabled = true;
        self.clear_pvp_protection()
    }

    /// 4BDD1F。复活清空上一条生命的实扣累计，保留当前练习选择。
    pub(crate) fn clear_pvp_protection(&mut self) -> Result<()> {
        self.action.clear_standing_protection();
        self.action.reset_down_protection(false);
        self.clear_gravity_protection()
    }

    /// 关闭浮空保护时立即还原当前物理加速度，不等待下一次动作切换。
    fn clear_gravity_protection(&mut self) -> Result<()> {
        self.action.reset_gravity_damage();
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
            // 4C8BF0 在地面用本击覆盖，挑起的 14h 可早于浮空动作 05h。
            if !self.tracks_gravity_damage() {
                self.action.reset_gravity_damage();
            }
            if self.action.gravity_damage_total == 0 && packet.applied > 0 {
                let maximum = self.attributes.integer("[hp max]")?;
                self.action.gravity_marker = Protection::Air.marker(&packet, maximum);
            }
            self.action.gravity_damage_total =
                self.action.gravity_damage_total.wrapping_add(packet.applied);
        }
        if self.action.damage_state_tracking && self.action.damage_state_marked {
            let maximum = self.attributes.integer("[hp max]")?;
            if self.action.down_damage_total == 0 {
                self.action.down_marker = Protection::Down.marker(&packet, maximum);
            }
            self.action.down_damage_total =
                self.action.down_damage_total.wrapping_add(packet.applied);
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
            self.action.reset_gravity_damage();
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
