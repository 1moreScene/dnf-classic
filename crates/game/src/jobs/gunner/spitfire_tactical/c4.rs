//! 712DF9、725192、708BBB。C4 首次装配、再次投掷、长按引爆和 1A 投掷通知。
use super::*;
use crate::{
    character::{
        action_entry::CommonActionState,
        charge::{ChargeInput, ChargeTime, SkillHold},
        motion_player::AttackSelection,
        skill_use::SkillUseOptions,
    },
    combat::target_kind::TargetKind,
    jobs::{
        gunner::GunnerState,
        player::{EffectAnimation, PlayerCharacter},
    },
    passive_object::{EffectClip, GraphicObject, GraphicReference},
    skill::CoolTimeRequest,
};
use dnf_protocol::peer::SkillEffectPacket;
use std::collections::BTreeSet;

const C4: i32 = 77;
pub(in crate::jobs) struct Remote {
    definition: Arc<ObjectDefinition>,
    atk: u32,
    motion: EffectClip,
    hit: EffectClip,
    delay: i32,
    threshold: i32,
    pub(in crate::jobs) active: bool,
    expires: i32,
    duration: i32,
    stock: i32,
    female: bool,
    ready: bool,
    thrown: bool,
    attached: bool,
    keys: ChargeInput,
    notification: Option<SkillEffectPacket<0>>,
    expected: Option<(Creation, Key, [i32; 3])>,
}

