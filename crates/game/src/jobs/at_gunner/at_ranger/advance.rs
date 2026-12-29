//! 71FE90…720EB0 处理双方可见的帧事件，7271D8…72828B 的状态提交仅由控制方执行。
use super::*;

impl TwinGunblade {
    /// 换房释放旧房的吸附、发射通知和网络编号。附加对象的剩余时间由公共角色时钟维护。
    pub(in crate::jobs) fn room(&mut self, e: &mut PlayerEffects) {
        self.seen.clear();
        self.pull.clear();
        self.force = None;
        self.notify = false;
        self.clear_shade(e, None);
    }

    /// 703500、7201C4 根据人物移动和最后开火时间切换九种持枪动作。
    fn update_gun(
        &mut self,
        r: &mut Runtime,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        elapsed: i32,
        gun: &Gunner,
    ) -> Result<bool> {
        if std::mem::take(&mut self.notify) {
            self.publish(r);
        }
        let since = self.fired.map(|at| elapsed - at);
        let hand = since.filter(|t| (100..300).contains(t)).map(|_| self.hand);
        if let Some((pose, time)) = ranger_rapid::change_pose(r, e, gun, 74, hand)? {
            self.gun_pose(r, e, pose, time)?;
        }
        if self.pending.is_some_and(|at| elapsed >= at) {
            // 720241…720270 在枪口取样前翻手，预约或收到 1A 本身不会改变当前手。
            self.hand = !self.hand;
            self.shot(r, w, m, 22275, 13, self.muzzle(r), false)?;
            self.fired = Some(elapsed);
            self.pending = None;
        }
        ranger_rapid::shot_alpha(e, gun, self.fired.map(|t| elapsed - t));
        let delay = self.sd.int("tb attack gun end delay")?;
        Ok(self.pending.is_none() && self.fired.is_some_and(|at| elapsed - at >= delay))
    }

    /// 72744F 的每秒次数与 562570 的 S13…15 走原 BC7400 插值，S16 在每段入口读取。
    fn finish_limit(&mut self, r: &Runtime, m: &mut SkillModifierChain) -> i32 {
        let s = &r.skills.skills[&ID];
        let rate = self.presses.integer(r.resources.now_ms, 1000.);
        let total = s.static_data(13, Some(m)) * 1000;
        let from = s.static_data(14, Some(m));
        let to = s.static_data(15, Some(m));
        crate::numeric::truncate_i32(crate::random::interpolate_range(
            from as f32,
            to as f32,
            rate,
            total,
        ))
    }

