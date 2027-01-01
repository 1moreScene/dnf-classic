//! 正式会话活动角色所有者；界面仅借用数值，职业执行器持有唯一属性及 HP/MP。
use dnf_game::global::object::{GetDirection, getGrowType};
use crate::game_ui::PlayerStatus;
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::{attributes::CharacterAttributes, equipment::EquipmentRules, hp::initial_hp},
    combat::{damage::DamageRules, mp::MpState},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    Character, peer,
    player::{CharacterDetails, PlayerData},
};
use std::sync::Arc;

/// 职业装载边界独立于 HUD；后续职业复用同一状态投影和正式会话生命周期。
pub struct ActiveCharacter {
    pub actor_id: u16,
    pub player: PlayerCharacter,
    pub(crate) rules: DamageRules,
    pub(crate) catalog: Arc<dnf_pvf::equipment::Catalog>,
    pub(crate) equipment_rules: Arc<EquipmentRules>,
    pub(crate) bonuses: dnf_game::character::equipment::EquipmentBonuses,
    pub(crate) effects: dnf_game::character::equipment_effects::EquipmentEffects,
    pub attack_instances: dnf_game::character::equipment_effects::attack::AttackInstances,
    pub(crate) projection: dnf_game::character::equipment_effects::StatusProjection,
    /// 42C69D 的升级标记。绑定目标等级，避免后续资料校正误用旧通知。
    pending_level_up: Option<u8>,
    /// 46B87D..46B8A2 的存活标志。修理和损坏也重算属性，须保留最近一次出战状态。
    pub(crate) creature_alive: bool,
}
impl ActiveCharacter {
    /// 56C585、B1BB24 登记角色后重建基础属性。待机、开战和远端角色共用同一入口。
    pub(crate) fn install_pvp(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        outdated: bool,
    ) -> Result<()> {
        if self.player.skill_environment.modifier.mode == 4 {
            return Ok(());
        }
        let table = self
            .rules
            .pvp_equalization
            .as_ref()
            .context("missing PVP equalization")?;
        self.player
            .install_pvp_skills(archive, table, &self.bonuses.common.skills)?;
        self.install_room_attributes(archive, character, details, outdated)
    }

    /// B29147 的参战者先切换模式 6 的技能与属性表，再按实际穿戴和职业重算。
    pub(crate) fn install_war_room(
        &mut self, archive: &dnf_pvf::Archive, character: &Character, details: &CharacterDetails,
        outdated: bool, level: &dnf_pvf::town::dungeon::WarRoomLevel,
    ) -> Result<()> {
        self.player.install_war_room_skills(archive, level, &self.bonuses.common.skills)?;
        self.install_room_attributes(archive, character, details, outdated)
    }

    /// 两种房间共用精通、装备、能力来源与初始生命的安装顺序。
    fn install_room_attributes(
        &mut self, archive: &dnf_pvf::Archive, character: &Character,
        details: &CharacterDetails, outdated: bool,
    ) -> Result<()> {
        self.bonuses.refresh_mastery(&mut self.player)?;
        self.bonuses
            .install_attacks(&mut self.player.runtime.resources);
        self.player.runtime.sync_bullet_guard(self.attack_instances.guarding());
        let (_, doc) = dnf_pvf::character::Document::for_job(archive, character.job)?;
        let mut attributes = self.base_attributes(&doc, character, details, outdated)?;
        self.bonuses.apply(&mut attributes)?;
        self.projection.rebase(&mut attributes)?;
        self.player.runtime.attributes = attributes;
        self.projection.sync_actor_sources(&mut self.player, None)?;
        self.player.on_attributes_changed(true, false)?;
        self.player.runtime.hp = initial_hp(&self.player.runtime.attributes)?;
        self.player.usage.mp = MpState::initialized(self.player.skill_environment.maximum_mp);
        Ok(())
    }

    /// 装备、技能、体力和身份通知都重新读取原始成长记录，避免重复乘天平倍率。
    fn base_attributes(
        &self,
        doc: &dnf_pvf::character::Document,
        character: &Character,
        details: &CharacterDetails,
        outdated: bool,
    ) -> Result<CharacterAttributes> {
        if self.player.skill_environment.modifier.mode == 4 {
            CharacterAttributes::from_pvp(
                doc,
                character.level.try_into()?,
                character.grow_type(),
                (!outdated).then_some(details.stats.raw.as_slice()),
                self.rules
                    .pvp_equalization
                    .as_ref()
                    .context("missing PVP equalization")?,
            )
        } else if self.player.skill_environment.modifier.mode == 6 {
            self.player.war_room_attributes(doc, character.level.try_into()?, character.grow_type(),
                (!outdated).then_some(details.stats.raw.as_slice()))
        } else {
            let mut attributes = CharacterAttributes::from_session(doc, character, details, outdated)?;
            self.player.apply_dungeon_revision(&mut attributes)?;
            Ok(attributes)
        }
    }

