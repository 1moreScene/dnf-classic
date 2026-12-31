//! 先核实角色和职业状态，再按原时点处理停顿、动作退出与重入。
use super::*;

impl PlayerCharacter {
    /// 远端换段可能早于本地准备动作的末帧，按收包时的地形重查该方向的可达位置。
    pub(crate) fn receive_state_on_map(
        &mut self,
        request: &StateRequest,
        map: &CNRDMap,
    ) -> Result<()> {
        if let Some(gun) = &mut self.gunner_actions.at_launcher {
            gun.check_exit(&self.runtime, map);
        }
        if let Some(mage) = &mut self.mage {
            mage.battle.check_exit(&self.runtime, map);
        }
        if let Some(f) = &mut self.fighter
            && GetState(&self.runtime.action).job::<crate::jobs::fighter::FighterState>()
                == Some(crate::jobs::fighter::FighterState::Mount)
        {
            let active = self
                .objects
                .instances
                .iter()
                .filter_map(crate::world::PassiveObjectCollision::from_instance)
                .collect::<Vec<_>>();
            f.suplex.brawler.check_exit(&self.runtime, map, &active);
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.prepare_movement(
                &self.runtime, request, &self.objects, map, &mut self.skill_environment.modifier,
            );
        }
        if let Some(t) = &mut self.gunner_actions.punisher {
            t.prepare_shot(&self.runtime, &self.objects, Some(map), request);
        }
        if let Some(melee) = self.gunner.as_mut().and_then(|g| g.melee.as_mut()) {
            melee.prepare(&self.runtime, request, &mut self.skill_environment.modifier, map, &self.objects);
        }
        self.receive_state(request)
    }

    /// 同一份职业判断供主体结束和附层退出使用，避免同号状态串入其他职业。
    pub(super) fn melee_end(&self, state: CharacterState) -> Option<MeleeEnd> {
        match &self.profession {
            Profession::Swordman(s) => s.melee_end(state),
            Profession::Basic(BasicJob::Fighter) => self.fighter.as_ref()?.melee_end(state),
            Profession::Basic(_) => self.gunner.as_ref()?.melee.as_ref()?.melee_end(state),
        }
    }

