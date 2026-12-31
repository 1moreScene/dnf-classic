//! 4AC520、4AC370、4AA9E0 和 4A9ED0。受击事件与耐久状态的收发是两条独立路径。
use crate::global::object::GetYPos;
use super::*;

use crate::combat::damage_number::DamageNumber;

pub(super) struct Number {
    owner: Option<Identity>,
    display: DamageNumber,
}

impl ObjectWorld {
    /// 4AAA4B 在本机决定数字颜色。即便本帧已移除对象，也要消费该次 HP 变化。
    pub fn take_damage_numbers(
        &mut self,
        viewer: Identity,
    ) -> impl Iterator<Item = DamageNumber> + '_ {
        for obj in &mut self.instances {
            self.hp_numbers.append(&mut obj.hp_numbers);
        }
        self.hp_numbers.drain(..).map(move |mut n| {
            if n.display.flags == 0 && n.owner == Some(viewer) {
                n.display.flags = 1;
            }
            n.display
        })
    }
}

impl PassiveObject {
    /// 4083B0 读类型标志，和 4083C0 的网络域分开。
    pub(crate) fn object_flags(&self) -> u32 {
        if self.stick_attack_object() || self.definition.map_fallback {
            0x421
        } else if self.definition.document.trap || self.active_trap() {
            0x221
        } else {
            0x21
        }
    }
    /// 4AC540、4AC55D 的耐久计算前置条件。
    pub(crate) fn controls_damage(&self) -> bool {
        !self.remote && self.max_durability().is_some_and(|max| max > 0)
    }

    /// 只有控制端封送状态一，STUCK 和无正耐久的对象仍走 4AC6B0 的公共回调。
    pub fn damage_contact(
        &mut self,
        source: Option<Key>,
        amount: i32,
        _parent_alive: bool,
        contact: [i32; 3],
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        let network = source.and_then(|key| self.root_identity(key));
        self.damage_contact_from(
            source.map(|key| (key, network.unwrap_or([u16::MAX; 2]))),
            amount,
            contact,
            stuck,
            now,
        )
    }

    /// 4AC4BC → 43EE00 经 +198 逐层回溯，无父对象时返回当前物件。异常循环不借用控制者。
    fn root_identity(&self, mut key: Key) -> Option<Identity> {
        for _ in 0..=self.scene.len() {
            if let Key::Character(id) | Key::Monster(id) = key {
                return Some(id);
            }
            let node = self.scene.iter().find(|c| c.key == key)?;
            let Some(parent) = node.master else {
                return node.network;
            };
            key = parent;
        }
        None
    }

    /// +2B4 返回攻击或受击物件的根身份，当前创建者已注销时回到物件自身。
    pub(crate) fn attack_root(&self) -> Identity {
        self.master
            .and_then(|key| self.root_identity(key))
            .unwrap_or_else(|| self.local_identity())
    }

    /// 43EE00 先检查直接父对象，再沿同一场景的创建链核对根身份。
    /// 新创建的攻击物可能还没进入快照，父物件仍可在当前 MAP 表中直接匹配。
    pub(crate) fn same_attack_root(&self, source: &PassiveObject) -> bool {
        if self.master.is_none() && source.master == Some(Key::Passive(self.owner, self.id)) {
            return true;
        }
        source
            .master
            .and_then(|key| self.root_identity(key))
            .unwrap_or_else(|| source.local_identity())
            == self.attack_root()
    }

    /// ACT 保留直接的攻击者。状态一发送 +2B4 的根对象，支持尚未进入场景快照的发射物。
    pub(crate) fn damage_source(&self, obj: &PassiveObject) -> (Key, Identity) {
        let id = obj
            .master
            .and_then(|key| self.root_identity(key))
            .unwrap_or_else(|| obj.local_identity());
        (obj.candidate().key, id)
    }

