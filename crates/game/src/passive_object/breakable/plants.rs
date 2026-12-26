//! 610710 的 CNHallucinationFlower、CNEntangleVineTrigger、CNMineTrap 共用场地与派生对象登记。
use super::*;
use Breakable::*;
use dnf_protocol::peer::{MAP_OBJECT_NETWORK, StationaryObjectPacket, passive_network};

/// +51C、+434(16)、+208 和 +20C 与 ACT 的角色选择、受击资格相互独立。
pub(crate) struct Target {
    pub id: Identity,
    pub camouflaged: bool,
    pub held: bool,
    pub foot: crate::world::CollisionFootprint,
}

/// 62C7A0、62C940、627ECE 与 62DC49 按派生类预读静止后继，提交时只复制句柄。
pub(super) struct Resources {
    children: Vec<Arc<ObjectDefinition>>,
    height: i32,
}

impl Resources {
    /// +F0 指向 4086E0，从 4ACBBA 保存的主体首帧高度取发射点，不能使用伤害框顶边。
    pub(super) fn load(
        a: &Archive,
        path: &str,
        doc: &PassiveObjectDocument,
        kind: Breakable,
    ) -> Result<Option<Box<Self>>> {
        let mut height = 0;
        let ids = match kind {
            HallucinationFlower => {
                ensure!(
                    doc.int_data.len() >= 5 && doc.motions.len() >= 6,
                    "missing flower slots"
                );
                let file = relative(
                    path,
                    doc.basic_motion.as_deref().context("missing flower body")?,
                )?;
                if a.source_directory().is_some() {
                    height = crate::animation::bounds::BodyFrames::default()
                        .first(a, &["dungeon-maps-resources.json"], &file, 1.)?
                        .context("missing flower height")?
                        .top;
                }
                vec![48021, 1070, 40006]
            }
            EntangleVineTrigger => {
                ensure!(
                    doc.int_data.len() >= 2 && doc.width.is_some(),
                    "missing vine slots"
                );
                vec![1030, 40006]
            }
            MineTrap => {
                ensure!(doc.int_data.len() >= 7, "missing mine slots");
                u32::try_from(doc.int_data[4]).ok().into_iter().collect()
            }
            _ => return Ok(None),
        };
        let children = ids
            .into_iter()
            .map(|id| ObjectDefinition::load(a, id).map(Arc::new))
            .collect::<Result<_>>()?;
        Ok(Some(Box::new(Self { children, height })))
    }
}

/// 4FA3A0 请求保留实际父对象、附加字节和当时的队伍。子物件可以比发射者更晚离场。
pub(in crate::passive_object) struct Child {
    source: Candidate,
    def: Arc<ObjectDefinition>,
    position: [i32; 3],
    level: i32,
    scale: Option<u16>,
    inherited_attack: Option<crate::combat::character_damage::InheritedAttack>,
    source_level: i32,
}

impl PassiveObject {
    /// 只接受确实登记了植物构造器的对象，不使用房间或怪物编号。
    pub(crate) fn plant_device(&self) -> bool {
        matches!(
            self.kind(),
            Some(HallucinationFlower | EntangleVineTrigger | MineTrap)
        )
    }

    /// 261 和怪物创建的花的子物件沿用原受控对象和 13h 历史，不让所属怪物再发一份本体攻击。
    pub(in crate::passive_object) fn monster_plant_attack(&self) -> bool {
        self.peer_id.is_some()
            && ((self.kind() == Some(MineTrap) && matches!(self.master, Some(Key::Monster(_))))
                || self.stage.plant_attack)
    }

