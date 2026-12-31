//! 7108B3、708873、71DB9D。走射把按键、延迟扣发和交替手部的主体时钟分开。
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    CreateAnimation, CurrentAnimationProc, GetAniFrameNumber, GetAnimationFrameIndex,
    GetCurrentAnimation, GetFrameStartTime, ProcAnimation,
};
use crate::global::motion::{GetOppositeDirection, GetUniformVelocity};
use crate::global::object::GetDirection;
use crate::global::skill::{GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;

pub(super) struct Walk {
    expires: i32,
    remaining: i32,
    draw: Option<i32>,
    next: i32,
    previous: Option<i32>,
    hand: bool,
    requested: bool,
}

/// 700CD0 同时替换身体线条实例，不能复用另一角色的帧时钟。
pub(in crate::jobs) fn body(
    r: &CharacterRuntime,
    fx: &mut PlayerEffects,
    gun: &Gunner,
    pose: usize,
    time: WalkTime,
) -> Result<()> {
    let clip = &gun.rapid.body[pose];
    let mut animation = clip.start(r.resources.now_ms)?;
    // 700E18 的 +104 第七参为零。4A8CDE 略过播完卸下，换姿势或退出时再由 +108 解除。
    animation.detach_on_finish = false;
    animation.setSpeedRate(r.resources.animation_percent, r.resources.now_ms)?;
    animation.sample_elapsed(time.elapsed(&animation), r.resources.now_ms)?;
    let layer = EffectAnimation {
        variation: None,
        ground: false,
        alpha: Some(0),
        layer: 2,
        path: clip.path.into(),
        animation,
        attached: true,
        offset: [0; 2],
        scale: 1.,
    };
    if let Some(old) = fx
        .animations
        .iter_mut()
        .find(|v| gun.rapid.body.iter().any(|c| c.path == v.path))
    {
        *old = layer;
    } else {
        fx.animations.push(layer);
    }
    Ok(())
}

/// 70C279 卸下当前动作的身体附层。试图只隐藏角色会遗留上次攻击的亮边。
pub(super) fn detach(fx: &mut PlayerEffects, gun: &Gunner) {
    for v in &mut fx.animations {
        if gun.rapid.body.iter().any(|b| b.path == v.path) {
            v.attached = false;
        }
    }
}

/// 7108CB…710B2F 移动射击和觉醒的移动阶段共用同一组初速、技能等级列 1 和主体 25。
pub(in crate::jobs::gunner) fn start_walk(
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    fx: &mut PlayerEffects,
    gun: &Gunner,
    m: &mut SkillModifierChain,
    skill: i32,
) -> Result<()> {
    let s = GetSkill(&r.skills, skill)
        .filter(|s| s.level > 0)
        .context("walk shoot unlearned")?;
    let factor = 1. + GetLevelData(s, 1, s.level, Some(m)) as f32 * 0.001;
    basic::begin_extra(r, 25, None)?;
    r.movement.set_walking_axes([1.; 2], &mut r.physics)?;
    basic::directions(r, [Direction::Stopped; 2])?;
    r.action.SetZAccel(
        crate::character::state::GravityMode::WeightAdjusted,
        0,
        &mut r.physics,
        &mut r.resources,
    )?;
    r.movement.SetStaticSpeedInfo([RateSource::Movement as i32; 2],
        [1000; 2],
        [factor; 2],
        &mut r.physics,
        &mut r.resources,
    )?;
    basic::finish_motion(r, request)?;
    body(r, fx, gun, 0, WalkTime::Elapsed(0))
}

/// 70360D 在反向迈步时按各自 ANI 的帧时长定位，7036DD 换手时则复用同一毫秒数。
#[derive(Clone, Copy)]
pub(in crate::jobs) enum WalkTime {
    Frame(i32),
    Elapsed(i32),
}

impl WalkTime {
    /// 主体、WalkShoot 身体线条和双枪附层各自查帧，不能借用上一动作的帧长。
    pub(in crate::jobs) fn elapsed(self, animation: &crate::animation::CNRDAnimation) -> i32 {
        match self {
            Self::Frame(index) => GetFrameStartTime(animation, index),
            Self::Elapsed(ms) => ms,
        }
    }
}

/// 703500…703734 对 25 和 74 共用同一次 +E8、+EC 物理速度采样。纵移沿用上一迈步。
pub(in crate::jobs) fn change_pose(
    r: &mut CharacterRuntime,
    fx: &mut PlayerEffects,
    gun: &Gunner,
    base: usize,
    hand: Option<bool>,
) -> Result<Option<(usize, WalkTime)>> {
    let [x, y] = crate::character::ground_motion::ground_directions(&r.physics);
    let now = r.resources.now_ms;
    let (key, a) = GetCurrentAnimation(&r.resources.motions).context("walk motion")?;
    // CHR 每组三个动作，左右手沿用同样的站立、前进、后退顺序。
    const STAND: usize = 0;
    const FORWARD: usize = 1;
    const BACKWARD: usize = 2;
    const POSES: usize = BACKWARD + 1;
    let prev = (key.index - base) % POSES;
    let phase = if x == GetDirection(&r.resources) {
        FORWARD
    } else if x == GetOppositeDirection(GetDirection(&r.resources)) {
        BACKWARD
    } else if y == Direction::Stopped {
        STAND
    } else {
        prev.max(FORWARD)
    };
    let pose = phase + hand.map_or(0, |v| POSES + usize::from(v) * POSES);
    if key.index == base + pose {
        return Ok(None);
    }
    let frame = GetAnimationFrameIndex(a).unwrap_or_default() as i32;
    let time = if prev == phase {
        WalkTime::Elapsed(GetFrameStartTime(a, frame) + a.frame_elapsed_ms())
    } else if phase != STAND && prev != STAND {
        WalkTime::Frame((7 - frame + if prev == FORWARD { 1 } else { 7 }) & 7)
    } else {
        WalkTime::Elapsed(0)
    };
    basic::select_extra_motion(r, base + pose)?;
    let elapsed = time.elapsed(
        GetCurrentAnimation(&r.resources.motions)
            .context("walk motion")?
            .1,
    );
    // 6FE59F 取枪口前会立即求出当前帧。起始帧已由 select_extra_motion 提交。
    if elapsed != 0 {
        r.resources.motions.seek_elapsed(elapsed, now)?;
        CurrentAnimationProc(&mut r.resources.motions, now)?;
    }
    body(r, fx, gun, pose, time)?;
    Ok(Some((pose, time)))
}

/// 15 和 64 以 25 为基础动作，只有 74 还需安装双枪极舞刃的附层。
pub(in crate::jobs::gunner) fn walk_motion(
    r: &mut CharacterRuntime,
    fx: &mut PlayerEffects,
    gun: &Gunner,
    hand: Option<bool>,
) -> Result<()> {
    change_pose(r, fx, gun, 25, hand)?;
    Ok(())
}

/// 709477…7094E1 用上一次实际开火时刻控制身体线条，未开火时透明。
pub(in crate::jobs) fn shot_alpha(fx: &mut PlayerEffects, gun: &Gunner, elapsed: Option<i32>) {
    body_alpha(fx, gun, elapsed.filter(|t| *t >= 0).map_or(0, |t| {
        GetUniformVelocity(255., 0., t, 130) as u8
    }));
}

impl Walk {
    /// 710A22 从武器子类加三取得弹数，时限由同次施放的等级列二给出。
    pub(super) fn enter(
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        fx: &mut PlayerEffects,
        gun: &Gunner,
        m: &mut SkillModifierChain,
    ) -> Result<Self> {
        start_walk(r, e, fx, gun, m, WALK)?;
        let s = &r.skills.skills[&WALK];
        let remaining = GetLevelData(s, 3 + i32::from(gun.ammo.kind), s.level, Some(m));
        let expires = GetLevelData(s, 2, s.level, Some(m));
        r.resources.play(if gun.female {
            "R_FG_MVSHOT"
        } else {
            "GN_MOVESHOT"
        });
        r.resources.play(if gun.ammo.kind == GunnerWeapon::Bowgun {
            "BOWGUN_DRAW3"
        } else {
            "GUN_DRAW3"
        });
        Ok(Self {
            remaining,
            expires,
            draw: None,
            next: 0,
            previous: None,
            hand: false,
            requested: false,
        })
    }

    /// 722ACE…722C01 Z 键转身，C 或再次使用技能 15 解除。最后一发仍要等发射间隔结束。
    pub(super) fn process(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        res: &mut CharacterResources,
        commands: CommonCommandMatches,
    ) -> Result<bool> {
        let age = ChargeTime::elapsed(res);
        if commands.skill {
            res.facing = GetOppositeDirection(GetDirection(res));
        }
        if commands.jump
            || input.match_skill(WALK)?.is_some()
            || age >= self.expires
            || self.remaining <= 0 && age >= self.next
        {
            return Ok(AddSetStatePacketActiveObject(
                queue,
                CharacterState::Standing,
                vec![],
                1,
                true,
            ));
        }
        self.requested = commands.attack && age >= self.next;
        Ok(self.requested)
    }

    /// 708873 对 1A 的空附加区分别保存发射和再次允许的时刻。仅当前武器的第七列提供额外修正。
    pub(super) fn trigger(
        &mut self,
        gun: &Gunner,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> bool {
        let res = &r.resources;
        let age = ChargeTime::elapsed(res);
        if self.remaining <= 0 || self.draw.is_some() || res.attributes.attack_speed <= 0 {
            return false;
        }
        let fire = age + gun.delay(r, m, 0);
        self.draw = Some(fire);
        self.next = fire
            + (gun.info.integers[7] * 1000 / res.attributes.attack_speed + gun.delay(r, m, 1))
                .max(0);
        self.remaining -= 1;
        true
    }

    /// 71DBB3 以预定发射时间控制 100 到 300 毫秒的左右手动作，709489 在 130 毫秒内淡出。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
        gun: &Gunner,
    ) -> Result<()> {
        let age = ChargeTime::elapsed(&r.resources);
        let elapsed = self.previous.map(|t| age - t);
        walk_motion(
            r,
            fx,
            gun,
            elapsed
                .filter(|t| (100..300).contains(t))
                .map(|_| self.hand),
        )?;
        shot_alpha(fx, gun, elapsed);
        if let Some(t) = self.draw.filter(|t| age >= *t) {
            self.draw = None;
            self.previous = Some(t);
            self.hand = !self.hand;
            fire_walk(r, world, fx, m, gun, self.hand, WALK)?;
        }
        Ok(())
    }
}

impl Rapid {
    /// 5C37C0 以本机通知和观察席收包共用一次事件函数，发射时刻不由玩家输入轮询速度决定。
    pub(in crate::jobs) fn flush_walk(
        &mut self,
        r: &CharacterRuntime,
        gun: &Gunner,
        m: &mut SkillModifierChain,
    ) {
        if let Some(w) = self.walk.as_mut()
            && std::mem::take(&mut w.requested)
            && w.trigger(gun, r, m)
        {
            self.notification = r.network_identity.map(|identity| SkillEffectPacket {
                identity,
                skill: WALK as u8,
                data: [],
            });
        }
    }
}

/// 6FE462…6FE50B、6FE5CA…6FE655 前进取当前帧，后退反向索引。原地动作没有迈步修正。
pub(super) fn step_frame(pose: usize, frame: usize, count: usize) -> Option<usize> {
    match pose {
        1 | 4 | 7 => Some(frame),
        2 | 5 | 8 => count.checked_sub(frame + 1),
        _ => None,
    }
}

/// 6FE455 在本次发射前读取当前动作。25 和 74 的九个姿势共用同一顺序。
pub(in crate::jobs) fn walk_frame(r: &CharacterRuntime, base: usize) -> Option<usize> {
    let (key, a) = GetCurrentAnimation(&r.resources.motions)?;
    step_frame(
        key.index.checked_sub(base)?,
        GetAnimationFrameIndex(a)?,
        GetAniFrameNumber(a),
    )
}

/// 6FE51D、6FE526 取 DD4CC8 / DD49C0 的逐帧 X、Z，Y 在两份原表中均为零。
fn frame_offsets(female: bool) -> &'static [[i32; 2]] {
    if female {
        &[[17, -3], [16, -2], [15, -2], [14, -3], [15, -2], [16, -2]]
    } else {
        &[[-1, -4], [1, -3], [2, -1], [0, -3], [-1, -4], [0, -3], [3, -2], [1, -3]]
    }
}

