//! 51C640 和 4AB330。地面足迹决定阻挡，碰撞后的 ATK 接触另取当前 ANI 的垂直范围。
use super::*;
use crate::{
    collision::CollisionBox,
    world::{CNRDMap, CollisionFootprint, PassType, PassiveObjectCollision},
};

#[derive(Clone)]
pub struct MovementBody {
    pub key: Key,
    pub foot: CollisionFootprint,
    pub pass: Option<PassType>,
    pub damage: Vec<[i32; 6]>,
}

impl MovementBody {
    /// 仅在当前帧保留坐标和受击框，避免在更新过程中借用另一个对象的动作。
    pub fn passive(o: &PassiveObject) -> Self {
        Self {
            key: o.candidate().key,
            foot: o.footprint(),
            pass: Some(PassType::from_script(o.pass_type.as_deref())),
            damage: o.damage_boxes().to_vec(),
        }
    }
    /// 4FBA80 双向检查。4F82A1 对障碍一侧的 PASS ALL 直接放行。
    fn blocks(&self, moving: PassiveObjectCollision, floating: i32) -> bool {
        if self.pass == Some(PassType::PassAll) {
            return false;
        }
        if let Some(pass_type) = self.pass
            && (PassiveObjectCollision {
                footprint: self.foot,
                pass_type,
            })
            .blocks_character(&moving.footprint, floating)
        {
            return true;
        }
        // 4FBB28 对移动方的 PASS ONLY FLOAT TYPE 调用其自身的 +214。
        moving.blocks_character(&self.foot, floating)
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
        // 6BCA70 在安装 OBJ 后清掉 +538，4AB360 读取同一字节。越过地面仍须交给 6BC930。
        !matches!(self.definition.class, super::factory::Class::SnowFall)
            && self.definition.document.vanish_on_collision.unwrap_or(true)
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
        let floating = self.definition.document.floating_height.unwrap_or_default();
        let moving = PassiveObjectCollision {
            footprint: foot,
            pass_type: PassType::from_script(self.pass_type.as_deref()),
        };
        if foot.width != 0 && foot.depth != 0 {
            let key = Key::Passive(self.owner, self.id);
            if let Some(body) = bodies
                .iter()
                .find(|body| body.key != key && body.blocks(moving, floating))
            {
                *other = Some(body);
                return false;
            }
        }
        map.is_none_or(|map| map.can_place_character(&foot, floating, &[]))
    }

    /// 4AB360 先触发 ACT。角色接触和 APPEND HIT 共用 4FAF50，等接触递交完再调用销毁入口。
    pub(super) fn blocked(&mut self, other: Option<&MovementBody>, now: i32) -> Result<bool> {
        self.move_collision(now)?;
        if self.dead {
            return Ok(true);
        }
        if !self.vanish_on_collision() {
            return Ok(false);
        }
        if let Some(b) = other
            && let Key::Character(id) = b.key
            // 4AB3D6 查询 +1B4。直接命中不经过普通碰撞的重击计时器。
            && !self.history.objects.contains(&HitHistory::party_target(id))
            && self.attack_enabled
            && self.attack.is_some()
            && let Some(contact) = movement_contact(
                &self.attack_boxes(),
                self.position(),
                self.motion.right,
                &b.damage,
                b.foot.position[2],
            )
        {
            if !self.pending_contact {
                self.append_hits.push((id, contact));
                self.pending_contact = true;
            }
            return Ok(true);
        }
        if !self.remote || self.peer_id.is_none() {
            self.destroy()?;
        }
        Ok(true)
    }

    /// 4AB741 在命中回调之后请求销毁。受控端等待 17，不产生回送。
    pub fn finish_move_collision(&mut self) -> Result<()> {
        if self.pending_contact && !self.remote {
            self.pending_contact = false;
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
