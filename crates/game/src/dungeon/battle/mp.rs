//! 怪物与召唤物的 MP 属性、活动对象时钟及 0D 通知。结算共用 4BEC30 和 4BF320。
use crate::global::object::IsBoss;
use super::{Doc, Monster, State};
use crate::{combat::mp::MpEnvironment, numeric::truncate_i32};
use anyhow::Result;
use dnf_protocol::peer::MpPacket;

pub(super) struct Parameters {
    pub(super) maximum: i32,
    regeneration: i32,
}

impl Parameters {
    /// 927C8D..927EB8 先把插值结果乘 0.001f 落单精度，再乘当时的 MP 上限。
    pub(super) fn regeneration(doc: &Doc, base: i32, level: i32) -> Result<i32> {
        Self::recovery(doc, "[MP regen speed]", base, level)
    }

    /// 927BAB、927D5E、927DFD 在召唤成长、难度和能力分类修正之前，按基础 HP 计算 +208。
    pub(super) fn hp_regeneration(doc: &Doc, base: i32, level: i32) -> Result<i32> {
        let rate = Self::recovery(doc, "[HP regen speed]", base, level)?;
        Ok(truncate_i32(f64::from(rate as f32)))
    }

    /// 两组恢复端点顺序一致，0.001f 和乘积间的 FSTP 不可省略。
    fn recovery(doc: &Doc, tag: &str, base: i32, level: i32) -> Result<i32> {
        if doc.last(tag).is_none() {
            return Ok(0);
        }
        let rate = (f64::from(doc.scaled(tag, level)?) * f64::from(0.001_f32)) as f32;
        Ok(truncate_i32(f64::from(base) * f64::from(rate)))
    }

    /// 7A6DB0 将属性 +18 转为单精度，再乘 +20 的倍率，最终向零取整。
    pub(super) fn new(base: i32, regeneration: i32) -> Self {
        Self {
            maximum: truncate_i32(f64::from(base as f32)),
            regeneration: truncate_i32(f64::from(regeneration as f32)),
        }
    }
}

struct Environment {
    identity: [u16; 2],
    controlled: bool,
    dead: bool,
    maximum: i32,
    elapsed: i32,
    packet: Option<MpPacket>,
}

impl MpEnvironment for Environment {
    /// 4A8E70 的结果来自当前对象归属，不从房主身份推断。
    fn is_controlled(&mut self) -> bool {
        self.controlled
    }
    /// 7A6D30 查询本次请求之前的死亡状态。
    fn is_dead(&mut self) -> bool {
        self.dead
    }
    /// 返回本实例实际等级和召唤成长生效后的上限。
    fn getMpMax(&mut self) -> i32 {
        self.maximum
    }
    /// 普通 MOB 未启动 +21A0 减少保护计时器。
    fn decrease_timer_active(&mut self) -> bool {
        false
    }
    /// 计时器未启动时不会走到已用时间查询。
    fn decrease_timer_elapsed_ms(&mut self) -> i32 {
        0
    }
    /// +20 的计时从本怪物生成开始，独立于地图切换和控制权变化。
    fn actor_elapsed_ms(&mut self) -> i32 {
        self.elapsed
    }
    /// 0D 传递当前对象身份与绝对值，不能以控制角色身份代发。
    fn send_mp(&mut self, value: i32) -> Result<()> {
        self.packet = Some(MpPacket {
            identity: self.identity,
            value,
        });
        Ok(())
    }
}

impl Monster {
    /// 500E20 → 502C20。目标不变也会刷新。失明只改变本次写回值，不改两项缓存。
    pub(super) fn refresh_target_regeneration(&mut self) {
        use crate::character::active_status::ActiveStatus;
        if self.nugol_busy() {return;}
        // CNCosmoFiend 的 +670=86F1C0 不检查角色种类、不读取 MOB 自定义倍率，也不按失明除四。
        if super::cosmofiend::Kind::from_index(self.info.monster_index).is_some() {
            let pair = match self.target_regeneration {
                Some(pair) => pair,
                None => {
                    let pair = super::cosmofiend::target_regeneration(self.data.hp_regeneration, self.max_hp());
                    self.target_regeneration = Some(pair);
                    pair
                }
            };
            self.selected_regeneration = Some(pair[usize::from(self.control.target.is_none())]);
            return;
        }
        let kind = self.info.monster_type;
        if !IsBoss(kind) && !crate::combat::is_champion(kind) {
            return;
        }
        let pair = match self.target_regeneration {
            Some(pair) => pair,
            None => {
                let base = self.data.hp_regeneration;
                let values = if IsBoss(kind) {
                    let max = self.max_hp();
                    let rates = self.data.hp_regen_rate;
                    let custom = rates.iter().all(|&rate| rate >= 0.);
                    // 502CE9 对自定义倍率的上限先落单精度，默认分支 502D7D 直接用整数。
                    let hp = if custom { f64::from(max as f32) } else { f64::from(max) };
                    let rates = if custom { rates } else { [0.15, 0.60] };
                    rates.map(|rate| truncate_i32(f64::from(base as f32) + hp * f64::from(rate)))
                } else if self.champion_regeneration() {
                    [base, truncate_i32(f64::from(base as f32) + f64::from(self.max_hp()) * f64::from(0.3_f32))]
                } else {
                    [base; 2]
                };
                self.target_regeneration = Some(values);
                values
            }
        };
        self.selected_regeneration = Some(if self.control.target.is_some() {
            pair[0]
        } else if self.statuses.as_ref().is_some_and(|s| s.has(ActiveStatus::Blind)) {
            pair[1] / 4
        } else {
            pair[1]
        });
    }

