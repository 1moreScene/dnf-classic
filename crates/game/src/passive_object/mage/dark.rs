//! 5F5900、6899B0 读取 15h 附加区。所有 ANI 都是实例，只有主体参与碰撞。

const BLACK_HOLE_START: u8 = crate::passive_object::state::FIRST_CUSTOM;
const BLACK_HOLE_PULL: u8 = 3;
const BLACK_HOLE_END: u8 = 4;

use crate::global::animation::{
    CreateAnimation, GetAnimationFrameIndex, GetFrameStartTime, IsEnd, ProcAnimation, Rewind,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;
use crate::{
    character::pull::{PullActor, PullField},
    interval_timer::IntervalTimer,
    numeric::truncate_i32,
    particle_scene::{GraphicSource, MotionEmitter},
    random::interpolate_range,
};

pub(in crate::passive_object) struct SunBurstDefinition {
    back: EffectClip,
    back_layer: AttachedClip,
    front: EffectClip,
    front_layers: [AttachedClip; 2],
}

impl SunBurstDefinition {
    /// 5F5B10 依序读五个动态名称，5F5BD8、5F5CDF 用一、三作为两个绘制节点的主动画。
    pub(in crate::passive_object) fn load(a: &Archive, owner: &str) -> Result<Arc<Self>> {
        let sub = |n, layer| {
            AttachedClip::load(
                a,
                owner,
                &format!("Animation/SunBurstLayer{n}.ani"),
                0,
                layer,
            )
        };
        Ok(Arc::new(Self {
            back: EffectClip::load(
                a,
                "passiveobject/character/mage/animation/sunburstlayer1.ani",
            )?,
            front: EffectClip::load(
                a,
                "passiveobject/character/mage/animation/sunburstlayer3.ani",
            )?,
            back_layer: sub(2, 1)?,
            front_layers: [sub(4, 1)?, sub(5, 2)?],
        }))
    }
}

pub(in crate::passive_object) struct BlackHoleDefinition {
    motions: Vec<AttachedClip>,
    particles: Arc<GraphicSource>,
    explosion: AttackInfo,
    initial_size: f32,
}

impl BlackHoleDefinition {
    /// 68A10B 的发射器和 6898F8 的额外攻击均在装载时解析，换态沿用同一份定义。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Arc<Self>> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
        ensure!(d.motions.len() == 11, "invalid BlackHole motions");
        let motions = d
            .motions
            .iter()
            .map(|name| AttachedClip::load(a, owner, name, 0, 0))
            .collect::<Result<_>>()?;
        let name = d
            .attacks
            .first()
            .context("missing BlackHole explosion ATK")?;
        Ok(Arc::new(Self {
            motions,
            particles: crate::global::particle::CreateParticleCreater(a, &relative(owner, "Particle/BlackHoleExp.ptl")?)?,
            explosion: ResourceCheck::default()
                .attack(a, &relative(owner, name)?)?
                .context("empty BlackHole explosion ATK")?,
            initial_size: *sd
                .floats
                .get("bh init size")
                .context("missing bh init size")?,
        }))
    }

    /// 6897B7 以地面层 1 安装 ETC 10，68A1F0→4BA080 的双轴展开仅作用于它。
    fn layer(&self, slot: usize, layer: i32, now: i32) -> Result<AttachedAnimation> {
        let mut result = self.motions[slot].start(now, 0.)?;
        result.layer = layer;
        if slot == 10 {
            result.ground = true;
            result.clock.set_flip_type(3);
        }
        Ok(result)
    }
}

pub(in crate::passive_object) struct BlackHole {
    started: i32,
    duration: i32,
    interval: IntervalTimer,
    field: Option<PullField>,
    floor_scale: f32,
    explosion_bonus: i32,
    ready: bool,
    emitted: bool,
}

