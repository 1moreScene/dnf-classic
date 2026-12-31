//! 4FA8F0 使用当前物件为直接创建者，保留其伤害来源。接收端不重新采样技能或发起子攻击。
use super::*;
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

struct Child {
    def: Arc<ObjectDefinition>,
    head: StationaryObjectPacket<0>,
    data: Vec<u8>,
    master: Key,
}

impl PassiveObject {
    /// 664214、663BDA、6653A5 从母体已经收到的同一份数据分别构造三个后继。
    fn emp_child(&self, slot: usize) -> Option<Child> {
        let Class::CNEmp(res) = &self.definition.class else {
            return None;
        };
        let s = self.additional.emp.as_ref()?;
        if self.dead || s.created[slot] {
            return None;
        }
        let def = res.children[slot].clone();
        let [x, y, z] = self.motion.spawn.position.map(round_coordinate);
        let (position, amount, data) = match (slot, self.received_state?) {
            // 6641EB 写了两倍持续时间，66421E…664224 传给 +2CC 的长度和指针却都是零。
            (0, EMP_FALLING) => ([x, y, z], s.damage[1], Vec::new()),
            // 663910 本机先收到状态 3 才发 22280。665427 在请求状态 5 之前已发 22281。
            (1, EMP_FIELD) => ([x, y, 0], s.damage[3], Vec::new()),
            (2, EMP_DISCHARGE | EMP_END) if self.remote || self.received_state == Some(EMP_END) => (
                [x, y, 0],
                s.damage[2],
                [x as f32, y as f32, 104.]
                    .into_iter()
                    .flat_map(f32::to_le_bytes)
                    .collect(),
            ),
            _ => return None,
        };
        let head = StationaryObjectPacket {
            owner: Some(self.local_identity()),
            identity: [u16::MAX, 0],
            index: def.index as u16,
            parameter: crate::numeric::truncate_i32(f64::from(amount)),
            position: position.map(|v| v as i16),
            direction: self.motion.right.into(),
            data: [],
        };
        Some(Child {
            def,
            head,
            data,
            master: self.candidate().key,
        })
    }
}

impl ObjectWorld {
    /// 6641C8 在母体的 23 字节装配后立即登记 22279。观察端等同一母体发来的 15h。
    pub(crate) fn start_emp_storm(&mut self, id: u32, now: i32) -> Result<()> {
        let i = self
            .instances
            .iter()
            .position(|o| o.id == id)
            .context("CNEmp not registered")?;
        let child = self.instances[i]
            .emp_child(0)
            .context("invalid CNEmp initialization")?;
        if !self.instances[i].remote {
            if self.instances[i].stationary_creation.is_some() {
                // 首帧可能跨过着地时刻。先保存 05h，等控制席分配 UID 后才能发布。
                self.instances[i]
                    .action_requests
                    .get_or_insert_with(Vec::new);
            }
            self.spawn_emp_child(i, 0, child, now, None)?;
        }
        Ok(())
    }

