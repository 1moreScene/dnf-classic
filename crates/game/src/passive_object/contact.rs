//! 51C640 和 4AB330。地面足迹决定阻挡，碰撞后的 ATK 接触另取当前 ANI 的垂直范围。
use super::*;
use crate::{
    collision::CollisionBox,
    world::{CNRDMap, CollisionFootprint, PassType, PassiveObjectCollision},
};

impl PassiveObject {
    /// 65C950、6A9340、5F4A20 依次针对本次目标修正攻击，后置回调从各自快照恢复。
    /// 仅 HURRICANE 需要读取破招，避免其他物件触发受体的额外查询。
    pub(crate) fn contact_modifiers(
        &mut self,
        phase: crate::combat::hit_receive::AttackModifierPhase,
        target: crate::combat::target_kind::HitTarget<'_>,
        counter: impl FnOnce(&AttackInfo) -> bool,
    ) {
        use crate::combat::{
            hit_receive::AttackModifierPhase,
            target_kind::{HitTarget, ObjectFlags, has_human_armor, is_undead_devil_or_spirit},
        };
        const DRAGON_CATEGORY: usize = 10;
        let before = phase == AttackModifierPhase::Before;
        let (categories, human) = match target {
            HitTarget::Monster(categories) => {
                self.ancient_dragon(crate::global::object::IsInCategory(categories, DRAGON_CATEGORY), before);
                (Some(categories), has_human_armor(categories))
            }
            HitTarget::Character(flags) => (None, flags.isObjectType(ObjectFlags::CHARACTER)),
        };
        if self.definition.index == u32::from(priest_monk::HURRICANE) {
            let bonus = categories.is_some_and(is_undead_devil_or_spirit);
            self.hurricane_contact(bonus, self.attack.as_ref().is_some_and(counter), before);
        }
        self.contact_human_armor(human, before);
    }
}

#[derive(Clone)]
pub struct MovementBody {
    pub key: Key,
    pub foot: CollisionFootprint,
    pub pass: Option<PassType>,
    pub passage: crate::world::ObjectPassList,
    pub damage: Vec<[i32; 6]>,
}

impl MovementBody {
    /// 仅在当前帧保留坐标和受击框，避免在更新过程中借用另一个对象的动作。
    pub fn passive(o: &PassiveObject) -> Self {
        Self {
            key: o.candidate().key,
            foot: o.footprint(),
            pass: Some(PassType::from_script(o.pass_type.as_deref())),
            passage: o.passage.clone(),
            damage: o.damage_boxes().to_vec(),
        }
    }
    /// 4FBA80 双向检查。4F82A1 对障碍一侧的 PASS ALL 直接放行。
    fn blocks(&self, moving: &PassiveObjectCollision, floating: i32) -> bool {
        if self.pass == Some(PassType::PassAll) || moving.passage.ignores(&self.passage) {
            return false;
        }
        // 4FBB28 对移动方的 PASS ONLY FLOAT TYPE 调用其自身的 +214。
        if moving.blocks(&self.foot, floating, &self.passage) {
            return true;
        }
        self.pass.is_some_and(|pass_type| {
            PassiveObjectCollision {
                footprint: self.foot,
                pass_type,
                passage: self.passage.clone(),
            }
            .blocks(&moving.footprint, floating, &moving.passage)
        })
    }
}

