//! 67AF12、67BF50、67B020。附着弹和爆炸为两个独立的网络物件。
use crate::global::attack::GetCenterZPos;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower, GetSkill};
use super::*;
use crate::{
    character::runtime::CharacterRuntime,
    skill::{CNRDSkill, SkillModifierChain},
};
use dnf_protocol::peer::StationaryObjectPacket;

pub(crate) struct SteyrClips {
    trail: EffectClip,
    embedded: EffectClip,
    hit: EffectClip,
    blast: Arc<ObjectDefinition>,
}
impl SteyrClips {
    /// 67AF5B、67C15F 的命中特效单独计时；67B3D8…67B40E 按角色选择爆炸 OBJ。
    pub(crate) fn load(a: &Archive, female: bool) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            trail: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/subweaponbulletsteyreffect.ani",
            )?,
            embedded: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/subweaponbulletsteyrhit.ani",
            )?,
            hit: EffectClip::load(
                a,
                "character/gunner/effect/animation/hiteffect/steyrhit.ani",
            )?,
            blast: Arc::new(ObjectDefinition::load(
                a,
                if female { 22262 } else { 22218 },
            )?),
        }))
    }
}

pub(super) struct Steyr {
    clips: Arc<SteyrClips>,
    level: i32,
    delay: i32,
    interval: i32,
    remaining: i32,
    bound: Option<Embedded>,
}
struct Embedded {
    target: Identity,
    position: [i32; 3],
    height: i32,
    offset: crate::physics::RelativePosition,
    due: i32,
}
struct Blast {
    definition: Arc<ObjectDefinition>,
    p: StationaryObjectPacket<0>,
    bytes: Vec<u8>,
}

impl PassiveObject {
    /// 67AF96 对 S5、S6 建立定时器，S4 是接触后的首次延迟。
    pub(crate) fn start_steyr(
        &mut self,
        clips: Arc<SteyrClips>,
        s: &CNRDSkill,
        m: &mut SkillModifierChain,
        now: i32,
    ) -> Result<()> {
        let [delay, interval, remaining] = [4, 5, 6].map(|i| GetIntData(s, i, Some(m)));
        ensure!(
            delay >= 0 && interval >= 0 && remaining > 0,
            "invalid Steyr timer"
        );
        self.attached.push(AttachedAnimation {
            path: clips.trail.path.into(),
            clock: clips.trail.start(now)?,
            offset: [0; 2],
            layer: 1,
            scale: 1.,
            ground: false,
        });
        self.sub_weapon = Some(Box::new(heavy::Bullet::Steyr(Steyr {
            level: s.level,
            clips,
            delay,
            interval,
            remaining,
            bound: None,
        })));
        Ok(())
    }

    /// 67BFA4…67C1E9 先处理首个活动受体，再走公共 STUCK 分支。停止原直线运动和普通判交。
    pub(crate) fn launcher_contact(
        &mut self,
        target: Identity,
        position: [i32; 3],
        height: i32,
        contact: crate::collision::CollisionBox,
        now: i32,
    ) -> Result<()> {
        if self.cannon_contact() {
            return Ok(());
        }
        let Some(heavy::Bullet::Steyr(b)) = self.sub_weapon.as_deref_mut() else {
            return Ok(());
        };
        if b.bound.is_some() {
            return Ok(());
        }
        let clips = b.clips.clone();
        let mut offset = || (self.random.next_value() % 6) as i32 - 3;
        let point = [
            position[0] + offset(),
            position[1] + 1,
            GetCenterZPos(&contact) + offset(),
        ];
        b.bound = Some(Embedded {
            target,
            position,
            height,
            // 67C10C → 521B70 把初次接触的落点绑定到受体，随后不再重抽落点。
            offset: crate::global::motion::moveWithParent(point, position),
            due: now.wrapping_add(b.delay),
        });
        if b.remaining <= 1 {
            self.attached.clear();
        }
        // 首个 13 仍可在本席已经到达原 PTL 终点时到达，之后由受体带动 ETC 动作。
        self.awaiting_removal = false;
        self.particle = None;
        self.motion.velocity = [0.; 3];
        self.setEnableAttackBox(false);
        self.motion.position = point.map(|v| v as f32);
        self.play_effect_motion(&clips.embedded, now)?;
        self.class_sound("DIFFUSION_GUN_CHARGE");
        self.contact_effects
            .push(clips.hit.CreateDrawOnlyObject(now, point, self.motion.right)?);
        Ok(())
    }

