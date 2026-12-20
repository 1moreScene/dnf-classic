//! CNGunner 的普通、向下及跳跃射击使用相同的对象发射器。
use super::super::{basic::BasicJob, player::FollowingEffect};
use super::LIFT_SHOT;
use crate::animation::{AnimationClip, CNRDAnimation};
use crate::skill::SkillModifierChain;
use crate::{
    character::{
        action_entry::ActionMotion,
        actions::CommonCommandMatches,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CharacterState, PauseKind},
    },
    particle::Emitter,
    passive_object::{CollisionAnimations, EffectClip, ObjectEmitter, ObjectWorld},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, particle::GunInfo, passive_object::declarations};
use crate::character::weapon::GunnerWeapon;
use std::sync::Arc;

struct Shot {
    mode: usize,
    draw: i32,
    next: i32,
    end: i32,
    fired: bool,
    lift_shot: bool,
}
/// 71611D 和 717352 的两个私有阶段表，准备动作与发射动作使用不同的主体。
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Drawing {
        lift_shot: bool,
    },
    Sliding(super::slide::Slide),
    JumpDrawing,
    Firing(Shot),
    // 7169CF 换装填动画后仍属同一次普攻。保留本次发射参数到下一条角色状态。
    Reload(Shot),
    JumpEnd,
}
pub struct Gunner {
    info: GunInfo,
    defaults: [i32; 10],
    collision: Arc<CollisionAnimations>,
    slide: super::slide::SlideResources,
    lift_flashes: [EffectClip; 2],
    lift_bullet: EffectClip,
    flashes: Vec<(String, Arc<AnimationClip>)>,
    emitters: Vec<ObjectEmitter>,
    female: bool,
    delay_rate: f32,
    draw_rate: f32,
    current: Stage,
    count: i32,
}
impl Gunner {
    /// 706660 → 7057C5。只覆盖当前实例提供且不等于 -1 的列，同子类换装也从原 ETC 恢复。
    pub(in crate::jobs) fn install_equipment(&mut self, values: &[i32]) {
        let mut columns = self.defaults;
        for (column, &value) in columns.iter_mut().zip(values) {
            if value != -1 {
                *column = value;
            }
        }
        self.info.integers = columns;
        for emitter in &mut self.emitters {
            emitter.piercing_power = Some(columns[8]);
        }
    }