    /// 4AC520 的控制端及受控端共用受击回调，分开保存 ACT 来源和网络身份。
    pub(crate) fn damage_contact_from(
        &mut self,
        attacker: Option<(Key, Identity)>,
        amount: i32,
        contact: [i32; 3],
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        if self.dead || !self.damage_box_enabled {
            return Ok(());
        }
        if self.local_grass() {
            return Ok(());
        }
        // 61F120 在 61EF80 之前执行，+274 按到达次数而非损失耐久计数。
        if self.definition.index==30534 { self.stage.tower_hits+=1; }
        if self.wall_hp().is_some() {self.class_sound("CHILLINGF_ICEWALL_HIT");}
        if !stuck && self.max_durability().is_some_and(|max| max > 0) {
            if !self.remote
                && let Some(hp) = self.hp
            {
                // 4AC5BB 在构造状态向量前直接做有符号减法。4AAA42 原样写回，包括负值。
                let remaining = hp.wrapping_sub(amount);
                let identity = attacker.map_or([u16::MAX; 2], |(_, id)| id);
                let [x, y, z] = contact;
                let args = [
                    amount,
                    remaining,
                    x,
                    y,
                    z,
                    i32::from(identity[0]),
                    i32::from(identity[1]),
                ];
                if let Some([network_id, object_id]) = self.peer_id {
                    self.messages.push(
                        dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                            network_id,
                            object_id,
                            state: super::state::DAMAGE,
                            arguments: args.to_vec(),
                        })
                        .message()?,
                    );
                }
                self.receive_damage_state(&args, now)?;
            }
            self.sound("[on damage]", None);
        }
        self.attacker = attacker.map(|(key, _)| key);
        self.event(Event::Damage, now)
    }
    /// 4AAA00 读取完整的七项后写入绝对耐久。重复状态不再减伤，也不重发命中。
    pub(super) fn receive_damage_state(&mut self, args: &[i32], now: i32) -> Result<()> {
        let &[amount, hp, x, _, z, network, object] = args else {
            anyhow::bail!("invalid passive object damage state");
        };
        let max = self.max_durability()
            .context("missing passive object HP")?;
        ensure!(
            max > 0 && hp <= max && u16::try_from(network).is_ok() && u16::try_from(object).is_ok(),
            "invalid passive object HP or attacker"
        );
        if self.wind_damage(amount, [x, args[3], z], now)? {
            return Ok(());
        }
        if self.crystal_state(amount) {
            return Ok(());
        }
        // 4AAA47 只在 HP 不同时入池，4AAA6E 取目标当前 Y 而非报文中的碰撞 Y。
        if let Some(previous) = self.hp
            && previous != hp
        {
            let id = [network as u16, object as u16];
            let key = self
                .scene
                .iter()
                .find(|c| c.network == Some(id))
                .map(|c| c.key);
            let owner = match key {
                Some(Key::Passive(_, _)) => None,
                Some(Key::Character(actor)) => Some(actor),
                None if id != [u16::MAX; 2] => Some(id),
                _ => None,
            };
            self.hp_numbers.push(Number {
                owner,
                display: DamageNumber {
                    value: amount,
                    position: [x, GetYPos(self).wrapping_add(1), z],
                    flags: if previous < hp { 4 } else { 0 },
                },
            });
        }
        if self.deflect_hp().is_some() && self.hp.is_some_and(|old|old>hp) { self.deflect_hit(now)?; }
        self.hp = Some(hp);
        self.native_hp_changed(amount)?;
        self.stage.mechanism.amount = amount;
        if self.definition.breakable.is_some() {
            return self.map_damage_state(hp, max, now);
        }
        if self.definition.index==267 && amount>0 {self.class_sound("JAIL_CRASH");}
        if hp <= 0 && (self.definition.document.hp_destroy || self.definition.index==267) {
            if self.peer_id.is_some_and(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK)
                && self.release_map(now)? {
                return Ok(());
            }
            self.destroy()?;
        }
        Ok(())
    }
}
