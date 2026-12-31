//! 职业初装、属性与武器资源的装配顺序。
use super::*;
use crate::jobs::constants::common as skill_id;

impl PlayerCharacter {
    /// 用全职业共用属性所有者读取 CHR 初始段；等级成长和装备追加不在此入口套算。
    pub fn load_initial(
        archive: &Archive,
        position: [f32; 3],
        weapon_kind: usize,
        now_ms: i32,
    ) -> Result<Self> {
        Self::load_level(archive, position, weapon_kind, now_ms, 1, 0)
    }

    /// 706660 在装备实例改变时更新射击表，和动作、技能的武器子类切换相互独立。
    pub fn install_weapon_data(&mut self, values: &[i32]) {
        if let Some(gunner) = self.profession.gunner_mut() {
            gunner.install_equipment(values);
        }
    }

    /// 70633D 将这些动作交给主动画的 ADE670 有序插入，不重复画成角色前景。
    pub fn equipment_animation_slots(&self) -> std::ops::Range<usize> {
        self.gunner_actions.heavy.as_ref().map_or(0..0, |h|h.equipment_slots())
    }

    /// 查询职业射击表，非枪手没有该表。
    pub fn gun_parameters(&self) -> Option<&[i32; 10]> {
        self.profession.gunner().map(|g| g.columns())
    }

    /// 70ABB4 反击本体命中时才查技能，普通弹体沿用创建时的快照。
    pub(crate) fn sudden_death_contact(&mut self, index:Option<usize>, target:[u16;2], position:[i32;3],
        hp:i32, human:bool, seed:u32, contact:crate::collision::CollisionBox) -> Result<bool> {
        // 6795E0 读弹体快照或反击射击的被动数据，与主动觉醒的动作实例无关。
        let Profession::Gunner(gunner) = &self.profession else { return Ok(false) };
        let counter = gunner.counter_effect(&self.runtime, &self.skill_environment);
        crate::jobs::gunner::ranger_awakening::sudden_death_contact(&mut self.objects,index,&mut self.runtime,
            &mut self.skill_environment.modifier,counter,target,position,hp,human,seed,contact)
    }

    /// 以真实等级和转职属性构建活动角色；初次 HP/MP 与后续重算各自遵守原生命周期。
    pub fn load_level(
        archive: &Archive,
        position: [f32; 3],
        weapon_kind: usize,
        now_ms: i32,
        level: i8,
        grow_type: u8,
    ) -> Result<Self> {
        Self::load_job(archive, crate::jobs::constants::job::SWORDMAN as u8, position, weapon_kind, now_ms, level, grow_type)
    }

    /// 同一次武器子类选择同时更新声音、命中资料、技能消耗和冷却倍率。
    pub(super) fn install_weapon_tables(
        runtime: &mut CharacterRuntime,
        document: &Document,
        weapon_kind: usize,
    ) -> Result<[f32; 4]> {
        runtime.resources.weapon_wav = document
            .weapon_wav
            .get(weapon_kind)
            .context("weapon sound table missing")?
            .iter()
            .map(|value| match value {
                dnf_pvf::character::TextValue::Literal { text } => Ok(text.clone()),
                _ => anyhow::bail!("unresolved character weapon sound"),
            })
            .collect::<Result<_>>()?;
        runtime.resources.character_hit_info = Some(
            crate::combat::hit_reaction::CharacterHitInfo::from_declaration(
                document
                    .weapon_hit_info
                    .as_ref()
                    .and_then(|values| values.get(weapon_kind))
                    .context("weapon hit information missing")?,
            )?,
        );
        let weapon_multipliers = document
            .weapon_skill_info
            .as_ref()
            .context("weapon skill table missing")?
            .get(weapon_kind)
            .context("weapon type outside CHR table")?
            .parameters
            .map(|value| value as f32);
        Ok(weapon_multipliers)
    }

    /// 角色列表、正式会话、动作和打击验证统一按职业编号装载。
    pub fn load_job(
        archive: &Archive,
        id: u8,
        position: [f32; 3],
        weapon_kind: usize,
        now_ms: i32,
        level: i8,
        grow_type: u8,
    ) -> Result<Self> {
        Self::load_job_in_mode(archive, id, position, weapon_kind, now_ms, level, grow_type, 3)
    }