/// 6FE53F…6FE56A、6FE67B…6FE687 移动与持枪手的修正均在面向变换之前完成。
pub(in crate::jobs) fn walk_adjustment(female: bool, frame: Option<usize>, hand: bool) -> [i32; 3] {
    let [x, z] = frame.and_then(|i| frame_offsets(female).get(i)).copied().unwrap_or([0; 2]);
    let [dx, dz] = match (hand, female) {
        (false, _) => [0, 0],
        (true, true) => [-4, 16],
        (true, false) => [-5, -3],
    };
    [x + dx, 0, z + dz]
}

/// 71DD84、71E1DE 共用 6FE330。状态 27 先按枪型加 DD4978 / DD4C80，再叠加迈步和手的修正。
pub(super) fn walk_offset(
    gun: &Gunner,
    right: bool,
    hand: bool,
    frame: Option<usize>,
    flash: bool,
) -> [i32; 3] {
    let [x, y, z] = gun.offset(0, false, flash, true);
    let [wx, wz] = if gun.female {
        [[-41, -13], [-41, -16], [-45, -15], [-34, 2], [-41, -12]][gun.ammo.kind.index()]
    } else {
        [-10, -2]
    };
    let [dx, _, dz] = walk_adjustment(gun.female, frame, hand);
    let x = x + wx + dx;
    // 71E1F4…71E203 只调整 PTL 的纵深和高度，枪口光保留 71DD84 的结果。
    let shift = if flash { 0 } else if hand { 1 } else { -2 };
    [if right { x } else { -x }, y + shift, z + wz + dz + shift]
}

