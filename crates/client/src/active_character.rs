//! 正式会话活动角色所有者；界面仅借用数值，职业执行器持有唯一属性及 HP/MP。
use crate::game_ui::PlayerStatus;
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::{attributes::CharacterAttributes, hp::initial_hp},
    combat::{damage::DamageRules, mp::MpState},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    Character, peer,
    player::{CharacterDetails, PlayerData},
};

/// 职业装载边界独立于 HUD；后续职业复用同一状态投影和正式会话生命周期。
pub struct ActiveCharacter {
    pub actor_id: u16,
    pub player: PlayerCharacter,
    pub(crate) rules: DamageRules,
    catalog: std::sync::Arc<dnf_pvf::equipment::Catalog>,
    equipment_rules: dnf_game::character::equipment::EquipmentRules,
    bonuses: dnf_game::character::equipment::EquipmentBonuses,
    pub(crate) effects: dnf_game::character::equipment_effects::EquipmentEffects,
    pub(crate) projection: dnf_game::character::equipment_effects::StatusProjection,
    /// 42C69D 的升级标记。绑定目标等级，避免后续资料校正误用旧通知。
    pending_level_up: Option<u8>,
}
impl ActiveCharacter {
    /// 每次创建房间实例都使用当前已结算的穿戴清单，上一房间的范围变化先从角色撤回。
    pub(crate) fn enter_equipment(&mut self, seed: u32, now: i32) -> Result<()> {
        self.player
            .runtime
            .resources
            .motions
            .set_equipment_super_armor(false, now)?;
        if self
            .projection
            .sync(&mut self.player.runtime.attributes, vec![])?
        {
            self.player.on_attributes_changed(true, false)?;
        }
        self.player.runtime.clear_object_effects()?;
        self.effects.enter(seed, now, &self.bonuses.effects);
        Ok(())
    }
    /// 区域确认前可能已经收到多次成长。旧详情只提供技能，不能覆盖更晚的等级或转职。
    pub fn enter_session(
        catalog: std::sync::Arc<dnf_pvf::equipment::Catalog>,
        archive: &dnf_pvf::Archive,
        character: &mut Character,
        data: &PlayerData,
        now_ms: i32,
    ) -> Result<Self> {
        data.apply_growth(character)?;
        let details = data
            .local_details()
            .context("local character details missing on town entry")?;
        let mut active = Self::load(
            catalog,
            archive,
            character,
            details,
            data.stats_outdated,
            now_ms,
        )?;
        let info = data.skill_info.as_ref().context("missing SKILL_INFO")?;
        if details.skills.len() == info.skills.len()
            && info
                .skills
                .iter()
                .all(|&[_, id, level]| details.skills.contains(&[id, level]))
        {
            active.player.runtime.skill_input.install_slots(info)?;
        } else {
            active.install_skill_info(archive, info)?;
        }
        Ok(active)
    }

    /// 428A3C 以完整通知为准，技能等级变化才重装指令，移动只交换管理器引用。
    pub fn install_skill_info(
        &mut self,
        archive: &dnf_pvf::Archive,
        info: &dnf_protocol::skill::SkillInfo,
    ) -> Result<()> {
        let levels: Vec<_> = info
            .skills
            .iter()
            .map(|&[_, id, level]| [id, level])
            .collect();
        self.player
            .install_skills_with_equipment(archive, &levels, &self.bonuses.common.skills)?;
        self.player.runtime.skill_input.install_slots(info)
    }

    /// 首次安装网络属性后初始化当前 HP/MP；后续通知必须走 install_details。
    pub fn enter(
        catalog: std::sync::Arc<dnf_pvf::equipment::Catalog>,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        now_ms: i32,
    ) -> Result<Self> {
        Self::load(catalog, archive, character, details, false, now_ms)
    }

