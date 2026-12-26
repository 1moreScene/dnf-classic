//! 509C30 将投掷表的每个元素交给 +2CC。空 PTL 仍有 OBJ、参数、朝向和偏移。
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::StationaryObjectPacket;

pub(super) struct Entry {
    after_frame: usize,
    offset: [i32; 3],
    parameter: i32,
    definition: Arc<ObjectDefinition>,
}

impl Entry {
    /// 5134B4 仍保留空文件名的脚本下标。非空且加载失败的 PTL 不能改为定点发射。
    pub(super) fn load(
        pvf: &Archive,
        rows: &[dnf_pvf::monster::behavior::ThrowAttack<'_>],
        slot: usize,
    ) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        for row in rows
            .iter()
            .filter(|row| row.index == slot && row.count != 0)
        {
            for item in row.objects.iter().filter(|s| s.filename.is_empty()) {
                out.push(Self {
                    after_frame: row.frame,
                    offset: item.offset,
                    parameter: row.power,
                    definition: Arc::new(ObjectDefinition::load(pvf, row.object)?),
                });
            }
        }
        Ok(out)
    }

    /// 4FA92B 把方向 4 换成当前朝向，4FA961 只镜像横向偏移。
    fn point(&self, m: &Monster) -> [i32; 3] {
        let [x, y, z] = m.position();
        let [dx, dy, dz] = self.offset;
        [x + if m.right { dx } else { -dx }, y + dy, z + dz]
    }
}

impl Monster {
    /// 509BC0 严格越帧，4FA983 的空指针分支用 4FA3A0。发射位在 PTL 和 ACT 槽之后。
    pub(super) fn throw_stationary(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        i: usize,
        now: i32,
        frame: usize,
    ) -> Result<()> {
        if !party.controller {
            return Ok(());
        }
        let data = self.data.clone();
        let rows = &data.skills[i].stationary;
        let base = self.thrown.len() - rows.len();
        for (j, row) in rows.iter().enumerate() {
            if self.thrown[base + j] || frame <= row.after_frame {
                continue;
            }
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                row.definition.clone(),
                row.point(self),
                self.right.into(),
                row.parameter,
                false,
            )?;
            self.thrown[base + j] = true;
        }
        Ok(())
    }

    /// 15h 已验证控制席和父子身份。按原攻击槽、方向、参数与出生点匹配未使用的投掷行。
    pub(super) fn receive_stationary_throw(
        &mut self,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        let State::Attack(i) = self.state else {
            return Ok(None);
        };
        let data = self.data.clone();
        let rows = &data.skills[i].stationary;
        if rows.is_empty() {
            return Ok(None);
        }
        let base = self.thrown.len() - rows.len();
        for (j, row) in rows.iter().enumerate() {
            if self.thrown[base + j]
                || row.definition.index != u32::from(p.index)
                || p.parameter != row.parameter
                || p.direction != self.right.into()
                || p.position.map(i32::from) != row.point(self)
            {
                continue;
            }
            self.install_stationary(p, row.definition.clone(), now)?;
            self.thrown[base + j] = true;
            return Ok(Some(true));
        }
        Ok(Some(false))
    }
}

impl Battle {
    /// 6D1D48 遍历仍在保护阶段的念气罩。离开、破罩或注销后回到原有受击类型。
    pub(super) fn refresh_nen_guards(&mut self) {
        // 本版所有 30517 均从 CNRebirthLeader 的投掷表创建，普通房无需扫描弹体。
        if !self
            .monsters
            .iter()
            .any(|m| m.leader.is_some() || m.nen_guard)
        {
            return;
        }
        let mut areas = Vec::new();
        for m in &self.monsters {
            for o in &m.objects.instances {
                if let Some((point, radius)) = o.nen_guard_area() {
                    areas.push((o.team.unwrap_or_else(|| m.team().into()), point, radius));
                }
            }
        }
        for m in &mut self.monsters {
            m.nen_guard = areas.iter().any(|&(team, point, radius)| {
                let pos = m.position();
                i32::from(m.team()) == team
                    && pos[2] <= radius * 3 / 2
                    && crate::character::equipment_effects::object_in_range(point, pos, radius)
            });
        }
    }
}
