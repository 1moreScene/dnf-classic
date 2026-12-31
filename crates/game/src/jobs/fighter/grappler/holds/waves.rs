//! 655A60、64F290、6555A0 和 655710 的创建参数。直击目标不再参加周围判交。
use crate::jobs::constants::fighter as skill_id;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill};
use super::*;

use dnf_protocol::peer::ObjectDirection;

/// 6E6D32、6E6887、6F6FBF、6E7089、6F1910、6E5412、6E569D 均传方向四。
fn neutral(index: u16, n: usize) -> bool {
    matches!(index, 21003 | 21008 | 21012 | 21016 | 21017 | 21039 | 21040)
        || index == BODY_OBJECT && n == 4
}

struct Wave {
    index: u16,
    parameter: i32,
    data: Vec<u8>,
    damage: i32,
    scale: f32,
    excluded: Vec<[u16; 2]>,
    offset: [i32; 3],
}

impl Holds {
    /// 6E09B6 的四字节 CNBodyHit 与 6DE6C5 共用身体跟随和目标排除。
    pub(in crate::jobs) fn tackle_body(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        id: u32,
        damage: i32,
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let value = Wave {
            index: BODY_OBJECT,
            parameter: id as i32,
            data: damage.to_le_bytes().to_vec(),
            damage,
            scale: 1.,
            excluded: vec![],
            offset: [0; 3],
        };
        self.spawn(r, w, value, r.position(), true, peer)
    }

    /// 仅接管职业表里登记的 OBJ。
    pub(in super::super) fn owns(&self, index: u16) -> bool {
        self.objects.contains_key(&index)
    }