    /// 依 91E7F4 的模式段选择同时准备初始技能、快捷栏和指令，后续补装沿用同一场景。
    pub fn load_job_in_mode(
        archive: &Archive, id: u8, position: [f32; 3], weapon_kind: usize,
        now_ms: i32, level: i8, grow_type: u8, mode: i32,
    ) -> Result<Self> {
        let scene = usize::try_from(mode)?;
        let weapon = WeaponSubType::from_native(id, weapon_kind.try_into()?)
            .context("invalid weapon sub type for job")?;
        let (path, document) = Document::for_job(archive, id)?;
        let skill_list = SkillDocuments::list_path(archive, id)?;
        // 装载期先确定 CHR 起手动作，完整主体在动作和附层安装后一次交给角色。
        let basic = match weapon {
            WeaponSubType::Swordman(_) => None,
            WeaponSubType::Fighter(_) => Some(BasicJob::Fighter),
            WeaponSubType::Gunner(_) if i32::from(id) == crate::jobs::constants::job::AT_GUNNER => Some(BasicJob::AtGunner),
            WeaponSubType::Gunner(_) => Some(BasicJob::Gunner),
            WeaponSubType::Mage(_) => Some(BasicJob::Mage),
            WeaponSubType::Priest(_) => Some(BasicJob::Priest),
        };
        let table = match basic {
            Some(job) => job.table(),
            None => crate::jobs::swordman::CNSwordman::action_table(),
        };
        let initial = document
            .initial
            .as_ref()
            .context("character initial values missing")?;
        let base_attributes = crate::character::attributes::CharacterAttributes::from_level(
            &document, level, grow_type,
        )?;
        let value = |tag: &str| base_attributes.integer(tag);
        let jump_speed = document
            .jump_speed
            .context("character jump speed missing")?;
        let attributes = RuntimeAttributes {
            // 构造和公共属性重算共用原最终速度 getter，不能在进入首个动作前装入零/负速度。
            movement_speed: base_attributes.action_speed("[move speed]")?,
            attack_speed: base_attributes.action_speed("[attack speed]")?,
            jump_attack_speed: base_attributes.attack_speed_without_weapon()?,
            cast_speed: base_attributes.action_speed("[cast speed]")?,
            jump_speed,
            jump_power: value("[jump power]")?,
            weight: value("[weight]")?,
            // 原 4BDB60 激活普通无高度约束对象时写入 -1500，再由 4C9260 消费属性倍率。
            gravity: GravityParameters {
                base_gravity: crate::physics::BASE_GRAVITY,
                actor_adjustment: 0,
                map_adjustment: Some(0),
                jump_speed,
                jump_speed_multiplier: 1.,
            },
            axis_modifiers: [1.; 2],
        };
        let definition = RuntimeDefinition {
            // 等级和转职由角色资料提供，公共执行器按同一份资料装载自身属性。
            level,
            grow_type,
            // 原 7840EF..78422F 分别将五个保护整数写成 2、2、2、3、4。
            damage_frames: crate::character::damage::DamageFrames {
                airborne_hold: 2,
                airborne_end: 2,
                landing_start: 2,
                landing_end: 3,
                recovery_start: 4,
            },
            character_path: &path,
            attributes,
            jump_frames: table.jump,
            // 所属职业初始化的普通攻击位移与冲刺减速帧。
            character_action: CharacterActionState {
                // 4E563B 公共构造写入 +2D90=1，735DA3 的 CNMage 构造再清零。
                running_loop_enabled: basic != Some(BasicJob::Mage),
                attack_release_motion: table.release,
                attack_forward_motion: table.forward,
                temporary_skill_levels: Vec::new(),
            },
            dash_attack_deceleration_frame: table.dash,
            footprint: document.width,
            // 7A7830 → 4E5380 的角色初始化 +B4=111；211 属于另一种对象，不能套用。
            object_flags: 0x111,
        };
        let mut runtime = CharacterRuntime::load(archive, definition, position, now_ms)?;
        crate::jobs::common::load(archive, &mut runtime)?;
        // 所属职业构造器安装角色死亡声音，不由公共角色层按职业猜测名称。
        runtime.resources.death_sound = table.death.to_owned();
        runtime.action.attack_sound = table.sounds.attack.into();
        runtime.resources.sounds = table.sounds;
        let weapon_multipliers = Self::install_weapon_tables(&mut runtime, &document, weapon_kind)?;
        runtime.refresh_base_attributes()?;
        let launch_attack = match basic {
            None => Swordman::load_attack(&mut runtime, archive)?,
            Some(j) => j.load(&mut runtime, archive)?,
        };
        let key_indexes =
            dnf_pvf::skill::command_key_indexes(&archive.read("skill/rdarkeyindex.dat")?)?;
        let learned: BTreeMap<_, _> = initial
            .skills
            .as_ref()
            .context("initial skills missing")?
            .iter()
            .map(|skill| (skill.skill, skill.level))
            .collect();
        runtime.resources.statuses.mode = mode;
        let mut maximums = BTreeMap::new();
        for (index, path) in numbered_paths(&archive.read(&skill_list)?)? {
            let index = i32::try_from(index)?;
            // 初始职业只实例化已学习技能及公共允许表实际访问的技能，未学习声明由详情通知按需装载。
            if basic.is_some()
                && !learned.contains_key(&index)
                // 679B05 受援后的普通射击向当前枪手查询爆炎弹 S2。沿用零级实例以保留模式和技能等级上限。
                && !(basic.is_some_and(BasicJob::gunner) && index == crate::jobs::constants::gunner::FLAME_BULLET)
                // 5BDE50 未掌握重甲或板甲也要读 SKL 的惩罚列，仍保留学习等级零。
                && !matches!(index, skill_id::BACK_STEP | skill_id::CANCEL_BACK_STEP
                    | skill_id::ARMOR_MASTERY_HEAVY | skill_id::ARMOR_MASTERY_PLATE
                    | skill_id::JUMP_POWER_UP | skill_id::MAGICAL_ATTACK_UP
                    | skill_id::SUPER_ARMOR_ON_CAST | skill_id::QUICK_STANDING)
            {
                continue;
            }
            let source = SkillDocuments::read(archive, &path)?;
            let data = SkillDataTables::from_document(&source, usize::from(id), scene)?;
            maximums.insert(index, data.maximum_level);
            let mut skill = CNRDSkill::new(index, data);
            skill.set_learned_level(learned.get(&index).copied().unwrap_or(0));
            if skill.level > 0 {
                skill.command_bindings = crate::global::input::ApplySkillCommand(
                    &source,
                    scene,
                    &key_indexes,
                    &mut runtime.checker,
                )?;
            }
            runtime.skills.skills.insert(index, skill);
        }
        // 未进入网络会话的角色按原声明分配。正式入场由通知 19 覆盖，包括玩家保存的空槽。
        runtime.skill_input.install_initial(
            &runtime.skills,
            initial.skills.as_deref().unwrap_or_default().iter()
                .filter(|entry| entry.level > 0)
                .map(|entry| entry.skill),
        )?;
        let maximum_mp = value("[mp max]")?;
        let modifier = SkillModifierChain {
            job: id.into(),
            mode,
            slots: std::array::from_fn(|_| SkillModifierSlot::default()),
            ai: None,
        };
        let skill_environment = PlayerSkillEnvironment {
            summon_counts: Default::default(),
            summoner: Default::default(),
            now_ms,
            actor_elapsed_ms: 0,
            limit_control_start: None,
            mp_protection_start: None,
            network_identity: None,
            maximum_mp,
            job: id.into(),
            controlling: true,
            dead: false,
            input_direction: crate::character::movement::MovementDirection::Stopped,
            facing: crate::character::movement::MovementDirection::Right,
            bindings: CharacterInputBindings::fixed(),
            modifier,
            weapon_multipliers,
            cancel_mp: None,
            skill_mp_multiplier: 1.,
            cool_time_multiplier: 1.,
            skill_maximum_levels: maximums,
            consumed_mp: 0,
            inventory: Default::default(),
            failure_motion: Default::default(),
            tower_cube: false,
            tower_consumables_only:None,
            channel_seed: now_ms as u32,
            outputs: Vec::new(),
        };
        let mut effects = Vec::new();
        let paths = basic.map_or(Swordman::ATTACK_EFFECTS, |job| job.launch().effects);
        // 先装起手和近战附层。格斗家随后追加近战层，枪手的职业附层不在近战范围内。
        let mut load_layers = |melee: &[&str], gunner: Option<&crate::jobs::gunner::Melee>| -> Result<()> {
            effects.reserve(paths.len() + melee.len());
            for &path in paths {
                effects.push(EffectAnimation::load(archive, path.to_owned(), 1, now_ms)?);
            }
            for (index, &path) in melee.iter().enumerate() {
                let layer = gunner.map_or(1, |m| m.layer(index));
                effects.push(EffectAnimation::load(archive, path.to_owned(), layer, now_ms)?);
            }
            Ok(())
        };
        let mut smasher = None;
        let mut gunner_actions = crate::jobs::gunner::Actions::default();
        let female_gunner = basic == Some(BasicJob::AtGunner);
        let mut gunner_melee_end = None;
        let profession = match weapon {
            WeaponSubType::Swordman(kind) => {
                let mut swordman = Box::new(Swordman::new(kind));
                load_layers(swordman.load_melee(archive, &mut runtime)?, None)?;
                Profession::Swordman(swordman)
            }
            WeaponSubType::Fighter(_) => {
                use crate::jobs::fighter::Fighter;
                load_layers(Fighter::MELEE_EFFECTS, None)?;
                Profession::Fighter(Box::new(Fighter::load(archive, &mut runtime, &mut effects, paths.len())?))
            }
            WeaponSubType::Mage(_) => {
                let mage = crate::jobs::mage::native::Mage::new(archive, &mut runtime)?;
                load_layers(crate::jobs::mage::missile::EFFECTS, None)?;
                Profession::Mage(Box::new(mage))
            }
            WeaponSubType::Priest(_) => {
                smasher = Some(crate::jobs::priest::smasher::Smasher::load(archive, &mut runtime)?);
                load_layers(crate::jobs::priest::smasher::EFFECTS, None)?;
                Profession::Priest
            }
            WeaponSubType::Gunner(gun) => {
                use crate::jobs::gunner::Melee;
                let melee = Melee::load(archive, &mut runtime, female_gunner)?;
                load_layers(Melee::paths(female_gunner), Some(&melee))?;
                gunner_melee_end = Some(effects.len());
                gunner_actions = crate::jobs::gunner::Actions::load(archive, &mut runtime, &mut effects, female_gunner)?;
                let job = if female_gunner { BasicJob::AtGunner } else { BasicJob::Gunner };
                let mut gunner = Box::new(Gunner::load(archive, job, gun)?);
                gunner.melee = Some(melee);
                if female_gunner { Profession::AtGunner(gunner) } else { Profession::Gunner(gunner) }
            }
        };
        let melee_end = gunner_melee_end.unwrap_or(effects.len());
        let mut actor = Self {
            gunner_actions,
            held_impact: None,
            session_maxima: None,
            equipment_skills: Default::default(),
            skill_table: None,
            avatar_effect: Default::default(),
            priest_actions: crate::jobs::priest::Actions { smasher, ..Default::default() },
            awakening_recipient: None,
            objects: Default::default(),
            particles: Default::default(),
            launch_phase: LaunchPhase::Complete,
            camera_return:None,
            profession,
            skill_list,
            runtime,
            fire_bomb: None,
            cube_events: Default::default(),
            usage: SkillUseState {
                mp: MpState::initialized(maximum_mp),
                pause_kind: PauseKind::None,
                use_counts: BTreeMap::new(),
                has_inventory: true,
                item_decrease_block_limit_ms: 0,
                skill_hooks_active: false,
                counted_skill_uses: 0,
                skill_use_mark: 0,
                skill_use_followup_count: 0,
            },
            skill_environment,
            effects: PlayerEffects {
                priest_evil: None,
                camera_zoom:None,
                skill_cutscenes: Vec::new(),
                status_layers: vec![],
                following: vec![],
                stationary: vec![],
                flying: vec![],
                flying_objects: vec![],
                afterimages: vec![],
                shadow_boxers: Vec::new(),
                frame_afterimages: None,
                tails: vec![],
                flashes: vec![],
                screen_flashes: vec![],
                screen_animations: vec![],
                mono_layer: None,
                bursts: vec![],
                recovery: vec![],
                equipment_alpha: None,
                camouflaged: false,
                repeated: Vec::new(),
                body_overlay: None,
                body_pass: None,
                motion_color: None,
                action_color: None,
                melee_end,
                animations: effects,
                state_layers: Vec::new(),
                gunner_layers: None,
                launcher_buff: None,
                ranger_layers: None,
                persistent_slots: Default::default(),
                melee_start: paths.len(),
                body: Default::default(),
            },
            launch_attack,
            weapon,
        };
        if let WeaponSubType::Gunner(kind) = weapon {
            actor.runtime.resources.gunner_weapon = Some(kind);
            crate::jobs::gunner::ranger::load(archive,&actor.runtime,&mut actor.effects,female_gunner)?;
            crate::jobs::gunner::ammo::load(archive, &mut actor.runtime, &mut actor.effects, female_gunner)?;
        }
        if matches!(actor.profession, Profession::Priest) {
            actor.priest_actions.physical = Some(Box::new(crate::jobs::priest::physical::Physical::load(
                archive, &mut actor.runtime, &mut actor.effects)?));
        }
        actor.profession.refresh(&mut actor.runtime)?;
        Ok(actor)
    }
}