impl Remote {
    /// 712F32、712F47 准备与投掷使用同一份 ETC ATK 6。
    pub(super) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        sd: &dnf_pvf::sd::Document,
    ) -> Result<Self> {
        for i in 47..=48 {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        Casting::load_pair(a, r, 1)?;
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, 22244)?),
            atk: r
                .resources
                .load_attack(a, AttackSelection::Extra(6))?
                .context("missing C4Remote ATK")?,
            motion: EffectClip::load(a, "character/gunner/effect/animation/c4remote/throw.ani")?,
            hit: EffectClip::load(a, "character/gunner/effect/animation/c4remote/hit.ani")?,
            delay: sd.int("c4 explosion delay")?,
            threshold: sd.int("c4 explosion input time")?,
            active: false,
            expires: 0,
            duration: 0,
            stock: 0,
            female: false,
            ready: false,
            thrown: false,
            attached: false,
            keys: Default::default(),
            notification: None,
            expected: None,
        })
    }

    /// 7251B0 两个消耗开关取同一状态，只有首次启动扣除 MP 和材料。
    pub(super) fn process(
        &mut self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !input.skills.skills.get(&C4).is_some_and(|s| s.level > 0)
            || !self.keys.matched(input, C4)?
        {
            return Ok(false);
        }
        let first = !self.active;
        if !input.use_skill(
            C4,
            if first {
                SkillUseOptions::STANDARD
            } else {
                SkillUseOptions::NO_COST
            },
        )? {
            return Ok(false);
        }
        if self.stock <= 0 && !first {
            Self::trigger(
                &input.skills.skills[&C4],
                &mut input.environment.modifier,
                queue,
            );
        } else {
            queue.request(
                CharacterState::for_job(GunnerState::C4Remote),
                vec![i32::from(first)],
                0,
                true,
                false,
            );
        }
        Ok(true)
    }

    /// 725202、725451 按住引爆和耗尽库存后再按使用同一个施法向量。
    fn trigger(s: &CNRDSkill, m: &mut SkillModifierChain, queue: &mut StateRequestQueue) {
        queue.request(
            CharacterState::Casting,
            vec![
                0,
                0,
                C4,
                s.static_data(7, Some(m)),
                s.static_data(0, Some(m)),
                1,
                3,
                3,
            ],
            0,
            true,
            false,
        );
    }

    /// 712E20 第一次创建持续附加，后续准备不会刷新持续时间或装填量。
    pub(super) fn prepare(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        female: bool,
    ) -> Result<()> {
        self.female = female;
        let s = r
            .skills
            .skills
            .get(&C4)
            .filter(|s| s.level > 0)
            .context("unlearned C4")?;
        ensure!(
            entry.arguments == [i32::from(!self.active)] && (!self.active || self.stock > 0),
            "invalid C4 activation"
        );
        if !self.active {
            self.duration = s.static_data(1, Some(m));
            self.expires = r.resources.now_ms.wrapping_add(self.duration);
            self.stock = s.static_data(2, Some(m));
            self.active = true;
        }
        basic::begin_extra(r, 47, Some(self.atk))?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement
            .set_rates([3; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, entry)?;
        self.ready = true;
        self.attached = false;
        self.thrown = false;
        Ok(())
    }

    /// 708BC0…708C19 只在收到 1A 时切换 48 并扣一个库存。
    fn throw(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        ensure!(
            self.ready && self.stock > 0,
            "C4 throw without ready animation"
        );
        self.ready = false;
        self.thrown = true;
        self.stock -= 1;
        basic::select_extra_motion(r, 48)?;
        let mut animation = self.motion.start(r.resources.now_ms)?;
        animation.change_speed(r.resources.animation_percent, r.resources.now_ms)?;
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 1,
            path: self.motion.path.into(),
            animation,
            attached: true,
            offset: [0, if self.female { -7 } else { 0 }],
            scale: 1.,
        });
        Ok(())
    }

    /// 7184A5…71855D 在出手时按当前存活列表顺序写入每枚延迟。
    pub(super) fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let s = r
            .skills
            .skills
            .get(&C4)
            .filter(|s| s.level > 0)
            .context("unlearned C4")?;
        ensure!(self.active, "C4 no longer active");
        if entry.arguments.first() == Some(&0) {
            ensure!(
                entry.arguments
                    == [
                        0,
                        0,
                        C4,
                        s.static_data(7, Some(m)),
                        s.static_data(0, Some(m)),
                        1,
                        3,
                        3
                    ],
                "invalid C4 trigger"
            );
        }
        let c = Casting::enter_with_rate(r, entry, 3, 1)?;
        if c.phase == CastingPhase::Preparing {
            r.resources.play(if self.female {
                "FG_C4_FIRE"
            } else {
                "GN_C4_FIRE"
            });
        } else if r.controlling {
            for (i, o) in w
                .instances
                .iter_mut()
                .filter(|o| o.c4_target().is_some())
                .enumerate()
            {
                o.detonate_c4(i as i32 * self.delay, r.resources.now_ms)?;
            }
        }
        Ok(())
    }

    /// 7253DA 保留首次匹配的按键组。第一枚尚无对象可引爆，按住也按原动画结束时投掷。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        held: &BTreeSet<i32>,
    ) -> Result<()> {
        if !self.active {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let installed = w.instances.iter().any(|o| o.c4_target().is_some());
        let casting = r
            .casting
            .is_some_and(|c| c.item_style == 0 && c.skill == C4);
        if r.hp.dead
            || !casting
                && (now.wrapping_sub(self.expires) >= 0
                    || !self.thrown && self.stock <= 0 && !installed)
        {
            self.end(r, env, w)?;
            if r.controlling
                && !r.hp.dead
                && r.action.state.job::<GunnerState>() == Some(GunnerState::C4Remote)
            {
                r.queue
                    .request(CharacterState::Standing, vec![], 0, true, false);
            }
            return Ok(());
        }
        if !r.controlling || r.action.state.job::<GunnerState>() != Some(GunnerState::C4Remote) {
            return Ok(());
        }
        let finished = r
            .resources
            .motions
            .current()
            .is_some_and(|(_, a)| a.finished);
        if self.ready {
            if installed && self.keys.held_by(&env.bindings, held, &r.resources) {
                if ChargeTime::elapsed(&r.resources) >= self.threshold {
                    Self::trigger(&r.skills.skills[&C4], &mut env.modifier, &mut r.queue);
                }
            } else if finished {
                self.throw(r, fx)?;
                self.notification = r.network_identity.map(|identity| SkillEffectPacket {
                    identity,
                    skill: C4 as u8,
                    data: [],
                });
            }
        } else if self.thrown && finished {
            r.queue
                .request(CharacterState::Standing, vec![], 0, true, false);
        }
        Ok(())
    }

    /// 71AB01 保证失效后只开始一次技能冷却。已转为状态三的炸弹继续播放。
    fn end(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        self.stock = 0;
        self.expected = None;
        for o in &mut w.instances {
            o.discard_c4()?;
        }
        r.skills.start_cool_time(
            C4,
            CoolTimeRequest {
                level: -1,
                multiplier: 1.,
                duration_override_ms: None,
                now_ms: r.resources.now_ms,
            },
            Some(&mut env.owner()),
        )?;
        Ok(())
    }

    /// 70C842 清理投掷附层，准备段被打断不扣未交付的余量。
    pub(in crate::jobs) fn transition(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        next: CharacterState,
    ) -> Result<()> {
        if r.action.state.job::<GunnerState>() == Some(GunnerState::C4Remote) {
            self.ready = false;
            self.thrown = false;
            fx.animations.retain(|e| e.path != self.motion.path);
            if self.stock <= 0 && !w.instances.iter().any(|o| o.c4_target().is_some()) {
                self.end(r, env, w)?;
            }
        }
        if next != CharacterState::Casting
            && r.casting.is_some_and(|c| {
                c.item_style == 0 && c.skill == C4 && c.phase == CastingPhase::Casting
            })
        {
            self.end(r, env, w)?;
        }
        Ok(())
    }

    /// 70B65B 旧房的附着目标被移除。还有库存时不因物件列表清空而提前撤销角色附加。
    pub(in crate::jobs) fn clear_room(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.notification = None;
        self.expected = None;
        if self.stock <= 0 {
            self.end(r, env, w)?;
        }
        Ok(())
    }

    /// 725416 键组进度沿用公共状态计时，触控不自行合成长按。
    pub(in crate::jobs) fn hold(&self, r: &CharacterRuntime, w: &ObjectWorld) -> SkillHold {
        if self.ready && w.instances.iter().any(|o| o.c4_target().is_some()) {
            SkillHold::active(ChargeTime::elapsed(&r.resources), self.threshold)
        } else {
            SkillHold::default()
        }
    }

    /// 按角色身体命中时的目标身份和技能快照核对，观察席只安装一次。
    pub(super) fn receive(
        &mut self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        now: i32,
    ) -> Result<bool> {
        let Some((e, key, at)) = &mut self.expected else {
            return Ok(false);
        };
        if !matches!(p.direction, ObjectDirection::Left | ObjectDirection::Right) {
            return Ok(false);
        }
        e.head.direction = p.direction;
        if !e.accepts(&p, data) {
            return Ok(false);
        }
        // 944FC0 先写 15h 的绝对位置，944FEC 再以本席受体的三轴位置建立跟随。
        let id = w.spawn_skill_stationary(self.definition.clone(), p, data.to_vec(), now, false)?;
        w.instances
            .iter_mut()
            .find(|o| o.id == id)
            .unwrap()
            .attach_c4(*key, *at)?;
        self.expected = None;
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 7050AF…7051AC 读取 +3A9C 的时钟和原期限、+3AA0 的投掷余量。引爆时保留零次框。
    pub(in crate::jobs) fn c4_gauge(&self) -> Option<crate::jobs::common::CountedGauge> {
        let c = &self.tactical.as_ref()?.c4;
        let r = &self.runtime;
        if !r.controlling || !c.active {
            return None;
        }
        Some(crate::jobs::common::CountedGauge {
            slot: self.grenade_gauge().count() as i32,
            icon: 12,
            elapsed: r
                .resources
                .now_ms
                .wrapping_sub(c.expires)
                .wrapping_add(c.duration),
            duration: c.duration,
            stock: c.stock,
            highlight_ms: 10000,
            fade: true,
            red: false,
        })
    }

    /// 70A807、70A93D…70AAC4 一次投掷只绑定首个合格受体，数量阈值按施法者、目标分别计算。
    pub(crate) fn c4_contact(
        &mut self,
        key: Key,
        at: [i32; 3],
        height: i32,
        kind: TargetKind,
        armor: bool,
        contact: crate::collision::CollisionBox,
    ) -> Result<()> {
        let Some(t) = self.tactical.as_mut() else {
            return Ok(());
        };
        let c = &mut t.c4;
        if !c.active || !c.thrown || c.attached {
            return Ok(());
        }
        let target = match key {
            Key::Character(id) | Key::Monster(id) => id,
            _ => return Ok(()),
        };
        let r = &mut self.runtime;
        let s = &r.skills.skills[&C4];
        let m = &mut self.skill_environment.modifier;
        let count = self
            .objects
            .instances
            .iter()
            .filter(|o| o.c4_target() == Some(target))
            .count();
        if count as i32 >= s.static_data(3, Some(m)) {
            return Ok(());
        }
        let rate = kind.slow_rate_with(armor, |i| {
            s.static_data(4 + i as i32, Some(m)) as f32 * 0.01
        });
        let mut data = Vec::with_capacity(10);
        for id in [target[1], target[0]] {
            data.extend(id.to_le_bytes());
        }
        data.extend((s.level_data(1, s.level, Some(m)) as u16).to_le_bytes());
        for i in [2, 3] {
            data.extend(
                (crate::numeric::truncate_i32(
                    s.level_data(i, s.level, Some(m)) as f64 * rate as f64,
                ) as u16)
                    .to_le_bytes(),
            );
        }
        let [dx, dz] = [[0, -8], [10, 4], [-3, -2], [1, 3]][count % 4];
        let pos = [at[0] + dx, at[1] + 1, at[2] + height / 2 - dz];
        let dir = (r.controlling && r.damage.random_value() % 2 != 0).into();
        let p = Creation::new(r, 22244, s.fixed_damage(0, Some(m)), pos, dir, data);
        if r.controlling {
            if self
                .objects
                .permits_creation(p.head.owner.map(Key::Character), c.definition.index)
            {
                let id = self.objects.spawn_skill_stationary(
                    c.definition.clone(),
                    p.head,
                    p.data,
                    r.resources.now_ms,
                    true,
                )?;
                self.objects
                    .instances
                    .iter_mut()
                    .find(|o| o.id == id)
                    .unwrap()
                    .attach_c4(key, at)?;
            }
        } else {
            c.expected = Some((p, key, at));
        }
        // 70AB3C…70ABA4：命中图形只在登记时引用受体，独立播放，不跟随炸弹。
        let [x, _, z] = contact.center();
        self.objects.effects.push(c.hit.referenced(
            r.resources.now_ms,
            [x, at[1], z],
            r.resources.facing == Direction::Right,
            Some(GraphicReference {
                object: GraphicObject::Network(target),
                before: false,
            }),
        )?);
        c.attached = true;
        Ok(())
    }

    /// 4F8E50 的空载荷也必须经 1A 投递，不能由远端动画自行猜测。
    pub(crate) fn take_c4_effect(&mut self) -> Option<dnf_protocol::nudp::PeerMessage> {
        self.tactical
            .as_mut()?
            .c4
            .notification
            .take()
            .map(|p| p.message())
    }

    /// 945CFC…708BBB 只有已经处在准备动作的同一角色可以消费。
    pub fn receive_c4_effect(&mut self, p: SkillEffectPacket<0>) -> Result<bool> {
        if self.runtime.controlling
            || self.runtime.network_identity != Some(p.identity)
            || p.skill != 77
        {
            return Ok(false);
        }
        let Some(t) = self.tactical.as_mut() else {
            return Ok(false);
        };
        if !t.c4.ready || !t.c4.active {
            return Ok(false);
        }
        t.c4.throw(&mut self.runtime, &mut self.effects)?;
        Ok(true)
    }
}