    /// 6E6C41、6E6FBE、6E4BC8、6E53CB 与 6E5666 按各自原生写入顺序构造。
    fn payload(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        index: u16,
    ) -> Option<Wave> {
        let t = &self.run;
        if index == 21012 {
            let c = self.cannon.as_ref()?;
            let mut data = (c.size as u16).to_le_bytes().to_vec();
            for v in Grab::target_identity(c.target as i32) {
                data.extend(v.to_le_bytes());
            }
            return Some(Wave {
                index,
                data,
                damage: c.wave,
                scale: c.size as f32 * 0.01,
                parameter: c.wave,
                offset: [78, 1, 54],
                excluded: vec![Grab::target_identity(c.target as i32)],
            });
        }
        if index == BODY_OBJECT && t.skill == THROW && t.phase == THROW_RELEASE {
            // 6DE1AB…6DE668 的字段依次为身体、反弹、墙、地、重量修正、百分比与衰减。
            let target = t.selected?;
            let s = GetSkill(&r.skills, THROW)?;
            let down = t.direction == 3;
            let percent = match t.direction {
                2 => GetIntData(s, 12, Some(m)),
                3 => GetIntData(s, 13, Some(m)),
                _ => 100,
            };
            let mut value = |col| {
                let raw = GetPower(s, col, Some(m)).wrapping_mul(percent) / 100;
                grappler::power(r, m, raw, col == 2, true, false)
            };
            let damage = if down { 0 } else { value(2) };
            let wall = if down { 0 } else { value(0) };
            let floor = value(1);
            let mut data = damage.to_le_bytes().to_vec();
            for n in [
                if down { 0 } else { GetIntData(s, 8, Some(m)) },
                GetIntData(s, 7, Some(m)),
                -1,
            ] {
                data.extend((n as i16).to_le_bytes());
            }
            for n in [wall, floor, GetIntData(s, 9, Some(m))] {
                data.extend(n.to_le_bytes());
            }
            data.push(GetIntData(s, 10, Some(m)) as u8);
            data.extend([0; 6]);
            data.extend((GetIntData(s, 14, Some(m)) as i16).to_le_bytes());
            if down {
                data.push(0);
            }
            return Some(Wave {
                index,
                parameter: target as i32,
                data,
                damage,
                scale: 1.,
                excluded: vec![],
                offset: [0; 3],
            });
        }
        let (id, col, range, offset, target) = match (index, t.skill, t.phase) {
            (21017, TYPHOON, TYPHOON_MOVE | TYPHOON_FIXED) => return self.storm_packet(r, m, t.selected?, t.category),
            (21003, THROW, THROW_RELEASE) => (THROW, 2, None, [0; 3], Some(self.thrown?)),
            (21008, SPIRE, SPIRE_JUMP) => (SPIRE, 1, None, [0; 3], t.target),
            (21016, LEG, LEG_HOLD | LEG_FREE) => (
                LEG,
                1,
                None,
                [if t.phase == LEG_HOLD { -28 } else { 34 }, 0, 0],
                t.selected,
            ),
            (21033, ELBOW, ELBOW_STRIKE) => (ELBOW, 1, Some(2), [92, 1, 60], t.selected),
            (21039, CYCLONE, CYCLONE_SPIN) => (CYCLONE, 1, Some(6), [0; 3], t.target),
            (21040, CYCLONE, CYCLONE_FINISH) => (
                CYCLONE,
                if t.category == 0 { 3 } else { 5 },
                Some(7),
                [0; 3],
                t.selected,
            ),
            (21034, SPIKE, SPIKE_DIVE) => (SPIKE, 1, Some(8), [0; 3], None),
            (21038, SPIKE, SPIKE_FINISH) => (SPIKE, 5, Some(9), [55, -1, 0], None),
            _ => return None,
        };
        let skill = GetSkill(&r.skills, id)?;
        let mut base = GetPower(skill, col, Some(m));
        if id == THROW {
            base = base.wrapping_mul(GetIntData(skill, 13, Some(m))) / 100;
        }
        if id == SPIRE && r.resources.equipment_damage.specific.spire() {
            base = crate::numeric::truncate_i32(f64::from(base) * f64::from(1.15_f32));
        }
        let damage = grappler::power(r, m, base, true, true, t.back);
        let bonus = grappler::level(r, m, skill_id::SUPLEX_SUB_POWER_UP, 0);
        let raw = range.map_or(100, |v| GetLevelData(skill, v, skill.level, Some(m)));
        let ratio = if index == 21038 {
            raw
        } else {
            raw * bonus.unwrap_or(100) / 100
        };
        let scale = ratio as f32 * if id == CYCLONE { 0.001 } else { 0.01 };
        let mut data = vec![];
        let mut parameter = 0;
        match index {
            21033 => {
                data.extend(scale.to_le_bytes());
                data.extend((damage as f32).to_le_bytes());
                data.extend(target.unwrap_or(65535).to_le_bytes());
            }
            21039 | 21040 => {
                data.extend(damage.to_le_bytes());
                data.extend((ratio as u16).to_le_bytes());
                data.extend(target.unwrap_or(65535).to_le_bytes());
            }
            21034 => {
                parameter = ratio;
                let value = GetPower(skill, 0, Some(m));
                data.extend(
                    (grappler::power(r, m, value, false, true, false) as f32).to_le_bytes(),
                );
                data.extend((damage as f32).to_le_bytes());
            }
            21038 => {
                parameter = ratio;
                for i in 4..8 {
                    let value = GetPower(skill, i, Some(m));
                    data.extend(
                        (grappler::power(r, m, value, i % 2 == 1, true, false) as f32)
                            .to_le_bytes(),
                    );
                }
            }
            _ => {
                data = wave_data(target, bonus);
                parameter = damage;
            }
        }
        let mut excluded: Vec<_> = target.into_iter().map(|k| Grab::target_identity(k as i32)).collect();
        if id == SPIRE {
            excluded = t
                .victims
                .iter()
                .filter(|(_, v)| v.1 == 0)
                .map(|(k, _)| Grab::target_identity(*k as i32))
                .collect();
            data = (excluded.len() as u16).to_le_bytes().to_vec();
            for pair in &excluded {
                for n in pair {
                    data.extend(n.to_le_bytes());
                }
            }
            if let Some(v) = bonus {
                data.extend((v as u16).to_le_bytes());
            }
        }
        Some(Wave {
            index,
            data,
            damage,
            scale,
            parameter,
            offset,
            excluded,
        })
    }