    /// 5228A0 对酒馆和对战中的角色使用同一三轴运动记录。
    pub(crate) fn motion_packet(&self, room: [u8; 2]) -> Result<peer::MotionPacket> {
        let r = &self.player.runtime;
        let object = r.network_identity.context("missing player identity")?;
        let axes = r.physics.axes;
        Ok(peer::MotionPacket {
            object,
            owner: object,
            room,
            position: axes.map(|a| a.position),
            velocity: axes.map(|a| a.velocity),
            acceleration: axes.map(|a| a.acceleration),
            remaining: axes.map(|a| a.acceleration_remaining_ms),
            direction: GetDirection(&r.resources) as u8,
        })
    }

    /// 首次进入副本使用当前穿戴清单，后续过门不再清空角色的效果表。
    pub(crate) fn enter_equipment(&mut self, seed: u32, now: i32) -> Result<()> {
        self.player
            .runtime
            .resources
            .motions
            .set_equipment_super_armor(false, now)?;
        self.player.runtime.defense.protected = false;
        self.player.effects.equipment_alpha = None;
        self.player.effects.recovery.clear();
        self.player.clear_object_effects()?;
        // 基础值只在旧副本的个人附加和能力上限撤销后恢复，保留职业被动。
        if self.projection.sync_actor_sources(&mut self.player, Some(Vec::new()))? {
            self.player.on_attributes_changed(true, false)?;
        }
        self.effects.enter(seed, now, &self.bonuses.effects);
        Ok(())
    }
    /// 区域确认前可能已经收到多次成长。旧详情只提供技能，不能覆盖更晚的等级或转职。
    pub fn enter_session(
        assets: &mut crate::assets::Assets,
        character: &mut Character,
        data: &PlayerData,
        now_ms: i32,
    ) -> Result<Self> {
        data.apply_growth(character)?;
        let details = data
            .local_details()
            .context("local character details missing on town entry")?;
        let mut active = Self::from_assets_with_creature(
            assets, character, details, data.stats_outdated, now_ms,
            data.active_creature().is_some_and(|record| record.alive()),
        )?;
        active.sync_inventory(data)?;
        let info = data.skill_info.as_ref().context("missing SKILL_INFO")?;
        if details.skills.len() == info.skills.len()
            && info
                .skills
                .iter()
                .all(|&[_, id, level]| details.skills.contains(&[id, level]))
        {
            active.player.runtime.skill_input.install_slots(info)?;
        } else {
            active.install_skill_info(&assets.pvf, info, character, data, false)?;
        }
        Ok(active)
    }

    /// 428A3C 以完整通知为准，技能等级变化才重装指令，移动只交换管理器引用。
    pub fn install_skill_info(
        &mut self,
        archive: &dnf_pvf::Archive,
        info: &dnf_protocol::skill::SkillInfo,
        character: &Character,
        data: &PlayerData,
        in_dungeon: bool,
    ) -> Result<()> {
        let levels: Vec<_> = info
            .skills
            .iter()
            .map(|&[_, id, level]| [id, level])
            .collect();
        self.player
            .install_skills_with_equipment(archive, &levels, &self.bonuses.common.skills)?;
        self.player.runtime.skill_input.install_slots(info)?;
        self.refresh_skill_status(archive, character, data.local_details(), data.stats_outdated, in_dungeon)
    }

    /// 在场队友没有本人的快捷栏。只更新技能表和被动来源，不重装武器、宠物或穿戴特效。
    pub(crate) fn install_member_skills(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
    ) -> Result<()> {
        ensure!(details.actor_id == self.actor_id, "member skill identity mismatch");
        self.player.install_skills_with_equipment(archive, &details.skills, &self.bonuses.common.skills)?;
        self.refresh_skill_status(archive, character, Some(details), false, true)
    }

