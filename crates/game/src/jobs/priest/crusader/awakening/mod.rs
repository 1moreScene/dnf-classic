//! 76AEB0、77425C 和 779CD0。角色持有信念光环，天启之珠从交付起由物件单独计时。

// 角色的准备、交付与天启之珠物件的五个阶段各自计时。
const PREPARE: i32 = 0;
const RELEASE: i32 = 1;

use dnf_pvf::equipment::change_status as stat;
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentAnimation, SetfRotateAngle};
use crate::global::effects::{EndDrawCastGauge, StartDrawCastGauge};
use crate::global::object::{GetCastSpeed, GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetCastTime, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
        movement::MovementDirection,
        runtime::CharacterRuntime,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::PlayerSkillInput,
        state::{CharacterState, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
        priest::{PriestState, blessing},
    },
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::{
    Archive,
    equipment::{ChangeStatus, ItemAura},
};
use std::sync::Arc;

mod visual;
pub(crate) use visual::Recipient;
#[cfg(test)]
#[path = "awakening_test.rs"]
mod tests;

use crate::jobs::constants::priest::APOCALYPSE as SKILL;
pub(in crate::jobs::priest) use crate::jobs::constants::priest::FAITH;
const FAITH_GROUP: i32 = 0x4a;
const MOTION: usize = 55;
pub(crate) const OBJECT: u16 = 24029;
const CAST1: &str = "character/priest/effect/animation/apocalypse/cast1.ani";
const CAST2: &str = "character/priest/effect/animation/apocalypse/cast2.ani";

/// 75C7E3 在两种地面状态开启，离手限制表不含 84。
pub(crate) fn availability(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    access.set_optional_skill_enabled(
        SKILL,
        matches!(s.state, CharacterState::Standing | CharacterState::Running),
    )
}

/// 76AF1A 和 76AFBC 共用职业 4 的状态 47。
pub(crate) fn state() -> CharacterState {
    CharacterState::for_job(PriestState::Apocalypse)
}

struct Faith {
    module: CNRDAuraModule,
    update: IntervalTimer,
    last_hp: i32,
}

const CATEGORIES: [usize; 4] = [3, 5, 4, 6];

/// 5DC080…5DC2F1 先按施法者 HP 比例在两端点之间插值，再按实际受益者登记等级折算。
fn faith_rows(
    endpoints: [f32; 8],
    hp: i32,
    max: i32,
    target: [u16; 2],
    scene: &AuraChanges,
    direct: bool,
) -> [ChangeStatus; 4] {
    std::array::from_fn(|i| {
        let raw = crate::random::interpolate_range(endpoints[i * 2], endpoints[i * 2 + 1], hp, max)
            as f32;
        let value = if direct {
            raw
        } else {
            (f64::from(raw) / scene.scaling(target, CATEGORIES[i])) as f32
        };
        crate::global::status::CreateChangeStatus(
            [
                stat::STRENGTH,
                stat::INTELLIGENCE,
                stat::VITALITY,
                stat::SPIRIT,
            ][i],
            false,
            value.round(),
        )
    })
}

#[derive(Default)]
pub(crate) struct Awakening {
    pub(crate) templates: Option<Arc<visual::Templates>>,
    faith: Option<Faith>,
    cast: Option<Cast>,
}
struct Cast {
    object: Arc<ObjectDefinition>,
    x: i32,
    effects: [EffectClip; 2],
    recovery: i32,
    expected: Option<StationaryObjectPacket<26>>,
}

impl Awakening {
    /// CHR 55 和 24029 只在技能首次进入表时读取，转职赠送 86 无需预载主动技能对象。
    pub(crate) fn load(
        slot: &mut Option<Box<Self>>,
        a: &Archive,
        r: &mut CharacterRuntime,
    ) -> Result<()> {
        if ![SKILL, FAITH]
            .into_iter()
            .any(|id| r.skills.skills.contains_key(&id))
        {
            return Ok(());
        }
        let this = slot.get_or_insert_with(Default::default);
        if this.templates.is_none() {
            this.templates = Some(Arc::new(visual::Templates::load(a)?));
        }
        if this.cast.is_none() && r.skills.skills.contains_key(&SKILL) {
            r.resources
                .motions
                .load_extra(a, MOTION, r.resources.now_ms)?;
            let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
            this.cast = Some(Cast {
                object: Arc::new(ObjectDefinition::load(a, OBJECT.into())?),
                x: sd.int("apcl x offset")?,
                effects: [EffectClip::load(a, CAST1)?, EffectClip::load(a, CAST2)?],
                recovery: 0,
                expected: None,
            });
        }
        Ok(())
    }

    /// 779E40 等级归零撤销旧模块，换房也要重新建立扫描时钟。
    pub(crate) fn reset(&mut self) {
        self.faith = None;
        if let Some(c) = &mut self.cast {
            c.expected = None;
        }
    }

    /// 5DC630 扫描和 HP 检测分用两个独立时钟。离开时只删除本来源，无需重新申请属性图标。
    pub(crate) fn advance_faith(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        scene: &mut AuraChanges,
    ) {
        let Some(s) =
            GetSkill(&r.skills, FAITH).filter(|s| s.level > 0 && !owner.excluded && !r.hp.dead)
        else {
            self.faith = None;
            return;
        };
        let Ok(max) = r.attributes.integer("[hp max]") else {
            self.faith = None;
            return;
        };
        let hp = r.hp.value;
        let radius = GetIntData(s, 0, Some(m)) / 2;
        let faith = self.faith.get_or_insert_with(|| Faith {
            module: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: crate::global::status::CreateChangeStatus(stat::STRENGTH, false, 0.),
                },
                None,
                None,
            ),
            update: IntervalTimer::new(500, -1, true, false),
            last_hp: hp,
        });
        faith.module.aura.radius = radius;
        let source = AuraSource {
            actor: owner.identity,
            object: None,
        };
        let scanned =
            faith
                .module
                .scan_field(now, 250, owner, actors, false, FAITH_GROUP, source, scene);
        let refresh = faith.update.isOnEvent(now) && hp != faith.last_hp;
        if !(scanned || refresh) {
            return;
        }
        if refresh {
            faith.last_hp = hp;
        }
        // 5DC5A0 和 5DC0E6 在场景 4 两端都不应用角色登记倍率。
        let direct = m.mode == 4;
        let ends = std::array::from_fn(|i| {
            GetLevelData(s, i as i32, s.level, Some(m)) as f32
                * if direct {
                    1.
                } else {
                    r.attributes.scaling(CATEGORIES[i / 2]) as f32
                }
        });
        for &target in &faith.module.members {
            let [a, b, c, d] = faith_rows(ends, hp, max, target, scene, direct);
            if scanned {
                let candidate = a.value;
                scene.maintain_changes(
                    source,
                    target,
                    FAITH_GROUP,
                    |old| candidate <= old,
                    |_| ([a.clone(), b.clone()], Some(c.clone()), Some(d.clone())),
                );
            }
            if refresh {
                scene.refresh_four(source, target, FAITH_GROUP, [a, b, c, d]);
            }
        }
    }

    /// 76AEB0…76AF1E 快捷键和指令都经过标准技能消耗与冷却，第一次请求只携带阶段零。
    pub(crate) fn process(
        &self,
        control: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if self.cast.is_none()
            || !basic::ground_skill_allowed(control)
            || control.state == CharacterState::NormalAttack
        {
            return Ok(false);
        }
        basic::request_skill(input, queue, SKILL, state(), &[PREPARE])
    }

    /// 76AF60…76AFBC 只有处在准备阶段的释放者才能交付。收件时先排除重播，避免清掉当前读条和待核对的 15h。
    pub(crate) fn accepts(&self, r: &CharacterRuntime, args: &[i32]) -> bool {
        self.cast.is_some()
            && !r.hp.dead
            && GetCastSpeed(&r.resources.attributes) > 0
            && GetSkillLevel(&r.skills, SKILL) > 0
            && match args {
                [PREPARE] => GetState(&r.action) != state(),
                [RELEASE] => GetState(&r.action) == state() && r.action.first_state_argument == Some(PREPARE),
                _ => false,
            }
    }

    /// 76C5C8 仅卸下这次施法的四层和读条。已发布的对象不会跟随施法者被打断、换装或移动。
    pub(crate) fn leave(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) {
        if GetState(&r.action) != state() {
            return;
        }
        fx.remove_state_layers(state());
        EndDrawCastGauge(r);
        if let Some(c) = &mut self.cast {
            c.expected = None;
        }
    }

    /// 77425C 区分准备和交付，后半段保留主体末帧，只在阶段切换时重新取施放速度与等级。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        entry: ActionEntryRequest,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let c = self.cast.as_mut().context("missing Apocalypse")?;
        let speed = GetCastSpeed(&r.resources.attributes);
        ensure!(
            speed > 0 && !r.hp.dead && GetSkillLevel(&r.skills, SKILL) > 0,
            "invalid Apocalypse owner"
        );
        let now = r.resources.now_ms;
        match entry.arguments.as_slice() {
            [PREPARE] if GetState(&r.action) != state() => {
                let duration = GetCastTime(&r.skills.skills[&SKILL], m);
                ensure!(duration > 0, "invalid Apocalypse time");
                basic::begin_extra(r, MOTION, None)?;
                CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
                basic::directions(r, [MovementDirection::Stopped; 2])?;
                let clip = GetCurrentAnimation(&r.resources.motions)
                    .context("missing Apocalypse motion")?
                    .1
                    .clip
                    .duration_ms();
                r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2],
                    [1000; 2],
                    [clip as f32 / duration as f32; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::finish_motion(r, entry)?;
                // 774317、774330…77433C 的第二参数为零，施法者在这里直接给出读条毫秒值。
                StartDrawCastGauge(r, duration.wrapping_mul(1000) / speed, false);
                c.expected = None;
                for (i, layer, angle) in
                    [(0, 2, 0), (1, 1, 0), (1, 1, 0x40060a92), (1, 1, 0x40860a92)]
                {
                    let clip = &c.effects[i];
                    let mut animation = clip.start(now)?;
                    animation.setSpeedRate(r.resources.animation_percent, now)?;
                    SetfRotateAngle(&mut animation, f32::from_bits(angle));
                    fx.push_state_layer(state(), EffectAnimation {
                        variation: None,
                        ground: false,
                        alpha: None,
                        layer,
                        path: clip.path.into(),
                        animation,
                        attached: true,
                        offset: [64, -111],
                        scale: 1.,
                    });
                }
            }
            [RELEASE] if GetState(&r.action) == state() && r.action.first_state_argument == Some(PREPARE) => {
                c.recovery =
                    GetIntData(&r.skills.skills[&SKILL], 0, Some(m)).wrapping_mul(1000) / speed;
                r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2],
                    [1000; 2],
                    [1.; 2],
                    &mut r.physics,
                    &mut r.resources,
                )?;
                basic::finish_motion(
                    r,
                    ActionEntryRequest {
                        reset_body_motion: false,
                        ..entry
                    },
                )?;
                let p = c.packet(r, m)?;
                if IsMyControlObject(r) {
                    c.create(r, w, now, p)?;
                } else {
                    c.expected = Some(p);
                }
            }
            _ => anyhow::bail!("invalid Apocalypse phase"),
        }
        r.action.current_attack_skill = SKILL;
        Ok(())
    }

    /// 76AF60…76B011 只有控制者在准备动画结束和收招时间到达时分别发出状态请求。
    pub(crate) fn advance(&mut self, r: &mut CharacterRuntime) {
        if GetState(&r.action) != state()
            || crate::global::state::GetPauseType(&r.movement) == PauseKind::Full
            || !IsMyControlObject(r)
        {
            return;
        }
        let Some(c) = &self.cast else { return };
        match r.action.first_state_argument {
            Some(PREPARE)
                if r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|s| s.finished) =>
            {
                AddSetStatePacketActiveObject(&mut r.queue, state(), vec![RELEASE], 0, true);
            }
            Some(RELEASE)
                if r.resources.GetStateTimer()
                    >= c.recovery =>
            {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
            _ => {}
        }
    }

    /// 94500B 仅接受本次释放阶段的一个 15h，发送席网络域、对象号冲突已由角色共同入口检查。
    pub(crate) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some(c) = &mut self.cast else {
            return Ok(false);
        };
        let Some(expected) = c.expected.as_ref() else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || GetState(&r.action) != state()
            || r.action.first_state_argument != Some(RELEASE)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.matches_creation(expected)
        {
            return Ok(false);
        }
        let mut valid = c.expected.take().unwrap();
        // 944F66…944FC0 的物件原点以 15h 为准。角色状态 47 的两段 05 都不携带施放者坐标。
        valid.identity = p.identity;
        valid.position = p.position;
        c.create(r, w, now, valid)?;
        Ok(true)
    }
}

