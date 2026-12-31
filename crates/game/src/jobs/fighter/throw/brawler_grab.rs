//! CNFighter 的擒月炎与伏虎霸王拳。抓取身份、姿势、解抓和 13 的消费仍走公用抓取入口。
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::attack::{GetCurrentAttackBonusRate, SetCurrentAttackBonusRate};
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    action::Command,
    character::{
        action_entry::ActionEntryEnvironment,
        active_status::ActiveStatuses,
        player_skill_environment::PlayerSkillEnvironment,
        skill_use::{SkillUseOptions, SkillUseState},
    },
    passive_object::{CNTemporaryHitData, EffectClip},
};
use FighterState::{GrabExplosion, Mount, MountTry};
mod mount;
mod objects;
#[cfg(test)]
mod tests;

const GRIP: i32 = 3;
const RIDE: i32 = 14;
const CRAZY: i32 = 74;
const LAYERS: [&str; 6] = [
    "character/fighter/effect/animation/grabexplosion1.ani",
    "character/fighter/effect/animation/grabexplosion2.ani",
    "character/fighter/effect/animation/grabexplosion3.ani",
    "character/fighter/effect/animation/mounttry.ani",
    "character/fighter/effect/animation/crazymountstart.ani",
    "character/fighter/effect/animation/crazymountend.ani",
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    TryGrip,
    Grip,
    Burn,
    Exploded,
    TryMount,
    Ride,
    Punch,
    Finish,
    CrazyStart,
    CrazyPunch,
    CrazyFinish,
}
#[derive(Default)]
struct Run {
    stage: Stage,
    selected: Option<u32>,
    count: i32,
    protect: i32,
    initial: Option<([i32; 3], MovementDirection, i32)>,
    mounted_dx: i32,
    origin: [i32; 3],
    blocked: bool,
    punches: i32,
    limit: i32,
    pending: bool,
    receive_strikes: i32,
    received: i32,
    next_punch: bool,
    ending_effect: bool,
    burn_sound: bool,
    crazy: Option<bool>,
}

pub(in crate::jobs) struct BrawlerGrab {
    layer: usize,
    grip: u32,
    mount: u32,
    crazy: u32,
    probe: u32,
    ending: EffectClip,
    objects: Vec<Arc<ObjectDefinition>>,
    run: Run,
    released_skill: Option<i32>,
}

/// 6DF040 和 6E884E 都先乘整段百分比，再做有符号整除，不能逐异常四舍五入。
fn enhanced(base: i32, per: i32, kinds: i32) -> i32 {
    base.wrapping_add(base.wrapping_mul(per).wrapping_mul(kinds) / 100)
}

/// 6F05E1 使用两个 WORD，6EF9E6 使用同一身份的 DWORD。
fn identity(key: u32) -> [u16; 2] {
    [(key >> 16) as u16, key as u16]
}

/// 5CB880 按主体帧取 X 和高度，无关角色高度的区间保留原始常数。
fn grip_offset(frame: i32, height: i32) -> [i32; 3] {
    match frame {
        ..=8 => [80, -1, 0],
        9 => [37, -1, (65 - height).max(0)],
        _ => [58, -1, (113 - height).max(20)],
    }
}

/// 6E89D5 与 6E8105 在 +2CC 处把局部横向偏移换成场景坐标。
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

impl BrawlerGrab {
    /// 6EF575、6EF67A 和 6F0456 的动作、攻击资源分别取 CHR 两套槽。
    pub(super) fn load(
        pvf: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        for index in [7, 8, 9, 10, 16, 31, 32, 33, 34, 40] {
            r.resources.motions.load_extra(pvf, index, now)?;
        }
        let mut attack = |i| {
            r.resources
                .load_attack(pvf, AttackSelection::Extra(i))?
                .context("missing fighter grab ATK")
        };
        let layer = super::super::strikes::layers(pvf, effects, &LAYERS, now, first)?;
        for item in &mut effects[first + layer + 1..first + layer + 3] {
            item.layer = 2;
        }
        Ok(Self {
            layer,
            grip: attack(13)?,
            mount: attack(5)?,
            crazy: attack(21)?,
            probe: attack(3)?,
            ending: EffectClip::load(pvf, "character/fighter/effect/animation/mountend.ani")?,
            objects: [21014, 21024, 21025, 21026, 21027]
                .into_iter()
                .map(|i| ObjectDefinition::load(pvf, i).map(Arc::new))
                .collect::<Result<_>>()?,
            run: Default::default(),
            released_skill: None,
        })
    }