    /// 62C860、627290、62D720 对 MAP 行与有直接创建者的物件采取不同初始动作。
    pub(super) fn start_plant(&mut self, now: i32) -> Result<()> {
        let map = self.peer_id.is_some_and(|id| id[0] == MAP_OBJECT_NETWORK);
        self.stage.device.reset = now;
        match self.kind() {
            Some(HallucinationFlower) => {
                self.team = Some(100);
                self.motion.right = self.definition.document.int_data[0] != 0;
                self.stage.initial_height = self.plant_resources().height;
                self.plant_state(if map { 2 } else { 4 }, now)?;
            }
            Some(EntangleVineTrigger) => {
                self.team = Some(if map { 100 } else { 200 });
                self.stage.mechanism.occupied = map;
                self.plant_state(if map { 3 } else { 2 }, now)?;
            }
            Some(MineTrap) => {
                self.set_plant_basis(self.level);
                self.plant_state(2, now)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// 62D757 从当前地下城 +B8 取基准等级。动态创建参数仍独立保留。
    pub(crate) fn set_plant_basis(&mut self, basis: i32) {
        if self.kind() == Some(MineTrap) {
            self.stage.mechanism.amount = basis;
            let d = &self.definition.document.int_data;
            self.attack.get_or_insert_with(AttackInfo::default).damage =
                crate::random::interpolate_range(d[0] as f32, d[1] as f32, basis - 1, 98) as f32;
        }
    }

    /// 62C890 只更换花冠，受击、开花和休眠不会重新启动主体。
    pub(super) fn plant_state(&mut self, state: u8, now: i32) -> Result<bool> {
        let old = self.stage.mechanism.cycle;
        match self.kind() {
            Some(HallucinationFlower) if (2..=6).contains(&state) => match state {
                4 => {
                    self.switch_map_motion(Some(3), now)?;
                    self.attach_slots(now, &[(2, 100)])?;
                }
                6 => {
                    self.stage.mechanism.timer = Some(now.wrapping_add(500));
                    self.stage.mechanism.pending = 0;
                }
                _ => {
                    if old == 4 && state == 2 {
                        self.switch_map_motion(None, now)?;
                    }
                    self.attached.clear();
                    let slot = match state {
                        2 => {
                            self.stage.device.active = false;
                            0
                        }
                        3 => {
                            self.stage.device.last = now;
                            1
                        }
                        _ => {
                            if self.random.next_value() % 2 == 0 {
                                5
                            } else {
                                4
                            }
                        }
                    };
                    self.attach_slots(now, &[(slot, 100)])?;
                    if state == 5 {
                        self.emit_destroy_particle()?;
                        self.stage.hits += 1;
                        if self.stage.hits > 4 && !self.remote {
                            self.destroy()?;
                        }
                    }
                }
            },
            Some(EntangleVineTrigger) if (2..=4).contains(&state) => {
                self.switch_map_motion(
                    match state {
                        2 => Some(0),
                        4 => Some(1),
                        _ => None,
                    },
                    now,
                )?;
                self.stage.returning = false;
            }
            Some(MineTrap) if matches!(state, 2 | 3) => {
                self.switch_map_motion((state == 3).then_some(0), now)?;
                self.history.reset_for_attack();
                if state == 2 {
                    self.stage.device.last = now;
                } else if let Some(name) = self.definition.document.string_data.first().cloned() {
                    self.class_sound(&name);
                }
            }
            _ => return Ok(false),
        }
        self.stage.mechanism.cycle = usize::from(state);
        Ok(true)
    }

    /// 627420、62CC70、62DB30 的声音和受击表现各端执行，控制者负责后继与销毁。
    pub(super) fn contact_plant(&mut self, fire: bool, cut: bool, now: i32) -> Result<()> {
        match self.kind() {
            Some(HallucinationFlower) => {
                self.class_sound("TRAP_GRASS_DIE");
                if !self.remote {
                    self.device_state(if fire { 6 } else { 5 }, vec![], now)?;
                }
            }
            Some(MineTrap) => {
                let d = &self.definition.document.int_data;
                let ignite = d[3] == 1 && fire;
                let height = d[0];
                self.script_effect(2, 1, [0, 0, height])?;
                if ignite {
                    self.ignite_plant(now);
                } else if cut {
                    self.destroy()?;
                } else {
                    self.stage.hits += 1;
                    let slot = 1 + self.random.next_value() as usize % 2;
                    self.switch_map_motion(Some(slot), now)?;
                    self.stage.returning = true;
                    if self.stage.hits > 3 {
                        self.destroy()?;
                    }
                }
            }
            Some(EntangleVineTrigger) if fire => {
                self.class_sound("BURN_VINE");
                self.ignite_plant(now);
            }
            _ => {}
        }
        Ok(())
    }

    /// 先停止判交，下次统一提交 15h 再回收父对象。远端等候原控制席的通知。
    fn ignite_plant(&mut self, now: i32) {
        self.damage_box_enabled = false;
        self.attack_enabled = false;
        self.stage.mechanism.timer = Some(now);
    }

    /// 只有三个植物类调用此接口，定义在工厂登记时共同装入。
    fn plant_resources(&self) -> &Resources {
        self.definition
            .breakable
            .as_ref()
            .and_then(|d| d.plants.as_deref())
            .expect("registered plant")
    }

    /// 4FA8F0 把方向 4 解析为当前左右方向，4FA3A0 收到的是实际世界坐标。
    fn plant_child(
        &self,
        index: u32,
        level: i32,
        position: [i32; 3],
        scale: Option<u16>,
    ) -> Result<Child> {
        let def = self
            .plant_resources()
            .children
            .iter()
            .find(|d| d.index == index)
            .context("missing plant child")?;
        let mut source = self.candidate();
        if let Some(Key::Monster(id)) = self.master {
            source.key = Key::Passive(Some(id), self.id);
        }
        Ok(Child {
            source,
            def: def.clone(),
            position,
            level,
            scale,
            inherited_attack: self.inherited_attack,
            source_level: self.source_level,
        })
    }

    /// 62D931 先查冷却，再用 4F8700 判足迹。排除表只约束启动，不替代 ANI 的实际攻击框。
    fn advance_mine(&mut self, now: i32, targets: &[Target]) -> Result<()> {
        if self.remote {
            return Ok(());
        }
        if self.stage.mechanism.cycle == 3 {
            if self.animation.as_ref().is_some_and(|a| a.finished) {
                self.device_state(2, vec![], now)?;
            }
        } else {
            let data = &self.definition.document.int_data;
            if now.wrapping_sub(self.stage.device.last) >= data[2]
                && self.scene.iter().any(|c| {
                    if matches!(c.kind,Kind::Monster(i) if data[7..].contains(&(i as i32))) {
                        return false;
                    }
                    targets
                        .iter()
                        .find(|t| Some(t.id) == c.network)
                        .is_some_and(|t| {
                            let f = t.foot;
                            f.position[2] == 0
                                && (f.width != 0 || f.depth != 0)
                                && self.footprint().overlaps(&f)
                        })
                })
            {
                self.device_state(3, vec![], now)?;
            }
        }
        Ok(())
    }

    /// 627C60 每超过 300 毫秒扫描一次。+1A0 返回 OBJ 的两个完整宽度值，此处判断中心距离。
    fn advance_vine(&mut self, now: i32, targets: &[Target], out: &mut Vec<Child>) -> Result<()> {
        let state = self.stage.mechanism.cycle;
        if !self.remote && self.animation.as_ref().is_some_and(|a| a.finished) {
            match state {
                2 => self.device_state(3, vec![], now)?,
                3 if !self.stage.mechanism.occupied => self.device_state(4, vec![], now)?,
                4 => return self.destroy(),
                _ => {}
            }
        }
        if state != 3 || now.wrapping_sub(self.stage.device.reset) <= 300 {
            return Ok(());
        }
        self.stage.device.reset = now;
        let [width, depth] = self.definition.document.width.unwrap();
        let victims: Vec<_> = self
            .device_targets(width, depth)
            .filter_map(|c| {
                let id = c.network?;
                (c.position[2] <= 0
                    && !matches!(c.key, Key::Summon(_))
                    && !targets.iter().any(|t| t.id == id && t.held))
                .then_some((id, c.position))
            })
            .collect();
        self.stage.device.targets.clear();
        self.stage
            .device
            .targets
            .extend(victims.iter().map(|(id, _)| *id));
        if victims.is_empty() {
            self.stage.device.last = now;
        } else {
            if !self.remote
                && now.wrapping_sub(self.stage.device.last) > self.definition.document.int_data[0]
            {
                for (_, [x, y, _]) in victims {
                    out.push(self.plant_child(1030, 0, [x, y, 0], None)?);
                }
                self.stage.device.last = now;
            }
        }
        Ok(())
    }

    /// 62CA60 只有休眠时检查方向、伪装和连续停留。62C7F0 只在花冠当前帧等于五时吐一次气体。
    fn advance_flower(&mut self, now: i32, targets: &[Target], out: &mut Vec<Child>) -> Result<()> {
        let [x, y, z] = self.position();
        let state = self.stage.mechanism.cycle;
        match state {
            2 => {
                let found = self.device_targets(200, 60).any(|c| {
                    !matches!(c.key, Key::Summon(_))
                        && (if self.motion.right {
                            c.position[0] >= x
                        } else {
                            c.position[0] <= x
                        })
                        && !targets
                            .iter()
                            .any(|t| Some(t.id) == c.network && t.camouflaged)
                });
                if !found {
                    self.stage.device.last = now;
                } else if !self.remote
                    && now.wrapping_sub(self.stage.device.last)
                        > self.definition.document.int_data[1]
                {
                    self.device_state(3, vec![], now)?;
                }
            }
            3 if !self.remote => {
                if !self.stage.device.active
                    && self
                        .attached
                        .first()
                        .is_some_and(|a| a.clock.frame == Some(5))
                {
                    self.stage.device.active = true;
                    out.push(self.plant_child(
                        48021,
                        10,
                        [
                            x + if self.motion.right { 70 } else { -70 },
                            y + 1,
                            z + self.stage.initial_height,
                        ],
                        None,
                    )?);
                } else if self.attached.is_empty() {
                    self.device_state(2, vec![], now)?;
                }
            }
            4 if self.animation.as_ref().is_some_and(|a| a.finished) => {
                self.plant_state(2, now)?;
            }
            5 if self.attached.is_empty() => {
                self.plant_state(2, now)?;
            }
            6 if !self.remote
                && self
                    .stage
                    .mechanism
                    .timer
                    .is_some_and(|t| now.wrapping_sub(t) >= 0) =>
            {
                let d = &self.definition.document.int_data;
                out.push(self.plant_child(1070, d[4], [x, y, z], Some(d[3] as u16))?);
                for _ in 0..=self.random.next_value() % 3 {
                    let dx = (self.random.next_value() % 70) as i32 - 35;
                    let dy = (self.random.next_value() % 30) as i32 - 15;
                    out.push(self.plant_child(
                        40006,
                        d[2],
                        [x + if self.motion.right { dx } else { -dx }, y + dy, z],
                        None,
                    )?);
                }
                self.destroy()?;
            }
            _ => {}
        }
        Ok(())
    }

    /// +194 在基类动作时钟之后执行。世界循环在离场前先取走本次所有子对象。
    pub(in crate::passive_object) fn advance_plant(
        &mut self,
        now: i32,
        targets: &[Target],
        out: &mut Vec<Child>,
    ) -> Result<()> {
        if self.kind() != Some(HallucinationFlower) && self.stage.mechanism.timer.is_some() {
            if self.remote {
                return Ok(());
            }
            if let Some((index, level)) = self.burn_child() {
                out.push(self.plant_child(index, level, self.position(), None)?);
            }
            return self.destroy();
        }
        match self.kind() {
            Some(HallucinationFlower) => self.advance_flower(now, targets, out),
            Some(EntangleVineTrigger) => self.advance_vine(now, targets, out),
            Some(MineTrap) => self.advance_mine(now, targets),
            _ => Ok(()),
        }
    }

    /// 62746D 取槽一，62DC1C 以副本等级插值。两个入口都以实际受击对象为创建者。
    fn burn_child(&self) -> Option<(u32, i32)> {
        let d = &self.definition.document.int_data;
        match self.kind()? {
            EntangleVineTrigger => Some((40006, d[1])),
            MineTrap => Some((
                d[4].try_into().ok()?,
                crate::numeric::truncate_i32(crate::random::interpolate_range(
                    d[5] as f32,
                    d[6] as f32,
                    self.stage.mechanism.amount - 1,
                    98,
                )),
            )),
            _ => None,
        }
    }
}

impl Child {
    /// 4AA360 按直接父对象继承来源快照。MAP 与角色的对象表分离，不能从控制者重新读取属性。
    fn install(
        &self,
        world: &mut ObjectWorld,
        id: Option<Identity>,
        remote: bool,
        now: i32,
    ) -> Result<()> {
        let old = std::mem::replace(&mut world.remote, remote);
        let result = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.def.clone(),
                level: self.level,
                master: Some(self.source.key),
            },
            self.position,
            self.source.right,
            now,
            id.map(|[net, uid]| (net, Some(uid))),
        );
        world.remote = old;
        result?;
        let o = world.instances.last_mut().context("missing plant child")?;
        o.team = self.source.team;
        o.stage.plant_attack = matches!(self.source.key, Key::Passive(Some(_), _));
        o.source_level = self.source_level;
        o.inherited_attack = self.inherited_attack;
        if !o.stage.plant_attack {
            o.map_source_level = Some(self.source_level);
        }
        // 控制端与 publish_creations 一样通过 published 在命中后统一发 17，避免 destroy 再排一次。
        if !remote && id.is_some() {
            o.action_requests = Some(Vec::new());
        }
        if let Some(s) = self.scale {
            o.apply_creation_data(&s.to_le_bytes())?;
        }
        Ok(())
    }

    /// 4FA519 根据本席分配对象号，1070 额外携带两个字节的百分比。
    fn publish(&self, world: &mut ObjectWorld, net: u16, now: i32) -> Result<PeerMessage> {
        let identity = world.allocate_summon(net, now)?;
        self.install(world, Some(identity), false, now)?;
        world.published.insert(identity);
        let data = self.scale.map(u16::to_le_bytes);
        Ok(StationaryObjectPacket {
            owner: self.source.network,
            identity,
            index: self.def.index as u16,
            parameter: self.level,
            direction: self.source.right.into(),
            position: self.position.map(|v| v as i16),
            data: [],
        }
        .message_with_additional_data(data.as_ref().map_or(&[], |v| v.as_slice())))
    }
}

impl PassiveObject {
    /// 94500B 在实际来源上检查状态、位置、附加字节与最大生成数，接收方不重复抽随机值。
    fn accept_plant_child<const N: usize>(
        &mut self,
        p: &StationaryObjectPacket<N>,
    ) -> Result<Option<Child>> {
        if p.direction != self.motion.right.into() {
            return Ok(None);
        }
        let position = p.position.map(i32::from);
        let [x, y, z] = self.position();
        let [tx, ty, tz] = position;
        let dx = if self.motion.right { tx - x } else { x - tx };
        let d = &self.definition.document.int_data;
        let state = self.stage.mechanism.cycle;
        let pending = self.stage.mechanism.pending;
        let mut scale = None;
        match (self.kind(), p.index, state) {
            (Some(HallucinationFlower), 48021, 3)
                if !self.stage.device.active
                    && N == 0
                    && p.parameter == 10
                    && dx == 70
                    && ty == y + 1
                    && tz == z + self.stage.initial_height =>
            {
                self.stage.device.active = true
            }
            (Some(HallucinationFlower), 1070, 6)
                if pending == 0
                    && p.parameter == d[4]
                    && position == self.position()
                    && p.data.as_slice() == (d[3] as u16).to_le_bytes() =>
            {
                self.stage.mechanism.pending = 1;
                scale = Some(d[3] as u16);
            }
            (Some(HallucinationFlower), 40006, 6)
                if (1..=3).contains(&pending)
                    && N == 0
                    && p.parameter == d[2]
                    && (-35..35).contains(&dx)
                    && (-15..15).contains(&(ty - y))
                    && tz == z =>
            {
                self.stage.mechanism.pending += 1
            }
            (Some(EntangleVineTrigger), 1030, 3)
                if N == 0
                    && p.parameter == 0
                    && tz == 0
                    && self
                        .definition
                        .document
                        .width
                        .is_some_and(|[w, h]| dx.abs() <= w && (ty - y).abs() <= h) => {}
            (Some(EntangleVineTrigger | MineTrap), _, _)
                if N == 0
                    && pending == 0
                    && position == self.position()
                    && self.burn_child() == Some((u32::from(p.index), p.parameter)) =>
            {
                self.stage.mechanism.pending = 1
            }
            _ => return Ok(None),
        }
        self.plant_child(p.index.into(), p.parameter, position, scale)
            .map(Some)
    }
}

impl ObjectWorld {
    /// 627DF5 和 627F58 对受体的 +118/+11C 操作组 10000，受体或触发器注销后仍要停止同一组。
    pub fn take_vine_audio(&mut self) -> Vec<(Identity, i32, i32, Option<&'static str>)> {
        let mut next = Vec::new();
        let mut changes = Vec::new();
        for o in self
            .instances
            .iter()
            .filter(|o| !o.dead && o.kind() == Some(EntangleVineTrigger))
        {
            for &id in &o.stage.device.targets {
                if next.contains(&id) {
                    continue;
                }
                let Some(c) = o.scene.iter().find(|c| c.network == Some(id)) else {
                    continue;
                };
                if !self.vine_audio.contains(&id) {
                    changes.push((id, c.position[0], 10000, Some("WALK_VINE_LOOP")));
                }
                next.push(id);
            }
        }
        for &id in &self.vine_audio {
            if !next.contains(&id) {
                changes.push((id, 0, 10000, None));
            }
        }
        self.vine_audio = next;
        changes
    }
    /// 先发 15h，再由父实例的输出队列提交 17h。MAP 后继需等控制席位的编号表可用。
    pub(in crate::passive_object) fn create_plant_children(
        &mut self,
        children: Vec<Child>,
        now: i32,
    ) -> Result<()> {
        for c in children {
            match c.source.network {
                Some([MAP_OBJECT_NETWORK, _]) => self.map_plant_children.push(c),
                Some([net, _]) => {
                    let message = c.publish(self, net, now)?;
                    self.messages.push(message);
                }
                None => c.install(self, None, false, now)?,
            }
        }
        Ok(())
    }

