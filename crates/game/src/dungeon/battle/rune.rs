//! CNCrimeBuffaloArtifacter 的下一根符文、尖叫回调和 CNRuneGhost 的附身。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::character::temporary_equipment::TemporaryEquipment;
use crate::passive_object::{EffectClip, ObjectDefinition, ObjectSpawn};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

const STAFF: [&str; 3] = [
    "equipment/monster/crimebuffalo/buffaloartifacterruneblack.equ",
    "equipment/monster/crimebuffalo/buffaloartifacterruneblue.equ",
    "equipment/monster/crimebuffalo/buffaloartifacterrunegold.equ",
];

pub(super) enum Parameters {
    Staff {
        equipment: TemporaryEquipment,
        sticks: Vec<Arc<ObjectDefinition>>,
        distance: i32,
    },
    Ghost {
        die: EffectClip,
        attachment: Arc<ObjectDefinition>,
    },
}
impl Parameters {
    /// 7E0FE0 的三份武器与 7E067D 的三个原始槽顺序相同。43E66E 对未给出的第二项返回零。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        let params = match id {
            1086 => {
                let mut equipment = TemporaryEquipment::default();
                for path in STAFF {
                    equipment.cache(pvf, path, 0)?;
                }
                let sticks = (51324..=51326)
                    .map(|n| ObjectDefinition::load(pvf, n).map(Arc::new))
                    .collect::<Result<_>>()?;
                let distance = mob
                    .field("[int data]")?
                    .values
                    .get(1)
                    .map(|s| s.parse())
                    .transpose()?
                    .unwrap_or_default();
                Self::Staff {
                    equipment,
                    sticks,
                    distance,
                }
            }
            1089 => Self::Ghost {
                die: EffectClip::load(pvf, "monster/drake/animation_sacrificeofdrake/die.ani")?,
                attachment: Arc::new(ObjectDefinition::load(pvf, 51327)?),
            },
            _ => return Ok(None),
        };
        Ok(Some(Box::new(params)))
    }
}

pub(super) struct Release {
    sender: u16,
    owner: [u16; 2],
    right: bool,
    attachment: Arc<ObjectDefinition>,
}

#[derive(Default)]
pub(super) struct StateData {
    next: i32,
    sequence: i32,
    armed: bool,
    pending: Option<(usize, [i32; 3], bool)>,
    target: Option<[u16; 2]>,
}

impl Monster {
    /// 7E0460 初始化原槽与序号，换装只在退出动作时触发。
    pub(super) fn init_rune(&mut self) {
        if let Some(Parameters::Staff { equipment, .. }) = self.data.rune.as_deref() {
            self.temporary_equipment = equipment.clone();
        }
    }

    /// 7E0480 经 50B180 后再检查模式。13 需要可见目标，4 复用同一可见性门进入退避。
    pub(super) fn rune_mode(&mut self, goal: Option<[i32; 3]>, now: i32) -> Result<()> {
        self.advance_native_ai_mode_base(goal.is_some(), now)?;
        match (self.native_ai_mode.mode, goal) {
            (0, _) => self.initialize_native_ai_mode(now),
            (4, None) => self.change_native_ai_mode(13, now),
            (4 | 13, Some(p)) if self.sees(p) => self.retreat_from(p, now),
            (14 | 15, Some(_)) => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }
    }

    /// 7E0A00 逐个判断两个轴上的距离，不以欧氏半径替换。
    pub(super) fn rune_blocked(&self, party: &PartyFrame<'_>) -> bool {
        let Some(Parameters::Staff { distance, .. }) = self.data.rune.as_deref() else {
            return false;
        };
        let [x, y, _] = self.position();
        party
            .before
            .iter()
            .chain(std::iter::once(self))
            .chain(party.after)
            .any(|m| {
                m.objects.instances.iter().any(|o| {
                    if o.dead || !matches!(o.definition.index, 51324..=51326) {
                        return false;
                    }
                    let [a, b, _] = o.position();
                    (a - x).abs() <= *distance && (b - y).abs() <= *distance
                })
            })
    }

