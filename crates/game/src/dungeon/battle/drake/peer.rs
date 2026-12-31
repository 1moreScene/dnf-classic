//! 945CFC 派发 1A，链条与喷射物仍由各自的 15h 创建。
use super::*;
impl Battle {
    pub(in crate::dungeon::battle) const DRAKE_COLUMN: u8 = 3;
    pub(in crate::dungeon::battle) const DRAKE_POINTS: u8 = 4;

    /// 7E4B80 只在对应攻击槽接收本次预警。核对原九格的抖动和不重复抽取。
    pub fn receive_drake_points<const N: usize>(
        &mut self,
        sender: u16,
        p: &SkillEffectPacket<N>,
    ) -> bool {
        if sender == self.local_actor() {
            return false;
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.identity && !m.acknowledged && m.master() == Some(sender))
        else {
            return false;
        };
        let Some(Parameters::Head(h)) = m.data.native.as_ref().and_then(|n| n.drake.as_deref())
        else {
            return false;
        };
        if !matches!(m.state,State::Attack(i) if m.data.skills[i].index==usize::from(p.skill)) {
            return false;
        }
        let [x, y, _] = m.position();
        let d = m.drake.as_mut().unwrap();
        if !d.points.is_empty() {
            return false;
        }
        match (p.skill, N) {
            (Self::DRAKE_COLUMN, 2) => {
                let tx = i32::from(u16::from_le_bytes([p.data[0], p.data[1]]));
                d.points
                    .extend(h.args[11..14].iter().map(|off| [tx, y + off]));
            }
            (Self::DRAKE_POINTS, 36) => {
                let mut remaining = GRID.to_vec();
                let mut points = Vec::new();
                for bytes in p.data.chunks_exact(4) {
                    let a = i32::from(i16::from_le_bytes([bytes[0], bytes[1]]));
                    let b = i32::from(i16::from_le_bytes([bytes[2], bytes[3]]));
                    let Some(i) = remaining.iter().position(|[dx, dy]| {
                        (-19..=20).contains(&(a - x + dx)) && (-10..10).contains(&(b - y - dy))
                    }) else {
                        return false;
                    };
                    remaining.swap_remove(i);
                    points.push([a, b]);
                }
                d.points = points;
            }
            _ => return false,
        }
        true
    }

    /// 4FA3A0 由龙头拥有吐息和自爆物件，迟到的包不能重建已清理的吐息。
    pub fn receive_drake_object(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30395 | 30512 | 30548) {
            return Ok(None);
        }
        if !self.accepts_stationary(sender, p) || !p.direction.horizontal() {
            return Ok(Some(false));
        }
        let child_source = p.index == 30512
            && self.monsters.iter().any(|child| {
                child.master() == Some(sender)
                    && child.summon.as_ref().is_some_and(|s| s.source == p.owner)
                    && child.drake.as_ref().is_some_and(|d| d.commanded)
            });
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && (m.master() == Some(sender) || child_source)
                && !m.acknowledged
        }) else {
            return Ok(Some(false));
        };
        let Some(Parameters::Head(h)) = m.data.native.as_ref().and_then(|n| n.drake.as_deref())
        else {
            return Ok(Some(false));
        };
        let def = match p.index {
            30395
                if !p.direction.initial_right()
                    && p.position[2] == 0
                    && matches!(p.parameter, 0 | 1)
                    && matches!(m.state,State::Attack(i) if m.data.skills[i].index==2)
                    && !m
                        .objects
                        .instances
                        .iter()
                        .any(|o| !o.dead && o.definition.index == 30395) =>
            {
                h.breath.clone()
            }
            30548
                if p.parameter == 0
                    && p.position[2] == 0
                    && m.drake
                        .as_ref()
                        .unwrap()
                        .points
                        .contains(&[p.position[0].into(), p.position[1].into()]) =>
            {
                h.objects.impact.clone()
            }
            30512 if p.parameter == 0 => h.blast.clone(),
            _ => return Ok(Some(false)),
        };
        m.install_stationary(p, def, now)?;
        if p.index == 30395 {
            m.objects.instances.last_mut().unwrap().attack_enabled = false;
        }
        Ok(Some(true))
    }
    /// 4FA610 使用原 PTL 校验整份运动块，观察端不再次发射。
    pub fn receive_drake_chain(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 30511 {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || p.motion.right
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
        {
            return Ok(Some(false));
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.owner && m.master() == Some(sender) && !m.acknowledged)
        else {
            return Ok(Some(false));
        };
        let Some(Parameters::Head(h)) = m.data.native.as_ref().and_then(|n| n.drake.as_deref())
        else {
            return Ok(Some(false));
        };
        let [x, y, z] = p.motion.position;
        let projectile = &h.chain;
        if x.checked_add(h.args[9]) != Some(p.parameter)
            || z != h.args[10]
            || !m.drake.as_ref().unwrap().points.contains(&[p.parameter, y])
            || projectile.movement(p.motion.position, false, projectile.initial_yaw()?)? != p.motion
        {
            return Ok(Some(false));
        }
        let attack = m.attack_values();
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = projectile
            .fire_at_level(
                &mut m.objects,
                now,
                p.motion.position,
                false,
                projectile.lifetime().unwrap_or(-1),
                [
                    i32::from(p.motion.rotation[0]),
                    i32::from(p.motion.rotation[1]),
                ],
                p.parameter,
            )
            .map(|o| o.id);
        m.objects.remote = remote;
        let handle = result?;
        let o = m
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == handle)
            .context("missing CNDrakeChain")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        Ok(Some(true))
    }
}
impl Battle {
    /// 角色作为 30396 的来源，接收者只安装在对应角色的物件世界。
    pub fn receive_drake_slow(
        &self,
        sender: u16,
        player: &mut PlayerCharacter,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if p.index != 30396
            || !self.accepts_stationary(sender, p)
            || p.owner.is_none()
            || p.owner != player.runtime.network_identity
            || !p.direction.horizontal()
            || p.parameter != 0
            || !(-29..=29).contains(&p.position[0])
            || p.position[1] != 0
            || !(0..100).contains(&p.position[2])
        {
            return Ok(false);
        }
        let Some(def) =
            self.monsters
                .iter()
                .find_map(|m| match m.data.native.as_ref()?.drake.as_deref()? {
                    Parameters::Offering { slower, .. } => Some(slower),
                    _ => None,
                })
        else {
            return Ok(false);
        };
        player.objects.create_stationary(
            def.clone(),
            p.position.map(i32::from),
            p.direction.initial_right(),
            0,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        Monster::install_drake_slow(player, def, now);
        Ok(true)
    }
}
