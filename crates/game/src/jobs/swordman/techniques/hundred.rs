//! 7910B3、79B393 和 787290。剑的位置和依次取剑的下标是两张独立的表。
use crate::global::animation::{
    CreateAnimation, GetAniFrameNumber, GetAnimationFrameIndex, GetCustomAni,
    GetFrameStartTime, IsEnd, ProcAnimation, SetCustomRotate, SetfRotateAngle,
};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use super::*;
use crate::character::action_effects::{CNDrawTail, FlashScreen};
use crate::{
    animation::triangle_phase, jobs::player::StationaryEffect, numeric::truncate_i32,
    random::interpolate_range,
};
use State::{HundredSwordFinish as Finish, HundredSwordMove as Move, HundredSwordReady as Ready};
use dnf_pvf::town::Layer;
const SKILL: i32 = 86;
const FIELD: u16 = 20051;
const WEAPONS: [usize; 24] = [
    3, 0, 2, 3, 5, 2, 0, 1, 5, 3, 0, 2, 1, 5, 1, 0, 3, 5, 0, 1, 2, 5, 2, 1,
];
const ORDER: [usize; 24] = [
    13, 6, 23, 9, 2, 17, 12, 0, 7, 19, 20, 14, 21, 16, 15, 10, 3, 22, 11, 8, 5, 1, 4, 18,
];
const MOTION: [usize; 6] = [0, 1, 2, 3, 0, 4];
const COUNT: [usize; 6] = [2, 2, 2, 2, 0, 4];
const DEPTH: [[i32; 4]; 6] = [
    [2155, 655, -1, -1],
    [2155, 655, -1, -1],
    [2155, 655, -1, -1],
    [2155, 655, -1, -1],
    [-1; 4],
    [2607, 657, 2606, 656],
];

/// 644DC0 和 79B939 共用的效果路径。带参数的 IMG 延迟到绘制时展开。
pub(super) fn layers() -> Vec<String> {
    let mut names = vec![
        "ready",
        "dash",
        "slash",
        "dust",
        "flash1",
        "flash2",
        "flash3",
        "swordair1",
        "swordair2",
        "swordairglow",
        "swordland1",
        "swordland2",
        "swordlandglow1",
        "swordlandglow2",
        "sworddisappear1",
        "sworddisappear2",
        "lighttail1",
        "lighttail2",
        "lighttail3",
        "lighttail4",
        "finishtail1",
        "finishtail2",
        "finishtail3",
        "finishtail4",
        "light1",
        "light2",
        "light3",
        "swordspread1",
        "swordspread2",
        "finishslash",
        "finishflash",
        "finishfloor",
        "finishcircle1",
        "finishcircle2",
        "finishcircle3",
        "finishcircle4",
    ]
    .into_iter()
    .map(|s| format!("hundredsword/{s}"))
    .collect::<Vec<_>>();
    for n in 1..=5 {
        names.push(format!("hundredsword/weaponready{n}normal"));
        names.push(format!("hundredsword/weaponslash{n}normal"));
    }
    names.push("hundredsword/weaponready5dodge".to_string());
    names.push("hundredsword/weaponslash5dodge".to_string());
    names
}
/// 643DAC 允许作为剑阵所有者的三个状态。
pub(super) fn handles(s: State) -> bool {
    matches!(s, Ready | Move | Finish)
}

#[derive(Default)]
pub(super) struct HundredSword {
    start: [i32; 3],
    center: [i32; 3],
    right: bool,
    group: u8,
    taken: usize,
    active: bool,
    created: [i32; 24],
    last_pulse: usize,
    pulse_damage: i32,
    drawn_group: u8,
    rotation: f32,
    spread: [i32; 2],
    effects_random: Option<crate::random::SeededRandom>,
    light_time: i32,
}

