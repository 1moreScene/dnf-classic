//! 按输入、动作、物件和粒子的既有顺序推进角色时钟。
use super::*;

impl PlayerCharacter {
    /// 4CAA67..4CAB10 → 4BAC8E，普通地面两次着地分别选 11/12 号公共粒子。
    pub fn advance_particles(&mut self, archive: &Archive) -> Result<()> {
        self.particles.bind_random(&self.runtime.damage);
        if self.fighter.is_some(){
            for o in &mut self.objects.instances {
                if !o.dead {o.render_grappler_layers(self.particles.quality as usize)?;}
            }
        }
        if let Some(mage)=&mut self.mage {
            mage.buffs.emit(&self.runtime,&mut self.particles)?;
            mage.teana.emit(&self.runtime,&mut self.particles)?;
        }
        if let Some(mage)=&mut self.mage {mage.broom.emit(&self.runtime,&mut self.particles)?;}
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
        let combo = match &self.profession {
            Profession::Swordman(s) => s.job.combo_accept_frame(
                s.combo_context(),
                self.runtime.action.getAttackIndex(),
            )?,
            Profession::Basic(j) => j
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
        if let Profession::Swordman(s) = &mut self.profession {
            s.update_frame_commands(&mut self.runtime, combo, &mut self.skill_environment.modifier)?;
        }
        if let Some(melee) = self.gunner.as_mut().and_then(|g| g.melee.as_mut()) {
            melee.frame_commands(&mut self.runtime)?;
        }
        if let Some(fighter) = &mut self.fighter {
            fighter.prepare_actions(&mut self.runtime, &self.objects)?;
        }
        if let Some(a) = &mut self.priest_actions.monk_awakening {
            a.advance(&mut self.runtime, &mut self.effects, &mut self.objects,
                self.particles.frame().local_owner && !IsAiCharacter(&self.skill_environment))?;
        }
        self.gunner_actions.prepare_commands(&mut self.runtime, &self.objects)?;
        if let Some(a) = &self.priest_actions.monk_awakening {
            a.prepare(&mut self.runtime, &mut self.skill_environment)?;
        }
        if let Some(physical) = &mut self.priest_actions.physical {
            physical.prepare(&mut self.runtime)?;
        }
        let control = self.runtime.process_common_commands(
            held,
            combo,
            self.gunner
                .as_ref()
                .is_some_and(|g| g.owns_jump_completion()),
            // 男女神枪手共用滑铲。摇杆向上、向下允许相同的左右偏移，仍由拔枪末帧决定是否下射。
            self.gunner.is_some(),
        )?;
        self.skill_environment.input_direction = self.runtime.resources.input_directions[0];
        self.runtime.advance_target_cursor(elapsed)?;
        self.skill_environment.facing = GetDirection(&self.runtime.resources);
        self.runtime.resources.advance_frame_sounds();
        if let Some(mage) = &self.mage {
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
        if matches!(self.profession, Profession::Basic(job) if job.gunner()) {
            self.gunner_actions.onProc_Gunner(&mut self.runtime, &mut self.gunner, &mut self.skill_environment,
                &mut self.effects, &mut self.objects, &mut self.particles, held, map)?;
        }
        Casting::update_gauge(&mut self.runtime, &mut self.effects.following)?;
        crate::jobs::common::select_party_target(&mut self.runtime,&mut self.skill_environment)?;
        if self.fighter.is_some() {
            self.advance_nen_attack(held, map)?;
            self.advance_nen_flower()?;
        }
        let aiming=if let Some(o)=&self.gunner_actions.ordnance {
            o.mechanic.commands.aiming(&mut self.runtime,&mut self.skill_environment,held)?
        }else{false};
        if !aiming {Casting::update(&mut self.runtime);}
        self.repeat_throw();
        if let Some(mage)=&mut self.mage {
            mage.awakening.quality=self.particles.quality;
            mage.advance(&mut self.runtime,self.weapon,&mut self.effects,&mut self.objects,&mut self.skill_environment.modifier)?;
            if let Some(map)=map {mage.battle.check_exit(&self.runtime,map);}
        }
        crate::jobs::common::advance(
            &mut self.runtime, &mut self.skill_environment, &mut self.usage, &mut self.effects,
            &mut self.objects, &mut self.particles, held,
        )?;
        // 71ABF6 的状态恢复必须在本帧的公共限时附加对象回收后、再次读取技能输入前完成。
        if let Some(t) = &mut self.gunner_actions.twin { t.prepare(&mut self.runtime, &mut self.effects)?; }
        if let Some(mage)=&mut self.mage {mage.buffs.advance(&mut self.runtime,&mut self.skill_environment,&mut self.effects)?;}
        self.advance_super_armor()?;
        self.advance_fighting_aura();
        self.advance_priest_attack()?;
        if let Some(fighter) = &mut self.fighter {
            fighter.advance_lifecycle(&mut self.runtime, &mut self.skill_environment,
                &mut self.effects, &mut self.particles, &mut self.objects)?;
        }
        self.priest_actions.onProc_Priest(
            &mut self.runtime, self.weapon, &mut self.skill_environment, held,
            &mut self.effects, &mut self.objects, &mut self.particles,
        )?;
        self.gunner_actions.before_objects(
            &self.runtime, &mut self.objects, &mut self.skill_environment, held, now_ms,
            || self.particles.frame().origins.map(|v| v[0][1]),
        )?;
        // 66300C 使用当前效果档，自动切档不重置已经启动的对象计时器。
        self.objects.effect_grade = Some(self.particles.quality);
        if let Some(at) = self.runtime.common_skills.purify_runes_at.take() {
            self.objects.purify_runes(at)?;
        }
        self.objects.advance_with_source(now_ms, self.runtime.position(), !self.runtime.hp.dead, map,
            Some(crate::skill::SkillSource { skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier }))?;
        if let Some(h) = &mut self.gunner_actions.heavy {
            h.disjoin_stinger(&self.runtime, &mut self.objects, &mut self.particles)?;
        }
        if let Some(mage) = &self.mage {
            mage.devices.advance_graphics(&mut self.objects, &mut self.particles, now_ms)?;
        }
        if let Some(fighter) = &mut self.fighter { fighter.aura.prepare(&mut self.runtime, &self.objects)?; }
        if let Some(mage) = &self.mage {
            mage.missile.initialize_aim(&self.runtime, &mut self.objects, now_ms)?;
        }
        self.objects.install_source_parameters(&self.runtime,&mut self.skill_environment.modifier)?;
        // 6431E0 在对象换段时只提交一次，闪屏随后在角色已有的可视区和寿命检查中推进。
        for object in &mut self.objects.instances {
            if let Some(flash) = object.pending_flash.take() {
                flashScreen(&mut self.effects, object.flash_check_view, flash);
            }
        }
        if let Some(x) = &mut self.priest_actions.exorcist
            && IsMyControlObject(&self.runtime)
            && !IsAiCharacter(&self.skill_environment)
        {
            x.magic
                .objects
                .feedback(&mut self.objects, &mut self.effects, now_ms);
        }
        self.gunner_actions.object_feedback(
            &self.runtime, &mut self.effects, &mut self.objects, now_ms, &self.skill_environment,
        );
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.advance_asura(&mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier)?;
            s.techniques.advance_ghosts(&mut self.runtime, &mut self.effects, &mut self.objects,
                &mut self.skill_environment.modifier, &mut s.job.input_state, map)?;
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
        let mage_commands=crate::character::actions::CommonCommandMatches::from_checker(&self.runtime.checker,&self.runtime.bindings);
        if self.priest_actions.blessings.is_some() { self.advance_blessings(mage_commands.jump)?; }
        if let Some(fighter) = &mut self.fighter {
            fighter.prepare_attacks(&mut self.runtime, &mut self.skill_environment, &mut self.effects,
                &mut self.objects, map, &objects, mage_commands)?;
        }
        let gseries_position = self.runtime.position();
        let mage_elapsed = GetObjectTime(&self.runtime);
        if self.mage.is_some() {
            self.process_chasers()?;
        }
        let basic_attack = mage_commands.attack;
        if let Some(mage) = &mut self.mage {
            mage.prepare_input(
                &mut self.runtime, self.weapon, &mut self.skill_environment.modifier,
                &mut self.effects, &mut self.objects, map, &objects, held, mage_commands,
            )?;
        }
        if let Some(a) = &mut self.gunner_actions.awakening {
            a.check_passive(&mut self.runtime, &mut self.usage, &mut self.skill_environment)?;
        }
        let baekho = self.priest_actions.exorcist.as_ref().map(|_| self.baekho_placement());
        let gunner_context = self.gunner_actions.skill_input_context(&self.runtime, &self.objects);
        let mut overstrain = None;
        let mut after_use = |skills: &crate::skill::SkillCollection, id, env: &mut PlayerSkillEnvironment| {
            overstrain = crate::jobs::fighter::brawler::overstrain(skills,id,env,&mut self.runtime.damage);
            overstrain.is_none()
        };
        if self.mage.is_some() {
            self.skill_environment.summoner.hp = [self.runtime.hp.value,self.runtime.attributes.integer("[hp max]")?];
        }
        let mut input = PlayerSkillControl {
            after_use: if self.fighter.is_some() {Some(&mut after_use)} else {None},
            input: &mut self.runtime.skill_input,
            skills: &mut self.runtime.skills,
            checker: &self.runtime.checker,
            usage: &mut self.usage,
            environment: &mut self.skill_environment,
        };
        crate::jobs::common::process(&control, &mut input, &mut self.runtime.queue, &mut self.runtime.common_skills)?;
        match &mut self.profession {
            Profession::Swordman(s) => {
                s.process(
                    &control, &mut input, &mut self.runtime.queue, held, &mut self.runtime.resources,
                    &mut self.effects, basic_attack, self.runtime.hp.value,
                    self.runtime.regeneration_scene.hp_scale, self.runtime.attributes.integer("[hp max]")?,
                    &self.runtime.common_skills,
                )?;
                s.onProc_Swordman(&mut self.runtime, &mut self.effects, &mut self.objects,
                    &mut self.skill_environment.modifier, self.particles.quality, map, &objects)?;
            }
            Profession::Basic(j) if j.gunner() => {
                self.gunner_actions.process(
                    *j, &control, &mut input, &mut self.runtime.queue, &mut self.gunner,
                    &mut self.runtime.resources, &self.runtime.skill_effects, &mut self.objects,
                    crate::jobs::gunner::InputFrame {
                        held, commands: mage_commands, elapsed: mage_elapsed, position: gseries_position,
                        rate: self.runtime.movement.animation_rate, network: self.runtime.network_identity,
                        now_ms, common: &self.runtime.common_skills, context: gunner_context,
                    },
                )?;
            }
            Profession::Basic(j) => {
                let requested = matches!(j, BasicJob::Priest) && self.priest_actions.process(
                    &control, &mut input, &mut self.runtime.queue,
                    crate::jobs::priest::InputFrame {
                        hp: self.runtime.hp.value, hp_scale: self.runtime.regeneration_scene.hp_scale,
                        baekho, world: &self.objects, common: &self.runtime.common_skills,
                        commands: mage_commands, now_ms, resources: &self.runtime.resources,
                        clock: self.runtime.regeneration_clock, basic_attack,
                    },
                )?;
                let requested=if let Some(mage)=&mut self.mage {
                    requested || mage.process(&control,&mut input,&mut self.runtime.queue,held,&self.runtime.resources,mage_commands,mage_elapsed,self.runtime.common_skills.active(37),self.runtime.common_skills.active(30))?
                } else {requested};
                let requested = requested || if let Some(fighter) = &mut self.fighter {
                    fighter.process(&control, &mut input, &mut self.runtime.queue, held,
                        &self.runtime.resources, mage_commands)?
                } else {false};
                if !requested {
                    j.process(&control, &mut input, &mut self.runtime.queue, basic_attack)?;
                }
            }
        }
        // 76A04B 传递本帧按键样本，先于同帧的 05 提交，禁止滞后到下一段出拳。
        if let Some(s)=&mut self.priest_actions.monk {s.sample(&mut self.runtime,&mut self.skill_environment.modifier)?;}
        if let Some(t)=self.gunner_actions.tactical.as_mut(){
            t.advance(&mut self.runtime, &mut self.skill_environment, &mut self.objects,
                &mut self.effects, held, map, elapsed, self.particles.quality)?;
        }
        if let Some(a) = &mut self.priest_actions.monk_awakening {
            a.success(&self.runtime, &mut self.effects)?;
        }
        if let Some(level) = overstrain {
            crate::jobs::fighter::brawler::stun(&mut self.runtime, &mut self.usage, &mut self.skill_environment, level)?;
        }
        if let (Some(rapid),Some(gun))=(&mut self.gunner_actions.ranger_rapid,&self.gunner){
            rapid.flush_walk(&self.runtime,gun,&mut self.skill_environment.modifier);
        }
        if let Some(mage) = &mut self.mage {
            mage.onProc_Mage(&mut self.runtime, &mut self.skill_environment)?;
        }
        for effect in &mut self.effects.animations {
            effect.advance_attached(now_ms, |tag| self.runtime.resources.play(tag))?;
        }
        self.launch_phase
            .update(&mut self.runtime, &mut self.effects, self.weapon)?;
        if let Some(melee) = self.gunner.as_mut().and_then(|g| g.melee.as_mut()) {
            melee.advance(
                &mut self.runtime, &mut self.effects, &mut self.skill_environment.modifier,
                map, &objects,
            )?;
        }
        if let Some(fighter) = &mut self.fighter {
            fighter.onProc_Fighter(&mut self.runtime, &mut self.skill_environment, &mut self.usage.mp,
                &mut self.effects, &mut self.objects, map, &objects)?;
        }
        let state = GetState(&self.runtime.action);
        if (matches!(self.profession,Profession::Basic(job) if state==job.launch().state)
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
