//! 抓取关系只保存对等对象身份。场景每帧提供活的角色，避免对象离场后继续持有指针。
use crate::global::animation::GetCurrentAnimation;
use crate::global::attack::SetCustomDamageType;
use crate::global::motion::{GetOppositeDirection, IsMovablePosCollisionObject, SetZVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::CharacterState,
};
use anyhow::Result;
mod moving;
pub(crate) use moving::{HoldFoot,MovingHold};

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
    /// 附着者的本帧坐标。7F12C0 抛投时从附着者附近搜索，5E24D0 无抛投时原地解除。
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
            // 5E24D0…5E2525 仍在状态九才请求待机，附着者松开后保持受体当前坐标。
            if self.attached_at.is_some() {
                return (self.position, None);
            }
            // 8222DA 只试当前位置向上一格，失败时恢复抓取前原点。
            let [x, y, z] = self.position;
            let point = [x, y - 1, z];
            let valid = IsMovablePosCollisionObject(
                map,
                &crate::world::CollisionFootprint {
                    position: point,
                    ..foot
                },
                floating_height,
                &[],
            );
            return (if valid { point } else { self.origin }, None);
        };
        let position = if let Some([x,y,_]) = self.attached_at {
            let [ox,oy,z] = self.origin;
            let valid = |a,b| IsMovablePosCollisionObject(map, &crate::world::CollisionFootprint { position:[a,b,0], ..foot }, floating_height, &[]);
            if valid(ox,oy) {self.origin} else {
                let [a,b] = crate::global::motion::SimpleMoveToNearMovablePos([x,y],300,valid).unwrap_or([x,y]);
                [a,b,z]
            }
        } else {
            crate::global::motion::MoveToNearMovablePos(map, foot, floating_height, self.origin, 200)
        };
        let phase = if position[2] <= 0 && lift <= 0 {
            super::state::DamagePhase::Recovery
        } else {
            super::state::DamagePhase::Impact
        };
        (position, Some(super::damage::FallKind::Power.arguments(MovementDirection::Stopped, phase, push, lift)))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Grab {
    pub target: u32,
    pub origin: [i32; 3],
}

/// 4BC280 的第二参数控制是否检查 +1F58。6E0288 对擒月炎再检查实际受击与防御类别。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GrabCheck {
    Standard,
    IgnoreGrabFlag,
    Unarmored,
    /// +310 → 43E4F0 → +308 检查可受击性，不要求受体能被抛起。
    Hittable,
}

impl GrabCheck {
    /// 4BC2DD 拒绝百分比为零或种类为三的防御。额外检查受击类型的技能也拒绝霸体。
    pub(crate) fn accepts(self, response:crate::combat::defense_response::DefenseResponse, armor:bool)->bool {
        response.damage_percent != 0 && response.kind != 3
            && (self != Self::Unarmored || (!armor && response.kind == 0))
    }

    /// 本机试探与 APC 副本均从当前受体重新查询防御。
    pub(crate) fn contact(self, target:&mut dyn crate::combat::character_hit::HitCharacter, attacker:u32)->Result<bool> {
        let response = target.defense_response(attacker)?;
        let r = target.runtime();
        Ok(self.accepts(response,r.hit_damage_type()!=0) && Grab::eligible_with(r,self))
    }
}

/// 拘束中由施放者指定受击动作，帧号取受体自身的动作和落地数据。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GrabFrame {
    Damage1,
    Damage2,
    DownLast,
    LandingStart,
}

impl GrabFrame {
    /// 5D4D20 的着地位置低于地面一个单位，施放者和 04 运动接收端共用这一坐标。
    pub(crate) const GROUND_CONTACT_Z: i32 = -1;

    /// 只有已绑定的倒地姿势允许这一帧的负高度。两席不一定在同一帧切换姿势。
    pub(crate) fn accepts_ground_contact(self, z: f32) -> bool {
        self.down() && z == Self::GROUND_CONTACT_Z as f32
    }

    /// 5D4C1E 只有后两种姿势查询倒地动作。
    pub(crate) fn down(self) -> bool {
        matches!(self, Self::DownLast | Self::LandingStart)
    }

    /// 5D4C6D…5D4CA8 共用 ACT 和 ANI 的定位规则。
    pub(crate) fn index(self, count: usize, landing: i32) -> i32 {
        match self {
            Self::Damage1 | Self::Damage2 => 0,
            Self::DownLast => count.saturating_sub(1) as i32,
            Self::LandingStart => landing,
        }
    }

