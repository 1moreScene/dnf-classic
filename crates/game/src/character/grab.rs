//! 抓取关系只保存对等对象身份。场景每帧提供活的角色，避免对象离场后继续持有指针。
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::CharacterState,
};
use anyhow::Result;

/// 5C5940 记录原点，5C5650 逐帧给出坐标、朝向。释放参数由建立拘束的一方经 5B9200 提供。
#[derive(Clone, Copy, Debug)]
pub struct Suspension {
    pub(crate) origin: [i32; 3],
    pub(crate) position: [i32; 3],
    pub(crate) facing: MovementDirection,
    /// 8223F5 直接回待机，其余来源按给定的两项速度申请状态四。
    pub(crate) impulse: Option<[i32; 2]>,
    /// +494 控制是否接受挣脱输入。普通悬空拘束不消耗按键。
    pub(crate) shakeable: bool,
    /// 838247 同时关闭抓取、普通受击框并声明霸体。指定受体的 4FAF50 仍能命中。
    pub(crate) protect_target: bool,
    /// 7F12C0 优先恢复原点，堵塞时从附着者的当前位置搜索。
    pub(crate) attached_at: Option<[i32; 3]>,
}

impl Suspension {
    /// 5C5850 → 5B96A0 仅控制者执行。先以当前 Z 搜索通行点，再生成状态四的方向、阶段、类别和两项速度。
    pub(crate) fn release(
        self,
        map: &crate::world::CNRDMap,
        foot: crate::world::CollisionFootprint,
        floating_height: i32,
    ) -> ([i32; 3], Option<[i32; 5]>) {
        let Some([push, lift]) = self.impulse else {
            // 8222DA 只试当前位置向上一格，失败时恢复抓取前原点。
            let [x,y,z] = self.position;
            let point = [x,y-1,z];
            let valid = map.can_place_character(
                &crate::world::CollisionFootprint {position: point, ..foot}, floating_height, &[]);
            return (if valid {point} else {self.origin}, None);
        };
        let position = if let Some([x,y,_]) = self.attached_at {
            let [ox,oy,z] = self.origin;
            let valid = |a,b| map.can_place_character(
                &crate::world::CollisionFootprint { position:[a,b,0], ..foot }, floating_height, &[]);
            if valid(ox,oy) {self.origin} else {
                let [a,b] = crate::world::CNRDMap::find_position([x,y],300,valid).unwrap_or([x,y]);
                [a,b,z]
            }
        } else {
            map.release_position(foot, floating_height, self.origin, 200)
        };
        let phase = if position[2] <= 0 && lift <= 0 { 2 } else { 0 };
        (position, Some([MovementDirection::Stopped as i32, phase, 1, push, lift]))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Grab {
    pub target: u32,
    pub origin: [i32; 3],
}
impl Grab {
    /// 78565E、785750、75E805 在成功命中回调中要求施放者没有待发状态。
    pub fn can_confirm(
        owner: &CharacterRuntime,
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        attacker: u32,
    ) -> Result<bool> {
        Ok(owner.controlling && owner.queue.pending.is_none() && Self::can_grab(target, attacker)?)
    }

    /// 5C5110、78ABA1、763AF0 持续检查已确认目标。仅首次记录原点，起身后仍可申请状态九。
    pub fn maintain(
        held: &mut Option<Self>,
        target: &mut crate::jobs::player::PlayerCharacter,
        id: u32,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()> {
        let r = &mut target.runtime;
        if r.hp.dead || r.action.state == CharacterState::Dead {
            return Ok(());
        }
        let grab = held.get_or_insert_with(|| Self {
            target: id,
            origin: r.position(),
        });
        if grab.target == id && r.controlling && r.action.state != CharacterState::Down {
            // +2A0 按公共优先级判定，+2A4 立即提交胜出的请求。已成立的关系不重新求交。
            r.queue.request(CharacterState::Down, vec![], 3, true, false);
            target.apply_state_notification(out)?;
        }
        Ok(())
    }
    /// 4BC2DD 抓取接触回调重新查询防御响应，调用方传入命中通知的攻击者编号。
    pub fn can_grab(
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        attacker: u32,
    ) -> Result<bool> {
        let response = target.defense_response(attacker)?;
        Ok(response.damage_percent != 0 && response.kind != 3 && Self::eligible(target.runtime()))
    }
    /// 4BC280 普通角色的受击类别、动作和状态门，眩晕与被抓取共用的姿态九本身不排除抓取。
    pub fn eligible(target: &CharacterRuntime) -> bool {
        target.queue.enabled
            && !target.suspension_protected()
            && !target.skill_effects.ungrabbable
            && target.hit_enabled
            && !target.hp.dead
            && matches!(target.hit_damage_type(), 0 | 1)
            && target.action.state != CharacterState::Dead
            && !target.resources.statuses.frozen()
            && target
                .resources
                .motions
                .body_motion(ActionMotion::Damage1, 0)
                .is_some()
            && target
                .resources
                .motions
                .body_motion(ActionMotion::DamageDown, 0)
                .is_some()
    }
    /// 4CB93A 抓取和异常状态共用状态九。复位垂直速度，按重量恢复重力，主体停在受击帧。
    pub fn enter(target: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<()> {
        let res = &mut target.resources;
        target
            .character
            .begin_common_entry(target.action.state, res);
        target.action.begin_common_entry(res);
        CommonActionState::zero_axes(&mut target.movement, &mut target.physics)?;
        target
            .movement
            .set_rates([0; 2], [1000; 2], [1.; 2], &mut target.physics, res)?;
        target.movement.set_directions(
            [MovementDirection::Stopped; 2],
            false,
            &mut target.physics,
            res,
        )?;
        target.action.set_gravity(
            super::state::GravityMode::WeightAdjusted,
            0,
            &mut target.physics,
            res,
        )?;
        target.physics.set_velocity(2, 0.)?;
        res.install_attack_info(None)?;
        let body = res.motions.body_motion(ActionMotion::Damage1, 0);
        res.motions.select_body(body)?;
        target.action.finish_common_entry(request, res)?;
        res.motions.set_paused(true, res.now_ms)?;
        target
            .character
            .finish_common_entry(&mut target.action, CharacterState::Down, res)
    }
    /// AEB4D0 仅在状态九切换主体，依次尝试翻转、两种受击与倒地。
    pub fn overturn(target:&mut CharacterRuntime)->Result<()>{
        if target.action.state!=CharacterState::Down{return Ok(())}
        let motions=&mut target.resources.motions;
        if let Some(body)=[ActionMotion::Overturn,ActionMotion::Damage1,ActionMotion::Damage2,ActionMotion::DamageDown].into_iter().find_map(|a|motions.body_motion(a,0))
            && motions.current().is_none_or(|(current,_)|current!=body){
            motions.select_body(Some(body))?;
            motions.seek_frame(0,target.resources.now_ms)?;
            motions.set_paused(true,target.resources.now_ms)?;
        }
        Ok(())
    }
    /// 5E2AC0 根据施放者当前朝向镜像水平偏移，受击者背向施放方向。
    pub fn follow(
        owner: &CharacterRuntime,
        target: &mut CharacterRuntime,
        offset: [i32; 3],
    ) -> Result<()> {
        let [x, y, z] = owner.position();
        let [dx, dy, dz] = offset;
        target.resources.facing = owner.resources.facing.opposite();
        for (axis, value) in target.physics.axes.iter_mut().zip([
            if owner.resources.facing == MovementDirection::Right {
                x + dx
            } else {
                x - dx
            },
            y + dy,
            z + dz,
        ]) {
            axis.position = value as f32;
            axis.velocity = 0.;
        }
        target
            .resources
            .motions
            .set_damage_type_override(Some(1), target.resources.now_ms)?;
        Ok(())
    }
    /// 75DC17 先发状态四的冲击参数，正常抛出再经独立命中通知结算。
    pub fn release(
        self,
        map: &crate::world::CNRDMap,
        owner: &CharacterRuntime,
        target: &mut CharacterRuntime,
        push: i32,
        lift: i32,
    ) -> Result<()> {
        target
            .resources
            .motions
            .set_damage_type_override(None, target.resources.now_ms)?;
        // 78543F 只要求目标控制权。致死时同样要离开状态九，4CBEF6 不会替它请求倒地。
        if target.controlling && target.action.state == CharacterState::Down {
            let position = map.release_position(
                target.collision_footprint(),
                target.floating_height,
                self.origin,
                200,
            );
            for (axis, value) in target.physics.axes.iter_mut().zip(position) {
                axis.position = value as f32;
            }
            target.queue.request(
                CharacterState::Damage,
                vec![owner.resources.facing.opposite() as i32, 0, 1, push, lift],
                3,
                target.controlling,
                false,
            );
        }
        Ok(())
    }
}

/// 6C9EC0 与 7EF470 由各自来源记录受体的 21h 输入序号，组内余数不能重复驱动横移。
pub(crate) struct HoldShake {
    last: u32,
    feedback: u32,
    right: bool,
}

impl HoldShake {
    /// 只消费建立约束后新到达的挣脱输入。
    pub(crate) fn new(actor: &CharacterRuntime) -> Self {
        let sequence = actor.resources.statuses.shake_sequence;
        Self { last: sequence, feedback: sequence, right: false }
    }

    /// AD8720 取当前动作实际播放时长，每满一组缩短一次，至少保留末次动作。
    pub(crate) fn advance(
        &mut self,
        actor: &CharacterRuntime,
        clock: &crate::animation::CNRDAnimation,
        map: &crate::world::CNRDMap,
        hold: &mut Suspension,
        remaining: &mut i32,
    ) -> i32 {
        let sequence = actor.resources.statuses.shake_sequence;
        if sequence == self.feedback || *remaining <= 1 { return 0; }
        let duration = (clock.clip.duration_ms() as f32 * 100. / clock.speed_percent) as u32;
        let threshold = (duration.saturating_mul(5) / 1000).max(1);
        self.advance_group(actor,map,hold,remaining,threshold)
    }

    /// 51CF50 交付同一份输入序号。82CE42 每次有效通知缩短一次，另两类按动画时长分组。
    pub(crate) fn advance_group(
        &mut self,
        actor: &CharacterRuntime,
        map: &crate::world::CNRDMap,
        hold: &mut Suspension,
        remaining: &mut i32,
        threshold: u32,
    ) -> i32 {
        let sequence = actor.resources.statuses.shake_sequence;
        if sequence == self.feedback || *remaining <= 1 { return 0; }
        let allowed = ((*remaining - 1) as u32).saturating_mul(threshold);
        let received = sequence.wrapping_sub(self.last).min(allowed);
        let groups = received / threshold;
        let before = hold.position[0];
        for _ in self.feedback.wrapping_sub(self.last)..received {
            hold.position[0] = actor.shake_position(hold.position[0], &mut self.right, Some(map), &[]);
        }
        self.feedback = sequence;
        self.last = self.last.wrapping_add(groups * threshold);
        *remaining -= groups as i32;
        hold.position[0] - before
    }
}
