//! 6DFC46、6E1778 的目标列表。1A 保存组合身份与抓取类别，移动沿用状态九消费者。
use crate::global::attack::SetCurrentAttackPower;
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetPower;
use super::*;
use crate::character::grab::Suspension;
use crate::passive_object::{GraphicObject, GraphicReference};
use dnf_protocol::peer::SkillEffectPacket;

impl Run {
    /// 6E1E90 将全部目标写入 +3494，仅 1A 末字节非零的目标进入 6DC200 查询的 +3830。
    fn add_victim(&mut self, id: [u16; 2], pos: [i32; 3], kind: u8) {
        self.victims.insert(GetObjectId(id), (pos, kind));
        if kind != 0
            && let Some(targets) = &self.spike_targets
        {
            targets.lock().unwrap().insert(id);
        }
    }
}

impl Holds {
    /// 6DF342…6DF438 在 +264 为本次接触选列。滑行中途加入的目标始终按周围伤害结算。
    pub(in crate::jobs) fn spike_contact_damage(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        id: [u16; 2],
    ) {
        if self.run.skill != SPIKE
            || !matches!(self.run.phase, SPIKE_SLIDE | SPIKE_FINISH)
            || GetState(&r.action).job::<FighterState>() != Some(WildCannonSpike)
        {
            return;
        }
        let area = !self
            .run
            .spike_targets
            .as_ref()
            .is_some_and(|targets| targets.lock().unwrap().contains(&id));
        let base = GetPower(&r.skills.skills[&SPIKE], if area { 3 } else { 2 }, Some(m));
        let power = grappler::power(r, m, base, area, true, false) as f32;
        SetCurrentAttackPower(&mut r.resources.motions.attack, power);
    }

    /// 6EEBC0 排除不能抓住的受体，6EED10…6EED89 只在进入状态 24 时按最高受体计算两层的绝对倍率。
    pub(super) fn spire_scale(&self, w: &ObjectWorld) -> f32 {
        let height = w
            .hold_targets
            .iter()
            .filter_map(|body| {
                let (crate::action::Key::Character(id) | crate::action::Key::Monster(id)) =
                    body.key
                else {
                    return None;
                };
                let (_, kind) = self.run.victims.get(&GetObjectId(id))?;
                (*kind == 0).then_some(body.height)
            })
            .max()
            .unwrap_or(0);
        crate::random::interpolate_range(1.5, 2.5, height - 100, 150) as f32
    }

    /// 6DFC14 保留可抓取与可受击的区分。裂石破天的末字节来自接触时小段。
    pub(in crate::jobs) fn admit(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        id: [u16; 2],
        pos: [i32; 3],
        kind: GrabKind,
        bounds: CollisionBox,
    ) -> Result<bool> {
        let t = &mut self.run;
        if !matches!((t.skill, t.phase), (SPIRE, TRY) | (SPIKE, TRY | SPIKE_DIVE | SPIKE_SLIDE)) {
            return Ok(false);
        }
        // 6DFCA1…6DFD91 使用本次 13 的相交框和目标脚底，1A 只登记身份，不重放图形。
        if t.skill == SPIRE && kind != GrabKind::Fixture {
            let [x, _, z] = bounds.center();
            w.effects.push(self.spire_hit.referenced(
                r.resources.now_ms,
                [x, pos[1], z],
                GetOppositeDirection(r.hit_direction_at(pos[0])) == MovementDirection::Right,
                Some(GraphicReference {
                    object: GraphicObject::Network(id),
                    before: false,
                }),
            )?);
        }
        if !IsMyControlObject(r)
            || kind == GrabKind::Fixture && t.skill == SPIKE
            || t.victims.contains_key(&GetObjectId(id))
        {
            return Ok(true);
        }
        let kind = if t.skill == SPIKE {
            u8::from(t.phase <= SPIKE_DIVE)
        } else {
            kind as u8
        };
        if t.skill == SPIKE {
            t.displacement
                .insert(GetObjectId(id), Self::spike_offset(r));
        }
        t.add_victim(id, pos, kind);
        if let Some(identity) = r.network_identity {
            let [a, b] = id[0].to_le_bytes();
            let [c, d] = id[1].to_le_bytes();
            w.contact_messages.push(
                SkillEffectPacket {
                    identity,
                    skill: t.skill as u8,
                    data: [a, b, c, d, kind],
                }
                .message(),
            );
        }
        Ok(true)
    }