/// 43F720 把整数端点按单精度传入公共插值。
fn interpolate(a: i32, b: i32, t: i32, total: i32) -> i32 {
    GetUniformVelocity(a as f32, b as f32, t, total)
}
impl HundredSword {
    /// 7911C3 最后一把剑结束才回到起点。
    pub(super) fn next(&self, state: State) -> Action {
        match state {
            Ready => Action::for_job(Move),
            Move if self.taken < ORDER.len() => Action::for_job(Move),
            Move => Action::for_job(Finish),
            _ => Action::Standing,
        }
    }
    /// 6438F0、644D41。偶数剑插地，奇数剑悬空，Y 轴按 102A120 缩放。
    fn sword(&self, id: usize, now: i32) -> Result<[i32; 3]> {
        let [arc, radius] = if self.group < 3 {
            self.spread
        } else {
            [0, 250]
        };
        let angle = ((id as i32 * 15 + 7 + arc) % 360) as f64;
        let angle = crate::global::math::ToRadian(angle);
        let (sin, cos) = angle.sin_cos();
        let dx = truncate_i32(f64::from(cos as f32) * f64::from(radius));
        let dy =
            truncate_i32(f64::from(sin as f32) * 29. * f64::from(radius) * f64::from(-0.01f32));
        let elapsed = now.wrapping_sub(self.created[id]).max(0) as u64;
        let z = if self.group < 3 {
            150
        } else if id % 2 == 0 {
            0
        } else {
            150 + interpolate(0, 10, triangle_phase(elapsed, 1500)? as i32, 1500)
        };
        Ok([
            self.center[0] + if self.right { dx } else { -dx },
            self.center[1] - dy,
            z,
        ])
    }
    /// 77D820 地面剑加 40，最后一次斩击回到起点上方。
    fn point(&self, index: usize, now: i32) -> Result<[i32; 3]> {
        if index == ORDER.len() {
            return Ok([self.start[0], self.start[1], 40]);
        }
        let id = ORDER[index];
        let mut p = self.sword(id, now)?;
        if id % 2 == 0 {
            p[2] += 40;
        }
        Ok(p)
    }
    /// 92B830 的显示抽样独立于伤害抽样，不受渲染调用次数影响。
    fn sample(&mut self, now: i32) -> u32 {
        let random = self
            .effects_random
            .get_or_insert(crate::random::SeededRandom {
                seed: crate::random::INITIAL_GLOBAL_RANDOM_SEED,
            });
        crate::random::next_time_random(None, random, &mut || now as u32)
    }
    /// 7874CD 光束和 644A55 取剑残影脱离当前主体，按世界坐标单独播放。
    fn effect(
        &mut self,
        fx: &mut PlayerEffects,
        source: usize,
        now: i32,
        position: [i32; 3],
        mirrored: bool,
        angle: f32,
    ) -> Result<()> {
        let source = &fx.animations[source];
        let mut animation = CreateAnimation(source.animation.clip.clone(), now)?;
        ProcAnimation(&mut animation, now)?;
        SetfRotateAngle(&mut animation, angle);
        fx.stationary.push(StationaryEffect {
            behind_body: false,
            slot: None,
            clip_ground: false,
            path: source.path.clone(),
            animation,
            position,
            mirrored,
            variation: [0; 2],
        });
        Ok(())
    }
    /// 7928B0 以刚用过的剑型生成动作 81 至 85 的第零帧，位置取本次位移的六成。
    fn slash(
        &mut self,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        layers: &BTreeMap<String, usize>,
        to: [i32; 3],
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let from = r.position();
        let kind = WEAPONS[ORDER[self.taken - 1]];
        let motion = GetCustomAni(&r.resources.motions, 81 + MOTION[kind])
            .context("missing slash motion")?;
        let mut clock = r.resources.motions.snapshot_frame(motion, 0, now)?;
        SetfRotateAngle(&mut clock, self.rotation);
        let mirrored = GetDirection(&r.resources) == Direction::Left;
        let mut attached = vec![];
        for i in 0..COUNT[kind] {
            let name = format!(
                "hundredsword/weaponslash{}{}",
                MOTION[kind] + 1,
                if i < 2 { "normal" } else { "dodge" }
            );
            let path = fx.animations[layers[&name]].path.clone();
            attached.push((DEPTH[kind][i], path, [i as u32, 0]));
        }
        attached.sort_by_key(|a| a.0);
        fx.afterimages
            .push(crate::character::action_effects::Afterimage {
                motion,
                clock,
                mirrored,
                layers: attached,
                position: std::array::from_fn(|i| interpolate(from[i], to[i], 60, 100)),
                start: now,
                duration: 1000,
                rgb_ms: 100,
                colors: [[0, 150, 255, 255], [0, 150, 255, 0]],
            });
        // 644370 的冲刺放在落点，644400 的斩光放在剑阵中心，二者都使用上一把剑的角度。
        let mut center = self.center;
        center[2] = 75;
        // 792A39..792AFA 在剑阵中心仍可见时提交 cover 层闪光。
        crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen {
            origin: center,
            start: now,
            spans: [50, 0, 50],
            rgba: [255, 255, 255, 50],
            effect: 2,
            layer: Layer::Cover,
        });
        let n = self.sample(now);
        let jitter = interpolate_range(-0.1, 0.1, (n % 100) as i32, 99) as f32;
        for (name, pos, angle, flip) in [
            ("hundredsword/dash", to, self.rotation, mirrored),
            (
                "hundredsword/slash",
                center,
                self.rotation + jitter,
                mirrored,
            ),
            ("hundredsword/dust", [to[0], to[1] + 1, 0], 0., !mirrored),
        ] {
            if name == "hundredsword/dust"
                && (self.taken == ORDER.len() || ORDER[self.taken] % 2 != 0)
            {
                continue;
            }
            self.effect(fx, layers[name], now, pos, flip, angle)?;
        }
        Ok(())
    }
    /// 6447D1 按效果品质选 0、6、12 个样本，只有收拢阶段的八个光点持有拖尾。
    fn light_tails(
        &self,
        layers: &BTreeMap<String, usize>,
        fx: &mut PlayerEffects,
        now: i32,
        quality: usize,
    ) -> Result<()> {
        let count = [0, 6, 12][quality.min(2)];
        if fx.tails.is_empty() {
            let frames: Vec<_> = (0..count)
                .map(|i| {
                    let image = interpolate(1, 5, i, count).min(4);
                    (
                        layers[&format!("hundredsword/lighttail{image}")],
                        interpolate(255, 50, i, count - 1) as u8,
                    )
                })
                .collect();
            fx.tails.extend(
                (0..24)
                    .step_by(3)
                    .map(|_| CNDrawTail::new(frames.clone(), 10, false)),
            );
        }
        for (n, tail) in fx.tails.iter_mut().enumerate() {
            tail.advance(self.sword(n * 3, now)?);
        }
        Ok(())
    }

    /// 79BD2B、78BDC4、77E0C6 依次设置七条尾光的动画、初始坐标和飞行距离。
    fn finish_tails(
        &self,
        layers: &BTreeMap<String, usize>,
        fx: &mut PlayerEffects,
        [x, y, z]: [i32; 3],
        elapsed: i32,
    ) {
        const RAYS: [(i32, i32, i32); 7] = [
            (302, 12, 20),
            (267, 35, 25),
            (232, 30, 35),
            (214, 63, 45),
            (152, 83, 50),
            (105, 72, 60),
            (82, 95, 80),
        ];
        let sign = if self.right { 1 } else { -1 };
        if fx.tails.is_empty() {
            let frames: Vec<_> = (0..24)
                .map(|i| {
                    let image = i / 6 + 1;
                    (
                        layers[&format!("hundredsword/finishtail{image}")],
                        interpolate(255, 100, i, 23) as u8,
                    )
                })
                .collect();
            for (dx, dz, _) in RAYS {
                let mut tail = CNDrawTail::new(frames.clone(), 10, true);
                tail.advance([x + sign * dx, y, z + dz]);
                fx.tails.push(tail);
            }
        }
        let distance = f64::from(2 * elapsed + 150);
        for (tail, (dx, dz, angle)) in fx.tails.iter_mut().zip(RAYS) {
            let (sin, cos) = crate::global::math::ToRadian(f64::from(angle)).sin_cos();
            tail.advance([
                x + sign * truncate_i32(f64::from(dx) + distance * cos),
                y,
                z + truncate_i32(f64::from(dz) + distance * sin),
            ]);
        }
    }

    /// 644570 根据剑的阶段安装独立的动画实例，角色换向和移动都不改变剑阵朝向。
    fn draw(
        &mut self,
        layers: &BTreeMap<String, usize>,
        fx: &mut PlayerEffects,
        now: i32,
        quality: usize,
    ) -> Result<()> {
        if self.drawn_group == self.group {
            // 同组保留每把剑各图层的时钟，只更新悬空坐标和本次取走的剑。
            let mut i = 0;
            while i < fx.stationary.len() {
                let layer = &mut fx.stationary[i];
                let id = layer.slot;
                ProcAnimation(&mut layer.animation, now)?;
                if IsEnd(&layer.animation) && id.is_none()
                    || id.is_some_and(|id| ORDER[..self.taken].contains(&id))
                {
                    fx.stationary.remove(i);
                    continue;
                }
                if let Some(id) = id
                    && (self.group < 3 || id % 2 == 1)
                {
                    layer.position = self.sword(id, now)?;
                }
                i += 1;
            }
            return Ok(());
        }
        self.drawn_group = self.group;
        fx.stationary.clear();
        if self.group == 0 {
            return Ok(());
        }
        if self.group == 2 {
            let pos = [self.center[0], self.center[1], 150];
            for name in ["hundredsword/flash1", "hundredsword/flash2"] {
                self.effect(fx, layers[name], now, pos, false, 0.)?;
            }
            // DEC1AC 将一周分成六段，各取一次 0..99 随机偏角。
            let sector = f32::from_bits(0x3f85f92d);
            for i in 0..6 {
                let a = interpolate_range(
                    i as f32 * sector,
                    (i + 1) as f32 * sector,
                    (self.sample(now) % 100) as i32,
                    99,
                );
                self.effect(fx, layers["hundredsword/flash3"], now, pos, false, a as f32)?;
            }
        }
        for (id, &weapon) in WEAPONS.iter().enumerate() {
            if self.group == 1 && id % 3 != 0 || ORDER[..self.taken].contains(&id) {
                continue;
            }
            let (pos, names): (_, &[_]) = if self.group < 3 {
                (
                    self.sword(id, now)?,
                    if self.group == 1 {
                        &["light1", "light2", "light3"][..]
                    } else {
                        &["swordspread1", "swordspread2"][..]
                    },
                )
            } else if id % 2 == 0 {
                (
                    self.sword(id, now)?,
                    &[
                        "swordlandglow2",
                        "swordlandglow1",
                        "swordland1",
                        "swordland2",
                    ][..],
                )
            } else {
                (
                    self.sword(id, now)?,
                    &["swordairglow", "swordair1", "swordair2"][..],
                )
            };
            for name in names {
                // 644995 和 6449ED 的附层 7、11 只在最高效果品质挂接。
                if quality < 2 && matches!(*name, "swordairglow" | "swordlandglow2") {
                    continue;
                }
                let source = &fx.animations[layers[&format!("hundredsword/{name}")]];
                let mut clip = source.animation.clip.clone();
                if *name == "light2" {
                    // 64475B 动作槽一的首帧延迟取施放者准备动作第 4 至 11 帧的实际间隔。
                    crate::global::animation::SetFrameDelayTime(&mut Arc::make_mut(&mut clip).frames[0], self.light_time);
                }
                let mut animation = CreateAnimation(clip, self.created[id])?;
                ProcAnimation(&mut animation, now)?;
                if !IsEnd(&animation) {
                    fx.stationary.push(StationaryEffect {
                        behind_body: false,
                        slot: Some(id),
                        clip_ground: matches!(*name, "swordland1" | "swordland2"),
                        variation: [weapon as u32, 0],
                        path: source.path.clone(),
                        animation,
                        mirrored: !self.right,
                        position: pos,
                    });
                }
            }
        }
        Ok(())
    }
}
/// 角色直接定位与本次移动轴的速度无关。
fn place(r: &mut CharacterRuntime, p: [i32; 3]) {
    for (axis, v) in r.physics.axes.iter_mut().zip(p) {
        axis.position = v as f32;
    }
}