/// 4AB490、4AB543 各遍历一次，垂直极值包含所有框，平面取攻击者首框。
pub fn movement_contact(
    attack: &[[i32; 6]],
    point: [i32; 3],
    right: bool,
    damage: &[[i32; 6]],
    target_z: i32,
) -> Option<CollisionBox> {
    let bounds = |boxes: &[[i32; 6]], z: i32| {
        let (lo, hi) = boxes.iter().fold((0xffff, 0), |(lo, hi), b| {
            (lo.min(b[2]), hi.max(b[2].wrapping_add(b[5])))
        });
        (lo.wrapping_add(z), hi.wrapping_add(z))
    };
    let mut contact = CollisionBox::from_bounds(*attack.first()?).in_world(point, right);
    if damage.is_empty() {
        return None;
    }
    let (a, b) = bounds(attack, point[2]);
    let (c, d) = bounds(damage, target_z);
    let (low, high) = (a.max(c), b.min(d));
    if low > high {
        return None;
    }
    contact.origin[2] = low as f32;
    contact.size[2] = high.wrapping_sub(low) as f32;
    Some(contact)
}
impl PassiveObject {
    /// 43EC39 构造 +51C 的数据，43D895 默认写一。4AD85A 只在 OBJ 出现该标签时覆盖。
    pub(super) fn vanish_on_collision(&self) -> bool {
        // 4AB360读取实例+538，构造器可在OBJ装入后覆盖，不修改共享脚本。
        self.vanish_on_collision
    }
    /// 4F81E0 对未设置 +539 的图外足迹仍会查 TIL。只让从房外同侧向内飞的 PTL
    /// 继续经过门区，房内出生后越界再折返的弹体仍须按项目的横向保护回收。
    fn entering_room(&self, map: &CNRDMap, x: i32) -> bool {
        let spawn = round_coordinate(self.motion.spawn.position[0]);
        if map.contains_x(spawn) || (!map.contains_x(x) && (x < 0) != (spawn < 0)) {
            return false;
        }
        if spawn < 0 {
            self.motion.velocity[0] > 0.
        } else {
            self.motion.velocity[0] < 0.
        }
    }
    /// 4F81E0 先检测场景足迹，再检查地图。返回被阻挡时的对象，其余情况只有墙或地面。
    pub(super) fn can_move_to<'a>(
        &self,
        position: [i32; 3],
        map: Option<&CNRDMap>,
        bodies: &'a [MovementBody],
        other: &mut Option<&'a MovementBody>,
    ) -> bool {
        let foot = CollisionFootprint {
            position,
            ..self.footprint()
        };
        let floating = self.floating_height;
        let moving = PassiveObjectCollision {
            footprint: foot,
            pass_type: PassType::from_script(self.pass_type.as_deref()),
            passage: self.passage.clone(),
        };
        if foot.width != 0 && foot.depth != 0 {
            let key = Key::Passive(self.owner, self.id);
            if let Some(body) = bodies
                .iter()
                .find(|body| body.key != key && body.blocks(&moving, floating))
            {
                *other = Some(body);
                return false;
            }
        }
        let Some(map) = map else {
            return true;
        };
        // 出生偏移可能跨过整个门区，490833 此时的空格子范围会放行。
        // 对有足迹且碰撞销毁的攻击 PTL 补横向中心检查。无 PTL 的普通怪物追踪弹仅在
        // 从房内飞出时沿用此项目修正，保留图外入场和追踪自身的回返。仍按 +288 及 17h 收尾。
        let incoming = self.native_monster.is_some()
            && self.particle.is_some()
            && self.attack.is_some()
            && foot.width != 0
            && foot.depth != 0
            && self.vanish_on_collision()
            && self.entering_room(map, position[0]);
        if !map.contains_x(position[0])
            && self.attack.is_some()
            && foot.width != 0
            && foot.depth != 0
            && self.vanish_on_collision()
            && ((self.particle.is_some() && !incoming)
                || (self.homing
                    && matches!(self.master, Some(Key::Monster(_)))
                    && matches!(self.definition.class, factory::Class::Generic)
                    && self.definition.document.homing.as_ref().is_some_and(|h| h.follow == "[ENEMY]")
                    && map.contains_x(self.position()[0])
                    && self.motion.velocity[0] != 0.))
        {
            return false;
        }
        map.can_place_with_gate(&foot, floating, &[], &self.passage, incoming)
    }

    /// 4AB382..4AB73B 只有在销毁前可直接命中角色时才需要等到战斗结算。
    /// 没有受击框、禁止受击、已有命中记录和地图阻挡都不取消销毁。
    fn collision_hit(&self, body: Option<&MovementBody>) -> Option<(Identity, CollisionBox)> {
        let b = body?;
        let Key::Character(id) = b.key else {
            return None;
        };
        if !self.attack_enabled
            || self.attack.is_none()
            || b.damage.is_empty()
            || self.history.objects.contains(&HitHistory::party_target(id))
        {
            return None;
        }
        let contact = movement_contact(
            &self.attack_boxes(),
            self.position(),
            self.motion.right,
            &b.damage,
            b.foot.position[2],
        )?;
        Some((id, contact))
    }

    /// 4AB330 先通知 ACT。+538 和 4A8E70 同时约束碰撞直达命中和销毁，接收端等 17h。
    pub(super) fn blocked(
        &mut self,
        other: Option<&MovementBody>,
        now: i32,
        crossed_ground: bool,
    ) -> Result<bool> {
        // 6D13A0 先于 4AB330 处理墙面，不把已经销毁的物件再交给直达命中。
        if self.erases_objects() {
            if self.native_controls() && !self.dead {
                self.destroy()?;
            }
            return Ok(true);
        }
        if self.stop_on_map_collision(now)? {
            return Ok(false);
        }
        self.move_collision(now)?;
        if self.dead {
            return Ok(true);
        }
        if !self.vanish_on_collision() {
            return Ok(false);
        }
        // D60034 +288 → 675F10。原 4AB330 提交注销后才记录碰撞点，Rust 的 destroy
        // 会当场消费 +168，故先在同一次碰撞内写入，不以是否安装通用撞墙 ANI 作门。
        self.arrow_terrain();
        // 接收端保留接触点供 13 核对，take_append_hits 不会把它送入本地结算。
        if let Some((id, contact)) = self.collision_hit(other) {
            if !self.pending_move_collision && !self.pending_contact {
                self.append_hits.push((id, contact));
                self.pending_move_collision = true;
            }
            return Ok(true);
        }
        // 675F10、6793DC 无直达受体的碰撞也会触发爆炎。弩箭没有通用撞墙动画，
        // 这里与带 CollisionAnimations 的射击共用同一份地形记录和剩余爆炸次数。
        if self.gunner_bullet {
            self.flame_terrain(self.position());
        }
        if !self.remote || self.peer_id.is_none() {
            // 523287 的负高度回调只请求注销，4A8B4D 仍以 PTL 本轮的负 Z 执行 ACT。
            // 本地 destroy 会立即释放实例，先消费这一轮。直达命中仍留给原接触队列。
            if crossed_ground && self.started
                && !self.pending_move_collision && !self.pending_contact
                && matches!(self.definition.class, factory::Class::Generic)
                && self.definition.program_at(self.action).is_some()
            {
                self.advance_action_events(now)?;
                if self.dead || self.pending_append_removal {
                    return Ok(true);
                }
            }
            self.destroy()?;
        }
        Ok(true)
    }

    /// 4AB741 仅回收由移动碰撞登记的来源，不能消费稍后交给怪物的原生接触。受控端等待 17。
    pub fn finish_move_collision(&mut self) -> Result<()> {
        if self.pending_move_collision && !self.remote {
            self.pending_move_collision = false;
            self.destroy()?;
        }
        Ok(())
    }
}
impl ObjectWorld {
    /// 每一轮移动共用相同的房间快照，供逐坐标通行检查使用。
    pub fn install_bodies(&mut self, bodies: Arc<[MovementBody]>) {
        self.bodies = bodies;
    }
}
