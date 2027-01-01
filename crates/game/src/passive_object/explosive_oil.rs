//! CNExplosiveOil、CNOlreksExplosiveOil、CNBentinckExplosiveOil 共用 6B8340、6B83A0 和 6B7FC0。
use super::*;
use crate::global::animation::IsEnd;
use crate::{action::Key, combat::damage::AttackerDamageProperties};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};

pub(super) struct Definition {
    clip: AttachedClip,
    first: Option<(Arc<ObjectDefinition>, i32)>,
    children: Vec<(Arc<ObjectDefinition>, i32)>,
}
impl Definition {
    /// 6B8340 读取五个整数。6B8033、6B8113 先判断编号，只有其余油迹才使用 6B81A4 的随机表。
    pub(super) fn load(
        pvf: &Archive,
        index: u32,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Self> {
        let [_, modulus, blast, fire, small, ..] = *doc.int_data.as_slice() else {
            anyhow::bail!("missing explosive oil parameters")
        };
        ensure!(modulus > 1, "invalid explosive oil count");
        let child =
            |id, level| Ok::<_, anyhow::Error>((Arc::new(ObjectDefinition::load(pvf, id)?), level));
        let (first, children) = match index {
            50755 => (Some(child(40009, blast)?), vec![child(40003, fire)?]),
            50756 => (None, vec![child(8176, small)?]),
            _ => (
                None,
                vec![
                    child(40002, blast)?,
                    child(40003, fire)?,
                    child(40006, small)?,
                ],
            ),
        };
        Ok(Self {
            clip: AttachedClip::load(
                pvf,
                owner,
                doc.string_data
                    .first()
                    .context("missing explosive oil animation")?,
                0,
                0,
            )?,
            first,
            children,
        })
    }

    /// 控制端先发独立爆炸再发地火，接收端用同一表核对顺序和数量。
    fn accepts(
        &self,
        received: usize,
        maximum: usize,
        packet: &StationaryObjectPacket<0>,
    ) -> Option<Arc<ObjectDefinition>> {
        let list = if received < usize::from(self.first.is_some()) {
            self.first.as_slice()
        } else if received < maximum + usize::from(self.first.is_some()) {
            self.children.as_slice()
        } else {
            return None;
        };
        list.iter()
            .find(|(d, level)| d.index == u32::from(packet.index) && *level == packet.parameter)
            .map(|(d, _)| d.clone())
    }
}

impl factory::Class {
    /// 基类和两个派生类使用同一个受击、绘制、计时和移除回调。
    fn explosive_oil(&self) -> Option<&Definition> {
        match self {
            Self::CNExplosiveOil(def)
            | Self::CNOlreksExplosiveOil(def)
            | Self::CNBentinckExplosiveOil(def) => Some(def),
            _ => None,
        }
    }
}
#[derive(Default)]
pub(super) struct State {
    /// 4AA360 建立时保存直接父对象是否为无投放者的油迹，油迹注销后仍按场地攻击判交。
    pub(super) field: bool,
    creator: Option<Identity>,
    master: Option<Key>,
    stats: Option<AttackerDamageProperties>,
    pending: bool,
    accepted: usize,
}
impl State {
    /// 6B83E0 清除投放者之后由油迹直接创建的爆炸和地火，不再算作投手的攻击。
    pub(super) fn from_parent(parent: Option<&PassiveObject>) -> Self {
        Self {
            field: parent
                .is_some_and(|o| matches!(o.definition.class, factory::Class::CNExplosiveOil(_))),
            ..Default::default()
        }
    }
}
impl PassiveObject {
    /// 6B8480、6B8540 保存原创建者，6B7F90 在其注销后清引用，点火者不能替代投放者。
    pub(crate) fn refresh_oil_creator(
        &mut self,
        creator: Identity,
        present: bool,
        stats: &AttackerDamageProperties,
    ) {
        if self.is_explosive_oil() && self.oil.creator == Some(creator) {
            self.oil.stats = Some(stats.clone());
            if !present {
                self.oil.creator = None;
                if self.master == self.oil.master {
                    self.master = None;
                }
                self.oil.master = None;
            }
        }
    }
    /// 油迹只点燃一次，源攻击的重复 13 不创建第二批物件。
    pub(crate) fn oil_ignited(&self) -> bool {
        self.class_emitted
    }

