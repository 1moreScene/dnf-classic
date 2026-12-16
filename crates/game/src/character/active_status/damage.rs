//! 526D10、527C00、5274A0 生成的即时攻击。参数由控制端给出，攻击类别和反馈仍由 OBJ/ATK 决定。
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
        contact: CollisionBox,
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
    pub const LIGHTNING: u16 = 0xb3b2;
    pub const STONE: u16 = 0xbb8b;
    pub const BURN: u16 = 0xbba7;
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
        let a = origin.position();
        let b = target.position();
        let dx = f64::from(a[0]) - f64::from(b[0]);
        let dy = f64::from(a[1]) - f64::from(b[1]);
        Ok(dx * dx + dy * dy < 200. * 200.)
    }
    /// 6BE920 以目标身份和六个有符号短整数保存接触框。
    pub fn packet(self, target: &CharacterRuntime) -> Result<StatusObjectPacket> {
        let [x, y, z] = target.position();
        let mut contact = [x as i16, y as i16, (z + target.height / 2) as i16, 0, 0, 0];
        let (index, parameter, owner) = match self {
            Self::Lightning {
                damage,
                attacker,
                contact: c,
            } => {
                for (item, value) in contact.iter_mut().zip(c.origin.into_iter().chain(c.size)) {
                    *item = truncate_i32(f64::from(value)) as i16;
                }
                (Self::LIGHTNING, damage, Some(attacker))
            }
            Self::Stone { damage, owner } => (Self::STONE, damage, owner),
            Self::Burn { damage, .. } => (Self::BURN, damage, None),
        };
        let position = if index == Self::LIGHTNING {
            [contact[0], contact[1], contact[2]]
        } else {
            [0; 3]
        };
        Ok(StatusObjectPacket {
            index,
            parameter,
            owner,
            target: target.network_identity.context("no target")?,
            identity: [0; 2],
            contact,
            position,
        })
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
            matches!(packet.index, Self::LIGHTNING | Self::STONE | Self::BURN)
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
        obj.attack
            .as_mut()
            .context("status attack without ATK")?
            .damage = packet.parameter as f32;
        Ok(obj)
    }
}
