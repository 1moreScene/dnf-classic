//! 723B2C、719360、6FD440。首次发动沿用角色施法，集中火力另走职业状态 35。
use crate::global::animation::{
    CreateAnimation, GetCurrentAnimation, GetCurrentFrameIndex, GetDelaySum,
    GetFrameStartTime, ProcAnimation, Rewind,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::{
    casting::Casting,
    skill_control::PlayerSkillInput,
    skill_use::SkillUseOptions,
    state::{CastingPhase, GravityMode},
};
pub(super) const MANAGER: u16 = 22229;

/// 72AB70 接受起点、终点、顶点增量和两段时长。技能发动和集中命令共用。
#[derive(Clone, Copy)]
struct RoseFlight {
    registration: u64,
    origin: [i32; 3],
    launch: i32,
    dx: [i32; 2],
    z: [i32; 3],
    times: [i32; 2],
}

pub(super) struct Rose {
    first: usize,
    definition: Arc<ObjectDefinition>,
    expected: Option<(StationaryObjectPacket<0>, Vec<u8>)>,
    voiced: bool,
    effects: [EffectClip; 4],
    flight: Option<RoseFlight>,
}

impl Rose {
    /// 719365、7195D2 和 71970A 使用各自独立的两层演出。动作 60 来自男枪 CHR。
    pub(super) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<Self> {
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(a, 60, now)?;
        let first = fx.animations.len();
        for (i, path) in [
            "character/gunner/effect/animation/blackrose/cast1.ani",
            "character/gunner/effect/animation/blackrose/cast2.ani",
            "character/gunner/effect/animation/blackrose/blast1.ani",
            "character/gunner/effect/animation/blackrose/blast2.ani",
        ]
        .into_iter()
        .enumerate()
        {
            let layer = (i % 2) as i32;
            fx.animations.push(EffectAnimation {
                layer,
                animation: EffectClip::load(a, path)?.start(now)?,
                path: path.into(),
                variation: None,
                ground: false,
                alpha: None,
                attached: false,
                offset: [0; 2],
                scale: 1.,
            });
        }
        Ok(Self {
            first,
            definition: Arc::new(ObjectDefinition::load(a, MANAGER.into())?),
            expected: None,
            voiced: false,
            effects: [
                EffectClip::load(a, "character/gunner/effect/animation/blackrose/rose1.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/blackrose/rose2.ani")?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/blackrose/roseeffect1.ani",
                )?,
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/blackrose/roseeffect2.ani",
                )?,
            ],
            flight: None,
        })
    }

    /// 723C17 原始毫秒值留给 4E8AED 两次按来源三换算。
    fn arguments(r: &crate::skill::CNRDSkill, m: &mut SkillModifierChain) -> Vec<i32> {
        vec![
            0,
            0,
            ROSE,
            GetIntData(r, 0, Some(m)),
            GetIntData(r, 1, Some(m)),
            1,
            3,
            3,
        ]
    }

    /// 723B68 已有未集中队伍时不经过 +78C，不能重复支付 MP、晶体和冷却。
    pub(super) fn process(
        &self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        q: &mut StateRequestQueue,
        world: &ObjectWorld,
    ) -> Result<bool> {
        if !matches!(c.state, CharacterState::Standing | CharacterState::Running)
            || input.match_skill(ROSE)?.is_none()
        {
            return Ok(false);
        }
        if world.black_rose_available() {
            return Ok(AddSetStatePacketActiveObject(
                q,
                CharacterState::for_job(GunnerState::BlackRose),
                vec![],
                1,
                true,
            ));
        }
        if !input.use_skill(ROSE, SkillUseOptions::STANDARD)? {
            return Ok(false);
        }
        let args = Self::arguments(&input.skills.skills[&ROSE], &mut input.environment.modifier);
        Ok(AddSetStatePacketActiveObject(
            q,
            CharacterState::Casting,
            args,
            1,
            true,
        ))
    }

    /// 7197FA…7199B2 出手时重新读所有者的有效等级和修正链，四组发射参数各占十一字节。
    fn packet(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<(StationaryObjectPacket<0>, Vec<u8>)> {
        let s = GetSkill(&r.skills, ROSE)
            .filter(|s| s.level > 0)
            .context("missing BlackRose")?;
        let mut b = Vec::with_capacity(62);
        for i in 0..4 {
            b.push(GetIntData(s, 2 + i * 3, Some(m)) as u8);
            b.extend(GetIntData(s, 3 + i * 3, Some(m)).to_le_bytes());
            b.extend((GetIntData(s, 4 + i * 3, Some(m)).wrapping_add(100) as u16).to_le_bytes());
            b.extend(GetPower(s, 1 + i, Some(m)).to_le_bytes());
        }
        for i in 14..=16 {
            b.extend((GetIntData(s, i, Some(m)) as u16).to_le_bytes());
        }
        b.extend((GetLevelData(s, 5, s.level, Some(m)) as u16).to_le_bytes());
        b.extend((GetLevelData(s, 6, s.level, Some(m)) as f32 * 0.1).to_le_bytes());
        b.extend((GetLevelData(s, 7, s.level, Some(m)) as u16).to_le_bytes());
        b.extend(GetLevelData(s, 8, s.level, Some(m)).to_le_bytes());
        Ok((
            StationaryObjectPacket {
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                index: MANAGER,
                parameter: GetLevelData(s, 0, s.level, Some(m)),
                position: r.position().map(|x| x as i16),
                // 719983 的方向四由 +2CC 的 4FA927 改为施放者朝向，再通过 4FAA21 发出。
                direction: (GetDirection(&r.resources) == Direction::Right).into(),
                data: [],
            },
            b,
        ))
    }

    /// 70C45F 卸下角色施法附层。离开准备阶段没有创建权，出手后队伍独立活动。
    pub(super) fn leave(&mut self, r: &CharacterRuntime, fx: &mut PlayerEffects) {
        if GetState(&r.action) == CharacterState::Casting {
            for f in &mut fx.animations[self.first..self.first + 4] {
                f.attached = false;
            }
            self.expected = None;
        }
    }

    /// 719360 按 05 还原两阶段，创建操作仅归角色控制端。35 的计时基准来自角色第八帧。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: &ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        let now = r.resources.now_ms;
        if e.state.job::<GunnerState>() == Some(GunnerState::BlackRose) {
            ensure!(
                e.arguments.is_empty() && world.black_rose_available(),
                "invalid BlackRose order"
            );
            basic::begin_extra(r, 60, None)?;
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::directions(r, [Direction::Stopped; 2])?;
            r.action.SetZAccel(
                GravityMode::WeightAdjusted,
                0,
                &mut r.physics,
                &mut r.resources,
            )?;
            r.movement
                .SetStaticSpeedInfo([0, 0], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::finish_motion(r, e.clone())?;
            let time = GetFrameStartTime(
                GetCurrentAnimation(&r.resources.motions)
                    .context("missing BlackRose order motion")?
                    .1,
                8,
            );
            // 711B34、711C42 命令的玫瑰在一至八帧间飞行，升降时长分别向零取整。
            let start = GetFrameStartTime(
                GetCurrentAnimation(&r.resources.motions)
                    .context("missing BlackRose order motion")?
                    .1,
                1,
            );
            self.throw_rose(r, world, start, Some(time - start))?;
            world.black_rose_order(now.wrapping_add(time))?;
            self.voiced = false;
            return Ok(true);
        }
        if e.state != CharacterState::Casting
            || !(matches!(e.arguments.as_slice(), [0, 0, ROSE, ..])
                || e.arguments == [1] && r.casting.is_some_and(|s| s.skill == ROSE))
        {
            return Ok(false);
        }
        if e.arguments[0] == 0 {
            let skill = GetSkill(&r.skills, ROSE)
                .filter(|s| s.level > 0)
                .context("missing BlackRose")?;
            ensure!(
                e.arguments == Self::arguments(skill, m),
                "invalid BlackRose preparation"
            );
        }
        let cast = Casting::enter_with_rate(r, e.clone(), 3, 1)?;
        let start = self.first;
        match cast.phase {
            CastingPhase::Preparing => {
                r.resources.play("GN_BLACKROSE");
                PlayerEffects::start(&mut fx.animations[start..start + 2], r, 1., 0, [0; 2])?;
            }
            CastingPhase::Casting => {
                PlayerEffects::start(&mut fx.animations[start + 2..start + 4], r, 1., 0, [0; 2])?;
                let delay = GetDelaySum(&fx.animations[start + 2].animation);
                self.throw_rose(r, world, delay, None)?;
                let (p, data) = Self::packet(r, m)?;
                if IsMyControlObject(r) {
                    crate::global::projectile::SendCreatePassiveObjectPacketPos(world, self.definition.clone(), p, data, now, true)?;
                } else {
                    self.expected = Some((p, data));
                }
            }
            _ => anyhow::bail!("invalid BlackRose phase"),
        }
        Ok(true)
    }

    /// 719512、719654 在独立绘制节点上登记飞行的玫瑰和起手效果。首帧延迟来自 Blast1 的 AD8720。
    fn throw_rose(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        delay: i32,
        order: Option<i32>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        for i in [0, 2] {
            if i == 2 && order.is_some() {
                break;
            }
            let pos = if i == 0 {
                [x, y, z]
            } else {
                [x + if right { 32 } else { -32 }, y, z + 104]
            };
            let mut fx = self.effects[i].CreateDrawOnlyObject(now, pos, right)?;
            fx.attached.push(crate::passive_object::AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                layer: 1,
                path: self.effects[i + 1].path.into(),
                clock: self.effects[i + 1].start(now)?,
            });
            if i == 0 {
                for clock in [&mut fx.animation, &mut fx.attached[0].clock] {
                    clock.setFrameDelay(0, delay)?;
                    Rewind(clock, now)?;
                    ProcAnimation(clock, now)?;
                }
                let (dx, height, times) = if let Some(t) = order {
                    ([29, 160], [67, 67 + 64, 116], [t * 6 / 10, t * 4 / 10])
                } else {
                    ([79, 179], [150, 150 + 20, 120], [200, 250])
                };
                self.flight = Some(RoseFlight {
                    registration: fx.registration,
                    origin: [x, y, z],
                    launch: now.wrapping_add(delay),
                    dx,
                    z: height,
                    times,
                });
                r.resources.play("BL_THROW_ROSE");
            } else {
                // 7197CC 对 RoseEffect2 取第零帧延迟，声音随独立图形的时钟触发。
                fx.delay_sound(GetFrameStartTime(&fx.attached[0].clock, 1), "BL_BIGROSE");
            }
            world.effects.push(fx);
        }
        Ok(())
    }

    /// 72AD30。XY 线性，Z 在顶点前减速、后加速。终点将两个时钟分别推进到对应的第二帧。
    fn flight(&mut self, r: &mut CharacterRuntime, world: &mut ObjectWorld) -> Result<()> {
        let Some(RoseFlight {
            registration: id,
            origin: [x, y, z],
            launch,
            dx: [from, to],
            z: [start, peak, end],
            times: [up, down],
        }) = self.flight
        else {
            return Ok(());
        };
        let Some(fx) = world.effects.iter_mut().find(|fx| fx.registration == id) else {
            self.flight = None;
            return Ok(());
        };
        let now = r.resources.now_ms;
        let t = now.wrapping_sub(launch);
        let dx = GetUniformVelocity(from as f32, to as f32, t, up + down);
        let height = if t < up {
            crate::random::interpolate_curve((z + start) as f32, (z + peak) as f32, t, up, true)
        } else {
            crate::random::interpolate_curve(
                (z + peak) as f32,
                (z + end) as f32,
                t - up,
                down,
                false,
            )
        };
        fx.position = [
            x + if fx.right { dx } else { -dx },
            y,
            crate::numeric::truncate_i32(height),
        ];
        if t >= up + down {
            for clock in std::iter::once(&mut fx.animation)
                .chain(fx.attached.iter_mut().map(|a| &mut a.clock))
            {
                clock.sample_elapsed(GetFrameStartTime(clock, 2), now)?;
            }
            r.resources.play("BL_ROSE_BURST");
            self.flight = None;
        }
        Ok(())
    }
    /// 71EFCD 口令只跟随本次角色动作，队伍的 PTL 和退场另按管理者时钟推进。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        gun: &Gunner,
    ) -> Result<()> {
        self.flight(r, world)?;
        if GetState(&r.action).job::<GunnerState>() == Some(GunnerState::BlackRose)
            && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
            && let Some(s) = r.resources.motions.motion_snapshot()
        {
            if !self.voiced && GetCurrentFrameIndex(&s) >= 8 {
                // 71F04F、71F059。取当前武器站立射击的枪口位置和火光变体，不产生实际子弹。
                let now = r.resources.now_ms;
                let right = GetDirection(&r.resources) == Direction::Right;
                let (path, clip) = &gun.flashes[0];
                let mut animation = CreateAnimation(clip.clone(), now)?;
                animation.set_speed(r.resources.animation_percent)?;
                ProcAnimation(&mut animation, now)?;
                fx.following.push(crate::jobs::player::FollowingEffect {
                    variation: [0, super::super::ammo::variation(r)],
                    path: path.clone(),
                    animation,
                    mirrored: !right,
                    offset: gun.offset(0, false, true, right),
                });
                r.resources.play("BL_CONCENTRIC_FIRE");
                self.voiced = true;
            }
            if IsMyControlObject(r) && s.finished {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        }
        world.advance_black_rose(r)
    }
    /// 旧场景的图形引用和未消费的创建资格随物件表清理。
    pub(super) fn clear_room(&mut self) {
        self.expected = None;
        self.flight = None;
    }
    /// 94500B 队员各自占用一次创建名额，接收端在 05 准备和出手后才接受对应 15。
    pub(super) fn receive(
        &mut self,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        bytes: &[u8],
        now: i32,
    ) -> Result<bool> {
        if p.index != MANAGER {
            return world.receive_black_rose_member(p, bytes, now);
        }
        let Some((e, b)) = self.expected.as_ref() else {
            return Ok(false);
        };
        // 719983 的坐标来自施放席，观察席的角色坐标尚可停留在上一次 04h。
        if !p.matches_creation(e) || bytes != b {
            return Ok(false);
        }
        crate::global::projectile::SendCreatePassiveObjectPacketPos(world, self.definition.clone(), p, b.clone(), now, false)?;
        self.expected = None;
        Ok(true)
    }
}