    /// 7A6DA0 读取当前 MP，动作条件与控制端结算只使用同一份值。
    pub fn mp(&self) -> i32 {
        self.mp.value
    }

    /// 7A6DB0 读取属性上限，不套用领主及精英 HP 倍率。
    pub fn max_mp(&self) -> i32 {
        self.equipment_value(48, self.data.mp.maximum).max(0)
    }

    /// 构造本次请求环境，保留独立对象的网络身份和出生时钟。
    fn mp_environment(&self, now: i32, controlled: bool) -> Environment {
        Environment {
            identity: self.identity(),
            controlled,
            dead: self.hp <= 0,
            maximum: self.max_mp(),
            elapsed: now.wrapping_sub(self.created),
            packet: None,
        }
    }

    /// ACT 的 MP 恢复走控制端请求，同一帧只保留最后的绝对值，接收端不重复结算。
    pub(super) fn restore_act_mp(&mut self, value: i32, now: i32) -> Result<()> {
        let mut env = self.mp_environment(now, true);
        self.mp.sendSetMpPacket(value, true, &mut env)?;
        if let Some(packet) = env.packet {
            self.sync.outgoing_mp = Some(packet);
        }
        Ok(())
    }

    /// 943D2A..943DA8 通过 51CC50 解析身份后直接调用 +418(value,1)，不回发。
    pub(super) fn receive_mp(&mut self, value: i32, now: i32) -> bool {
        let mut env = self.mp_environment(now, false);
        self.sync.outgoing_mp = None;
        self.mp.assign(value, true, &mut env)
    }

    /// 5AEF26、5AFC58 在请求之前保存新累计值，失去控制期间的差额不能在接管后补扣。
    pub(super) fn advance_resources(&mut self, now: i32, controller: bool) -> Result<()> {
        // 装备光环可使零恢复的模板产生恢复量。
        let mp_regeneration = self.equipment_value(29, self.data.mp.regeneration);
        let hp_regeneration = self.equipment_value(
            14, self.guard_regeneration().unwrap_or_else(||self.selected_regeneration.unwrap_or(self.data.hp_regeneration)),
        );
        // 5E39F0 的两项 0.15 先经 C5C294 截断为零，+208 另加 32。
        let hp_regeneration = hp_regeneration.wrapping_add(if self.native.battle_aura {32} else {0});
        if hp_regeneration == 0
            && mp_regeneration == 0
            && self.sync.delayed.is_empty()
            && self.mp.synchronization_started_ms == -1
        {
            // 离开恢复光环时仍推进时钟，重新进入不能补算中间的空档。
            self.regeneration.previous_ms = now.wrapping_sub(self.created);
            return Ok(());
        }
        let mut env = self.mp_environment(now, controller);
        let maximum = self.max_hp();
        for i in 0..self.sync.delayed.len() {
            let (row, owner) = &mut self.sync.delayed[i];
            let owner = *owner;
            if self.hp <= 0 {
                break;
            }
            let change = row.hit_change(now, controller);
            if change == 0 {
                continue;
            }
            if row.hp {
                self.hp = self.requested_hp(self.hp.saturating_add(change).clamp(0, maximum), now)?;
                if self.hp == 0 {
                    self.record_lethal_hit(owner);
                    self.switch(State::Down, now)?;
                    break;
                }
            } else {
                self.mp
                    .sendSetMpPacket(self.mp.value.wrapping_add(change), false, &mut env)?;
            }
        }
        self.sync
            .delayed
            .retain(|(row, _)| self.hp > 0 && row.active(now));
        // 4CC010 调用 +59C，4CC05C 检查首次改动时间。丢失控制不重置恢复余额。
        env.dead = self.hp <= 0;
        let elapsed = env.elapsed.wrapping_sub(self.regeneration.previous_ms);
        self.regeneration.previous_ms = env.elapsed;
        // 44ABC0 → B18980 没有场景附加倍率时使用公共恢复场景的初值。
        let scale =
            crate::character::runtime_regeneration::RegenerationScene::without_scene().hp_scale;
        if let Some(amount) =
            self.regeneration
                .accumulate_hp(hp_regeneration, elapsed as f32, Some(scale))
        {
            // 4BCB4D 经 +40C 请求。满血、死亡、非控制者也消耗本次整数部分。
            if controller && self.hp > 0 {
                self.hp = self.requested_hp(self.hp.wrapping_add(amount).clamp(0, self.max_hp()), now)?;
            }
            self.regeneration.hp_fraction -= amount as f32;
        }
        if let Some(amount) = self
            .regeneration
            .accumulate_mp(mp_regeneration, elapsed as f32)
        {
            self.mp
                .sendSetMpPacket(self.mp.value.wrapping_add(amount), false, &mut env)?;
            self.regeneration.mp_fraction -= amount as f32;
        }
        self.mp.flush(&mut env)?;
        if env.packet.is_some() {
            self.sync.outgoing_mp = env.packet;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 输入与结果来自 test_monster_mp.py 直接执行的 MP 复制、等级插值及两个属性 getter。
    #[test]
    fn monster_mp_attributes() -> Result<()> {
        let original: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/monster-mp.json"
        )))?;
        for row in original["attributes"].as_array().unwrap() {
            let [level, base, low, high, maximum, rate]: [i32; 6] =
                serde_json::from_value(row.clone())?;
            let doc =
                Doc::parse(format!("[level] 30 50 [MP regen speed] {low} {high}").as_bytes())?;
            let mp = Parameters::new(base, Parameters::regeneration(&doc, base, level)?);
            assert_eq!((mp.maximum, mp.regeneration), (maximum, rate));
        }
        Ok(())
    }
}
