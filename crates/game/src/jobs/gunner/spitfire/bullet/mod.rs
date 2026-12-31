//! 6771E0、677380、678B48 的属性弹、限时附层和主动技能之外的普通射击修正。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::gunner as skill_id;
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use super::*;
use dnf_pvf::particle::ParticleDocument;

/// 运动脚本本身只读。相同方向和倍率共享换算后的端点，每一发仍有单独的坐标、寿命和碰撞。
struct Speed {
    source: Arc<ParticleDocument>,
    rate: i32,
    updated: Arc<ParticleDocument>,
}

impl Speed {
    /// 678BCF…678C19 只改六个有符号整数。倍率或 PTL 改变时才分配新表。
    fn scale(
        slot: &mut Option<Self>,
        source: &Arc<ParticleDocument>,
        rate: i32,
    ) -> Arc<ParticleDocument> {
        if let Some(v) = slot
            && v.rate == rate
            && Arc::ptr_eq(source, &v.source)
        {
            return v.updated.clone();
        }
        let mut updated = source.as_ref().clone();
        for axis in &mut updated.axes {
            axis.first = axis.first.map(|v| v.wrapping_mul(rate) / 1000);
        }
        let updated = Arc::new(updated);
        *slot = Some(Self {
            rate,
            source: source.clone(),
            updated: updated.clone(),
        });
        updated
    }
}

/// 火、水两种独立的弹体和命中子对象共用同一武器分表。
pub(super) fn elements(a: &Archive, kind: GunnerWeapon) -> Result<[Element; 2]> {
    Ok([
        Element::load(
            a,
            kind,
            skill_id::FLAME_BULLET,
            0,
            22213,
            [
                "character/gunner/effect/animation/bullet/flamepistol.ani",
                "character/gunner/effect/animation/bullet/flamemusket.ani",
                "character/gunner/effect/animation/bullet/flamebowgun.ani",
                "character/gunner/effect/animation/hiteffect/flamebowgun.ani",
            ],
        )?,
        Element::load(
            a,
            kind,
            skill_id::FREEZE_BULLET,
            1,
            42003,
            [
                "character/gunner/effect/animation/bullet/freezepistol.ani",
                "character/gunner/effect/animation/bullet/freezemusket.ani",
                "character/gunner/effect/animation/bullet/freezebowgun.ani",
                "character/gunner/effect/animation/hiteffect/freezebowgun.ani",
            ],
        )?,
    ])
}

pub(super) struct Boosts {
    delay: EffectClip,
    piercing: EffectClip,
    trail: Arc<EffectClip>,
    advanced: EffectClip,
    speed: std::cell::RefCell<[Option<Speed>; 3]>,
}

impl Boosts {
    /// 动画模板归枪械持有，计时器、偏移与余弹均按实例保存。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            delay: EffectClip::load(
                a,
                "character/gunner/effect/animation/shooteffect/improvehitdelay.ani",
            )?,
            trail: Arc::new(EffectClip::load(
                a,
                "character/gunner/effect/animation/shooteffect/improvepiercing.ani",
            )?),
            piercing: EffectClip::load(
                a,
                "character/gunner/effect/animation/shooteffect/improvepiercingloop.ani",
            )?,
            speed: Default::default(),
            advanced: EffectClip::load(
                a,
                "character/gunner/effect/animation/bullet/advancedbullet.ani",
            )?,
        })
    }
}

impl AmmoResources {
    /// AD8030 修改图片锚点，不平移命中框。每枪重启动画实例，保留原层序。
    fn attach(
        o: &mut PassiveObject,
        clip: &EffectClip,
        now: i32,
        layer: i32,
        x: i32,
    ) -> Result<()> {
        let mut clock = clip.start(now)?;
        clock.image_position_offset[0] = x;
        o.attached.push(AttachedAnimation {
            offset: [0; 2],
            scale: 1.,
            ground: false,
            path: clip.path.into(),
            clock,
            layer,
        });
        Ok(())
    }

    /// 678B48 仅给普通射击和快速拔枪的 PTL 三轴各两个端点乘千分比，发射器模板及寿命不变。
    pub(in crate::jobs::gunner) fn advanced(
        &self,
        o: &mut PassiveObject,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        skill: Option<i32>,
        mode: usize,
    ) -> Result<()> {
        if !matches!(skill, None | Some(skill_id::FAST_SHOOT)) {
            return Ok(());
        }
        let Some(s) = GetSkill(&r.skills, crate::jobs::gunner::ADVANCED).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let Some(particle) = o.particle.as_mut() else {
            return Ok(());
        };
        let rate = 1000i32.wrapping_add(GetLevelData(s, 0, s.level, Some(modifier)));
        *particle = Speed::scale(&mut self.boosts.speed.borrow_mut()[mode], particle, rate);
        if self.kind != GunnerWeapon::HandCannon {
            Self::attach(
                o,
                &self.boosts.advanced,
                r.resources.now_ms,
                2,
                [15, 15, 16, 0, -19][self.kind.index()],
            )?;
        }
        Ok(())
    }

