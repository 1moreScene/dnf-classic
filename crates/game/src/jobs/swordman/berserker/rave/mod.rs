//! 78F246、798F84、785A38、783221。嗜魂封魔斩的吸附列表由实际命中维护。

pub(super) const INHALE: i32 = 0;
pub(super) const SLASH: i32 = 1;

use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::swordman as skill_id;
use crate::character::movement_control::RateSource;
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetFrameStartTime, IsEnd, ProcAnimation,
    Rewind, SetfRotateAngle,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use super::*;
use crate::combat::target_kind::TargetKind;
use crate::{attack::AttackActiveStatus, numeric::truncate_i32, random::interpolate_range};

/// 起手、循环、线条和终结斩按入口的原编号加载。
pub(super) fn layers() -> Vec<String> {
    let mut names = vec!["bloodyrave/typhoon".to_owned(), "bloodyrave/end".to_owned()];
    for base in ["start", "loop", "line", "sword"] {
        for i in 1..=if base == "sword" { 4 } else { 2 } {
            names.push(format!("bloodyrave/{base}{i}"));
        }
    }
    names
}

/// 77DD27～77DE09 从剑士 SD 装入的旋风绘制参数。
#[derive(Default)]
pub(super) struct Typhoon {
    start: i32,
    end: i32,
    interval: i32,
    speed: i32,
    small: f32,
    large: f32,
}

impl Typhoon {
    /// 整数段控制采样位置，浮点段给出起止倍率。
    pub(super) fn load(a: &Archive) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
        let value = Self {
            start: sd.int("br typhoon start offset")?,
            end: sd.int("br typhoon end offset")?,
            interval: sd.int("br typhoon interval")?,
            speed: sd.int("br typhoon move speed")?,
            small: *sd
                .floats
                .get("br typhoon start size")
                .context("missing typhoon start size")?,
            large: *sd
                .floats
                .get("br typhoon end size")
                .context("missing typhoon end size")?,
        };
        ensure!(
            value.interval > 0 && value.end > value.start,
            "invalid typhoon range"
        );
        Ok(value)
    }

    /// 77DE1C～77DF82 从同一时钟取帧，每隔一个采样点增加两帧，首尾一段各自渐变。
    fn sample(
        &self,
        fx: &mut PlayerEffects,
        slot: usize,
        now: i32,
        start: i32,
        alpha: i32,
    ) -> Result<()> {
        let clock = &mut fx.animations[slot].animation;
        ProcAnimation(clock, now)?;
        let count = GetAniFrameNumber(clock);
        let travel = now.wrapping_sub(start).max(0) * self.speed / 1000;
        let skip = travel / self.interval;
        let mut x = self.start + skip * self.interval - travel;
        let mut index = GetAnimationFrameIndex(clock).unwrap_or_default() + 2 * skip as usize;
        while x <= self.end {
            if x >= self.start {
                let scale = interpolate_range(
                    self.small,
                    self.large,
                    x - self.start,
                    self.end - self.start,
                ) as f32;
                let fade = (x - self.start).min(self.end - x).min(self.interval);
                if fade > 0 && alpha > 0 {
                    fx.repeated.push(crate::jobs::player::RepeatedFrame {
                        slot,
                        offset: [55 + x, -96],
                        frame: index % count,
                        scale,
                        alpha: (alpha * fade / self.interval) as u8,
                    });
                }
            }
            index += 2;
            x += self.interval;
        }
        Ok(())
    }
}

/// 起手三对附层按帧依次挂接，旋风消失和终结斩分别只触发一次。
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum VisualStage {
    #[default]
    WaitingStart,
    WaitingLoop,
    WaitingLines,
    Wind,
    WindEnded,
    FinishingSlash,
}

#[derive(Default)]
pub(crate) struct BloodyRave {
    pub(super) minimum: i32,
    pub(super) maximum: i32,
    speed: [i32; 2],
    interval: i32,
    drain: f32,
    last: i32,
    fraction: f32,
    targets: BTreeMap<[u16; 2], (TargetKind, i32, u32)>,
    stage: VisualStage,
    wind_start: i32,
    emitted: bool,
}