    /// 15 只通过已绑定的发送者创建。副本不重新排队发包，不为每个附层制造新的命中记录。
    fn spawn(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        v: Wave,
        position: [i32; 3],
        right: bool,
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let direction = if neutral(v.index, v.data.len()) {
            ObjectDirection::Neutral
        } else {
            right.into()
        };
        let right = direction.initial_right();
        let first = self.run.selected.map(|k| Grab::target_identity(k as i32));
        let initial = w
            .snapshot()
            .iter()
            .find(|c| c.network == first)
            .map(|c| (c.position, w.target_body_height(c.key).unwrap_or_default()));
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.objects[&v.index].clone(),
                level: v.parameter,
                master: r.network_identity.map(crate::action::Key::Character),
            },
            position,
            right,
            r.resources.now_ms,
            peer.map(|[n, u]| (n, Some(u))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing grab wave")?;
        if v.scale != 1. {
            o.scale_motion(v.scale)?;
        }
        if let Some(a) = &mut o.attack {
            SetCurrentAttackPower(a, v.damage as f32);
        }
        o.exclude_targets(&v.excluded);
        if v.index == BODY_OBJECT {
            o.bind_throw_body(v.parameter as u32, &v.data, self.impacts.clone())?;
        }
        // 65A1CF、65A51F 都通过 6DC200 读取同一受体表，前者仅含第一对伤害。
        if matches!(v.index, 21034 | 21038) {
            let mut damage = [0.; 4];
            for (n, value) in damage.iter_mut().zip(v.data.chunks_exact(4)) {
                *n = f32::from_le_bytes(value.try_into().unwrap());
            }
            // 6E18D0 → 6FCB60 将两份图形列表转给自身创建的爆炸物件，首击 21034 不接管。
            let trail = if v.index == 21038 {
                std::mem::take(&mut self.run.trail)
            } else {
                SpikeTrail::default()
            };
            o.install_spike(
                damage,
                Arc::downgrade(self.run.spike_targets.as_ref().context("裂石破天缺少受体表")?),
                trail,
            );
        }
        if v.index == 21017 {
            let (pos, h) = initial.unwrap_or((position, 0));
            let value = |i: usize| i32::from_le_bytes(v.data[i..i + 4].try_into().unwrap());
            let interval = u16::from_le_bytes([v.data[13], v.data[14]]);
            let width = i32::from(u16::from_le_bytes([v.data[15], v.data[16]]));
            o.bind_typhoon(
                r.resources.now_ms,
                interval.into(),
                width,
                [value(5), value(9)],
                first.context("missing Typhoon target")?,
                v.data[4],
                pos,
                h,
            )?;
            self.storm = Some(id);
        }
        if peer.is_none()
            && let Some(owner) = r.network_identity
        {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner: Some(owner),
                    identity: [u16::MAX; 2],
                    index: v.index,
                    parameter: v.parameter,
                    direction,
                    position: position.map(|n| n as i16),
                    data: [],
                },
                v.data,
            )));
        }
        if v.index == 21012 {
            if let Some(c) = &mut self.cannon {
                c.spawned = true;
            }
        } else if v.index == BODY_OBJECT {
            // 抛投的身体和触地波各自只接收一次，不能用一个标志吞掉后续 21003。
            if self.run.skill == THROW {
                self.run.body_spawned = true;
                if self.run.direction == 3 {
                    self.thrown = self.run.selected;
                }
            }
        } else {
            self.run.spawned = true;
        }
        if v.index == 21003 {
            self.thrown = None;
        }
        Ok(())
    }

    /// 施放者生成一次。抛投按实际接触点，其他冲击波读取角色的当前朝向。
    pub(super) fn wave(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        index: u16,
        landing: Option<[i32; 3]>,
    ) -> Result<()> {
        if !IsMyControlObject(r)
            || self.run.spawned
            || index == 21012 && self.cannon.as_ref().is_none_or(|c| c.spawned)
        {
            return Ok(());
        }
        let v = self.payload(r, m, index).context("invalid grab wave")?;
        let pos = landing.unwrap_or_else(|| point(r, v.offset));
        self.spawn(
            r,
            w,
            v,
            pos,
            (GetDirection(&r.resources) == MovementDirection::Right) ^ (index == BODY_OBJECT),
            None,
        )
    }

    /// 接收端从相同等级、装备与当前段反算参数，拒绝套用其他技能或重复创建。
    pub(in super::super) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        self.receive_data(r, m, w, &p, &p.data)
    }

    /// 先以本地持有列表复算完整 15，再接受同一身份的创建。
    fn receive_data<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        data: &[u8],
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || self.run.spawned
        {
            return Ok(false);
        }
        if neutral(p.index, data.len()) {
            if p.direction != ObjectDirection::Neutral {
                return Ok(false);
            }
        } else if !p.direction.horizontal() {
            return Ok(false);
        }
        if p.index == BODY_OBJECT
            && (self.run.body_spawned
                || w.instances
                    .iter()
                    .any(|o| !o.dead && o.body_target == Some(p.parameter as u32)))
        {
            return Ok(false);
        }
        if p.index == 21012 && self.cannon.as_ref().is_none_or(|c| !c.impact || c.spawned) {
            return Ok(false);
        }
        let value = if p.index == 21017
            && data.len() == 21
            && self.run.skill == TYPHOON
            && matches!(self.run.phase, TYPHOON_MOVE | TYPHOON_FIXED)
        {
            let Some(k) = self.run.selected else {
                return Ok(false);
            };
            if data[4] > 2 || (data[4] == 2) != (self.run.phase == TYPHOON_FIXED) {
                return Ok(false);
            }
            self.storm_packet(r, m, k, data[4])
        } else {
            self.payload(r, m, p.index)
        };
        let Some(v) = value else { return Ok(false) };
        if v.parameter != p.parameter || v.data.as_slice() != data {
            return Ok(false);
        }
        self.spawn(
            r,
            w,
            v,
            p.position.map(i32::from),
            p.direction.initial_right(),
            Some(p.identity),
        )?;
        Ok(true)
    }
}

