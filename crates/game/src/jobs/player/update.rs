//! 按输入、动作、物件和粒子的既有顺序推进角色时钟。
use super::*;

impl PlayerCharacter {
    /// 4CAA67..4CAB10 → 4BAC8E，普通地面两次着地分别选 11/12 号公共粒子。
    pub fn advance_particles(&mut self, archive: &Archive) -> Result<()> {
        self.particles.bind_random(&self.runtime.damage);
        match &mut self.profession {
            Profession::Fighter(_) => {
                for o in &mut self.objects.instances {
                    if !o.dead {o.render_grappler_layers(self.particles.quality as usize)?;}
                }
            }
            Profession::Mage(mage) => mage.emit_particles(&self.runtime, &mut self.particles)?,
            _ => {}
        }
        self.runtime.emit_appendage_particles(&mut self.particles)?;
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.asura.particles(&self.runtime, &mut self.particles)?;
            s.techniques.blache_particles(&mut self.objects, &mut self.particles, self.runtime.resources.now_ms)?;
        }
        for (path, point, right, start) in self.effects.bursts.drain(..) {
            let source = crate::global::particle::CreateParticleCreater(archive, path)?;
            self.particles.emit_at(&source, point, right, start)?;
        }
        for effect in &mut self.effects.recovery {
            effect.advance(archive, &mut self.runtime, &mut self.particles)?;
        }
        self.effects
            .recovery
            .retain(|v| !IsEnd(&v.effect.animation));
        use crate::character::{
            movement::MovementDirection, runtime_resources::ActionOutput, state::DamagePhase,
        };
        let position = self.runtime.position();
        let res = &mut self.runtime.resources;
        res.statuses.advance_visuals(
            archive,
            &mut self.particles,
            position,
            GetDirection(res) == MovementDirection::Right,
            res.now_ms,
        )?;
        self.runtime
            .appendages
            .advance_visuals(archive, res.now_ms)?;
        self.avatar_effect
            .advance(&mut self.runtime, &mut self.particles)?;
        self.effects
            .body
            .advance(&mut self.runtime, &mut self.particles)?;
        let res = &self.runtime.resources;
        for event in &res.outputs {
            if let ActionOutput::DamageLanding(phase) = event {
                let path = res.surface.landing_particle(*phase == DamagePhase::Motion);
                self.objects.outputs.push((
                    0,
                    self.runtime.position(),
                    GetDirection(res) == MovementDirection::Right,
                    crate::action::Command::Particle(path.into(), [0; 3]),
                ));
            }
        }
        let res = &mut self.runtime.resources;
        res.outputs.extend(
            res.motions
                .sounds
                .drain(..)
                .map(ActionOutput::SoundResource),
        );
        res.outputs
            .retain(|event| !matches!(event, ActionOutput::DamageLanding(_)));
        self.particles
            .advance(archive, &mut self.objects, self.runtime.resources.now_ms)
    }

    /// 一个真实对象按时间、共享输入、公共指令和职业 Z 顺序执行，状态仍通过请求/接收边界应用。
    pub fn update(
        &mut self,
        now_ms: i32,
        held: &BTreeSet<i32>,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        // 本机在本帧动作提交后消费，远端在收包后立即消费。无界面时不积压旧帧通知。
        self.effects.skill_cutscenes.clear();
        self.advance_fire_bomb(now_ms)?;
        self.skill_environment.maximum_mp = self.runtime.attributes.integer("[mp max]")?;
        self.skill_environment.cool_time_multiplier = self.runtime.attributes.cool_time_multiplier;
        self.skill_environment.dead = self.runtime.hp.dead;
        self.skill_environment.failure_motion.update(now_ms)?;
        let previous_now = self.runtime.resources.now_ms;
        let paused = self.runtime.hit_pause.is_some();
        let elapsed = self.runtime.hit_pause_elapsed(now_ms)?;
        // 4A7960 只冻结上一帧已存在的附层。动作回调可能在本帧创建或重启同一个槽的动画，
        // 因此在分派职业动作之前结算本段暂停，不能把新动画送回 previous_now。
        if paused {
            let frozen_until = now_ms.wrapping_sub(elapsed);
            for layer in self.effects.animations.iter_mut().filter(|e| e.attached) {
                layer.animation.advance_frozen(previous_now, frozen_until)?;
            }
        }
        // 同一次逐轴积分使用相同的活动物件列表，下一帧重新读取创建、销毁和脚本修改。
        let objects = self
            .objects
            .instances
            .iter()
            .filter_map(crate::world::PassiveObjectCollision::from_instance)
            .collect::<Vec<_>>();
        self.runtime.apply_shake_feedback(map, &objects)?;
        self.runtime.advance_with_objects(elapsed, map, &objects)?;
        self.runtime.advance_brawler_target(now_ms,map,&objects);
        let basic_job = self.profession.basic_job();
        let gunner_job = basic_job.filter(|job| job.gunner());
        let combo = match &self.profession {
            Profession::Swordman(s) => s.job.combo_accept_frame(
                s.combo_context(),
                self.runtime.action.getAttackIndex(),
            )?,
            _ => basic_job.context("missing basic job")?
                .normal_attack(&self.runtime, self.runtime.action.getAttackIndex(), &self.skill_environment.modifier)
                .combo
                .GetAttackCancelStartFrame(self.runtime.action.getAttackIndex()),
        };
        self.skill_environment.now_ms = now_ms;
        self.skill_environment.mp_protection_start.take_if(|start| {
            now_ms.wrapping_sub(*start) >= self.usage.mp.decrease_block_limit_ms
        });
        self.skill_environment.controlling = IsMyControlObject(&self.runtime);
        self.runtime.advance_common_frame(
            now_ms,
            &mut self.usage.mp,
            &mut self.skill_environment,
        )?;
        let jump_completion = match &mut self.profession {
            Profession::Swordman(s) => {
                s.update_frame_commands(&mut self.runtime, combo, &mut self.skill_environment.modifier)?;
                false
            }
            Profession::Gunner(gun) | Profession::AtGunner(gun) => {
                if let Some(melee) = &mut gun.melee {
                    melee.frame_commands(&mut self.runtime)?;
                }
                self.gunner_actions.prepare_commands(&mut self.runtime, &self.objects)?;
                gun.owns_jump_completion()
            }
            Profession::Fighter(fighter) => {
                fighter.prepare_actions(&mut self.runtime, &self.objects)?;
                false
            }
            Profession::Priest => {
                if let Some(a) = &mut self.priest_actions.monk_awakening {
                    a.advance(&mut self.runtime, &mut self.effects, &mut self.objects,
                        self.particles.frame().local_owner && !IsAiCharacter(&self.skill_environment))?;
                }
                self.priest_actions.prepare_commands(&mut self.runtime, &mut self.skill_environment)?;
                false
            }
            Profession::Mage(_) => false,
        };
        let control = self.runtime.process_common_commands(
            held, combo, jump_completion,
            // 男女神枪手共用滑铲。摇杆向上、向下允许相同的左右偏移，仍由拔枪末帧决定是否下射。
            gunner_job.is_some(),
        )?;
        self.skill_environment.input_direction = self.runtime.resources.input_directions[0];
        self.runtime.advance_target_cursor(elapsed)?;
        self.skill_environment.facing = GetDirection(&self.runtime.resources);
        self.runtime.resources.advance_frame_sounds();
        if let Profession::Mage(mage) = &self.profession {
            mage.onProc_DashAttack(&mut self.runtime)?;
        }
        // 4EE8C9 在到达期限时清除计时显示，同时解除技能入口限制。
        if self
            .skill_environment
            .limit_control_start
            .is_some_and(|start| {
                now_ms.wrapping_sub(start) >= self.usage.item_decrease_block_limit_ms
            })
        {
            self.end_limit_control();
        }
        for effect in &mut self.effects.following {
            ProcAnimation(&mut effect.animation, now_ms)?;
        }
        self.effects.afterimages.retain(|a|a.color(now_ms).is_some());
        if self.effects.frame_afterimages.is_some() {
            let layers=self.effects.snapshot_layers();
            let frames=self.effects.frame_afterimages.as_mut().unwrap();
            frames.advance(&self.runtime,layers)?;
            if frames.finished(){self.effects.frame_afterimages=None;}
        }
        self.advance_awakening_auras(now_ms)?;
        self.effects
            .flashes
            .retain(|flash| flash.sample(now_ms).is_some());
        self.effects
            .screen_flashes
            .retain(|flash| flash.sample(now_ms).is_some());
        for a in &mut self.effects.screen_animations {
            ProcAnimation(&mut a.clock, now_ms)?;
        }
        self.effects.screen_animations.retain(|a| !IsEnd(&a.clock));
        if self
            .effects
            .mono_layer
            .as_ref()
            .is_some_and(|layer| layer.expired(now_ms))
        {
            self.effects.mono_layer = None;
        }
        self.effects.following.retain(|e| !IsEnd(&e.animation));
        if let Some(gun) = self.profession.gunner_mut() {
            self.gunner_actions.onProc_Gunner(&mut self.runtime, Some(gun), &mut self.skill_environment,
                &mut self.effects, &mut self.objects, &mut self.particles, held, map)?;
        }
        Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        crate::jobs::common::select_party_target(&mut self.runtime,&mut self.skill_environment)?;
        if matches!(self.profession, Profession::Fighter(_)) {
            self.advance_nen_attack(held, map)?;
            self.advance_nen_flower()?;
        }
        let aiming=if let Some(o)=&self.gunner_actions.ordnance {
            o.mechanic.commands.aiming(&mut self.runtime,&mut self.skill_environment,held)?
        }else{false};
        if !aiming {Casting::update(&mut self.runtime);}
        self.repeat_throw();
        if let Profession::Mage(mage) = &mut self.profession {
            mage.advance_actions(
                &mut self.runtime, self.weapon, &mut self.effects, &mut self.objects,
                &mut self.skill_environment.modifier, self.particles.quality, map,
            )?;
        }
        crate::jobs::common::advance(
            &mut self.runtime, &mut self.skill_environment, &mut self.usage, &mut self.effects,
            &mut self.objects, &mut self.particles, held,
        )?;
        // 71ABF6 的状态恢复必须在本帧的公共限时附加对象回收后、再次读取技能输入前完成。
        match &mut self.profession {
            Profession::Gunner(_) | Profession::AtGunner(_) => {
                if let Some(t) = &mut self.gunner_actions.twin {
                    t.prepare(&mut self.runtime, &mut self.effects)?;
                }
            }
            Profession::Mage(mage) => mage.buffs.advance(
                &mut self.runtime, &mut self.skill_environment, &mut self.effects,
            )?,
            _ => {}
        }
        self.advance_super_armor()?;
        match &mut self.profession {
            Profession::Fighter(fighter) => fighter.advance_lifecycle(
                &mut self.runtime, &mut self.skill_environment,
                &mut self.effects, &mut self.particles, &mut self.objects,
            )?,
            Profession::Priest => {
                self.advance_fighting_aura();
                self.advance_priest_attack()?;
                self.priest_actions.onProc_Priest(
                    &mut self.runtime, self.weapon, &mut self.skill_environment, held,
                    &mut self.effects, &mut self.objects, &mut self.particles,
                )?;
            }
            Profession::Gunner(_) | Profession::AtGunner(_) => self.gunner_actions.before_objects(
                &self.runtime, &mut self.objects, &mut self.skill_environment, held, now_ms,
                || self.particles.frame().origins.map(|v| v[0][1]),
            )?,
            _ => {}
        }
        // 66300C 使用当前效果档，自动切档不重置已经启动的对象计时器。
        self.objects.effect_grade = Some(self.particles.quality);
        if let Some(at) = self.runtime.common_skills.purify_runes_at.take() {
            self.objects.purify_runes(at)?;
        }
        self.objects.advance_with_source(now_ms, self.runtime.position(), !self.runtime.hp.dead, map,
            Some(crate::skill::SkillSource { skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier }))?;
        match &mut self.profession {
            Profession::Gunner(_) | Profession::AtGunner(_) => {
                if let Some(h) = &mut self.gunner_actions.heavy {
                    h.disjoin_stinger(&self.runtime, &mut self.objects, &mut self.particles)?;
                }
            }
            Profession::Mage(mage) => mage.after_objects(
                &self.runtime, &mut self.objects, &mut self.particles, now_ms,
            )?,
            Profession::Fighter(fighter) => fighter.aura.prepare(&mut self.runtime, &self.objects)?,
            _ => {}
        }
        self.objects.install_source_parameters(&self.runtime,&mut self.skill_environment.modifier)?;
        // 6431E0 在对象换段时只提交一次，闪屏随后在角色已有的可视区和寿命检查中推进。
        for object in &mut self.objects.instances {
            if let Some(flash) = object.pending_flash.take() {
                flashScreen(&mut self.effects, object.flash_check_view, flash);
            }
        }
        match &mut self.profession {
            Profession::Priest => {
                if let Some(x) = &mut self.priest_actions.exorcist
                    && IsMyControlObject(&self.runtime)
                    && !IsAiCharacter(&self.skill_environment)
                {
                    x.magic.objects.feedback(&mut self.objects, &mut self.effects, now_ms);
                }
            }
            Profession::Gunner(_) | Profession::AtGunner(_) => self.gunner_actions.object_feedback(
                &self.runtime, &mut self.effects, &mut self.objects, now_ms, &self.skill_environment,
            ),
            Profession::Swordman(s) => {
                s.techniques.advance_asura(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier)?;
                s.techniques.advance_ghosts(&mut self.runtime, &mut self.effects, &mut self.objects,
                    &mut self.skill_environment.modifier, &mut s.job.input_state, map)?;
            }
            _ => {}
        }
        control.process_back_step(
            &mut PlayerSkillControl {
                after_use: None,
                input: &mut self.runtime.skill_input,
                skills: &mut self.runtime.skills,
                checker: &self.runtime.checker,
                usage: &mut self.usage,
                environment: &mut self.skill_environment,
            },
            &mut self.runtime.queue,
        )?;
        let commands = crate::character::actions::CommonCommandMatches::from_checker(
            &self.runtime.checker, &self.runtime.bindings,
        );
        match &mut self.profession {
            Profession::Priest if self.priest_actions.blessings.is_some() => self.advance_blessings(commands.jump)?,
            Profession::Fighter(fighter) => fighter.prepare_attacks(
                &mut self.runtime, &mut self.skill_environment, &mut self.effects,
                &mut self.objects, map, &objects, commands,
            )?,
            _ => {}
        }
        let object_time = GetObjectTime(&self.runtime);
        self.process_chasers()?;
        let basic_attack = commands.attack;
        if let Profession::Mage(mage) = &mut self.profession {
            mage.prepare_input(
                &mut self.runtime, self.weapon, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects, map, &objects, held, commands,
            )?;
            self.skill_environment.summoner.hp = [
                self.runtime.hp.value, self.runtime.attributes.integer("[hp max]")?,
            ];
        }
        // 在职业输入借用伤害随机源前，一同取得枪手动作表、G 系列位置和本帧按键上下文。
        let gunner_input = if let Some(job) = gunner_job {
            let position = self.runtime.position();
            if let Some(a) = &mut self.gunner_actions.awakening {
                a.check_passive(&mut self.runtime, &mut self.usage, &mut self.skill_environment)?;
            }
            Some((job, position, self.gunner_actions.skill_input_context(&self.runtime, &self.objects)))
        } else {
            None
        };
        let baekho = self.priest_actions.exorcist.as_ref().map(|_| self.baekho_placement());
        let mut overstrain = crate::jobs::fighter::brawler::Overstrain::default();
        {
            let mut after_use = overstrain.after_use(&mut self.runtime.damage);
            let mut input = PlayerSkillControl {
                after_use: if basic_job == Some(BasicJob::Fighter) {Some(&mut after_use)} else {None},
                input: &mut self.runtime.skill_input,
                skills: &mut self.runtime.skills,
                checker: &self.runtime.checker,
                usage: &mut self.usage,
                environment: &mut self.skill_environment,
            };
            crate::jobs::common::process(&control, &mut input, &mut self.runtime.queue, &mut self.runtime.common_skills)?;
            // 鬼剑士和枪手自行处理完整按键表，其他职业未提交动作才交给共用起手动作。
            let use_basic = match &mut self.profession {
                Profession::Swordman(s) => {
                    s.process(
                        &control, &mut input, &mut self.runtime.queue, held, &mut self.runtime.resources,
                        &mut self.effects, basic_attack, self.runtime.hp.value,
                        self.runtime.regeneration_scene.hp_scale, self.runtime.attributes.integer("[hp max]")?,
                        &self.runtime.common_skills,
                    )?;
                    false
                }
                Profession::Gunner(g) | Profession::AtGunner(g) => {
                    let (job, position, context) = gunner_input.context("missing gunner input")?;
                    self.gunner_actions.process(
                        job, &control, &mut input, &mut self.runtime.queue, Some(g),
                        &mut self.runtime.resources, &self.runtime.skill_effects, &mut self.objects,
                        crate::jobs::gunner::InputFrame {
                            held, commands, elapsed: object_time, position,
                            rate: self.runtime.movement.animation_rate, network: self.runtime.network_identity,
                            now_ms, common: &self.runtime.common_skills, context,
                        },
                    )?;
                    false
                }
                Profession::Priest => !self.priest_actions.process(
                    &control, &mut input, &mut self.runtime.queue,
                    crate::jobs::priest::InputFrame {
                        hp: self.runtime.hp.value, hp_scale: self.runtime.regeneration_scene.hp_scale,
                        baekho, world: &self.objects, common: &self.runtime.common_skills,
                        commands, now_ms, resources: &self.runtime.resources,
                        clock: self.runtime.regeneration_clock, basic_attack,
                    },
                )?,
                Profession::Mage(mage) => !mage.process(
                    &control, &mut input, &mut self.runtime.queue, held,
                    &self.runtime.resources, commands, object_time,
                    self.runtime.common_skills.active(crate::jobs::mage::buffs::SHIELD),
                    self.runtime.common_skills.active(crate::jobs::mage::buffs::FOLLOW),
                )?,
                Profession::Fighter(fighter) => !fighter.process(
                    &control, &mut input, &mut self.runtime.queue, held, &self.runtime.resources, commands,
                )?,
            };
            if use_basic && let Some(job) = basic_job {
                job.process(&control, &mut input, &mut self.runtime.queue, basic_attack)?;
            }
        }
        // 职业检查器先交还伤害随机源。76A04B 在同帧 05 之前传递按键样本，禁止滞后到下一段出拳。
        match &mut self.profession {
            Profession::Swordman(s) => s.onProc_Swordman(
                &mut self.runtime, &mut self.effects, &mut self.objects,
                &mut self.skill_environment.modifier, self.particles.quality, map, &objects,
            )?,
            Profession::Priest => {
                if let Some(s) = &mut self.priest_actions.monk {
                    s.sample(&mut self.runtime, &mut self.skill_environment.modifier)?;
                }
                if let Some(a) = &mut self.priest_actions.monk_awakening {
                    a.success(&self.runtime, &mut self.effects)?;
                }
            }
            Profession::Gunner(gun) | Profession::AtGunner(gun) => {
                if let Some(t) = &mut self.gunner_actions.tactical {
                    t.advance(&mut self.runtime, &mut self.skill_environment, &mut self.objects,
                        &mut self.effects, held, map, elapsed, self.particles.quality)?;
                }
                if let Some(rapid) = &mut self.gunner_actions.ranger_rapid {
                    rapid.flush_walk(&self.runtime, gun, &mut self.skill_environment.modifier);
                }
            }
            Profession::Fighter(_) => {
                overstrain.finish(&mut self.runtime, &mut self.usage, &mut self.skill_environment)?;
            }
            Profession::Mage(mage) => mage.onProc_Mage(&mut self.runtime, &mut self.skill_environment)?,
        }
        for effect in &mut self.effects.animations {
            effect.advance_attached(now_ms, |tag| self.runtime.resources.play(tag))?;
        }
        self.launch_phase
            .update(&mut self.runtime, &mut self.effects, self.weapon)?;
        match &mut self.profession {
            Profession::Gunner(gun) | Profession::AtGunner(gun) => {
                if let Some(melee) = &mut gun.melee {
                    melee.advance(
                        &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier, map, &objects,
                    )?;
                }
            }
            Profession::Fighter(fighter) => fighter.onProc_Fighter(
                &mut self.runtime, &mut self.skill_environment, &mut self.usage.mp,
                &mut self.effects, &mut self.objects, map, &objects,
            )?,
            _ => {}
        }
        let state = GetState(&self.runtime.action);
        if (basic_job.is_some_and(|job| state == job.launch().state)
                && !self.gunner_actions.heavy.as_ref().is_some_and(|h| h.confirmed())
            || self.melee_end(state) == Some(MeleeEnd::Standing))
            && GetCurrentAnimation(&self.runtime.resources.motions).is_some_and(|(_, body)| IsEnd(body))
        {
            let controlling = IsMyControlObject(&self.runtime);
            AddSetStatePacketActiveObject(
                &mut self.runtime.queue, CharacterState::Standing, Vec::new(), 0, controlling,
            );
        }
        if let Profession::Swordman(s) = &mut self.profession {
            s.advance_attack(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier)?;
        }
        // 原绘制检查会在动作切换后选择时间零处的帧，不能让新 Move/Jump 主体空一帧。
        CurrentAnimationProc(&mut self.runtime.resources.motions, now_ms)?;
        self.objects.follow_owner_body(&self.runtime)?;
        Ok(())
    }
}