    /// 428C40、428C4E 的被动重算共用现有角色和状态投影。副本内不触发升级补满。
    fn refresh_skill_status(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: Option<&CharacterDetails>,
        outdated: bool,
        in_dungeon: bool,
    ) -> Result<()> {
        let mastery_changed = self.bonuses.refresh_mastery(&mut self.player)?;
        if mastery_changed {
            let (_, doc) = dnf_pvf::character::Document::for_job(archive, character.job)?;
            let details = details.context("missing mastery details")?;
            let mut attributes = self.base_attributes(&doc, character, details, outdated)?;
            self.bonuses.apply(&mut attributes)?;
            self.bonuses.install_attacks(&mut self.player.runtime.resources);
            self.player.runtime.sync_bullet_guard(self.attack_instances.guarding());
            self.projection.rebase(&mut attributes)?;
            self.player.runtime.attributes = attributes;
        }
        // 428C40、428C4E 经 +67C 刷新组 3。无防具精通变化时也要更新当前被动。
        if self.projection.sync_actor_sources(&mut self.player, None)? || mastery_changed {
            self.player.on_attributes_changed(in_dungeon, false)?;
        }
        Ok(())
    }

    /// 本机角色和队员共享同一资源根的装备表，各自保留穿戴实例与生效属性。
    pub(crate) fn from_assets(
        assets: &mut crate::assets::Assets,
        character: &Character,
        details: &CharacterDetails,
        stats_outdated: bool,
        now_ms: i32,
    ) -> Result<Self> {
        let alive = assets.title_overrides.creature_alive(details);
        Self::from_assets_with_creature(assets, character, details, stats_outdated, now_ms, alive)
    }

    /// 本人使用实例表，查看其他角色时读取 USERINFO0 的公开存活字节。
    pub(crate) fn from_assets_with_creature(
        assets: &mut crate::assets::Assets,
        character: &Character,
        details: &CharacterDetails,
        stats_outdated: bool,
        now_ms: i32,
        creature_alive: bool,
    ) -> Result<Self> {
        Self::load(
            assets.equipment()?,
            assets.equipment_rules()?,
            &assets.pvf,
            character,
            details,
            stats_outdated,
            now_ms,
            creature_alive,
        )
    }

    /// 独立验证入口仅持有归档和注册表，自行装载相同的装备规则。
    pub fn enter(
        catalog: Arc<dnf_pvf::equipment::Catalog>,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        now_ms: i32,
    ) -> Result<Self> {
        Self::load(
            catalog,
            Arc::new(EquipmentRules::load(archive)?),
            archive,
            character,
            details,
            false,
            now_ms,
            false,
        )
    }

    /// 所有入场路径都在确定最后一份有效属性后才初始化当前 HP 和 MP。
    fn load(
        catalog: Arc<dnf_pvf::equipment::Catalog>,
        equipment_rules: Arc<EquipmentRules>,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        stats_outdated: bool,
        now_ms: i32,
        creature_alive: bool,
    ) -> Result<Self> {
        let bonuses = equipment_rules.collect_with_creature(
            archive, &catalog, character.job, &details.equipment, creature_alive,
        )?;
        let mut result = Self {
            actor_id: details.actor_id,
            pending_level_up: None,
            creature_alive,
            player: PlayerCharacter::load_job(
                archive,
                character.job,
                [0.; 3],
                bonuses.weapon_index()?,
                now_ms,
                character.level.try_into()?,
                character.grow_type(),
            )?,
            rules: DamageRules::load(archive)?,
            equipment_rules,
            effects: Default::default(),
            attack_instances: Default::default(),
            projection: Default::default(),
            bonuses,
            catalog,
        };
        let (_, doc) = dnf_pvf::character::Document::for_job(archive, character.job)?;
        result.player.runtime.attributes =
            CharacterAttributes::from_session(&doc, character, details, stats_outdated)?;
        result
            .bonuses
            .install_modifiers(&mut result.player.skill_environment.modifier);
        result.player.install_skills_with_equipment(
            archive,
            &details.skills,
            &result.bonuses.common.skills,
        )?;
        result.bonuses.refresh_mastery(&mut result.player)?;
        result.bonuses.install_wear(&mut result.player.runtime, &doc)?;
        result
            .bonuses
            .install_attacks(&mut result.player.runtime.resources);
        result
            .bonuses
            .apply(&mut result.player.runtime.attributes)?;
        // 投影的基准须包括装备本身，后续光环刷新不得冲掉武器和防具属性。
        result.install_effect(archive, details, &doc)?;
        // 42438D、424397 和 428C4E 均进入职业常驻能力分派，个人信息直接读取组 3。
        result.projection.sync_actor_sources(&mut result.player, None)?;
        result.player.on_attributes_changed(false, false)?;
        // 原 51F090 安装对象类型与 UID；4DF48B..4DF4A2 使用 0x111，频道角色 UID 沿用详细通知身份。
        result.player.runtime.network_identity = Some([0x111, details.actor_id]);
        result.player.skill_environment.network_identity = result.player.runtime.network_identity;
        result.player.runtime.hp = initial_hp(&result.player.runtime.attributes)?;
        result.player.usage.mp =
            MpState::initialized(result.player.runtime.attributes.integer("[mp max]")?);
        if result.player.runtime.attributes.stamina < 100 {
            result.player.apply_stamina(true, true)?;
        }
        Ok(result)
    }