impl Techniques {
    /// 79B393 至 79BB9F。第一段使用施放速度，移动段由静态列逐次加速。
    pub(super) fn enter_hundred(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        request: &StateRequest,
        state: State,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            self.loaded.contains(&SKILL) && v.rank(SKILL) > 0,
            "missing hundred sword"
        );
        let h = &mut self.hundred;
        let mut rate = 1000;
        let mut weapon = None;
        match state {
            Ready => {
                let [facing @ 0..=1] = request.arguments[..] else {
                    anyhow::bail!("invalid sword direction")
                };
                let offset = v.fixed(SKILL, 0);
                let start = r.position();
                *h = HundredSword {
                    start,
                    right: facing == 1,
                    center: [
                        start[0] + if facing == 1 { offset } else { -offset },
                        start[1],
                        0,
                    ],
                    active: true,
                    ..Default::default()
                };
                basic::begin_extra(r, 75, None)?;
                crate::global::motion::SetCurrentDirection(if h.right {
                    Direction::Right
                } else {
                    Direction::Left
                }, &r.movement, &mut r.resources.facing);
            }
            Move => {
                ensure!(
                    request.arguments.is_empty()
                        && h.active
                        && h.taken < ORDER.len()
                        && matches!(r.action.state.job::<State>(), Some(Ready | Move)),
                    "invalid sword move"
                );
                let step = h.taken;
                rate = 10
                    * interpolate(
                        v.fixed(SKILL, 1),
                        v.fixed(SKILL, 2),
                        step as i32,
                        v.fixed(SKILL, 3) - 1,
                    );
                let mut p = h.point(step, now)?;
                let next = h.point(step + 1, now)?;
                let disappear = if h.sample(now) % 2 == 0 {
                    "hundredsword/sworddisappear1"
                } else {
                    "hundredsword/sworddisappear2"
                };
                let angle = interpolate_range(
                    0.,
                    f32::from_bits(0x40c8f5c3),
                    (h.sample(now) % 100) as i32,
                    99,
                ) as f32;
                h.effect(fx, self.layers[disappear], now, p, !h.right, angle)?;
                if step > 0 {
                    h.slash(r, fx, &self.layers, p)?;
                }
                // 79B898 先把 Y-Z 投影到屏幕，再算 atan2。X 已由面朝方向镜像。
                h.rotation = crate::global::math::Atan2(((p[1] - p[2]) - (next[1] - next[2])) as f64, (next[0] - p[0]).abs() as f64) as f32;
                let kind = WEAPONS[ORDER[step]];
                weapon = Some(kind);
                basic::begin_extra(r, 76 + MOTION[kind], None)?;
                r.action.ZStop(&mut r.physics, &mut r.resources)?;
                p[1] -= 1;
                place(r, p);
                crate::global::motion::SetCurrentDirection(if p[0] < next[0] {
                    Direction::Right
                } else {
                    Direction::Left
                }, &r.movement, &mut r.resources.facing);
                h.taken += 1;
            }
            Finish => {
                ensure!(
                    request.arguments.is_empty()
                        && h.active
                        && h.taken == ORDER.len()
                        && r.action.state.job::<State>() == Some(Move),
                    "invalid sword finish"
                );
                let dest = h.point(h.taken, now)?;
                h.slash(r, fx, &self.layers, dest)?;
                let damage = v.damage(SKILL, 2);
                basic::begin_motion(r, 86, self.attacks[&62])?;
                SetCurrentAttackPower(&mut r.resources.motions.attack, damage as f32);
                r.action
                    .SetZAccel(GravityMode::Fixed, 0, &mut r.physics, &mut r.resources)?;
                place(r, [h.start[0], h.start[1], 0]);
                crate::global::motion::SetCurrentDirection(if h.right {
                    Direction::Right
                } else {
                    Direction::Left
                }, &r.movement, &mut r.resources.facing);
            }
            _ => unreachable!(),
        }
        r.action.current_attack_skill = SKILL;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement.SetStaticSpeedInfo(
            [if state == Ready { 3 } else { 0 }; 2],
            [1000, rate],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        basic::directions(r, [Direction::Stopped; 2])?;
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: request.arguments.clone(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let rotation = h.rotation;
        let center = h.center;
        if state == Ready {
            self.attach(&r.resources, fx, "hundredsword/ready", 1, [0; 2])?;
        }
        if state == Finish {
            let (_, body) = r
                .resources
                .current_motion()
                .context("missing finish motion")?;
            let rise = GetFrameStartTime(body, 2);
            crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen {
                origin: center,
                start: now,
                spans: [rise, 0, GetFrameStartTime(body, i32::MAX) - rise],
                rgba: [0, 0, 0, 128],
                effect: 0,
                layer: Layer::Bottom,
            });
        }
        if let Some(kind) = weapon {
            SetCustomRotate(&mut r.resources.motions, rotation);
            for i in 0..COUNT[kind] {
                let name = format!(
                    "hundredsword/weaponready{}{}",
                    MOTION[kind] + 1,
                    if i < 2 { "normal" } else { "dodge" }
                );
                let index = self.layers[&name] + i % 2;
                let e = &mut fx.animations[index];
                e.variation = Some([i as u32, 0]);
                Self::play(&r.resources, e, DEPTH[kind][i], [0; 2])?;
                // play 会重建 ANI 实例，必须在重播之后再与主体同步旋转。
                SetfRotateAngle(&mut e.animation, rotation);
            }
        }
        Ok(())
    }