impl PassiveObject {
    /// 5F5900 用包内等级与蓄力分别求攻击和缩放。5F5C4A、5F5D7E 按角色前后登记两组图形。
    pub(super) fn install_sunburst(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        let fraction = i32::from(u16::from_le_bytes(data.try_into()?));
        ensure!(fraction <= 1000, "invalid SunBurst charge");
        let skill = GetSkill(&r.skills, crate::jobs::constants::mage::SUN_BURST).context("missing SunBurst skill")?;
        let level = self.level;
        let percent = GetUniformVelocity(
            skill.damage_data(0, level, false, Some(m)) as f32,
            skill.damage_data(1, level, false, Some(m)) as f32,
            fraction,
            1000);
        let scale = (interpolate_range(
            GetLevelData(skill, 2, level, Some(m)) as f32,
            GetLevelData(skill, 3, level, Some(m)) as f32,
            fraction,
            1000,
        ) * f64::from(0.001_f32)) as f32;
        let bonus = crate::skill::SkillSource {
            skills: &r.skills,
            modifier: m,
        }
        .element_mastery(3, 31, percent.wrapping_sub(100));
        self.attack
            .as_mut()
            .context("missing SunBurst ATK")?
            .damage_bonus = bonus;
        self.scale_motion(scale)?;
        let factory::Class::SunBurst(def) = &self.definition.class else {
            unreachable!()
        };
        let now = self.motion.spawn.at;
        for (body, layers, before) in [
            (&def.back, std::slice::from_ref(&def.back_layer), true),
            (&def.front, def.front_layers.as_slice(), false),
        ] {
            let reference = r.network_identity.map(|id| GraphicReference {
                object: GraphicObject::Network(id),
                before,
            });
            let parent = r.position();
            let position = self.position();
            let offset = std::array::from_fn(|i| position[i].wrapping_sub(parent[i]));
            let mut node = body.AddDrawOnlyAniFromParent(now, parent, offset, self.motion.right)?;
            crate::global::animation::AddObjectTarget(&mut node, reference);
            node.scale = scale;
            for sub in layers {
                // 5F5B98 每张图只乘一次。draw_world_animation 已把节点倍率传给所有附层。
                node.attached.push(sub.start(now, 0.)?);
            }
            self.scene_effects.push(node);
        }
        Ok(())
    }

    /// 5F5820 任一独立节点结束便撤掉同组图形；5F5E5A 还检查主体结束位。
    pub(in crate::passive_object) fn advance_sunburst(&mut self, now: i32) -> Result<()> {
        for node in &mut self.scene_effects {
            node.advance(now)?;
        }
        if self.animation.as_ref().is_some_and(|a| IsEnd(a))
            || self.scene_effects.iter().any(|a| IsEnd(&a.animation))
        {
            self.destroy()?;
        }
        Ok(())
    }

    /// 68A1B6 → 6896AE。出现时仅播放两张附层，主动画置空且关闭命中。
    pub(in crate::passive_object) fn start_black_hole(&mut self) -> Result<()> {
        let factory::Class::BlackHole(def) = &self.definition.class else {
            return Ok(());
        };
        let now = self.motion.spawn.at;
        self.animation = None;
        self.pending_frames.clear();
        self.attack_enabled = false;
        self.received_state = Some(BLACK_HOLE_START);
        self.attached.push(def.layer(0, 4, now)?);
        self.attached.push(def.layer(1, 5, now)?);
        self.class_sound("NIGHTH_IN");
        Ok(())
    }

