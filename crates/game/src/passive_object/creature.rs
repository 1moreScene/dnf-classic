//! 609260…609CC0 生成的宠物物件。生命期属于原 OBJ，宠物可以在它们存续期间继续蓄力。
use super::*;
use crate::attack::AttackActiveStatus;
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};

#[derive(Default)]
pub(super) struct State {
    start: i32,
    pulse: i32,
    received: i32,
    initialized: bool,
    targets: Vec<([u16; 2], [i32; 3])>,
    target: Option<[u16; 2]>,
    parent: Option<[u16; 2]>,
    status: Option<AttackActiveStatus>,
    layers: Vec<AttachedClip>,
    stage: i32,
    particles: Vec<(Arc<crate::particle_scene::GraphicSource>, [i32; 3])>,
}

/// 6D66BA、6D6D1A 将整轮分摊到目标编号的各个余数。末段保留收尾时间。
fn pulse(index: u32, d: &[i32], level: i32) -> Result<(i32, i32, i32, i32, i32)> {
    if index == 60027 {
        let &[delay, interval, radius, ..] = d else {
            anyhow::bail!("missing CNHellRaid parameters")
        };
        return Ok((delay, interval, 10, 10, radius));
    }
    let &[duration, delay, count, tail, radius, ..] = d else {
        anyhow::bail!("missing rain parameters")
    };
    ensure!(count > 0 && level > 0, "invalid rain level");
    let total = count * level + 1;
    Ok((
        delay,
        (duration - delay - tail) / total,
        total,
        count,
        radius,
    ))
}

impl PassiveObject {
    /// 6D5BE0、6D80C0、6D7EC0、6D8770。所有剪辑沿当前 OBJ 路径装载。附层不会创建独立判交。
    pub(crate) fn install_creature(
        &mut self,
        pvf: &Archive,
        source: crate::creature::Attack,
        status: Option<&AttackActiveStatus>,
        now: i32,
    ) -> Result<()> {
        self.creature = Some(source);
        if let (Some(status), Some(attack)) = (status, &mut self.attack) {
            attack.active_status[0] = status.clone();
        }
        let index = self.definition.index;
        // 6D54A4 取低位方向的三组主体与附层，参数的十位不参与选择。
        let feather = 2 * (self.level.rem_euclid(10) % 3) as usize;
        if index == 60001 {
            self.select_motion(pvf, feather, now)?;
        }
        let def = &self.definition;
        if !matches!(
            index,
            60001
                | 60003
                | 60010
                | 60008
                | 60012
                | 60014
                | 60015
                | 60019
                | 60020
                | 60022
                | 60023
                | 60025
                | 60027
        ) {
            return Ok(());
        }
        let mut state = State {
            start: now,
            status: status.cloned(),
            ..Default::default()
        };
        let doc = &def.document;
        // 6D6480、6D6B00、6D82F0 在创建后只初始化一次喷口。60016 是 PTL 生成的独立物件。
        let position = self.position();
        for raw in &doc.string_data {
            let path = relative(&def.owner, raw)?;
            let particle = crate::global::particle::GetParticleInfo(pvf, &path)?;
            if particle.kind == "[passive object]" {
                self.outputs.push((
                    self.id,
                    position,
                    self.motion.right,
                    Command::Particle(path, [0; 3]),
                ));
                continue;
            }
            let source = crate::particle_scene::GraphicSource::load(pvf, &path)?;
            let offset = if matches!(index, 60008 | 60020) {
                [0; 3]
            } else {
                particle.creation_pos
            };
            state.particles.push((source, offset));
        }
        for (i, path) in doc.motions.iter().enumerate() {
            let layer = match index {
                60001 if i == feather + 1 => 1,
                60003 | 60010 | 60012 => -1,
                60022 => {
                    if i == 0 {
                        -2
                    } else {
                        2
                    }
                }
                60023 => 2,
                60027 => 1,
                _ => continue,
            };
            let clip = AttachedClip::load(pvf, &def.owner, path, 0, layer)?;
            if index == 60027 {
                state.layers.push(clip);
            } else {
                let mut node = clip.start(now, 0.)?;
                if index == 60023 {
                    let y =
                        crate::random::next_time_random(None, &mut self.random, &mut || now as u32)
                            % 60;
                    node.offset = [i as i32 * 40, 15 - y as i32];
                } else if index == 60022 {
                    node.offset = [0, if i == 0 { -5 } else { 5 }];
                }
                self.attached.push(node);
            }
        }
        if matches!(index, 60014 | 60015 | 60027) {
            let (_, _, total, count, _) = pulse(index, &doc.int_data, self.level)?;
            self.begin_contact_series(
                total.div_euclid(count) as usize + usize::from(total % count != 0),
            );
        }
        if index == 60020 {
            self.begin_contact_series(1);
        }
        if index == 60023 {
            self.class_sound("R_BELZ_SMOKE");
        }
        self.creature_motion = Some(Box::new(state));
        Ok(())
    }

