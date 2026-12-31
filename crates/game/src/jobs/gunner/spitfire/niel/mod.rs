//! 71858E…718851、71F8F3、7257A5…725A20 尼尔狙击。
use crate::global::attack::SetCustomDamageType;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    jobs::player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    passive_object::EffectClip,
    world::CNRDMap,
};
pub(in crate::jobs) const NIEL: i32 = 78;
const SCOPE: u16 = SpitfireObject::NielScope as u16;
const HIT: u16 = SpitfireObject::NielHit as u16;

pub(in crate::jobs) struct Sniping {
    def: Arc<ObjectDefinition>,
    hit: Arc<ObjectDefinition>,
    radio: [EffectClip; 4],
    origin: [i32; 2],
    pub(in crate::jobs) scope: Option<u32>,
    pub(in crate::jobs) focus: Option<[i32; 3]>,
    end: Option<i32>,
    limit: i32,
    female: bool,
    pub(super) fire: bool,
}

impl PlayerCharacter {
    /// 48F660、48F6C0 使用场景相机原点，宽屏额外像素不改动地图坐标。
    pub fn skill_camera_origin(&mut self, origin: [i32; 2]) {
        if let Some(t) = self.gunner.as_mut().and_then(super::super::Gunner::tactical_mut) {
            t.niel.origin = origin;
        }
    }
}

