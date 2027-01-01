//! 先核实角色和职业状态，再按原时点处理停顿、动作退出与重入。
use super::*;
use crate::character::casting::PreparedCast;

/// 在退出旧动作前一次性认领公共技能、投掷物或本职业施法。其他动作沿用各职业的入口。
pub(super) enum PreparedEntry {
    Common(crate::jobs::common::BuffEntry),
    Item(Casting),
    Job(Option<PreparedCast>),
}

impl PlayerCharacter {
    /// 换房和复活均已确认站立，丢弃上一个动作的请求，走职业收状态入口恢复指令表，不另发 05h。
    pub(super) fn reset_to_standing(&mut self) -> Result<()> {
        self.runtime.queue.clear();
        self.receive_state(&StateRequest {
            state: CharacterState::Standing, arguments: Vec::new(), priority: 0, sent: true,
        })
    }

    /// 远端换段可能早于本地准备动作的末帧，按收包时的地形重查该方向的可达位置。
    pub(crate) fn receive_state_on_map(
        &mut self,
        request: &StateRequest,
        map: &CNRDMap,
    ) -> Result<()> {
        // 状态 10 在任何地形或对象预判前拒收。其他动作保留先确定可达位置、再核对职业参数的顺序。
        let cast = (request.state == CharacterState::Casting)
            .then(|| self.prepare_entry(request)).transpose()?;
        match &mut self.profession {
            Profession::Gunner(g) | Profession::AtGunner(g) => self.gunner_actions.prepare_movement(
                &self.runtime, request, Some(g), &self.objects, map, &mut self.skill_environment.modifier,
            ),
            Profession::Mage(mage) => mage.prepare_movement(&self.runtime, map),
            Profession::Fighter(fighter) => fighter.prepare_movement(&self.runtime, map, &self.objects),
            Profession::Swordman(s) => s.prepare_movement(
                &self.runtime, request, &self.objects, map, &mut self.skill_environment.modifier,
            ),
            Profession::Priest => {}
        }
        if let Some((shot_skill, prepared)) = cast {
            self.commit_entry(request, shot_skill, prepared)
        } else {
            self.receive_state(request)
        }
    }

    /// 同一份职业判断供主体结束和附层退出使用，避免同号状态串入其他职业。
    pub(super) fn melee_end(&self, state: CharacterState) -> Option<MeleeEnd> {
        match &self.profession {
            Profession::Swordman(s) => s.melee_end(state),
            Profession::Fighter(fighter) => fighter.melee_end(state),
            Profession::Gunner(g) | Profession::AtGunner(g) => g.melee.as_ref()?.melee_end(state),
            Profession::Mage(_) | Profession::Priest => None,
        }
    }

    /// 本地确认和远端收包共用同一次预检。施法先于地形预判、命中停顿和任何旧状态清理。
    pub fn receive_state(&mut self, request: &StateRequest) -> Result<()> {
        let (shot_skill, prepared) = self.prepare_entry(request)?;
        self.commit_entry(request, shot_skill, prepared)
    }

    /// 只允许所属职业认领施法。物品首段和后续出手在职业分派前单独解析。
    fn prepare_entry(&mut self, request: &StateRequest) -> Result<(Option<i32>, PreparedEntry)> {
        let r = &self.runtime;
        let args = request.arguments.as_slice();
        let mut shot = None;
        let prepared = match request.state {
            CharacterState::Buff | CharacterState::QuickStanding => {
                let caster = self.profession.buff_caster(&self.priest_actions);
                PreparedEntry::Common(caster.resolve(r, &self.skill_environment, request)?)
            }
            CharacterState::Casting if Casting::is_item_request(r, args) => {
                PreparedEntry::Item(Casting::resolve_item(r, args)?)
            }
            CharacterState::Casting => {
                self.skill_job()?;
                let env = &mut self.skill_environment;
                let cast = match &self.profession {
                    Profession::Swordman(s) => s.techniques.resolve_cast(r, args, &mut env.modifier)?,
                    Profession::Fighter(fighter) => fighter.resolve_cast(r, args, &mut env.modifier)?,
                    Profession::Mage(mage) => mage.resolve_cast(r, args, &env.modifier)?.into(),
                    Profession::Priest => self.priest_actions.resolve_cast(r, args, env)?,
                    Profession::Gunner(_) | Profession::AtGunner(_) => self.gunner_actions.resolve_cast(r, args, env)?,
                };
                PreparedEntry::Job(Some(cast))
            }
            _ => {
                match &self.profession {
                    Profession::Swordman(s) => s.validate_state(r, request)?,
                    Profession::Fighter(fighter) => fighter.validate_state(r, request)?,
                    Profession::Priest => {
                        self.priest_actions.validate_state(r, request, &self.skill_environment.modifier)?;
                    }
                    Profession::Gunner(g) | Profession::AtGunner(g) => {
                        shot = self.gunner_actions.validate_state(
                            r, request, Some(g), &self.objects, matches!(self.profession, Profession::AtGunner(_)),
                        )?;
                    }
                    Profession::Mage(_) => {}
                }
                PreparedEntry::Job(None)
            }
        };
        Ok((shot, prepared))
    }