    /// 679915、677C40 独立查询穿甲弹和硬直弹。普通贯穿抽样和受体的硬直结算均留给公共命中链。
    fn enhance(
        &self,
        o: &mut PassiveObject,
        r: &CharacterRuntime,
        skill: Option<i32>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let visible =
            self.kind != GunnerWeapon::HandCannon && !has_fixed_piercing(skill);
        if let Some([value, _]) = r.common_skills.parameters(skill_id::IMPROVE_HIT_DELAY) {
            if let Some(attack) = &mut o.attack {
                let rate = (f64::from(GetAttackInfoHitDelayRateDamager(attack))
                    * f64::from((1. + f64::from(value) * f64::from(0.01_f32)) as f32))
                    as f32;
                SetAttackInfoHitDelayRateDamager(attack, rate);
            }
            if visible {
                Self::attach(
                    o,
                    &self.boosts.delay,
                    now,
                    2,
                    [0, 0, 0, 0, -16][self.kind.index()],
                )?;
            }
        }
        if let Some([value, _]) = r.common_skills.parameters(skill_id::IMPROVE_PIERCING) {
            o.add_piercing_power(value);
            o.install_piercing_trail(self.boosts.trail.clone());
            if visible {
                Self::attach(
                    o,
                    &self.boosts.piercing,
                    now,
                    2,
                    [15, 15, 16, 0, 3][self.kind.index()],
                )?;
            }
        }
        Ok(())
    }

    /// 679AA9 每个已分配对象只扣一次。末发先扣减再查 6FD910，未取得的附加伤害保持构造初值。
    pub fn install(
        &self,
        o: &mut PassiveObject,
        r: &mut CharacterRuntime,
        skill: Option<i32>,
        mode: usize,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if o.elemental_bullet() {
            return Ok(());
        }
        if mode == 2
            && let Some([bonus, _]) = r.common_skills.parameters(AIR)
            && let Some(attack) = &mut o.attack
        {
            basic::multiply_skill_damage(attack, bonus);
        }
        let now = r.resources.now_ms;
        let visible = !has_fixed_piercing(skill);
        let element = loaded(r).and_then(|id| self.elements.iter().find(|e| e.id == id));
        let Some(element) = element.filter(|e| r.common_skills.consume(e.id, now).is_some()) else {
            if let Some(clip) = &self.normal_arrow {
                o.install_arrow(clip.clone(), !visible);
            }
            return self.enhance(o, r, skill);
        };
        if let Some(clip) = &element.arrow {
            o.install_arrow(clip.clone(), !visible);
        }
        let data = r.common_skills.bullet_data;
        let bonus = r.common_skills.parameters(element.id);
        if let Some(attack) = &mut o.attack {
            attack.elemental_properties.remove(&4);
            attack.elemental_properties.insert(element.property);
            // 677DE2 遍历三个空槽。677F8E 的时长写到首槽，不随类型的槽偏移。
            if element.id == skill_id::FREEZE_BULLET
                && let Some(slot) = attack.first_empty_status()
            {
                slot.status = ActiveStatus::Freeze as i32;
                if bonus.is_some() {
                    slot.level = data[0];
                    slot.probability = data[1] as f32 * 0.1;
                    attack.active_status[0].duration = data[2];
                }
            }
        }
        // 6781BD 读取受援者这一发的 S2。该值乘以 679AC4 实际扣除的发数，普通投射物只扣一发。
        let limit = if element.id == skill_id::FLAME_BULLET {
            GetIntData(&r.skills.skills[&skill_id::FLAME_BULLET], 2, Some(modifier))
        } else {
            0
        };
        o.install_elemental_bullet(
            bonus.unwrap_or_default(),
            element.child.clone(),
            limit,
            visible,
        );
        if visible && let Some(clip) = &element.bullet {
            Self::attach(o, clip, now, 1, 0)?;
            if element.id == SILVER
                && let Some(trails) = &self.trails
            {
                crate::global::particle::AddParticleObject(MotionEmitter::new(&trails[mode], o.position(), 1., now), &mut o.motion_emitters);
            }
        }
        self.enhance(o, r, skill)
    }
}