    /// 动作结束复用角色状态队列。低优先级退出不得覆盖同帧的攻击接续或受击。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut Runtime,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        viewer: bool,
        gun: &Gunner,
    ) -> Result<()> {
        if self.viewer && !viewer {
            self.clear_shade(e, None);
        }
        self.viewer = viewer;
        if !handles(r.action.state) || r.movement.pause_kind == PauseKind::Full {
            return Ok(());
        }
        let g = r
            .action
            .state
            .job::<G>()
            .context("missing TwinGunblade action")?;
        let elapsed = ChargeTime::elapsed(&r.resources);
        let body = r
            .resources
            .motions
            .motion_snapshot()
            .context("missing TwinGunblade motion")?;
        let frame = body.frame;
        let mut end = body.finished;
        let mut next = C::Standing;
        let mut args = Vec::new();
        match (g, self.phase) {
            (TwinKnife, 2) => {
                while self.event < 2 && frame >= [3, 6][self.event] {
                    r.resources.motions.hit_history.reset_for_attack();
                    self.event += 1;
                }
            }
            (TwinKnife, 3) if frame >= 2 && self.event == 0 => {
                r.resources.install_attack_info(Some(self.attacks[4]))?;
                r.resources.motions.attack.damage = damage(r, m, 12)? as f32;
                self.event = 1;
            }
            (TwinJumpKnife, _) if frame == 0 && r.position()[2] <= 0 => {
                r.resources.motions.seek_frame(1, r.resources.now_ms)?;
            }
            (TwinGun, 0) => end = self.update_gun(r, e, w, m, elapsed, gun)?,
            (TwinGun, 1) if frame >= 4 && self.event == 0 => {
                for point in [[119, 0, 98], [122, 0, 83]] {
                    self.shot(r, w, m, 22275, 14, point, false)?;
                }
                self.event = 1;
            }
            (TwinDashGun, _) => {
                while self.event < 4 && frame >= [0, 1, 2, 4][self.event] {
                    let offset =
                        [[40, 0, -60], [40, 0, -80], [5, 0, -110], [-20, 0, -90]][self.event];
                    self.shot(r, w, m, 22276, 15, offset, self.event == 3)?;
                    self.event += 1;
                }
                end = frame >= 4 && r.position()[2] <= 0;
                next = C::SittingMotion;
            }
            (TwinSomersault, 0) => end = false,
            (TwinJumpGun, _) | (TwinSomersault, 1) => {
                let phase = if r.position()[2] <= 0 {
                    JumpPhase::Landing
                } else {
                    JumpPhase::Airborne
                };
                next = C::Jump;
                args = phase.arguments(JumpMode::Normal, 0);
            }
            (TwinHawk, _) if frame >= 2 && self.event == 0 => {
                self.hawk(r, w, m)?;
                self.event = 1;
            }
            (TwinFinish, 0) => {
                if frame >= 2 && self.event == 0 {
                    r.resources.play("TWINGUN_FIN");
                    self.event = 1;
                }
                next = r.action.state;
                args.push(1);
            }
            (TwinFinish, 1 | 2) => {
                if self.phase == 1 {
                    self.rapid_layers(r, e)?;
                }
                let clock = &r
                    .resources
                    .motions
                    .current()
                    .context("missing finish motion")?
                    .1;
                if self
                    .timer
                    .check(clock.frame_start_ms.wrapping_add(clock.frame_elapsed_ms()))
                {
                    r.resources.motions.hit_history.reset_for_attack();
                }
                if end && r.controlling {
                    next = r.action.state;
                    args.push(if self.phase == 2 {
                        3
                    } else if self.rapid >= self.finish_limit(r, m) - 1 {
                        2
                    } else {
                        1
                    });
                }
            }
            (TwinFinish, 3) if frame >= 1 && self.event == 0 => {
                basic::decelerate(
                    r,
                    0,
                    self.sd.int("tb finish x velocity")?,
                    self.sd.int("tb finish x accel")?,
                )?;
                basic::directions(r, [r.resources.facing, D::Stopped])?;
                // 720CD2 比较地图主视角与角色。接收席只推进身体和位移，不在自己的屏幕上闪白。
                if self.viewer {
                    self.clear_shade(e, None);
                    // 720D02…720EB0 的两层屏幕闪光、镜头与独立图形不参与攻击判定。
                    let now = r.resources.now_ms;
                    let pos = r.position();
                    e.flash_screen(
                        false,
                        FlashScreen {
                            origin: pos,
                            start: now,
                            spans: [0, 70, 200],
                            rgba: [255; 4],
                            effect: 2,
                            layer: dnf_pvf::town::Layer::Cover,
                        },
                    );
                    e.flash_screen(
                        false,
                        FlashScreen {
                            origin: pos,
                            start: now,
                            spans: [100, 100, 150],
                            rgba: [0, 0, 0, 255],
                            effect: 0,
                            layer: dnf_pvf::town::Layer::Bottom,
                        },
                    );
                    e.zoom(now, 1.1, 100, 0, pos, [true; 3]);
                    let mut final_fx = self.final_effect.following(
                        now,
                        pos,
                        [0, 0, 50],
                        r.resources.facing == D::Right,
                    )?;
                    final_fx.animation.set_flip_type(3);
                    final_fx.set_map_layer(dnf_pvf::town::Layer::Cover);
                    w.effects.push(final_fx);
                }
                self.event = 1;
            }
            _ => {}
        }
        if end && r.controlling {
            r.queue.request(next, args, 0, true, false);
        }
        Ok(())
    }
}

impl TwinGunblade {
    /// 715AB7 给两类主时钟分别写入原时长乘组号除四。第二层跟随首层重新挂接。
    pub(super) fn start_rapid_layers(&self, e: &mut PlayerEffects, now: i32) -> Result<()> {
        for (n, group) in self.rapid_slots.iter().enumerate() {
            for &i in &[group[0], group[2]] {
                let a = &mut e.animations[i].animation;
                a.restart(now)?;
                a.sample_elapsed(a.clip.duration_ms() * n as i32 / 4, now)?;
            }
        }
        Ok(())
    }

    /// 720A08…720BFA 只在该组主动画完成时取三次 92B830。显示实例不登记新碰撞框。
    fn rapid_layers(&mut self, r: &mut Runtime, e: &mut PlayerEffects) -> Result<()> {
        let now = r.resources.now_ms;
        for g in &self.rapid_slots {
            for indices in [&g[..2], &g[2..]] {
                let a = &mut e.animations[indices[0]].animation;
                a.advance(now)?;
                if !a.finished {
                    continue;
                }
                let mut draw = |lo: i32, hi: i32| {
                    let n =
                        crate::random::next_time_random(None, &mut self.visual, &mut || now as u32)
                            % 100;
                    crate::numeric::truncate_i32(crate::random::interpolate_range(
                        lo as f32, hi as f32, n as i32, 99,
                    ))
                };
                let angle = (draw(-10, 10) as f64).to_radians() as f32;
                let point = [draw(130, 240), draw(-200, 20)];
                for &i in indices {
                    let fx = &mut e.animations[i];
                    fx.layer = if i == g[0] { 1 } else { 2 };
                    fx.offset = point;
                    fx.animation.restart(now)?;
                    fx.animation.rotation = angle;
                    fx.animation.advance(now)?;
                    fx.attached = true;
                }
            }
        }
        Ok(())
    }
}
