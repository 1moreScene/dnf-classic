//! 学习、穿戴和场景切表共用的技能安装顺序。
use super::*;

impl PlayerCharacter {
    /// 495D44…495D92 逐个登记入场角色。场景 3 保留普通技能段，562690 和 44ABC0 读取同一行。
    pub fn install_dungeon_revision(
        &mut self, table: &dnf_pvf::town::dungeon::RevisionTable,
    ) -> Result<()> {
        let rates = std::sync::Arc::new(dnf_pvf::parameter::PvpEqualization::for_revision(table)?);
        let level = i32::from(self.runtime.level);
        let row = rates.row(level);
        self.runtime.attributes.register_dungeon_revision(row)?;
        self.runtime.regeneration_scene.hp_scale = f64::from(row[2]);
        // 587E7E、587EA7 只取主人第 2 列，未叠加战场的从属倍率。
        self.objects.owner_hp_scaling = Some((row[2], 1.));
        for skill in self.runtime.skills.skills.values_mut() {
            skill.register_pvp(level, &rates);
        }
        self.skill_table = Some(rates);
        self.on_attributes_changed(true, false)?;
        if !self.runtime.hp.dead {
            self.apply_stamina(false, true)?;
        }
        Ok(())
    }

    /// 4DF540 在成长时重登，装备和完整属性更新需从新的紧凑记录重算。
    pub fn apply_dungeon_revision(
        &self, attributes: &mut crate::character::attributes::CharacterAttributes,
    ) -> Result<()> {
        if let Some(table) = self.skill_table.as_ref().filter(|t| t.dungeon_revision) {
            attributes.register_dungeon_revision(table.row(i32::from(attributes.level)))?;
        }
        Ok(())
    }

    /// 装载 CHR 和职业技能表时已确定角色职业。穿戴、AIC 和换场景不得改用另一职业的技能列。
    pub(super) fn skill_job(&self) -> Result<i32> {
        let id = self.profession.native_code();
        ensure!(
            id == getJob(&self.skill_environment) && id == self.skill_environment.modifier.job,
            "skill environment does not match character job"
        );
        Ok(id)
    }


    /// 进入场景 4 时重读模式声明。技能实例、学习等级、实际穿戴和快捷栏分别保留。
    pub fn install_pvp_skills(
        &mut self,
        archive: &Archive,
        table: &std::sync::Arc<dnf_pvf::parameter::PvpEqualization>,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        self.install_scene_skills(archive, 4, Some(table), equipment)
    }

    /// B29886 先绑定本档天平，再通过公共装配流程重读模式 6 的 [warroom] 技能段。
    pub fn install_war_room_skills(
        &mut self,
        archive: &Archive,
        level: &dnf_pvf::town::dungeon::WarRoomLevel,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        let table = std::sync::Arc::new(dnf_pvf::parameter::PvpEqualization::for_war_room(archive, level)?);
        self.install_scene_skills(archive, 6, Some(&table), equipment)?;
        self.objects.owner_hp_scaling = Some((table.row(self.runtime.level.into())[2], level.slave_hp_equalization));
        Ok(())
    }

    /// B29058、B291A6 登记实际等级。重穿装备、升级和首次装载都由同一原始成长记录重算。
    pub fn war_room_attributes(
        &self,
        doc: &dnf_pvf::character::Document,
        level: i8,
        growth: u8,
        raw: Option<&[u8]>,
    ) -> Result<crate::character::attributes::CharacterAttributes> {
        ensure!(self.skill_environment.modifier.mode == 6, "not in a war room");
        let table = self.skill_table.as_deref().context("missing war room table")?;
        crate::character::attributes::CharacterAttributes::from_war_room(doc, level, growth, raw, table)
    }

    /// 场景 10 在入塔时换表，过层保留技能实例、冷却与临时等级。
    pub fn install_tower_skills(
        &mut self, archive: &Archive, table: &dnf_pvf::parameter::TowerEqualization,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        self.install_scene_skills(archive, 10, None, equipment)?;
        self.register_tower(table, 0)?;
        // 550778 首层将血蓝补到登记后的上限。HP 已由 register_tower_level 初始化。
        if !self.runtime.hp.dead {
            self.usage.mp.assign(self.skill_environment.maximum_mp, true, &mut self.skill_environment);
        }
        Ok(())
    }

    /// 4952D7、B09150 在装配后登记。塔中技能按无对象的等级列计算，生命上限另按角色队伍取列。
    pub(crate) fn register_tower(&mut self, table: &dnf_pvf::parameter::TowerEqualization, team: u16) -> Result<()> {
        self.register_tower_level(table, team, self.runtime.level.into())
    }