    /// 通知 33、4 从紧凑记录重新计算，装备与临时效果只追加一次，不能逐次缩放旧面板。
    pub(crate) fn install_stamina(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        data: &PlayerData,
    ) -> Result<()> {
        if self.player.skill_environment.modifier.mode == 4 {
            // 4DE3ED…4DE425 决斗场固定按满体力计算。通知仍由角色资料保存，退房后恢复。
            return Ok(());
        }
        self.install_base_stats(archive, character, data)?;
        self.player.apply_stamina(true, true)
    }

    /// 416640 与体力通知共用基础属性重算，永久增长保留当前装备、技能与临时效果。
    pub(crate) fn install_base_stats(
        &mut self, archive: &dnf_pvf::Archive, character: &Character, data: &PlayerData,
    ) -> Result<()> {
        let (_, doc) = dnf_pvf::character::Document::for_job(archive, character.job)?;
        let details = data.local_details().context("missing character details")?;
        let mut attributes = CharacterAttributes::from_session(&doc, character, details, data.stats_outdated)?;
        self.player.apply_dungeon_revision(&mut attributes)?;
        self.bonuses.apply(&mut attributes)?;
        self.projection.rebase(&mut attributes)?;
        self.player.runtime.attributes = attributes;
        self.player.on_attributes_changed(false, false)
    }

    /// 由频道确认的库存和穿戴变更同步技能材料、快捷栏和重力装备。重量另计本人金库。
    pub(crate) fn sync_inventory(&mut self, data: &PlayerData) -> Result<()> {
        self.player.skill_environment.inventory.sync_items(&data.inventory);
        self.attack_instances.inventory_changed(&data.inventory);
        let delta = self.bonuses.refresh_gravity(&self.catalog, data)?;
        self.player.runtime.attributes.armor_ignore_attack[0] += delta;
        Ok(())
    }

    /// 派生装备的挂接和撤销立即更新角色攻击资料，避免重复推进同帧的光环与召唤物。
    pub(crate) fn sync_attack_status(&mut self) -> Result<()> {
        self.player.runtime.sync_bullet_guard(self.attack_instances.guarding());
        if self.projection.sync_timed(
            &mut self.player.runtime.attributes,
            self.attack_instances.status_changes(self.bonuses.weapon_physical),
        )? {
            self.player.on_attributes_changed(true, false)?;
        }
        Ok(())
    }

    /// 在当前穿戴中查询实际显示的展开动画来源，卸下时清除上一件的声音和触发记录。
    fn install_effect(
        &mut self,
        archive: &dnf_pvf::Archive,
        details: &CharacterDetails,
        doc: &dnf_pvf::character::Document,
    ) -> Result<()> {
        let mut source = None;
        self.attack_instances
            .install_selected(&self.catalog, &details.equipment, &self.bonuses.sets, self.player.runtime.resources.now_ms)?;
        // 4C86EC 卸下立即撤销。调用方稍后重建属性并统一通知角色。
        self.projection.sync_timed(
            &mut self.player.runtime.attributes,
            self.attack_instances.status_changes(self.bonuses.weapon_physical),
        )?;
        let mut best = 0;
        for item in &details.equipment {
            if item.slot >= 9 {
                continue;
            }
            let equ = self.catalog.get(item.id)?;
            if let Some(a) = equ.avatar.as_deref()
                && let Some(ex) = &a.expand_ani
                && ex.parameters[0] == 9
                && ex.parameters[1] > best
            {
                best = ex.parameters[1];
                source = Some(a);
            }
        }
        let weapon = EquipmentRules::install_worn_weapon_data(
            &self.catalog, &details.equipment, &mut self.player,
        )?;
        self.player.avatar_effect.install_with_weapon(
            archive,
            &mut self.player.runtime,
            source,
            doc,
            weapon.map_or(&[], |p| p.custom_wav.as_slice()),
        )
    }
    /// 先校验本次详情对应的出战宠物，再把所有属性一次性提交给角色。
    pub(crate) fn install_session_details(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        data: &PlayerData,
        in_dungeon: bool,
    ) -> Result<()> {
        let details = data.local_details().context("missing local equipment")?;
        self.creature_alive = data.active_creature().is_some_and(|record| record.alive());
        self.install_details(archive, character, details, in_dungeon)
    }