    /// 5D07F7 在绑定时采样两次，跟随中不再抽取新的横纵偏移。
    fn spike_offset(r: &mut CharacterRuntime) -> [i32; 2] {
        [10, 5].map(|n| {
            (crate::random::next_time_random(
                None,
                &mut r.damage.random.borrow_mut(),
                &mut r.damage.clock,
            ) % n) as i32
        })
    }

    /// 5CDCC0、5D0860 都校验持有者当前状态。已离开该动作时不继续修改受体位置。
    pub(in crate::jobs) fn suspension(
        &self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
        id: [u16; 2],
    ) -> Option<Suspension> {
        let t = &self.run;
        let &(origin, kind) = t.victims.get(&GetObjectId(id))?;
        let frame = r.resources.motions.motion_snapshot()?.frame;
        let h=w.hold_targets.iter().find(|b|matches!(b.key,crate::action::Key::Character(k)|crate::action::Key::Monster(k) if k==id))?.height;
        let z = (65 - h).max(0);
        let mut facing = GetOppositeDirection(GetDirection(&r.resources));
        let offset = match (t.skill, t.phase, kind) {
            (SPIRE, TRY, 0 | 1) => match frame {
                3 | 4 => {
                    facing = GetDirection(&r.resources);
                    [
                        if frame == 3 { 0 } else { -60 },
                        if frame == 3 { -1 } else { 1 },
                        z,
                    ]
                }
                5 => [20, 1, z],
                _ => [60, -1, z],
            },
            (SPIRE, SPIRE_JUMP, 0 | 1) if !t.impact => match frame {
                0 | 1 => [60, -1, z],
                2 => [55, -1, z],
                3 => {
                    let n = ((r.height - h).max(0) as f32 * f32::from_bits(0x3f350bf3)) as i32;
                    [55 - n, -1, 25 + n]
                }
                5 => {
                    facing = GetDirection(&r.resources);
                    [15, -1, -6]
                }
                4 | 6 => [-4, -1, -6],
                _ => return None,
            },
            (SPIKE, TRY | SPIKE_DIVE | SPIKE_SLIDE, _) => {
                let [x, y] = t.displacement[&GetObjectId(id)];
                if t.phase == TRY {
                    let n = ((100 - h).max(0) as f32 * f32::from_bits(0x3eb50bf3)) as i32;
                    [x - 20 + n, y - 1, -20 - n]
                } else {
                    [
                        x + 20,
                        y + 1,
                        if t.phase == SPIKE_SLIDE && frame % 2 == 1 { 2 } else { 0 },
                    ]
                }
            }
            _ => return None,
        };
        let mut position = point(r, offset);
        position[2] = position[2].max(0);
        Some(Suspension {
            origin,
            position,
            facing,
            impulse: None,
            shakeable: false,
            protect_target: false,
            attached_at: None,
        })
    }

    /// 6E66FE 主体的强制接触使用受体实际位置，不重新扫一次周围攻击框。
    pub(in super::super) fn group_contact(&self, k: u32) -> Option<[i32; 3]> {
        if self.run.skill == CYCLONE && self.run.target.is_none() && self.run.selected == Some(k) {
            return self.run.victim.map(|v| v.0);
        }
        Some(self.run.victims.get(&k)?.0)
    }

    /// 场景移除后丢弃被抓取者，避免引用下一个房间的同号实例。
    pub(in crate::jobs) fn prune(&mut self, scene: &[crate::action::Candidate]) {
        let count = self.run.victims.len();
        self.run.victims.retain(|&k, _| {
            scene
                .iter()
                .any(|c| c.network == Some(Grab::target_identity(k as i32)) && c.alive && c.hp != Some(0))
        });
        if count != self.run.victims.len()
            && let Some(targets) = &self.run.spike_targets
        {
            targets
                .lock()
                .unwrap()
                .retain(|&id| self.run.victims.contains_key(&GetObjectId(id)));
        }
        self.run
            .displacement
            .retain(|k, _| self.run.victims.contains_key(k));
        let gone = |k| {
            !scene
                .iter()
                .any(|c| c.network == Some(Grab::target_identity(k as i32)) && c.alive && c.hp != Some(0))
        };
        if self.thrown.is_some_and(gone) {
            self.thrown = None;
        }
        if self.run.skill == CYCLONE
            && self.run.target.is_none()
            && self.run.selected.is_some_and(gone)
        {
            self.run.selected = None;
            self.run.victim = None;
        }
    }
}