    /// 5D4CA8…5D4D16 首次踩下时在受体位置播放两声。
    pub(crate) fn step_sounds(weight: i32) -> [&'static str; 2] {
        let sound = match weight {
            ..=60000 => "DOWN_LIGHT",
            60001..=100000 => "DOWN_MIDDLE",
            _ => "DOWN_HEAVY",
        };
        [sound, "STEP_ON"]
    }
}

/// 5CD7E0 跟随时只替换受体姿态，6DD990 在拘束撤销后另行查询落点。
#[derive(Clone, Copy)]
pub(crate) struct GrabPose {
    pub rotation: f32,
    pub down: bool,
    pub landing: [i32; 3],
    pub release_facing: Option<MovementDirection>,
    pub clear_status: Option<super::active_status::ActiveStatus>,
}

/// 抓取的受体只提供既有命中实例和该角色自己的状态通知。控制席与确认顺序由公共抓取入口决定。
pub trait GrabTarget: crate::combat::character_hit::HitCharacter {
    /// 受体已登记的冲击只允许已确认的抓取者取走一次。
    fn take_held_impact(&mut self) -> Option<i32>;


    /// 4FD040 仅提交当前受体已经胜出的状态，不额外消费技能与 MP 通知。
    fn apply_state_notification(
        &mut self,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()>;
}

impl Grab {
    /// 05 抓取确认向量按 GetObjectId 的原高低半字还原。独立的两列仍各自检查 u16 范围。
    pub(crate) fn target_identity(key:i32)->[u16;2] {
        [(key as u32 >> 16) as u16, key as u16]
    }


    /// 6EFAD7…6EFAF7 使用倒地末帧的原始纹理宽度。AD61F0 的边距已包含实例缩放。
    pub(crate) fn mount_offset([width,left]:[i32;2])->i32 {
        (width / 4 + 40).max(80) - left
    }
    /// 78565E、785750、75E805 在成功命中回调中要求施放者没有待发状态。
    pub fn can_confirm(
        owner: &CharacterRuntime,
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        attacker: u32,
    ) -> Result<bool> {
        Ok(IsMyControlObject(owner)
            && owner.queue.pending.is_none()
            && Self::can_grab(target, attacker)?)
    }