    /// 所有入场路径都在确定最后一份有效属性后才初始化当前 HP 和 MP。
    fn load(
        catalog: std::sync::Arc<dnf_pvf::equipment::Catalog>,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        stats_outdated: bool,
        now_ms: i32,
    ) -> Result<Self> {
        let equipment_rules = dnf_game::character::equipment::EquipmentRules::load(archive)?;
        let bonuses =
            equipment_rules.collect(archive, &catalog, character.job, &details.equipment)?;
        let mut result = Self {
            actor_id: details.actor_id,
            pending_level_up: None,
            player: PlayerCharacter::load_job(
                archive,
                character.job,
                [0.; 3],
                bonuses.weapon_kind,
                now_ms,
                character.level.try_into()?,
                character.grow_type(),
            )?,
            rules: DamageRules::load(archive)?,
            equipment_rules,
            effects: Default::default(),
            projection: Default::default(),
            bonuses,
            catalog,
        };
        let (_, doc) = dnf_pvf::character::Document::for_job(archive, character.job)?;
        if stats_outdated {
            ensure!(
                details.stats.raw.get(82) == Some(&100),
                "unsupported stamina modifier"
            );
        } else {
            result.player.runtime.attributes = CharacterAttributes::from_wire(
                &doc,
                character.level.try_into()?,
                character.grow_type(),
                &details.stats.raw,
            )?;
        }
        result.install_effect(archive, details, &doc)?;
        result
            .bonuses
            .install_attacks(&mut result.player.runtime.resources);
        result
            .bonuses
            .apply(&mut result.player.runtime.attributes)?;
        result
            .bonuses
            .install_modifiers(&mut result.player.skill_environment.modifier);
        result.player.install_skills_with_equipment(
            archive,
            &details.skills,
            &result.bonuses.common.skills,
        )?;
        result.player.on_attributes_changed(false, false)?;
        // 原 51F090 安装对象类型与 UID；4DF48B..4DF4A2 使用 0x111，频道角色 UID 沿用详细通知身份。
        result.player.runtime.network_identity = Some([0x111, details.actor_id]);
        result.player.skill_environment.network_identity = result.player.runtime.network_identity;
        result.player.runtime.hp = initial_hp(&result.player.runtime.attributes)?;
        result.player.usage.mp =
            MpState::initialized(result.player.runtime.attributes.integer("[mp max]")?);
        Ok(result)
    }
    /// 在当前穿戴中查询实际显示的展开动画来源，卸下时清除上一件的声音和触发记录。
    fn install_effect(
        &mut self,
        archive: &dnf_pvf::Archive,
        details: &CharacterDetails,
        doc: &dnf_pvf::character::Document,
    ) -> Result<()> {
        let mut source = None;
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
        self.player
            .avatar_effect
            .install(archive, &mut self.player.runtime, source, doc)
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
        let mut attributes = CharacterAttributes::from_wire(
            &document,
            character.level.try_into()?,
            character.grow_type(),
            &details.stats.raw,
        )?;
        let bonuses = self.equipment_rules.collect(
            archive,
            &self.catalog,
            character.job,
            &details.equipment,
        )?;
        bonuses.apply(&mut attributes)?;
        bonuses.install_modifiers(&mut self.player.skill_environment.modifier);
        self.player.install_skills_with_equipment(
            archive,
            &details.skills,
            &bonuses.common.skills,
        )?;
        self.player
            .change_weapon(archive, &document, bonuses.weapon_kind)?;
        self.install_effect(archive, details, &document)?;
        bonuses.install_attacks(&mut self.player.runtime.resources);
        self.projection.rebase(&mut attributes)?;
        self.effects.install(&bonuses.effects);
        self.bonuses = bonuses;
        self.player.runtime.level = attributes.level;
        self.player.runtime.attributes = attributes;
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
        let level = character.level.try_into()?;
        let growth = character.grow_type();
        let current = &self.player.runtime.attributes;
        if (current.level, current.grow_type) != (level, growth) {
            let mut attributes = self
                .player
                .runtime
                .growth_attributes(archive, level, growth)?;
            self.bonuses.apply(&mut attributes)?;
            self.projection.rebase(&mut attributes)?;
            self.player.apply_growth_attributes(attributes)?;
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
    /// 原公共状态帧独立于城镇虚拟角色的运动与绘制；仅数值变化要求重建界面。
    pub fn update(&mut self, now_ms: i32) -> Result<bool> {
        let before = (self.player.runtime.hp, self.player.usage.mp.value);
        self.player.runtime.update_status(
            now_ms,
            &mut self.player.usage.mp,
            &mut self.player.skill_environment,
        )?;
        Ok(before != (self.player.runtime.hp, self.player.usage.mp.value))
    }
    /// 对等通知按完整对象身份进入已有公共消费者；未知对象不污染本机数值。
    pub fn receive(&mut self, opcode: u16, body: &[u8]) -> Result<bool> {
        match opcode {
            peer::SET_HP => {
                let packet = peer::HpPacket::decode_body(body)?;
                if self.player.runtime.network_identity != Some(packet.identity) {
                    return Ok(false);
                }
                self.player.runtime.receive_hp(&packet)?;
            }
            peer::SET_MP => {
                let packet = peer::MpPacket::decode_body(body)?;
                if self.player.runtime.network_identity != Some(packet.identity) {
                    return Ok(false);
                }
                self.player.receive_mp(&packet)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 控制端公共请求产生的 HP/MP 输出交给真实对等传输；接收写入不生成这些输出。
    pub fn drain_notifications(&mut self) -> Vec<dnf_protocol::nudp::PeerMessage> {
        use dnf_game::character::{hp::HpOutput, player_skill_environment::PlayerSkillOutput};
        let mut packets = Vec::new();
        for output in self.player.runtime.hp_outputs.drain(..) {
            if let HpOutput::Synchronize(packet) = output {
                packets.push(dnf_protocol::nudp::PeerMessage {
                    kind: 1,
                    opcode: peer::SET_HP,
                    body: packet.encode_body(),
                });
            }
        }
        for output in self.player.skill_environment.outputs.drain(..) {
            if let PlayerSkillOutput::Mp(packet) = output {
                packets.push(dnf_protocol::nudp::PeerMessage {
                    kind: 1,
                    opcode: peer::SET_MP,
                    body: packet.encode_body(),
                });
            }
        }
        packets
    }
}