impl Sniping {
    /// 7185E5、71863E 预读两组无线电主附层。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            def: Arc::new(ObjectDefinition::load(a, SCOPE.into())?),
            hit: Arc::new(ObjectDefinition::load(a, HIT.into())?),
            radio: [
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/nielsniping/radioappear1.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/nielsniping/radioappear2.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/nielsniping/radiodisappear1.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/nielsniping/radiodisappear2.ani",
                )?,
            ],
            origin: [0; 2],
            focus: None,
            scope: None,
            end: None,
            limit: 0,
            female: false,
            fire: false,
        })
    }

    /// 7186EF、71F9E6 经 +104 写入横偏移 83、纵偏移 0，4A7010 按朝向决定横偏移的符号。
    fn radio(
        &self,
        fx: &mut PlayerEffects,
        now: i32,
        first: usize,
        duration: i32,
        quality: usize,
    ) -> Result<()> {
        self.remove(fx);
        let main = self.radio[first].start(now)?;
        let speed = main.clip.duration_ms() as f32 * 100. / duration as f32;
        for (index, clip) in self.radio[first..first + 1 + usize::from(quality > 1)]
            .iter()
            .enumerate()
        {
            let mut animation = clip.start(now)?;
            animation.setSpeedRate(speed, now)?;
            // 7186DE…7186E6 的第七参数仅让出现光播完卸下，无线电主体留到收招换层。
            animation.detach_on_finish = first != 0 || index == 1;
            fx.animations.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer: index as i32 - 2,
                path: clip.path.into(),
                animation,
                attached: true,
                offset: [83, 0],
                scale: 1.,
            });
        }
        Ok(())
    }

    /// 删除本次施放的两层，不影响其他技能的持续特效。
    fn remove(&self, fx: &mut PlayerEffects) {
        fx.animations
            .retain(|a| !self.radio.iter().any(|c| c.path == a.path));
    }

    /// 718770…718851 创建参数是最大射击数。仅 S6 与 S7 转为半径。
    fn scope_packet(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Creation {
        let s = &r.skills.skills[&NIEL];
        let mut data = Vec::with_capacity(10);
        for i in [2, 4, 5, 6, 7] {
            let v = GetIntData(s, i, Some(m));
            data.extend(((if i >= 6 { v / 2 } else { v }) as u16).to_le_bytes());
        }
        let [x, y] = self.origin;
        Creation::new(
            r,
            SCOPE,
            GetIntData(s, 1, Some(m)),
            [x + 320, y + 150, 0],
            ObjectDirection::Right,
            data,
        )
    }

    /// 6FFB30 每次真正射击重新查询技能值，不复用创建准星的伤害快照。
    fn hit_packet(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        point: [i32; 3],
        dir: ObjectDirection,
    ) -> Creation {
        let s = &r.skills.skills[&NIEL];
        let mut data = Vec::with_capacity(10);
        write_stun(&mut data, s, m, 1);
        Creation::new(r, HIT, GetPower(s, 0, Some(m)), point, dir, data)
    }

    /// 72582E…7258B8 起手按 S8，出手时长 -1，收枪时间另行读取。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        female: bool,
        quality: usize,
    ) -> Result<Option<Creation>> {
        let s = GetSkill(&r.skills, NIEL)
            .filter(|s| s.level > 0)
            .context("unlearned Niel")?;
        if entry.arguments.first() == Some(&0) {
            ensure!(
                entry.arguments == [0, 0, NIEL, crate::global::skill::GetIntData(s, 8, Some(m)), -1, 3, 3, 3],
                "invalid Niel cast"
            );
        }
        let cast = Casting::enter_with_rate(r, entry, 3, 3)?;
        let now = r.resources.now_ms;
        if cast.phase == CastingPhase::Preparing {
            self.female = female;
            self.limit = GetIntData(&r.skills.skills[&NIEL], 3, Some(m));
            self.radio(fx, now, 0, cast.getThrowChargeTime(), quality)?;
            r.resources
                .play(if female { "FG_SNIPING" } else { "GN_SNIPING" });
        } else {
            SetCustomDamageType(&mut r.resources.motions, Some(1), now)?;
            let p = self.scope_packet(r, m);
            if !IsMyControlObject(r) {
                return Ok(Some(p));
            }
            if w.permits_creation(p.head.owner.map(Key::Character), self.def.index) {
                self.scope =
                    Some(crate::global::projectile::SendCreatePassiveObjectPacketPos(w, self.def.clone(), p.head, p.data, now, true)?);
            }
        }
        Ok(None)
    }

    /// 600ED0 由 +198 返回的枪手选择命中或落空语音，15h 无须另添加职业参数。
    fn spawn_hit(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: Vec<u8>,
        now: i32,
        control: bool,
    ) -> Result<u32> {
        crate::global::projectile::SendCreatePassiveObjectPacket(w, self.hit.clone(), p, data, now, control, |o, bytes| {
            o.apply_creator_data(bytes, control)?;
            o.set_sniping_gunner(self.female);
            Ok(())
        })
    }

    /// 67F280 观察席不重掷方向。来源、参数、开枪次数与可移动范围分别验证。
    pub(super) fn receive(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        bytes: &[u8],
        now: i32,
        expected: &mut Option<Creation>,
    ) -> Result<bool> {
        let point = p.position.map(i32::from);
        if p.index == SCOPE {
            let Some(e) = expected.as_ref().filter(|e| e.head.index == SCOPE) else {
                return Ok(false);
            };
            // 远端的相机有独立死区。起点不能按本机视野重算。
            if !e.accepts(&p, bytes) || point[2] != 0 || point[0] < 320 || point[1] < 150 {
                return Ok(false);
            }
            self.scope =
                Some(crate::global::projectile::SendCreatePassiveObjectPacketPos(w, self.def.clone(), p, bytes.to_vec(), now, false)?);
            *expected = None;
        } else {
            if !matches!(p.direction, ObjectDirection::Left | ObjectDirection::Right)
                || !Self::hit_packet(r, m, point, p.direction).accepts(&p, bytes)
            {
                return Ok(false);
            }
            let Some(o) = w
                .instances
                .iter_mut()
                .find(|o| !o.dead && self.scope == Some(o.id))
            else {
                return Ok(false);
            };
            if !o.accept_sniping_hit(point, r.position()) {
                return Ok(false);
            }
            self.spawn_hit(w, p, bytes.to_vec(), now, false)?;
        }
        Ok(true)
    }

    /// 67EF80、67F2B0 通过 6FDFA0 一起刷新 78、攻击和技能，不改变指令优先级。
    pub(in crate::jobs) fn allow_fire(
        &self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
    ) -> Result<()> {
        use crate::character::skill_availability::{
            BasicCommand, SkillAvailabilityAccess, SkillAvailabilityContext,
        };
        if !(IsMyControlObject(r)
            && r.casting.is_some_and(|c| {
                c.skill == NIEL && c.item_style == 0 && c.phase == CastingPhase::Casting
            }))
        {
            return Ok(());
        }
        let enabled = w
            .instances
            .iter()
            .any(|o| !o.dead && self.scope == Some(o.id) && o.scope_ready(r.resources.now_ms));
        let mut access = SkillAvailabilityContext {
            skills: &mut r.skills,
            entries: &r.skill_input.entries,
            checker: &mut r.checker,
            bindings: &mut r.bindings,
            modifier: None,
        };
        access.set_optional_skill_enabled(NIEL, enabled)?;
        access.set_basic_enabled(BasicCommand::Attack, enabled)?;
        access.set_basic_enabled(BasicCommand::Skill, enabled)
    }

    /// 71F91C 等待准星实际销毁，且出手至少一秒才收枪。手动输入与按键次数均不额外扣费。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        map: Option<&CNRDMap>,
        elapsed: i32,
        quality: usize,
    ) -> Result<()> {
        let fire = std::mem::take(&mut self.fire);
        if !r.casting.is_some_and(|c| {
            c.skill == NIEL && c.item_style == 0 && c.phase == CastingPhase::Casting
        }) {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let age = r.resources.GetStateTimer();
        if let Some(o) = w
            .instances
            .iter_mut()
            .find(|o| !o.dead && self.scope == Some(o.id))
        {
            if !IsMyControlObject(r) {
                return Ok(());
            }
            let point = o.drive_scope(
                r.position(),
                r.resources.input_directions,
                map,
                elapsed,
                now,
                fire,
                age >= self.limit,
            )?;
            if matches!(o.received_state, Some(3 | 4)) {
                self.focus = Some(o.position());
            }
            if let Some(pos) = point {
                self.allow_fire(r, w)?;
                let dir = (r.damage.random_value() % 2 != 0).into();
                let p = Self::hit_packet(r, m, pos, dir);
                if w.permits_creation(p.head.owner.map(Key::Character), self.hit.index) {
                    self.spawn_hit(w, p.head, p.data, now, true)?;
                }
            }
        } else if let Some(t) = self.end {
            if IsMyControlObject(r) && age >= t {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        } else if age >= 1000 && (IsMyControlObject(r) || self.scope.is_some()) {
            let ms = GetIntData(&r.skills.skills[&NIEL], 0, Some(m))
                .wrapping_mul(1000)
                .checked_div(r.movement.animation_rate)
                .context("invalid Niel animation rate")?;
            self.end = Some(age + ms);
            self.radio(fx, now, 2, ms, quality)?;
        }
        Ok(())
    }

    /// 70C525 无论受击、转场或正常结束均还原霸体与镜头。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<Option<[i32; 3]>> {
        if let Some(o) = w.instances.iter_mut().find(|o| self.scope == Some(o.id)) {
            o.cancel_scope()?;
        }
        SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
        self.remove(fx);
        self.scope = None;
        self.end = None;
        self.fire = false;
        Ok(self.focus.take())
    }
}