    /// 保存当前命中停顿，完成整次状态提交后再恢复，拒收的请求不会触碰停顿。
    fn commit_entry(
        &mut self, request: &StateRequest, shot_skill: Option<i32>, prepared: PreparedEntry,
    ) -> Result<()> {
        let stop_frame_afterimages = self.profession.gunner()
            .is_some_and(|g| g.stop_frame_afterimages(&self.runtime, request));
        let pause = self.runtime.suspend_hit_pause_for_state()?;
        let temporary = !self.runtime.character.temporary_skill_levels.is_empty();
        let newly_dead = self.priest_actions.entering_death(&self.runtime, request.state);
        let result = self.receive_state_entry(request, shot_skill, prepared).and_then(|()| {
            if newly_dead {self.sacrifice_soul()?;}
            Ok(())
        });
        if std::mem::take(&mut self.runtime.resources.temporary_levels_cleared) {
            self.runtime.skills.clear_temporary_levels();
        }
        if temporary && self.runtime.character.temporary_skill_levels.is_empty() {
            self.refresh_job_passives();
            if matches!(self.profession, Profession::Swordman(_)) {
                crate::jobs::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
            }
        }
        self.runtime
            .restore_hit_pause_after_state(pause, request.state)?;
        // 4A8B20 → AD8290 对新挂接附层检查零时刻的当前帧。实例内的播放位保证同帧更新不重复。
        if result.is_ok() {
            if let Some(melee) = self.profession.gunner_mut().and_then(|g| g.melee.as_mut()) {
                melee.state_entered(&self.runtime, &mut self.skill_environment.modifier);
            }
            if stop_frame_afterimages && let Some(frames)=&mut self.effects.frame_afterimages {frames.endCreateSpectrum();}
            for layer in self.effects.animations.iter_mut().filter(|e| e.attached) {
                if let Some(tag) = layer.animation.take_frame_sound() {
                    self.runtime.resources.play(tag);
                }
            }
        }
        result
    }

    /// 先处理同号换段，再按职业清理真正结束的施法。选人和法师连续准备不解除原实例。
    fn leave_cast(&mut self, state: CharacterState, next: Option<&Casting>) -> Result<()> {
        let r = &mut self.runtime;
        let env = &mut self.skill_environment;
        let fx = &mut self.effects;
        let w = &mut self.objects;
        let replacing = r.casting.zip(next).is_some_and(|(old, new)| {
            old.item_style != new.item_style || old.skill != new.skill
        });
        let ends = r.casting.is_some() && next.is_none();
        let clear = match &mut self.profession {
            Profession::Gunner(_) | Profession::AtGunner(_) => {
                self.gunner_actions.leave_state(r, env, w, fx, state, next, &mut self.camera_return)?;
                ends
            }
            Profession::Priest => {
                self.priest_actions.leave_attack(r, fx, w, next, ends || replacing)?;
                ends || replacing
            }
            Profession::Mage(mage) => {
                if r.casting.is_some() {
                    let mobile = mage.transition(r, env, state)?;
                    if mobile { return Ok(()); }
                    if ends || replacing { mage.clear_cast(r, fx)?; }
                }
                ends || replacing
            }
            Profession::Swordman(s) => {
                if ends { s.onEndState_Casting(r, env)?; }
                ends
            }
            Profession::Fighter(fighter) => {
                if ends {
                    fighter.leave_cast(w)?;
                }
                ends
            }
        };
        if clear {
            r.casting = None;
            fx.clear_phase();
        }
        Ok(())
    }

