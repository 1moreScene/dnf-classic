//! 4FA3A0 的定点宠物物件和 05h 施放期间的逐项创建登记。动态物件仍由共用工厂更新。
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::active_status::ActiveStatus,
    passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld},
};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Emission {
    pub index: u16,
    pub parameter: i32,
    pub position: [i32; 3],
    pub direction: ObjectDirection,
}

impl Emission {
    /// 4FA3A0、4FA519。只有组队创建才占用本席的网络编号。方向值 4 在包内保留。
    pub fn emit(
        self,
        world: &mut ObjectWorld,
        pvf: &Archive,
        source: Attack,
        owner: [u16; 2],
        net: Option<u16>,
        now: i32,
    ) -> Result<u32> {
        let spawn = ObjectSpawn {
            definition: Arc::new(ObjectDefinition::load(pvf, u32::from(self.index))?),
            level: self.parameter,
            master: Some(crate::action::Key::Character(owner)),
        };
        let id = if let Some(net) = net {
            crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(
                world,
                owner,
                net,
                spawn,
                self.position,
                self.direction,
                now,
            )?
        } else {
            world.stationary_with_binding(
                spawn,
                self.position,
                self.direction.initial_right(),
                now,
                None,
            )?
        };
        let o = world
            .instances
            .last_mut()
            .filter(|o| o.id == id)
            .context("missing CRE object registration")?;
        o.creature = Some(source);
        Ok(id)
    }
}

#[derive(Default)]
pub struct Sequence {
    pub source: Option<Attack>,
    pub tier: usize,
    expected: Vec<(u16, i32)>,
    pub released: bool,
    pub bound: bool,
    pub finished: bool,
    pub frame: usize,
    pub start: i32,
    pub wave: Option<[i32; 3]>,
    pub until: Option<i32>,
    pub jumping: bool,
    pub descending_motion: bool,
    pub falling: bool,
    pub landed: bool,
    pub status: Option<AttackActiveStatus>,
}

impl Sequence {
    /// 准备观察席可复核的模板、参数及数量。技能再次发动时不会沿用前一批的余量。
    pub fn expect(&mut self, index: u16, parameter: i32) {
        self.expected.push((index, parameter));
    }

    /// 与 15h 回放共用物件初始化，所有子对象按当前施放快照取宠物属性。
    pub fn install(&self, world: &mut ObjectWorld, id: u32, pvf: &Archive, now: i32) -> Result<()> {
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CRE object")?;
        o.install_creature(
            pvf,
            self.source.context("missing CRE owner")?,
            self.status.as_ref(),
            now,
        )
    }

    /// 只有本次动作登记的请求可以触发物件工厂。先校验再消费，拒绝方向、身份、参数和重复物件。
    pub fn receive(
        &mut self,
        world: &mut ObjectWorld,
        pvf: &Archive,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        let Some(source) = self.source else {
            return Ok(false);
        };
        if p.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(i) = self
            .expected
            .iter()
            .position(|v| *v == (p.index, p.parameter))
        else {
            return Ok(false);
        };
        let neutral = matches!(
            p.index,
            60008 | 60014 | 60015 | 60019 | 60022 | 60027 | 60029..=60032
        );
        if neutral && p.direction != ObjectDirection::Neutral
            || !neutral && !p.direction.horizontal()
        {
            return Ok(false);
        }
        let definition = Arc::new(ObjectDefinition::load(pvf, u32::from(p.index))?);
        crate::global::projectile::SendCreatePassiveObjectPacket(
            world,
            definition,
            p.clone(),
            Vec::new(),
            now,
            false,
            |o, _| o.install_creature(pvf, source, self.status.as_ref(), now),
        )?;
        self.expected.swap_remove(i);
        Ok(true)
    }
}