    /// B08F50 登记等级与角色实际等级可以不同，生命和技能均取登记行。
    pub(crate) fn register_tower_level(
        &mut self, table: &dnf_pvf::parameter::TowerEqualization, team: u16, level: i32,
    ) -> Result<()> {
        let hp = table.rate(level, 2, team, 0x111);
        self.skill_environment.tower_cube = table.tower_cube;
        self.skill_environment.tower_consumables_only=Some(table.consumables_only);
        self.runtime.attributes.register_hp_scale(hp)?;
        self.runtime.regeneration_scene.hp_scale = f64::from(hp);
        self.skill_table = Some(table.skills.clone());
        for skill in self.runtime.skills.skills.values_mut() {
            skill.register_pvp(level, &table.skills);
        }
        self.on_attributes_changed(true, false)?;
        if !self.runtime.hp.dead {
            self.runtime.hp = crate::character::hp::initial_hp(&self.runtime.attributes)?;
        }
        Ok(())
    }

    /// 角色已在城镇装配，重读 SKL 的场景覆盖段。原档指令在各段相同，保留已有按键句柄。
    pub(super) fn install_scene_skills(
        &mut self, archive: &Archive, mode: i32,
        table: Option<&std::sync::Arc<dnf_pvf::parameter::PvpEqualization>>,
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        let paths = numbered_paths(&archive.read(&self.skill_list)?)?;
        let job = self.skill_job()?.try_into()?;
        let mut loaded = Vec::new();
        for &index in self.runtime.skills.skills.keys() {
            let path = paths
                .get(&(index as u32))
                .context("missing scene skill path")?;
            let doc = SkillDocuments::read(archive, path)?;
            loaded.push((index, SkillDataTables::from_document(&doc, job, mode.try_into()?)?));
        }
        self.skill_environment.modifier.mode = mode;
        self.objects.owner_hp_scaling = None;
        // 首个动作更新前也可能收到 13 或 2D，先安装 441A70 的同一模式。
        self.runtime.resources.statuses.mode = mode;
        // 78EA2A、79F568、79F5BF 的技能生命消耗和恢复上限取基准行，4BCAEE 在场景 4 跳过自然恢复倍率。
        if let Some(table) = table {
            let level = table.reference_level;
            // 44AB70 的固定生命增量只在模式 4 按基准行放大。
            self.runtime.regeneration_scene.hp_scale = if mode == 4 { f64::from(table.row(level)[2]) } else { 1. };
            self.skill_table = Some(table.clone());
        }
        for (index, data) in loaded {
            let skill = self.runtime.skills.skills.get_mut(&index).unwrap();
            self.skill_environment
                .skill_maximum_levels
                .insert(index, data.maximum_level);
            if let Some(table) = table {
                skill.register_pvp(self.runtime.level.into(), table);
            }
            skill.data = data;
        }
        self.runtime.skills.recalculate_levels(
            getJob(&self.skill_environment),
            &self.skill_environment.skill_maximum_levels,
            equipment,
            &self.runtime.character.temporary_skill_levels,
            &mut self.skill_environment.modifier,
        );
        if matches!(self.profession, Profession::Swordman(_)) {
            crate::jobs::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
        }
        if self.profession.gunner().is_some() {
            self.gunner_actions.reload_equipment(
                archive, &mut self.runtime, &mut self.effects, matches!(self.profession,Profession::AtGunner(_)),
            )?;
        }
        self.refresh_player_skills()
    }

    /// 待机角色和参战者共用场景表，进入战场后才开始受击保护和恢复计时。
    pub fn enter_pvp(&mut self, archive: &Archive) -> Result<()> {
        self.runtime.damage.enter_pvp(archive)?;
        self.runtime.reset_pvp_protection()?;
        self.runtime.regeneration_scene.pvp_elapsed_ms = Some(0);
        Ok(())
    }

    /// B1C906、434EB5 在交战和本人复活时调用 4E0950。仅对已学技能启动正值及关联冷却。
    pub fn pvp_start_cool_times(&mut self, now_ms: i32) -> Result<()> {
        crate::global::skill::SetStartCoolTime(&mut self.runtime.skills, now_ms)
    }

    /// 职业只提供对应技能目录，正式资料与初装复用公共命令绑定和可用性刷新。
    pub fn install_skills(&mut self, archive: &Archive, skills: &[[u8; 2]]) -> Result<()> {
        self.install_skills_with_equipment(archive, skills, &[])
    }

    /// 4D5000 先取得技能实例。角色详情与 AIC 共用按需装载，返回新增编号供安装失败时撤销。
    pub(crate) fn load_skill_instances(
        &mut self,
        archive: &Archive,
        indexes: impl Iterator<Item = i32>,
    ) -> Result<BTreeSet<i32>> {
        let list = self.skill_list.clone();
        self.load_instances_from(&mut SkillDocuments::new(archive, &list), indexes)
    }