    /// 职业入口在公共收状态暂停处理之内执行，不能直接从发送请求处跳入。
    pub(super) fn receive_state_entry(
        &mut self,
        request: &StateRequest,
        shot_skill: Option<i32>,
        prepared: PreparedEntry,
    ) -> Result<()> {
        let state = request.state;
        let next = match &prepared {
            PreparedEntry::Item(cast) => Some(cast),
            PreparedEntry::Job(Some(p)) => Some(&p.cast),
            _ => None,
        };
        match &mut self.profession {
            Profession::Priest => self.priest_actions.before_entry(
                &mut self.runtime, &mut self.effects, request, next,
            )?,
            Profession::Mage(mage) => mage.before_entry(
                &mut self.runtime, request, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects, self.particles.quality,
            )?,
            // 6D9160 早于本帧更新的 05 也必须看到驱散或新副本清理。
            Profession::Fighter(fighter) => fighter.refresh_attack_scale(&mut self.runtime),
            Profession::Gunner(g) | Profession::AtGunner(g) => {
                g.leave_cannon_draw(&mut self.runtime, &mut self.effects, state)?;
            }
            Profession::Swordman(s) => s.techniques.leave_wave_area(&mut self.runtime, &mut self.objects, state)?,
        }
        if matches!(
            GetState(&self.runtime.action),
            CharacterState::JobSpecific(_)
        ) {
            EndDrawCastGauge(&mut self.runtime);
        }
        self.runtime.resources.reset_frame_sounds();
        if GetState(&self.runtime.action) == CharacterState::Down && state != CharacterState::Down {
            let res = &mut self.runtime.resources;
            res.motions.set_paused(false, res.now_ms)?;
            SetCustomDamageType(&mut res.motions, None, res.now_ms)?;
        }
        self.leave_cast(state, next)?;
        // 进入公共增益、快速起身或投掷物也会离开职业动作。
        match &mut self.profession {
            Profession::Swordman(s) => s.onEndState_Swordman(
                &mut self.runtime, &mut self.skill_environment, &mut self.effects, request,
            )?,
            Profession::Gunner(g) | Profession::AtGunner(g) => self.gunner_actions.onEndState_Gunner(
                &mut self.runtime, request, Some(g), &mut self.skill_environment,
                &mut self.effects, &mut self.objects, &mut self.camera_return,
            )?,
            Profession::Fighter(fighter) => fighter.onEndState_Fighter(
                &mut self.runtime, state, &mut self.skill_environment,
                &mut self.effects, &mut self.objects, &mut self.camera_return,
            )?,
            Profession::Priest => self.priest_actions.detach_cast(&self.runtime, &mut self.effects),
            Profession::Mage(_) => {}
        }
        crate::jobs::common::exit(
            &mut self.runtime, &mut self.skill_environment, &mut self.usage, &mut self.effects,
            &mut self.objects, &mut self.particles,
            self.profession.buff_caster(&self.priest_actions),
            request,
        )?;
        if matches!(self.profession, Profession::Priest) {
            self.priest_actions.onEndState_Priest(
                &mut self.runtime, state, &mut self.effects, &mut self.objects, &mut self.skill_environment,
            )?;
        }
        if self.melee_end(GetState(&self.runtime.action)).is_some() {
            self.effects.clear_phase();
        }
        let job_cast = match prepared {
            PreparedEntry::Common(entry) => {
                crate::jobs::common::enter(
                    &mut self.runtime, &mut self.skill_environment, &mut self.effects,
                    self.profession.buff_caster(&self.priest_actions),
                    request, entry,
                )?;
                self.profession.refresh(&mut self.runtime)?;
                return self.finish_state(state);
            }
            PreparedEntry::Item(cast) => {
                cast.apply(&mut self.runtime, request.into())?;
                if let Profession::Fighter(fighter) = &self.profession {
                    fighter.onSetState_Throw(&mut self.runtime)?;
                }
                return self.finish_state(state);
            }
            PreparedEntry::Job(cast) => cast,
        };
        if let Some(job) = self.profession.basic_job() {
            if job.gunner() {
                self.gunner_actions.before_enter_state(
                    &mut self.runtime, &mut self.skill_environment, &mut self.objects, request,
                )?;
            }
            let previous_state = GetState(&self.runtime.action);
            let state = if shot_skill.is_some() { CharacterState::NormalAttack } else { state };
            let entry = ActionEntryRequest { state, ..request.into() };
            self.launch_phase.leave(job, &self.runtime, &mut self.effects);
            let handled = match &mut self.profession {
                Profession::Gunner(g) | Profession::AtGunner(g) => self.gunner_actions.onSetState_Gunner(
                    &mut self.runtime, &entry, Some(g), &mut self.skill_environment,
                    &mut self.effects, &mut self.objects, &mut self.particles, self.weapon, job_cast,
                )?,
                Profession::Fighter(fighter) => fighter.onSetState_Fighter(
                    &mut self.runtime, &entry, &mut self.skill_environment.modifier,
                    &mut self.effects, &mut self.objects, self.particles.quality, job_cast,
                )?,
                Profession::Mage(mage) => mage.onSetState_Mage(
                    &mut self.runtime, &entry, self.weapon, &mut self.skill_environment.modifier,
                    &mut self.effects, &mut self.objects, job_cast.map(|p| p.cast),
                )?,
                Profession::Priest => self.enter_priest(&entry, job_cast)?,
                Profession::Swordman(_) => unreachable!("鬼剑士不使用共享动作表"),
            };
            if !handled {
                if let Some(melee) = self.profession.gunner_mut().and_then(|g| g.melee.as_mut())
                    && melee.melee_end(state).is_some()
                {
                    melee.enter(
                        &mut self.runtime, entry, &mut self.skill_environment.modifier,
                        &mut self.effects, self.particles.quality, &mut self.objects,
                    )?;
                } else if state == job.launch().state {
                    self.launch_phase = job.enter(
                        &mut self.runtime, entry, self.launch_attack,
                        &mut self.skill_environment.modifier, &mut self.effects,
                    )?;
                } else {
                    ensure!(!matches!(state, CharacterState::JobSpecific(_)), "unknown job state");
                    // 职业在 4D16D0 → 4E88D0 前写入参数，公共入口按朝向、方向键和攻速安装运动。
                    if state == CharacterState::NormalAttack {
                        let index = *entry.arguments.first().context("normal attack index missing")?;
                        let table = job.normal_attack(&self.runtime, index, &self.skill_environment.modifier);
                        self.runtime.character.attack_release_motion = table.release;
                        self.runtime.character.attack_forward_motion = table.forward;
                    }
                    if let Profession::Fighter(fighter) = &self.profession {
                        fighter.onSetState_BasicAttack(&mut self.runtime, entry)?;
                    } else {
                        match &mut self.profession {
                            Profession::Gunner(gunner) | Profession::AtGunner(gunner) => {
                                gunner.prepare_attack(&mut self.runtime, state)?;
                                if let Some(melee) = &gunner.melee {
                                    melee.prepare_jump(&mut self.runtime, previous_state, state);
                                }
                            }
                            Profession::Priest => self.priest_actions.select_attack(
                                &mut self.runtime, &entry, &mut self.skill_environment.modifier,
                            )?,
                            Profession::Mage(mage) => mage.battle.select(&mut self.runtime, &entry),
                            _ => {}
                        }
                        self.runtime.enter_common_action(entry)?;
                        match job {
                            BasicJob::Mage => crate::jobs::mage::attack_sounds(&mut self.runtime),
                            BasicJob::Priest => self.priest_actions.after_attack(
                                &mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects,
                            )?,
                            _ => {}
                        }
                    }
                }
            }
            match &mut self.profession {
                Profession::Gunner(gunner) | Profession::AtGunner(gunner) => {
                    if let Some(cut) = &mut self.gunner_actions.veiled_cut {
                        cut.enter(&self.runtime, previous_state, &request.arguments,
                            &mut self.skill_environment.modifier, &mut self.objects)?;
                    }
                    gunner.enter(
                        &mut self.runtime, &mut self.objects, &request.arguments, shot_skill,
                        previous_state, &mut self.skill_environment.modifier, &mut self.effects,
                    )?;
                }
                Profession::Mage(mage) => mage.broom.after_entry(
                    &mut self.runtime, self.weapon, &mut self.skill_environment.modifier,
                    &mut self.effects, &mut self.objects, previous_state, &request.arguments,
                )?,
                _ => {}
            }
            job.refresh(&mut self.runtime)?;
            match &self.profession {
                Profession::Gunner(gunner) | Profession::AtGunner(gunner) => {
                    self.gunner_actions.refresh_twin(&mut self.runtime, &mut self.effects, state)?;
                    gunner.onAfterSetState_Gunner(&mut self.runtime, &mut self.skill_environment.modifier)?;
                }
                Profession::Priest => {
                    if let Some(s) = &self.priest_actions.smasher {
                        s.refresh(&mut self.runtime)?;
                    }
                }
                _ => {}
            }
        } else if let Profession::Swordman(s) = &mut self.profession {
            s.enter_action(
                request, &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier,
                &mut self.objects, self.particles.quality, self.launch_attack, job_cast,
            )?;
        }
        self.finish_state(state)
    }

    /// 按收到的原状态号确认请求，即使职业将其改写为普攻也不改变报文身份。
    pub(super) fn finish_state(&mut self, state: CharacterState) -> Result<()> {
        match &mut self.profession {
            Profession::Priest => self.priest_actions.prepare_awakening(&mut self.runtime, &mut self.skill_environment)?,
            Profession::Mage(mage) => mage.after_entry(
                &mut self.runtime, self.weapon, &mut self.skill_environment.modifier, &mut self.effects,
            )?,
            Profession::Fighter(fighter) => fighter.onAfterSetState_Fighter(
                &mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects, &mut self.objects,
            )?,
            _ => {}
        }
        self.runtime.queue.acknowledge(state);
        CurrentAnimationProc(
            &mut self.runtime.resources.motions,
            self.runtime.resources.now_ms,
        )?;
        // 首段状态可能在本帧更新后才收到。零时长登记在首次绘制前就已读满，动作仍按补时推进。
        if matches!(state, CharacterState::Casting | CharacterState::Buff) {
            Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        }
        Ok(())
    }
}
