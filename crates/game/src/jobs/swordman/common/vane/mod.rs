//! 78572B、79740A、7890B6。裂波斩的试探、上挑、下劈和独立剑气。

pub(super) const TRY_GRAB: i32 = 0;
pub(super) const CAUGHT: i32 = 1;

use crate::character::movement_control::RateSource;
use crate::global::animation::{GetAnimationFrameIndex, GetCustomAni, IsEnd};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::{
    character::{action_entry::ActionEntryEnvironment, grab::Grab},
    collision::CollisionBox,
    character::grab::GrabTarget,
    numeric::truncate_i32,
    random::interpolate_curve,
    world::CNRDMap,
};

use crate::jobs::constants::swordman::VANE_SLASH as ID;
const SUB: u16 = 20022;
pub(super) const LAYERS: [&str; 3] = ["vaneslash/upper", "vaneslash/dust", "vaneslash/smash"];

#[derive(Default)]
pub(crate) struct SwordmanGrab {
    pub(super) offset: [i32; 2],
    blood: bool,
    bleeding: bool,
    selected: Option<u32>,
    held: Option<Grab>,
    pending: Option<[i32; 2]>,
    elapsed: i32,
    rest: i32,
    smash: bool,
    scales: [f32; 2],
    struck: bool,
    received: bool,
    direct_received: bool,
    release: Option<i32>,
    previous: Option<[bool; 2]>,
}

impl SwordmanGrab {
    /// 78572B、785647 在绑定前只读确认段的原始参数，实际接触和当前状态另行验证。
    pub(in crate::jobs) fn peer_grab_request(&self, action: Action, args: &[i32]) -> Option<[u16;2]> {
        let key = match (action.job::<State>()?, args) {
            (State::VaneSlash, &[CAUGHT,key,_,_,_]) | (State::BloodLust, &[CAUGHT,blood::ID,key]) => key,
            _ => return None,
        };
        Some(Grab::target_identity(key))
    }

    /// 78537A 与 7854xx 解除时使用不同的击退、浮空参数。
    pub(crate) fn release_speed(&self) -> [i32; 2] {
        if self.blood { [1000, 100] } else { [500, 200] }
    }

    /// 78AE0C 和 78AEC3 取抓取对象的当前出血状态。
    pub(crate) fn observe_status(&mut self, key: u32, bleeding: bool) {
        if self.blood && self.selected == Some(key) {
            self.bleeding = bleeding;
        }
    }

    /// 79020C 喷发后仍须等待技能静态列零指定的动作时间。
    pub(super) fn blood_done(&self, res: &CharacterResources) -> bool {
        self.release.is_some() && res.GetStateTimer() >= self.rest
    }

    /// 在退出旧状态前核验抓取确认，重复的第二段不能撤销本次受击保护或重置攻击。
    pub(crate) fn accepts(&self, r: &CharacterRuntime, request: &StateRequest) -> bool {
        if request.state.job::<State>() == Some(State::BloodLust) {
            return match request.arguments.as_slice() {
                [TRY_GRAB, blood::ID] => true,
                &[CAUGHT, blood::ID, key] => {
                    self.blood
                        && GetState(&r.action) == request.state
                        && self.previous.is_none()
                        && self.selected == Some(key as u32)
                }
                _ => false,
            };
        }
        match request.arguments.as_slice() {
            [TRY_GRAB] => true,
            &[CAUGHT, key, ms, _, _] => {
                GetState(&r.action) == request.state
                    && self.selected == Some(key as u32)
                    && self.previous.is_none()
                    && !self.smash
                    && self.pending.is_none()
                    && ms >= 0
            }
            _ => false,
        }
    }
    /// 换房后旧对象编号可以复用，保留 SD 的偏移值，解绑目标和直击。
    pub(super) fn reset(&mut self) {
        *self = Self {
            offset: self.offset,
            ..Default::default()
        };
    }
    /// 持有中的目标身份供场景筛选，避免对无关怪物计算高度。
    pub(crate) fn target(&self) -> Option<u32> {
        self.previous.and(self.selected)
    }
    /// 试探只有第一次非 STUCK、可抓取的接触能申请下一段。
    pub(crate) fn trying(&self, r: &CharacterRuntime) -> bool {
        matches!(
            GetState(&r.action).job::<State>(),
            Some(State::VaneSlash | State::BloodLust)
        ) && self.selected.is_none()
            && !self.struck
    }
    /// 78572B 的状态参数包含组合身份、上挑主体毫秒和接触中心的 X、Z。
    pub(crate) fn contact(&mut self, r: &mut CharacterRuntime, id: [u16; 2], bounds: CollisionBox) {
        if !self.trying(r) || r.queue.pending.is_some() {
            return;
        }
        let Some((_, a)) = r.resources.current_motion() else {
            return;
        };
        let elapsed = a.frame_start_ms + a.frame_elapsed_ms();
        let [x, _, z] = bounds.center();
        let key = crate::global::network::GetObjectId(id);
        if !IsMyControlObject(r)
            || AddSetStatePacketActiveObject(
                &mut r.queue,
                GetState(&r.action),
                if self.blood {
                    vec![CAUGHT, blood::ID, key as i32]
                } else {
                    vec![CAUGHT, key as i32, elapsed, x, z]
                },
                4,
                true,
            )
        {
            self.selected = Some(key);
        }
    }
    /// 79772B、79626F 以确认通知中的组合身份查找对象。接触时的动作可能已经被强制取消。
    pub(crate) fn bind_peer(&mut self, r: &CharacterRuntime, key: u32) -> bool {
        if IsMyControlObject(r) || self.previous.is_some() || self.struck {
            return false;
        }
        self.selected = Some(key);
        true
    }

