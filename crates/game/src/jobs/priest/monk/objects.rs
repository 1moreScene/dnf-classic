//! 75BAD0、7649CD、75EEAD。破碎之锤跟随实际受体落地，圣拳锤击固定在出拳者前方。
use crate::jobs::constants::priest as skill_id;
use crate::global::animation::{GetCustomAni, SetfRotateAngle};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::{GetDirection, GetYPos, IsMyControlObject};
use crate::global::skill::{GetPower, GetSkill};
use super::*;
use crate::collision::CollisionBox;
use crate::passive_object::{AttachedAnimation, GraphicObject, GraphicReference, ObjectDefinition};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use std::sync::Arc;

const CHOPPING_HAMMER: u16 = 24006;
const DIVINE_CRUSH: u16 = 24024;

pub(super) struct Objects {
    visual: crate::random::SeededRandom,
    waves: [Arc<ObjectDefinition>; 2],
    back: EffectClip,
    weave: [EffectClip; 2],
    extra: EffectClip,
    pub(super) body_blow: EffectClip,
    roll_hit: EffectClip,
    pub(super) landing: crate::character::landing::Landing<()>,
    pub(super) crush_sent: bool,
}

/// 75F25C…75F2AA 按技能列选择基角，随机偏转后才写回单精度。
pub(super) fn corkscrew_rotation(i: i32, sample: u32) -> f32 {
    let base = if i == 1 {
        std::f64::consts::FRAC_PI_2
    } else {
        0.
    };
    (base + crate::global::math::ToRadian(f64::from(sample % 40) - 20.)) as f32
}

impl Objects {
    /// 75EB87、75F27F 使用 92B830(0) 的时钟种子，不推进 13 的命中种子。
    fn visual_sample(&mut self, now: i32) -> u32 {
        crate::random::next_time_random(None, &mut self.visual, &mut || now as u32)
    }

    /// 只加载注册表中确认的定点派生物及对应附层。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            visual: crate::random::SeededRandom {
                seed: crate::random::INITIAL_GLOBAL_RANDOM_SEED,
            },
            waves: [
                Arc::new(ObjectDefinition::load(a, u32::from(CHOPPING_HAMMER))?),
                Arc::new(ObjectDefinition::load(a, u32::from(DIVINE_CRUSH))?),
            ],
            back: EffectClip::load(
                a,
                "passiveobject/character/priest/animation/choppinghammersubback.ani",
            )?,
            weave: [
                EffectClip::load(a, "character/priest/effect/animation/ducking.ani")?,
                EffectClip::load(a, "character/priest/effect/animation/sway.ani")?,
            ],
            roll_hit: EffectClip::load(
                a,
                "character/priest/effect/animation/hurricaneroll/hit.ani",
            )?,
            body_blow: EffectClip::load(
                a,
                "character/priest/effect/animation/duckingbodyblow.ani",
            )?,
            extra: EffectClip::load(
                a,
                "character/priest/effect/animation/corkscrewmastery/hit.ani",
            )?,
            landing: Default::default(),
            crush_sent: false,
        })
    }
    /// 76ED0B 重开破碎之锤才清前一轮等待，换房撤掉两项技能的物件许可。
    pub(super) fn reset(&mut self) {
        self.landing = Default::default();
        self.crush_sent = false;
    }
    /// 76293B 和 762C05 各启动一个独立图形，主体换动作后不追随。
    pub(super) fn weave(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        id: i32,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        use crate::character::action_effects::Afterimage;
        // 7629F7、762CB6 对应 8803D0 中第 2 个颜色槽，880430 固定第 1 帧，不产生附加命中。
        let now = r.resources.now_ms;
        let motion = GetCustomAni(&r.resources.motions, id as usize).context("weave motion")?;
        fx.afterimages.push(Afterimage {
            motion,
            clock: r.resources.motions.snapshot_frame(motion, 1, now)?,
            mirrored: GetDirection(&r.resources) == Direction::Left,
            layers: vec![],
            position: r.position(),
            start: now,
            duration: 150,
            rgb_ms: 100,
            colors: [[255, 108, 0, 255]; 2],
        });
        w.effects.push(self.weave[(id - skill_id::DUCKING) as usize].CreateDrawOnlyObject(
            r.resources.now_ms,
            r.position(),
            GetDirection(&r.resources) == Direction::Right,
        )?);
        Ok(())
    }
    /// 5F9050 和 602F50 的构造参数为固定伤害，5F90B0 从 OBJ 的额外动作挂接后层。
    fn spawn(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        now: i32,
        local: bool,
    ) -> Result<()> {
        let hammer = p.index == CHOPPING_HAMMER;
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             self.waves[usize::from(!hammer)].clone(),
            p,
            vec![],
            now,
            local,
            |o, _| {
                let atk = o.attack.as_mut().context("missing shock wave attack")?;
                SetCurrentAttackPower(atk, o.level as f32);
                if hammer {
                    o.attached.push(AttachedAnimation {
                        offset: [0; 2],
                        scale: 1.,
                        ground: false,
                        path: "passiveobject/character/priest/animation/choppinghammersubback.ani"
                            .into(),
                        clock: self.back.start(now)?,
                        layer: 1,
                    });
                }
                Ok(())
            },
        )?;
        Ok(())
    }
    /// 角色与物件有独立的身份，15 仅由控制端请求发布。
    fn emit(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        id: i32,
        position: [i32; 3],
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let index = if id == skill_id::CHOPPING_HAMMER { CHOPPING_HAMMER } else { DIVINE_CRUSH };
        let parameter = GetPower(&r.skills.skills[&id], 1, Some(m));
        self.spawn(
            w,
            StationaryObjectPacket {
                identity: [0; 2],
                owner: r.network_identity,
                index,
                parameter,
                direction: ObjectDirection::Neutral,
                position: position.map(|v| v as i16),
                data: [],
            },
            r.resources.now_ms,
            true,
        )
    }
    /// 7649E1 在主体第 2 帧单次执行 +2CC，相对横向 52，Y、Z 偏移为零。
    pub(super) fn crush(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let [x, y, z] = r.position();
        self.emit(
            r,
            w,
            m,
            76,
            [
                x + if GetDirection(&r.resources) == Direction::Right {
                    52
                } else {
                    -52
                },
                y,
                z,
            ],
        )
    }
}