    /// 4FA3A0 先建立直接来源，后写 94500B 的自定义参数。22279 与母体相互登记，不共享命中历史。
    fn spawn_emp_child(
        &mut self,
        i: usize,
        slot: usize,
        c: Child,
        now: i32,
        peer: Option<Identity>,
    ) -> Result<()> {
        let parent = &self.instances[i];
        let publish =
            peer.is_none() && (parent.peer_id.is_some() || parent.stationary_creation.is_some());
        let mut head = c.head;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition: c.def,
                level: head.parameter,
                master: Some(c.master),
            },
            head.position.map(i32::from),
            head.direction.initial_right(),
            now,
            peer.map(|[net, id]| (net, Some(id))),
        )?;
        let o = self
            .instances
            .last_mut()
            .filter(|o| o.id == id)
            .context("EMP child not registered")?;
        o.apply_creator_data(&c.data, peer.is_none())?;
        if publish {
            head.identity = [u16::MAX, 0];
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(head, c.data)));
        }
        let identity = o.local_identity();
        if let Class::CNEmpBombExp(exp) = &o.definition.class
            && let Some(origin) = o.additional.emp_origin.take()
        {
            let tails = exp.tails.clone();
            let right = o.motion.right;
            self.start_emp_debris(self.instances.len() - 1, now, origin, right, tails);
        }
        let s = self.instances[i].additional.emp.as_mut().unwrap();
        s.created[slot] = true;
        if slot == 0 {
            s.bolt = Some(identity);
            self.link_emp_lightning(self.instances[i].id, id)?;
        }
        Ok(())
    }

    /// 51F090 → 663760。只有父物件已发布时才使用其实际网络号，包含本地召唤编号冲突后的重分配。
    pub(crate) fn bind_emp_publication(
        &mut self,
        i: usize,
        identity: Identity,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let (before, rest) = self.instances.split_at_mut(i);
        let child = &mut rest[0];
        let Some(Key::Passive(owner, id)) = child.master else {
            anyhow::bail!("EMP child without owner")
        };
        let parent = before
            .iter_mut()
            .find(|o| o.owner == owner && o.id == id)
            .context("missing EMP parent")?;
        let parent_id = parent.peer_id.context("unpublished EMP parent")?;
        if let Some(StationaryCreation::Additional(head, _)) =
            child.stationary_creation.as_deref_mut()
        {
            head.owner = Some(parent_id);
        }
        if matches!(child.definition.class, Class::CNEmpBombSub(_)) {
            parent.publish_action_requests(out, Some(EMP_FIELD))?;
        } else if matches!(child.definition.class, Class::CNEmpBombExp(_)) {
            parent.publish_action_requests(out, Some(EMP_DISCHARGE))?;
        } else if matches!(child.definition.class, Class::CNEmpLightningHit(_)) {
            parent
                .additional
                .emp
                .as_mut()
                .context("uninitialized CNEmp")?
                .bolt = Some(identity);
        }
        Ok(())
    }

    /// 94500B 校验父对象、席位、状态、坐标、朝向、创建参数、完整尾部和单次资格。
    pub fn receive_emp_child(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        let (p, data) = StationaryObjectPacket::decode_stationary_data(body)?;
        let Some(parent) = p.owner else {
            return Ok(false);
        };
        if !self.remote
            || !(22279..=22281).contains(&p.index)
            || p.identity == parent
            || p.identity[0] != passive_network(seat)
            || p.identity[0] != parent[0]
            || p.identity[1] == u16::MAX
            || self.instances.iter().any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(i) = self
            .instances
            .iter()
            .position(|o| o.remote && o.peer_id == Some(parent))
        else {
            return Ok(false);
        };
        let slot = usize::from(p.index - 22279);
        let Some(mut child) = self.instances[i].emp_child(slot) else {
            return Ok(false);
        };
        child.head.identity = p.identity;
        if child.head != p || child.data != data {
            return Ok(false);
        }
        self.spawn_emp_child(i, slot, child, now, Some(p.identity))?;
        Ok(true)
    }

    /// 4ADB77…4ADBA1 在父 OBJ 离场后改为继承它的创建者。6637E0 同根地面攻击由控制席结束。
    pub(in crate::passive_object) fn finish_emp_step(&mut self, now: i32) -> Result<()> {
        for i in 0..self.instances.len() {
            let o = &self.instances[i];
            if o.additional.emp.is_none() {
                continue;
            }
            if o.dead {
                let parent = Key::Passive(o.owner, o.id);
                let master = o.master;
                let owner = o.owner;
                for child in &mut self.instances {
                    if child.dead {
                        continue;
                    }
                    if child.master == Some(parent) {
                        child.master = master;
                    }
                    // 43EE30 沿父链递归至同一角色，663843 比较根对象而非某一枚母弹的编号。
                    if child.owner == owner
                        && child.native_controls()
                        && matches!(child.definition.class, Class::CNEmpBombSub(_))
                    {
                        child.destroy()?;
                    }
                }
                continue;
            }
            if o.remote {
                continue;
            }
            let slot = match o.received_state {
                Some(EMP_FIELD) => 1,
                Some(EMP_END) => 2,
                _ => continue,
            };
            if let Some(child) = o.emp_child(slot) {
                self.spawn_emp_child(i, slot, child, now, None)?;
            }
        }
        Ok(())
    }
}