    /// 6899B0 先按第一张出现动画的总时长求整数百分比，半径取直径右移一位。
    pub(super) fn install_black_hole(&mut self, data: &[u8]) -> Result<()> {
        let mut input = dnf_protocol::Reader::new(data);
        let release = i32::from(input.u16()?);
        ensure!(release > 0, "zero BlackHole release time");
        let speed = self.attached[0].clock.clip.duration_ms().wrapping_mul(100) / release;
        for layer in &mut self.attached {
            Rewind(&mut layer.clock, self.last)?;
            layer.clock.set_speed(speed as f32)?;
            ProcAnimation(&mut layer.clock, self.last)?;
        }
        let interval = IntervalTimer::new(i32::from(input.u16()?), -1, false, true);
        let diameter = i32::from(input.u16()?);
        let maximum_z = i32::from(input.u16()?);
        let velocity = [i32::from(input.u16()?), i32::from(input.u16()?)];
        let duration = input.u32()? as i32;
        let explosion_bonus = i32::from(input.u16()? as i16);
        input.finish()?;
        self.attack
            .as_mut()
            .context("missing BlackHole ATK")?
            .damage_bonus = self.level;
        let mut field = crate::global::motion::AttractToMe(diameter >> 1, velocity, maximum_z);
        // 689C2F..689C38 → 5AC9A0 → 5ABE00，第二轴终点比扫描中心多一个像素。
        field.offset = [0, 1];
        self.black_hole = Some(Box::new(BlackHole {
            started: self.last,
            duration,
            interval,
            field: Some(field),
            floor_scale: diameter as f32 * f32::from_bits(0x3b340b41), // DC3A18
            explosion_bonus,
            ready: false,
            emitted: false,
        }));
        Ok(())
    }

    /// 68A009 在出现第七帧挂上 Stay1..4，保留尚未结束的两张出现附层。
    fn install_stay(&mut self, def: &BlackHoleDefinition, now: i32) -> Result<()> {
        let mut existing = std::mem::take(&mut self.attached);
        let basic = &self.definition.basic;
        self.install_motion(basic.path.clone(), basic.clip.clone(), now)?;
        for slot in 2..=4 {
            self.attached.push(def.layer(slot, slot as i32 - 1, now)?);
        }
        self.attached.append(&mut existing);
        Ok(())
    }

    /// 689610 的 2→3 切换攻击和扫场，3→4 先停牵引、循环声，再切 ETC 7 与额外 ATK 0。
    pub(in crate::passive_object) fn black_hole_state(
        &mut self,
        state: u8,
        now: i32,
    ) -> Result<()> {
        let definition = self.definition.clone();
        let factory::Class::BlackHole(def) = &definition.class else {
            unreachable!()
        };
        ensure!(
            matches!((self.received_state, state), (Some(BLACK_HOLE_START), BLACK_HOLE_PULL) | (Some(BLACK_HOLE_PULL), BLACK_HOLE_END)),
            "invalid BlackHole transition"
        );
        if state == BLACK_HOLE_PULL {
            if self.animation.is_none() {
                self.install_stay(def, now)?;
            }
            self.attached.retain(|v| v.layer < 4);
            for sub in &mut self.attached {
                sub.clock.setImageRate([1.; 2]);
                sub.clock.alpha_override = None;
            }
            let body = self.animation.as_mut().context("missing Stay1")?;
            Rewind(body, now)?;
            ProcAnimation(body, now)?;
            let hole = self.black_hole.as_mut().unwrap();
            hole.interval.reset();
            hole.started = now;
            let mut floor = def.layer(10, 1, now)?;
            floor.scale = hole.floor_scale;
            self.attached.push(floor);
            self.start_object_loop("NIGHTH_LOOP");
        } else {
            self.stop_object_loop();
            let hole = self.black_hole.as_mut().unwrap();
            hole.field = None;
            hole.started = now;
            let mut explosion = def.explosion.clone();
            SetCurrentAttackBonusRate(&mut explosion, hole.explosion_bonus);
            self.attack = Some(explosion);
            let mut staying = std::mem::take(&mut self.attached);
            let main = def.motions.get(7).context("missing Explosion2")?;
            self.install_motion(main.path.clone(), Some(main.clip.clone()), now)?;
            let basic = &definition.basic;
            let mut clock = CreateAnimation(basic.clip.clone().context("missing Stay1")?, now)?;
            ProcAnimation(&mut clock, now)?;
            self.attached.push(AttachedAnimation {
                path: basic.path.clone(),
                clock,
                layer: -4,
                ground: false,
                offset: [0; 2],
                scale: 1.,
            });
            for mut layer in staying
                .drain(..)
                .filter(|v| !v.ground && matches!(v.layer, 1 | 2))
            {
                layer.layer -= 4;
                self.attached.push(layer);
            }
            for (slot, layer) in [(6, -1), (8, 1), (9, 2)] {
                self.attached.push(def.layer(slot, layer, now)?);
            }
        }
        self.received_state = Some(state);
        self.history.reset_for_attack();
        self.attack_enabled = true;
        Ok(())
    }

