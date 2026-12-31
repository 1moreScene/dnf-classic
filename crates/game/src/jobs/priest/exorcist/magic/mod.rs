//! CNPriest 75CCD0、766022、7678DB、76A8F8、778303。角色施法与定点对象共用有效等级。
use dnf_pvf::equipment::change_status as stat;
const CUT_CHARGE: i32 = 0;
const CUT_SLASH: i32 = 1;

const DRAGON_RISE: i32 = 0;
const DRAGON_CAST: i32 = 1;
const DRAGON_FINISH: i32 = 2;

use crate::jobs::constants::priest as skill_id;
use crate::global::animation::{
    GetAnimationFrameIndex, GetCurrentAnimation, GetCurrentFrameIndex, GetFrameStartTime,
    IsEnd, ProcAnimation, Rewind, SetfRotateAngle,
};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower, setAttackInfoType};
use crate::global::input::IsEnterCommand;
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::object::{GetState, IsMyControlObject, getJob};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::PriestState as State;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::{CommonActionControl, CommonCommandMatches},
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        recovery::RecoveryVisual,
        repeat_input::RepeatInput,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        state::{CastingPhase, CharacterState, JumpMode, JumpPhase, PauseKind},
    },
    jobs::{
        basic,
        common::{CommonSkills, ICON_SOUND},
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{
        EffectClip, ObjectWorld,
        exorcist_magic::{Dragons, MagicObjects},
    },
};
use anyhow::{Context, Result};
use dnf_pvf::Archive;
use std::collections::BTreeSet;

use crate::jobs::constants::priest::HOT;
use crate::jobs::constants::priest::COLD;

/// 两种脉轮共用状态十四和结束入口，其他职业的同号增益不进入此分支。
pub(in crate::jobs) fn is_chakra(id: i32) -> bool {
    matches!(id, HOT | COLD)
}
use crate::jobs::constants::priest::BLUE;
pub(crate) use crate::jobs::constants::priest::CUT;
pub(super) use crate::jobs::constants::priest::BIRDS;

macro_rules! ani {
    ($path:literal) => {
        concat!("character/priest/effect/animation/", $path, ".ani")
    };
}

// 77926D、7748AF、778373、773CB4。负层由公共绘制器置于角色背后。
const LAYERS: &[(&str, i32)] = &[
    (ani!("chakraofpassion/start"), 1),
    (ani!("chakraofcalmness/start"), 1),
    (ani!("cuttingdarkness/huda_charge_normal"), 1),
    (ani!("cuttingdarkness/huda_charge_dodge"), 2),
    (ani!("cuttingdarkness/huda_smash_normal"), 1),
    (ani!("cuttingdarkness/huda_smash_dodge"), 2),
    (ani!("cuttingdarkness/normalcut-dodge"), 3),
    (ani!("cuttingdarkness/stronglcut-normal"), 3),
    (ani!("cuttingdarkness/stronglcut-dodge"), 4),
    (ani!("cuttingdarkness/charge"), 3),
    (ani!("shikigami/cast1"), 1),
    (ani!("shikigami/cast2"), 2),
    (ani!("shikigami/start1"), 1),
    (ani!("shikigami/start2"), 2),
    (ani!("bluedragon/start1"), 3),
    (ani!("bluedragon/start2"), -1),
    (ani!("bluedragon/start3"), 2),
    (ani!("bluedragon/change1"), 1),
    (ani!("bluedragon/change2"), 2),
    (ani!("bluedragon/change3"), 3),
    (ani!("bluedragon/change4"), 4),
    (ani!("bluedragon/change5"), 5),
    (ani!("bluedragon/start4"), 1),
    (ani!("bluedragon/start5"), 2),
    (ani!("bluedragon/start6"), 3),
    (ani!("bluedragon/light"), 1),
    (ani!("bluedragon/light"), 1),
    (ani!("bluedragon/light"), 1),
    (ani!("bluedragon/light"), 1),
    (ani!("bluedragon/light"), 1),
    (ani!("bluedragon/light"), 1),
    (ani!("bluedragon/light"), 1),
];

