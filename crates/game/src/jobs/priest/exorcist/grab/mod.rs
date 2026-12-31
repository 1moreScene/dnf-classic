//! 75E8B9、75F672 的接触确认及 5E32F0、5E2F50 的受体位置。每个受体独立持有状态九的原点。
use crate::jobs::constants::priest as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAnimationFrameIndex, GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime,
    SetfRotateAngle,
};
use crate::global::attack::{
    SetCurrentAttackBonusRate, SetCurrentAttacknBackForce, SetCurrentAttacknUpForce,
};
use crate::global::object::{GetDirection, GetState, GetYPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData};
use crate::global::state::AddSetStatePacketActiveObject;
use super::physical::{LAYERS, mix};
use super::*;
use crate::{
    character::{action_entry::ActionMotion, grab::Grab},
    collision::CollisionBox,
    numeric::truncate_i32,
    random::interpolate_curve,
};

#[derive(Default)]
pub(super) struct Hold {
    jitter: BTreeMap<u32, [i32; 5]>,
    pub(super) pending: Option<u32>,
    pub(super) contacts: BTreeSet<u32>,
    targets: BTreeSet<u32>,
    actors: BTreeMap<u32, Grab>,
    speed: Option<[i32; 3]>,
    charge: bool,
    pressing: bool,
    accepted: i32,
    pub(super) limit: i32,
    start: i32,
    duration: i32,
    reach: [i32; 3],
    strike: Option<u32>,
    received: bool,
}
impl Hold {
    /// 脱离立即停止跟随。保留已进入状态九的受体，交下一次场景同步解除。
    pub(super) fn exit(&mut self) {
        self.jitter.clear();
        self.contacts.clear();
        self.pending = None;
        self.targets.clear();
        self.charge = false;
        self.pressing = false;
    }
    /// 5E3231 先取消控制，保留各受体的随机 X，场景在退回受体自己的状态前取落点。
    pub(super) fn finish_atomic(&mut self) {
        self.contacts.clear();
        self.targets.clear();
    }
    /// 重置本次动作的目标，不清空还没有同步释放的角色。
    pub(super) fn start_atomic(&mut self) {
        self.exit();
        self.accepted = 0;
        self.strike = None;
        self.received = false;
        self.speed = Some([0, 0, 0]);
    }
    /// 离开实际打击动作时撤销没有消费的直击，后续普攻不能复用。
    pub(super) fn end_strike(&mut self) {
        self.strike = None;
        self.received = false;
    }
    /// 同一受体只在第一次命中时加入跟随集合。
    pub(super) fn bind_atomic(&mut self, key: u32, r: &mut CharacterRuntime) -> bool {
        if !self.targets.insert(key) {
            return false;
        }
        let mut sample = |a, b| mix(a, b, (r.damage.random_value() % 100) as i32, 99);
        self.jitter.insert(
            key,
            [
                sample(-20, 20),
                sample(-5, 5),
                sample(-20, 20),
                sample(-20, 20),
                sample(20, 40),
            ],
        );
        true
    }
    /// 把同步输入交给动作帧，避免同一次按键在桌面和触控重复计数。
    pub(super) fn press(&mut self) {
        self.pressing = true;
    }
    /// 760FCE 和 76837F 以 S0 为上限，未进入蓄气动作时不累计。
    pub(super) fn accept_press(&mut self) -> bool {
        if !self.charge || self.accepted >= self.limit {
            return false;
        }
        self.accepted += 1;
        true
    }
}

/// 5E3414…5E3451 上升减速、下降加速。计时越过分界时按当前绝对进度采样。
fn arc_height(low: i32, peak: i32, end: i32, t: i32, period: i32) -> i32 {
    let half = period / 2;
    truncate_i32(if t < half {
        interpolate_curve(low as f32, peak as f32, t, half, true)
    } else {
        interpolate_curve(peak as f32, end as f32, t - half, period - half, false)
    })
}

/// 756EF0、756F00 和 756F10 由 +644 取本次动作使用的武器，直击帧重新调用。
fn home_run_reach(weapon: PriestWeapon) -> [i32; 3] {
    let i = weapon.index();
    [
        [133, 125, 170, 186, 161][i],
        [88, 68, 104, 124, 102][i],
        [55, 50, 29, 52, 43][i],
    ]
}