/// 88AD05、88E9DA、885D33、88691F 的命中回调使用 CRE 的百分比和本次技能等级表。
pub fn hit_status(
    info: &CreatureSkillInfo,
    species: u32,
    tier: usize,
    source: Attack,
) -> Result<Option<AttackActiveStatus>> {
    let v = |i| {
        skill_value(
            info,
            tier,
            i,
            i32::from(source.level),
            i32::from(source.owner_level),
        )
        .context("missing creature status value")
    };
    let n = |i: usize| {
        info.integers
            .get(i)
            .copied()
            .context("missing creature status probability")
    };
    let (kind, probability, level, parameters) = match (species, tier) {
        (11, _) => (ActiveStatus::Stun, n(1)?, v(1)?, Vec::new()),
        (22..=24, 0) => (ActiveStatus::Stun, n(0)?, v(1)?, Vec::new()),
        (22..=24, 1) => (ActiveStatus::Stun, n(3)?, v(1)?, Vec::new()),
        (12, 0) => (ActiveStatus::Poison, n(2)?, v(2)?, vec![v(1)?]),
        (14, _) => (ActiveStatus::Poison, n(tier)?, v(2)?, vec![v(1)?]),
        (2, 1) => (ActiveStatus::Blind, 100, v(3)?, vec![v(1)?, v(2)?]),
        (8 | 10, 1) => (ActiveStatus::Slow, 100, v(3)?, vec![v(1)?, v(2)?]),
        (6, 1) => (ActiveStatus::Freeze, n(1)?, v(1)?, Vec::new()),
        _ => return Ok(None),
    };
    Ok(Some(AttackActiveStatus {
        status: kind as i32,
        probability: probability as f32,
        level,
        duration: skill_seconds_ms(
            info,
            tier,
            0,
            i32::from(source.level),
            i32::from(source.owner_level),
        )
        .context("missing CRE status duration")?,
        parameters,
    }))
}

/// 897F90 的派生宠物按状态 4、5 选择动作。被动由角色受击或光环入口处理。
pub fn supports(species: u32, tier: usize) -> bool {
    matches!(
        (species, tier),
        (2 | 3 | 6 | 9 | 18 | 41, 1) | (4 | 5 | 8 | 10 | 11 | 13 | 14 | 22..=24, 0 | 1) | (12, 0)
    )
}

impl Sequence {
    /// 根据当前状态和施放者实时位置生成 4FA3A0 的参数。观察席只记编号和参数，由报文决定位置。
    pub fn emissions(
        &self,
        info: &CreatureSkillInfo,
        species: u32,
        pet: [i32; 3],
        owner: [i32; 3],
        right: bool,
    ) -> Result<Vec<Emission>> {
        use ObjectDirection::Neutral;
        let dir = ObjectDirection::from(right);
        let [x, y, z] = pet;
        let [ox, oy, _] = owner;
        let n = |i: usize| {
            info.integers
                .get(i)
                .copied()
                .context("missing CRE object parameter")
        };
        let mut out = Vec::new();
        let mut emit = |index, parameter, position, direction| {
            out.push(Emission {
                index,
                parameter,
                position,
                direction,
            })
        };
        match (species, self.tier) {
            // 88A165、88A1D0。羽雨的等级在 6D6F90 用于计算总轮次。
            (4, 0) => emit(60017, 0, [x, y, 0], dir),
            (4, 1) => emit(60015, n(0)?, [ox, oy, 0], Neutral),
            (5, 0) => emit(60018, 0, pet, dir),
            (6, 1) => emit(60019, 0, owner, Neutral),
            (8, 0) => {
                for dy in [n(1)?, -n(1)?] {
                    emit(60013, 0, [GetDistancePos(ox, right, -50), oy + dy, z], dir)
                }
            }
            (9, 1) => {
                for i in 0..3 {
                    emit(60009, i, [ox, oy, z], dir)
                }
            }
            (10, 1) => emit(60012, 0, [GetDistancePos(ox, right, n(3)?), oy, z], dir),
            // 88AC20。八道落点和施法阵用同一个纵深基准。
            (11, 1) => {
                for [dx, dy] in [
                    [199, 0],
                    [117, -30],
                    [0, -40],
                    [-117, -30],
                    [-199, 0],
                    [-113, 35],
                    [0, 49],
                    [113, 35],
                ] {
                    emit(
                        60011,
                        0,
                        [GetDistancePos(x, right, dx), y + 41 + dy, z],
                        dir,
                    )
                }
            }
            (12, 0) => emit(60021, 0, [GetDistancePos(ox, right, 100), oy, n(4)?], dir),
            (13, 0) => {
                for _ in 0..2 {
                    emit(60022, 0, owner, Neutral)
                }
            }
            (13, 1) => emit(60023, 0, owner, dir),
            (14, 0) => emit(
                n(2)?.try_into()?,
                0,
                [GetDistancePos(x, right, 40), y, n(4)?],
                dir,
            ),
            (14, 1) => emit(n(3)?.try_into()?, 0, owner, Neutral),
            (18, 1) => emit(60014, n(0)?, owner, Neutral),
            (22..=24, 1) => emit(n(4)?.try_into()?, 0, pet, Neutral),
            // 88C9BA..88C9F7 的冲击物件与主体的 13h 判交独立。
            (41, 1) => emit(n(5)?.try_into()?, 0, pet, Neutral),
            _ => {}
        }
        Ok(out)
    }

