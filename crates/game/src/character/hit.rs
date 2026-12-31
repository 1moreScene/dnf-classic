//! 普通直接攻击的公共受击消费者；六个接收通知调用到此处时才计算伤害和请求扣血。
use crate::global::animation::GetCurrentAnimation;
use crate::global::attack::SetCurrentAttackeDamageAct;
use crate::global::motion::GetVelocity;
use crate::global::object::{GetDirection, GetXPos, IsMyControlObject};
use super::{movement::MovementDirection, runtime::CharacterRuntime, state::CharacterState};
use crate::{
    attack::AttackInfo,
    combat::{defense_response::DefenseResponse, hit_direction::HitDirectionContext},
};
use anyhow::Result;

impl CharacterRuntime {
    /// 站位、朝向及自动方向读取同一物理实例，公共背击和受击请求共用该结果。
    pub fn hit_direction_to(&self, target: &Self) -> MovementDirection {
        self.hit_direction_at(GetXPos(target))
    }
    /// 4F8B90 的普通目标只需提供世界 X 坐标，怪物和角色共享方向判定。
    pub(crate) fn hit_direction_at(&self, target_x: i32) -> MovementDirection {
        HitDirectionContext {
            hit_direction: self.resources.motions.attack.hit_direction,
            attacker_flags: self.queue.object_flags,
            attacker_x: GetXPos(self),
            target_x,
            attacker_facing: GetDirection(&self.resources),
            attacker_horizontal_motion: crate::numeric::truncate_i32(f64::from(GetVelocity(
                &self.physics,
                0,
            ))),
        }
        .direction()
    }
    /// 原本体的运行时类别与当前 ANI 帧共用查询，控制端扣血和反应分别在使用时读取。
    pub fn hit_damage_type(&self) -> i16 {
        if self.common_skills.nen_guard { 2 } else if self.suspension_protected() { 1 } else { self.resources.motions.damage_type() }
    }
    /// 4BE267 → 4C4A50 的保护与 ANI 受击类别分别读取，撤销一个来源不覆盖另一来源。
    pub fn protected(&self) -> bool {
        self.defense.protected || self.common_skills.phased || self.fountain_protected()
    }
    /// 4F91C0..4F9255 检查受击开关、主体原始框和生效类别，不包含攻击来源的防御响应。
    pub(super) fn has_damage_box(&self) -> bool {
        self.hit_enabled && self.damage_box_active() && self.hit_damage_type() != 2
            && self.resources.motions.current_frame().is_some_and(|f| !f.damage_boxes.is_empty())
    }
    /// 7A6FB0 调用 4F91C0 后还检查 +211C。存在攻击源时 4F926E 再查 +32C 保护响应。
    pub fn can_receive_checked_hit(&self) -> bool {
        !self.hp.dead && !self.protected() && self.has_damage_box()
    }
    /// 788B15 只在已登记目标的收招期间才需要场景提供各主体本帧的高度。
    pub fn has_delayed_hits(&self) -> bool {
        !self.common_skills.delayed_hits.targets.is_empty()
    }
    /// 原控制权、主体与帧类别门先于属性封送和系统随机抽取。
    pub fn can_calculate_hit_damage(&self) -> bool {
        IsMyControlObject(self)
            && GetCurrentAnimation(&self.resources.motions).is_some()
            && matches!(self.hit_damage_type(), 0 | 1)
    }
    /// 4C1CB4 先分流 burn 和 mana burn，直接扣血分支才复位同步计时。
    pub fn apply_hit_damage(&mut self, attack: &AttackInfo, damage: i32) -> Result<()> {
        self.apply_hit_damage_value(attack,damage).map(drop)
    }
    /// 4C1C82、4C1E02 使用同一份经过附加对象调整的数值执行 HP 请求和 14 通知。
    pub(crate) fn apply_hit_damage_value(&mut self,attack:&AttackInfo,damage:i32)->Result<i32>{
        let damage = self.distributed_damage(attack, damage)?;
        if let Some(row) =
            super::equipment_effects::Restore::from_hit(attack, damage, self.resources.now_ms)
        {
            self.damage.delayed.push(row);
            return Ok(damage);
        }
        let first = self.hp_outputs.len();
        self.request_hp(self.hp.value.wrapping_sub(damage), false)?;
        if matches!(self.hp_outputs.get(first), Some(super::hp::HpOutput::FatalOverkill)) {
            self.damage.labels.overkill(self.resources.now_ms);
        }
        // 原 4C1D7C..4C1DBD 复位的是 +1E78 保护值，其索引位于 +1E7C。
        self.hp.synchronization_started_ms = -1;
        Ok(damage)
    }
    /// 5AEF57 和 5AFC7E 读取当前值，逐实例交给原有的控制端 HP、MP 请求。
    pub(crate) fn advance_hit_damage(
        &mut self,
        mp: &mut crate::combat::mp::MpState,
        env: &mut super::player_skill_environment::PlayerSkillEnvironment,
    ) -> Result<()> {
        let now = self.resources.now_ms;
        for i in 0..self.damage.delayed.len() {
            if self.hp.dead {
                break;
            }
            if let Some(base) = self.damage.delayed[i].pending_hp {
                let scaled = self.positive_hp_change(base);
                self.damage.delayed[i].set_hp_total(scaled);
            }
            let row = &mut self.damage.delayed[i];
            let delta = row.hit_change(now, self.controlling);
            if delta == 0 {
                continue;
            }
            if row.hp {
                self.request_hp(self.hp.value.wrapping_add(delta), false)?;
            } else {
                env.dead = self.hp.dead;
                mp.sendSetMpPacket(mp.value.wrapping_add(delta), false, env)?;
            }
        }
        self.damage
            .delayed
            .retain(|row| !self.hp.dead && row.active(now));
        Ok(())
    }
    /// 原 4BE410 在扣血之后重新查询防御；不能复用扣血之前的响应或死亡标记。
    pub fn receive_hit_reaction(
        &mut self,
        attack: &AttackInfo,
        response: DefenseResponse,
        direction: MovementDirection,
        attacker_rigidity: i32,
        counter: bool,
    ) -> Result<Option<CharacterState>> {
        if !attack.reacts_to_hit(true) {
            return Ok(None);
        }
        // 4BE65B..4BE709 在存活分支禁止重新击退和浮空，扣血与命中回调仍照常。
        if !self.hp.dead && self.resources.statuses.frozen() {
            return Ok(None);
        }
        let mut reaction_type = self.hit_damage_type();
        if reaction_type == 0 && self.casting_gauge_width().is_some()
            && self.common_skills.resist(self.resources.statuses.room_seed)
        {
            self.common_skills.armor_hits.push((
                self.resources.now_ms,
                self.position(),
                GetDirection(&self.resources) == MovementDirection::Right,
                self.height,
            ));
            reaction_type = 1;
        }
        reaction_type = response.reaction_type(reaction_type, attack.ignore_super_armor);
        if reaction_type == 0 || self.hp.dead {
            return self.request_hit_reaction(attack, direction, attacker_rigidity, counter);
        }
        Ok(None)
    }
    /// 原死亡标记在反应选择之前已经改变；致死普通攻击走倒地，随后进入死亡动作。
    fn request_hit_reaction(
        &mut self,
        attack: &AttackInfo,
        direction: MovementDirection,
        attacker_rigidity: i32,
        counter: bool,
    ) -> Result<Option<CharacterState>> {
        if self.hp.dead && attack.damage_reaction != 0 {
            let mut fatal = attack.clone();
            SetCurrentAttackeDamageAct(&mut fatal, 2);
            self.request_living_hit(&fatal, direction, attacker_rigidity, counter)
        } else {
            self.request_living_hit(attack, direction, attacker_rigidity, counter)
        }
    }
}