    /// 6EA2CF 只在站立和奔跑允许伏虎，6EADB3 另允许普攻、冲击与疾风追击中强制擒月。
    pub(super) fn process(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if c.state.job::<FighterState>() == Some(FighterState::ShoulderTackle) {
            return Ok(false);
        }
        if matches!(c.state, CharacterState::Standing | CharacterState::Running)
            && basic::request_skill(input, queue, RIDE, CharacterState::for_job(MountTry), &[])?
        {
            return Ok(true);
        }
        basic::request_skill(
            input,
            queue,
            GRIP,
            CharacterState::for_job(GrabExplosion),
            &[0],
        )
    }

    /// 6F8890 按 26、27、31 分派，其他职业同号状态由角色入口排除。
    pub(super) fn handles(state: CharacterState) -> bool {
        matches!(
            state.job::<FighterState>(),
            Some(MountTry | Mount | GrabExplosion)
        )
    }

    /// 6E0223 与 6DF7F2 的空队列仅在第一次有效接触锁定身份。
    pub(in crate::jobs) fn trying(&self) -> bool {
        matches!(self.run.stage, Stage::TryGrip | Stage::TryMount) && self.run.selected.is_none()
    }

    /// 6E0223 和 6DF7CF 的试探分别调用 +30C(1)、+30C(0)，擒月炎还要求两个防御类别均为零。
    pub(in crate::jobs) fn grip_probe(&self) -> bool {
        matches!(self.run.stage, Stage::TryGrip | Stage::Grip)
    }

    /// 6E8542 在抬起前重查受体，6E7769…6E778F 在普通与派生骑乘期间均查询 +400。
    pub(in crate::jobs) fn needs_living_target(&self) -> bool {
        self.run.stage == Stage::Grip || self.mounted()
    }

    /// 6ED4C4 退出骑乘时若当前落脚点被挡，施放者需返回骑乘前坐标。
    pub(in crate::jobs) fn check_exit(
        &mut self,
        r: &CharacterRuntime,
        map: &CNRDMap,
        active: &[crate::world::PassiveObjectCollision],
    ) {
        if self.mounted() {
            self.run.blocked = !IsMovablePosCollisionObject(
                map,
                &r.collision_footprint(),
                r.floating_height,
                active,
            );
        }
    }