impl BloodyRave {
    /// 783362 仅计算这次吸附成功的单位。普通、精英和首领分别读自己的权重。
    fn bonus(&self, v: &mut Values<'_>) -> i32 {
        let count = self
            .targets
            .values()
            .map(|&(kind, _, _)| match kind {
                TargetKind::Normal => 1,
                TargetKind::Champion => v.fixed(skill_id::BLOODY_RAVE, 6),
                TargetKind::Special => v.fixed(skill_id::BLOODY_RAVE, 7),
                TargetKind::Boss => v.fixed(skill_id::BLOODY_RAVE, 8),
                TargetKind::Hell => v.fixed(skill_id::BLOODY_RAVE, 9),
                TargetKind::HumanArmor => v.fixed(skill_id::BLOODY_RAVE, 10),
            })
            .sum();
        GetUniformVelocity(
            v.percent(skill_id::BLOODY_RAVE, 0) as f32,
            v.percent(skill_id::BLOODY_RAVE, 1) as f32,
            count,
            v.fixed(skill_id::BLOODY_RAVE, 4)) - 100
    }
}

impl Techniques {
    /// 798F84 进入吸附时用第 53 项攻击和技能等级列 2 至 5，斩击阶段由 20041 持有独立判定。
    pub(super) fn enter_rave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        req: &StateRequest,
    ) -> Result<()> {
        let &[phase @ (INHALE | SLASH)] = req.arguments.as_slice() else {
            anyhow::bail!("invalid rave phase")
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&skill_id::BLOODY_RAVE) && v.rank(skill_id::BLOODY_RAVE) > 0 && !r.hp.dead,
            "missing rave"
        );
        let bleed = if phase == INHALE {
            ensure!(
                r.common_skills.active(skill_id::FRENZY) && (!r.controlling || r.hp.value > 1),
                "inactive frenzy"
            );
            self.rave = BloodyRave {
                minimum: v.fixed(skill_id::BLOODY_RAVE, 0),
                maximum: v.fixed(skill_id::BLOODY_RAVE, 1),
                speed: [v.fixed(skill_id::BLOODY_RAVE, 2), v.fixed(skill_id::BLOODY_RAVE, 3)],
                interval: v.fixed(skill_id::BLOODY_RAVE, 5),
                drain: v.level(skill_id::BLOODY_RAVE, 6) as f32 * 0.1,
                ..Default::default()
            };
            Some(AttackActiveStatus {
                status: ActiveStatus::Bleeding as i32,
                probability: v.level(skill_id::BLOODY_RAVE, 2) as f32 * 0.1,
                level: v.level(skill_id::BLOODY_RAVE, 3) + if v.rank(skill_id::BLEEDING_MASTERY) > 0 { v.level(skill_id::BLEEDING_MASTERY, 0) } else { 0 },
                duration: v.level(skill_id::BLOODY_RAVE, 4),
                parameters: vec![v.level(skill_id::BLOODY_RAVE, 5)],
            })
        } else {
            ensure!(
                r.action.state == req.state && self.phase == INHALE,
                "missing inhale"
            );
            None
        };
        self.phase = phase;
        basic::begin_extra(
            r,
            63 + phase as usize,
            (phase == INHALE).then_some(self.attacks[&53]),
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        r.action.current_attack_skill = skill_id::BLOODY_RAVE;
        if let Some(status) = bleed
            && let Some(slot) = r.resources.motions.attack.first_empty_status()
        {
            *slot = status;
        }
        basic::finish_motion(r, ActionEntryRequest::from(req))?;
        if phase == INHALE {
            r.resources.play("SM_BLOOD_RAVE_STORM");
        } else {
            // 7831C8 斩击第一帧前保留两组循环，淡出后再换 End。
            if self.rave.stage == VisualStage::Wind {
                for base in ["loop", "line"] {
                    for n in 1..=2 {
                        let e = &mut fx.animations[self.layers[&format!("bloodyrave/{base}{n}")]];
                        e.attached = !IsEnd(&e.animation);
                    }
                }
            }
            for (i, layer) in [-2, -1, 1, 2].into_iter().enumerate() {
                self.attach(
                    &r.resources,
                    fx,
                    &format!("bloodyrave/sword{}", i + 1),
                    layer,
                    [0; 2],
                )?;
            }
        }
        Ok(())
    }

    /// 785BC7 单位首次进入吸附表时保存计时原点，后续命中更新间隔。
    pub(crate) fn draw_contact(
        &mut self,
        r: &CharacterRuntime,
        id: [u16; 2],
        kind: TargetKind,
        key: u32,
    ) {
        if GetState(&r.action).job::<State>() == Some(State::BloodyRave) && self.phase == INHALE {
            self.rave
                .targets
                .insert(id, (kind, r.resources.now_ms, key));
        }
    }

    /// 785A98～785BBE 用接触框中心、目标脚底 Y 和施放者朝向登记吸入时的血花。
    pub(crate) fn rave_contact_effect(
        &self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        bounds: crate::collision::CollisionBox,
        y: i32,
    ) -> Result<()> {
        if self.phase != INHALE || GetState(&r.action).job::<State>() != Some(State::BloodyRave) {
            return Ok(());
        }
        let Some(hit) = &self.rave_hit else {
            return Ok(());
        };
        let mut random = || {
            crate::random::next_time_random(
                None,
                &mut r.damage.random.borrow_mut(),
                &mut r.damage.clock,
            ) % 100
        };
        let angle = interpolate_range(-0.4, 0.4, random() as i32, 99) as f32;
        let [x, _, z] = bounds.center();
        let z = z + random() as i32 - 50;
        let x = x + random() as i32 - 50;
        let mut effect = hit.CreatePooledObject(
            r.resources.now_ms,
            [x, y, z],
            GetDirection(&r.resources) == Direction::Right,
        )?;
        effect.independent = true;
        SetfRotateAngle(&mut effect.animation, angle);
        world.effects.push(effect);
        Ok(())
    }

    /// 785CD3 的 X 偏移 55 随朝向改变，Y 偏移为 -1。第二段起手解除位移。
    pub(crate) fn suction(
        &self,
        r: &CharacterRuntime,
        id: [u16; 2],
    ) -> Option<crate::jobs::player::SuctionTarget> {
        if r.hp.dead
            || GetState(&r.action).job::<State>() != Some(State::BloodyRave)
            || self.rave.stage == VisualStage::FinishingSlash
            || !self.rave.targets.contains_key(&id)
        {
            return None;
        }
        let [x, y, _] = r.position();
        // 7994AF → 782DA0 只撤销 38h，7834A0 斩击创建后才撤销 37h。
        let right = GetDirection(&r.resources) == Direction::Right;
        Some(crate::jobs::player::SuctionTarget {
            owner:r.network_identity?,
            face_right:!right,
            movement:(self.phase==INHALE).then_some(([x+if right {55} else {-55},y-1],self.rave.speed)),
        })
    }

    /// 77E8F0 从第九帧开始按动作时钟扣血。783235 只有斩击第三帧生成攻击对象。
    pub(crate) fn advance_rave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::BloodyRave) {
            return Ok(());
        }
        let m = r.resources.current_motion().context("missing rave body")?.1;
        let frame = GetAnimationFrameIndex(m).unwrap_or_default();
        let age = truncate_i32(
            f64::from(ChargeTime::elapsed(&r.resources)) * f64::from(m.speed_percent) / 100.,
        );
        let alpha = if self.phase == INHALE {
            (age - GetFrameStartTime(m, 8)).clamp(0, 300) * 255 / 300
        } else {
            let duration = GetFrameStartTime(m, 1).max(1);
            255 - age.clamp(0, duration) * 255 / duration
        };
        fx.repeated.clear();
        if self.rave.stage == VisualStage::Wind {
            if self.phase == SLASH && alpha == 0 {
                for base in ["loop", "line"] {
                    for n in 1..=2 {
                        fx.animations[self.layers[&format!("bloodyrave/{base}{n}")]].attached =
                            false;
                    }
                }
                self.attach(&r.resources, fx, "bloodyrave/end", 1, [55, -96])?;
                self.rave.stage = VisualStage::WindEnded;
            } else {
                self.typhoon.sample(
                    fx,
                    self.layers["bloodyrave/typhoon"],
                    r.resources.now_ms,
                    self.rave.wind_start,
                    alpha,
                )?;
            }
        }
        if self.phase == INHALE {
            let age = inhale_time(&r.resources);
            use VisualStage::{WaitingStart, WaitingLoop, WaitingLines, Wind};
            for (current, next, base, at, layer) in [
                (WaitingStart, WaitingLoop, "start", 3, 1),
                (WaitingLoop, WaitingLines, "loop", 6, 3),
                (WaitingLines, Wind, "line", 8, 6),
            ] {
                if self.rave.stage == current && frame >= at {
                    for n in 1..=2 {
                        self.attach(
                            &r.resources,
                            fx,
                            &format!("bloodyrave/{base}{n}"),
                            layer + n - 1,
                            [55, -96],
                        )?;
                    }
                    self.rave.stage = next;
                    if next == Wind {
                        self.rave.wind_start = r.resources.now_ms;
                        Rewind(
                            &mut fx.animations[self.layers["bloodyrave/typhoon"]].animation,
                            r.resources.now_ms,
                        )?;
                        // 78311D..783126 绑定到角色的 25 组，退出时由 793996 停止。
                        r.resources.outputs.push(crate::character::runtime_resources::ActionOutput::StatusLoop(
                            "BLOODYR_BLACKHOLE_LOOP".into(), 0x19,
                        ));
                    }
                }
            }
            // 785C54 → 579077 → 5B944C 的覆盖属于受控者。施法者沿用动作 63、64 的伤害类别。
            if age > self.rave.last {
                let amount =
                    self.rave.fraction + (age - self.rave.last) as f32 * self.rave.drain * 0.001;
                self.rave.fraction = amount.fract();
                self.rave.last = age;
                if IsMyControlObject(r) && amount >= 1. {
                    r.request_hp((r.hp.value - amount as i32).max(1), true)?;
                }
                // 只释放达到间隔的目标，保留后进入吸附范围的单位本轮命中记录。
                for &(_, at, key) in self.rave.targets.values() {
                    if r.resources.now_ms.wrapping_sub(at) >= self.rave.interval {
                        let history = &mut r.resources.motions.hit_history;
                        history.objects.remove(&key);
                        history.repeat_times.remove(&key);
                    }
                }
            }
        } else if frame >= 3 && self.rave.stage != VisualStage::FinishingSlash {
            self.rave.stage = VisualStage::FinishingSlash;
            r.resources.play("DRAWING_SWORD");
            r.resources.play("SM_BLOOD_RAVE_ATK");
            if IsMyControlObject(r) {
                let parameter = self.rave.bonus(&mut Values {
                    skills: &r.skills,
                    modifier,
                });
                let pos = r.position();
                let id = w.create_at_level(
                    self.objects[&20041].clone(),
                    pos.map(|x| x as f32),
                    GetDirection(&r.resources) == Direction::Right,
                    r.resources.now_ms,
                    parameter,
                )?;
                let o = w
                    .instances
                    .iter_mut()
                    .find(|o| o.id == id)
                    .context("missing rave object")?;
                if let Some(owner) = r.network_identity {
                    let p = StationaryObjectPacket {
                        owner: Some(owner),
                        identity: o.local_identity(),
                        index: 20041,
                        parameter,
                        position: pos.map(|x| x as i16),
                        direction: ObjectDirection::from(o.motion.right),
                        data: [],
                    };
                    o.stationary_creation = Some(Box::new(
                        crate::passive_object::StationaryCreation::Empty(p, [u16::MAX, 0]),
                    ));
                }
                self.rave.emitted = true;
            }
        }
        Ok(())
    }

    /// 783480 用本次吸附的目标复算参数，斩击仅允许一个无附加字节的横向对象。
    pub(super) fn receive_rave(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<0>::decode_with_secondary(body, [u16::MAX, 0])?;
        if IsMyControlObject(r)
            || self.rave.emitted
            || self.phase != SLASH
            || GetState(&r.action).job::<State>() != Some(State::BloodyRave)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || w.instances.iter().any(|o| o.local_identity() == p.identity)
            || p.position.map(i32::from) != r.position()
            || p.parameter
                != self.rave.bonus(&mut Values {
                    skills: &r.skills,
                    modifier,
                })
        {
            return Ok(false);
        }
        w.create_stationary(
            self.objects[&20041].clone(),
            r.position(),
            p.direction.initial_right(),
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        self.rave.emitted = true;
        Ok(true)
    }
}

/// 78F370 以第九帧为起点，状态计时器已扣除本轮命中停顿。
pub(super) fn inhale_time(res: &CharacterResources) -> i32 {
    let Some((_, m)) = res.current_motion() else {
        return 0;
    };
    truncate_i32(f64::from(ChargeTime::elapsed(res)) * f64::from(m.speed_percent) / 100.)
        - GetFrameStartTime(m, 9)
}