    /// MAP 行的 15h 在相应 17h 前交付，即使上面的物理循环已经回收了该行。
    pub(super) fn publish_map_plants(
        &mut self,
        seat: u8,
        actor: &mut ObjectWorld,
        now: i32,
    ) -> Result<()> {
        // 一株花在同一次 +194 连续交付全部后继。每组只查一次 17、移动一次队尾。
        let mut children = std::mem::take(&mut self.map_plant_children);
        for group in children.chunk_by(|a, b| a.source.network == b.source.network) {
            let parent = group[0].source.network;
            let at = self
                .messages
                .iter()
                .position(|m| {
                    m.opcode == dnf_protocol::peer::DESTROY_OBJECT
                        && DestroyObjectPacket::decode_body(&m.body)
                            .is_ok_and(|p| Some(p.0) == parent)
                })
                .unwrap_or(self.messages.len());
            self.messages.reserve(group.len());
            for c in group {
                self.messages
                    .push(c.publish(actor, passive_network(seat), now)?);
            }
            self.messages[at..].rotate_right(group.len());
        }
        children.clear();
        self.map_plant_children = children;
        Ok(())
    }

    /// 控制席从 MAP 或怪物实际持有的植物实例派生，绝不以发包玩家作直接父对象。
    pub(crate) fn receive_plant_child<const N: usize>(
        &mut self,
        p: &StationaryObjectPacket<N>,
        actor: Option<&mut ObjectWorld>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(o) = self
            .instances
            .iter_mut()
            .find(|o| o.remote && !o.dead && o.peer_id == p.owner && o.plant_device())
        else {
            return Ok(None);
        };
        let Some(child) = o.accept_plant_child(p)? else {
            return Ok(Some(false));
        };
        child.install(actor.unwrap_or(self), Some(p.identity), true, now)?;
        Ok(Some(true))
    }
}
#[cfg(test)]
mod tests;