    /// 返回当前射击实际读取的十列，供装备装卸和动作回归核对。
    pub(in crate::jobs) fn columns(&self) -> &[i32; 10] {
        &self.info.integers
    }
    /// 原 705710 的三条发射路径与 702E90 的职业倍率。
    pub fn load(a: &Archive, job: BasicJob, kind: GunnerWeapon) -> Result<Self> {
        let info = GunInfo::load(a, kind.index())?;
        let female = job == BasicJob::AtGunner;
        let (delay_rate, draw_rate) = if female {
            let fields = declarations(&a.read("data/skill/gunner.sd")?)?;
            let rate = |name: &str| -> Result<f32> {
                Ok(fields
                    .iter()
                    .filter(|d| d.tag == "[float]")
                    .flat_map(|d| d.values.as_chunks::<2>().0)
                    .find(|p| p[0] == name)
                    .context("missing gun delay rate")?[1]
                    .parse()?)
            };
            (
                rate("at gun shoot delay rate")?,
                rate("at gun draw speed rate")?,
            )
        } else {
            (1., 1.)
        };
        let emitters = info.strings[..3]
            .iter()
            .map(|p| {
                let mut emitter = ObjectEmitter::load(a, p)?;
                // 7058DC 的第九列写入 +340C，67990F 将其复制给子弹的 +530。
                emitter.piercing_power = Some(info.integers[8]);
                Ok(emitter)
            })
            .collect::<Result<_>>()?;
        // 705E50、706090 的初装分支分别拼接 Up、Down、Jump 与 Pistol.ani。
        let flashes = ["up", "down", "jump"]
            .into_iter()
            .map(|direction| {
                let path =
                    format!("character/gunner/effect/animation/shooteffect/{direction}pistol.ani");
                let ani = dnf_pvf::ani::Animation::parse(&a.read(&path)?)?;
                Ok((path, Arc::new(AnimationClip::from_animation(&ani)?)))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            flashes,
            lift_flashes: [
                EffectClip::load(a, "character/gunner/effect/animation/liftshotup.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/liftshotdown.ani")?,
            ],
            lift_bullet: EffectClip::load(
                a,
                "character/gunner/effect/animation/bullet/liftshot.ani",
            )?,
            slide: super::slide::SlideResources::load(a, female)?,
            // 679313..6793DC 的普通弹对象回调，本地初装共用同一对资源。
            collision: Arc::new(CollisionAnimations {
                floor: EffectClip::load(
                    a,
                    "character/gunner/effect/animation/hiteffect/collisionfloor.ani",
                )?,
                wall: EffectClip::load(
                    a,
                    "character/gunner/effect/animation/hiteffect/collisionwall.ani",
                )?,
            }),
            defaults: info.integers,
            info,
            emitters,
            female,
            delay_rate,
            draw_rate,
            current: Stage::Idle,
            count: 0,
        })
    }
    /// 6FD950、6FD9B0 读取子弹坐标，6FD9E0、6FDA70 读取火光坐标。两者经 6FE330 修正。
    fn offset(&self, mode: usize, last: bool, flash: bool, right: bool) -> [i32; 3] {
        let (base, extra) = if self.female {
            (
                if flash {
                    [[84, 0, 102], [75, 0, 72], [59, 0, 56]]
                } else {
                    [[45, 0, 104], [41, 0, 79], [38, 0, 67]]
                },
                [[46, -6], [46, -5], [0, 0]],
            )
        } else {
            (
                if flash {
                    [[86, 0, 117], [80, 0, 76], [53, 0, 64]]
                } else {
                    [[47, 0, 119], [44, 0, 90], [30, 0, 83]]
                },
                [[38, -7], [34, -5], [7, 7]],
            )
        };
        let mut v = base[mode];
        if last {
            v[0] += extra[mode][0];
            v[2] += extra[mode][1];
        }
        if !flash && mode == 2 && !self.female {
            let shift = if last { 4 } else { -4 };
            v[1] += shift;
            v[2] += shift;
        }
        if !right {
            v[0] = -v[0];
        }
        v
    }
    /// 原射击子状态使用 etc motion 下标，重置同一主体的时间轴。
    fn select(r: &mut CharacterRuntime, index: usize) -> Result<()> {
        let res = &mut r.resources;
        let body = res
            .motions
            .body_motion(ActionMotion::Extra, index)
            .context("missing gunner motion")?;
        res.motions.select_body(Some(body))?;
        res.motions.restart(res.now_ms)?;
        res.motions
            .change_speed(res.animation_percent, res.now_ms)?;
        res.motions.advance(res.now_ms)?;
        Ok(())
    }
    /// 703070 与 702FB0 分别处理拔枪和收招，角色攻速先按单精度保存。
    fn rate(&self, r: &CharacterRuntime, draw: bool) -> i32 {
        let speed = (f64::from(r.resources.attributes.attack_speed) * f64::from(0.001_f32)) as f32;
        let (base, factor) = if draw {
            // 7030C2..7030D6 仅手炮在拔枪阶段乘精通倍率，收招继续使用原速度。
            let speed = speed * r.resources.weapon_mastery.draw_rate.unwrap_or(1.);
            (self.info.integers[9], speed * self.draw_rate)
        } else {
            (self.info.integers[5], speed)
        };
        crate::numeric::truncate_i32(f64::from(base) * f64::from(factor)).max(1)
    }
    /// 原 +490 在准备和射击期接管空中完成，触地仍走公共落地分支。
    pub fn owns_jump_completion(&self) -> bool {
        matches!(
            &self.current,
            Stage::JumpDrawing | Stage::Firing(Shot { mode: 2, .. })
        )
    }
    /// +3414 对应的技能在拔枪和实际发射两个阶段都禁止普攻强制取消。
    pub fn shooting_skill(&self) -> bool {
        matches!(
            self.current,
            Stage::Drawing { lift_shot: true }
                | Stage::Firing(Shot {
                    lift_shot: true,
                    ..
                })
        )
    }
    /// 70D1F9 在公共入口重写速度和主体前保存滑铲参数。
    pub fn prepare_slide(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        self.current = Stage::Sliding(super::slide::Slide::prepare(r)?);
        Ok(())
    }
    /// 71611D..7164E3 和 717352..71773C 根据旧阶段决定继续普通主体还是切换到 etc 动作。
    pub fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        args: &[i32],
        start_lift: bool,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let old = std::mem::take(&mut self.current);
        let jump = r.action.state == CharacterState::JumpAttack;
        if !jump && r.action.state != CharacterState::NormalAttack {
            self.count = 0;
            if r.action.state == CharacterState::DashAttack {
                let Stage::Sliding(slide) = old else {
                    anyhow::bail!("missing gunner dash attack entry")
                };
                slide.hold(r)?;
                self.current = Stage::Sliding(slide);
            }
            return Ok(());
        }
        let last = !jump && r.action.attack_index == 1;
        if jump {
            r.action.jump_attack_limit = self.info.integers[1];
            // 原跳射次数只统计实际射击，准备和收招再次收到同一状态号都不算一发。
            r.action.jump_attack_count = self.count;
        }
        let draw = start_lift
            || matches!(old, Stage::Idle)
            || (last && matches!(old, Stage::Firing(Shot { mode: 0 | 1, .. })));
        if draw {
            let rate = self.rate(r, true);
            r.movement.set_rates(
                [i32::from(jump), 0],
                [rate; 2],
                [1.; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
            self.current = if jump {
                r.resources.play("GUN_DRAW3");
                Stage::JumpDrawing
            } else {
                // 71BE0E..71BE86 首发在准备期第一次更新，末发等到第 2 帧。
                r.resources
                    .sound_at_frame(if last { 2 } else { 0 }, "GUN_DRAW1");
                Stage::Drawing {
                    lift_shot: start_lift,
                }
            };
            if start_lift {
                // 7161DD、716FF1、7171DB，末发拔枪从第 2 帧开始；技能语音与握枪声分别触发。
                self.count = 0;
                r.resources.motions.seek_frame(2, r.resources.now_ms)?;
                r.resources.play(if self.female {
                    "FG_RISINGSHOT"
                } else {
                    "R_GN_RISING_SHOT"
                });
            }
            return Ok(());
        }
        let lift_shot = last && matches!(old, Stage::Drawing { lift_shot: true });
        if jump && self.count >= self.info.integers[1] {
            return self.finish(r, jump);
        }
        let mode = if jump {
            2
        } else {
            usize::from(args.get(1) == Some(&1))
        };
        // 71690F..71699D，首发与末发各有一次握枪声，空中另走 717352。
        if !jump && (last || self.count == 0) {
            r.resources.play("GUN_GRAB");
        }
        self.count += 1;
        if jump {
            r.action.jump_attack_count = self.count;
        }
        r.movement
            .set_rates([0; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        Self::select(
            r,
            if jump {
                5
            } else {
                2 * usize::from(last) + mode
            },
        )?;
        let speed = r.resources.attributes.attack_speed;
        ensure!(speed > 0, "invalid gunner attack speed");
        let factor = (1000. / f64::from(speed)) as f32 * self.delay_rate;
        let delay = |n: i32| crate::numeric::truncate_i32(f64::from(n) * f64::from(factor));
        // 717643 的跳射沿用跳跃状态计时，702E90 返回的延时加在当前已用时间上。
        let draw = r
            .resources
            .now_ms
            .wrapping_sub(r.resources.state_started_ms)
            + delay(self.info.integers[3]);
        let next = draw + delay(self.info.integers[4]);
        let rate = self.rate(r, false);
        let end = next
            + if lift_shot {
                // 7165D5..716632，收招用本职业 SKL 静态列零和 702FB0 的速率。
                r.skills.skills[&LIFT_SHOT]
                    .static_data(0, Some(modifier))
                    .wrapping_mul(1000)
                    / rate
            } else if last {
                100000 / rate
            } else {
                (250000 / rate).max(125)
            };
        self.current = Stage::Firing(Shot {
            mode,
            draw,
            next,
            end,
            fired: false,
            lift_shot,
        });
        Ok(())
    }
    /// 7169CF 与 717520 分别装入装填和空中结束主体。
    fn finish(&mut self, r: &mut CharacterRuntime, jump: bool) -> Result<()> {
        let rate = self.rate(r, false);
        r.movement.set_rates(
            [0; 2],
            [1000, rate],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if !jump {
            r.resources.play(if self.female {
                "R_FG_FINALSHOT"
            } else {
                "R_GN_FINAL_SHOT"
            });
        }
        self.current = if jump {
            Stage::JumpEnd
        } else {
            let Stage::Firing(shot) = std::mem::take(&mut self.current) else {
                anyhow::bail!("reload without a firing action")
            };
            Stage::Reload(shot)
        };
        Self::select(r, if jump { 8 } else { 4 })
    }
    /// 71BFF2..71C142 跳射后水平后移，并将垂直速度减半后加上默认武器的第二个轴参数。
    fn recoil(&self, r: &mut CharacterRuntime) -> Result<()> {
        use crate::character::{
            movement::MovementAxisParameters, movement_control::MovementAxisControl,
            state::GravityMode,
        };
        let facing = r.resources.facing;
        let input = r.resources.input_directions[0];
        let power = self.info.integers[2];
        let speed = if input == facing {
            0
        } else if input == facing.opposite() {
            power + 286 * r.resources.attributes.movement_speed / 1000
        } else {
            power
        };
        r.movement.set_axis_parameters(
            0,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: speed,
                    diagonal_speed: speed,
                    acceleration: 0,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: false,
            },
            &mut r.physics,
        )?;
        super::super::basic::directions(r, [facing.opposite(), MovementDirection::Stopped])?;
        r.action.set_gravity(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        r.physics
            .set_velocity(2, r.physics.axes[2].velocity * 0.5 + power as f32)?;
        Ok(())
    }
    /// 720FEB..721394 在准备末帧重新请求同状态，71AEAE、71BF6D 各自仅发射一次。
    pub fn update(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        following: &mut Vec<FollowingEffect>,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if r.movement.pause_kind != PauseKind::None {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let elapsed = now.wrapping_sub(r.resources.state_started_ms);
        let down = i32::from(r.resources.input_directions[1] == MovementDirection::Down);
        let Some((_, body)) = r.resources.motions.current() else {
            return Ok(());
        };
        let frame = body.frame;
        let last_frame = Some(body.clip.frames.len() - 1);
        let finished = body.finished;
        let landed = r.vertical_motion == crate::physics::AxisMotionState::Blocked;
        let s = match &mut self.current {
            Stage::Sliding(slide) => {
                return slide.update(&self.slide, r, world, following, elapsed);
            }
            Stage::Drawing { .. } => {
                if frame == last_frame {
                    r.queue.request(
                        CharacterState::NormalAttack,
                        vec![r.action.attack_index, down],
                        0,
                        r.controlling,
                        false,
                    );
                }
                return Ok(());
            }
            Stage::JumpDrawing => {
                if finished && !landed {
                    r.queue
                        .request(CharacterState::JumpAttack, vec![], 0, r.controlling, false);
                }
                return Ok(());
            }
            Stage::Firing(s) => s,
            _ => return Ok(()),
        };
        let mode = s.mode;
        let lift_shot = s.lift_shot;
        let jump = mode == 2;
        if jump && landed {
            return Ok(());
        }
        let last = if jump {
            self.count % 2 == 1
        } else {
            r.action.attack_index == 1
        };
        if elapsed >= s.draw && !s.fired {
            if jump {
                Self::select(r, if last { 6 } else { 7 })?;
                self.recoil(r)?;
            } else {
                r.resources.motions.seek_frame(1, now)?;
            }
            let right = r.resources.facing == MovementDirection::Right;
            // 71BB17..71BBD3、71C147..71C22E 先建立火光，随后由控制端发射独立对象。
            if lift_shot {
                // 71BA2E..71BB12 额外枪口光和普通枪口光共用 6FD9E0 的坐标。
                let flash = &self.lift_flashes[mode];
                following.push(FollowingEffect {
                    variation: [0; 2],
                    path: flash.path.into(),
                    animation: flash.start(now)?,
                    mirrored: !right,
                    offset: self.offset(mode, last, true, right),
                });
            }
            let (path, clip) = &self.flashes[mode];
            let mut animation = CNRDAnimation::new(clip.clone(), now)?;
            animation.set_speed(r.resources.animation_percent)?;
            animation.advance(now)?;
            following.push(FollowingEffect {
                // 705FC7..706002 传入 (0,728EE0())，无特殊弹药的返回值为 4。
                variation: [0, 4],
                path: path.clone(),
                animation,
                mirrored: !right,
                offset: self.offset(mode, last, true, right),
            });
            if let Stage::Firing(s) = &mut self.current {
                s.fired = true;
            }
            // 71BCBC 的普通/末发选择与 71C383 跳射都不依赖本机是否创建子弹。
            r.resources
                .play(&self.info.strings[3 + usize::from(!jump && last)]);
            if !r.controlling {
                return Ok(());
            }
            let offset = self.offset(mode, last, false, right);
            let position = r.position();
            let origin = std::array::from_fn(|i| (position[i] + offset[i]) as f32);
            let start = world.instances.len();
            self.emitters[mode].emit(&mut Emitter::new(now), world, now, origin, right, || {
                r.damage.random_value()
            })?;
            // 67983B..679902、67716A..6771CF 直射与下射、跳射使用两套不同的命中 ANI。
            for object in &mut world.instances[start..] {
                self.install_shot(object, r, modifier, mode, lift_shot, last)?;
                if let Some(owner) = r.network_identity {
                    self.emitters[mode].register_emission(object, owner)?;
                }
            }
        } else if jump && finished {
            Self::select(r, 5)?;
        }
        let Stage::Firing(s) = &self.current else {
            unreachable!()
        };
        let attack = CommonCommandMatches::from_checker(&r.checker, &r.bindings).attack;
        if jump {
            if elapsed >= s.next && (self.count >= self.info.integers[1] || attack) {
                r.queue
                    .request(CharacterState::JumpAttack, vec![], 0, r.controlling, false);
            }
        } else if !last && elapsed >= s.next && attack {
            let final_index = i32::from(self.count >= self.info.integers[0] - 1);
            r.queue.request(
                CharacterState::NormalAttack,
                vec![final_index, down],
                0,
                r.controlling,
                false,
            );
        } else if elapsed >= s.end {
            if last && !lift_shot {
                self.finish(r, false)?;
            } else {
                r.queue
                    .request(CharacterState::Standing, vec![], 0, r.controlling, false);
            }
        }
        Ok(())
    }
}

impl Gunner {
    /// 677546 从发射动作和角色技能安装相同的攻击、声音及命中效果。创建完成后不再借用角色当前动作。
    fn install_shot(
        &self,
        object: &mut crate::passive_object::PassiveObject,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        mode: usize,
        lift_shot: bool,
        last: bool,
    ) -> Result<()> {
        let jump = mode == 2;
        let now = r.resources.now_ms;
        // 677546..677552、677A6A..677AC7。普通弹只在地面普攻索引 1 时追加末发效果。
        if let Some(attack) = &mut object.attack {
            attack.attack_direction = if mode == 0 { 1 } else { 2 };
            if lift_shot {
                // 677794..677898、677A8E。技能弹覆盖四项，跳过普通末发加成。
                let skill = r
                    .skills
                    .skills
                    .get(&LIFT_SHOT)
                    .context("missing shot skill")?;
                attack.damage_reaction = 2;
                attack.lift_up = skill.level_data(0, skill.level, None);
                attack.push_aside = skill.level_data(1, skill.level, None);
                super::super::basic::set_skill_damage(
                    attack,
                    skill.attack_percent(2, Some(modifier)),
                    skill.fixed_damage(3, Some(modifier)),
                )?;
            } else if !jump && last {
                attack.damage_bonus = attack.damage_bonus.wrapping_add(200);
                attack.damage_reaction = 2;
            }
        }
        if lift_shot {
            // 678CF9..678D90，初始武器的附加层跟随子弹，而非角色。
            object
                .attached
                .push(crate::passive_object::AttachedAnimation {
                    offset: [0; 2],
                    scale: 1.,
                    ground: false,
                    path: self.lift_bullet.path.into(),
                    clock: self.lift_bullet.start(now)?,
                    layer: 1,
                });
        }
        // 677CDC..677CF9 从 +33B4 复制到子弹的 +8A4。
        object.success_sound = Some(self.info.strings[5].clone());
        object.gunner_bullet = true;
        object.collision = Some(self.collision.clone());
        object.hit_effect = Some(if mode == 0 {
            "character/gunner/effect/animation/hiteffect/updefault.ani"
        } else {
            "character/gunner/effect/animation/hiteffect/downdefault.ani"
        });

        Ok(())
    }
}
impl crate::passive_object::ObjectFactory for Gunner {
    /// 同时覆盖当前武器的地面、向下和跳跃发射模板。
    fn supports(&self, index: u16) -> bool {
        self.emitters.iter().any(|e| e.template(index).is_some())
    }
    /// 71BBD3 只有控制端主动抽样。远端从发射动作恢复类型，按 15 所带的实际轨迹生成一次。
    fn receive(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: dnf_protocol::peer::PassiveObjectPacket,
    ) -> Result<()> {
        ensure!(
            !r.controlling && r.network_identity == Some(p.owner),
            "invalid PTL owner"
        );
        // 远端动画时钟可先进入装填，15 的角度、模板和身份仍须按本次末发校验。
        let (Stage::Firing(shot) | Stage::Reload(shot)) = &self.current else {
            anyhow::bail!("no active firing state")
        };
        let mode = shot.mode;
        let last = if mode == 2 {
            self.count % 2 == 1
        } else {
            r.action.attack_index == 1
        };
        let object = self.emitters[mode].receive_emission(world, r.resources.now_ms, p)?;
        self.install_shot(object, r, modifier, mode, shot.lift_shot, last)
    }
}