    /// 7E0D15 先写手上已有的颜色，刚抽中的栏位是下一次的颜色。
    pub(super) fn rune_attack(&mut self, i: usize, now: i32) -> Result<()> {
        let s = self.rune.as_ref().unwrap();
        let args = [
            s.next,
            self.data.skills[i].index as i32,
            self.identity()[1].into(),
            s.sequence.wrapping_add(1),
        ];
        let slot = self
            .data
            .attack_slot(args[0] as usize)
            .context("missing rune staff attack")?;
        self.switch(State::Attack(slot), now)?;
        self.accept_rune_arguments(&args);
        Ok(())
    }

    /// 7E07A1 在 50EF20 之后锁存新序号。普通单参数 05 可以播动作，不能据此造柱。
    pub(super) fn accept_rune_arguments(&mut self, args: &[i32]) {
        let [0..=2, next, actor, seq, ..] = *args else {
            return;
        };
        if self.info.monster_index != 1086 || actor != i32::from(self.identity()[1]) {
            return;
        }
        let s = self.rune.as_mut().unwrap();
        if !s.armed && seq > s.sequence {
            s.armed = true;
            s.sequence = seq;
            s.next = if (0..=2).contains(&next) { next } else { 0 };
        }
    }

    /// 控制权恢复时重发同一参数，不额外消耗一次随机数。
    pub(super) fn rune_arguments(&self) -> Option<[i32; 4]> {
        let s = self.rune.as_ref()?;
        let State::Attack(i) = self.state else {
            return None;
        };
        s.armed.then(|| {
            [
                self.data.skills[i].index as i32,
                s.next,
                self.identity()[1].into(),
                s.sequence,
            ]
        })
    }

    /// 7E0630…7E0787 在切换主体之前记下方向和坐标。两席都换装，只有控制端创建物件。
    pub(super) fn leave_rune_attack(&mut self, next: State) -> Result<()> {
        if matches!(next, State::Attack(_)) {
            return Ok(());
        }
        let Some([slot, color, ..]) = self.rune_arguments() else {
            return Ok(());
        };
        let [x, y, _] = self.position();
        let s = self.rune.as_mut().unwrap();
        s.armed = false;
        if !(0..=2).contains(&slot) {
            return Ok(());
        }
        for (i, path) in STAFF.iter().enumerate() {
            self.temporary_equipment
                .activate(path, i == color as usize)?;
        }
        self.native.sounds.push("R_ATI_STICK");
        s.pending = Some((
            slot as usize,
            [x + if self.right { 50 } else { -50 }, y, 0],
            self.right,
        ));
        Ok(())
    }

    /// 7E0DF0 只接受本体命中，附身标识随死亡保留到 +168。
    pub(super) fn rune_ghost_attack(&self) -> bool {
        self.info.monster_index == 1089
            && self.hp > 0
            && !self.acknowledged
            && matches!(self.state, State::Attack(_))
    }

    /// 7E0F0B 的 Die.ani 独立登记，受体没有最大生命或 STUCK 时不自毁。
    pub(super) fn rune_contact(
        &mut self,
        id: [u16; 2],
        maximum: i32,
        stuck: bool,
        now: i32,
    ) -> Result<bool> {
        if stuck || maximum <= 0 || !self.rune_ghost_attack() {
            return Ok(false);
        }
        let Some(Parameters::Ghost { die, .. }) = self.data.rune.as_deref() else {
            return Ok(false);
        };
        let effect = die.CreateDrawOnlyObject(now, self.position(), self.right)?;
        self.rune.as_mut().unwrap().target = Some(id);
        self.assign_act_hp(0, now)?;
        self.objects.effects.push(effect);
        Ok(true)
    }
}

