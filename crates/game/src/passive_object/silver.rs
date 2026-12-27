//! 679B30、6769D0 在普通弹命中后用实际子弹作为创建者生成一次 CNTemporaryHit。
use super::temporary::CNTemporaryHitData;
use super::*;
use crate::collision::CollisionBox;
use dnf_protocol::peer::StationaryObjectPacket;

pub(super) struct Silver {
    bonus: [i32; 2],
    light: Arc<ObjectDefinition>,
    contacts: Vec<Impact>,
}

/// 677380 以弹药类型选取箭尾，普通弹与银弹只在资源上有区别。
pub(super) struct Arrow {
    clip: Arc<EffectClip>,
    direct: bool,
    /// 675F29 只在 +8FC 仍为 -1 时登记第一次位移碰撞，接收席等待 17 时保留该位置。
    pub(super) terrain: bool,
    impact: Option<([i32; 3], Option<(Identity, [i32; 3])>)>,
}

struct Impact {
    target: Identity,
    center: [i32; 3],
    bonus: i16,
}

impl PassiveObject {
    /// 677D3B 保存发射时的两个伤害参数，换枪和重装都不能改变已发射的物件。
    pub(crate) fn install_silver(&mut self, bonus: [i32; 2], light: Arc<ObjectDefinition>) {
        self.gunner_silver = Some(Box::new(Silver {
            bonus,
            light,
            contacts: Vec::new(),
        }));
        self.class_sound("R_SILVER_SHOT");
    }

    /// 679D9B 区分直接命中与弹体消失，两条路径只创建一份弩箭。
    pub(crate) fn install_arrow(&mut self, clip: Arc<EffectClip>, direct: bool) {
        self.gunner_arrow = Some(Box::new(Arrow {
            clip,
            direct,
            terrain: false,
            impact: None,
        }));
    }

    /// 675F38…675F6B 保存第一次地形碰撞点。6792E0 只允许没有地形碰撞的箭尾附着受体。
    pub(super) fn arrow_terrain(&mut self) -> bool {
        let position = self.position();
        let Some(arrow) = &mut self.gunner_arrow else {
            return false;
        };
        if arrow.direct {
            return false;
        }
        if !arrow.terrain {
            arrow.terrain = true;
            self.motion_emitters.clear();
            arrow.impact = Some((position, None));
        }
        true
    }