    /// 6DF82B 在受体已经可抓、存在异常且派生使用成功才转入狂 · 霸王拳。缺道具只允许普通受击分支。
    pub(in crate::jobs) fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        usage: &mut SkillUseState,
        env: &mut PlayerSkillEnvironment,
        id: [u16; 2],
        damage: bool,
        count: i32,
        position: [i32; 3],
        facing: MovementDirection,
        offset: Option<i32>,
    ) -> Result<()> {
        if !self.trying() || IsMyControlObject(r) && r.queue.pending.is_some() {
            return Ok(());
        }
        let key = crate::global::network::GetObjectId(id);
        let (state, args) = if self.run.stage == Stage::TryGrip {
            (GrabExplosion, vec![1, id[0].into(), id[1].into()])
        } else {
            let skill = GetSkill(&r.skills, CRAZY).filter(|s| s.level > 0);
            let candidate = count > 0 && skill.is_some();
            let crazy = if IsMyControlObject(r) && candidate {
                env.now_ms = r.resources.now_ms;
                env.controlling = IsMyControlObject(r);
                usage.try_use_skill(
                    CRAZY,
                    skill,
                    SkillUseOptions {
                        show_alerts: false,
                        ..SkillUseOptions::STANDARD
                    },
                    env,
                )?
            } else {
                false
            };
            if !damage && !crazy && (IsMyControlObject(r) || !candidate) {
                return Ok(());
            }
            self.run.crazy = if IsMyControlObject(r) {
                Some(crazy)
            } else if !damage {
                Some(true)
            } else if !candidate {
                Some(false)
            } else {
                None
            };
            self.run.initial = offset.map(|dx| (position, facing, dx));
            (Mount, vec![0, key as i32, i32::from(crazy)])
        };
        if !IsMyControlObject(r)
            || AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::for_job(state),
                args,
                4,
                true,
            )
        {
            self.run.selected = Some(key);
            self.run.count = count;
        }
        Ok(())
    }

    /// 对等角色路径已验证上一份 13 的攻击者与目标。不能借 05 切换到另一技能。
    pub(in crate::jobs) fn bind_peer(&mut self, state: CharacterState, key: u32) -> bool {
        if !matches!(
            (self.run.stage, state.job::<FighterState>()),
            (Stage::TryGrip, Some(GrabExplosion)) | (Stage::TryMount, Some(Mount))
        ) {
            return false;
        }
        *self.run.selected.get_or_insert(key) == key
    }

    /// 05 的目标为决斗场本机时，6EFAD7 还需本机受体实际倒地帧和坐标。
    pub(in crate::jobs) fn bind_pose(&mut self, target: &CharacterRuntime) {
        if self.run.selected.map(identity) == target.network_identity
            && matches!(self.run.stage, Stage::TryMount | Stage::TryGrip)
        {
            self.run.count = target.resources.statuses.abnormal_count();
            self.run.initial = target
                .resources
                .motions
                .mount_offset()
                .map(|dx| (target.position(), GetDirection(&target.resources), dx));
        }
    }

    /// 6DEFBB…6DF030 每名受体分别取异常数和当前技能列 3，技能列 0 仍保留起手安装的 ATK。
    pub(in crate::jobs) fn adjust_contact_attack(
        &self,
        r: &CharacterRuntime,
        modifier: &SkillModifierChain,
        atk: &mut crate::attack::AttackInfo,
        statuses: Option<&ActiveStatuses>,
    ) {
        if matches!(self.run.stage, Stage::TryGrip | Stage::Grip)
            && let Some(states) = statuses
            && let Some(s) = GetSkill(&r.skills, GRIP)
        {
            let count = states.abnormal_count();
            if count == 0 {
                return;
            }
            let per = GetAttackBonusRate(s, 3, Some(&mut modifier.clone()));
            atk.damage_bonus = enhanced(GetCurrentAttackBonusRate(atk) + 100, per, count) - 100;
        }
    }

    /// 6EF67A 的普通续拳只携带 [1,FFFF,0]，不能在试探、已达上限或派生中追加。
    pub(super) fn accepts(&self, r: &CharacterRuntime, req: &StateRequest) -> bool {
        let learned = |id| GetSkillLevel(&r.skills, id) > 0;
        let run = &self.run;
        match (req.state.job::<FighterState>(), req.arguments.as_slice()) {
            (Some(GrabExplosion), [0]) => learned(GRIP),
            (Some(GrabExplosion), &[1, net, id]) => {
                run.stage == Stage::TryGrip
                    && run.selected.is_some_and(|key| {
                        let [a, b] = identity(key);
                        i32::from(a) == net && i32::from(b) == id
                    })
            }
            (Some(MountTry), []) => learned(RIDE),
            (Some(Mount), &[0, key, crazy @ (0 | 1)]) => {
                run.stage == Stage::TryMount
                    && run.selected == Some(key as u32)
                    && run.crazy.is_none_or(|v| v == (crazy == 1))
                    && (crazy == 0 || learned(CRAZY))
            }
            (Some(Mount), [1, 65535, 0]) => {
                matches!(run.stage, Stage::Ride | Stage::Punch)
                    && run.selected.is_some()
                    && run.punches < run.limit
            }
            _ => false,
        }
    }

    /// 6F05A7 不重新选择主体，沿用第一击动作和当前时钟。试探结束不触发擒月保护。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let state = req
            .state
            .job::<FighterState>()
            .context("missing fighter grab state")?;
        if state == Mount {
            return self.enter_mount(r, req, m, fx);
        }
        let confirm = state == GrabExplosion && req.arguments[0] == 1;
        if confirm {
            r.character
                .begin_common_entry(GetState(&r.action), &mut r.resources);
            r.action.begin_common_entry(&mut r.resources);
            req.reset_body_motion = false;
            self.run.stage = Stage::Grip;
            self.run.protect = GetIntData(&r.skills.skills[&GRIP], 0, Some(m));
            r.setEnableDamageBox(false);
            r.resources.play("SKYRADE_SWING");
        } else {
            self.reset();
            if state == MountTry {
                basic::begin_motion(r, 7, self.probe)?;
                self.run.stage = Stage::TryMount;
                r.action.current_attack_skill = RIDE;
            } else {
                basic::begin_motion(r, 16, self.grip)?;
                self.run.stage = Stage::TryGrip;
                r.action.current_attack_skill = GRIP;
                let s = &r.skills.skills[&GRIP];
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    GetAttackBonusRate(s, 0, Some(m)) - 100,
                );
                r.resources.play("R_FT_ATK");
                r.resources.play(&r.resources.weapon_sound(1));
                r.resources.play("FT_GRIP");
            }
            r.movement.SetStaticSpeedInfo(
                if state == MountTry { [0, 0] } else { [1, 2] },
                [1000; 2],
                [1.; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if state == GrabExplosion {
            r.action.SetZAccel(
                GravityMode::WeightAdjusted,
                0,
                &mut r.physics,
                &mut r.resources,
            )?;
        }
        basic::finish_motion(r, req)?;
        if state == MountTry {
            fx.attach_melee_range(r, 1., [0; 2], self.layer + 3..self.layer + 4)?;
        }
        Ok(())
    }

    /// 6ED4B4 的普通连打重入状态 27 时不移除拘束，其他退出都释放。
    pub(super) fn continues(&self, next: CharacterState) -> bool {
        matches!(
            (self.run.stage, next.job::<FighterState>()),
            (Stage::TryGrip, Some(GrabExplosion))
                | (Stage::TryMount | Stage::Ride | Stage::Punch, Some(Mount))
        )
    }

    /// 6ED590、6ED504 只对已确认动作开启计时保护。切房时丢弃先前身份。
    pub(super) fn leave(&mut self, r: &mut CharacterRuntime, next: CharacterState) -> Result<()> {
        if self.continues(next) {
            return Ok(());
        }
        if matches!(
            GetState(&r.action).job::<FighterState>(),
            Some(Mount | GrabExplosion)
        ) && !matches!(self.run.stage, Stage::Idle | Stage::TryGrip)
        {
            if self.mounted() && self.run.blocked {
                let [x, y, _] = self.run.origin;
                for (axis, v) in r.physics.axes.iter_mut().zip([x, y, 0]) {
                    axis.position = v as f32;
                }
            }
            self.released_skill = Some(
                if GetState(&r.action).job::<FighterState>() == Some(Mount) {
                    RIDE
                } else {
                    GRIP
                },
            );
            if self.released_skill == Some(GRIP) {
                r.setEnableDamageBox(true);
            }
            r.start_defense_event(DefenseEvent::DisableDamageBox, self.run.protect)?;
        }
        self.run = Run::default();
        Ok(())
    }

    /// 6DDD30 和 6DE980 的状态四参数分别为 [4,0,1,400,400] 和 [4,2,1,0,0]。
    pub(in crate::jobs) fn release(&self) -> [i32; 3] {
        if self.released_skill == Some(GRIP)
            || matches!(self.run.stage, Stage::Grip | Stage::Burn | Stage::Exploded)
        {
            [0, 400, 400]
        } else {
            [2, 0, 0]
        }
    }

    /// 判断是否应使用街霸的停止方向与当前落点。
    pub(super) fn releasing(&self) -> bool {
        self.released_skill.is_some()
    }

    /// 清除已交付受体的释放参数。
    pub(super) fn released(&mut self) {
        self.released_skill = None;
    }

    /// 过图后不再引用上一个房间的目标或命中记录。
    pub(super) fn reset(&mut self) {
        self.run = Run::default();
        self.released();
    }

    /// 切房不触发退出保护，但须撤销 6F05A7 关闭的受击框。
    pub(super) fn leave_room(&mut self, r: &mut CharacterRuntime) {
        if matches!(self.run.stage, Stage::Grip | Stage::Burn | Stage::Exploded) {
            r.setEnableDamageBox(true);
        }
        self.reset();
    }

    /// 6E8A0F 引爆时立即解绑，最后一段 ANI 和保护仍由施放者推进。
    pub(super) fn target(&self) -> Option<u32> {
        if matches!(
            self.run.stage,
            Stage::Idle | Stage::TryGrip | Stage::TryMount | Stage::Exploded
        ) {
            None
        } else {
            self.run.selected
        }
    }

    /// 持续期间只接受当前受体的异常变化。
    pub(in crate::jobs) fn observe(&mut self, key: u32, count: i32) {
        if self.target() == Some(key) {
            self.run.count = count;
        }
    }

    /// 6F89B2…6F89CC 目标失效后，余下动作不再向旧身份发送直击。
    pub(super) fn lost(&mut self, key: u32) -> bool {
        if self.target() != Some(key) {
            return false;
        }
        self.run.selected = None;
        self.run.count = 0;
        self.run.pending = false;
        true
    }

    /// 5CB800 的三段擒月位置和 6E81BC 的倒地锚点共用方向投影。
    pub(super) fn offset(&self, frame: i32, height: i32) -> [i32; 3] {
        if matches!(self.run.stage, Stage::Grip | Stage::Burn) {
            grip_offset(frame, height)
        } else {
            [self.run.mounted_dx, -1, 0]
        }
    }

    /// 受体角色和怪物共用当帧位置，死亡或解绑后不再驱动。
    pub(super) fn follow(&self, r: &CharacterRuntime, key: u32, height: i32) -> Option<[i32; 3]> {
        if r.hp.dead || self.target() != Some(key) {
            return None;
        }
        Some(point(
            r,
            self.offset(r.resources.motions.motion_snapshot()?.frame, height),
        ))
    }

    /// 6E77F3 仅普通伏虎的续拳在主体第零帧回到受体落地起始帧。
    pub(in crate::jobs) fn frame(
        &self,
        r: &CharacterRuntime,
    ) -> Option<crate::character::grab::GrabFrame> {
        use crate::character::grab::GrabFrame;
        if !self.mounted() {
            return None;
        }
        Some(
            if matches!(self.run.stage, Stage::Punch | Stage::Finish)
                && r.resources.motions.motion_snapshot()?.frame == 0
            {
                GrabFrame::LandingStart
            } else {
                GrabFrame::DownLast
            },
        )
    }

    /// 6E78E7 伏虎受体使用倒地，擒月保持普通受击。
    pub(super) fn pose(&self, r: &CharacterRuntime, height: i32) -> Option<GrabPose> {
        Some(GrabPose {
            rotation: 0.,
            down: GetState(&r.action).job::<FighterState>() == Some(Mount),
            landing: self.follow(r, self.target()?, height)?,
            release_facing: Some(MovementDirection::Stopped),
            clear_status: Some(crate::character::active_status::ActiveStatus::Stun),
        })
    }

    /// 6E805E 与 6EFD24 都在本人前方 53、高度 17 提交 4FAF50。
    pub(super) fn contact_point(&self, r: &CharacterRuntime) -> CollisionBox {
        let [x, y, z] = point(r, [53, 0, 17]);
        crate::global::attack::GetBoundRect(x, y, z)
    }

    /// 直击按每次换拳单独登记，接收端允许 13 早于本地动画到帧。
    pub(super) fn strike(&mut self, key: u32, receiving: bool) -> bool {
        if self.target() != Some(key) || !self.mounted() {
            return false;
        }
        if receiving {
            let limit = if self.run.crazy == Some(true) {
                self.run.limit
            } else {
                self.run.punches
            };
            if self.run.receive_strikes >= limit {
                return false;
            }
            self.run.receive_strikes += 1;
            return true;
        }
        std::mem::take(&mut self.run.pending)
    }

    /// 6E8542、6E8776 和 6E87AB 的抬升、声音和独立爆炸。更新入口只消费一次里程碑。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let done = match self.run.stage {
            Stage::Idle => false,
            Stage::TryGrip => GetCurrentFrameIndex(&body) >= 8 || body.finished,
            Stage::TryMount => body.finished,
            Stage::Grip | Stage::Burn | Stage::Exploded => {
                if self.run.stage == Stage::Grip && GetCurrentFrameIndex(&body) == 8 {
                    if self.run.selected.is_none() {
                        Self::stand(r);
                        return Ok(());
                    }
                    self.run.stage = Stage::Burn;
                    r.resources.motions.seek_frame(9, r.resources.now_ms)?;
                    basic::decelerate(r, 0, 1000, -10000)?;
                    basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
                    r.movement.SetStaticSpeedInfo(
                        [1, 3],
                        [1000; 2],
                        [1.; 2],
                        &mut r.physics,
                        &mut r.resources,
                    )?;
                    fx.attach_melee_range(r, 1., [0; 2], self.layer..self.layer + 3)?;
                    r.resources.play(&r.resources.weapon_sound(1));
                }
                if GetCurrentFrameIndex(&body) >= 12 && !self.run.burn_sound {
                    r.resources.play("BURN_ATK");
                    self.run.burn_sound = true;
                }
                if self.run.stage != Stage::Exploded && GetCurrentFrameIndex(&body) == 13 {
                    if IsMyControlObject(r) {
                        self.create(r, m, w, 21014)?;
                    }
                    r.resources.play("FT_BAST");
                    self.shake(r, w, GRIP);
                    fx.clear_phase();
                    self.released_skill = Some(GRIP);
                    self.run.stage = Stage::Exploded;
                }
                body.finished
            }
            _ => self.advance_mount(r, m, w, fx, GetCurrentFrameIndex(&body), body.finished)?,
        };
        if done {
            Self::stand(r);
        }
        Ok(())
    }

    /// 6EAEB1 动作结束只由控制端转回站立。
    fn stand(r: &mut CharacterRuntime) {
        if IsMyControlObject(r) {
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
        }
    }

    /// 5609F0 的负一参数沿用 SKL 震屏时长。
    fn shake(&self, r: &CharacterRuntime, w: &mut ObjectWorld, id: i32) {
        if let Some(shake) = r.skills.skills[&id].shake_screen(-1) {
            w.outputs.push((
                0,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
                Command::Shake(shake),
            ));
        }
    }
}