/// 7E090A…7E0945 抽样顺序为横距、高度、符号。4FA96B 按幽灵的方向展开到受体坐标。
fn offset(right: bool, mut draw: impl FnMut() -> u32) -> [i32; 3] {
    let mut x = (draw() as i32) % 30;
    let z = (draw() as i32) % 100;
    if draw() % 2 == 0 {
        x = -x
    }
    [if right { x } else { -x }, 0, z]
}

impl Battle {
    /// 62F289 只向 21h 的 CNRuneStick 派发 +3D0。6CD990 依场景次序找 CNSkullKane。
    pub(super) fn scream_runes(&mut self) {
        let kane = self
            .monsters
            .iter()
            .find(|m| m.info.monster_index == 1090 && !m.acknowledged && m.active())
            .map(Monster::identity);
        for m in &mut self.monsters {
            if m.info.monster_index == 1086 {
                m.objects.rune_scream(kane);
            }
        }
    }

    /// 7E0787 的 15h 和 6CDE40 的 16h 都以真实实例为来源，角色、怪物共享原分配器。
    pub(super) fn advance_runes(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
        online: bool,
    ) -> Result<()> {
        if !self.monsters.iter().any(|m| m.info.monster_index == 1086) {
            return Ok(());
        }
        let local = self.local_actor();
        let Some(seat) = self.roster.members.iter().position(|m| *m == Some(local)) else {
            return Ok(());
        };
        let mut skeletons = self
            .monsters
            .iter()
            .filter(|m| matches!(m.info.monster_index, 1000 | 10003 | 55004) && !m.acknowledged)
            .count();
        let kane = self
            .monsters
            .iter()
            .find(|m| m.info.monster_index == 1090 && m.acknowledged && m.death_ready())
            .map(Monster::identity);
        for m in &mut self.monsters {
            if kane.is_some()
                && m.info.monster_index == 1089
                && m.hp > 0
                && m.master() == Some(local)
            {
                m.assign_act_hp(0, now)?;
            }
            let Some(Parameters::Staff { sticks, .. }) = m.data.rune.as_deref() else {
                continue;
            };
            if m.master() == Some(local)
                && let Some((slot, pos, right)) = m.rune.as_mut().unwrap().pending.take()
            {
                m.publish_stationary(
                    player,
                    &mut self.summons,
                    seat as u8,
                    online,
                    now,
                    m.identity(),
                    sticks[slot].clone(),
                    pos,
                    right.into(),
                    0,
                    false,
                )?;
            }
            m.objects
                .advance_rune_sticks(now, map, kane, &mut skeletons)?;
        }
        Ok(())
    }

    /// 7E0880 要求自身已经注销，+2CC 再核对受体控制权。独立物件由受体持有。
    pub(super) fn remove_rune_ghosts(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
        _map: &CNRDMap,
    ) -> Result<()> {
        let local = self.local_actor();
        let Some(seat) = self.roster.members.iter().position(|m| *m == Some(local)) else {
            return Ok(());
        };
        let mut released = Vec::new();
        for m in &mut self.monsters {
            if !m.acknowledged || !m.death_ready() || m.hp > 0 {
                continue;
            }
            let Some(Parameters::Ghost { attachment, .. }) = m.data.rune.as_deref() else {
                continue;
            };
            if let Some(target) = m.rune.as_mut().unwrap().target.take()
                && let Some(sender) = m.master()
            {
                if sender == local {
                    released.push((target, m.right, attachment.clone()));
                } else {
                    self.summons.rune_releases.push(Release {
                        sender,
                        owner: target,
                        right: m.right,
                        attachment: attachment.clone(),
                    });
                }
            }
        }
        for (id, right, def) in released {
            let d = offset(right, || player.runtime.damage.random_value());
            let character = if player.runtime.network_identity == Some(id) {
                Some(&mut *player)
            } else {
                self.apcs
                    .iter_mut()
                    .find(|a| a.identity() == id && !a.acknowledged)
                    .map(|a| &mut a.player)
            };
            if let Some(p) = character {
                if IsMyControlObject(&p.runtime) && !p.runtime.hp.dead {
                    let pos = p.runtime.position();
                    p.objects.send_child(
                        id,
                        passive_network(seat as u8),
                        ObjectSpawn {
                            definition: def,
                            level: 0,
                            master: Some(crate::action::Key::Character(id)),
                        },
                        std::array::from_fn(|i| pos[i] + d[i]),
                        right.into(),
                        now,
                    )?;
                }
            } else if let Some(m) = self
                .monsters
                .iter_mut()
                .find(|m| m.identity() == id && !m.acknowledged && m.master() == Some(local))
            {
                let pos = m.position();
                m.publish_stationary(
                    player,
                    &mut self.summons,
                    seat as u8,
                    self.roster.members.iter().flatten().count() > 1,
                    now,
                    id,
                    def,
                    std::array::from_fn(|i| pos[i] + d[i]),
                    right.into(),
                    0,
                    false,
                )?;
            }
        }
        Ok(())
    }