    /// 88A289、88D65C、893E33、8857CA、8862B2、88677A、88B5AE 用主层帧序号锁定一次发射。
    pub fn due(&self, species: u32) -> bool {
        !self.released
            && self.source.is_some()
            && match (species, self.tier) {
                (4, 1) => self.frame >= 4,
                (5 | 12, 0) | (6 | 18, 1) | (13 | 14, _) => self.frame >= 3,
                (2 | 5 | 8 | 11, 1) => self.finished,
                (22..=24 | 41, 1) => self.landed,
                _ => true,
            }
    }

    /// 88EC40 从 CRE 读取三个分量和重力，88F0B0 在落地才触发冲击波。
    pub fn jump(
        &mut self,
        follow: &mut Follow,
        info: &CreatureSkillInfo,
        species: u32,
    ) -> Result<()> {
        // 88CC58 从第一项起读取三轴初速度。88CB31 在落地前不切换动作。
        self.descending_motion = species != 41;
        let first = if self.descending_motion { 5 } else { 0 };
        let &[dx, dy, dz] = info
            .integers
            .get(first..first + 3)
            .context("missing CRE jump velocity")?
        else {
            unreachable!()
        };
        ensure!(info.gravity > 0, "missing CRE gravity");
        for (axis, v) in follow
            .axes
            .iter_mut()
            .zip([if follow.right { dx } else { -dx }, dy, dz])
        {
            axis.velocity = v as f32;
        }
        follow.axes[2].acceleration = -info.gravity;
        follow.axes[2].acceleration_remaining_ms = -1;
        follow.previous = self.start;
        self.jumping = true;
        Ok(())
    }

    /// 88EFE9..88F134。速度过顶后换下落动作，到地改用击地动作并冻结三轴。
    pub fn advance_jump(&mut self, follow: &mut Follow, now: i32) -> Result<Option<usize>> {
        let elapsed = now - follow.previous;
        for axis in &mut follow.axes {
            axis.advance(elapsed, None)?;
        }
        follow.previous = now;
        let z = follow.axes[2];
        if z.velocity < 0. && z.position <= 0. {
            *follow = Follow::new(follow.position(), follow.right, 0, now);
            self.jumping = false;
            self.landed = true;
            self.until = None;
            return Ok(Some(1));
        }
        if self.descending_motion && !self.falling && z.velocity < 0. && z.position > 10. {
            self.falling = true;
            return Ok(Some(0));
        }
        Ok(None)
    }
}

/// 5348FA..53496B。第二个整数为零时才将能力键 10 累加到指定状态的穿刺力。
pub(super) fn piercing(info: &CreatureSkillInfo, source: Attack, tier: usize) -> Option<i32> {
    let [power, fixed] = *info.piercing?.get(tier)?;
    Some(if fixed == 0 {
        power.wrapping_add(source.bonuses.piercing)
    } else {
        power
    })
}

