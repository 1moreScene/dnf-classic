//! CNExplosiveOil、CNOlreksExplosiveOil：6B8340 / 6B8540 / 6B83A0 / 6B7FC0 的公共点燃链。
use super::*;
use crate::{action::Key, combat::damage::AttackerDamageProperties};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};

pub(super) struct Definition {
    clip: AttachedClip,
    children: [Arc<ObjectDefinition>; 3],
}
impl Definition {
    /// 原首条 string data 为显示动画；创建种类及等级顺序来自 6B81A4 的三项表。
    pub(super) fn load(pvf: &Archive, owner: &str, doc: &PassiveObjectDocument) -> Result<Self> {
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
            children: [
                ObjectDefinition::load(pvf, 40002)?.into(),
                ObjectDefinition::load(pvf, 40003)?.into(),
                ObjectDefinition::load(pvf, 40006)?.into(),
            ],
        })
    }
}
#[derive(Default)]
pub(super) struct State {
    creator: Option<Identity>,
    master: Option<Key>,
    stats: Option<AttackerDamageProperties>,
    pending: bool,
    accepted: usize,
}
impl PassiveObject {
    /// 6B8540 保存原创建者，6B7F90 在其注销后清引用；点火者不能替代投放者。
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
        matches!(
            self.definition.class,
            factory::Class::CNOlreksExplosiveOil(_)
        )
    }

    /// 6B83A0 只接受火属性接触，伤害倍率为零；6B7FC0 对 STUCK 也不另设分支。
    pub(crate) fn explosive_oil_contact(&mut self, fire: bool) -> Option<()> {
        if !matches!(
            self.definition.class,
            factory::Class::CNOlreksExplosiveOil(_)
        ) {
            return None;
        }
        if fire && !self.class_emitted {
            self.class_emitted = true;
            self.oil.pending = true;
        }
        Some(())
    }
    /// 6B8540 保存原创建者后清当前创建者并设置队伍 201，显示使用独立 ANI，不能从 Dummy 的透明主体推测寿命。
    pub(super) fn start_explosive_oil(&mut self, now: i32) -> Result<()> {
        let factory::Class::CNOlreksExplosiveOil(p) = &self.definition.class else {
            return Ok(());
        };
        self.oil.master = self.master;
        self.oil.creator = self.master.and_then(|key| match key {
            Key::Character(id) | Key::Monster(id) => Some(id),
            _ => self
                .scene
                .iter()
                .find(|c| c.key == key)
                .and_then(|c| c.network),
        });
        self.attached.push(p.clip.start(now, 0.)?);
        self.team = Some(201);
        self.master = None;
        self.owner = None;
        self.attack_enabled = false;
        self.damage_box_enabled = true;
        Ok(())
    }
    /// 6B82E0 在显示 ANI 结束时移除；远端等待原 17，以保留到包前的点燃来源。
    pub(super) fn advance_explosive_oil(&mut self) -> Result<()> {
        if matches!(
            self.definition.class,
            factory::Class::CNOlreksExplosiveOil(_)
        ) && !self.remote
            && self.attached.first().is_some_and(|a| a.clock.finished)
        {
            self.destroy()?;
        }
        Ok(())
    }
}
impl ObjectWorld {
    /// 6B7FC0 每次只抽一次数量，再逐枚抽种类、Y 和 X；整数槽不改为包含上限的插值。
    pub(super) fn create_oil_children(&mut self, now: i32) -> Result<()> {
        if self.remote {
            return Ok(());
        }
        let mut children = vec![];
        for o in &mut self.instances {
            let factory::Class::CNOlreksExplosiveOil(def) = &o.definition.class else {
                continue;
            };
            if o.remote || !std::mem::take(&mut o.oil.pending) || o.dead {
                continue;
            }
            let d = &o.definition.document.int_data;
            ensure!(d.len() >= 5 && d[1] > 1, "invalid explosive oil parameters");
            let [x, y, z] = o.position();
            let creator = o.oil.creator.or(o.peer_id);
            let master = o.oil.master.unwrap_or(o.candidate().key);
            let mut draw = || {
                crate::random::next_time_random(
                    None,
                    &mut o.random,
                    &mut crate::character::damage::system_milliseconds,
                )
            };
            let count = draw() as i32 % (d[1] - 1) + d[0];
            for _ in 0..count {
                let kind = draw() as usize % 3;
                let dy = draw() as i32 % 60 - 30;
                let dx = draw() as i32 % 80 - 40;
                children.push((
                    creator,
                    master,
                    o.peer_id,
                    def.children[kind].clone(),
                    d[2 + kind],
                    [x + dx, y + dy, z],
                    o.oil.stats.clone(),
                ));
            }
            o.destroy()?;
        }
        for (creator, master, controller, definition, level, position, stats) in children {
            let master = Some(master);
            let id = if let (Some(parent), Some(control)) = (creator, controller) {
                self.send_child(
                    parent,
                    control[0],
                    ObjectSpawn {
                        definition,
                        level,
                        master,
                    },
                    position,
                    ObjectDirection::Neutral,
                    now,
                )?
            } else {
                self.create_at_level(definition, position.map(|v| v as f32), false, now, level)?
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
    /// 来源由 6B8540 保存的投放者决定，控制端 15 是点燃结果，坐标、种类、等级及上限由同一油迹验证。
    pub(crate) fn receive_oil_child(
        &mut self,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if !self.remote
            || p.direction != ObjectDirection::Neutral
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some((at, kind)) = self.instances.iter().enumerate().find_map(|(i, o)| {
            let factory::Class::CNOlreksExplosiveOil(def) = &o.definition.class else {
                return None;
            };
            if o.oil.creator.or(o.peer_id) != p.owner
                || o.oil.accepted
                    >= (o.definition.document.int_data[0] + o.definition.document.int_data[1] - 2)
                        as usize
                || o.peer_id.is_none_or(|id| id[0] != p.identity[0])
            {
                return None;
            }
            let [x, y, z] = o.position();
            let [px, py, pz] = p.position.map(i32::from);
            if !(-40..40).contains(&(px - x)) || !(-30..30).contains(&(py - y)) || pz != z {
                return None;
            }
            def.children.iter().enumerate().find_map(|(k, d)| {
                (d.index == u32::from(p.index)
                    && p.parameter == o.definition.document.int_data[k + 2])
                    .then_some((i, k))
            })
        }) else {
            return Ok(false);
        };
        let o = &mut self.instances[at];
        o.class_emitted = true;
        o.oil.accepted += 1;
        let master = o.oil.master.unwrap_or(o.candidate().key);
        let factory::Class::CNOlreksExplosiveOil(def) = &o.definition.class else {
            unreachable!()
        };
        let definition = def.children[kind].clone();
        let stats = o.oil.stats.clone();
        self.stationary(
            ObjectSpawn {
                definition,
                level: p.parameter,
                master: Some(master),
            },
            p.position.map(i32::from),
            false,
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
