//! 69F610、5FB300。五个墙体保留独立的场景槽位，命中历史和受击耐久归同一管理器。
use super::*;

impl PassiveObject {
    /// 待发判断按所在世界的控制权；真正构造时还需复核本件的控制权和父身份。
    pub(in crate::passive_object) fn pending_wall_piece(&self, remote: bool) -> bool {
        self.definition.index == u32::from(ObjectWorld::ICE_WALL_PIECE)
            && !remote && !self.dead && self.peer_id.is_none()
    }
}

const PARTS: [(i32, i32, bool); 5] = [
    (90, 0, true),
    (10, 1, true),
    (165, 1, false),
    (-60, 2, true),
    (-120, 2, false),
];

/// 4A6AD0 与 4A6B00 先截断三角分量，再将纵轴乘场景的纵深百分比。
fn placement(pos: [i32; 3], outer: i32, n: usize) -> ([i32; 3], i32, bool) {
    let (angle, level, right) = PARTS[n];
    let radians = crate::global::math::ToRadian(angle.rem_euclid(360) as f64);
    let distance = (outer - 20) as f32;
    (
        [
            pos[0] + (crate::global::math::Cos(radians) as f32 * distance) as i32,
            pos[1] + (crate::global::math::Sin(radians) as f32 * distance) as i32 * 29 / 100,
            0,
        ],
        level,
        right,
    )
}

impl PassiveObject {
    /// 69F8B0 四个 WORD 后接持续时间和 HP 的 DWORD，最后两列各占 WORD。
    pub(super) fn install_wall(&mut self, data: &[u8]) -> Result<()> {
        ensure!(data.len() == 20, "invalid wall parameters");
        let word = |n: usize| i32::from(u16::from_le_bytes([data[n], data[n + 1]]));
        let hp = i32::from_le_bytes(data[12..16].try_into()?);
        let duration = i32::from_le_bytes(data[8..12].try_into()?);
        let outer = word(2);
        self.hp = Some(hp);
        self.mage_storm = Some(Box::new(StormObject::Manager {
            inner: word(0),
            outer,
            height: word(4),
            fire: word(6),
            hp,
            duration,
            slow: [word(16), word(18)],
            aura: aura(outer, word(16)),
            created: 0,
            history: Default::default(),
        }));
        Ok(())
    }
    /// 5FB3C0 倒数三百毫秒的透明度同时作用于主体和附层。
    pub(in crate::passive_object) fn wall_alpha(&self) -> Option<u8> {
        let StormObject::Piece { fade: Some(at), .. } = self.mage_storm.as_deref()? else {
            return None;
        };
        Some(crate::random::interpolate_range(255., 0., self.last.wrapping_sub(*at), 300) as u8)
    }
    /// 69F806 对友方只检查内圈，墙体消失或耐久归零时立即停止保护。
    pub(crate) fn ice_wall_area(&self) -> Option<([i32; 3], i32, i32)> {
        let StormObject::Manager { inner, height, .. } = self.mage_storm.as_deref()? else {
            return None;
        };
        (!self.dead && self.hp.is_some_and(|v| v > 0)).then_some((self.position(), *inner, *height))
    }
    /// 69F9D0 火属性将对象受伤倍率改为第四项静态值，其他属性沿用百分之一百。
    pub(crate) fn wall_damage_percent(&self, attack: &AttackInfo) -> i32 {
        if let Some(StormObject::Manager { fire, .. }) = self.mage_storm.as_deref()
            && attack.elemental_properties.contains(&0)
        {
            *fire
        } else {
            100
        }
    }
    /// 管理器的耐久来自创建包，不读取无耐久的子墙 OBJ。
    pub(in crate::passive_object) fn wall_hp(&self) -> Option<i32> {
        if let Some(StormObject::Manager { hp, .. }) = self.mage_storm.as_deref() {
            Some(*hp)
        } else {
            None
        }
    }
}

impl ObjectWorld {
    pub(crate) const ICE_WALL_PIECE: u16 = 23022;

