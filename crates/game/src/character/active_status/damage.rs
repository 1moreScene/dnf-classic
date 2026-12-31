//! 526D10、527C00、5274A0 生成的即时攻击。参数由控制端给出，攻击类别和反馈仍由 OBJ/ATK 决定。
use crate::global::attack::{SetCurrentAttackPower, SetCurrentAttackeDamageAct};
use crate::{
    character::runtime::CharacterRuntime,
    collision::CollisionBox,
    numeric::truncate_i32,
    passive_object::{ObjectDefinition, ObjectWorld, PassiveObject},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StatusObjectPacket;

#[derive(Clone, Copy, Debug)]
pub enum StatusAttack {
    Lightning {
        damage: i32,
        attacker: [u16; 2],
        position: [i16; 3],
        contact: [i16; 6],
    },
    Stone {
        damage: i32,
        owner: Option<[u16; 2]>,
    },
    Burn {
        damage: i32,
        filter_team: bool,
    },
}
impl StatusAttack {
    /// 8122A0、80E020、812B20 使用同一即时命中正文，模板仍由原工厂决定。
    pub fn native(index: u16) -> bool { matches!(index,42003..=42006|48011|30312) }
    /// 527DE4、527FD9 在目标中心生成石化破碎，创建坐标与接触框尺寸均为零。
    /// 8122A0 的无属性反伤同为 48011，使用受击位置并保留原接触框尺寸。
    pub fn stone_expiration(packet: &StatusObjectPacket) -> bool {
        packet.index == Self::STONE && packet.position == [0; 3] && packet.contact[3..] == [0; 3]
    }
    /// 6C1FD0 的无反应临时命中。
    pub const REVENGE: u16 = 0xbbaa;
    pub const ABSOLUTE: u16 = 0xbbd1;
    /// 46D338 和 46E4F8 通过 2D 交付一次，玩家、APC 和怪物使用相同模板。
    pub fn equipment(index:u16)->bool { index==Self::ABSOLUTE || Self::THORN.contains(&index) }
    /// D20514 按属性编号查表，第五项也供没有元素的反伤使用。
    pub const THORN: [u16; 5] = [0xbbc2, 0xbbc1, 0xbbc3, 0xbbc4, 0xbbc5];
    /// 46E4D7 对每种属性创建一个对象，属性数越界时不发射。
    pub fn thorn(args: &[i32], percent: i32) -> Vec<(u16, i32)> {
        let [_, damage, count, tail @ ..] = args else {
            return Vec::new();
        };
        if !(0..4).contains(count) || tail.len() != *count as usize + 1 {
            return Vec::new();
        }
        let value = truncate_i32(f64::from(*damage) * f64::from(percent) * f64::from(0.01_f32));
        if value <= 0 {
            return Vec::new();
        }
        if *count == 0 {
            return vec![(Self::THORN[4], value)];
        }
        tail[..*count as usize]
            .iter()
            .filter_map(|&index| Self::THORN.get(index as usize).map(|&id| (id, value)))
            .collect()
    }
    pub const LIGHTNING: u16 = 0xb3b2;
    pub const STONE: u16 = 0xbb8b;
    pub const BURN: u16 = 0xbba7;
    /// 6BE920 第四参。石化破碎和反伤传 1，追加伤害、感电和灼伤传 0。
    pub fn keep_damage_reaction(index: u16) -> bool {
        index == Self::STONE || Self::THORN.contains(&index) || Self::native(index)
    }
    /// 6BE8C0 写入攻击力，6BEA3F 按本次创建参数清除反应。只修改实例的 ATK。
    pub(crate) fn configure_attack(
        packet: &StatusObjectPacket,
        attack: &mut crate::attack::AttackInfo,
    ) {
        SetCurrentAttackPower(attack, packet.parameter as f32);
        if !packet.keep_damage_reaction {
            SetCurrentAttackeDamageAct(attack, 0);
        }
    }
    /// 灼伤按第 3 参数排除同队，距离 200 和抗性 100 为开区间上界。
    pub fn affects(
        self,
        origin: &CharacterRuntime,
        target: &CharacterRuntime,
        same_team: bool,
    ) -> Result<bool> {
        let other = origin.network_identity != target.network_identity;
        let Self::Burn { filter_team, .. } = self else {
            return Ok(!other);
        };
        if !other
            || filter_team && same_team
            || target.hp.dead
            || !target.hit_enabled
            || target.attributes.integer("[burn resistance]")? >= 100
        {
            return Ok(false);
        }
        Ok(Self::in_burn_range(origin.position(), target.position()))
    }
    /// 5274A0 按地面两轴检查开区间，角色与怪物使用相同半径。
    pub fn in_burn_range(a: [i32; 3], b: [i32; 3]) -> bool {
        let dx = f64::from(a[0]) - f64::from(b[0]);
        let dy = f64::from(a[1]) - f64::from(b[1]);
        dx * dx + dy * dy < 200. * 200.
    }
    /// 527061 复制接触框后只平移副本的三轴，527119…527156 仍以原框起点创建 46002。
    pub(crate) fn lightning(
        damage: i32,
        attacker: [u16; 2],
        mut contact: CollisionBox,
        mut random: impl FnMut() -> u32,
    ) -> Self {
        let position = contact.origin.map(|v| truncate_i32(f64::from(v)) as i16);
        for axis in &mut contact.origin {
            *axis += ((random() % 60) as i32 - 30) as f32;
        }
        Self::Lightning {
            damage,
            attacker,
            position,
            contact: contact.temporary_contact(),
        }
    }

    /// 角色、APC 和怪物复用 6BE920。只有石化与灼伤需要在交付时读取受体中心。
    pub fn packet_for(
        self,
        target: [u16; 2],
        [x, y, z]: [i32; 3],
        height: i32,
    ) -> StatusObjectPacket {
        let center = || [x as i16, y as i16, (z + height / 2) as i16, 0, 0, 0];
        let (index, parameter, owner, position, contact) = match self {
            Self::Lightning {
                damage,
                attacker,
                position,
                contact,
            } => (Self::LIGHTNING, damage, Some(attacker), position, contact),
            Self::Stone { damage, owner } => (Self::STONE, damage, owner, [0; 3], center()),
            Self::Burn { damage, .. } => (Self::BURN, damage, None, [0; 3], center()),
        };
        StatusObjectPacket {
            keep_damage_reaction: Self::keep_damage_reaction(index),
            index,
            parameter,
            owner,
            target,
            identity: [0; 2],
            contact,
            position,
        }
    }

    /// 角色须先取得有效身份，远端接收已量化的创建正文，不再抽取偏移。
    pub fn packet(self, target: &CharacterRuntime) -> Result<StatusObjectPacket> {
        Ok(self.packet_for(
            target.network_identity.context("no target")?,
            target.position(),
            target.height,
        ))
    }
    /// 5F0A94 → 6BE8C0 将工厂参数写入物件自身的攻击力，立即通知的对象不参加下一帧空间碰撞。
    pub fn create(
        pvf: &dnf_pvf::Archive,
        world: &mut ObjectWorld,
        packet: &mut StatusObjectPacket,
        network: Option<u16>,
        now: i32,
    ) -> Result<PassiveObject> {
        ensure!(
            (matches!(packet.index, Self::LIGHTNING | Self::STONE | Self::BURN) || Self::native(packet.index) || Self::equipment(packet.index))
                && packet.parameter >= 0,
            "invalid status attack"
        );
        let definition = ObjectDefinition::load(pvf, packet.index.into())?;
        let id = world.create(definition.into(), packet.position.map(f32::from), true, now)?;
        let mut obj = world.instances.pop().context("missing immediate object")?;
        ensure!(obj.id == id, "immediate object mismatch");
        if let Some(network) = network {
            packet.identity = [network, id as u16];
        }
        obj.peer_id = Some(packet.identity);
        let attack = obj.attack.as_mut().context("status attack without ATK")?;
        Self::configure_attack(packet, attack);
        // 6BE920 → 6BE9D0 明确指定目标与接触框。主动施加和收到 15 后回放 13 走同一接触校验。
        if obj.temporary_hit() {
            obj.bind_temporary_contact(&packet.contact_data())?;
        }
        Ok(obj)
    }
}