    /// 所有缺失的技能成功解析后再写入角色。指令检查失败仍可按新增编号回滚。
    pub(super) fn load_instances_from(
        &mut self,
        documents: &mut SkillDocuments<'_>,
        indexes: impl Iterator<Item = i32>,
    ) -> Result<BTreeSet<i32>> {
        let job = self.skill_job()?.try_into()?;
        let missing: BTreeSet<_> = indexes
            .filter(|id| !self.runtime.skills.skills.contains_key(id))
            .collect();
        if !missing.is_empty() {
            let mut loaded = Vec::new();
            for &index in &missing {
                let data = SkillDataTables::from_document(
                    documents.get(index)?,
                    job,
                    self.skill_environment.modifier.mode.try_into()?,
                )?;
                let mut skill = CNRDSkill::new(index, data);
                if let Some(table) = &self.skill_table {
                    skill.register_pvp(self.runtime.level.into(), table);
                }
                loaded.push((index, skill));
            }
            for (index, skill) in loaded {
                let max = skill.data.maximum_level;
                self.runtime.skills.skills.insert(index, skill);
                self.skill_environment
                    .skill_maximum_levels
                    .insert(index, max);
            }
        }
        Ok(missing)
    }

    /// USERINFO 与 SKILL_INFO 都先更新学习表，再以当前穿戴和临时来源重算。
    pub fn install_skills_with_equipment(
        &mut self,
        archive: &Archive,
        skills: &[[u8; 2]],
        equipment: &[crate::character::character_entry::SkillLevelAdjustment],
    ) -> Result<()> {
        let list = self.skill_list.clone();
        let mut documents = SkillDocuments::new(archive, &list);
        let missing = self.load_instances_from(&mut documents, skills.iter().map(|v| i32::from(v[0])))?;
        if let Err(error) = self
            .runtime
            .install_skill_documents(archive, &mut documents, skills)
        {
            // 重复编号或无效指令不能把本次临时装载的技能留给下一份详情通知。
            for index in missing {
                self.runtime.skills.skills.remove(&index);
                self.skill_environment.skill_maximum_levels.remove(&index);
            }
            return Err(error);
        }
        if let Some(h) = &mut self.gunner_actions.heavy {
            h.load_attachments(archive, &mut self.runtime, &mut self.effects)?;
        }
        self.runtime.skills.recalculate_levels(
            getJob(&self.skill_environment),
            &self.skill_environment.skill_maximum_levels,
            equipment,
            &self.runtime.character.temporary_skill_levels,
            &mut self.skill_environment.modifier,
        );
        match &mut self.profession {
            Profession::Swordman(s) => {
                crate::jobs::swordman::buff::refresh_wear(&mut self.runtime, &mut self.skill_environment);
                s.techniques.load(archive, &mut self.runtime, &mut self.effects)?;
            }
            Profession::Gunner(_) => self.gunner_actions.load_skills(
                archive, &mut self.runtime, &mut self.effects, BasicJob::Gunner,
            )?,
            Profession::AtGunner(_) => self.gunner_actions.load_skills(
                archive, &mut self.runtime, &mut self.effects, BasicJob::AtGunner,
            )?,
            Profession::Mage(mage) => mage.load(archive, &mut self.runtime, &mut self.effects)?,
            Profession::Priest => {
                self.priest_actions.load_skills(archive, &mut self.runtime, &mut self.effects)?;
            }
            Profession::Fighter(_) => {}
        }
        self.refresh_player_skills()
    }

    /// 46EAC0 → 4E7980 将记录留在动作临时表，重算从当前装备等级开始。
    pub fn equipment_skill_level(&mut self, job: &str, skill: i32, amount: i32) {
        use crate::character::character_entry::SkillLevelAdjustment;
        let job = if job == "common" {
            SkillLevelAdjustment::COMMON_JOB
        } else if let Some(n) = dnf_pvf::equipment::JOBS
            .iter()
            .position(|s| s.trim_matches(['[', ']']) == job)
        {
            n as i32
        } else {
            return;
        };
        let r = &mut self.runtime;
        r.character
            .temporary_skill_levels
            .push(SkillLevelAdjustment { job, skill, amount });
        r.skills.clear_temporary_levels();
        r.skills.apply_level_adjustments(
            getJob(&self.skill_environment),
            &self.skill_environment.skill_maximum_levels,
            &r.character.temporary_skill_levels,
        );
        if matches!(self.profession, Profession::Swordman(_)) {
            crate::jobs::swordman::buff::refresh_wear(r, &mut self.skill_environment);
        }
        self.refresh_job_passives();
    }
}

#[cfg(test)]
#[path = "casting_test.rs"]
mod casting_test;
