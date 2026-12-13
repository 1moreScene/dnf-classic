//! 正式会话活动角色所有者；界面仅借用数值，职业执行器持有唯一属性及 HP/MP。
use crate::game_ui::PlayerStatus;
use anyhow::{Context, Result, ensure};
use dnf_game::{
    character::{attributes::CharacterAttributes, hp::initial_hp},
    combat::{damage::DamageRules, mp::MpState},
    jobs::swordman::runtime::SwordmanCharacter,
};
use dnf_protocol::{
    Character, peer,
    player::{CharacterDetails, PlayerData},
};

/// 职业装载边界独立于 HUD；后续职业复用同一状态投影和正式会话生命周期。
pub struct ActiveCharacter {
    pub actor_id: u16,
    pub swordman: SwordmanCharacter,
    rules: DamageRules,
}
impl ActiveCharacter {
    /// 区域确认前可能已经收到多次成长。旧详情只提供技能，不能覆盖更晚的等级或转职。
    pub fn enter_session(
        archive: &dnf_pvf::Archive,
        character: &mut Character,
        data: &PlayerData,
        now_ms: i32,
    ) -> Result<Self> {
        data.apply_growth(character)?;
        let details = data
            .local_details()
            .context("local character details missing on town entry")?;
        Self::load(archive, character, details, data.stats_outdated, now_ms)
    }

    /// 首次安装网络属性后初始化当前 HP/MP；后续通知必须走 install_details。
    pub fn enter(
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        now_ms: i32,
    ) -> Result<Self> {
        Self::load(archive, character, details, false, now_ms)
    }

    /// 所有入场路径都在确定最后一份有效属性后才初始化当前 HP 和 MP。
    fn load(
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
        stats_outdated: bool,
        now_ms: i32,
    ) -> Result<Self> {
        ensure!(character.job == 0, "active job runtime is not implemented");
        let mut result = Self {
            actor_id: details.actor_id,
            swordman: SwordmanCharacter::load_level(
                archive,
                [0.; 3],
                0,
                now_ms,
                character.level.try_into()?,
                character.grow_type(),
            )?,
            rules: DamageRules::load(archive)?,
        };
        if stats_outdated {
            ensure!(
                details.stats.raw.get(82) == Some(&100),
                "unsupported stamina modifier"
            );
            result.swordman.install_skills(archive, &details.skills)?;
        } else {
            result.install_details(archive, character, details)?;
        }
        // 原 51F090 安装对象类型与 UID；4DF48B..4DF4A2 使用 0x111，频道角色 UID 沿用详细通知身份。
        result.swordman.runtime.network_identity = Some([0x111, details.actor_id]);
        result.swordman.skill_environment.network_identity =
            result.swordman.runtime.network_identity;
        result.swordman.runtime.hp = initial_hp(&result.swordman.runtime.attributes)?;
        result.swordman.usage.mp =
            MpState::initialized(result.swordman.runtime.attributes.integer("[mp max]")?);
        Ok(result)
    }
    /// USERINFO1 重算公共消费者；不重建执行器、恢复计时器、死亡标记或当前 HP/MP。
    pub fn install_details(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &Character,
        details: &CharacterDetails,
    ) -> Result<()> {
        ensure!(
            details.actor_id == self.actor_id,
            "local details identity mismatch"
        );
        let (_, document) = dnf_pvf::character::Document::for_job(archive, character.job)?;
        let attributes = CharacterAttributes::from_wire(
            &document,
            character.level.try_into()?,
            character.grow_type(),
            &details.stats.raw,
        )?;
        self.swordman.install_skills(archive, &details.skills)?;
        self.swordman.runtime.level = attributes.level;
        self.swordman.runtime.attributes = attributes;
        self.swordman.refresh_attributes()
    }
    /// 两类成长通知都比较等级和转职，重复身份通知不能覆盖已安装的服务器数值。
    pub fn sync_growth(
        &mut self,
        archive: &dnf_pvf::Archive,
        character: &mut Character,
        data: &PlayerData,
    ) -> Result<()> {
        data.apply_growth(character)?;
        let level = character.level.try_into()?;
        let growth = character.grow_type();
        let current = &self.swordman.runtime.attributes;
        if (current.level, current.grow_type) != (level, growth) {
            self.swordman
                .recalculate_attributes(archive, level, growth)?;
        }
        Ok(())
    }
    /// HUD、个人信息、检查点都借用职业执行器中的同一数值实例。
    pub fn status(&self) -> PlayerStatus<'_> {
        PlayerStatus {
            actor_id: self.actor_id,
            attributes: &self.swordman.runtime.attributes,
            hp: &self.swordman.runtime.hp,
            mp: &self.swordman.usage.mp,
            rules: &self.rules,
        }
    }
    /// 原公共状态帧独立于城镇虚拟角色的运动与绘制；仅数值变化要求重建界面。
    pub fn update(&mut self, now_ms: i32) -> Result<bool> {
        let before = (self.swordman.runtime.hp, self.swordman.usage.mp.value);
        self.swordman.runtime.update_status(
            now_ms,
            &mut self.swordman.usage.mp,
            &mut self.swordman.skill_environment,
        )?;
        Ok(before != (self.swordman.runtime.hp, self.swordman.usage.mp.value))
    }
    /// 对等通知按完整对象身份进入已有公共消费者；未知对象不污染本机数值。
    pub fn receive(&mut self, opcode: u16, body: &[u8]) -> Result<bool> {
        match opcode {
            peer::SET_HP => {
                let packet = peer::HpPacket::decode_body(body)?;
                if self.swordman.runtime.network_identity != Some(packet.identity) {
                    return Ok(false);
                }
                self.swordman.runtime.receive_hp(&packet)?;
            }
            peer::SET_MP => {
                let packet = peer::MpPacket::decode_body(body)?;
                if self.swordman.runtime.network_identity != Some(packet.identity) {
                    return Ok(false);
                }
                self.swordman.receive_mp(&packet)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 控制端公共请求产生的 HP/MP 输出交给真实对等传输；接收写入不生成这些输出。
    pub fn drain_notifications(&mut self) -> Vec<dnf_protocol::nudp::PeerMessage> {
        use dnf_game::character::{hp::HpOutput, player_skill_environment::PlayerSkillOutput};
        let mut packets = Vec::new();
        for output in self.swordman.runtime.hp_outputs.drain(..) {
            if let HpOutput::Synchronize(packet) = output {
                packets.push(dnf_protocol::nudp::PeerMessage {
                    kind: 1,
                    opcode: peer::SET_HP,
                    body: packet.encode_body(),
                });
            }
        }
        for output in self.swordman.skill_environment.outputs.drain(..) {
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