    /// 公共收状态先保存命中停顿，再进入所属职业的状态分派。
    pub fn receive_state(&mut self, request: &StateRequest) -> Result<()> {
        if matches!(self.profession, Profession::Basic(BasicJob::Priest)) {
            self.priest_actions.validate_state(&self.runtime, request, &self.skill_environment.modifier)?;
        }
        let shot_skill = match self.profession {
            Profession::Basic(job) if job.gunner() => self.gunner_actions.validate_state(
                &self.runtime, request, &self.gunner, &self.objects, job == BasicJob::AtGunner,
            )?,
            _ => None,
        };
        let stop_frame_afterimages = self.gunner.as_ref()
            .is_some_and(|g| g.stop_frame_afterimages(&self.runtime, request));
        if let Profession::Swordman(s) = &self.profession {
            s.validate_state(&self.runtime, request)?;
        }
        if let Some(fighter) = &self.fighter {
            fighter.validate_state(&self.runtime, request)?;
        }
        let mage_cast = if let Some(mage) = &self.mage {
            mage.validate_state(&self.runtime, request, &self.skill_environment.modifier)?
        } else {
            None
        };
        let pause = self.runtime.suspend_hit_pause_for_state()?;
        let temporary = !self.runtime.character.temporary_skill_levels.is_empty();
        let newly_dead = self.priest_actions.entering_death(&self.runtime, request.state);
        let result = self.receive_state_entry(request, shot_skill, mage_cast).and_then(|()| {
            if newly_dead {self.sacrifice_soul()?;}
            Ok(())
        });
        if std::mem::take(&mut self.runtime.resources.temporary_levels_cleared) {
            self.runtime.skills.clear_temporary_levels();
        }
        if temporary && self.runtime.character.temporary_skill_levels.is_empty() {
            self.refresh_job_passives();
        }
        if temporary
            && self.runtime.character.temporary_skill_levels.is_empty()
            && matches!(self.profession, Profession::Swordman(_))
        {
            crate::jobs::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
        }
        self.runtime
            .restore_hit_pause_after_state(pause, request.state)?;
        // 4A8B20 → AD8290 对新挂接附层检查零时刻的当前帧。实例内的播放位保证同帧更新不重复。
        if result.is_ok() {
            if let Some(melee) = self.gunner.as_mut().and_then(|g| g.melee.as_mut()) {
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

    /// 职业入口在公共收状态暂停处理之内执行，不能直接从发送请求处跳入。
    pub(super) fn receive_state_entry(
        &mut self,
        request: &StateRequest,
        shot_skill: Option<i32>,
        mage_cast: Option<Casting>,
    ) -> Result<()> {
        if matches!(self.profession,Profession::Basic(BasicJob::Priest)) {
            self.priest_actions.exorcist_mastery.before_entry(&mut self.runtime, request)?;
        }
        if let Some(mage)=&mut self.mage {
            mage.before_entry(
                &mut self.runtime, request, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects, self.particles.quality,
            )?;
        }
        // 6D9160 在每次安装 ATK 时都查有效位；早于本帧更新的 05 也必须看到驱散或新副本清理。
        if let Some(fighter)=&self.fighter {fighter.refresh_attack_scale(&mut self.runtime);}
        let state = request.state;
        if let Some(b) = &mut self.priest_actions.blessings {
            b.leave(&mut self.runtime,&mut self.effects,state,&request.arguments);
        }
        if let Some(g)=&mut self.gunner {
            g.leave_cannon_draw(&mut self.runtime, &mut self.effects, state)?;
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.leave_wave_area(&mut self.runtime,&mut self.objects,state)?;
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
        self.gunner_actions.leave_throw_and_shoot(
            &mut self.runtime, &mut self.skill_environment, &mut self.objects, &mut self.effects, state,
        )?;
        self.priest_actions.leave_attack(&mut self.runtime, &mut self.effects, &mut self.objects, request)?;
        self.gunner_actions.leave_equipment(&mut self.runtime, &mut self.effects, request);
        let mobile=if let Some(mage)=&mut self.mage && self.runtime.casting.is_some() {
            mage.transition(&mut self.runtime,&mut self.skill_environment,state)?
        } else {false};
        if let Some(h) = &self.gunner_actions.heavy {
            h.leave_uranium(&mut self.runtime, request);
        }
        // 连续 05 中若另一技能的准备向量直接接替旧动作，就在覆盖前释放上一套施法资源。
        // 同一施法的选点、出手、天雷及极冰盛宴的多段准备仍保留旧实例。
        let replace_cast = (self.mage.is_some() || matches!(self.profession,Profession::Basic(BasicJob::Priest)))
            && state == CharacterState::Casting
            && matches!(request.arguments.as_slice(), [0,style,id,_,_,_,_,_,..]
                if self.runtime.casting.is_some_and(|c| c.item_style != *style || c.skill != *id));
        if self.runtime.casting.is_some() && (state != CharacterState::Casting || replace_cast) && !mobile {
            self.gunner_actions.leave_cast(
                &mut self.runtime, &mut self.effects, &mut self.objects, &mut self.camera_return,
                getJob(&self.skill_environment),
            )?;
            if let Some(cast) = &self.priest_actions.cast {
                cast.clear(&mut self.effects);
            }
            crate::jobs::gunner::ammo::leave(&mut self.runtime, &mut self.skill_environment)?;
            if let Some(mage)=&mut self.mage {mage.clear_cast(&mut self.runtime,&mut self.effects)?;}
            if let Profession::Swordman(s) = &self.profession {
                s.onEndState_Casting(&mut self.runtime, &mut self.skill_environment)?;
            }
            if let Some(f)=&mut self.fighter { f.projectiles.nen.leave_cast(&mut self.objects)?; }
            self.runtime.casting = None;
            self.effects.clear_phase();
        }
        // 进入公共增益、快速起身或投掷物也会离开职业动作。
        if let Profession::Swordman(s) = &mut self.profession {
            s.onEndState_Swordman(&mut self.runtime, &mut self.skill_environment, &mut self.effects, request)?;
        }
        if matches!(self.profession, Profession::Basic(job) if job.gunner()) {
            self.gunner_actions.onEndState_Gunner(&mut self.runtime, request, self.gunner.as_ref(),
                &mut self.skill_environment, &mut self.effects, &mut self.objects, &mut self.camera_return)?;
        }
        crate::jobs::fighter::Fighter::onEndState_Fighter(self.fighter.as_mut(), &mut self.runtime, state,
            &mut self.skill_environment, &mut self.effects, &mut self.objects, &mut self.camera_return)?;
        self.priest_actions.detach_cast(&self.runtime, &mut self.effects);
        crate::jobs::common::exit(
            &mut self.runtime, &mut self.skill_environment, &mut self.usage, &mut self.effects,
            &mut self.objects, &mut self.particles,
            self.profession.buff_caster(self.fighter.as_mut(), self.mage.as_mut(), &self.priest_actions),
            request,
        )?;
        self.priest_actions.onEndState_Priest(
            &mut self.runtime, state, &mut self.effects, &mut self.objects, &mut self.skill_environment,
        )?;
        if self.melee_end(GetState(&self.runtime.action)).is_some() {
            self.effects.clear_phase();
        }
        if matches!(state, CharacterState::Buff | CharacterState::QuickStanding) {
            crate::jobs::common::enter(
                &mut self.runtime, &mut self.skill_environment, &mut self.effects,
                self.profession.buff_caster(self.fighter.as_mut(), self.mage.as_mut(), &self.priest_actions),
                request,
            )?;
            self.profession.refresh(&mut self.runtime)?;
            return self.finish_state(state);
        }
        // 4E8AED 在职业动作分派前处理投掷物。第二段只带阶段号，由首段决定施法种类。
        if state == CharacterState::Casting
            && Casting::is_item_request(&self.runtime, &request.arguments)
        {
            Casting::enter(
                &mut self.runtime,
                ActionEntryRequest {
                    state,
                    arguments: request.arguments.clone(),
                    reset_state_timer: true,
                    reset_body_motion: true,
                },
            )?;
            if let Some(fighter) = &self.fighter {
                fighter.onSetState_Throw(&mut self.runtime)?;
            }
            return self.finish_state(state);
        }
        self.gunner_actions.before_enter_state(
            &mut self.runtime, &mut self.skill_environment, &mut self.objects, request,
        )?;
        match &mut self.profession {
            Profession::Basic(job) => {
                // 职业枚举是值，释放阶段可以同时访问施法者、本次场景与受体的投递队列。
                let basic_job = *job;
                let job = &basic_job;
                let previous_state = GetState(&self.runtime.action);
                let state = if shot_skill.is_some() { CharacterState::NormalAttack } else { state };
                let entry = ActionEntryRequest {
                    state,
                    arguments: request.arguments.clone(),
                    reset_state_timer: true,
                    reset_body_motion: true,
                };
                self.launch_phase.leave(*job, &self.runtime, &mut self.effects);
                if job.gunner() && self.gunner_actions.onSetState_Gunner(
                    &mut self.runtime, &entry, self.gunner.as_ref(), &mut self.skill_environment,
                    &mut self.effects, &mut self.objects, &mut self.particles, self.weapon,
                )? {
                } else if let Some(fighter) = &mut self.fighter
                    && fighter.onSetState_Fighter(&mut self.runtime, &entry,
                        &mut self.skill_environment.modifier, &mut self.effects, &mut self.objects, self.particles.quality)? {
                } else if *job == BasicJob::Mage && let Some(mage) = &mut self.mage
                    && mage.onSetState_Mage(
                        &mut self.runtime, &entry, self.weapon, &mut self.skill_environment.modifier,
                        &mut self.effects, &mut self.objects, mage_cast,
                    )? {
                } else if *job == BasicJob::Priest && self.enter_priest(&entry)? {
                } else if let Some(melee) = self.gunner.as_mut().and_then(|g| g.melee.as_mut())
                    && melee.melee_end(state).is_some()
                {
                    melee.enter(
                        &mut self.runtime, entry, &mut self.skill_environment.modifier,
                        &mut self.effects, self.particles.quality, &mut self.objects,
                    )?;
                } else if state == job.launch().state {
                    self.launch_phase = job.enter(
                        &mut self.runtime,
                        entry,
                        self.launch_attack,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                    )?;
                } else {
                    ensure!(
                        !matches!(state, CharacterState::JobSpecific(_)),
                        "unknown job state"
                    );
                    // 职业在 4D16D0 → 4E88D0 前写入参数，公共入口按朝向、方向键和攻速安装运动。
                    if state == CharacterState::NormalAttack {
                        let index = *entry
                            .arguments
                            .first()
                            .context("normal attack index missing")?;
                        let table = job.normal_attack(&self.runtime, index, &self.skill_environment.modifier);
                        self.runtime.character.attack_release_motion = table.release;
                        self.runtime.character.attack_forward_motion = table.forward;
                    }
                    if let Some(gunner) = &mut self.gunner {
                        gunner.prepare_attack(&mut self.runtime, state)?;
                    }
                    if *job == BasicJob::Priest {
                        self.priest_actions.select_attack(
                            &mut self.runtime, &entry, &mut self.skill_environment.modifier,
                        )?;
                    }
                    if let Some(mage) = &self.mage {
                        mage.battle.select(&mut self.runtime, &entry);
                    }
                    if let Some(melee) = self.gunner.as_ref().and_then(|g| g.melee.as_ref()) {
                        melee.prepare_jump(&mut self.runtime, previous_state, state);
                    }
                    if let Some(fighter) = &self.fighter {
                        fighter.onSetState_BasicAttack(&mut self.runtime, entry)?;
                    } else {
                        self.runtime.enter_common_action(entry)?;
                    }
                    match job {
                        BasicJob::Mage => crate::jobs::mage::attack_sounds(&mut self.runtime),
                        BasicJob::Priest => self.priest_actions.after_attack(
                            &mut self.runtime, &mut self.skill_environment.modifier, &mut self.effects,
                        )?,
                        BasicJob::Fighter | BasicJob::Gunner | BasicJob::AtGunner => {}
                    }
                }
                if let Some(cut) = &mut self.gunner_actions.veiled_cut {
                    cut.enter(&self.runtime, previous_state, &request.arguments,
                        &mut self.skill_environment.modifier, &mut self.objects)?;
                }
                if let Some(gunner) = &mut self.gunner {
                    gunner.enter(
                        &mut self.runtime,
                        &mut self.objects,
                        &request.arguments,
                        shot_skill,
                        previous_state,
                        &mut self.skill_environment.modifier,
                        &mut self.effects,
                    )?;
                }
                if let Some(mage)=&mut self.mage {
                    mage.broom.after_entry(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,previous_state,&request.arguments)?;
                }
                job.refresh(&mut self.runtime)?;
                self.gunner_actions.refresh_twin(&mut self.runtime, &mut self.effects, state)?;
                if let Some(s) = &self.priest_actions.smasher {
                    s.refresh(&mut self.runtime)?;
                }
                if let Some(gunner) = &self.gunner {
                    gunner.onAfterSetState_Gunner(&mut self.runtime, &mut self.skill_environment.modifier)?;
                }
            }
            Profession::Swordman(s) => s.enter_action(
                request, &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier,
                &mut self.objects, self.particles.quality, self.launch_attack,
            )?,
        }
        self.finish_state(state)
    }

    /// 按收到的原状态号确认请求，即使职业将其改写为普攻也不改变报文身份。
    pub(super) fn finish_state(&mut self, state: CharacterState) -> Result<()> {
        if let Some(a) = &self.priest_actions.monk_awakening {
            a.prepare(&mut self.runtime, &mut self.skill_environment)?;
        }
        if let Some(mage)=&mut self.mage {
            mage.after_entry(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects)?;
        }
        if let Some(fighter) = &mut self.fighter {
            fighter.onAfterSetState_Fighter(&mut self.runtime, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects)?;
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
