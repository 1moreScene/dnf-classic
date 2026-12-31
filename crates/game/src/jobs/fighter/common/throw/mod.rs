//! CNFighter 的 TryGrab 与 Suplex。试探、指定受体的直击和周围的冲击波各有自己的命中记录。
use crate::jobs::constants::fighter as skill_id;
use crate::jobs::constants::fighter::SUPLEX_SUB_POWER_UP;

use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetCurrentAnimation, GetCurrentFrameIndex,
    SetCustomRotate,
};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, GetXPos, GetYPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::{IsValidActiveStatus, ReleaseActiveStatus};
use super::FighterState;
use crate::{
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
        actions::CommonActionControl,
        grab::{Grab, GrabPose},
        motion_player::AttackSelection,
        movement::MovementDirection,
        runtime::{CharacterRuntime, DefenseEvent},
        skill_control::PlayerSkillInput,
        state::{CharacterState, GravityMode, PauseKind},
    },
    collision::CollisionBox,
    jobs::{basic, player::PlayerCharacter},
    passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
    world::CNRDMap,
};
use anyhow::{Context, Result};
use dnf_protocol::{nudp::PeerMessage, peer::StationaryObjectPacket};
use dnf_pvf::Archive;
use std::sync::Arc;

#[path = "../../grappler/holds/mod.rs"]
pub(in crate::jobs) mod holds;
#[cfg(test)]
#[path = "throw_test.rs"]
mod tests;
#[path = "../../nen_master/thunder/mod.rs"]
mod thunder;
use super::grappler;
use holds::Holds;
#[path = "../../brawler/grab/mod.rs"]
pub(in crate::jobs) mod brawler_grab;
use crate::jobs::player::{EffectAnimation, PlayerEffects};
use brawler_grab::BrawlerGrab;

use crate::jobs::constants::fighter::SUPLEX as ID;
const SHOCK: u16 = 21001;

/// 6E89D5、6E8105 和连续抓取共用 +CC 方向与 449870 的场景坐标投影。
fn point(r: &CharacterRuntime, [dx, dy, dz]: [i32; 3]) -> [i32; 3] {
    let [x, y, z] = r.position();
    [
        x + if GetDirection(&r.resources) == MovementDirection::Right {
            dx
        } else {
            -dx
        },
        y + dy,
        z + dz,
    ]
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Try {
        selected: Option<u32>,
        expected_back: Option<bool>,
        armor: bool,
        duration: i32,
    },
    Held {
        target: Option<u32>,
        facing: MovementDirection,
        protect: i32,
        impact: bool,
        struck: bool,
        spawned: bool,
    },
}

pub(in crate::jobs) struct Suplex {
    pub(in crate::jobs) brawler: BrawlerGrab,
    pub(in crate::jobs) holds: Holds,
    trail_clock: i32,
    attacks: [u32; 2],
    shock: Arc<ObjectDefinition>,
    thunder: Arc<ObjectDefinition>,
    thunder_issued: bool,
    phase: Phase,
    // 离开状态后仍要让受体控制端提交状态四，离开房间时则直接丢弃旧身份。
    held: Option<Grab>,
    guard: Option<Arc<()>>,
    release_facing: MovementDirection,
    back: bool,
}

/// 5CD899…5CDA65 的普通分支。第三帧按两人的身高差修正倾斜时的横向和高度。
fn offset(frame: i32, height: i32, owner_height: i32) -> [i32; 3] {
    match frame {
        0 | 1 => [60, -1, (65 - height).max(0)],
        2 => [55, -1, (65 - height).max(0)],
        3 => {
            let delta = crate::numeric::truncate_i32(
                f64::from((owner_height - height).max(0))
                    * f64::from(std::f32::consts::FRAC_1_SQRT_2),
            );
            [55 - delta, -1, 25 + delta]
        }
        _ => [-45, -1, 0],
    }
}

/// 5CD883…5CDA65 背摔强化在第三帧提高八像素，接下来的阶段顺延两帧。
fn hold_offset(back: bool, frame: i32, height: i32, owner: i32) -> [i32; 3] {
    let mut point = offset((frame - if back { 2 } else { 0 }).max(0), height, owner);
    if back && frame == 3 {
        point[2] += 8;
    }
    point
}