impl Holds {
    /// 6F17DE…6F1921 的 21 字节参数区。固定物按静态列四调整攻击周期。
    fn storm_packet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        k: u32,
        kind: u8,
    ) -> Option<Wave> {
        let skill = GetSkill(&r.skills, TYPHOON)?;
        let mut data = Vec::with_capacity(21);
        for n in Grab::target_identity(k as i32) {
            data.extend(n.to_le_bytes());
        }
        data.push(kind);
        let [direct, area] = [0, 1].map(|i| {
            let value = GetPower(skill, i, Some(m));
            grappler::power(r, m, value, i == 1, true, false)
        });
        data.extend(direct.to_le_bytes());
        data.extend(area.to_le_bytes());
        let mut interval = grappler::level(r, m, TYPHOON, 8)?;
        if kind == 2 {
            interval = interval * GetIntData(skill, 4, Some(m)) / 100;
        }
        for v in [
            interval,
            GetIntData(skill, 3, Some(m)),
            grappler::level(r, m, TYPHOON, 9)?,
            grappler::level(r, m, TYPHOON, 10)?,
        ] {
            data.extend((v as u16).to_le_bytes());
        }
        Some(Wave {
            index: 21017,
            parameter: GetIntData(skill, 2, Some(m)),
            damage: area,
            data,
            scale: 1.,
            offset: [0; 3],
            excluded: vec![],
        })
    }

    /// 房间切换时角色先退出技能、物件世界稍后重置，旧实例不能继续控制受体。
    pub(in crate::jobs) fn storm_hold(
        &self,
        w: &ObjectWorld,
        id: [u16; 2],
    ) -> Option<crate::character::grab::Suspension> {
        if self.run.skill != TYPHOON {
            return None;
        }
        let storm = self.storm?;
        w.instances.iter().find(|o| o.id == storm)?.typhoon_hold(id)
    }

    /// 6588FF 使用施放者位置。提前结束只注销当前创建的实例，正常收尾保留结束动作。
    pub(in super::super) fn track_storm(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(id) = self.storm else { return Ok(()) };
        let Some(o) = w
            .instances
            .iter_mut()
            .find(|o| o.id == id && o.definition.index == 21017 && !o.dead)
        else {
            self.storm = None;
            return Ok(());
        };
        if o.typhoon_finished() {
            self.storm = None;
            return Ok(());
        }
        if self.run.skill != TYPHOON || r.hp.dead {
            self.storm = None;
            o.destroy()?;
            // 角色跟踪在物件推进之后执行，本帧就要交付停声命令。
            w.collect_outputs();
            return Ok(());
        }
        o.motion.position = r.position().map(|n| n as f32);
        o.motion.right = GetDirection(&r.resources) == MovementDirection::Right;
        Ok(())
    }

    /// 6E75A3、6E7614、6E764C 在最后一击重新读取当前等级与加成。
    pub(super) fn finish_storm(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let Some(id) = self.storm.take() else {
            return Ok(());
        };
        let Some(o) = w
            .instances
            .iter_mut()
            .find(|o| o.id == id && o.definition.index == 21017 && !o.dead)
        else {
            return Ok(());
        };
        let skill = &r.skills.skills[&TYPHOON];
        let damage = [2, 3].map(|i| {
            let value = GetPower(skill, i, Some(m));
            grappler::power(r, m, value, i == 3, true, false)
        });
        let size = GetLevelData(skill, 4, skill.level, Some(m))
            * grappler::level(r, m, skill_id::SUPLEX_SUB_POWER_UP, 0).unwrap_or(100)
            / 100;
        if let Some(floor) = o.end_typhoon(r.resources.now_ms, damage, size)? {
            w.effects.push(floor);
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 21008 的数据长度由实际人数确定，身份和重复检查与 receive_skill_object 一致。
    pub fn receive_spire(
        &mut self,
        p: &StationaryObjectPacket<0>,
        data: &[u8],
        seat: u8,
    ) -> Result<bool> {
        let Some(f) = self.profession.fighter_mut() else {
            return Ok(false);
        };
        f.suplex.holds.receive_spire(&self.runtime, &mut self.skill_environment.modifier,
            &mut self.objects, p, data, seat)
    }
}

impl Holds {
    /// 只在本次场景的空闲编号上按实际人数验证 21008 的附加数据。
    fn receive_spire(
        &mut self, r: &CharacterRuntime, m: &mut SkillModifierChain, world: &mut ObjectWorld,
        p: &StationaryObjectPacket<0>, data: &[u8], seat: u8,
    ) -> Result<bool> {
        if p.index != 21008
            || p.identity[0] != dnf_protocol::peer::passive_network(seat)
            || p.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        self.receive_data(
            r,
            m,
            world,
            p,
            data,
        )
    }
}