struct Cut {
    start: Option<i32>,
    limit: i32,
    ready: bool,
    released: bool,
    emitted: bool,
}
struct Dragon {
    phase: i32,
    physical: bool,
    height: i32,
    spin: bool,
    roar: bool,
    flight: Dragons,
    lights: [[f32; 2]; 7],
}

pub(crate) struct ExorcistMagic {
    keys: ChargeInput,
    nirvana_keys: ChargeInput,
    birds: Option<(RepeatInput, i32)>,
    base: usize,
    attack: [u32; 2],
    cut: Option<Cut>,
    dragon: Option<Dragon>,
    pub(crate) objects: MagicObjects,
    recovery: [EffectClip; 2],
}

/// 75CE38..75D097。主附加拥有图标和存活顺序，元素附加随其互斥、驱散和到期。
pub(in crate::jobs) fn finish_chakra(
    r: &mut CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
    id: i32,
) -> Result<()> {
    let s = GetSkill(&r.skills, id).context("missing Chakra")?;
    let mut level = |c| GetLevelData(s, c, s.level, Some(&mut env.modifier));
    let duration = level(0);
    let row = |kind, value| crate::global::status::CreateChangeStatus(kind, false, value);
    let (icon, element, rows) = match id {
        HOT => (
            47,
            0,
            vec![
                row(stat::STRENGTH, level(1) as f32),
                row(stat::STUCK, -(level(2) as f32) * 0.1),
                row(stat::HIT_DELAY_RATE_DAMAGER, level(3) as f32 * 0.01),
            ],
        ),
        COLD => (
            46,
            1,
            vec![row(stat::INTELLIGENCE, level(1) as f32), row(stat::CAST_SPEED, level(2) as f32)],
        ),
        _ => anyhow::bail!("invalid Chakra skill"),
    };
    let now = r.resources.now_ms;
    let order = r
        .common_skills
        .personal_changes(0x2f, id, now, duration, rows, true)
        .order;
    r.enchant_chakra(element, duration, now, order);
    r.sync_weapon_effects();
    r.common_skills.show_timed_icon(id, icon, now, r.height)?;
    r.resources.play(ICON_SOUND);
    Ok(())
}