    /// 4FA3A0 从管理器取得子物件的创建者，五槽共享父攻击与历史，受击框仍由各自的原 ANI 提供。
    fn wall_piece(
        &mut self,
        parent: u32,
        n: usize,
        peer: Option<[u16; 2]>,
        now: i32,
    ) -> Result<()> {
        let manager = self
            .instances
            .iter_mut()
            .find(|o| o.id == parent)
            .context("missing wall manager")?;
        let factory::Class::Storm(d) = &manager.definition.class else {
            anyhow::bail!("invalid wall creator")
        };
        let definition = d.wall.clone().context("missing wall piece")?;
        let master = manager.candidate().key;
        let center = manager.position();
        let attack = manager.attack.clone();
        let piercing = manager.piercing_power;
        let Some(StormObject::Manager {
            outer,
            created,
            history,
            ..
        }) = manager.mage_storm.as_deref_mut()
        else {
            anyhow::bail!("invalid wall manager")
        };
        let (position, level, right) = placement(center, *outer, n);
        let history = history.clone();
        *created |= 1 << n;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition,
                level,
                master: Some(master),
            },
            position,
            right,
            now,
            peer.map(|[net, id]| (net, Some(id))),
        )?;
        let piece = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing wall body")?;
        piece.mage_storm = Some(Box::new(StormObject::Piece { parent, fade: None }));
        piece.attack = attack;
        piece.attack_enabled = true;
        piece.piercing_power = piercing;
        piece.bind_collision_history(history);
        Ok(())
    }
    /// 同帧生成时父物件的网络号在本次发布中才分配，必须在父包已入队后再读取。
    pub(crate) fn publish_wall_piece(&mut self, i: usize) {
        let o = &self.instances[i];
        if !o.pending_wall_piece(o.remote) {
            return;
        }
        let Some(StormObject::Piece { parent, .. }) = o.mage_storm.as_deref() else {
            return;
        };
        let Some(owner) = self
            .instances
            .iter()
            .find(|m| m.id == *parent)
            .and_then(|m| m.peer_id)
        else {
            return;
        };
        let p = StationaryObjectPacket {
            owner: Some(owner),
            identity: [u16::MAX, 0],
            index: ObjectWorld::ICE_WALL_PIECE,
            parameter: o.level,
            direction: o.motion.right.into(),
            position: o.position().map(|n| n as i16),
            data: [],
        };
        self.instances[i].stationary_creation =
            Some(Box::new(StationaryCreation::Additional(p, Vec::new())));
    }
    /// 69F610 仅控制席创建。首次查不到父物件时冻结子对象攻击并开始淡出，过图由场景统一回收。
    pub(in crate::passive_object) fn update_wall_children(&mut self, now: i32) -> Result<()> {
        let mut owners = Vec::new();
        for (slot, o) in self.instances.iter_mut().enumerate() {
            if let Some(StormObject::Manager {
                created, duration, ..
            }) = o.mage_storm.as_deref()
                && !o.dead
                && now.wrapping_sub(o.motion.spawn.at) < *duration
                && o.hp.is_some_and(|hp| hp > 0)
            {
                o.body_boxes.clear();
                owners.push((o.id, *created, o.remote, slot));
            }
        }
        for &(parent, mask, remote, _) in &owners {
            if !remote {
                for n in 0..PARTS.len() {
                    if mask & (1 << n) == 0 {
                        self.wall_piece(parent, n, None, now)?;
                    }
                }
            }
        }
        for i in 0..self.instances.len() {
            let Some(StormObject::Piece { parent, fade: None }) =
                self.instances[i].mage_storm.as_deref()
            else {
                continue;
            };
            let parent = *parent;
            let Some(&(_, _, _, slot)) = owners.iter().find(|(id, _, _, _)| *id == parent) else {
                let o = &mut self.instances[i];
                o.attack_enabled = false;
                o.mage_storm = Some(Box::new(StormObject::Piece {
                    parent,
                    fade: Some(now),
                }));
                continue;
            };
            // 5FB380 在各墙体动画已经推进后换算为父物件坐标。沿用父对象的框表，避免逐块临时分配。
            let [manager, piece] = self
                .instances
                .get_disjoint_mut([slot, i])
                .context("invalid wall linkage")?;
            let origin = manager.position();
            let right = manager.motion.right;
            let pos = piece.position();
            for mut b in piece.damage_boxes().iter().copied() {
                if !piece.motion.right {
                    b[0] = -b[0] - b[3];
                }
                for k in 0..3 {
                    b[k] += pos[k] - origin[k];
                }
                if !right {
                    b[0] = -b[0] - b[3];
                }
                manager.body_boxes.push(b);
            }
        }
        Ok(())
    }
    /// 23022 不接受独立创建。父管理器需为同席的活动远端对象，角度、朝向和槽号共同去重。
    pub(crate) fn receive_wall_piece(
        &mut self,
        p: StationaryObjectPacket<0>,
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if p.index != ObjectWorld::ICE_WALL_PIECE
            || !p.direction.horizontal()
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner.is_none()
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(o) = self
            .instances
            .iter()
            .find(|o| o.remote && !o.dead && o.peer_id == p.owner)
        else {
            return Ok(false);
        };
        let Some(StormObject::Manager { created, outer, .. }) = o.mage_storm.as_deref() else {
            return Ok(false);
        };
        let Some(n) = (0..PARTS.len()).find(|n| {
            *created & (1 << n) == 0
                && placement(o.position(), *outer, *n)
                    == (
                        p.position.map(i32::from),
                        p.parameter,
                        p.direction.initial_right(),
                    )
        }) else {
            return Ok(false);
        };
        self.wall_piece(o.id, n, Some(p.identity), now)?;
        Ok(true)
    }
}