    /// RTTI 对应的可点燃目标，与是否有 HP 声明无关。
    pub(crate) fn is_explosive_oil(&self) -> bool {
        self.definition.class.explosive_oil().is_some()
    }

    /// 6B83A0 只接受火属性接触，伤害倍率为零；6B7FC0 对 STUCK 也不另设分支。
    pub(crate) fn explosive_oil_contact(&mut self, fire: bool) -> Option<()> {
        self.definition.class.explosive_oil()?;
        if fire && !self.class_emitted {
            self.class_emitted = true;
            self.oil.pending = true;
        }
        Some(())
    }
    /// 6B83E0 不写 +89C，两个派生类 6B8480、6B8540 才保存投放者。显示 ANI 独立于受击主体。
    pub(super) fn start_explosive_oil(&mut self, now: i32) -> Result<()> {
        let Some(p) = self.definition.class.explosive_oil() else {
            return Ok(());
        };
        self.oil.master = match self.definition.class {
            factory::Class::CNExplosiveOil(_) => None,
            _ => self.master,
        };
        self.oil.creator = self.oil.master.and_then(|key| match key {
            Key::Character(id) | Key::Monster(id) => Some(id),
            _ => self
                .scene
                .iter()
                .find(|c| c.key == key)
                .and_then(|c| c.network),
        });
        // 51C602 先遍历全场的 +1C。油迹的 +190（6B82A0）在这一遍绘制 +880，
        // 51C629 才画角色和物件主体。保留 OBJ 的普通层与 Dummy 的受击框。
        p.clip.addCustomAnimation(&mut self.attached, now, true)?;
        if matches!(
            self.definition.class,
            factory::Class::CNBentinckExplosiveOil(_)
        ) {
            self.team = Some(100);
        } else {
            self.team = Some(201);
            self.master = None;
            // 普通油迹清 +528 后仍保留对象表所属角色，供后继按实例键继承队伍。
            if matches!(
                self.definition.class,
                factory::Class::CNOlreksExplosiveOil(_)
            ) {
                self.owner = None;
            }
        }
        self.attack_enabled = false;
        self.damage_box_enabled = true;
        Ok(())
    }

    /// 6B820E 通过本体 +2CC 调用 4FA8F0。4FA927 将方向 4 换成当前朝向，并在 4FA973 翻转 X。
    fn oil_direction(&self) -> ObjectDirection {
        if matches!(self.definition.class, factory::Class::CNExplosiveOil(_)) {
            self.motion.right.into()
        } else {
            ObjectDirection::Neutral
        }
    }
    /// 4A771B 再调一次 +190。6B82A0 忽略阶段，重用 4A7513 已绘制的 +880，淡出时两次混合均可见。
    pub fn ground_overlay(&self) -> Option<&AttachedAnimation> {
        let oil = self.definition.class.explosive_oil()?;
        self.attached
            .iter()
            .find(|a| a.ground && oil.clip.owns(&a.clock))
    }