impl ExorcistMagic {
    /// 以 CHR 的额外动作和额外攻击两张表装配。切武器后底层仍按各武器 LAY 选择对应层。
    pub(crate) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        Casting::load_pair(a, r, 2)?;
        for i in 66..=71 {
            r.resources.motions.load_extra(a, i, now)?;
        }
        let mut attack = [0; 2];
        for (slot, index) in attack.iter_mut().zip([58, 59]) {
            *slot = r
                .resources
                .load_attack(a, AttackSelection::Extra(index))?
                .context("missing priest magic ATK")?;
        }
        let base = fx.animations.len();
        for &(path, layer) in LAYERS {
            let effect = EffectAnimation::cached(a, path, layer, now)?;
            fx.animations.push(effect);
        }
        Ok(Self {
            nirvana_keys: Default::default(),
            birds: None,
            keys: Default::default(),
            base,
            attack,
            cut: None,
            dragon: None,
            objects: MagicObjects::load(a)?,
            recovery: [
                RecoveryVisual::clip(a, true)?,
                RecoveryVisual::clip(a, false)?,
            ],
        })
    }

    /// 4A8C30 由本技能的缓存序号指定连续附层，时钟从本次实际进入的时刻启动。
    fn show(
        &self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        range: std::ops::Range<usize>,
    ) -> Result<()> {
        PlayerEffects::start(
            &mut fx.animations[self.base + range.start..self.base + range.end],
            r,
            1.,
            0,
            [0; 2],
        )
    }

    /// 状态 14 的主体、读条和取消由共用施法入口管理。
    pub(in crate::jobs) fn start_chakra(
        &self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        id: i32,
    ) -> Result<()> {
        let i = usize::from(id == COLD);
        self.show(r, fx, i..i + 1)?;
        r.resources.play(["PR_CHA_HOT", "PR_CHA_COLD"][i]);
        Ok(())
    }

    /// FE8650、FE8698、7678DB、76A915。脉轮缺失时在扣费之前拒绝发动觉醒。
    pub(crate) fn process(
        &mut self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
        common: &CommonSkills,
        cmd: CommonCommandMatches,
        now: i32,
    ) -> Result<bool> {
        if c.state == CharacterState::Casting
            && let Some((repeat, _)) = &mut self.birds
        {
            if cmd.jump {
                return Ok(AddSetStatePacketActiveObject(
                    q,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                ));
            }
            if cmd.attack || input.match_skill(BIRDS)?.is_some() {
                repeat.press(now);
            }
            return Ok(false);
        }
        if !basic::ground_skill_allowed(c) || c.state == CharacterState::NormalAttack {
            return Ok(false);
        }
        for id in [HOT, COLD] {
            if basic::request_skill(input, q, id, CharacterState::Buff, &[id])? {
                return Ok(true);
            }
        }
        if self.keys.matched(input, CUT)? {
            return basic::request_matched_skill(
                input,
                q,
                CUT,
                CharacterState::for_job(State::CuttingDarkness),
                &[CUT_CHARGE],
            );
        }
        if input.match_skill(BLUE)?.is_some() {
            let physical = common.active(HOT);
            if !physical && !common.active(COLD) {
                input.environment.outputs.push(
                    crate::character::player_skill_environment::PlayerSkillOutput::SummonNotice(
                        0x2b02,
                    ),
                );
                return Ok(false);
            }
            return basic::request_matched_skill(
                input,
                q,
                BLUE,
                CharacterState::for_job(State::BlueDragon),
                &[DRAGON_RISE, i32::from(!physical)],
            );
        }
        Ok(false)
    }

    /// 77480D、773B90。重置两轴，烈焰分支随攻速，寒冰分支按 S5 修正施放速度。
    fn motion(
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        id: i32,
        index: usize,
        attack: Option<u32>,
        rate: i32,
        factor: f32,
    ) -> Result<()> {
        basic::begin_extra(r, index, attack)?;
        r.action.current_attack_skill = id;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        r.movement.SetStaticSpeedInfo(
            [rate; 2],
            [1000; 2],
            [factor; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::finish_motion(r, entry)
    }

    /// 767A47 每次蓄力只提交一次松手。先核对 05h，避免重复包先拆掉本次出剑的附层。
    pub(super) fn accepts_cut(&self, same: bool, args: &[i32]) -> bool {
        match args {
            [CUT_CHARGE] => !same,
            [CUT_SLASH, elapsed] => same && *elapsed >= 0 && self.cut.as_ref().is_some_and(|c| !c.released),
            _ => false,
        }
    }

    /// 774B51 的出手向量第二项是蓄力时间。观察席使用同一插值，不能重新读取本地按键。
    fn enter_cut(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, CUT)
            .filter(|s| s.level > 0)
            .context("unlearned CuttingDarkness")?;
        match entry.arguments.as_slice() {
            [CUT_CHARGE] => {
                let limit = GetIntData(s, 0, Some(&mut env.modifier));
                ChargeTime::fixed(limit)?;
                self.cut = Some(Cut {
                    start: None,
                    limit,
                    ready: false,
                    released: false,
                    emitted: false,
                });
                Self::motion(r, entry, CUT, 69, None, 4, 1.)?;
                self.show(r, fx, 2..4)
            }
            &[CUT_SLASH, elapsed] if elapsed >= 0 && GetState(&r.action) == entry.state => {
                let c = self
                    .cut
                    .as_mut()
                    .filter(|c| !c.released)
                    .context("missing charge")?;
                let (percent, full) = ChargeTime::fixed(c.limit)?.resolve(
                    elapsed,
                    GetAttackBonusRate(s, 0, Some(&mut env.modifier)),
                    GetAttackBonusRate(s, 1, Some(&mut env.modifier)),
                )?;
                c.ready = full;
                c.released = true;
                if full {
                    self.objects.expect(r, env, CUT, None)?;
                }
                Self::motion(
                    r,
                    entry,
                    CUT,
                    70 + usize::from(full),
                    Some(self.attack[1]),
                    4,
                    1.,
                )?;
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    percent.wrapping_sub(100),
                );
                self.show(r, fx, 4..6)?;
                self.show(r, fx, if full { 7..9 } else { 6..7 })?;
                r.resources.play(if full { "PR_4ATK0" } else { "PR_3ATK" });
                Ok(())
            }
            _ => anyhow::bail!("invalid CuttingDarkness stage"),
        }
    }

    /// 773B3D、773F38。后续两段仅传阶段号，起手时保存的分支不会因脉轮在空中到期而改变。
    fn enter_dragon(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, BLUE)
            .filter(|s| s.level > 0)
            .context("unlearned BlueDragon")?;
        let phase = match entry.arguments.as_slice() {
            &[DRAGON_RISE, kind @ (0 | 1)] => {
                self.dragon = Some(Dragon {
                    phase: DRAGON_RISE,
                    physical: kind == 0,
                    height: GetIntData(s, 0, Some(&mut env.modifier)),
                    spin: false,
                    roar: false,
                    flight: Default::default(),
                    lights: std::array::from_fn(|_| {
                        let angle = (r.damage.random_value() % 360) as f32;
                        let shift = GetUniformVelocity(
                            -10.,
                            10.,
                            (r.damage.random_value() % 100) as i32,
                            99);
                        [crate::global::math::ToRadian(angle), crate::global::math::ToRadian(angle + shift as f32)]
                    }),
                });
                DRAGON_RISE
            }
            &[p @ DRAGON_CAST..=DRAGON_FINISH]
                if entry.state == GetState(&r.action)
                    && self.dragon.as_ref().is_some_and(|v| v.phase + 1 == p) =>
            {
                p
            }
            _ => anyhow::bail!("invalid BlueDragon stage"),
        };
        let d = self.dragon.as_mut().unwrap();
        d.phase = phase;
        let (rate, factor) = if d.physical {
            (3, 1.)
        } else {
            (4, GetIntData(s, 5, Some(&mut env.modifier)) as f32 * 0.01)
        };
        let damage = GetPower(s, 0, Some(&mut env.modifier));
        Self::motion(
            r,
            entry,
            BLUE,
            66 + phase as usize,
            (phase == DRAGON_RISE).then_some(self.attack[0]),
            rate,
            factor,
        )?;
        r.hit_pause_enabled = phase != DRAGON_RISE;
        if phase == DRAGON_RISE {
            SetCurrentAttackPower(&mut r.resources.motions.attack, damage as f32);
            setAttackInfoType(&mut r.resources.motions.attack, i32::from(!d.physical));
            // 773EF7 每道光的首帧延迟属于本次实例，不改共享剪辑。
            for layer in &mut fx.animations[self.base + 25..self.base + 32] {
                crate::global::animation::SetFrameDelayTime(&mut std::sync::Arc::make_mut(&mut layer.animation.clip).frames[0], (r.damage.random_value() % 200) as i32);
            }
            self.show(r, fx, 14..17)?;
        } else if phase == DRAGON_CAST {
            r.physics.axes[2].position = d.height as f32;
            let physical = d.physical;
            self.objects.expect(r, env, BLUE, Some(physical))?;
            self.show(r, fx, 17..22)?;
            if IsMyControlObject(r) {
                let [x, y, z] = r.position();
                fx.zoom(r.resources.now_ms, 1.4, 80, 3000, [x, y, z + 50], [true; 3]);
            }
        }
        Ok(())
    }

    /// 778303 至 7785E9 在施法准备期即创建式神。出手不再复制对象。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        cast: Option<Casting>,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<bool> {
        match entry.state.job::<State>() {
            Some(State::CuttingDarkness) => self.enter_cut(r, entry, env, fx)?,
            Some(State::BlueDragon) => self.enter_dragon(r, entry, env, fx)?,
            _ if cast.is_some_and(|c| c.skill == BIRDS) => {
                if cast.is_some_and(|c| c.phase == CastingPhase::Preparing) {
                    self.show(r, fx, 10..12)?;
                    let mut repeat = RepeatInput::default();
                    repeat.reset(r.resources.now_ms);
                    self.birds = Some((
                        repeat,
                        GetIntData(&r.skills.skills[&BIRDS], 0, Some(&mut env.modifier)),
                    ));
                    self.objects.expect(r, env, BIRDS, None)?;
                    self.objects.cast(r, env, w, BIRDS, None)?;
                    r.resources.play("PR_SCHUN");
                } else {
                    self.show(r, fx, 12..14)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 757050 在出手之后仍查询本次发动时登记的组合键。
    pub(crate) fn match_nirvana(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    ) -> Result<bool> {
        self.nirvana_keys.matched(input, skill_id::NIRVANA_KILL)
    }

    /// 破魔符的持有时间决定飞行距离，不借用另一个技能的蓄力上限。
    pub(crate) fn nirvana_hold(&self, r: &CharacterRuntime) -> Option<SkillHold> {
        (GetState(&r.action).job::<State>() == Some(State::ThrowTalisman))
            .then(|| SkillHold::active(0, 0))
    }

    /// 观察端在 46 的出手阶段登记 15 所需的有效技能参数。
    pub(crate) fn expect_nirvana(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
    ) -> Result<()> {
        self.objects.expect(r, env, skill_id::NIRVANA_KILL, None)
    }

    /// 765FD8 的控制端在破魔符出手帧传入具体技能等级。
    pub(crate) fn nirvana(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.objects.cast(r, env, w, skill_id::NIRVANA_KILL, None)
    }

    /// 766E05 以主体结束时刻为起点，满蓄后仍需松开发动键。
    pub(crate) fn hold(&self, r: &CharacterRuntime) -> Option<SkillHold> {
        let c = self.cut.as_ref()?;
        if c.released {
            return None;
        }
        let elapsed = c.start.map_or(0, |start| {
            ChargeTime::elapsed(&r.resources).wrapping_sub(start).max(0)
        });
        Some(SkillHold::active(elapsed, c.limit))
    }

    /// 766E25 在准备动作完成后才起算，满蓄时持续闪烁。767A8E 只有满蓄的第四层结束才放出剑气。
    fn advance_cut(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
        finished: bool,
    ) -> Result<()> {
        let Some(c) = self.cut.as_mut() else {
            return Ok(());
        };
        if !c.released {
            if !finished {
                return Ok(());
            }
            let now = ChargeTime::elapsed(&r.resources);
            if c.start.is_none() {
                c.start = Some(now);
                let layer = &mut fx.animations[self.base + 9];
                Rewind(&mut layer.animation, r.resources.now_ms)?;
                layer.animation.set_speed(100.)?;
                let speed = GetFrameStartTime(&layer.animation, 12) as f32 * 100. / c.limit as f32;
                layer.animation.set_speed(speed)?;
                ProcAnimation(&mut layer.animation, r.resources.now_ms)?;
                layer.attached = true;
                r.resources.play("JAM_GET_01");
            }
            let elapsed = now.wrapping_sub(c.start.unwrap()).max(0);
            if elapsed >= c.limit {
                if !c.ready {
                    r.resources.play("JAM_GET_02");
                    c.ready = true;
                }
                fx.motion_color = ChargeTime::pulse_color(elapsed - c.limit)?;
            }
            if IsMyControlObject(r) && !self.keys.isDownSkillLastKey(&env.bindings, held, &r.resources) {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    GetState(&r.action),
                    vec![CUT_SLASH, elapsed],
                    1,
                    true,
                );
            }
        } else {
            // 观察端仅在相同附层结束时保留当时的参数，创建仍须由控制席 15h 确认。
            if c.ready && !c.emitted && IsEnd(&fx.animations[self.base + 8].animation) {
                self.objects.cast(r, env, w, CUT, None)?;
                c.emitted = true;
            }
            if IsMyControlObject(r) && finished {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        }
        Ok(())
    }

    /// 7665EF 的浮升取第 21 至 22 帧的实际时间。76AA36 至 76ACB5 在空中第二段结束取方向。
    fn advance_dragon(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        frame: i32,
        finished: bool,
    ) -> Result<()> {
        let Some(d) = self.dragon.as_mut() else {
            return Ok(());
        };
        if d.phase == DRAGON_RISE {
            self.objects.fly(&mut d.flight, w, r, frame)?;
            if frame >= 21 {
                let body = GetCurrentAnimation(&r.resources.motions)
                    .context("missing BlueDragon motion")?
                    .1;
                let from = GetFrameStartTime(body, 21);
                let duration = GetFrameStartTime(body, 22) - from;
                let elapsed = body.frame_start_ms + body.frame_elapsed_ms() - from;
                r.physics.axes[2].position = if frame >= 22 {
                    d.height as f32
                } else {
                    GetAccel(0., d.height as f32, elapsed, duration, true) as f32
                };
            }
            if frame >= 22 && !d.spin {
                d.spin = true;
                let base = self.base + 22;
                PlayerEffects::start(&mut fx.animations[base..base + 1], r, 1., 0, [0; 2])?;
                PlayerEffects::start(
                    &mut fx.animations[base + 3..base + 10],
                    r,
                    1.,
                    0,
                    [-22, -120],
                )?;
            }
            if d.spin {
                for (layer, angles) in fx.animations[self.base + 25..self.base + 32]
                    .iter_mut()
                    .zip(&d.lights)
                {
                    if let Some(i @ 1..=2) = GetAnimationFrameIndex(&layer.animation) {
                        SetfRotateAngle(&mut layer.animation, angles[i - 1]);
                    }
                }
            }
            if d.spin && !d.roar && IsEnd(&fx.animations[self.base + 16].animation) {
                d.roar = true;
                PlayerEffects::start(
                    &mut fx.animations[self.base + 23..self.base + 25],
                    r,
                    1.,
                    0,
                    [0; 2],
                )?;
                r.resources.play("DRAGONSPEAR_SPIN");
            }
        } else {
            r.physics.axes[2].position = d.height as f32;
        }
        if IsMyControlObject(r) && finished {
            if d.phase == DRAGON_CAST {
                self.objects.cast(r, env, w, BLUE, Some(d.physical))?;
            }
            if d.phase < DRAGON_FINISH {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    GetState(&r.action),
                    vec![d.phase + 1],
                    0,
                    true,
                );
            } else {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Jump,
                    JumpPhase::Airborne.arguments(JumpMode::Normal, 50),
                    0,
                    true,
                );
            }
        }
        Ok(())
    }

    /// 76AD9E 判断跳跃取消和实际物件阶段。接收席不重新提交角色请求。
    pub(crate) fn update(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        held: &BTreeSet<i32>,
    ) -> Result<()> {
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        if IsMyControlObject(r) {
            let rate = if let Some((repeat, limit)) = &mut self.birds {
                let n = repeat.integer(r.resources.now_ms, 1000.);
                GetUniformVelocity(0., 100., n, limit.saturating_mul(1000)) as u8
            } else {
                0
            };
            self.objects.input(
                w,
                self.nirvana_keys.isDownSkillLastKey(&env.bindings, held, &r.resources),
                rate,
                r.resources.input_directions[1],
            );
        }
        let Some(m) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        match GetState(&r.action).job::<State>() {
            Some(State::CuttingDarkness) => self.advance_cut(r, env, fx, w, held, m.finished)?,
            Some(State::BlueDragon) => self.advance_dragon(r, env, fx, w, GetCurrentFrameIndex(&m), m.finished)?,
            _ if GetState(&r.action) == CharacterState::Casting
                && r.casting.is_some_and(|c| c.skill == BIRDS) =>
            {
                if IsMyControlObject(r)
                    && r.casting.is_some_and(|c| c.phase == CastingPhase::Casting)
                    && (IsEnterCommand(&r.checker.commands[r.bindings.jump])
                        || !self.objects.channeling(w))
                {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::Standing,
                        vec![],
                        0,
                        true,
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 缓存层每段重启。76C53B 恢复命中停顿；实际受击、霸体与无敌仍由角色 ANI 决定。
    pub(crate) fn exit(
        &mut self,
        r: &mut CharacterRuntime,
        next: CharacterState,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        for l in &mut fx.animations[self.base..self.base + LAYERS.len()] {
            l.attached = false;
        }
        if GetState(&r.action).job::<State>() == Some(State::CuttingDarkness) {
            fx.motion_color = None;
            if next != GetState(&r.action) {
                self.cut = None;
            }
        }
        if GetState(&r.action).job::<State>() == Some(State::BlueDragon) {
            if let Some(d) = &mut self.dragon {
                d.flight.clear(w);
            }
            r.hit_pause_enabled = true;
            if next != GetState(&r.action) {
                self.dragon = None;
            }
        }
        if next != GetState(&r.action) {
            self.objects.finish_action(next);
        }
        if GetState(&r.action) == CharacterState::Casting && next != CharacterState::Casting {
            self.birds = None;
            self.objects.end_channel(w);
        }
        Ok(())
    }

    /// 换房后不再接受旧房间的创建和续按；已生效的主附加由共用对象持有。
    pub(crate) fn reset(&mut self) {
        self.cut = None;
        self.dragon = None;
        self.keys = Default::default();
        self.nirvana_keys = Default::default();
        self.birds = None;
        self.objects.reset();
    }
}

impl PlayerCharacter {
    /// 94500B 分别核实技能阶段，再由原施放对象解释 15h 参数。位置使用控制席发送的值。
    pub fn receive_exorcist_magic(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let Some(magic) = self.priest_actions.exorcist.as_mut().map(|v| &mut v.magic) else {
            return Ok(false);
        };
        magic.objects.receive(
            &self.runtime,
            &mut self.skill_environment,
            &mut self.objects,
            body,
            seat,
            now,
        )
    }
}

impl PlayerCharacter {
    /// 6A7F7F、760BA2 的成佛击杀确认，受体按技能字段分派。
    pub const NIRVANA_KILL: u8 = skill_id::NIRVANA_KILL as u8;

    /// 击杀回调仍在原受体校验职业，驱魔只需本次施法者、技能修正和恢复图层。
    pub fn nirvana_kill(&mut self) -> Result<Option<dnf_protocol::peer::SkillEffectPacket<0>>> {
        if getJob(&self.skill_environment) != crate::jobs::constants::job::PRIEST || self.runtime.hp.dead {
            return Ok(None);
        }
        let Some(x) = &self.priest_actions.exorcist else {
            return Ok(None);
        };
        x.magic.nirvana_recovery(
            &mut self.runtime,
            &mut self.skill_environment.modifier,
            &mut self.effects.recovery,
        )
    }
}

impl ExorcistMagic {
    /// 760BA2…760CA8 按击杀时的实际技能读取 S2 和 L6、L7。先登记 HP、MP，再返回一次通知。
    fn nirvana_recovery(
        &self,
        r: &mut CharacterRuntime,
        modifier: &mut crate::skill::SkillModifierChain,
        recovery: &mut Vec<RecoveryVisual>,
    ) -> Result<Option<dnf_protocol::peer::SkillEffectPacket<0>>> {
        use crate::character::equipment_effects::Restore;
        let Some(skill) = GetSkill(&r.skills, i32::from(PlayerCharacter::NIRVANA_KILL)).filter(|s| s.level > 0) else {
            return Ok(None);
        };
        let now = r.resources.now_ms;
        let duration = GetIntData(skill, 2, Some(modifier));
        // 760BF8、760BFA 的两项一分别选择 5AEB64 的 Heal 及 5AEC8E 的场景修正。
        // 760C64 的一选择 5AFEAA 的 MpUp。两者只在正数恢复时登记各自的动画与第四帧事件。
        for (hp, col) in [(true, 6), (false, 7)] {
            let amount = GetLevelData(skill, col, skill.level, Some(modifier));
            r.damage
                .delayed
                .push(Restore::attached_recovery(hp, amount, duration, now));
            if amount > 0 {
                recovery.push(RecoveryVisual::from_clip(
                    &self.recovery[usize::from(!hp)],
                    hp,
                    r.height,
                    now,
                )?);
            }
        }
        Ok(r.network_identity
            .map(|identity| dnf_protocol::peer::SkillEffectPacket {
                identity,
                skill: PlayerCharacter::NIRVANA_KILL,
                data: [],
            }))
    }
}