    /// 689360 的 AD7B20、AD79D0 写入各实例；缩放只影响图像，碰撞始终由当前主体提供。
    fn black_hole_fade(&mut self, def: &BlackHoleDefinition, appearing: bool, t: i32, length: i32) {
        let (size, alpha) = if appearing {
            (
                interpolate_range(def.initial_size, 1., t, length),
                interpolate_range(80., 255., t, length),
            )
        } else {
            (
                interpolate_range(1., def.initial_size, t, length),
                interpolate_range(255., 80., t, length),
            )
        };
        let (rate, alpha) = (Some([size as f32; 2]), Some(truncate_i32(alpha) as u8));
        if appearing && let Some(body) = &mut self.animation {
            body.image_rate = rate;
            body.alpha_override = alpha;
        }
        for sub in &mut self.attached {
            if appearing && matches!(sub.layer, 1..=3) || !appearing && sub.layer <= -2 {
                sub.clock.image_rate = rate;
                if matches!(sub.layer, 3 | -4) {
                    sub.clock.alpha_override = alpha;
                }
            }
        }
    }

    /// 689DB0 只由控制端请求 05。出现读第一层的帧号，预爆依据 ETC 5 时长，爆炸第四帧触发 PTL。
    pub(in crate::passive_object) fn advance_black_hole(&mut self, now: i32) -> Result<()> {
        let Some(hole) = self.black_hole.as_ref() else {
            return Ok(());
        };
        let elapsed = now.wrapping_sub(hole.started);
        let definition = self.definition.clone();
        let factory::Class::BlackHole(def) = &definition.class else {
            unreachable!()
        };
        match self.received_state {
            Some(BLACK_HOLE_START) => {
                let appear = AttachedAnimation::getLayerAnimation(&self.attached, 4);
                let (frame, finished, first, last) = appear.map_or((None, true, 0, 0), |v| {
                    (
                        GetAnimationFrameIndex(v),
                        IsEnd(v),
                        GetFrameStartTime(v, 7),
                        GetFrameStartTime(v, 9),
                    )
                });
                if frame >= Some(7) && self.animation.is_none() {
                    self.install_stay(def, now)?;
                }
                if self.animation.is_some() {
                    self.black_hole_fade(def, true, elapsed - first, last - first);
                }
                if finished && !self.remote {
                    self.request_action(ActionTarget::Custom(usize::from(BLACK_HOLE_PULL - BLACK_HOLE_START)), now)?;
                }
            }
            Some(BLACK_HOLE_PULL) => {
                let hole = self.black_hole.as_mut().unwrap();
                if hole.interval.isOnEvent(elapsed) {
                    self.history.reset_for_attack();
                }
                if !hole.ready && elapsed >= hole.duration - def.motions[5].clip.duration_ms() {
                    hole.ready = true;
                    self.attached.push(def.layer(5, 4, now)?);
                }
                if elapsed >= hole.duration && !self.remote {
                    self.request_action(ActionTarget::Custom(usize::from(BLACK_HOLE_END - BLACK_HOLE_START)), now)?;
                }
            }
            Some(BLACK_HOLE_END) => {
                let end = AttachedAnimation::getLayerAnimation(&self.attached, -1)
                    .map_or(0, |v| GetFrameStartTime(v, 3));
                if elapsed >= end {
                    self.attached.retain(|v| v.layer >= -1);
                } else {
                    self.black_hole_fade(def, false, elapsed, end);
                }
                if self
                    .animation
                    .as_ref()
                    .and_then(|a| GetAnimationFrameIndex(a))
                    >= Some(4)
                    && !self.black_hole.as_ref().unwrap().emitted
                {
                    self.black_hole.as_mut().unwrap().emitted = true;
                    crate::global::particle::AddParticleObject(MotionEmitter::new(
                        &def.particles,
                        self.position(),
                        1.,
                        now,
                    ), &mut self.motion_emitters);
                    self.class_sound("NIGHTH_OUT");
                }
                if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                    self.destroy()?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 689E42 的范围扫描只存在于第三状态，未施放时跳过房间目标表的构造。
    pub fn has_black_hole_pull(&self) -> bool {
        self.instances
            .iter()
            .any(|o| !o.dead && (o.extruder_pull() || o.black_hole.is_some() && o.received_state == Some(BLACK_HOLE_PULL)))
    }

    /// 689940、689BE0 与 5AC550 使用同一成员表、逐轴余数和地图通行检查。牵引中心是物件脚点。
    pub(crate) fn collect_black_hole_pulls(
        &mut self,
        now: i32,
        actors: &[PullActor],
        out: &mut Vec<(Identity, [i32; 2])>,
    ) {
        for o in &mut self.instances {
            if !o.dead && o.extruder_pull(){ o.collect_extruder_pulls(now,actors,out); continue; }
            if o.dead || o.received_state != Some(BLACK_HOLE_PULL) || o.black_hole.is_none() {
                continue;
            }
            let identity = match o.master {
                Some(crate::action::Key::Character(id)) => Some(id),
                _ => o.owner,
            };
            let Some(owner) = actors.iter().find(|a| Some(a.point.identity) == identity) else {
                continue;
            };
            let mut center = owner.point;
            center.position = o.position();
            let Some(field) = o.black_hole.as_mut().and_then(|h| h.field.as_mut()) else {
                continue;
            };
            field.advance(now, center, actors, out);
        }
    }
}

use crate::attack::AttackActiveStatus;
use crate::character::active_status::{ActiveStatus, ActiveStatusSource};

impl PassiveObject {
    /// 5F540C → 5F546A。+44C 查询命中时的第九槽，换武器后在途物件也使用新值。
    pub(crate) fn void_contact(
        &mut self,
        actor: &mut CharacterRuntime,
        target: Identity,
        flags: u32,
    ) -> Result<Option<(ActiveStatusSource, AttackActiveStatus)>> {
        if !matches!(self.definition.class, factory::Class::Void)
            || actor.resources.worn_ids[9] != 0x8369
        {
            return Ok(None);
        }
        if !IsMyControlObject(actor) {
            self.additional
                .void_hits
                .get_or_insert_with(Default::default)
                .insert(target);
            return Ok(None);
        }
        if actor.damage.random_value() % 100 >= 3 {
            return Ok(None);
        }
        Self::void_status(actor, flags).map(Some)
    }

    /// 9388C0 取诅咒 12 级四项参数，5F54A3 传入角色自身；524430 不对诅咒作等级差修正。
    pub(crate) fn void_status(
        actor: &CharacterRuntime,
        flags: u32,
    ) -> Result<(ActiveStatusSource, AttackActiveStatus)> {
        let source = ActiveStatusSource::character(actor)?;
        let mut slot = ActiveStatus::Curse.parameters(&actor.resources.statuses.table, 12, flags);
        source.adjust_request(ActiveStatus::Curse, &mut slot);
        Ok((source, slot))
    }

    /// 跨席 0E 以角色为来源；当前命中间隔的同一目标只能消费一次。
    pub(crate) fn accept_void_status(&mut self, target: Identity) -> bool {
        self.additional
            .void_hits
            .as_mut()
            .is_some_and(|hits| hits.remove(&target))
    }
}
