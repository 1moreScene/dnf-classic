//! CNGunner 的普通、向下及跳跃射击使用相同的对象发射器。
use super::super::{basic::BasicJob, player::{FollowingEffect,PlayerEffects}};
use super::{HEAD_SHOT,LIFT_SHOT};
use crate::animation::{AnimationClip, CNRDAnimation};
use crate::skill::SkillModifierChain;
use crate::{
    character::{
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

/// 704E70、704F20、704F70 分别处理拔枪、收枪和握枪。踏射和普通射击共用。
pub(super) struct WeaponSounds {
    pub draw: &'static str,
    jump: &'static str,
    grab: &'static str,
    pub holster: &'static str,
}

/// 0 至 3 走枪械分支，手弩单独选择四组音效。
pub(super) fn sounds(kind: GunnerWeapon) -> WeaponSounds {
    if kind == GunnerWeapon::Bowgun {
        WeaponSounds { draw: "BOWGUN_DRAW1", jump: "BOWGUN_DRAW3", grab: "BOWGUN_GRAB", holster: "BOWGUN_IN" }
    } else {
        WeaponSounds { draw: "GUN_DRAW1", jump: "GUN_DRAW3", grab: "GUN_GRAB", holster: "GUN_IN" }
    }
}

struct Shot {
    mode: usize,
    draw: i32,
    next: i32,
    end: i32,
    fired: bool,
    skill: Option<i32>,
}
/// 71611D 和 717352 的两个私有阶段表，准备动作与发射动作使用不同的主体。
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Drawing {
        skill: Option<i32>,
    },
    Sliding(super::slide::Slide),
    JumpDrawing,
    Firing(Shot),
    // 7169CF 换装填动画后仍属同一次普攻。保留本次发射参数到下一条角色状态。
    Reload(Shot),
    JumpEnd,
}
pub struct Gunner {
    pub(super) info: GunInfo,
    ammo: super::ammo::AmmoResources,
    defaults: [i32; 10],
    collision: Arc<CollisionAnimations>,
    slide: super::slide::SlideResources,
    lift_flashes: [EffectClip; 2],
    lift_bullet: EffectClip,
    head_flashes: [EffectClip; 2],
    head_hits: Arc<[EffectClip; 2]>,
    flashes: Vec<(String, Arc<AnimationClip>)>,
    pub(super) emitters: Vec<ObjectEmitter>,
    female: bool,
    delay_rate: f32,
    draw_rate: f32,
    current: Stage,
    count: i32,
    triple_clutch:bool,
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
        // 705E50 按实际枪械子类型拼接三种方向，左轮与自动手枪共用 Pistol。
        let suffix=match kind {GunnerWeapon::Revolver|GunnerWeapon::AutomaticPistol=>"pistol",
            GunnerWeapon::Rifle=>"musket",GunnerWeapon::HandCannon=>"handcannon",GunnerWeapon::Bowgun=>"bowgun"};
        let flashes = ["up", "down", "jump"]
            .into_iter()
            .map(|direction| {
                let path =
                    format!("character/gunner/effect/animation/shooteffect/{direction}{suffix}.ani");
                let ani = dnf_pvf::ani::Animation::parse(&a.read(&path)?)?;
                Ok((path, Arc::new(AnimationClip::from_animation(&ani)?)))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            ammo: super::ammo::AmmoResources::load(a,kind)?,
            flashes,
            lift_flashes: [
                EffectClip::load(a, "character/gunner/effect/animation/liftshotup.ani")?,
                EffectClip::load(a, "character/gunner/effect/animation/liftshotdown.ani")?,
            ],
            head_flashes: [
                EffectClip::load(a,"character/gunner/effect/animation/headshotup.ani")?,
                EffectClip::load(a,"character/gunner/effect/animation/headshotdown.ani")?,
            ],
            head_hits: Arc::new([
                EffectClip::load(a,"character/gunner/effect/animation/headshotmonsterdown.ani")?,
                EffectClip::load(a,"character/gunner/effect/animation/headshotmonsterup.ani")?,
            ]),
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
            triple_clutch:false,
        })
    }
    /// 6FD950、6FD9B0 读取子弹坐标，6FD9E0、6FDA70 读取火光坐标。两者经 6FE330 修正。
    fn offset(&self, mode: usize, last: bool, flash: bool, right: bool) -> [i32; 3] {
        // 71AF05…71AF3E、71C154…71C17B 在两种方向及跳射分别查 +644。
        // DD4B90、DD4BD8、DD4C20 与 DD4888、DD48D0、DD4918 每行三轴。弹体起点不查枪型。
        const FLASH: [[[[i32; 3]; 3]; 5]; 2] = [
            [
                [[86,0,117], [80,0,76], [53,0,64]],
                [[87,0,121], [80,0,79], [51,0,64]],
                [[108,0,122], [97,0,66], [66,0,50]],
                [[100,0,109], [92,0,70], [66,0,52]],
                [[75,0,114], [80,0,76], [53,0,60]],
            ],
            [
                [[84,0,102], [75,0,72], [59,0,56]],
                [[85,0,106], [77,0,68], [60,0,55]],
                [[106,0,107], [94,0,55], [78,0,41]],
                [[98,0,94], [89,0,59], [65,0,36]],
                [[73,0,99], [77,0,65], [62,0,49]],
            ],
        ];
        let (bullet, extra) = if self.female {
            (
                [[45, 0, 104], [41, 0, 79], [38, 0, 67]],
                [[46, -6], [46, -5], [0, 0]],
            )
        } else {
            (
                [[47, 0, 119], [44, 0, 90], [30, 0, 83]],
                [[38, -7], [34, -5], [7, 7]],
            )
        };
        let mut v = if flash {
            FLASH[usize::from(self.female)][self.ammo.kind.index()][mode]
        } else {
            bullet[mode]
        };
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
        super::super::basic::select_extra_motion(r,index)
    }
    /// 703070 与 702FB0 分别处理拔枪和收招，角色攻速先按单精度保存。
    pub(super) fn rate(&self, r: &CharacterRuntime, draw: bool) -> i32 {
        let speed = (f64::from(r.resources.attributes.attack_speed) * f64::from(0.001_f32)) as f32;
        let (base, factor) = if draw {
            // 7030C2..7030D6 仅手炮在拔枪阶段乘精通倍率，收招继续使用原速度。
            let speed = if self.ammo.kind == GunnerWeapon::HandCannon {
                speed * r.resources.weapon_mastery.draw_rate.unwrap_or(1.)
            } else {speed};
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
            Stage::Drawing { skill: Some(_) }
                | Stage::Firing(Shot {
                    skill: Some(_),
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
        world: &mut ObjectWorld,
        args: &[i32],
        start_skill: Option<i32>,
        previous_state:CharacterState,
        modifier: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let old = std::mem::take(&mut self.current);
        let jump = r.action.state == CharacterState::JumpAttack;
        if !jump && r.action.state==CharacterState::NormalAttack && previous_state!=CharacterState::NormalAttack {
            // 7162AB 只在首次进入本次射击时更新，后续拔枪、发射与换弹保留同一标记。
            self.triple_clutch=start_skill==Some(LIFT_SHOT) && previous_state.job::<super::GunnerState>()==Some(super::GunnerState::FastKnee);
        }
        if !jump && r.action.state != CharacterState::NormalAttack {
            self.count = 0;
            if r.action.state == CharacterState::DashAttack {
                let Stage::Sliding(slide) = old else {
                    anyhow::bail!("missing gunner dash attack entry")
                };
                slide.hold(r,modifier)?;
                self.current = Stage::Sliding(slide);
            }
            return Ok(());
        }
        let last = !jump && r.action.attack_index == 1;
        if jump {
            r.action.jump_attack_limit = super::ammo::jump_limit(r,self.ammo.kind,self.info.integers[1],modifier);
            // 原跳射次数只统计实际射击，准备和收招再次收到同一状态号都不算一发。
            r.action.jump_attack_count = self.count;
        }
        let draw = start_skill.is_some()
            || matches!(old, Stage::Idle)
            || (last && matches!(old, Stage::Firing(Shot { mode: 0 | 1, .. })));
        if draw {
            let rate = self.rate(r, true);
            // 716F8C…716FEB 保留原 [0,0] 速度来源及等级一列倍率，交公共移动控制处理。
            let multiplier=if start_skill==Some(HEAD_SHOT) {
                1.+r.skills.skills[&HEAD_SHOT].level_data(1,r.skills.skills[&HEAD_SHOT].level,Some(modifier)) as f32*0.01
            }else{1.};
            r.movement.set_rates(
                [i32::from(jump), 0],
                [rate; 2],
                [multiplier; 2],
                &mut r.physics,
                &mut r.resources,
            )?;
            self.current = if jump {
                super::ammo::hover(r,fx,false)?;
                r.resources.play(sounds(self.ammo.kind).jump);
                Stage::JumpDrawing
            } else {
                // 71BE0E..71BE86 首发在准备期第一次更新，末发等到第 2 帧。
                r.resources
                    .sound_at_frame(if last { 2 } else { 0 }, sounds(self.ammo.kind).draw);
                Stage::Drawing {
                    skill: start_skill,
                }
            };
            if let Some(skill)=start_skill {
                // 7161DD、716FF1、7171DB，末发拔枪从第 2 帧开始；技能语音与握枪声分别触发。
                self.count = 0;
                let first=if skill==LIFT_SHOT && self.triple_clutch {
                    r.resources.motions.current().context("missing shot body")?.1.clip.frames.len() as i32-3
                }else{2};
                r.resources.motions.seek_frame(first,r.resources.now_ms)?;
                r.resources.play(match (skill,self.female) {
                    (HEAD_SHOT,false)=>"R_GN_HEAD_SHOT",
                    (HEAD_SHOT,true)=>"R_FG_HSHOT",
                    (_,false)=>"R_GN_RISING_SHOT",
                    (_,true)=>"FG_RISINGSHOT",
                });
                // 7161F5 只对地图本机主角调用 5609F0；APC 控制权不等于本机角色。
                if skill==HEAD_SHOT && r.controlling && modifier.ai.is_none()
                    && let Some(shake)=r.skills.skills[&HEAD_SHOT].shake_screen(-1) {
                    world.outputs.push((0,r.position(),r.resources.facing==MovementDirection::Right,crate::action::Command::Shake(shake)));
                }
            }
            return Ok(());
        }
        let skill = if last {if let Stage::Drawing { skill }=old {skill}else{None}}else{None};
        if jump && self.count >= r.action.jump_attack_limit {
            return self.finish(r, jump);
        }
        let mode = if jump {
            2
        } else {
            usize::from(args.get(1) == Some(&1))
        };
        // 71690F..71699D，首发与末发各有一次握枪声，空中另走 717352。
        if !jump && (last || self.count == 0) {
            r.resources.play(sounds(self.ammo.kind).grab);
        }
        self.count += 1;
        if jump {
            super::ammo::hover(r,fx,true)?;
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
            + if skill==Some(LIFT_SHOT) {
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
            skill,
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
        if !jump && !matches!(self.current,Stage::Firing(Shot{skill:Some(HEAD_SHOT),..})) {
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
        fx: &mut PlayerEffects,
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
                return slide.update(&self.slide, r, world, fx, elapsed);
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
        let skill = s.skill;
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
            if let Some(skill)=skill {
                // 71B997/71BA2E..71BB12 额外枪口光和普通枪口光共用 6FD9E0 的坐标。
                let flash = if skill==HEAD_SHOT {&self.head_flashes[mode]}else{&self.lift_flashes[mode]};
                fx.following.push(FollowingEffect {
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
            fx.following.push(FollowingEffect {
                // 705FC7..706002 传入 (0,728EE0())，无特殊弹药的返回值为 4。
                variation: [0, super::ammo::variation(r)],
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
                self.install_shot(object, r, modifier, mode, skill, last)?;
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
            // 72135D 再读取当前附加与枪械。滞空中效果到期时也能按真实上限收招。
            r.action.jump_attack_limit=super::ammo::jump_limit(r,self.ammo.kind,self.info.integers[1],modifier);
            if elapsed >= s.next && (self.count >= r.action.jump_attack_limit || attack) {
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
            if last && skill!=Some(LIFT_SHOT) {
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
    pub(super) fn install_shot(
        &self,
        object: &mut crate::passive_object::PassiveObject,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
        mode: usize,
        skill: Option<i32>,
        last: bool,
    ) -> Result<()> {
        let jump = mode == 2;
        let now = r.resources.now_ms;
        // 677546..677552、677A6A..677AC7。普通弹只在地面普攻索引 1 时追加末发效果。
        if let Some(attack) = &mut object.attack {
            attack.attack_direction = if mode == 0 { 1 } else { 2 };
            if skill==Some(HEAD_SHOT) {
                // 677567…67768C 叠加普通弹倍率、贯穿和暴击，不覆盖已有固定伤害。
                let skill=&r.skills.skills[&HEAD_SHOT];
                attack.stuck=-1000.;
                attack.damage_bonus=attack.damage_bonus.wrapping_add(skill.attack_percent(0,Some(modifier))-100);
                attack.critical_hit+=skill.level_data(2,skill.level,Some(modifier)) as f32*0.1;
                if let Some(power)=&mut object.piercing_power {*power=power.wrapping_add(skill.level_data(3,skill.level,Some(modifier)));}
            } else if skill==Some(6) {
                super::punisher::install_bullet(attack,r,modifier)?;
            } else if skill==Some(LIFT_SHOT) {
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
                if self.triple_clutch && let Some(triple)=r.skills.skills.get(&32).filter(|s|s.level>0) {
                    super::super::basic::multiply_skill_damage(attack,triple.level_data(1,triple.level,Some(modifier)));
                }
            } else if !jump && last {
                attack.damage_bonus = attack.damage_bonus.wrapping_add(200);
                attack.damage_reaction = 2;
            }
        }
        self.ammo.install(object,r,skill,mode)?;
        if skill==Some(LIFT_SHOT) && self.ammo.kind != GunnerWeapon::HandCannon {
            // 678CF9…678D90 手炮跳过浮空弹附层。手弩的水平修正 -15，下射再修正 -8。
            let offset = if self.ammo.kind == GunnerWeapon::Bowgun {
                [-15, if mode == 1 {-8} else {0}]
            } else {[0;2]};
            object
                .attached
                .push(crate::passive_object::AttachedAnimation {
                    offset,
                    scale: 1.,
                    ground: false,
                    path: self.lift_bullet.path.into(),
                    clock: self.lift_bullet.start(now)?,
                    layer: 1,
                });
        }
        // 677CDC..677CF9 从 +33B4 复制到子弹的 +8A4。
        object.success_sound = Some(self.info.strings[if skill==Some(HEAD_SHOT) {6}else{5}].clone());
        object.gunner_headshot=(skill==Some(HEAD_SHOT)).then(||self.head_hits.clone());
        object.gunner_bullet = true;
        // 67921F…679313 只有前三种枪使用通用撞地、撞墙动画。弩箭由独立命中层接管。
        object.collision = matches!(self.ammo.kind,GunnerWeapon::Revolver|GunnerWeapon::AutomaticPistol|GunnerWeapon::Rifle)
            .then(||self.collision.clone());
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
        self.install_shot(object, r, modifier, mode, shot.skill, last)
    }
}

/// 原独立弹安装的十八组输入覆盖两性、三级原参数与既有倍率/贯穿/暴击，不归零初值。
#[cfg(test)]
#[test]
fn noirpera_apc_headshot_parameters()->Result<()> {
    use super::super::player::PlayerCharacter;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let report:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/gunner-shot.json"))?)?;
    for row in report["bullet_rotations"].as_array().unwrap() {
        let actual=crate::particle::screen_rotation([row["yaw"].as_i64().unwrap() as f32,row["pitch"].as_i64().unwrap() as f32]);
        assert!((actual-row["rotation"].as_f64().unwrap() as f32).abs()<0.000001,"{row:?}: {actual}");
    }
    for row in report["headshot_parameters"].as_array().unwrap() {
        let female=row["female"].as_bool().unwrap();let level=row["level"].as_u64().unwrap() as u8;
        let mut actor=PlayerCharacter::load_job(&pvf,if female {5}else{2},[300.,300.,0.],0,0,60,1)?;
        actor.install_skills(&pvf,&[[5,level]])?;
        let gun=Gunner::load(&pvf,if female {BasicJob::AtGunner}else{BasicJob::Gunner},GunnerWeapon::Revolver)?;
        actor.objects.create(Arc::new(crate::passive_object::ObjectDefinition::load(&pvf,22001)?),[350.,300.,100.],true,0)?;
        let object=&mut actor.objects.instances[0];
        let attack=object.attack.as_mut().context("missing bullet attack")?;
        attack.damage_bonus=row["initial_bonus"].as_i64().unwrap() as i32;
        attack.damage=row["initial_fixed"].as_f64().unwrap() as f32;
        attack.critical_hit=row["initial_critical"].as_f64().unwrap() as f32;
        object.piercing_power=Some(row["initial_piercing"].as_i64().unwrap() as i32);
        gun.install_shot(object,&mut actor.runtime,&mut actor.skill_environment.modifier,0,Some(HEAD_SHOT),true)?;
        let attack=object.attack.as_ref().unwrap();
        assert_eq!(attack.damage_bonus,row["damage_bonus"].as_i64().unwrap() as i32);
        assert_eq!(attack.damage,row["fixed"].as_f64().unwrap() as f32);
        assert_eq!(attack.critical_hit,row["critical"].as_f64().unwrap() as f32);
        assert_eq!(attack.stuck,row["stuck"].as_f64().unwrap() as f32);
        assert_eq!(object.piercing_power,Some(row["piercing"].as_i64().unwrap() as i32));
        assert_eq!(object.success_sound.as_deref(),Some("R_GUN_HEADHIT"));
        assert!(!object.attached.iter().any(|a|a.path.ends_with("/liftshot.ani")));
    }
    Ok(())
}

/// 逐项比对 6FD9E0、6FDA70 → 6FE330 输出。两种角色各五类枪、三种射法、两次发射及左右朝向。
#[test]
fn gunner_muzzle_positions() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &dnf_pvf::KeyMaterial::default())?;
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/at-gunner-common.json"),
    )?)?;
    let mut count = 0;
    for actor in report["samples"].as_array().unwrap() {
        let job = if actor["job"] == 5 { BasicJob::AtGunner } else { BasicJob::Gunner };
        for (kind, modes) in actor["weapons"].as_array().unwrap().iter().enumerate() {
            let gun = Gunner::load(&pvf, job, GunnerWeapon::try_from(kind as i32).unwrap())?;
            for (mode, row) in modes.as_array().unwrap().iter().enumerate() {
                for (i, expected) in row["offsets"].as_array().unwrap().iter().enumerate() {
                    let offset = gun.offset(mode, i >= 2, true, i % 2 == 1);
                    assert_eq!(offset, serde_json::from_value::<[i32; 3]>(expected.clone())?,
                               "job={} kind={kind} mode={mode} i={i}", actor["job"]);
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, 120);
    Ok(())
}