    /// 5C5110、78ABA1、763AF0 持续检查已确认目标。仅首次记录原点，起身后仍可申请状态九。
    pub fn maintain(
        held: &mut Option<Self>,
        target: &mut (impl GrabTarget + ?Sized),
        id: u32,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()> {
        Self::maintain_with(held, target, id, &[], out)
    }

    /// 5D8151、5D8160 为煌龙偃月各追加一个零，5C5151 等普通抓取则传空参数。
    pub(crate) fn maintain_with(
        held: &mut Option<Self>,
        target: &mut (impl GrabTarget + ?Sized),
        id: u32,
        arguments: &[i32],
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()> {
        let r = target.runtime_mut();
        if r.hp.dead || GetState(&r.action) == CharacterState::Dead {
            return Ok(());
        }
        let grab = held.get_or_insert_with(|| Self {
            target: id,
            origin: r.position(),
        });
        if grab.target == id && IsMyControlObject(r) && GetState(&r.action) != CharacterState::Down
        {
            // +2A0 按公共优先级判定，+2A4 立即提交胜出的请求。已成立的关系不重新求交。
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Down,
                arguments.to_vec(),
                3,
                true,
            );
            target.apply_state_notification(out)?;
        }
        Ok(())
    }
    /// 4BC2DD 抓取接触回调重新查询防御响应，调用方传入命中通知的攻击者编号。
    pub fn can_grab(
        target: &mut dyn crate::combat::character_hit::HitCharacter,
        attacker: u32,
    ) -> Result<bool> {
        GrabCheck::Standard.contact(target,attacker)
    }
    /// 4BC280 普通角色的受击类别、动作和状态门，眩晕与被抓取共用的姿态九本身不排除抓取。
    pub fn eligible(target: &CharacterRuntime) -> bool {
        Self::eligible_with(target,GrabCheck::Standard)
    }
    /// 4BC295 只影响 +1F58。6DA070、72DB30 等职业虚表先于公共函数拒绝自身保护中的抓取。
    fn eligible_with(target:&CharacterRuntime, check:GrabCheck)->bool {
        if check == GrabCheck::Hittable {
            return target.can_receive_checked_hit();
        }
        target.queue.enabled
            && !target.suspension_protected()
            && !target.skill_effects.ungrabbable
            && target.skill_effects.grab_guard.strong_count() == 0
            && target.hit_enabled
            && !target.hp.dead
            && matches!(target.hit_damage_type(), 0 | 1)
            && GetState(&target.action) != CharacterState::Dead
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
            .begin_common_entry(GetState(&target.action), res);
        target.action.begin_common_entry(res);
        CommonActionState::zero_axes(&mut target.movement, &mut target.physics)?;
        target
            .movement
            .SetStaticSpeedInfo([0; 2], [1000; 2], [1.; 2], &mut target.physics, res)?;
        target.movement.set_directions(
            [MovementDirection::Stopped; 2],
            false,
            &mut target.physics,
            res,
        )?;
        target.action.SetZAccel(
            super::state::GravityMode::WeightAdjusted,
            0,
            &mut target.physics,
            res,
        )?;
        SetZVelocity(&mut target.physics, 0.)?;
        res.install_attack_info(None)?;
        let body = res.motions.body_motion(ActionMotion::Damage1, 0);
        res.motions.setCurrentAnimation(body)?;
        target.action.finish_common_entry(request, res)?;
        res.motions.set_paused(true, res.now_ms)?;
        target
            .character
            .finish_common_entry(&mut target.action, CharacterState::Down, res)
    }
    /// AEB4D0 仅在状态九切换主体，依次尝试翻转、两种受击与倒地。
    pub fn overturn(target:&mut CharacterRuntime)->Result<()>{
        if GetState(&target.action)!=CharacterState::Down{return Ok(())}
        let motions=&mut target.resources.motions;
        if let Some(body)=[ActionMotion::Overturn,ActionMotion::Damage1,ActionMotion::Damage2,ActionMotion::DamageDown].into_iter().find_map(|a|motions.body_motion(a,0))
            && GetCurrentAnimation(motions).is_none_or(|(current,_)|current!=body){
            motions.setCurrentAnimation(Some(body))?;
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
        target.resources.facing = GetOppositeDirection(GetDirection(&owner.resources));
        for (axis, value) in target.physics.axes.iter_mut().zip([
            if GetDirection(&owner.resources) == MovementDirection::Right {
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
        SetCustomDamageType(
            &mut target.resources.motions,
            Some(1),
            target.resources.now_ms,
        )?;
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
        self.release_phase(map, owner, target, [0, push, lift])
    }

    /// 706C3D 踩踏以倒地阶段二解抓，其他抛掷沿用阶段零。通行搜索和撤销受击覆盖共用。
    pub(crate) fn release_phase(
        self, map: &crate::world::CNRDMap, owner: &CharacterRuntime, target: &mut CharacterRuntime,
        release: [i32; 3],
    ) -> Result<()> {
        self.release_at(
            map,
            GetOppositeDirection(GetDirection(&owner.resources)),
            target,
            release,
            1,
            None,
        )
    }

    /// 6DDA34 指定落点再搜索通行位置。未指定时，沿用抓取结束当帧的受体坐标。
    pub(crate) fn release_at(
        self, map: &crate::world::CNRDMap, facing: MovementDirection, target: &mut CharacterRuntime,
        [phase, push, lift]: [i32; 3], mode:i32, point: Option<[i32; 3]>,
    ) -> Result<()> {
        SetCustomDamageType(&mut target.resources.motions, None, target.resources.now_ms)?;
        // 78543F 只要求目标控制权。致死时同样要离开状态九，4CBEF6 不会替它请求倒地。
        if IsMyControlObject(target) && GetState(&target.action) == CharacterState::Down {
            let mut foot = target.collision_footprint();
            if let Some(position) = point { foot.position = position; }
            let position = crate::global::motion::MoveToNearMovablePos(map, foot,
                target.floating_height,
                self.origin,
                200,
            );
            for (axis, value) in target.physics.axes.iter_mut().zip(position) {
                axis.position = value as f32;
            }
            AddSetStatePacketActiveObject(
                &mut target.queue,
                CharacterState::Damage,
                vec![facing as i32, phase, mode, push, lift],
                3,
                target.controlling,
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