    /// 6D8770 的法阵依次使用出现、循环、消失三个剪辑，主体的十秒回收期限不随图层重启。
    pub(super) fn advance_creature(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
    ) -> Result<()> {
        // 6D53B0、6D5A80 先检查实际地面坐标，再检查严格超过首个整数对应的毫秒数。
        if matches!(self.definition.index, 60001 | 60003 | 60010) && self.native_controls() {
            let [x, y, _] = self.position();
            if !self.can_move_to([x, y, 0], map, bodies, &mut None)
                || self
                    .creature_motion
                    .as_ref()
                    .is_some_and(|s| now - s.start > self.definition.document.int_data[0])
            {
                return self.destroy();
            }
        }
        let position = self.position();
        let frame = self.animation.as_ref().and_then(GetAnimationFrameIndex);
        let Some(state) = self.creature_motion.as_mut() else {
            return Ok(());
        };
        let d = &self.definition.document.int_data;
        let elapsed = now - state.start;
        let frost = self.definition.index == 60020;
        let burst = frost && frame.is_some_and(|n| n >= d[0] as usize);
        if !state.initialized && !state.particles.is_empty() && (!frost || burst) {
            for (src, offset) in &state.particles {
                let point = std::array::from_fn(|i| position[i] + offset[i]);
                crate::global::particle::AddParticleObject(
                    crate::particle_scene::MotionEmitter::new(src, point, 1., now),
                    &mut self.motion_emitters,
                );
            }
            state.initialized = true;
        }
        // 6D656E、6D6BEE 的落地烟雾和水花在首批粒子落下后开始。
        for (i, stream) in self.motion_emitters.iter_mut().enumerate() {
            stream.enabled = match self.definition.index {
                60014 if i == 0 => elapsed <= d[0] - d[3],
                60014 | 60015 => elapsed > d[3],
                60025 if i != 0 => elapsed >= d[4],
                _ => true,
            };
        }
        if burst
            && state.pulse == 0
            && !self.remote
            && let Some(target) = state.target
        {
            // 6D749D..6D7512 在同一帧向目标提交 4FAF50，冰晶 ANI 本身没有攻击框。
            let mut point = position;
            point[2] -= self.definition.document.floating_height.unwrap_or_default();
            self.native_hits.push(NativeHit {
                target: Key::Monster(target),
                contact: crate::collision::CollisionBox {
                    origin: point.map(|x| x as f32),
                    size: [0.; 3],
                },
                flags: [1, 1],
            });
            state.pulse = 1;
        }
        match self.definition.index {
            60008 | 60022 | 60023 if self.animation.as_ref().is_some_and(IsEnd) => {
                return self.destroy();
            }
            60027 if self.attached.iter().all(|a| IsEnd(&a.clock)) => {
                let count = self.definition.document.int_data[3];
                let i = if state.stage == 0 {
                    0
                } else if state.stage <= count {
                    1
                } else {
                    2
                };
                if state.stage <= count + 1 {
                    self.attached.clear();
                    self.attached.push(
                        state
                            .layers
                            .get(i)
                            .context("missing CNHellRaid motion")?
                            .start(now, 0.)?,
                    );
                    state.stage += 1;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 6D71B0 用 +48 的完整标识绑定一个目标。错误目标的 13h 不能消费该次冰晶命中。
    pub(super) fn creature_accepts(&self, target: Key) -> bool {
        self.creature_motion
            .as_ref()
            .and_then(|s| s.target)
            .is_none_or(|id| target == Key::Monster(id))
    }

    /// 6D6680、6D6CE0、6D8770 主动提交 4FAF50，不能再靠普通碰撞多算一次。
    pub(super) fn creature_direct(&self) -> bool {
        self.creature_motion.is_some()
            && matches!(self.definition.index, 60014 | 60015 | 60020 | 60027)
    }
}

impl ObjectWorld {
    /// 6D7610 按目标登记号排序。6D7780 和 6D84C0 的子物件继承创建者的攻击属性与技能参数。
    pub(crate) fn advance_creature_targets(
        &mut self,
        pvf: &Archive,
        targets: &[([u16; 2], [i32; 3])],
        net: Option<u16>,
        now: i32,
    ) -> Result<()> {
        let mut children = Vec::new();
        // 6D7878、6D732F 逐项注销冰晶。末个子实例离场后才允许回收父对象。
        let parents = self
            .instances
            .iter()
            .filter(|o| !o.dead && o.definition.index == 60020)
            .filter_map(|o| o.creature_motion.as_ref()?.parent)
            .collect::<std::collections::BTreeSet<_>>();
        for o in &mut self.instances {
            if o.dead || !o.native_controls() && o.definition.index != 60020 {
                continue;
            }
            let Some(source) = o.creature else { continue };
            let position = o.position();
            let identity = o.local_identity();
            let Some(s) = o.creature_motion.as_mut() else {
                continue;
            };
            let d = &o.definition.document.int_data;
            let elapsed = now - s.start;
            match o.definition.index {
                60014 | 60015 | 60027 => {
                    let (delay, interval, total, count, radius) =
                        pulse(o.definition.index, d, o.level)?;
                    if s.pulse >= total || elapsed <= delay + interval * s.pulse {
                        continue;
                    }
                    o.native_hits.clear();
                    o.history.reset_for_attack();
                    for &(id, point) in targets {
                        if i32::from(id[1]) % count != s.pulse % count
                            || crate::global::motion::GetDistanceObject(position, point, false)
                                > radius
                        {
                            continue;
                        }
                        o.native_hits.push(NativeHit {
                            target: Key::Monster(id),
                            contact: crate::collision::CollisionBox {
                                origin: point.map(|x| x as f32),
                                size: [0.; 3],
                            },
                            flags: [1, 1],
                        });
                    }
                    s.pulse += 1;
                }
                60019 => {
                    if !s.initialized {
                        s.targets.extend(targets.iter().copied().filter(|&(_, p)| {
                            crate::global::motion::GetDistanceObject(position, p, false) <= d[0]
                        }));
                        s.targets.sort_by_key(|(id, _)| *id);
                        s.initialized = true;
                    }
                    if let Some(&(id, _)) = s.targets.get(s.pulse as usize) {
                        if elapsed > d[1] * s.pulse {
                            s.pulse += 1;
                            if targets.iter().any(|(a, _)| *a == id) {
                                children.push((
                                    identity,
                                    d[2],
                                    position,
                                    ObjectDirection::from(o.motion.right),
                                    source,
                                    s.status.clone(),
                                    Some(id),
                                ));
                            }
                        }
                    } else if !parents.contains(&identity) {
                        o.destroy()?;
                    }
                }
                60020 => {
                    if let Some(id) = s.target
                        && let Some((_, [x, y, z])) = targets.iter().find(|(a, _)| *a == id)
                    {
                        o.motion.position = [
                            *x as f32,
                            *y as f32,
                            (*z + o.definition.document.floating_height.unwrap_or_default()) as f32,
                        ];
                    } else if s.target.is_some() && !o.remote {
                        o.destroy()?;
                    }
                }
                60025 if s.pulse < d[3] && elapsed > d[0] + d[1] * s.pulse => {
                    children.push((
                        identity,
                        d[2],
                        position,
                        ObjectDirection::from(o.motion.right),
                        source,
                        s.status.clone(),
                        None,
                    ));
                    s.pulse += 1;
                }
                _ => {}
            }
        }
        for (identity, index, position, direction, source, status, target) in children {
            let spawn = ObjectSpawn {
                definition: Arc::new(ObjectDefinition::load(pvf, index.try_into()?)?),
                // 408890 把场景网络号放在高字，6D783A 作为 4FA8F0 的第二参数传入。
                level: target.map_or(0, |[network, object]| {
                    (i32::from(network) << 16) | i32::from(object)
                }),
                master: Some(Key::Character(identity)),
            };
            let id = if let Some(net) = net {
                self.send_child(identity, net, spawn, position, direction, now)?
            } else {
                self.stationary_with_binding(spawn, position, direction.initial_right(), now, None)?
            };
            let o = self
                .instances
                .last_mut()
                .filter(|o| o.id == id)
                .context("missing creature child")?;
            o.install_creature(pvf, source, status.as_ref(), now)?;
            if let Some(state) = &mut o.creature_motion {
                state.parent = Some(identity);
                state.target = target
            }
        }
        Ok(())
    }

    /// 944CEC 只接受 60019、60025 已有父实例在本席内创建的后继。子模板、数量及参数复核后再占用编号。
    pub fn receive_creature_child(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        let Some(parent) = p.owner else {
            return Ok(false);
        };
        if !self.remote
            || p.identity[0] != parent[0]
            || p.identity[1] == u16::MAX
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(o) = self
            .instances
            .iter_mut()
            .find(|o| o.peer_id == Some(parent) && !o.dead)
        else {
            return Ok(false);
        };
        let Some(source) = o.creature else {
            return Ok(false);
        };
        if p.direction != ObjectDirection::from(o.motion.right)
            || p.position != o.position().map(|x| x as i16)
        {
            return Ok(false);
        }
        let Some(s) = o.creature_motion.as_mut() else {
            return Ok(false);
        };
        let d = &o.definition.document.int_data;
        if !matches!(o.definition.index, 60019 | 60025) || i32::from(p.index) != d[2] {
            return Ok(false);
        }
        let target = match o.definition.index {
            60019 => {
                let id = [(p.parameter >> 16) as u16, p.parameter as u16];
                if s.targets.iter().any(|(t, _)| *t == id) {
                    return Ok(false);
                }
                s.targets.push((id, p.position.map(i32::from)));
                Some(id)
            }
            60025 if p.parameter == 0 && s.received < d[3] => None,
            _ => return Ok(false),
        };
        let status = s.status.clone();
        s.received += 1;
        let def = Arc::new(ObjectDefinition::load(pvf, p.index.into())?);
        crate::global::projectile::SendCreatePassiveObjectPacket(
            self,
            def,
            p.clone(),
            Vec::new(),
            now,
            false,
            |o, _| {
                o.install_creature(pvf, source, status.as_ref(), now)?;
                if let Some(s) = &mut o.creature_motion {
                    s.parent = Some(parent);
                    s.target = target;
                }
                Ok(())
            },
        )?;
        Ok(true)
    }

    /// 没有攻击物件在场时不遍历地图，也不构造敌方位置列表。
    pub(crate) fn has_creature_targets(&self) -> bool {
        self.instances.iter().any(|o| {
            !o.dead
                && o.creature_motion.is_some()
                && matches!(
                    o.definition.index,
                    60014 | 60015 | 60019 | 60020 | 60025 | 60027
                )
        })
    }
}