impl Exorcist {
    /// 无双击的抓取先检查霸体和防御，再交同一受体处理。
    pub(crate) fn atomic(&self, r: &CharacterRuntime) -> bool {
        GetState(&r.action) == state(State::AtomicSmash) && self.skill == skill_id::ATOMIC
    }
    /// 状态 35 只接受首个受体。状态 49 在第十三帧换末击，之后不再抓取。
    pub(crate) fn probing(&self, r: &CharacterRuntime) -> bool {
        self.skill == skill_id::HOME_RUN
            && self.phase == START
            && self.grab.pending.is_none()
            && GetState(&r.action) == state(State::HomeRun)
            || self.atomic(r)
                && !self.emitted
                && r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| GetCurrentFrameIndex(&m) <= 12)
    }
    /// 75E932 使用域号和序号合成的整数和动画经过时间确认；75F713 每个受体只发一次 1A。
    pub(crate) fn contact(&mut self, r: &mut CharacterRuntime, id: [u16; 2]) {
        if !self.probing(r) {
            return;
        }
        let key = crate::global::network::GetObjectId(id);
        if !IsMyControlObject(r) {
            // 远端 13 已经通过防御与可抓取复查。先保存身份，只有 05 或 1A 确认后才开始跟随。
            self.grab.contacts.insert(key);
            return;
        }
        if self.atomic(r) {
            if self.grab.bind_atomic(key, r) {
                self.notice(r, skill_id::ATOMIC, key.to_le_bytes());
            }
        } else if let Some((_, ani)) = GetCurrentAnimation(&r.resources.motions) {
            let time = GetFrameStartTime(ani, GetAnimationFrameIndex(ani).unwrap_or(0) as i32)
                + ani.frame_elapsed_ms();
            if AddSetStatePacketActiveObject(
                &mut r.queue,
                GetState(&r.action),
                vec![HOME_CATCH, key as i32, time],
                4,
                true,
            ) {
                self.grab.pending = Some(key);
            }
        }
    }
    /// 只有场景已校验同一施法者、原接触和目标身份，才允许后续 05 携带该目标。
    pub(crate) fn bind_peer(&mut self, r: &CharacterRuntime, key: u32) -> bool {
        if self.skill != skill_id::HOME_RUN || !self.probing(r) || IsMyControlObject(r) {
            return false;
        }
        self.grab.pending = Some(key);
        true
    }
    /// 旧有单目标调用仅取星落打的目标。无双击通过 holds 逐个判断。
    pub(crate) fn target(&self) -> Option<u32> {
        (self.skill == skill_id::HOME_RUN)
            .then(|| self.grab.targets.first().copied())
            .flatten()
    }
    /// 场景逐个检查实际的被抓身份。
    pub(crate) fn holds(&self, key: u32) -> bool {
        self.grab.targets.contains(&key)
    }
    /// 状态九的角色在最后一次跟随之后还需同步解抓。
    pub(crate) fn tracks(&self, key: u32) -> bool {
        self.holds(key) || self.grab.actors.contains_key(&key) || self.grab.strike == Some(key)
    }
    /// 抓取维持期间未产生末击时沿用初值，第二段重新取当前有效等级的击飞参数。
    pub(crate) fn release(&self) -> Option<[i32; 3]> {
        if matches!(self.skill, skill_id::HOME_RUN | skill_id::ATOMIC) {
            self.grab.speed
        } else {
            None
        }
    }
    /// 5E1EF5、5E1FAF 和 5E201F 的三种身高校准分开处理，位置翻转只在外层进行一次。
    fn offset(&self, r: &CharacterRuntime, key: u32, origin: [i32; 3], height: i32) -> [i32; 3] {
        let [x, y, z] = r.position();
        let sign = if GetDirection(&r.resources) == MovementDirection::Right {
            1
        } else {
            -1
        };
        let start = [(origin[0] - x) * sign, origin[1] - y, origin[2] - z];
        let Some((_, ani)) = GetCurrentAnimation(&r.resources.motions) else {
            return start;
        };
        let frame = GetAnimationFrameIndex(ani).unwrap_or(0) as i32;
        if self.atomic(r) {
            let Some(&[jx, jy, rise, fall, top]) = self.grab.jitter.get(&key) else {
                return start;
            };
            let [dx, dy] = match frame {
                0..=2 => [-20, 23],
                3 => [118, -6],
                4 => [-65, -110],
                5 => [-140, 6],
                6 => [-20, 33],
                7 => [103, 10],
                8..=14 => {
                    let time = GetFrameStartTime(ani, frame) + ani.frame_elapsed_ms()
                        - GetFrameStartTime(ani, 8);
                    let span = GetFrameStartTime(ani, 15) - GetFrameStartTime(ani, 8);
                    let low = (100 - height / 2).max(0) + rise;
                    let high = (200 - height / 2).max(50) + fall;
                    let peak = low.max(high) + top;
                    let cut = span * 6 / 10;
                    let z = truncate_i32(if time < cut {
                        interpolate_curve(low as f32, peak as f32, time, cut, true)
                    } else {
                        interpolate_curve(peak as f32, high as f32, time - cut, span - cut, false)
                    });
                    return [jx + mix(104, 110, time, span), -1, z];
                }
                _ => return [jx + 145, -1, 0],
            };
            return [jx + dx, jy + dy, start[2]];
        }
        let [reach, hit_x, hit_z] = self.grab.reach;
        let first = reach - height * 3 / 10;
        if self.phase == HOME_CATCH && !self.grab.charge {
            if frame < 4 {
                return start;
            }
            return [first, -1, 0];
        }
        let elapsed = r.resources.now_ms.wrapping_sub(self.grab.start).max(0);
        let duration = self.grab.duration;
        [
            mix(first, hit_x - height / 10, elapsed, duration),
            -1,
            arc_height(
                0,
                self.jump_height,
                (hit_z - height / 2).max(0),
                elapsed,
                duration,
            ),
        ]
    }
    /// 怪物控制端和观察席在同一动作帧计算世界坐标。
    pub(crate) fn position(
        &self,
        r: &CharacterRuntime,
        key: u32,
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        if !self.holds(key) {
            return None;
        }
        let [x, y, z] = r.position();
        let [dx, dy, dz] = self.offset(r, key, origin, height);
        Some([
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                dx
            } else {
                -dx
            },
            y + dy,
            z + dz,
        ])
    }
    /// 5E323D…5E3254 仅最后一击设定最终位置。打断、脱离和死亡沿用受体当前位置。
    pub(crate) fn landing(&self, r: &CharacterRuntime, key: u32) -> Option<[i32; 3]> {
        if !self.atomic(r) || !self.impact || r.hp.dead {
            return None;
        }
        let dx = 145 + self.grab.jitter.get(&key)?[0];
        let [x, y, z] = r.position();
        Some([
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                dx
            } else {
                -dx
            },
            y - 1,
            z,
        ])
    }
    /// 763565、763622 的捕获阶段只有单个指定受体。763917 的挥击阶段另有普通攻击框。
    pub(crate) fn needs_home_confirmation(&self, key: u32) -> bool {
        self.skill == skill_id::HOME_RUN && (self.phase == HOME_CATCH || self.phase == HOME_THROW && self.grab.pending == Some(key))
    }
    /// 远端的直接攻击仅对已确认的同一个目标开放。
    pub(crate) fn receive_direct(&mut self, key: u32) -> bool {
        if self.skill != skill_id::HOME_RUN
            || !matches!(self.phase, HOME_CATCH | HOME_THROW)
            || self.grab.received
            || self.grab.pending != Some(key)
        {
            return false;
        }
        self.grab.received = true;
        true
    }
    /// 763903、763905 的 4FAF50 使用 1、0。仅被抛起的原受体有这一次，周围怪物仍用普通攻击框。
    pub(crate) fn strike_target(&self, key: u32) -> bool {
        self.skill == skill_id::HOME_RUN && matches!(self.phase, HOME_CATCH | HOME_THROW) && self.grab.strike == Some(key)
    }
    /// 76386C 在第二段的第 2 帧取武器末端，直击交公共命中路径。
    pub(crate) fn direct(
        &mut self,
        r: &CharacterRuntime,
        key: u32,
        _y: i32,
    ) -> Option<CollisionBox> {
        if !IsMyControlObject(r) || self.grab.strike != Some(key) {
            return None;
        }
        self.grab.strike = None;
        let [x, y, z] = r.position();
        let [first, hit_x, hit_z] = self.grab.reach;
        let (dx, dz) = if self.phase == HOME_CATCH {
            (first, -z)
        } else {
            (hit_x, hit_z)
        };
        Some(CollisionBox {
            origin: [
                (x + if GetDirection(&r.resources) == MovementDirection::Right {
                    dx
                } else {
                    -dx
                }) as f32,
                y as f32,
                (z + dz) as f32,
            ],
            size: [0.; 3],
        })
    }
    /// APC 与玩家同用 Grab，受体状态九由自己的控制席确认。失去任一角色时撤销无敌覆盖。
    pub(crate) fn sync(
        &mut self,
        r: &CharacterRuntime,
        target: &mut (impl crate::character::grab::GrabTarget + ?Sized),
        key: u32,
        map: &crate::world::CNRDMap,
        mut out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<CollisionBox>> {
        let mut g = self.grab.actors.remove(&key);
        if self.holds(key) && !r.hp.dead && !target.runtime().hp.dead {
            Grab::maintain(&mut g, target, key, out.as_deref_mut())?;
            if let Some(grab) = g
                && (!IsMyControlObject(target.runtime())
                    || GetState(&target.runtime().action) == CharacterState::Down)
            {
                if GetState(&target.runtime().action) == CharacterState::Down {
                    let offset = self.offset(r, key, grab.origin, target.runtime().height);
                    Grab::follow(r, target.runtime_mut(), offset)?;
                }
                self.grab.actors.insert(key, grab);
                return Ok(self.direct(r, key, GetYPos(target.runtime())));
            }
        }
        self.grab.targets.remove(&key);
        if let Some(grab) = g {
            if !target.runtime().hp.dead
                && GetState(&target.runtime().action) == CharacterState::Down
                && self.landing(r, key).is_some()
            {
                let offset = self.offset(r, key, grab.origin, target.runtime().height);
                Grab::follow(r, target.runtime_mut(), offset)?;
            }
            let [_, push, lift] = self.grab.speed.unwrap_or_default();
            grab.release(map, r, target.runtime_mut(), push, lift)?;
            if IsMyControlObject(target.runtime()) {
                target.apply_state_notification(out)?;
            }
        }
        Ok(self.direct(r, key, GetYPos(target.runtime())))
    }
    /// 76F0F7…76F453。从试探切到捕获时保留动作进度，最终攻击按 S0 与 L1…L6 插值。
    pub(super) fn home_run(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        _w: &mut ObjectWorld,
        weapon: PriestWeapon,
    ) -> Result<()> {
        let args = e.arguments.clone();
        self.grab.end_strike();
        let phase = self.phase;
        if phase == HOME_CATCH {
            ensure!(
                self.grab.pending == Some(args[1] as u32)
                    || !r.controlling && self.grab.contacts.remove(&(args[1] as u32)),
                "unconfirmed home run target"
            );
        }
        basic::begin_motion(
            r,
            if phase == HOME_THROW { 25 } else { 23 },
            self.attacks[&(20 + phase as usize)],
        )?;
        r.action.current_attack_skill = skill_id::HOME_RUN;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32, RateSource::Attack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        let s = &r.skills.skills[&super::HOME_RUN];
        let m = &mut env.modifier;
        let weapon_sound = r.resources.weapon_sound(1);
        let a = &mut r.resources.motions.attack;
        match phase {
            START => self.grab.start_atomic(),
            HOME_CATCH => {
                self.grab.pending = Some(args[1] as u32);
                self.grab.targets.insert(args[1] as u32);
                self.grab.limit = GetIntData(s, 0, Some(m));
                // 76F343 为捕获后的攻击重新安装当前武器命中声。
                a.hit_wav = weapon_sound;
                SetCurrentAttackBonusRate(a, GetAttackBonusRate(s, 0, Some(m)) - 100);
            }
            _ => {
                let count = args[1];
                let limit = self.grab.limit;
                ensure!(count <= limit, "invalid home run charge");
                SetCurrentAttackBonusRate(
                    a,
                    mix(
                        GetAttackBonusRate(s, 1, Some(m)),
                        GetAttackBonusRate(s, 2, Some(m)),
                        count,
                        limit,
                    ) - 100,
                );
                let mut data = |c| GetLevelData(s, c, s.level, Some(m));
                SetCurrentAttacknUpForce(a, mix(data(3), data(4), count, limit));
                SetCurrentAttacknBackForce(a, mix(data(5), data(6), count, limit));
                self.grab.speed = Some([0, a.push_aside, a.lift_up]);
                self.grab.charge = false;
                self.grab.accepted = count;
                r.resources.play(if count >= limit {
                    "PR_STAR_THROW_FULL"
                } else {
                    "PR_STAR_THROW"
                });
                r.resources.play("STAR_ATK");
            }
        }
        self.grab.reach = home_run_reach(weapon);
        basic::finish_motion(r, e)?;
        if phase == HOME_CATCH {
            r.resources
                .motions
                .seek_elapsed(args[2], r.resources.now_ms)?;
        }
        match phase {
            START => {
                self.home_layer(r, fx, 27)?;
                r.resources.sound_at_frame(3, r.resources.weapon_sound(0));
            }
            HOME_CATCH => {
                // 763567、763573 在捕获期关闭自动判交和受击。指定受体的 4FAF50 独立处理。
                self.home_boxes = Some([r.attack_enabled, r.hit_enabled]);
                r.attack_enabled = false;
                r.hit_enabled = false;
            }
            _ => {
                self.layer(r, fx, LAYERS[31].0, 1.)?;
                let scale = [1., 0.88, 1.12, 1.23, 1.21][weapon.index()];
                self.layer(r, fx, LAYERS[32].0, scale)?;
            }
        }
        Ok(())
    }
    /// 星落打以 +644 选择武器端点。前三次绑定均使用 +104 的相对偏移，不改变角色攻击框。
    fn home_layer(&self, r: &CharacterRuntime, fx: &mut PlayerEffects, i: usize) -> Result<()> {
        let path = LAYERS[i].0;
        self.layer(r, fx, path, 1.)?;
        let layer = &mut fx.animations[self.layers[path]];
        layer.offset = [self.grab.reach[0], 0];
        // 76EFE3、76EFF0 只覆盖 +3524 和 +3530。76365F、763688 在同一武器端点挂这两层。
        match i {
            25 => layer.animation.set_flip_type(1),
            28 => layer.animation.set_flip_type(3),
            _ => {}
        }
        Ok(())
    }

    /// 763931…763ACD 安装世界坐标命中图形。满蓄时再给同一图形追加四个独立旋转的 Hit2 层。
    fn home_impact(&self, r: &CharacterRuntime, w: &mut ObjectWorld) -> Result<()> {
        let now = r.resources.now_ms;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [x, y, z] = r.position();
        let [_, dx, dz] = self.grab.reach;
        let [base, extra] = &self.physical.contact;
        let mut hit = base.CreatePooledObject(now, [x + if right { dx } else { -dx }, y, z + dz], right)?;
        if self.grab.accepted >= self.grab.limit {
            for degrees in [45_f64, 135., 225., 315.] {
                let mut clock = extra.start(now)?;
                SetfRotateAngle(&mut clock, crate::global::math::ToRadian(degrees) as f32);
                hit.attached.push(crate::passive_object::AttachedAnimation {
                    offset: [0; 2],
                    scale: 1.,
                    ground: false,
                    path: extra.path.into(),
                    clock,
                    layer: 1,
                });
            }
        }
        w.effects.push(hit);
        Ok(())
    }

    /// 7636A7 从捕获动作切到蓄气，不产生第二次消耗或新的角色状态。
    pub(super) fn advance_home_run(
        &mut self,
        r: &mut CharacterRuntime,
        _env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        weapon: PriestWeapon,
        frame: i32,
        finished: bool,
    ) -> Result<()> {
        // 76358D…76368E 在同一帧先交首击，再检查本动作是否已经结束。
        if self.phase == HOME_CATCH && !self.grab.charge && !self.emitted && frame >= 4 {
            self.emitted = true;
            self.grab.reach = home_run_reach(weapon);
            self.grab.strike = self.target();
            for i in [25, 28] {
                self.home_layer(r, fx, i)?;
            }
        }
        match self.phase {
            HOME_CATCH if self.grab.charge => {
                if std::mem::take(&mut self.grab.pressing) && frame >= 2 && self.grab.accept_press()
                {
                    self.notice(r, skill_id::HOME_RUN, []);
                }
                if IsMyControlObject(r) && finished {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        GetState(&r.action),
                        vec![HOME_THROW, self.grab.accepted],
                        0,
                        true,
                    );
                }
            }
            HOME_CATCH if finished => {
                basic::select_extra_motion(r, 24)?;
                r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32, RateSource::Fixed as i32],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                self.grab.charge = true;
                self.grab.start = r.resources.now_ms;
                self.grab.duration = r.resources.motions.body_duration(ActionMotion::Extra, 24)?
                    + r.resources
                        .motions
                        .body_frame_time(ActionMotion::Extra, 25, 2)?;
                r.resources.play("PR_STAR_ATK");
                r.resources.play("STAR_THROW_MON");
                self.home_layer(r, fx, 26)?;
                for &(path, _) in &LAYERS[29..31] {
                    self.layer(r, fx, path, 1.)?;
                }
            }
            HOME_THROW if frame >= 2 && !self.emitted => {
                self.emitted = true;
                self.grab.reach = home_run_reach(weapon);
                self.grab.strike = self.target();
                self.home_impact(r, w)?;
                // 释放跟随后，可靠队列里的 13 仍须查找原目标。离开整个状态时才遗忘身份。
                let original = self.grab.pending;
                self.grab.exit();
                self.grab.pending = original;
            }
            _ => {}
        }
        if finished && IsMyControlObject(r) && self.phase != HOME_CATCH {
            stand(r);
        }
        Ok(())
    }
}