    /// 6B82E0 在显示 ANI 结束时移除；远端等待原 17，以保留到包前的点燃来源。
    pub(super) fn advance_explosive_oil(&mut self) -> Result<()> {
        if self.is_explosive_oil()
            && !self.remote
            && self.attached.first().is_some_and(|a| IsEnd(&a.clock))
        {
            self.destroy()?;
        }
        Ok(())
    }
}
impl ObjectWorld {
    /// 6B8041 先投独立爆炸，随后抽取地火数量。固定种类只抽 Y 和 X，6B81F2 的随机表另抽种类。
    pub(super) fn create_oil_children(&mut self, now: i32) -> Result<()> {
        if self.remote {
            return Ok(());
        }
        let mut children = vec![];
        for o in &mut self.instances {
            let Some(def) = o.definition.class.explosive_oil() else {
                continue;
            };
            if o.remote || !std::mem::take(&mut o.oil.pending) || o.dead {
                continue;
            }
            let d = &o.definition.document.int_data;
            let [x, y, z] = o.position();
            let creator = o.oil.creator.or(o.peer_id);
            let master = o.oil.master.unwrap_or(o.candidate().key);
            let direction = o.oil_direction();
            let mut draw = || {
                crate::random::next_time_random(
                    None,
                    &mut o.random,
                    &mut crate::character::damage::system_milliseconds,
                )
            };
            let mut emit = |(child, level): &(Arc<ObjectDefinition>, i32), dy: i32, dx: i32| {
                children.push((
                    creator,
                    master,
                    o.peer_id,
                    child.clone(),
                    *level,
                    [
                        x + if direction == ObjectDirection::Left {
                            -dx
                        } else {
                            dx
                        },
                        y + dy,
                        z,
                    ],
                    direction,
                    o.oil.stats.clone(),
                ));
            };
            if let Some(first) = &def.first {
                emit(first, draw() as i32 % 60 - 30, draw() as i32 % 80 - 40);
            }
            let count = draw() as i32 % (d[1] - 1) + d[0];
            for _ in 0..count {
                let kind = if def.children.len() == 1 {
                    0
                } else {
                    draw() as usize % def.children.len()
                };
                emit(
                    &def.children[kind],
                    draw() as i32 % 60 - 30,
                    draw() as i32 % 80 - 40,
                );
            }
            o.destroy()?;
        }
        for (creator, master, controller, definition, level, position, direction, stats) in children
        {
            let master = Some(master);
            let id = if let (Some(parent), Some(control)) = (creator, controller) {
                crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(
                    self,
                    parent,
                    control[0],
                    ObjectSpawn {
                        definition,
                        level,
                        master,
                    },
                    position,
                    direction,
                    now,
                )?
            } else {
                self.stationary_with_binding(
                    ObjectSpawn {
                        definition,
                        level,
                        master,
                    },
                    position,
                    direction == ObjectDirection::Right,
                    now,
                    None,
                )?
            };
            if let Some(stats) = stats {
                self.instances
                    .iter_mut()
                    .find(|o| o.id == id)
                    .unwrap()
                    .inherit_monster(&stats);
            }
        }
        Ok(())
    }
    /// 使用 +89C 保存的投放者，控制端 15 的坐标、种类、等级和上限由同一油迹验证。
    pub(crate) fn receive_oil_child(
        &mut self,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if !self.remote
            || p.identity[1] == u16::MAX
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some((at, definition)) = self.instances.iter().enumerate().find_map(|(i, o)| {
            let def = o.definition.class.explosive_oil()?;
            if o.dead
                || !o.remote
                || o.oil.creator.or(o.peer_id) != p.owner
                || o.oil_direction() != p.direction
                || o.peer_id.is_none_or(|id| id[0] != p.identity[0])
            {
                return None;
            }
            let [x, y, z] = o.position();
            let [px, py, pz] = p.position.map(i32::from);
            let dx = if p.direction == ObjectDirection::Left {
                x - px
            } else {
                px - x
            };
            if !(-40..40).contains(&dx) || !(-30..30).contains(&(py - y)) || pz != z {
                return None;
            }
            let d = &o.definition.document.int_data;
            let maximum = usize::try_from(d[0] + d[1] - 2).ok()?;
            def.accepts(o.oil.accepted, maximum, p)
                .map(|child| (i, child))
        }) else {
            return Ok(false);
        };
        let o = &mut self.instances[at];
        o.class_emitted = true;
        o.oil.accepted += 1;
        let master = o.oil.master.unwrap_or(o.candidate().key);
        let stats = o.oil.stats.clone();
        self.stationary(
            ObjectSpawn {
                definition,
                level: p.parameter,
                master: Some(master),
            },
            p.position.map(i32::from),
            p.direction == ObjectDirection::Right,
            now,
            p.identity[0],
            Some(p.identity[1]),
        )?;
        if let Some(stats) = stats {
            self.instances.last_mut().unwrap().inherit_monster(&stats);
        }
        Ok(true)
    }
}