impl Monk {
    /// B105 在 +268 的同一接触内先更新直拳距离。STUCK 只跳过命中牵引，飓风与追击各自判断。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onAttack_Monk(
        &mut self, r: &mut CharacterRuntime, m: &mut SkillModifierChain, w: &mut ObjectWorld,
        shadow: Option<&mut apparition::Apparition>, target: [u16; 2], position: [i32; 3],
        bounds: CollisionBox, stuck: bool,
    ) -> Result<()> {
        self.sidewind_contact(r, m, position[0]);
        if !stuck {
            self.body_hit(r, target, position)?;
        }
        self.hurricane_roll_hit(r, w, target, position, bounds)?;
        if let Some(shadow) = shadow {
            self.pursuit(r, m, w, shadow, target, position, bounds)?;
        }
        Ok(())
    }

    /// 75EA69 仅登记破碎之锤的真实接触，已在首段弹起的对象须先离开此阶段。
    pub(in crate::jobs) fn contact_landing(
        &mut self,
        target: [u16; 2],
        landed: bool,
        height: i32,
        now: i32,
    ) {
        if self.skill == skill_id::CHOPPING_HAMMER {
            self.objects.landing.contact(target, landed, height, now);
        }
    }
    /// 75BB07 仅控制端在首个已登记受体满足共同着地判据时发射，远端独立等待 15。
    pub(in crate::jobs) fn landing(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        target: [u16; 2],
        position: [i32; 3],
        landed: bool,
        now: i32,
    ) -> Result<()> {
        if IsMyControlObject(r)
            && !r.hp.dead
            && self.objects.landing.check(target, landed, now).is_some()
        {
            self.objects
                .emit(r, w, m, 33, [position[0], position[1], 0])?;
        }
        Ok(())
    }
    /// 75EDAE 掌握实际命中对象后才设置 Y 轴位移，不制造抓取关系。
    pub(in crate::jobs) fn body_hit(
        &mut self,
        r: &CharacterRuntime,
        target: [u16; 2],
        position: [i32; 3],
    ) -> Result<()> {
        // 75EDAE…75EEAA 第一拳仅牵引 Y 较大者，第二拳仅牵引 Y 较小者，终点取命中时的世界坐标。
        if self.skill == skill_id::HEAVENLY_COMBINATION {
            let y = GetYPos(r);
            if self.hit == 0 && position[1] > y || self.hit == 1 && position[1] < y {
                crate::global::motion::AtrractionForce(
                    &mut self.contacts,
                    target,
                    [0, y],
                    [0, self.sd.int("hc y velocity")?],
                    r.resources.now_ms,
                );
            }
        }
        Ok(())
    }

    /// 75EAD0…75EC12。飓风拳第一阶段在交点绘制，受体决定纵深，随机左右；未排除 STUCK。
    pub(in crate::jobs) fn hurricane_roll_hit(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        target: [u16; 2],
        at: [i32; 3],
        bounds: CollisionBox,
    ) -> Result<()> {
        if self.skill == skill_id::HURRICANE_ROLL && self.phase == START {
            let right = self.objects.visual_sample(r.resources.now_ms) % 2 != 0;
            let mut pos = bounds.center();
            pos[1] = at[1];
            w.effects.push(self.objects.roll_hit.referenced(
                r.resources.now_ms,
                pos,
                right,
                Some(GraphicReference {
                    object: GraphicObject::Network(target),
                    before: false,
                }),
            )?);
        }
        Ok(())
    }

    /// 75EEAD..75F20E 从三组 S、L 读取追击资料，24025 与 24007 对应同一个 5F9B60。
    pub(in crate::jobs) fn pursuit(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        shadow: &mut apparition::Apparition,
        target: [u16; 2],
        at: [i32; 3],
        bounds: CollisionBox,
    ) -> Result<()> {
        let i = match self.skill {
            skill_id::DUCKING_STRAIGHT => 0,
            skill_id::DUCKING_UPPER => 1,
            skill_id::GORGEOUS_COMBINATION => 2,
            _ => return Ok(()),
        };
        let mut v = Values {
            skills: &r.skills,
            modifier: m,
        };
        if !v.learned(skill_id::CORKSCREW_MASTERY, i) {
            return Ok(());
        }
        let count = usize::try_from(v.data(skill_id::CORKSCREW_MASTERY, 3 + i))?;
        let pct = i16::try_from(v.value(skill_id::CORKSCREW_MASTERY, i) - 100)?;
        let delay = u16::try_from(v.data(skill_id::CORKSCREW_MASTERY, 6))?;
        let react = v.data(skill_id::CORKSCREW_MASTERY, 7) == 1;
        let mut pos = bounds.center();
        // 75F25C…75F3A6 的 AD8EB0 逐帧累加角度，俯冲翔拳额外转直角。
        let me = r.position();
        let reference = if me[1] < at[1] {
            Some(target)
        } else {
            r.network_identity
        };
        pos[1] = me[1].max(at[1]);
        let mut effect = self.objects.extra.referenced(
            r.resources.now_ms,
            pos,
            GetDirection(&r.resources) == Direction::Right,
            reference.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before: false,
            }),
        )?;
        let sample = self.objects.visual_sample(r.resources.now_ms);
        SetfRotateAngle(&mut effect.animation, corkscrew_rotation(i, sample));
        w.effects.push(effect);
        shadow.contact_extra(
            r,
            w,
            target,
            at,
            bounds,
            vec![(0, pct); count],
            delay,
            react,
        )
    }

    /// 94500B 先核验所有者和物件号，再检查参数及同次施放的单发约束。
    /// 无对应模板才返回 None，拒绝已识别的报文时返回 Some(false) 并终止派发。
    pub(in crate::jobs::priest) fn receive_object<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<Option<bool>> {
        let id = match p.index {
            CHOPPING_HAMMER => skill_id::CHOPPING_HAMMER,
            DIVINE_CRUSH => skill_id::DIVINE_CRUSH,
            _ => return Ok(None),
        };
        if N != 0
            || IsMyControlObject(r)
            || r.hp.dead
            || p.owner != r.network_identity
            || p.direction != ObjectDirection::Neutral
            || (if id == skill_id::CHOPPING_HAMMER {
                !self.objects.landing.pending(now)
            } else {
                self.skill != skill_id::DIVINE_CRUSH || self.objects.crush_sent
            })
            || !GetSkill(&r.skills, id)
                .is_some_and(|s| s.level > 0 && GetPower(s, 1, Some(m)) == p.parameter)
        {
            return Ok(Some(false));
        }
        self.objects.spawn(
            w,
            StationaryObjectPacket {
                owner: p.owner,
                identity: p.identity,
                index: p.index,
                parameter: p.parameter,
                position: p.position,
                direction: p.direction,
                data: [],
            },
            now,
            false,
        )?;
        if id == skill_id::CHOPPING_HAMMER {
            self.objects.landing = Default::default();
        } else {
            self.objects.crush_sent = true;
        }
        Ok(Some(true))
    }
}