    /// 679C74…679F3E 先为允许附加伤害的银弹取 Z、X，再登记弩箭。STUCK 只跳过银弹。
    /// 这两步都在武器耐久和 4AA706 贯穿抽样前，不能延迟到创建子物件或受体受击后执行。
    pub(crate) fn bullet_contact(
        &mut self,
        target: Identity,
        base: [i32; 3],
        contact: CollisionBox,
        silver_categories: Option<&[usize]>,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<()> {
        if let Some(categories) = silver_categories {
            self.silver_contact(target, contact, base[1], categories, &mut random);
        }
        let mut position = self.position();
        let Some(arrow) = &mut self.gunner_arrow else {
            return Ok(());
        };
        if arrow.terrain {
            return Ok(());
        }
        if arrow.direct {
            position = contact.center();
            position[1] = base[1];
            for axis in [2, 0] {
                position[axis] += (random() % 6) as i32 - 3;
            }
        }
        arrow.impact = Some((position, Some((target, base))));
        if arrow.direct {
            self.finish_arrow(now)?;
        }
        Ok(())
    }

    /// 67924B、679DCB 发出的 ANI 拥有自己的时钟，复制弹道角并保留相对受体的位移。
    pub(super) fn finish_arrow(&mut self, now: i32) -> Result<()> {
        let x = self.position()[0];
        let Some(arrow) = &mut self.gunner_arrow else {
            return Ok(());
        };
        if let Some((position, target)) = arrow.impact.take() {
            // 679E47…679E66 的直接箭尾按双方 X 比较，重合时朝左。6792B2 的注销箭尾沿弹道。
            let right = if arrow.direct {
                target.is_some_and(|(_, base)| x < base[0])
            } else {
                self.motion.right
            };
            let mut effect = arrow.clip.independent(now, position, right)?;
            effect.animation.rotation = self.gunner_rotation.unwrap_or_default();
            if let Some((id, base)) = target {
                effect.follow_target = Some(id);
                effect.follow_offset = Some(std::array::from_fn(|i| position[i] - base[i]));
            }
            self.contact_effects.push(effect);
        }
        Ok(())
    }

    /// 679C74 成功且防御应答大于零才处理。676A85 对三类目标只加一次附加列。
    fn silver_contact(
        &mut self,
        target: Identity,
        contact: CollisionBox,
        y: i32,
        categories: &[usize],
        mut random: impl FnMut() -> u32,
    ) {
        let Some(s) = &mut self.gunner_silver else {
            return;
        };
        let mut center = contact.center();
        center[1] = y + 1;
        // 679C8D、679CBA 在 6769F1 的控制权检查之前。接收席只保存 13 中的中心供 15 校验。
        for axis in [2, 0] {
            let offset = (random() % 60) as i32 - 30;
            if !self.remote {
                center[axis] += offset;
            }
        }
        let extra = if categories.iter().any(|&id| matches!(id, 7..=9)) {
            s.bonus[1]
        } else {
            0
        };
        s.contacts.push(Impact {
            target,
            center,
            bonus: s.bonus[0].wrapping_add(extra) as i16,
        });
    }

    /// 命中回调先判断是否需要执行额外的防御查询。
    pub fn silver_bullet(&self) -> bool {
        self.gunner_silver.is_some()
    }
}

impl ObjectWorld {
    /// APC 的 13 与本体共用创建、注销队列。下一次该角色判交只允许命中已指定的目标。
    pub fn queue_silver_contact(
        &mut self,
        p: &dnf_protocol::peer::HitPacket,
        now: i32,
    ) -> Result<()> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| o.local_identity() == p.attacker && o.silver_bullet())
        else {
            return Ok(());
        };
        let mut out = Vec::new();
        self.shoot_silver_contact(i, p.target, now, &mut out)?;
        self.contact_messages.extend(out);
        Ok(())
    }

    /// 676A29 在接触时已确定坐标。十八字节主体之后是武器伤害开关和一项带符号短整数。
    pub fn shoot_silver_contact(
        &mut self,
        source: usize,
        target: Identity,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<Option<usize>> {
        let Some(o) = self.instances.get_mut(source).filter(|o| !o.remote) else {
            return Ok(None);
        };
        let parent = o.candidate();
        let Some(s) = &mut o.gunner_silver else {
            return Ok(None);
        };
        let Some(i) = s.contacts.iter().position(|c| c.target == target) else {
            return Ok(None);
        };
        let impact = s.contacts.swap_remove(i);
        let position = impact.center.map(|v| v as i16);
        let mut data = [0; 21];
        data[..18].copy_from_slice(
            &CNTemporaryHitData {
                target,
                contact: CollisionBox {
                    origin: position.map(f32::from),
                    size: [0.; 3],
                },
                reaction: false,
            }
            .encode(),
        );
        data[18] = 1;
        data[19..].copy_from_slice(&impact.bonus.to_le_bytes());
        let definition = s.light.clone();
        let index = definition.index.try_into()?;
        let i = self.install_silver_child(
            parent,
            definition,
            position,
            data,
            now,
            parent.network.map(|id| (id[0], None)),
        )?;
        if let Some(identity) = self.instances[i].peer_id {
            self.published.insert(identity);
            // 已登记对象由 retire_published 负责 17，避免 destroy 再往普通队列补一份。
            self.instances[i].action_requests = Some(Vec::new());
            out.push(
                StationaryObjectPacket {
                    owner: parent.network,
                    identity,
                    index,
                    parameter: 0,
                    position,
                    direction: parent.right.into(),
                    data,
                }
                .message(),
            );
        }
        Ok(Some(i))
    }

    /// 4FA3A0 的直接创建者保留弹体身份，15 的定点坐标和临时物件的接触框使用相同的截断结果。
    fn install_silver_child(
        &mut self,
        parent: Candidate,
        definition: Arc<ObjectDefinition>,
        position: [i16; 3],
        data: [u8; 21],
        now: i32,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<usize> {
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition,
                level: 0,
                master: Some(parent.key),
            },
            position.map(i32::from),
            parent.right,
            now,
            binding,
        )?;
        let i = self
            .instances
            .iter()
            .rposition(|o| o.id == id)
            .context("missing silver bullet contact")?;
        self.instances[i].bind_temporary_contact(&data)?;
        Ok(i)
    }

    /// 94500B 只消费已接收的父弹命中，方向、身份、目标、随机区间和弹药倍率必须都匹配。
    pub fn receive_silver(
        &mut self,
        p: &StationaryObjectPacket<21>,
        network: u16,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| o.peer_id.is_some() && o.peer_id == p.owner && o.silver_bullet())
        else {
            return Ok(None);
        };
        let o = &self.instances[i];
        let parent = o.candidate();
        let s = o.gunner_silver.as_ref().unwrap();
        let shot = CNTemporaryHitData::decode(&p.data[..18])?;
        if !o.remote
            || p.parameter != 0
            || u32::from(p.index) != s.light.index
            || p.identity[0] != network
            || p.identity[1] == u16::MAX
            || o.local_identity()[0] != network
            || p.direction != parent.right.into()
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
            || shot.contact.origin != p.position.map(f32::from)
            || shot.contact.size != [0.; 3]
            || p.data[16..19] != [0, 0, 1]
        {
            return Ok(Some(false));
        }
        // 679C74 的 X、Z 来自父弹 13 的接触框。Y 取控制端当时的受体位置，观察端可能已移动。
        // 先校验定点 15 与其尾部三轴全等，再由 accepts_temporary_hit 比对子 13 的完整量化接触。
        let Some(n) = s.contacts.iter().position(|hit| {
            hit.target == shot.target
                && hit.bonus.to_le_bytes() == p.data[19..]
                && [0, 2]
                    .into_iter()
                    .all(|a| (-30..30).contains(&p.position[a].wrapping_sub(hit.center[a] as i16)))
        }) else {
            return Ok(Some(false));
        };
        let definition = s.light.clone();
        let old = std::mem::replace(&mut self.remote, true);
        let result = self.install_silver_child(
            parent,
            definition,
            p.position,
            p.data,
            now,
            Some((network, Some(p.identity[1]))),
        );
        self.remote = old;
        result?;
        self.instances[i]
            .gunner_silver
            .as_mut()
            .unwrap()
            .contacts
            .swap_remove(n);
        Ok(Some(true))
    }
}
