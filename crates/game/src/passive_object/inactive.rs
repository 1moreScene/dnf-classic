//! CNRDPassiveObject 的透明终帧。保留 21h 身份与 ACT 查询，不把停止绘制当作 17h。
use crate::global::animation::IsEnd;
use super::*;
use crate::combat::character_damage::InheritedAttack;

/// 静止对象无需再持有整房快照、动画和物理状态。只有接收席还可能收到迟到的 13h。
pub(super) struct Inactive {
    candidate: Candidate,
    contact: Option<Box<Contact>>,
}

/// 4AA360 创建时的属性及原命中历史。不能在收到 13 时重新读取来源的装备和状态。
struct Contact {
    definition: Arc<ObjectDefinition>,
    inherited: Option<InheritedAttack>,
    level: i32,
    history: HitHistory,
    enabled: bool,
}

impl Inactive {
    /// 本地实例号和 15 分配的网络号可能不同。
    pub(super) fn local_id(&self) -> u16 {
        let Key::Passive(_, local) = self.candidate.key else {
            unreachable!()
        };
        local as u16
    }
}

impl ObjectWorld {
    /// 6165A7 只走基础构造。没有 ACT、运动或销毁条件，透明终帧也没有任何攻击或受击框。
    pub(crate) fn compact_finished(&mut self, mut park: impl FnMut(Identity)) {
        for mut o in self.instances.extract_if(.., |o| {
            matches!(o.definition.class, factory::Class::CNRDPassiveObject)
                && !o.dead
                && o.peer_id.is_some()
                && matches!(o.master, Some(Key::Monster(_)))
                && o.particle.is_none()
                && o.attached.is_empty()
                && o.motion_emitters.is_empty()
                && o.animation.as_ref().is_some_and(|a| {
                    IsEnd(a)
                        && a.current_frame()
                            .is_some_and(|f| f.attack_boxes.is_empty() && f.damage_boxes.is_empty())
                })
        }) {
            let id = o.peer_id.unwrap();
            let candidate = o.candidate();
            self.messages.append(&mut o.messages);
            self.outputs.append(&mut o.outputs);
            self.effects.append(&mut o.contact_effects);
            self.hp_numbers.append(&mut o.hp_numbers);
            if !o.remote {
                self.published.remove(&id);
                park(id);
            }
            let contact = o.remote.then(|| {
                Box::new(Contact {
                    definition: o.definition,
                    inherited: o.inherited_attack,
                    level: o.source_level,
                    history: o.history,
                    enabled: o.attack_enabled,
                })
            });
            self.inactive.insert(id, Inactive { candidate, contact });
        }
    }

    /// 仍可参加 WHICH PASSIVE 等脚本查询。外部房间表用创建者区分本地同号物件。
    pub(crate) fn inactive_candidates(
        &self,
        world: Option<Identity>,
    ) -> impl Iterator<Item = Candidate> + '_ {
        self.inactive.values().map(move |row| {
            let mut c = row.candidate;
            if let (Some(owner), Key::Passive(_, id)) = (world, c.key) {
                c.key = Key::Passive(Some(owner), id);
            }
            c
        })
    }

    /// 可靠创建已经占号，未收 17 前不得再收同号的 15。
    pub(crate) fn has_inactive(&self, id: Identity) -> bool {
        self.inactive.contains_key(&id)
    }

    /// 接收席按完整对象号处理真正的注销。没有末动作或销毁子物件。
    pub(crate) fn remove_inactive(&mut self, id: Identity) -> bool {
        self.inactive.remove(&id).is_some()
    }

    /// 迟到的 13 沿用普通命中入口。仅在隔离的对象表装配 ATK，终帧没有可重播的声音和碰撞。
    pub(crate) fn resume_contact(&mut self, id: Identity, now: i32) -> Result<bool> {
        let Some(row) = self.inactive.get_mut(&id) else {
            return Ok(false);
        };
        let Some(contact) = row.contact.as_mut() else {
            return Ok(false);
        };
        let c = row.candidate;
        let (Key::Passive(owner, local), Some(Key::Monster(master))) = (c.key, c.master) else {
            return Ok(false);
        };
        let mut w = Self {
            remote: true,
            ..Default::default()
        };
        w.create_at_level(
            contact.definition.clone(),
            c.position.map(|n| n as f32),
            c.right,
            now,
            c.level,
        )?;
        let mut o = w.instances.pop().context("missing stationary contact")?;
        let a = o
            .animation
            .as_mut()
            .context("missing stationary animation")?;
        a.sample_elapsed(a.clip.duration_ms(), now)?;
        ensure!(
            a.finished && o.attack_box_slice().is_empty(),
            "invalid stationary end frame"
        );
        o.owner = owner;
        o.id = local;
        o.peer_id = Some(id);
        o.team = c.team;
        o.inherited_attack = contact.inherited;
        o.source_level = contact.level;
        o.set_monster_creator(master);
        o.attack_enabled = contact.enabled;
        o.history = std::mem::take(&mut contact.history);
        self.instances.push(o);
        self.inactive.remove(&id);
        Ok(true)
    }
}