    /// 试探结束后本体普通碰撞已关闭。每次直击只允许当前确认的目标消费一次。
    pub(crate) fn receive_direct(&mut self, key: u32) -> bool {
        if self.target() != Some(key) || self.direct_received {
            return false;
        }
        // 远端动画可晚于可靠消息，不能等本机走过相同的帧才承认这一击。
        self.direct_received = true;
        self.pending = None;
        true
    }
    /// 786F8B 中断时撤回本次攻击与受击开关。已建立的抓取由目标更新解除。
    pub(super) fn leave(&mut self, r: &mut CharacterRuntime) {
        if let Some([attack, hit]) = self.previous.take() {
            r.attack_enabled = attack;
            r.hit_enabled = hit;
        }
        self.pending = None;
    }
    /// 上挑动作结束后还要接下劈，只有下劈结束才回站立。
    pub(super) fn upper(&self) -> bool {
        self.previous.is_some() && !self.smash
    }
    /// 649610 的七字节按原序保存，末两字节是下劈的 ANI 时长。
    fn data(r: &CharacterRuntime, v: &mut Values<'_>) -> Result<(i32, [u8; 7])> {
        let rate = v.percent(ID, 2);
        let fixed = (v.damage(ID, 3) * 100)
            .checked_div(rate)
            .context("invalid vane ratio")?;
        let mut data = [0; 7];
        data[..4].copy_from_slice(&fixed.to_le_bytes());
        data[4] = v.fixed(ID, 1).try_into()?;
        let ms = u16::try_from(r.resources.motions.body_duration(ActionMotion::Extra, 15)?)?;
        data[5..].copy_from_slice(&ms.to_le_bytes());
        Ok((rate - 100, data))
    }
    /// 5C53D0 的两个 SD 偏移依照当前朝向映射到地图。
    fn center(&self, r: &CharacterRuntime) -> [i32; 3] {
        let [x, y, z] = r.position();
        let [dx, dz] = self.offset;
        [
            x + if GetDirection(&r.resources) == Direction::Right {
                dx
            } else {
                -dx
            },
            y,
            z + dz,
        ]
    }
    /// 5C5170、5C53D0 用剩余上挑和下劈前三帧的时间插值。高度单独分两半。
    pub(crate) fn follow(
        &self,
        r: &CharacterRuntime,
        key: u32,
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        if self.previous.is_none()
            || self.selected != Some(key)
            || r.hp.dead
            || self
                .release
                .is_some_and(|ms| r.resources.now_ms.wrapping_sub(ms) >= 0)
        {
            return None;
        }
        let [x, y, z] = r.position();
        if self.blood {
            // 5C4FD0 在目标身高变化后保持手部贴合，最低离地十个单位。
            let dx = if GetDirection(&r.resources) == Direction::Right {
                43
            } else {
                -43
            };
            return Some([x + dx, y - 1, z + (110 - height).max(10)]);
        }
        let [end, _, high] = self.center(r);
        let high = (high - height / 2).max(z + 10);
        let peak = high + (origin[2] - high + 20).max(70);
        let (_, a) = r.resources.current_motion()?;
        let elapsed = a.frame_start_ms + a.frame_elapsed_ms();
        let time = if self.smash {
            self.rest + elapsed
        } else {
            elapsed - self.elapsed
        };
        let total = self.rest
            + r.resources
                .motions
                .body_frame_time(ActionMotion::Extra, 15, 3)
                .ok()?;
        let half = total / 2;
        let lift = if time < half {
            interpolate_curve(origin[2] as f32, peak as f32, time, half, true)
        } else {
            interpolate_curve(peak as f32, high as f32, time - half, half, false)
        };
        Some([
            x + GetUniformVelocity((origin[0] - x) as f32, (end - x) as f32, time, total),
            y - 1,
            truncate_i32(lift),
        ])
    }
    /// 4FAF50 的直接命中只发给被抓住的对象，沿用 13 和目标控制端的 14。
    pub(crate) fn direct(
        &mut self,
        r: &CharacterRuntime,
        key: u32,
        y: i32,
    ) -> Option<CollisionBox> {
        if !IsMyControlObject(r) || self.selected != Some(key) {
            return None;
        }
        let [x, z] = self.pending.take()?;
        Some(crate::global::attack::GetBoundRect(x, y, z))
    }
    /// 角色走公共状态九，抓取结束与打断都撤掉受击姿态。
    pub(crate) fn sync(
        &mut self,
        r: &CharacterRuntime,
        target: &mut impl GrabTarget,
        id: u32,
        map: &CNRDMap,
        mut out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<CollisionBox>> {
        self.observe_status(
            id,
            IsValidActiveStatus(
                target.runtime(),
                crate::character::active_status::ActiveStatus::Bleeding,
            ),
        );
        if self.selected == Some(id)
            && self.previous.is_some()
            && !r.hp.dead
            && self.release.is_none_or(|ms| r.resources.now_ms.wrapping_sub(ms) < 0)
        {
            Grab::maintain(&mut self.held, target, id, out.as_deref_mut())?;
        }
        let Some(grab) = self.held.filter(|g| g.target == id) else {
            return Ok(None);
        };
        let t = target.runtime_mut();
        if !t.hp.dead
            && let Some([x, y, z]) = self.follow(r, id, grab.origin, t.height)
        {
            let [ox, oy, oz] = r.position();
            let dx = if GetDirection(&r.resources) == Direction::Right {
                x - ox
            } else {
                ox - x
            };
            if GetState(&t.action) == Action::Down {
                Grab::follow(r, t, [dx, y - oy, z - oz])?;
            }
            return Ok(self.direct(r, id, y));
        }
        self.held = None;
        // 6417A0 的喷发包可能晚于本地动画结束。保留确认身份供校验，不再重复绑定。
        let [push, lift] = self.release_speed();
        grab.release(map, r, t, push, lift)?;
        if IsMyControlObject(t) {
            target.apply_state_notification(out)?;
        }
        Ok(None)
    }
}
impl Techniques {
    /// 79740A 两段共用 14 号主体。成功后按接触时刻重新定位并安装 17 号攻击。
    pub(super) fn enter_vane(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        ensure!(
            self.loaded.contains(&ID) && r.skills.skills[&ID].level > 0,
            "missing vane skill"
        );
        let mut elapsed = 0;
        match request.arguments.as_slice() {
            [TRY_GRAB] => {
                self.grab.reset();
            }
            &[CAUGHT, _, ms, x, z] => {
                ensure!(self.grab.accepts(r, request), "invalid vane target");
                elapsed = ms;
                self.grab.elapsed = ms;
                self.grab.pending = Some([x, z]);
                self.grab.previous = Some([r.attack_enabled, r.hit_enabled]);
                r.attack_enabled = false;
                r.hit_enabled = false;
            }
            _ => anyhow::bail!("invalid vane state"),
        }
        let caught = self.grab.previous.is_some();
        basic::begin_motion(r, 14, self.attacks[&if caught { 17 } else { 16 }])?;
        r.action.current_attack_skill = ID;
        if caught {
            SetCurrentAttackBonusRate(
                &mut r.resources.motions.attack,
                Values {
                    skills: &r.skills,
                    modifier,
                }
                .percent(ID, 0)
                    - 100,
            );
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.action.SetZAccel(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Cast as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        let res = &mut r.resources;
        let duration = res
            .motions
            .body_frame_time(ActionMotion::Extra, 14, i32::MAX)?;
        ensure!(elapsed <= duration, "invalid vane time");
        self.grab.rest = duration - elapsed;
        if caught {
            res.motions.seek_elapsed(elapsed, res.now_ms)?;
        }
        // 7975F3 两组数值在试探入口按当时的武器类型确定。
        if !caught {
            self.grab.scales = match kind {
                GreatSword => [1., 1.4],
                ShortSword => [0.8, 1.1],
                _ => [0.9, 1.3],
            };
        }
        for (i, name) in LAYERS[..2].iter().enumerate() {
            self.attach(res, fx, name, i as i32 + 1, [0; 2])?;
            let e = &mut fx.animations[self.layers[*name]];
            if i == 0 {
                e.animation.setImageRate([self.grab.scales[0]; 2]);
            }
            if caught {
                e.animation.seek_elapsed(elapsed, res.now_ms)?;
            }
        }
        if !caught {
            res.play("SM_YEOLPA_UP");
            res.play("UPPER_SLASH_02");
        } else {
            // 7978E4 位于直击控制端分支之外。抓取确认时两端各追加一枚，试探和下劈不追加。
            super::asura::grant_mark(r, modifier, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 789105 下劈的第三帧再直击一次。独立剑气在切换动作时已创建。
    pub(crate) fn advance_vane(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::VaneSlash)
            || self.grab.previous.is_none()
        {
            return Ok(());
        }
        let a = r
            .resources
            .current_motion()
            .context("missing vane motion")?
            .1;
        if self.grab.smash {
            let e = &mut fx.animations[self.layers[LAYERS[2]]];
            if GetAnimationFrameIndex(&e.animation).is_some_and(|i| i >= 3) {
                let rate = self.grab.scales[1];
                e.animation.setImageRate([rate, rate * 0.8]);
            }
            if !self.grab.struck && GetAnimationFrameIndex(a).is_some_and(|i| i >= 3) {
                self.grab.struck = true;
                let [x, _, z] = self.grab.center(r);
                self.grab.pending = Some([x, z]);
                r.resources.play("UPPER_SLASH01");
            }
            return Ok(());
        }
        if !IsEnd(a) {
            return Ok(());
        }
        self.grab.smash = true;
        self.grab.direct_received = false;
        let now = r.resources.now_ms;
        let body = GetCustomAni(&r.resources.motions, 15).context("missing vane body")?;
        r.resources.motions.setCurrentAnimation(Some(body))?;
        r.resources.motions.seek_frame(0, now)?;
        r.resources.motions.change_speed(100., now)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Fixed as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        r.resources.install_attack_info(Some(self.attacks[&18]))?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        SetCurrentAttackBonusRate(&mut r.resources.motions.attack, v.percent(ID, 1) - 100);
        self.attach(&r.resources, fx, LAYERS[2], 1, [0; 2])?;
        fx.animations[self.layers[LAYERS[2]]].animation.setImageRate([self.grab.scales[0]; 2]);
        r.resources.play("SM_YEOLPA_DOWN");
        if IsMyControlObject(r) {
            let (parameter, data) = SwordmanGrab::data(r, &mut v)?;
            let right = GetDirection(&r.resources) == Direction::Right;
            let mut pos = self.grab.center(r);
            pos[1] += 1;
            let id = world.create_at_level(
                self.objects[&SUB].clone(),
                pos.map(|x| x as f32),
                right,
                now,
                parameter,
            )?;
            let o = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing vane object")?;
            o.install_vane(data)?;
            self.grab.release = o.vane_release();
            if let Some(owner) = r.network_identity {
                let p = StationaryObjectPacket {
                    owner: Some(owner),
                    identity: o.local_identity(),
                    index: SUB,
                    parameter,
                    position: pos.map(|x| x as i16),
                    direction: if right {
                        ObjectDirection::Right
                    } else {
                        ObjectDirection::Left
                    },
                    data,
                };
                o.stationary_creation = Some(Box::new(
                    crate::passive_object::StationaryCreation::Vane(p, owner),
                ));
            }
        }
        Ok(())
    }
    /// 944CEE 校验双重归属、技能参数、施放阶段和方向，副本只生成一次。
    pub(super) fn receive_vane(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let p = StationaryObjectPacket::<7>::decode_with_secondary(body, owner)?;
        let mut pos = self.grab.center(r);
        pos[1] += 1;
        if IsMyControlObject(r)
            || self.grab.previous.is_none()
            || self.grab.received
            || p.owner != Some(owner)
            || p.index != SUB
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || p.direction.initial_right() != (GetDirection(&r.resources) == Direction::Right)
            || p.position.map(i32::from) != pos
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
            || SwordmanGrab::data(
                r,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            )? != (p.parameter, p.data)
        {
            return Ok(false);
        }
        let id = world.create_stationary(
            self.objects[&SUB].clone(),
            pos,
            p.direction.initial_right(),
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing vane replica")?;
        o.install_vane(p.data)?;
        self.grab.release = o.vane_release();
        self.grab.received = true;
        Ok(true)
    }
}

mod blood;