    /// 78BA5C、643D60 和 792CDE。只在控制端创建 15，斩击由双方各自的 05 驱动。
    pub(crate) fn advance_hundred(
        &mut self,
        quality: usize,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let h = &mut self.hundred;
        let state = GetState(&r.action).job::<State>();
        if !h.active && fx.tails.is_empty() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let frame = r
            .resources
            .current_motion()
            .and_then(|(_, m)| GetAnimationFrameIndex(m))
            .unwrap_or(0);
        let end = state == Some(Finish) && frame >= 2;
        let interrupted = r.hp.dead || !state.is_some_and(handles);
        if interrupted || quality == 0 {
            fx.tails.clear();
        } else if end && quality >= 2 {
            let (_, body) = r
                .resources
                .current_motion()
                .context("missing finish motion")?;
            let elapsed =
                body.frame_start_ms + body.frame_elapsed_ms() - GetFrameStartTime(body, 2);
            h.finish_tails(&self.layers, fx, r.position(), elapsed);
        }
        if !h.active {
            return Ok(());
        }
        if interrupted || end {
            for obj in world
                .instances
                .iter_mut()
                .filter(|o| !o.dead && o.definition.index == u32::from(FIELD))
            {
                obj.hundred_end(now)?;
            }
            h.active = false;
            fx.stationary.clear();
            if !interrupted {
                // 78BD19 和 78BD59 的 Z 是地图绝对高度。PTL 负责十五个粒子的偏移和寿命。
                let [x, y, _] = r.position();
                fx.bursts.push((
                    "character/swordman/effect/particle/hundredswordfinish.ptl",
                    [x + if h.right { 180 } else { -180 }, y, 20],
                    h.right,
                    now,
                ));
                crate::global::effects::addFlashScreen(&mut fx.flashes, FlashScreen {
                    origin: h.center,
                    start: now,
                    spans: [90, 0, 50],
                    rgba: [255, 255, 255, 150],
                    effect: 2,
                    layer: Layer::Cover,
                });
                for (name, layer) in [
                    ("finishslash", 1),
                    ("finishflash", 2),
                    ("finishfloor", 3),
                    ("finishcircle1", 2),
                    ("finishcircle2", 3),
                    ("finishcircle3", 4),
                    ("finishcircle4", 5),
                ] {
                    if quality == 0 && name.starts_with("finishcircle") {
                        continue;
                    }
                    self.attach(
                        &r.resources,
                        fx,
                        &format!("hundredsword/{name}"),
                        layer,
                        [0; 2],
                    )?;
                }
            }
            return Ok(());
        }
        if state == Some(Ready) {
            for (group, threshold) in [(1, 4), (2, 11), (3, 18)] {
                if h.group >= group || frame < threshold {
                    continue;
                }
                h.group = group;
                h.created.fill(now);
                match group {
                    1 => r.resources.play("W_GET_SPIRITS"),
                    2 => {
                        r.resources.play("W_SPIRITS_FLASH");
                        r.resources.play("W_WEAPON_MOVING");
                    }
                    _ if IsMyControlObject(r) => {
                        let mut v = Values {
                            skills: &r.skills,
                            modifier,
                        };
                        let parameter = v.damage(SKILL, 0);
                        h.pulse_damage = v.damage(SKILL, 1);
                        let id = world.create_at_level(
                            self.objects[&FIELD].clone(),
                            h.center.map(|n| n as f32),
                            h.right,
                            now,
                            parameter,
                        )?;
                        let obj = world
                            .instances
                            .iter_mut()
                            .find(|o| o.id == id)
                            .context("missing sword field")?;
                        // 6444D0 只在初次安装时追加。643EF0 重开命中窗口时保留同份 ATK。
                        r.resources.install_weapon_attack_change(obj.attack.as_mut(), now);
                        if let Some(owner) = r.network_identity {
                            let packet = StationaryObjectPacket {
                                owner: Some(owner),
                                identity: obj.local_identity(),
                                index: FIELD,
                                parameter,
                                direction: if h.right {
                                    ObjectDirection::Right
                                } else {
                                    ObjectDirection::Left
                                },
                                position: h.center.map(|v| v as i16),
                                data: h.pulse_damage.to_le_bytes(),
                            };
                            obj.stationary_creation = Some(Box::new(
                                crate::passive_object::StationaryCreation::Target(packet),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            let mut pos = h.start;
            if matches!(h.group, 1 | 2) {
                // 644BD3 半径由 250 缩到零，644C62 再由零展开，帧 16 后保持外圈。
                let m = r
                    .resources
                    .current_motion()
                    .context("missing sword ready")?
                    .1;
                let (first, last, from, to, angle) = if h.group == 1 {
                    (4, 11, 250., 0., 0)
                } else {
                    (11, 16, 0., 250., 360)
                };
                h.light_time = GetFrameStartTime(m, 11) - GetFrameStartTime(m, 4);
                let begin = GetFrameStartTime(m, first);
                let time = m.frame_start_ms + m.frame_elapsed_ms() - begin;
                let total = GetFrameStartTime(m, last) - begin;
                h.spread = [
                    interpolate(angle, angle + 360, time, total),
                    GetAccel(from, to, time, total, false),
                ];
            }
            if frame >= 22 {
                let m = r.resources.current_motion().unwrap().1;
                let begin = GetFrameStartTime(m, 22);
                let dt = m.frame_start_ms + m.frame_elapsed_ms() - begin;
                let total = GetFrameStartTime(m, GetAniFrameNumber(m) as i32) - begin;
                let mut dest = h.point(0, now)?;
                dest[2] -= 50;
                pos = std::array::from_fn(|i| interpolate(h.start[i], dest[i], dt, total));
            }
            place(r, pos);
        } else {
            if h.group != 3 {
                h.group = 3;
                h.created.fill(now);
            }
            let slash = if state == Some(Finish) {
                ORDER.len()
            } else {
                h.taken.saturating_sub(1)
            };
            if slash > h.last_pulse {
                h.last_pulse = slash;
                r.resources.play("R_SM_HOANYOUNG");
                r.resources.play("R_W_MOVING_ATK");
                if let Some(obj) = world
                    .instances
                    .iter_mut()
                    .rev()
                    .find(|o| !o.dead && o.definition.index == u32::from(FIELD))
                {
                    obj.hundred_hit(h.pulse_damage, now)?;
                }
            }
        }
        if h.group == 1 && quality > 0 {
            h.light_tails(&self.layers, fx, now, quality)?;
        } else {
            fx.tails.clear();
        }
        h.draw(&self.layers, fx, now, quality)
    }

    /// 644010 接收四字节连斩伤害，按施法者、技能资料和起手方向复核。
    pub(super) fn receive_hundred(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let p = StationaryObjectPacket::<4>::decode_body(body)?;
        let h = &mut self.hundred;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if IsMyControlObject(r)
            || !h.active
            || p.owner != Some(owner)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || !p.direction.horizontal()
            || p.direction.initial_right() != h.right
            || p.position.map(i32::from) != h.center
            || world.instances.iter().any(|o| {
                o.local_identity() == p.identity
                    || !o.dead && o.definition.index == u32::from(FIELD)
            })
            || v.rank(SKILL) <= 0
            || p.parameter != v.damage(SKILL, 0)
            || i32::from_le_bytes(p.data) != v.damage(SKILL, 1)
        {
            return Ok(false);
        }
        h.pulse_damage = i32::from_le_bytes(p.data);
        let id = world.create_stationary(
            self.objects[&FIELD].clone(),
            h.center,
            h.right,
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        let obj = world.instances.iter_mut().find(|o| o.id == id)
            .context("missing sword field replica")?;
        r.resources.install_weapon_attack_change(obj.attack.as_mut(), now);
        Ok(true)
    }
}