    /// 对应 944E75 的独立 15h。拒绝错误控制席、重复实例、没有退出动作的柱和没有幽灵来源的附身。
    pub fn receive_rune(
        &mut self,
        sender: u16,
        player: &mut PlayerCharacter,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if !self.accepts_stationary(sender, p) || !p.direction.horizontal() || p.parameter != 0 {
            return Ok(false);
        }
        let Some(owner) = p.owner else {
            return Ok(false);
        };
        if p.index == 51327 {
            let right = p.direction.initial_right();
            let released = self
                .summons
                .rune_releases
                .iter()
                .position(|r| r.sender == sender && r.owner == owner && r.right == right);
            let active = self.monsters.iter().position(|m| {
                m.master() == Some(sender)
                    && m.right == right
                    && m.info.monster_index == 1089
                    && m.hp <= 0
                    && m.rune.as_ref().is_some_and(|s| s.target == Some(owner))
            });
            let def = if let Some(i) = released {
                self.summons.rune_releases[i].attachment.clone()
            } else if let Some(i) = active
                && let Some(Parameters::Ghost { attachment, .. }) =
                    self.monsters[i].data.rune.as_deref()
            {
                attachment.clone()
            } else {
                return Ok(false);
            };
            let character = if player.runtime.network_identity == Some(owner)
                && owner == [0x111, sender]
            {
                Some(player)
            } else {
                self.apcs
                    .iter_mut()
                    .find(|a| !a.acknowledged && a.master == Some(sender) && a.identity() == owner)
                    .map(|a| &mut a.player)
            };
            if let Some(actor) = character {
                if actor
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.peer_id == Some(p.identity))
                {
                    return Ok(false);
                }
                let previous = std::mem::replace(&mut actor.objects.remote, true);
                let installed = actor.objects.create_stationary(
                    def,
                    p.position.map(i32::from),
                    right,
                    0,
                    now,
                    (p.identity[0], Some(p.identity[1])),
                );
                actor.objects.remote = previous;
                installed?;
            } else if let Some(m) = self
                .monsters
                .iter_mut()
                .find(|m| !m.acknowledged && m.identity() == owner && m.master() == Some(sender))
            {
                m.install_stationary(p, def, now)?;
            } else {
                return Ok(false);
            }
            if let Some(i) = released {
                self.summons.rune_releases.remove(i);
            } else if let Some(i) = active {
                self.monsters[i].rune.as_mut().unwrap().target = None;
            }
            return Ok(true);
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == owner && m.master() == Some(sender))
        else {
            return Ok(false);
        };
        let Some(Parameters::Staff { sticks, .. }) = m.data.rune.as_deref() else {
            return Ok(false);
        };
        let Some((i, pos, right)) = m.rune.as_ref().unwrap().pending else {
            return Ok(false);
        };
        if sticks[i].index != u32::from(p.index)
            || pos != p.position.map(i32::from)
            || p.direction.initial_right() != right
        {
            return Ok(false);
        }
        m.install_stationary(p, sticks[i].clone(), now)?;
        m.rune.as_mut().unwrap().pending = None;
        Ok(true)
    }
}