    /// 67B7FE 只在换成命中动作后查询计时。67B020 用发射时等级和引爆时的增幅及命中率。
    fn steyr_blast(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        now: i32,
        receive: bool,
    ) -> Result<Option<Blast>> {
        use crate::jobs::gunner::launcher::{accuracy, attack_rate, bonus};
        let Some(heavy::Bullet::Steyr(b)) = self.sub_weapon.as_deref_mut() else {
            return Ok(None);
        };
        let Some(t) = &mut b.bound else {
            return Ok(None);
        };
        if b.remaining <= 0 || self.dead {
            return Ok(None);
        }
        if let Some(target) = self.scene.iter().find(|c| c.network == Some(t.target)) {
            t.position = target.position;
        }
        self.motion.position = t.offset.resolve(t.position);
        // 观察席只跟随已绑定的受体，15 到达时才验算一次伤害和附加数据。
        if !receive && (self.remote || !IsMyControlObject(r) || now.wrapping_sub(t.due) < 0) {
            return Ok(None);
        }
        let mut s = GetSkill(&r.skills, crate::jobs::gunner::STEYR)
            .context("missing Steyr source")?
            .clone();
        s.level = b.level;
        let percent = GetAttackBonusRate(&s, 4, Some(m));
        let fixed = crate::skill::normalized_power(percent, GetPower(&s, 1, Some(m)))
            .context("invalid Steyr percent")?;
        let rate = attack_rate(r, m, 40);
        let diameter = u16::try_from(GetIntData(&s, 3, Some(m)))?;
        let [x, y, z] = t.position;
        let position = [
            x,
            y + 1,
            z - crate::numeric::truncate_i32(f64::from(-0.7_f32) * f64::from(t.height)),
        ];
        let mut bytes = Vec::with_capacity(36);
        bytes.extend(diameter.to_le_bytes());
        bytes.extend((bonus(rate, percent) as i16).to_le_bytes());
        bytes.push(dnf_pvf::active_status::NONE as u8);
        bytes.extend([0; 8]);
        bytes.extend((-accuracy(r)).to_le_bytes());
        bytes.push(1);
        bytes.extend(
            CNTemporaryHitData {
                target: t.target,
                contact: crate::collision::CollisionBox {
                    origin: position.map(|v| v as f32),
                    size: [0.; 3],
                },
                reaction: true,
            }
            .encode(),
        );
        let p = StationaryObjectPacket {
            index: b.clips.blast.index.try_into()?,
            parameter: crate::numeric::truncate_i32(f64::from(fixed) * rate),
            position: position.map(|v| v as i16),
            owner: r.network_identity,
            identity: [u16::MAX, 0],
            direction: self.motion.right.into(),
            data: [],
        };
        Ok(Some(Blast {
            definition: b.clips.blast.clone(),
            p,
            bytes,
        }))
    }
    /// 67B83A 最后一发之后由控制席注销原弹，远端仍等 17。
    fn finish_steyr(&mut self, now: i32) -> Result<()> {
        let Some(heavy::Bullet::Steyr(b)) = self.sub_weapon.as_deref_mut() else {
            return Ok(());
        };
        if let Some(t) = &mut b.bound {
            t.due = now.wrapping_add(b.interval);
        }
        b.remaining -= 1;
        let done = b.remaining == 0;
        self.class_sound("DIFFUSION_GUN_EX");
        if done && !self.remote {
            self.destroy()?;
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 脱手后仍按来源与受体推进。每次循环先取已有弹，避免同帧访问新插入的子物件。
    pub(crate) fn advance_steyr(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let mut blasts = Vec::new();
        for o in &mut self.instances {
            if o.definition.index != 22203 || o.dead {
                continue;
            }
            if let Some(blast) = o.steyr_blast(r, m, now, false)?
                && IsMyControlObject(r)
                && !o.remote
            {
                o.finish_steyr(now)?;
                blasts.push(blast);
            }
        }
        for b in blasts {
            if self.permits_creation(b.p.owner.map(Key::Character), b.definition.index) {
                crate::global::projectile::SendCreatePassiveObjectPacketPos(self, b.definition, b.p, b.bytes, now, true)?;
            }
        }
        Ok(())
    }

    /// 94500B 核对来源弹、受体、载荷与方向。位置用控制端快照，避免把观察端插值当作控制端坐标。
    pub(crate) fn receive_steyr(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<36>,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || self
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        for o in &mut self.instances {
            if o.definition.index != 22203 || !o.remote {
                continue;
            }
            let Some(mut b) = o.steyr_blast(r, m, now, true)? else {
                continue;
            };
            if p.index != b.p.index || p.parameter != b.p.parameter || p.direction != b.p.direction
            {
                continue;
            }
            for (slot, coord) in b.bytes[22..28].chunks_exact_mut(2).zip(p.position) {
                slot.copy_from_slice(&coord.to_le_bytes());
            }
            if b.bytes != p.data {
                continue;
            }
            o.finish_steyr(now)?;
            b.p.identity = p.identity;
            b.p.position = p.position;
            crate::global::projectile::SendCreatePassiveObjectPacketPos(self, b.definition, b.p, b.bytes, now, false)?;
            return Ok(true);
        }
        Ok(false)
    }
}