impl super::super::Suplex {
    /// +310 可命中而不可抓取时仍需检查抓轰炮。裂石破天的不可抓取目标独立记录。
    fn grab_resisted(
        &mut self, r: &mut CharacterRuntime, m: &mut SkillModifierChain, world: &mut ObjectWorld,
        id: [u16; 2], pos: [i32; 3], face: MovementDirection, fixture: bool, bounds: CollisionBox,
    ) -> Result<()> {
        if GetState(&r.action).job::<FighterState>() == Some(TryGrab)
            && self.trying()
            && matches!(r.action.getCurrentSkillIndex(), ID | THROW)
        {
            self.holds.try_cannon(
                r,
                m,
                GetObjectId(id),
                pos,
            );
            return Ok(());
        }
        if self.holds.admit(
            r,
            world,
            id,
            pos,
            if fixture {
                GrabKind::Fixture
            } else {
                GrabKind::Hittable
            },
            bounds,
        )? {
            return Ok(());
        }
        self
            .holds
            .contact(r, id, false, face, false, fixture);
        Ok(())
    }
}

impl Holds {
    /// 945CFC 使用两份 WORD 查场景、可抓取位和阵营，加入成功后才允许对应目标的直击。
    fn receive_grab(&mut self, r: &mut CharacterRuntime, world: &ObjectWorld, p: SkillEffectPacket<5>) -> bool {
        let t = &mut self.run;
        if IsMyControlObject(r)
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || t.skill != i32::from(p.skill)
            || !matches!((t.skill, t.phase), (SPIRE, TRY) | (SPIKE, TRY | SPIKE_DIVE | SPIKE_SLIDE))
        {
            return false;
        }
        let [a, b, c, d, kind] = p.data;
        let id = [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])];
        if id == p.identity
            || kind > if t.skill == SPIRE { 2 } else { 1 }
            || t.victims.contains_key(&GetObjectId(id))
        {
            return false;
        }
        let scene = world.snapshot();
        let Some(v) = scene
            .iter()
            .find(|v| v.network == Some(id) && v.alive && v.hp != Some(0))
        else {
            return false;
        };
        if scene.iter().any(|me| {
            me.network == Some(p.identity) && me.team.is_some() && me.team == v.team && !me.confused
        }) {
            return false;
        }
        if !world.hold_targets.iter().any(|b| {
            b.key == v.key
                && b.hittable
                && (b.grabbable_without_flag || kind != 0 || t.skill == SPIKE)
        }) {
            return false;
        }
        if t.skill == SPIKE {
            t.displacement
                .insert(GetObjectId(id), Holds::spike_offset(r));
        }
        t.add_victim(id, v.position, kind);
        true
    }
}

impl PlayerCharacter {
    /// 记录 6F55A6 需要的受体坐标和高度，不替其他职业创建抓取记录。
    pub(crate) fn observe_grab_body(&mut self, id: [u16; 2], pos: [i32; 3], height: i32) {
        if let Some(f) = self.profession.fighter_mut() {
            f.suplex.holds.observe_body(id, pos, height);
        }
    }

    /// +310 检查受击框和防御，不能把 +30C 的冻结与倒地动作限制带入建筑分支。
    pub(crate) fn grab_resisted(
        &mut self,
        id: [u16; 2],
        pos: [i32; 3],
        face: MovementDirection,
        fixture: bool,
        bounds: CollisionBox,
    ) -> Result<()> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(());
        };
        f.suplex.grab_resisted(&mut self.runtime, &mut self.skill_environment.modifier,
            &mut self.objects, id, pos, face, fixture, bounds)
    }

    /// 945CFC 使用两份 WORD 查场景和阵营，拒绝重放及伪造目标。
    pub fn receive_fighter_grab(&mut self, p: SkillEffectPacket<5>) -> bool {
        let Some(f) = self.profession.fighter_mut() else {
            return false;
        };
        f.suplex.holds.receive_grab(&mut self.runtime, &self.objects, p)
    }
}