/// 发射时和 04 更新时的步态可以不同。只枚举该角色实际枪种、方向、手和帧表能产生的原点。
pub(in crate::jobs::gunner) fn permits_walk_offset(
    gun: &Gunner,
    right: bool,
    possible: impl Fn([i32; 3]) -> bool,
) -> bool {
    [false, true].into_iter().any(|hand| {
        std::iter::once(None).chain((0..frame_offsets(gun.female).len()).map(Some))
            .any(|frame| possible(walk_offset(gun, right, hand, frame, false)))
    })
}

/// 71DD38…71E2ED 枪口跟随角色，平射发射器只在控制端产生实际弹体。左右手对 Y 和 Z 同时偏移。
pub(in crate::jobs::gunner) fn fire_walk(
    r: &mut CharacterRuntime,
    world: &mut ObjectWorld,
    fx: &mut PlayerEffects,
    m: &mut SkillModifierChain,
    gun: &Gunner,
    hand: bool,
    skill: i32,
) -> Result<()> {
    let now = r.resources.now_ms;
    let right = GetDirection(&r.resources) == Direction::Right;
    let frame = walk_frame(r, 25);
    let offset = walk_offset(gun, right, hand, frame, true);
    let (path, mut animation) = if skill == DESPERADO {
        (
            gun.rapid.desperado.path.to_owned(),
            gun.rapid.desperado.start(now)?,
        )
    } else if gun.ammo.kind == GunnerWeapon::HandCannon {
        let (path, clip) = &gun.flashes[0];
        (path.clone(), CreateAnimation(clip.clone(), now)?)
    } else {
        let clip = &gun.rapid.shoot[(r.damage.random_value() % 2) as usize];
        (clip.path.to_owned(), clip.start(now)?)
    };
    animation.setSpeedRate(r.resources.animation_percent, now)?;
    ProcAnimation(&mut animation, now)?;
    fx.following.push(FollowingEffect {
        variation: [0, super::super::ammo::variation(r)],
        path,
        animation,
        mirrored: !right,
        offset,
    });
    if r.damage.random_value() % 2 == 0 {
        let clip = &gun.rapid.shadow[(r.damage.random_value() % 3) as usize];
        let mut animation = clip.start(now)?;
        ProcAnimation(&mut animation, now)?;
        let moving = r
            .movement
            .directions
            .iter()
            .any(|&d| d != Direction::Stopped);
        fx.following.push(FollowingEffect {
            variation: [0; 2],
            path: clip.path.into(),
            animation,
            mirrored: !right,
            offset: if gun.female {
                [if moving { -9 } else { -26 }, 0, 84]
            } else {
                [-8, 0, 98]
            },
        });
    }
    gun.revolver_flash(r, fx, 0, offset)?;
    let pos = r.position();
    discharge(
        gun,
        fx,
        world,
        r,
        std::array::from_fn(|i| pos[i] + offset[i]),
        None,
    )?;
    r.resources.play(if skill == DESPERADO {
        "R_SG_GUN_SHOT"
    } else {
        &gun.info.strings[3]
    });
    let delta = walk_offset(gun, right, hand, frame, false);
    let pos = r.position();
    emit(
        r,
        world,
        m,
        gun,
        std::array::from_fn(|i| pos[i] + delta[i]),
        skill,
    )
}