impl Cast {
    /// 7745A5…7747E4 只在交付点采样技能和有效属性，11 个 WORD 后接末击 DWORD，基础攻击单独传递。
    fn packet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<StationaryObjectPacket<26>> {
        let s = &r.skills.skills[&SKILL];
        let mut data = [0; 26];
        for i in 0..11 {
            let v = if i < 5 {
                GetIntData(s, i + 1, Some(m))
            } else {
                let n = i - 5;
                let base = GetLevelData(s, n, s.level, Some(m));
                if n < 4 {
                    blessing::scale(r, base, 2 + n % 2, GetIntData(s, 6 + n, Some(m)))?
                } else {
                    base
                }
            };
            data[(2 * i) as usize..(2 * i + 2) as usize].copy_from_slice(&(v as u16).to_le_bytes());
        }
        data[22..].copy_from_slice(&GetPower(s, 7, Some(m)).to_le_bytes());
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [x, y, z] = r.position();
        Ok(StationaryObjectPacket {
            owner: r.network_identity,
            identity: [0; 2],
            index: OBJECT,
            parameter: GetPower(s, 6, Some(m)),
            direction: right.into(),
            position: [x + if right { self.x } else { -self.x }, y, z].map(|v| v as i16),
            data,
        })
    }

    /// 4FA3A0 两端复用同一 24029 初始化，观察端使用原网络号，控制端由场景分配。
    fn create(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        now: i32,
        p: StationaryObjectPacket<26>,
    ) -> Result<()> {
        let packet = StationaryObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: p.index,
            parameter: p.parameter,
            position: p.position,
            direction: p.direction,
            data: [],
        };
        let grade = w.effect_grade.unwrap_or_default();
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.object.clone(),
            packet,
            p.data.to_vec(),
            now,
            IsMyControlObject(r),
            |object, data| object.install_apocalypse(now, data, r, grade),
        )?;
        Ok(())
    }
}
