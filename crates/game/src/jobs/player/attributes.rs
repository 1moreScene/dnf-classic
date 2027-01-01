//! 刷新角色属性、技能来源和临时等级。
use super::*;

impl PlayerCharacter {
    /// 过图新建 ObjectWorld 时也要提供当前攻击资料，不能等下次换装才赋值。
    pub fn refresh_object_source(&mut self) -> Result<()> {
        self.objects.owner_attack = Some(crate::combat::character_damage::InheritedAttack::capture(
            &self.runtime.attributes, self.runtime.level,
        )?);
        Ok(())
    }

    /// 原属性重算末尾共用 HP/MP 实际写入；MP 写入不钳制，增加最大值不回满。
    pub fn refresh_attributes(&mut self) -> Result<()> {
        self.runtime.refresh_base_attributes()?;
        self.refresh_object_source()?;
        self.skill_environment.maximum_mp = self.runtime.attributes.integer("[mp max]")?;
        self.skill_environment.cool_time_multiplier = self.runtime.attributes.cool_time_multiplier;
        self.skill_environment.dead = self.runtime.hp.dead;
        if self.usage.mp.value > self.skill_environment.maximum_mp {
            self.usage
                .mp
                .assign(self.usage.mp.value, true, &mut self.skill_environment);
        }
        Ok(())
    }

    /// 完整属性生效的统一入口。普通穿戴和成长不会触发限时附加的比例换算。
    pub fn on_attributes_changed(&mut self, in_dungeon: bool, level_up: bool) -> Result<()> {
        self.commit_attributes(if in_dungeon {
            AttributeChange::Dungeon { level_up }
        } else {
            AttributeChange::Town { level_up }
        })
    }

    /// 5DF3E0、5DF830 在 +36C(2) 前用旧上限保存两个单精度比例，不能使用重算后已钳制的 HP。
    pub(crate) fn change_maximum_bonus(
        &mut self,
        rebuild: impl FnOnce(&mut crate::character::attributes::CharacterAttributes) -> Result<()>,
    ) -> Result<()> {
        let a = &mut self.runtime.attributes;
        let change = AttributeChange::MaximumBonus {
            hp_ratio: self.runtime.hp.value as f32 / a.integer("[hp max]")? as f32,
            mp_ratio: self.usage.mp.value as f32 / a.integer("[mp max]")? as f32,
        };
        rebuild(a)?;
        self.commit_attributes(change)
    }

    /// 先更新所有属性消费者，升级和按比例调整共用受体的 +40C、+414 即时请求。
    pub(super) fn commit_attributes(&mut self, change: AttributeChange) -> Result<()> {
        self.refresh_attributes()?;
        let hp = self.runtime.attributes.integer("[hp max]")?;
        let mp = self.skill_environment.maximum_mp;
        let previous = self.session_maxima.replace((hp, mp));
        if !IsMyControlObject(&self.runtime) || self.runtime.hp.dead {
            return Ok(());
        }
        let (hp, mp) = match (change, previous) {
            (AttributeChange::MaximumBonus { hp_ratio, mp_ratio }, _) => {
                // 两次乘积先存为 f32 再交 449F70。只有 HP 有一点下限，MP 可以为零。
                use crate::physics::round_coordinate;
                (round_coordinate(hp_ratio * hp as f32).max(1), round_coordinate(mp_ratio * mp as f32))
            }
            (AttributeChange::Town { level_up }, Some((old_hp, old_mp))) => {
                return self.apply_stamina(level_up || mp != old_mp, level_up || hp != old_hp);
            }
            (AttributeChange::Dungeon { level_up: true }, Some(_)) => (hp, mp),
            // 首份详情由入场初始化。副本普通重算只更新上限。
            _ => return Ok(()),
        };
        self.skill_environment.controlling = IsMyControlObject(&self.runtime);
        self.skill_environment.network_identity = self.runtime.network_identity;
        self.runtime.request_hp(hp, true)?;
        self.usage.mp.sendSetMpPacket(mp, true, &mut self.skill_environment)?;
        Ok(())
    }

    /// 重装所属 CHR 的真实初始属性；不重建角色或回满当前 HP/MP。
    pub fn reload_initial_attributes(&mut self, archive: &Archive) -> Result<()> {
        self.runtime.reload_initial_attributes(archive)?;
        self.refresh_attributes()
    }