    /// USERINFO1 合并全部来源后统一提交属性；不重建执行器、恢复计时器或死亡标记。
    pub fn install_details(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        in_dungeon: bool,
    ) -> Result<()> {
        ensure!(
            details.actor_id == self.actor_id,
            "local details identity mismatch"
        );
        let (_, document) = dnf_pvf::character::Document::for_job(archive, character.job)?;
        let mut attributes = self.base_attributes(&document, character, details, false)?;
        let mut bonuses = self.equipment_rules.collect_with_creature(
            archive,
            &self.catalog,
            character.job,
            &details.equipment,
            self.creature_alive,
        )?;
        bonuses.install_modifiers(&mut self.player.skill_environment.modifier);
        self.player.install_skills_with_equipment(
            archive,
            &details.skills,
            &bonuses.common.skills,
        )?;
        bonuses.refresh_mastery(&mut self.player)?;
        bonuses.apply(&mut attributes)?;
        self.player
            .change_weapon(archive, &document, bonuses.weapon_index()?)?;
        self.bonuses = bonuses;
        self.install_effect(archive, details, &document)?;
        self.bonuses.install_attacks(&mut self.player.runtime.resources);
        self.player.runtime.sync_bullet_guard(self.attack_instances.guarding());
        self.bonuses.install_wear(&mut self.player.runtime, &document)?;
        self.projection.rebase(&mut attributes)?;
        self.effects.install(&self.bonuses.effects);
        self.player.update_level(attributes.level);
        self.player.runtime.attributes = attributes;
        // 4E858E、4E87AF 在重算有效等级后重挂被动，不能只重放上次投影的旧等级。
        self.projection.sync_actor_sources(&mut self.player, None)?;
        let level_up = self.pending_level_up == Some(character.level);
        self.player.on_attributes_changed(in_dungeon, level_up)?;
        self.pending_level_up = None;
        Ok(())
    }
    /// 只有通知 37 提升本机等级才标记升级。中间的同级身份、进度不能提前消费标记。
    pub fn sync_growth(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &mut Character,
        data: &PlayerData,
        opcode: u16,
    ) -> Result<()> {
        let previous = character.level;
        data.apply_growth(character)?;
        if character.level != previous {
            self.pending_level_up = (opcode == dnf_protocol::inventory::PROGRESS
                && character.level > previous)
                .then_some(character.level);
        }
        self.sync_level(archive, character.level, character.grow_type())
    }

    /// 频道进度和 94409A 的非控制角色等级变动共用成长表与装备修正，保留当前动作与生命。
    pub(crate) fn sync_level(
        &mut self,
        archive: &dnf_pvf::Archive,
        level: u8,
        growth: u8,
    ) -> Result<()> {
        let level = level.try_into()?;
        let current = &self.player.runtime.attributes;
        if (current.level, getGrowType(current)) != (level, growth) {
            let mut attributes = self
                .player
                .growth_attributes(archive, level, growth)?;
            self.bonuses.apply(&mut attributes)?;
            self.projection.rebase(&mut attributes)?;
            self.player.apply_growth_attributes(attributes)?;
            if self.projection.sync_actor_sources(&mut self.player, None)? {
                self.player.refresh_attributes()?;
            }
        }
        Ok(())
    }
    /// 4B7081 的房间列表移速字段独立于地下城移动倍率。
    pub fn town_speed(&self) -> f32 {
        1.0 + self.bonuses.common.room_speed
    }
    /// HUD、个人信息、检查点都借用职业执行器中的同一数值实例。
    pub fn status(&self) -> PlayerStatus<'_> {
        PlayerStatus::from_player(self.actor_id, &self.player, &self.rules)
    }
    /// 对等通知按完整对象身份进入已有公共消费者；未知对象不污染本机数值。
    pub fn receive(&mut self, opcode: u16, body: &[u8]) -> Result<bool> {
        let Some(packet) = peer::ObjectMessage::decode_resource(opcode, body)? else {
            return Ok(false);
        };
        self.player.receive_resource(packet)
    }
    /// 控制端公共请求产生的 HP/MP 输出交给真实对等传输；接收写入不生成这些输出。
    pub fn drain_notifications(&mut self) -> Vec<dnf_protocol::nudp::PeerMessage> {
        use dnf_game::character::{hp::HpOutput, player_skill_environment::PlayerSkillOutput};
        let mut packets = Vec::new();
        for output in self.player.runtime.hp_outputs.drain(..) {
            if let HpOutput::Synchronize(packet) = output {
                packets.push(packet.message());
            }
        }
        for output in self.player.skill_environment.outputs.drain(..) {
            if let PlayerSkillOutput::Mp(packet) = output {
                packets.push(packet.message());
            }
        }
        packets
    }
}