/// 6DD9F7…6DDA72 按受体身高的四分之三落到施放者身后，保留受体的当前 Y。
fn landing(x: i32, y: i32, height: i32, facing: MovementDirection) -> [i32; 3] {
    let dx = height * 3 / 4;
    [
        if facing == MovementDirection::Right {
            x - dx
        } else {
            x + dx
        },
        y,
        0,
    ]
}

/// 两个 WORD 与 +48 的组合身份一一对应，0x15 附加区第一项为排除数量。
fn excluded(key: u32) -> [u8; 6] {
    let [net, id] = Grab::target_identity(key as i32);
    let [a, b] = net.to_le_bytes();
    let [c, d] = id.to_le_bytes();
    [1, 0, a, b, c, d]
}

/// 6E5E73 和 655B5F 在排除列表之后收发可选的缩放 WORD。
fn wave_data(target: Option<u32>, scale: Option<i32>) -> Vec<u8> {
    let mut data = target.map_or_else(|| vec![0, 0], |key| excluded(key).to_vec());
    if let Some(scale) = scale {
        data.extend((scale as u16).to_le_bytes());
    }
    data
}

/// 6E5DA0、6E5DEE…6E5E23 使用等级列一和有效的第十一槽装备。破损和外观均不计入。
fn wave_damage(r: &CharacterRuntime, modifier: &mut SkillModifierChain) -> i32 {
    let damage = GetPower(&r.skills.skills[&ID], 1, Some(modifier));
    if r.resources.worn_ids[11] == 0x2a7c {
        crate::numeric::truncate_i32(f64::from(damage) * f64::from(1.15_f32))
    } else {
        damage
    }
}

impl Suplex {
    /// 05 的一个 DWORD 组合身份和两个独立 WORD 参数不可互换，先核对每种动作阶段与参数数量。
    pub(in crate::jobs) fn peer_grab_request(action: CharacterState, args: &[i32]) -> Option<[u16; 2]> {
        let key = match (action.job::<FighterState>()?, args) {
            (FighterState::Suplex, &[key, 0 | 1])
            | (FighterState::ThrowEnemy, &[holds::THROW_HOLD, key])
            | (FighterState::HoldUp, &[holds::ELBOW_HOLD, key])
            | (FighterState::Typhoon, &[holds::TYPHOON_MOVE | holds::TYPHOON_FIXED, key])
            | (FighterState::SuplexCyclone, &[holds::CYCLONE_HOLD | holds::CYCLONE_FINISH, key, 0 | 1])
            | (FighterState::Mount, &[brawler_grab::MOUNT_START, key, 0 | 1]) => key,
            (FighterState::LegSuplex, &[holds::LEG_HOLD | holds::LEG_FREE, net, id])
            | (FighterState::GrabExplosion, &[brawler_grab::GRIP_HOLD, net, id]) => {
                return Some([net.try_into().ok()?, id.try_into().ok()?]);
            }
            _ => return None,
        };
        Some(Grab::target_identity(key))
    }

    /// 试探先交给伏虎和擒月炎，其次为连续抓取，背摔只接受对应的确认状态。
    pub(in crate::jobs) fn bind_peer_grab(&mut self, action: CharacterState, key: u32) -> bool {
        if self.brawler.trying() {
            return self.brawler.bind_peer(action, key);
        }
        if self.holds.active() {
            return self.holds.bind(action, key);
        }
        action.job::<FighterState>() == Some(FighterState::Suplex) && self.bind_peer(key)
    }

    /// 6DF7CF 接触后按实际受体异常数量判断派生。多目标登记成功时不再提交单体抓取。
    pub(in crate::jobs) fn grab_contact_with_state(
        &mut self,
        r: &mut CharacterRuntime,
        usage: &mut crate::character::skill_use::SkillUseState,
        env: &mut crate::character::player_skill_environment::PlayerSkillEnvironment,
        world: &mut ObjectWorld,
        target: [u16; 2],
        bounds: CollisionBox,
        damage: bool,
        count: i32,
        position: [i32; 3],
        facing: MovementDirection,
        offset: Option<i32>,
    ) -> Result<()> {
        if self.brawler.trying() {
            return self.brawler.contact(r, usage, env, target, damage, count, position, facing, offset);
        }
        if self.holds.trying() {
            if !self.holds.admit(r, world, target, position, holds::GrabKind::Grabbable, bounds)? {
                self.holds.contact(r, target, damage, facing, true, false);
            }
            return Ok(());
        }
        self.contact_facing(r, target, facing);
        Ok(())
    }