impl Rush {
    /// 88E1D0、890C60、88ED99。与前冲共用一次命中历史。平移、定时与等动作结束由同一物理更新处理。
    pub fn contact(
        pvf: &Archive,
        info: &CreatureSkillInfo,
        source: Attack,
        species: u32,
        tier: usize,
        follow: &mut Follow,
        owner: [i32; 3],
        now: i32,
    ) -> Result<Self> {
        let path = info
            .attacks
            .get(tier)
            .context("missing CRE contact attack")?;
        let mut attack = crate::attack::AttackInfo::from_script(&pvf.read(path)?)?;
        if let Some(status) = hit_status(info, species, tier, source)? {
            attack.active_status[0] = status;
        }
        let right = follow.right;
        let [x, y, z] = follow.position();
        let (pos, velocity, until) = match species {
            10 => (
                [GetDistancePos(owner[0], right, -50), owner[1], z],
                0,
                Some(now + info.integers[0]),
            ),
            22..=24 => ([x, y, z], info.integers[1], Some(now + info.integers[2])),
            _ => ([x, y, z], 0, None),
        };
        *follow = Follow::new(pos, right, z, now);
        follow.axes[0].velocity = if right { velocity } else { -velocity } as f32;
        Ok(Self {
            source,
            attack,
            touched: Default::default(),
            piercing: if matches!(species, 3 | 22..=24) {
                piercing(info, source, tier)
            } else {
                None
            },
            stopped: false,
            until,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dnf_protocol::peer::{CREATURE_NETWORK, passive_network};

    /// 取真正 LST、OBJ、ANI、ATK，通过 15h 在本席和观察席各建一份。数量、附效和重复包分别核对。
    #[test]
    fn creature_attack_objects() -> Result<()> {
        let pvf = crate::test_archive()?;
        let source = Attack {
            level: 50,
            owner_level: 50,
            bonuses: Default::default(),
        };
        let pos = [320, 200, 0];
        let net = passive_network(1);
        for (species, tier, id, count) in [
            (4, 0, 60017, 1),
            (4, 1, 60015, 1),
            (5, 0, 60018, 1),
            (6, 1, 60019, 1),
            (8, 0, 60013, 2),
            (9, 1, 60009, 3),
            (10, 1, 60012, 1),
            (11, 1, 60011, 8),
            (12, 0, 60021, 1),
            (13, 0, 60022, 2),
            (13, 1, 60023, 1),
            (14, 0, 60025, 1),
            (14, 1, 60027, 1),
            (18, 1, 60014, 1),
            (22, 1, 60029, 1),
            (23, 1, 60030, 1),
            (24, 1, 60031, 1),
            (41, 1, 60032, 1),
        ] {
            let mut local = ObjectWorld::default();
            let mut remote = ObjectWorld::default();
            local.install_scene([0x111, 9], false, Default::default());
            remote.install_scene([0x111, 9], true, Default::default());
            let owner = if species == 13 {
                [0x111, 9]
            } else {
                [CREATURE_NETWORK, 9]
            };
            let info = CreatureSkillInfo::load(&pvf, species)?.unwrap();
            let mut seq = Sequence {
                source: Some(source),
                tier,
                status: hit_status(&info, species, tier, source)?,
                ..Default::default()
            };
            let shots = seq.emissions(&info, species, pos, pos, false)?;
            assert_eq!(shots.len(), count, "CRE {species}");
            for shot in shots {
                assert_eq!(shot.index, id);
                seq.expect(shot.index, shot.parameter);
                let instance = shot
                    .emit(&mut local, &pvf, source, owner, Some(net), 0)
                    .with_context(|| format!("create CRE OBJ {id}"))?;
                seq.install(&mut local, instance, &pvf, 0)
                    .with_context(|| format!("install CRE OBJ {id}"))?;
            }
            let messages = local.take_messages();
            assert_eq!(messages.len(), count, "OBJ {id}");
            for msg in messages {
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert!(seq.receive(&mut remote, &pvf, &p, 0)?, "OBJ {id}");
                assert!(!seq.receive(&mut remote, &pvf, &p, 0)?);
            }
            assert_eq!(remote.instances.len(), count);
            for world in [&mut local, &mut remote] {
                for o in &world.instances {
                    assert_eq!(o.creature.unwrap().level, source.level);
                    if let (Some(status), Some(atk)) = (&seq.status, &o.attack) {
                        assert_eq!(atk.active_status[0].status, status.status);
                    }
                }
                for now in [0, 16, 100, 400, 800, 1200, 1600, 2200, 3200, 6200, 10500] {
                    world
                        .advance(now, pos, true)
                        .with_context(|| format!("advance CRE OBJ {id} at {now}"))?;
                }
            }
        }
        Ok(())
    }

    /// 6D783A 把完整目标标识装进参数，在观察席复查父、子标识和一次性命中。
    #[test]
    fn creature_frost_child_packet() -> Result<()> {
        let pvf = crate::test_archive()?;
        let info = CreatureSkillInfo::load(&pvf, 6)?.unwrap();
        let source = Attack {
            level: 50,
            owner_level: 50,
            bonuses: Default::default(),
        };
        let mut seq = Sequence {
            source: Some(source),
            tier: 1,
            status: hit_status(&info, 6, 1, source)?,
            ..Default::default()
        };
        let mut local = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        local.install_scene([0x111, 9], false, Default::default());
        remote.install_scene([0x111, 9], true, Default::default());
        let pos = [320, 200, 0];
        let net = passive_network(1);
        let shot = seq.emissions(&info, 6, pos, pos, true)?[0];
        seq.expect(shot.index, shot.parameter);
        let id = shot.emit(
            &mut local,
            &pvf,
            source,
            [CREATURE_NETWORK, 9],
            Some(net),
            0,
        )?;
        seq.install(&mut local, id, &pvf, 0)?;
        let parent = StationaryObjectPacket::<0>::decode_body(&local.take_messages()[0].body)?;
        assert!(seq.receive(&mut remote, &pvf, &parent, 0)?);
        let targets = [([0x211, 7], pos)];
        local.advance_creature_targets(&pvf, &targets, Some(net), 0)?;
        assert!(local.take_messages().is_empty());
        local.advance_creature_targets(&pvf, &targets, Some(net), 1)?;
        let children = local.take_messages();
        assert_eq!(children.len(), 1);
        let child = StationaryObjectPacket::<0>::decode_body(&children[0].body)?;
        assert_eq!(child.owner, Some(parent.identity));
        assert_eq!(child.parameter, 0x02110007);
        assert!(remote.receive_creature_child(&pvf, &child, 1)?);
        assert!(!remote.receive_creature_child(&pvf, &child, 1)?);
        let mut duplicate = child.clone();
        duplicate.identity[1] += 1;
        assert!(!remote.receive_creature_child(&pvf, &duplicate, 1)?);
        Ok(())
    }

    /// 6D6680、6D6CE0、6D8770 的余数分摊和 6D7780、6D84C0 的后继间隔不依赖主动作是否已结束。
    #[test]
    fn creature_attack_rounds() -> Result<()> {
        let pvf = crate::test_archive()?;
        let source = Attack {
            level: 50,
            owner_level: 50,
            bonuses: Default::default(),
        };
        let pos = [350, 200, 0];
        let targets = [([0x211, 1], pos), ([0x211, 2], [1300, 200, 0])];
        for (species, tier) in [(4, 1), (6, 1), (14, 0), (14, 1), (18, 1)] {
            let info = CreatureSkillInfo::load(&pvf, species)?.unwrap();
            let seq = Sequence {
                source: Some(source),
                tier,
                status: hit_status(&info, species, tier, source)?,
                ..Default::default()
            };
            let mut world = ObjectWorld::default();
            let shot = seq.emissions(&info, species, pos, pos, true)?[0];
            let id = shot.emit(&mut world, &pvf, source, [CREATURE_NETWORK, 9], None, 0)?;
            seq.install(&mut world, id, &pvf, 0)?;
            let mut contacts = 0;
            let mut children = std::collections::BTreeSet::new();
            for now in (0..=6100).step_by(20) {
                world.advance_creature_targets(&pvf, &targets, None, now)?;
                for o in &mut world.instances {
                    if o.take_native_contact_for(crate::action::Key::Monster(targets[0].0))
                        .is_some()
                    {
                        contacts += 1;
                    }
                    assert!(!o.has_native_contact_for(crate::action::Key::Monster(targets[1].0)));
                    if matches!(o.definition.index, 60020 | 60026) {
                        children.insert(o.id);
                    }
                }
                world.advance(now, pos, true)?;
            }
            match shot.index {
                60019 => assert_eq!(children.len(), 1),
                60025 => assert_eq!(children.len(), 3),
                60014 => assert_eq!(contacts, 3),
                60015 | 60027 => assert_eq!(contacts, 1),
                _ => unreachable!(),
            }
        }
        Ok(())
    }
}