    /// 角色自身成长共用公共装载器；职业层只刷新其已有 MP、动作和技能可用性消费者。
    pub fn recalculate_attributes(
        &mut self,
        archive: &Archive,
        level: i8,
        grow_type: u8,
    ) -> Result<()> {
        let attributes = self.growth_attributes(archive, level, grow_type)?;
        self.apply_growth_attributes(attributes)
    }

    /// 角色进度先于详情到达时，仍然按当前场景生成基础属性，装备由调用方叠加一次。
    pub fn growth_attributes(
        &self,
        archive: &Archive,
        level: i8,
        grow_type: u8,
    ) -> Result<crate::character::attributes::CharacterAttributes> {
        let mode = crate::global::stage::GetCurrentModuleType(&self.skill_environment.modifier);
        if matches!(mode, 4 | 6) && let Some(table) = &self.skill_table {
            let (_, doc) = dnf_pvf::character::Document::for_job(
                archive,
                getJob(&self.skill_environment).try_into()?,
            )?;
            if mode == 6 {
                return self.war_room_attributes(&doc, level, grow_type, None);
            }
            crate::character::attributes::CharacterAttributes::from_pvp(
                &doc, level, grow_type, None, table,
            )
        } else {
            let mut attributes = self.runtime.growth_attributes(archive, level, grow_type)?;
            self.apply_dungeon_revision(&mut attributes)?;
            Ok(attributes)
        }
    }

    /// 4DE6AE 只作本地实际写入，不从城镇发起战斗 HP 或 MP 请求。
    pub fn apply_stamina(&mut self, mp: bool, hp: bool) -> Result<()> {
        if mp {
            let value = self
                .runtime
                .attributes
                .stamina_value(self.skill_environment.maximum_mp);
            self.usage
                .mp
                .assign(value, true, &mut self.skill_environment);
        }
        if hp {
            let value = self
                .runtime
                .attributes
                .stamina_value(self.runtime.attributes.integer("[hp max]")?);
            self.runtime.assign_hp(value, true);
        }
        Ok(())
    }

    /// 身份和进度的临时成长值只刷新公共消费者，最终上限变化等完整属性到达后判定。
    pub fn apply_growth_attributes(
        &mut self,
        attributes: crate::character::attributes::CharacterAttributes,
    ) -> Result<()> {
        self.update_level(attributes.level);
        self.runtime.attributes = attributes;
        self.refresh_attributes()?;
        self.refresh_player_skills()
    }

    /// +1DC 返回施放者的实际等级，只有这个值变动时才重登技能的换算参数。
    pub fn update_level(&mut self, level: i8) {
        if self.runtime.level == level {
            return;
        }
        self.runtime.level = level;
        if let Some(table) = &self.skill_table {
            if table.dungeon_revision {
                self.runtime.regeneration_scene.hp_scale = f64::from(table.row(level.into())[2]);
            }
            if let Some((rate, _)) = &mut self.objects.owner_hp_scaling {
                *rate = table.row(level.into())[2];
            }
            for skill in self.runtime.skills.skills.values_mut() {
                skill.register_pvp(level.into(), table);
            }
        }
    }

    /// 4E3E10 经职业 +784（753860、779560 等）用有效等级重建常驻能力，不重放限时附加和出招。
    pub(super) fn refresh_job_passives(&mut self) {
        let r=&mut self.runtime;
        let m=&mut self.skill_environment.modifier;
        match self.profession {
            Profession::Mage(_) => crate::jobs::mage::elementalist::refresh_passive(r,m),
            Profession::Fighter(_) => crate::jobs::fighter::buff::refresh_passive(r,m),
            Profession::Priest => crate::jobs::priest::refresh_passive(r,m),
            _=>{}
        }
    }

    /// 技能重装、升级和进入决斗场会重新生成允许表，72D55D 在公共表之后核对扫把和空中阶段。
    pub(super) fn refresh_player_skills(&mut self) -> Result<()> {
        self.refresh_job_passives();
        self.profession.refresh(&mut self.runtime)?;
        if let Some(a) = &self.priest_actions.monk_awakening {
            a.prepare(&mut self.runtime, &mut self.skill_environment)?;
        }
        if let Some(t) = &self.gunner_actions.twin { t.refresh(&mut self.runtime)?; }
        if let Some(mage) = self.profession.mage_mut() {
            mage.broom.refresh(&mut self.runtime, self.weapon)?;
        }
        Ok(())
    }
}