    /// 6E5BB2 背摔保留死亡受体，6E7769 伏虎则在 +400 返回真时立即清掉引用。
    pub(in crate::jobs) fn track_target(
        &mut self,
        r: &mut CharacterRuntime,
        key: u32,
        target: Option<&crate::action::Candidate>,
    ) {
        let Some(target) = target else {
            self.lost(key);
            return;
        };
        if (self.holds.active() || self.brawler.needs_living_target())
            && (!target.alive || target.hp.is_some_and(|hp| hp <= 0))
        {
            self.lost(key);
        } else {
            self.brawler.track_target(r, target.position);
        }
    }

    /// 6EE2C0 和 6EE830 分别按 CHR 额外动作四、五与攻击槽三、四装入。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        r.resources.motions.load_extra(pvf, 6, r.resources.now_ms)?;
        let mut attacks = [0; 2];
        for (i, attack) in attacks.iter_mut().enumerate() {
            r.resources
                .motions
                .load_extra(pvf, 4 + i, r.resources.now_ms)?;
            *attack = r
                .resources
                .load_attack(pvf, AttackSelection::Extra(3 + i))?
                .context("missing Suplex attack")?;
        }
        Ok(Self {
            brawler: BrawlerGrab::load(pvf, r, effects, first)?,
            holds: Holds::load(pvf, r, effects, first)?,
            trail_clock: 0,
            attacks,
            shock: Arc::new(ObjectDefinition::load(pvf, SHOCK.into())?),
            thunder: Arc::new(ObjectDefinition::load(pvf, thunder::OBJECT.into())?),
            thunder_issued: false,
            phase: Phase::Idle,
            held: None,
            guard: None,
            release_facing: MovementDirection::Stopped,
            back: false,
        })
    }

    /// 6E98B2 读取 FE7FF8 的第一个技能，原允许表另检查强制背摔。
    pub(super) fn process(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || (!matches!(
                c.state,
                CharacterState::Standing
                    | CharacterState::Running
                    | CharacterState::NormalAttack
                    | CharacterState::DashAttack
            ) && !matches!(
                c.state.job::<FighterState>(),
                Some(FighterState::DashAfterDash | FighterState::ShoulderTackle)
            ))
        {
            return Ok(false);
        }
        if basic::request_skill(
            input,
            queue,
            ID,
            CharacterState::for_job(FighterState::TryGrab),
            &[ID],
        )? {
            return Ok(true);
        }
        BrawlerGrab::process(c, input, queue)
    }

    /// 仅由格斗家解释状态二十二及二十三。
    pub(in crate::jobs) fn handles(state: CharacterState) -> bool {
        BrawlerGrab::handles(state)
            || Holds::handles(state)
            || matches!(
                state.job::<FighterState>(),
                Some(FighterState::TryGrab | FighterState::Suplex)
            )
    }

    /// 6DFB41 仅在试探期间且尚无已选目标时处理首次可抓取接触。
    pub(in crate::jobs) fn trying(&self) -> bool {
        self.holds.trying()
            || self.brawler.trying()
            || matches!(self.phase, Phase::Try { selected: None, .. })
    }

    /// 6DF7CD、6E1633 将 EBX 置零。伏虎、背摔、抛投等的 +30C 均传此值。
    pub(in crate::jobs) fn grab_check(&self) -> crate::character::grab::GrabCheck {
        use crate::character::grab::GrabCheck;
        if self.brawler.grip_probe() {
            GrabCheck::Unarmored
        } else if self.holds.checks_hit_box() {
            GrabCheck::Hittable
        } else {
            GrabCheck::IgnoreGrabFlag
        }
    }

    /// 没有受体方向的调用按普通背摔处理。
    pub(in crate::jobs) fn contact(&mut self, r: &mut CharacterRuntime, id: [u16; 2]) {
        self.contact_facing(r, id, MovementDirection::Stopped);
    }

    /// 6DFE8B…6DFF2F 比较命中瞬间双方的 +CC，确认后不再根据转身改写。
    pub(in crate::jobs) fn contact_facing(
        &mut self,
        r: &mut CharacterRuntime,
        id: [u16; 2],
        facing: MovementDirection,
    ) {
        let key = crate::global::network::GetObjectId(id);
        let back = facing != MovementDirection::Stopped
            && facing == GetDirection(&r.resources)
            && GetSkillLevel(&r.skills, crate::jobs::fighter::BACK_SUPLEX) > 0;
        if let Phase::Try {
            selected,
            expected_back,
            ..
        } = &mut self.phase
            && selected.is_none()
            && (!IsMyControlObject(r)
                || (r.queue.pending.is_none()
                    && AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::for_job(FighterState::Suplex),
                        vec![key as i32, i32::from(back)],
                        4,
                        true,
                    )))
        {
            *selected = Some(key);
            *expected_back = Some(back);
        }
    }

    /// 决斗场由受体先验证阵营、状态和成功命中，已经记录的接触不能被其他目标覆盖。
    pub(in crate::jobs) fn bind_peer(&mut self, key: u32) -> bool {
        let Phase::Try { selected, .. } = &mut self.phase else {
            return false;
        };
        *selected.get_or_insert(key) == key
    }

    /// 有本地接触时核对背击位。只有对端确认的受体仍须核对所学技能和组合身份。
    pub(in crate::jobs) fn accepts(&self, r: &CharacterRuntime, request: &StateRequest) -> bool {
        if Holds::handles_entry(request.state, &request.arguments) {
            return self.holds.accepts(r, request);
        }
        if BrawlerGrab::handles(request.state) {
            return self.brawler.accepts(r, request);
        }
        if GetSkillLevel(&r.skills, ID) <= 0 {
            return false;
        }
        match (
            request.state.job::<FighterState>(),
            request.arguments.as_slice(),
        ) {
            (Some(FighterState::TryGrab), [ID]) => true,
            (Some(FighterState::Suplex), &[key, flag @ (0 | 1)]) => {
                matches!(
                    self.phase, Phase::Try { selected: Some(id), expected_back, .. }
                        if key as u32 == id && expected_back.is_none_or(|b| b == (flag == 1))
                ) && (flag == 0 || GetSkillLevel(&r.skills, crate::jobs::fighter::BACK_SUPLEX) > 0)
            }
            _ => false,
        }
    }

    /// 6EE532 和 6EE9C3 都清空双轴。试探用当前朝向，确认后由 4C9380(2) 恢复重量重力。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
        effects: &mut PlayerEffects,
        world: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        if !self.holds.active() {
            self.holds.release = None;
        }
        self.trail_clock = 0;
        if entry.state.job::<FighterState>() == Some(FighterState::TryGrab)
            && GetState(&r.action) == CharacterState::Running
            && quality > 1
            && GetSkillLevel(&r.skills, crate::jobs::fighter::SLIDE_GRAB) > 0
        {
            // 6EE497..6EE4EB 各装备层共享同一采样时钟，退出试探后只保留已采样的残影。
            use crate::character::action_effects::FrameAfterimageParameters;
            effects.frame_afterimages = Some(crate::global::animation::SetParameterOcularSpectrum(FrameAfterimageParameters {
                duration: 240,
                interval: 100,
                rgb_ms: 100,
                colors: [[200, 80, 20, 255], [200, 80, 20, 0]],
            }));
        }
        if BrawlerGrab::handles(entry.state) {
            return self.brawler.enter(r, entry, modifier, effects);
        }
        self.brawler.released();
        if Holds::handles_entry(entry.state, &entry.arguments) {
            return self.holds.enter(r, entry, modifier, effects, world);
        }
        let grabbing = entry.state.job::<FighterState>() == Some(FighterState::Suplex);
        let i = usize::from(grabbing);
        let running = GetState(&r.action) == CharacterState::Running;
        self.back = grabbing && entry.arguments[1] == 1;
        basic::begin_motion(r, 4 + i + usize::from(self.back), self.attacks[i])?;
        r.action.current_attack_skill = ID;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        let facing = GetDirection(&r.resources);
        let stopped = MovementDirection::Stopped;
        basic::directions(r, [if grabbing { stopped } else { facing }, stopped])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::JumpAttack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        let skill = &r.skills.skills[&ID];
        if grabbing {
            self.thunder_issued = false;
            r.action.SetZAccel(
                GravityMode::WeightAdjusted,
                0,
                &mut r.physics,
                &mut r.resources,
            )?;
            let percent = GetAttackBonusRate(skill, 2, Some(modifier));
            let fixed = GetPower(skill, 0, Some(modifier));
            let percent = grappler::power(r, modifier, percent, false, true, self.back);
            let fixed = grappler::power(r, modifier, fixed, false, true, self.back);
            basic::set_skill_damage(&mut r.resources.motions.attack, percent, fixed)?;
            if self.back {
                r.resources.motions.attack.critical_hit +=
                    grappler::level(r, modifier, skill_id::BACK_SUPLEX, 2).unwrap_or_default() as f32;
            }
            self.phase = Phase::Held {
                target: Some(entry.arguments[0] as u32),
                facing,
                protect: GetIntData(skill, 1, Some(modifier)),
                impact: false,
                struck: false,
                spawned: false,
            };
            r.resources.play(if GetSkillLevel(&r.skills, SUPLEX_SUB_POWER_UP) > 0 {
                "FT_SUPLEX_CRASH"
            } else {
                "FT_SUPLEX"
            });
            r.resources.play(if self.back {
                "G_BACK_SUPLEX_START"
            } else {
                "G_SUPLEX_START"
            });
            r.resources.play("HOLD");
        } else {
            let mut duration = GetIntData(skill, 0, Some(modifier));
            if running {
                grappler::slide(r, modifier, ID, &mut duration)?;
            }
            self.phase = Phase::Try {
                selected: None,
                expected_back: None,
                armor: grappler::begin_try(r, modifier)?,
                duration,
            };
            r.resources.play("FT_HOLD");
        }
        basic::finish_motion(r, entry)
    }

    /// 6ED180 只在离开已确认的背摔时通过公共消息关闭受击框，试探超时没有保护。
    pub(super) fn leave(&mut self, r: &mut CharacterRuntime, next: CharacterState, fx: &mut PlayerEffects) -> Result<()> {
        if self.holds.active() {
            if !self.holds.continues(next) {
                self.guard = None;
            }
            return self.holds.leave(r, next, fx);
        }
        if BrawlerGrab::handles(GetState(&r.action)) {
            if !self.brawler.continues(next) {
                self.guard = None;
            }
            return self.brawler.leave(r, next);
        }
        self.guard = None;
        if let Phase::Try { armor, .. } = self.phase {
            grappler::end_try(r, armor)?;
        }
        if let Phase::Held { protect, .. } = self.phase {
            r.start_defense_event(DefenseEvent::DisableDamageBox, protect)?;
        }
        self.phase = Phase::Idle;
        Ok(())
    }

    /// 清除旧房间尚待释放的受体引用，不让复用的网络号继承直击。
    pub(in crate::jobs) fn reset(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        if let Phase::Try { armor, .. } = self.phase {
            grappler::end_try(r, armor)?;
        }
        self.holds.reset(r, fx)?;
        self.brawler.leave_room(r);
        self.phase = Phase::Idle;
        self.held = None;
        self.guard = None;
        self.back = false;
        Ok(())
    }

    /// 5CD864 背摔强化的受体和施放者同向。
    pub(in crate::jobs) fn same_facing(&self) -> bool {
        self.back && matches!(self.phase, Phase::Held { .. })
    }

    /// 只在确认状态把身份交给场景，试探阶段未建立拘束。
    pub(in crate::jobs) fn target(&self) -> Option<u32> {
        if self.holds.active() {
            return self.holds.target();
        }
        if let Some(key) = self.brawler.target() {
            return Some(key);
        }
        if let Phase::Held { target, .. } = self.phase {
            target
        } else {
            None
        }
    }

    /// 6F8B6C → 6DD990 失去受体时解除关联，6E5E6C 仍允许本段创建零排除项的冲击波。
    pub(in crate::jobs) fn lost(&mut self, key: u32) {
        if self.holds.lost(key) || self.brawler.lost(key) {
            self.held = None;
            self.guard = None;
        }
        if let Phase::Held { target, .. } = &mut self.phase
            && *target == Some(key)
        {
            *target = None;
            self.held = None;
            self.guard = None;
        }
    }

    /// 5CDAC1 镜像本帧的水平位置，Y、Z 使用相同世界坐标系。
    pub(in crate::jobs) fn follow(
        &self,
        r: &CharacterRuntime,
        id: u32,
        height: i32,
    ) -> Option<[i32; 3]> {
        if self.holds.active() {
            return self.holds.follow(r, id, height);
        }
        if BrawlerGrab::handles(GetState(&r.action)) {
            return self.brawler.follow(r, id, height);
        }
        let Phase::Held { target, facing, .. } = self.phase else {
            return None;
        };
        if r.hp.dead || Some(id) != target {
            return None;
        }
        let frame = r.resources.motions.motion_snapshot()?.frame;
        let [x, y, z] = r.position();
        let [dx, dy, dz] = hold_offset(self.back, frame, height, r.height);
        Some([
            if facing == MovementDirection::Right {
                x + dx
            } else {
                x - dx
            },
            y + dy,
            z + dz,
        ])
    }

    /// 6E5D86 指向唯一受体，接收端可在动画到达前消费可靠通知，不另行发起判交。
    pub(in crate::jobs) fn strike(&mut self, id: u32, receiving: bool) -> bool {
        if self.holds.cannon_hit(id, receiving) {
            return true;
        }
        if self.holds.active() {
            return self.holds.strike(id, receiving);
        }
        if self.brawler.target().is_some() {
            return self.brawler.strike(id, receiving);
        }
        let Phase::Held {
            target,
            impact,
            struck,
            ..
        } = &mut self.phase
        else {
            return false;
        };
        if *target != Some(id) || *struck || !receiving && !*impact {
            return false;
        }
        *struck = true;
        true
    }

    /// 5CDA1E…5CDA9F 角色和怪物使用同一帧序切换倾斜和倒地动作。
    pub(in crate::jobs) fn pose(
        &self,
        r: &CharacterRuntime,
        y: i32,
        height: i32,
    ) -> Option<GrabPose> {
        if self.holds.active() {
            return self.holds.pose(r, height);
        }
        if BrawlerGrab::handles(GetState(&r.action)) {
            return self.brawler.pose(r, height);
        }
        let Phase::Held { facing, .. } = self.phase else {
            return None;
        };
        let frame = r.resources.motions.motion_snapshot()?.frame;
        Some(GrabPose {
            rotation: if self.back {
                if frame == 5 { 0.785 } else { 0. }
            } else if frame == 3 {
                -0.785
            } else {
                0.
            },
            down: frame >= if self.back { 6 } else { 4 },
            landing: self.landing_point(GetXPos(r), y, height, facing),
            release_facing: None,
            clear_status: None,
        })
    }

    /// 6DD9DA 的强化分支只退受体身高的十分之一。
    fn landing_point(&self, x: i32, y: i32, height: i32, facing: MovementDirection) -> [i32; 3] {
        if !self.back {
            return landing(x, y, height, facing);
        }
        [
            x + if facing == MovementDirection::Right {
                -height / 10
            } else {
                height / 10
            },
            y,
            0,
        ]
    }

    /// 命中位置来自被抓取对象的实际坐标，不对周围对象重复使用主体 ATK。
    pub(in crate::jobs) fn direct(
        &mut self,
        r: &CharacterRuntime,
        id: u32,
        y: i32,
    ) -> Option<CollisionBox> {
        if !IsMyControlObject(r) || !self.strike(id, false) {
            return None;
        }
        if let Some(p) = self.holds.cannon_point(r, id) {
            return Some(p);
        }
        if self.brawler.target() == Some(id) {
            return Some(self.brawler.contact_point(r));
        }
        let [x, _, z] = self
            .holds
            .group_contact(id)
            .or_else(|| self.follow(r, id, 0))?;
        Some(crate::global::attack::GetBoundRect(x, y, z))
    }

    /// 785280、785410 查询与交付使用同一组释放速度。查询不消费待交付的抛投。
    pub(in crate::jobs) fn release_speed(&self) -> [i32; 3] {
        self.holds.release.unwrap_or_else(|| self.brawler.release())
    }

    /// 两端都按 5CD7E0 维持姿态，状态九和释放后的状态四只由受体控制端通知。
    pub(in crate::jobs) fn sync(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        target: &mut (impl crate::character::grab::GrabTarget + ?Sized),
        id: u32,
        map: &CNRDMap,
        mut out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<CollisionBox>> {
        // 先检查弹地后的着陆和伏虎的座位，不能被其他已绑定受体的过滤提前截断。
        let t = target.runtime();
        if !t.hp.dead
            && GetState(&t.action) == CharacterState::Damage
            && t.damage.landed_after_bounce(crate::global::state::GetDownState(&t.action))
            && let Some(identity) = t.network_identity
        {
            self.holds.landing(r, modifier, world, identity, t.position())?;
        }
        self.brawler.track_character(r, id, t);
        if self.held.is_some_and(|g| g.target != id) {
            return Ok(None);
        }
        if self.target() == Some(id) && !r.hp.dead && !target.runtime().hp.dead {
            if self.held.is_none() {
                self.release_facing = GetDirection(&r.resources);
                // 5CBA27、6EFA6E 的解除只在绑定时执行一次，不干涉后续新异常。
                let t = target.runtime_mut();
                if let Some(kind) = self
                    .pose(r, GetYPos(t), t.height)
                    .and_then(|p| p.clear_status)
                    && IsValidActiveStatus(t, kind)
                {
                    ReleaseActiveStatus(t, kind, false)?;
                }
            }
            Grab::maintain(&mut self.held, target, id, out.as_deref_mut())?;
            let t = target.runtime_mut();
            if let Some(body) = r.resources.motions.motion_snapshot() {
                if GetState(&t.action) == CharacterState::Down {
                    if self.guard.is_none() {
                        let guard = Arc::new(());
                        t.skill_effects.grab_guard = Arc::downgrade(&guard);
                        self.guard = Some(guard);
                    }
                    let offset = if self.holds.active() {
                        self.holds.offset(GetCurrentFrameIndex(&body), t.height)
                    } else if self.brawler.target() == Some(id) {
                        self.brawler
                            .observe(id, t.resources.statuses.abnormal_count());
                        self.brawler.offset(GetCurrentFrameIndex(&body), t.height)
                    } else {
                        hold_offset(self.back, GetCurrentFrameIndex(&body), t.height, r.height)
                    };
                    Grab::follow(r, t, offset)?;
                    if self.same_facing() {
                        t.resources.facing = GetDirection(&r.resources);
                    }
                    let pose = self
                        .pose(r, GetYPos(t), t.height)
                        .context("missing grab pose")?;
                    let res = &mut t.resources;
                    SetCustomRotate(&mut res.motions, pose.rotation);
                    if pose.down
                        && let Some(down) = res.motions.body_motion(ActionMotion::DamageDown, 0)
                    {
                        let changed = GetCurrentAnimation(&res.motions)
                            .is_none_or(|(current, _)| current != down);
                        if changed {
                            res.motions.setCurrentAnimation(Some(down))?;
                        }
                        if let Some((_, anim)) = GetCurrentAnimation(&res.motions) {
                            let at = self.brawler.frame(r).map(|frame| {
                                frame.index(GetAniFrameNumber(anim), t.damage.frames.landing_start)
                            });
                            if changed || at.is_some_and(|i| GetAnimationFrameIndex(anim) != Some(i as usize)) {
                                res.motions.seek_frame(at.unwrap_or(0), res.now_ms)?;
                                res.motions.set_paused(true, res.now_ms)?;
                            }
                        }
                    }
                }
                return Ok(self.direct(r, id, GetYPos(t)));
            }
        }
        if let Some(grab) = self.held.take() {
            self.guard = None;
            let t = target.runtime_mut();
            if GetState(&t.action) == CharacterState::Down {
                SetCustomRotate(&mut t.resources.motions, 0.);
            }
            let point = (!self.brawler.releasing() && self.holds.release.is_none()).then(|| {
                self.landing_point(
                    GetXPos(r),
                    GetYPos(t),
                    t.height,
                    self.release_facing,
                )
            });
            let direction = if self.holds.release.is_some() {
                GetOppositeDirection(GetDirection(&r.resources))
            } else if point.is_none() {
                MovementDirection::Stopped
            } else if self.back {
                self.release_facing
            } else {
                GetOppositeDirection(self.release_facing)
            };
            let speed = self.release_speed();
            self.holds.release = None;
            grab.release_at(map, direction, t, speed, self.holds.release_mode(), point)?;
            self.brawler.released();
            if IsMyControlObject(t) {
                target.apply_state_notification(out)?;
            }
        }
        Ok(None)
    }

    /// 4FA8F0 将方向四换为施放者朝向，负四十七的水平偏移独立于受体落点。
    fn shock(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        damage: i32,
        scale: Option<i32>,
        target: Option<u32>,
        position: [i32; 3],
        right: bool,
        identity: Option<[u16; 2]>,
    ) -> Result<()> {
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.shock.clone(),
                level: damage,
                master: r.network_identity.map(crate::action::Key::Character),
            },
            position,
            right,
            r.resources.now_ms,
            identity.map(|[net, uid]| (net, Some(uid))),
        )?;
        let object = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNSuplexSub")?;
        if let Some(scale) = scale.filter(|v| *v > 100) {
            object.scale_motion(scale as f32 * 0.01)?;
        }
        if let Some(target) = target {
            object.exclude_target(Grab::target_identity(target as i32));
        }
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            object.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner: Some(owner),
                    identity: [u16::MAX; 2],
                    index: SHOCK,
                    parameter: damage,
                    direction: right.into(),
                    position: position.map(|v| v as i16),
                    data: [],
                },
                wave_data(target, scale),
            )));
        }
        if let Phase::Held { spawned, .. } = &mut self.phase {
            *spawned = true;
        }
        Ok(())
    }

    /// 接收 15h 时核对创建者、已确认目标、真实伤害与重复创建。位置由施放者传递。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        if self.holds.owns(p.index) {
            return self.holds.receive(r, modifier, world, p);
        }
        if matches!(p.index, 21014 | 21024..=21027) {
            return self.brawler.receive(r, modifier, world, p);
        }
        if p.index == thunder::OBJECT {
            return self.receive_thunder(r, modifier, world, p);
        }
        let Phase::Held {
            target,
            spawned: false,
            facing,
            ..
        } = self.phase
        else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.index != SHOCK
            || p.data.as_slice() != wave_data(target, grappler::level(r, modifier, skill_id::SUPLEX_SUB_POWER_UP, 0))
            || !p.direction.horizontal()
            || p.direction.initial_right() != (facing == MovementDirection::Right)
            || p.parameter != self.wave_power(r, modifier)
        {
            return Ok(false);
        }
        self.shock(
            r,
            world,
            p.parameter,
            grappler::level(r, modifier, skill_id::SUPLEX_SUB_POWER_UP, 0),
            target,
            p.position.map(i32::from),
            p.direction.initial_right(),
            Some(p.identity),
        )?;
        Ok(true)
    }

    /// 6E5EC4 装备先修正固定值，再与三个抓取加成一起计算。
    fn wave_power(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> i32 {
        let base = wave_damage(r, m);
        grappler::power(r, m, base, true, true, self.back)
    }

    /// 6E9AD4 按状态时钟结束试探。6E5C21 和 6E5C2F 分别在第六和第四帧触发一次。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut crate::character::player_skill_environment::PlayerSkillEnvironment,
        mp: &mut crate::combat::mp::MpState,
        world: &mut ObjectWorld,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        self.holds.track_storm(r, world)?;
        self.holds.cannon_tick(r)?;
        for o in &mut world.instances {
            if o.thrown_by_skill() && o.body_target.is_none() && !o.dead {
                o.destroy()?;
            }
        }
        if !Self::handles(GetState(&r.action)) || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if GetState(&r.action).job::<FighterState>() == Some(FighterState::TryGrab) {
            grappler::trail(r, world, &mut self.trail_clock, 50., 250, 40);
        }
        if self.holds.active() {
            return self.holds.advance(r, &mut env.modifier, world, effects);
        }
        if BrawlerGrab::handles(GetState(&r.action)) {
            return self.brawler.advance(r, &mut env.modifier, world, effects);
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let done = match &mut self.phase {
            Phase::Idle => false,
            Phase::Try { duration, .. } => {
                r.resources.GetStateTimer()
                    >= *duration
            }
            Phase::Held {
                target,
                impact,
                spawned,
                facing,
                ..
            } => {
                if GetCurrentFrameIndex(&body) == (if self.back { 6 } else { 4 }) && !*impact {
                    *impact = true;
                    let (target, right) = (*target, *facing == MovementDirection::Right);
                    let [x, y, z] = r.position();
                    world.outputs.push((
                        0,
                        [x, y, z],
                        right,
                        crate::action::Command::Shake([10, 200]),
                    ));
                    if target.is_some() {
                        let path = r.resources.surface.landing_particle(true);
                        world.outputs.push((
                            0,
                            [x + if right { -45 } else { 45 }, y - 1, z],
                            right,
                            crate::action::Command::Particle(path.into(), [0; 3]),
                        ));
                    }
                    if GetSkillLevel(&r.skills, SUPLEX_SUB_POWER_UP) > 0 {
                        r.resources.play("SUPLEX_CRASH");
                    }
                    if IsMyControlObject(r) && !*spawned {
                        self.shock(
                            r,
                            world,
                            self.wave_power(r, &mut env.modifier),
                            grappler::level(r, &mut env.modifier, skill_id::SUPLEX_SUB_POWER_UP, 0),
                            target,
                            [x + if right { -47 } else { 47 }, y, z],
                            right,
                            None,
                        )?;
                        if let Some(key) = target {
                            self.strike_thunder(r, env, mp, world, key, right)?;
                        }
                    }
                }
                body.finished
            }
        };
        if done && IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
        Ok(())
    }
}
