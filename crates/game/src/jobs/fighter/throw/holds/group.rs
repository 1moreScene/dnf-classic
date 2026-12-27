//! 6DFC46、6E1778 的目标列表。1A 保存组合身份与抓取类别，移动沿用状态九消费者。
use super::*;
use crate::character::grab::Suspension;
use dnf_protocol::peer::SkillEffectPacket;

impl Holds {
    /// 6DFC14 保留可抓取与可受击的区分。裂石破天的末字节来自接触时小段。
    pub(in crate::jobs) fn admit(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        id: [u16; 2],
        pos: [i32; 3],
        grab: bool,
        fixture: bool,
    ) -> bool {
        let t = &mut self.run;
        if !matches!((t.skill, t.phase), (SPIRE, TRY) | (SPIKE, TRY | 1 | 2)) {
            return false;
        }
        if !r.controlling || fixture && t.skill == SPIKE || t.victims.contains_key(&key(id)) {
            return true;
        }
        let kind = if t.skill == SPIKE {
            u8::from(t.phase <= 1)
        } else if fixture {
            2
        } else {
            u8::from(!grab)
        };
        if t.skill == SPIKE {
            t.displacement.insert(key(id), Self::spike_offset(r));
        }
        t.victims.insert(key(id), (pos, kind));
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
        true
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
        let &(origin, kind) = t.victims.get(&key(id))?;
        let frame = r.resources.motions.motion_snapshot()?.frame;
        let h=w.hold_targets.iter().find(|b|matches!(b.key,crate::action::Key::Character(k)|crate::action::Key::Monster(k) if k==id))?.height;
        let z = (65 - h).max(0);
        let mut facing = r.resources.facing.opposite();
        let offset = match (t.skill, t.phase, kind) {
            (SPIRE, TRY, 0 | 1) => match frame {
                3 | 4 => {
                    facing = r.resources.facing;
                    [
                        if frame == 3 { 0 } else { -60 },
                        if frame == 3 { -1 } else { 1 },
                        z,
                    ]
                }
                5 => [20, 1, z],
                _ => [60, -1, z],
            },
            (SPIRE, 0, 0 | 1) if !t.impact => match frame {
                0 | 1 => [60, -1, z],
                2 => [55, -1, z],
                3 => {
                    let n = ((r.height - h).max(0) as f32 * f32::from_bits(0x3f350bf3)) as i32;
                    [55 - n, -1, 25 + n]
                }
                5 => {
                    facing = r.resources.facing;
                    [15, -1, -6]
                }
                4 | 6 => [-4, -1, -6],
                _ => return None,
            },
            (SPIKE, TRY | 1 | 2, _) => {
                let [x, y] = t.displacement[&key(id)];
                if t.phase == TRY {
                    let n = ((100 - h).max(0) as f32 * f32::from_bits(0x3eb50bf3)) as i32;
                    [x - 20 + n, y - 1, -20 - n]
                } else {
                    [
                        x + 20,
                        y + 1,
                        if t.phase == 2 && frame % 2 == 1 { 2 } else { 0 },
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
        self.run.victims.retain(|&k, _| {
            scene
                .iter()
                .any(|c| c.network == Some(identity(k)) && c.alive && c.hp != Some(0))
        });
        self.run
            .displacement
            .retain(|k, _| self.run.victims.contains_key(k));
        let gone = |k| {
            !scene
                .iter()
                .any(|c| c.network == Some(identity(k)) && c.alive && c.hp != Some(0))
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

impl PlayerCharacter {
    /// 记录 6F55A6 需要的受体坐标和高度，不替其他职业创建抓取记录。
    pub(crate) fn observe_grab_body(&mut self, id: [u16; 2], pos: [i32; 3], height: i32) {
        if let Some(f) = &mut self.fighter {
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
    ) {
        let Some(f) = &mut self.fighter else {
            return;
        };
        if self.runtime.action.state.job::<FighterState>() == Some(TryGrab)
            && f.suplex.trying()
            && matches!(self.runtime.action.current_attack_skill, ID | THROW)
        {
            f.suplex.holds.try_cannon(
                &mut self.runtime,
                &mut self.skill_environment.modifier,
                key(id),
                pos,
            );
            return;
        }
        if f.suplex.holds.admit(
            &mut self.runtime,
            &mut self.objects,
            id,
            pos,
            false,
            fixture,
        ) {
            return;
        }
        f.suplex
            .holds
            .contact(&mut self.runtime, id, false, face, false, fixture);
    }

    /// 945CFC 使用两份 WORD 查场景和阵营，拒绝重放及伪造目标。
    pub fn receive_fighter_grab(&mut self, p: SkillEffectPacket<5>) -> bool {
        let Some(f) = &mut self.fighter else {
            return false;
        };
        let r = &self.runtime;
        let t = &mut f.suplex.holds.run;
        if r.controlling
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || t.skill != i32::from(p.skill)
            || !matches!((t.skill, t.phase), (SPIRE, TRY) | (SPIKE, TRY | 1 | 2))
        {
            return false;
        }
        let [a, b, c, d, kind] = p.data;
        let id = [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])];
        if id == p.identity
            || kind > if t.skill == SPIRE { 2 } else { 1 }
            || t.victims.contains_key(&key(id))
        {
            return false;
        }
        let scene = self.objects.snapshot();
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
        if !self.objects.hold_targets.iter().any(|b| {
            b.key == v.key
                && b.hittable
                && (b.grabbable_without_flag || kind != 0 || t.skill == SPIKE)
        }) {
            return false;
        }
        if t.skill == SPIKE {
            t.displacement
                .insert(key(id), Holds::spike_offset(&mut self.runtime));
        }
        t.victims.insert(key(id), (v.position, kind));
        true
    }
}
