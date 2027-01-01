//! 7AD2D2 和 4ADA00 都登记独立末动作。子物件的行为经原有 15、33、16、17 流程执行。
use super::*;
use crate::action::{Candidate, Command, Identity, SpawnSummon};
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{
    MAP_OBJECT_NETWORK, StationaryObjectPacket, SummonActor, SummonActorPacket, SummonOptions,
    SummonPacket, passive_network,
};

/// 16 到达时短动画可能已结束。仅保留创建时按 ACT 解析的召唤资料，用完即撤销。
pub(super) struct Source {
    controller: u16,
    parent:Option<crate::action::Key>,
    packet: SummonPacket,
    waiting_for_behavior: bool,
    native_position: bool,
    fixed_position_axes:[bool;3],
    landing_child: Option<Box<crate::passive_object::LandingChild>>,
}

/// AEBD44…AEC1B1 的无召唤阵分支。被动对象直接读声明等级，使用七字节 ACT 参数。
pub(super) fn packet(source: Identity, s: &SpawnSummon) -> Result<SummonPacket> {
    SummonActorPacket {
        source,
        identity: [u16::MAX; 2],
        team: s.team.try_into()?,
        index: s.index.try_into()?,
        level: s.level.try_into()?,
        right: s.right,
        position: [
            s.position[0].try_into()?,
            s.position[1].try_into()?,
            s.position[2].try_into()?,
        ],
        stat: 0,
        actor: SummonActor::Monster(s.jump.map(|j| j.encode())),
        options: SummonOptions::action(s.duration, false),
    }
    .monster_packet()
}

impl Source {
    /// AEBD44 允许普通物件的当前 ACT 直接召唤。按 15h 已登记的本体、动作和本次行号重算参数。
    fn active(controller: u16, o: &crate::passive_object::PassiveObject, index: u16,
              delivered: usize, now: i32) -> Result<Option<(Self, bool)>> {
        let Some(id) = o.peer_id else { return Ok(None) };
        let Some(animation) = &o.animation else { return Ok(None) };
        let basic = o.action_pair()? == [0, 0];
        let program = if basic { o.definition.basic_program() } else { o.custom_program() };
        let Some(program) = program else { return Ok(None) };
        let Some(me) = o.summon_candidate(now)? else { return Ok(None) };
        let elapsed = if basic {
            now.wrapping_sub(o.motion.spawn.at)
        } else {
            animation.elapsed_time()
        };
        let Some((spec, fixed, last)) = program.active_monster_summon(me, animation, elapsed, delivered, index)? else {
            return Ok(None);
        };
        Ok(Some((Self::from_action(controller, o, me, packet(id, &spec)?, fixed), last)))
    }

    /// 523287 可先于同帧 4FAB70 发出 17h。仅把已登记的越地动作转成一次性来源，不延长实体寿命。
    pub(super) fn landing(controller: u16, id: Identity, world: &mut ObjectWorld, now: i32) -> Result<Option<Self>> {
        let Some(o) = world.instances.iter_mut().find(|o| o.dead && o.peer_id == Some(id)
            && !o.isMyControlObject() && o.particle.is_some()) else { return Ok(None) };
        if o.action_pair()? != [0, 0] { return Ok(None); }
        let Some(program) = o.definition.basic_program() else { return Ok(None) };
        if !program.declarations().any(|cmd| matches!(cmd, Command::Summon(_))) { return Ok(None); }
        let Some(me) = o.summon_candidate(now)? else { return Ok(None) };
        let Some((spec, fixed, child)) = o.landing_summon(me)? else { return Ok(None) };
        let mut source = Self::from_action(controller, o, me, packet(id, &spec)?, fixed);
        source.landing_child = child;
        Ok(Some(source))
    }

    /// 17h 先到时，原行为只能为自己已声明的静止后继登记一次 15h。16h 仍独立核验。
    pub(super) fn receive_landing_behavior(&mut self, sender: u16, p: &dnf_protocol::peer::BehaviorPacket,
                                           monsters: &mut [Monster]) -> bool {
        let Some(crate::action::Key::Monster(owner)) = self.parent else { return false };
        if self.controller != sender || !self.landing_child.as_ref().is_some_and(|c| c.behavior == *p) {
            return false;
        }
        let Some(m) = monsters.iter_mut().find(|m| m.identity() == owner) else { return false };
        m.objects.expect_landing_child(self.landing_child.take().unwrap());
        true
    }

    /// 当前 ACT 和同一帧的落地 ACT 共用坐标约束，17h 不改变 16h 的固定坐标和队伍。
    fn from_action(controller: u16, o: &crate::passive_object::PassiveObject, me: Candidate,
                   packet: SummonPacket, mut fixed: [bool; 3]) -> Self {
        // 静止物件按实际位置逐轴核对。PTL 只允许运动轴使用控制席在触发帧的坐标。
        for (axis, value) in fixed.iter_mut().enumerate() {
            *value |= o.particle.as_ref().is_none_or(|p| p.axes[axis].kind.is_empty()
                && p.rotation == [0; 3] && (axis != 2 || p.gravity == 0));
        }
        Self {
            controller, parent: me.master, packet, waiting_for_behavior: false,
            native_position: false, fixed_position_axes: fixed, landing_child: None,
        }
    }

    /// 15 登记时固定物件本身的身份和受控席位。含销毁的基础动作可能在同帧发出 16 和 17。
    pub(super) fn register_child(registry: &mut summon::Registry, controller:u16, world:&ObjectWorld) -> Result<()> {
        if let Some(o) = world.instances.last()
            && let Some(program) = o.definition.basic_program()
            && program.declarations().any(|c| matches!(c, Command::Destroy))
            && let Some(source) = Self::from_program(controller, o.candidate(), Some(program))?
        {
            registry.last_sources.insert(source.packet.source, source);
        }
        Ok(())
    }

    /// 4FAB70 的原生 OBJ 直接召唤没有 ACT；静态字段沿原类声明，位置由发包时的物件提供。
    pub(super) fn native(controller: u16, packet: SummonPacket) -> Self {
        Self { controller, parent:None,packet, waiting_for_behavior: false, native_position: true,fixed_position_axes:[false;3], landing_child: None }
    }

    /// 原生来源由 OBJ 的实例持有，不能在同一次 16 之后重新激活。
    pub(super) fn is_native(&self) -> bool { self.native_position }
    /// 末动作仍持有直接创建者的完整对象域，不能从21h网络域猜测它属于地图机关。
    pub(super) fn parent(&self)->Option<crate::action::Key> {self.parent}

    /// 只登记当前实例实际声明的固定召唤。登记本身不触发行为，也不推进战斗随机序列。
    pub(super) fn load(
        controller: u16,
        me: Candidate,
        def: &ObjectDefinition,
    ) -> Result<Option<Self>> {
        Self::from_program(controller, me, def.basic_program())
    }

    /// 末动作和地图机关的当前 ACT 都从原始声明核对无召唤阵的固定怪物。
    pub(super) fn from_program(
        controller: u16,
        me: Candidate,
        program: Option<&crate::action::Program>,
    ) -> Result<Option<Self>> {
        let (Some(id), Some(program)) = (me.network, program) else {
            return Ok(None);
        };
        for cmd in program.declarations() {
            if let Command::Summon(s) = cmd
                && let Some(spec) = s.fixed_monster(me)?
            {
                return Ok(Some(Self {
                    controller,
                    parent:me.master,
                    packet: packet(id, &spec)?,
                    waiting_for_behavior: program.external_only(),
                    native_position: false,
                    fixed_position_axes:s.fixed_position_axes(),
                    landing_child: None,
                }));
            }
        }
        Ok(None)
    }

    /// AEC051 的相对坐标取执行行为时的对象位置。绝对坐标和未继承的 Z 保留原声明。
    fn at_position(&self, position: [i16; 3]) -> SummonPacket {
        let mut expected = self.packet.clone();
        for (axis, value) in position.into_iter().enumerate() {
            if !self.fixed_position_axes[axis] {
                expected.monsters[0].position[axis] = value;
            }
        }
        expected
    }

    /// FFFF 可靠行为送达，或本机触发器已经实际完成了召唤指令。
    pub(super) fn triggered(&mut self, spec: &SpawnSummon) -> Result<()> {
        let actual = packet(self.packet.source, spec)?;
        ensure!(
            actual == self.at_position(actual.monsters[0].position),
            "ACT summon declaration mismatch"
        );
        self.packet = actual;
        self.waiting_for_behavior = false;
        Ok(())
    }

    /// AEBD44…AEC1B1 的 ACT 使用带符号坐标。仅对来源声明可在本机重算的点允许越界。
    pub(super) fn declared_position(&self, position:[i16;3])->bool {
        !self.native_position && self.packet.monsters.first().is_some_and(|m|m.position==position)
    }

    /// 网络实例号由控制者分配，其余字段必须与源物件及原 ACT 一致。
    pub(super) fn accepts(&self, sender: u16, p: &SummonPacket) -> bool {
        if self.waiting_for_behavior || self.controller != sender || p.monsters.len() != 1 {
            return false;
        }
        let mut expected = self.at_position(p.monsters[0].position);
        expected.monsters[0].identity = p.monsters[0].identity;
        *p == expected
    }
}

impl Monster {
    /// 7AD2D2…7AD41D 进入状态 5 后创建一次独立 ACT。其后的动作帧仍按当前房间存活对象检查。
    pub(super) fn advance_last_action<'a>(
        &mut self,
        controller: bool,
        others: impl Iterator<Item = &'a Monster>,
    ) -> Result<()> {
        let Some(definition) = self.data.last_action.clone() else {
            return Ok(());
        };
        let id = self.identity();
        let Some(death) = &mut self.death else {
            return Ok(());
        };
        let start = !death.last_started;
        if !start
            && !self
                .objects
                .instances
                .iter()
                .any(|o| o.definition.is_pooled())
        {
            return Ok(());
        }
        let scene = others.filter_map(Monster::object_candidate).collect();
        self.objects.install_last_scene(id, scene);
        if start {
            let remote = std::mem::replace(&mut self.objects.remote, !controller);
            let result = self.objects.stationary_with_binding(
                crate::passive_object::ObjectSpawn {
                    definition,
                    level: 0,
                    master: Some(crate::action::Key::Monster(id)),
                },
                death.origin,
                death.right,
                death.at,
                Some((MAP_OBJECT_NETWORK, Some(id[1]))),
            );
            self.objects.remote = remote;
            result?;
            death.last_started = true;
        }
        Ok(())
    }

    /// 末动作在 21h 域复用父对象的 UID。校验静止子对象的声明、方向、等级和出生坐标。
    fn matches_last_child(&self, p: &StationaryObjectPacket<0>) -> bool {
        let (Some(def), Some(death)) = (&self.data.last_action, &self.death) else {
            return false;
        };
        let mut me = Candidate {
            position: death.origin,
            right: death.right,
            level: 0,
            ..self.instance_candidate()
        };
        for cmd in def.commands() {
            match cmd {
                Command::Direction(dir) => me.right = dir.unwrap_or(!me.right),
                Command::Create(c) if c.particle.is_empty() && c.index == u32::from(p.index) => {
                    let mut creation = c.clone();
                    if let Some(coords) = creation.coordinates.take() {
                        let Some(offset) = creation.received_offset(&coords, me, me, p.position.map(i32::from))
                        else { continue };
                        creation.position = offset;
                    }
                    creation.place(me, me, me);
                    if creation.level == p.parameter
                        && creation.direction == Some(p.direction)
                        && creation.position == p.position.map(i32::from)
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}

impl Battle {
    /// 16h 可靠消息可早于普通 33h。仅当前物件仍在场时校验，拒绝冒用席位和未到达的动作。
    pub(super) fn active_summon_source(&self, sender: u16, seat: usize, p: &SummonPacket,
                                       now: i32) -> Result<Option<(Source, bool)>> {
        let [row] = p.monsters.as_slice() else { return Ok(None) };
        if p.source[0] != passive_network(seat as u8) || self.summons.delivered_actions.contains(&p.source) {
            return Ok(None);
        }
        let Some(o) = self.monsters.iter().flat_map(|m| &m.objects.instances).find(|o|
            !o.dead && o.peer_id == Some(p.source) && o.isMyControlObject() == (sender == self.local_actor()))
        else { return Ok(None) };
        let delivered = self.summons.active_deliveries.get(&p.source).copied().unwrap_or(0);
        Source::active(sender, o, row.index, delivered, now)
    }

    /// 按原生物件的原类声明保留直接来源，控制者由该物件原 15 的席位域确定。
    pub(super) fn register_native_summoner(&mut self, sender: u16, source: Identity, index: u16) -> Result<()> {
        if self.summons.last_sources.contains_key(&source) { return Ok(()); }
        let Some(seat)=self.roster.members.iter().position(|id| *id==Some(sender)) else { return Ok(()); };
        if source[0]!=passive_network(seat as u8) { return Ok(()); }
        for m in &self.monsters {
            if let Some(packet)=m.objects.native_summoner(source, index)? {
                let mut declaration=Source::native(sender,packet);
                // 6C2370 取静止生成器的实际位置。移动中的原生召唤物仍按收到的坐标创建。
                if m.objects.stationary_summoner(source) {declaration.fixed_position_axes=[true;3];}
                self.summons.last_sources.insert(source,declaration);
                break;
            }
        }
        Ok(())
    }

    /// 独立物件先排入一次原 16，再由同一怪物工厂、继承规则和频道外生命周期装配。
    pub(super) fn resolve_native_object_summons(&mut self,pvf:&Archive,map:&CNRDMap,
        player:&mut PlayerCharacter,now:i32)->Result<()> {
        let local=self.local_actor();
        let requests=self.monsters.iter_mut().flat_map(|m|m.objects.take_native_summons()).collect::<Vec<_>>();
        for packet in requests {
            let Some(first) = packet.monsters.first() else { continue };
            self.register_native_summoner(local, packet.source, first.index)?;
            if self.summons.last_sources.contains_key(&packet.source) {
                self.summon(pvf,map,player,packet,now)?;
            }
        }
        Ok(())
    }

    /// 944CEE 的独立静止物件直接入来源的物件场景。攻击控制权与父怪物的死亡确认分开。
    fn install_last_child(
        &mut self,
        pvf: &Archive,
        i: usize,
        controller: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<()> {
        let def = Arc::new(ObjectDefinition::load(pvf, p.index.into())?);
        let remote = controller != self.local_actor();
        let world = &mut self.monsters[i].objects;
        let old = std::mem::replace(&mut world.remote, remote);
        let created = world.stationary_with_binding(
            crate::passive_object::ObjectSpawn {
                definition: def.clone(),
                level: p.parameter,
                master: None,
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            Some((p.identity[0], Some(p.identity[1]))),
        );
        world.remote = old;
        created?;
        let actor = world
            .instances
            .last()
            .context("missing last action child")?;
        if let Some(source) = Source::load(controller, actor.candidate(), &def)? {
            self.summons.last_sources.insert(p.identity, source);
        }
        if !remote {
            world.published.insert(p.identity);
            self.summons.shots.insert(p.identity);
            if self.roster.members.iter().flatten().count() > 1 {
                self.summons.last_creations.push(p.message());
            }
        }
        world.resolve_directed(now)?;
        Ok(())
    }

    /// 15 以登记的末动作为来源，旧房、重放、非控制者和不符的 ACT 参数均不能创建。
    pub fn receive_last_child(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some([MAP_OBJECT_NETWORK, uid]) = p.owner else {
            return Ok(None);
        };
        let Some(i) = self.monsters.iter().position(|m| {
            m.identity()[1] == uid && m.data.last_action.is_some() && m.matches_last_child(p)
        }) else {
            return Ok(None);
        };
        let m = &self.monsters[i];
        let key = (m.identity(), p.index);
        if sender == self.local_actor()
            || m.master() != Some(sender)
            || self
                .roster
                .members
                .iter()
                .position(|s| *s == Some(sender))
                .map(|seat| passive_network(seat as u8))
                != Some(p.identity[0])
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || self.summons.last_children.get(&key).is_some_and(|children| {
                children.contains(&p.identity) || children.len() >= m.data.last_action.as_ref()
                    .and_then(|def| def.basic_program())
                    .map_or(1, |act| act.frame_creations(p.index.into()).max(1))
            })
        {
            return Ok(Some(false));
        }
        self.install_last_child(pvf, i, sender, p, now)?;
        self.summons.last_children.entry(key).or_default().insert(p.identity);
        Ok(Some(true))
    }

    /// 944F0D 按父物件创建时的席位验收怪物和 APC 的移动子物件，父物件的 17h 可以先到。
    pub fn receive_monster_moving_child(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.owner[0] != passive_network(seat as u8)
            || p.identity[0] != p.owner[0]
            || p.identity[1] == u16::MAX
            || p.identity == p.owner
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
            || self.has_object(p.identity)
        {
            return Ok(false);
        }
        for m in &mut self.monsters {
            let previous = std::mem::replace(&mut m.objects.remote, true);
            let received = m.objects.receive_moving_child(pvf, p, now);
            m.objects.remote = previous;
            if received? {
                self.summons.shots.insert(p.identity);
                return Ok(true);
            }
        }
        // 33h 在 APC 自己的物件表登记后继。来源可以在同组行为内销毁，按未消费的声明核对 15h。
        for a in &mut self.apcs {
            if a.master == Some(sender) && a.player.objects.receive_moving_child(pvf, p, now)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 946928 已登记被动对象的 [WARNING]。只接受同席发来的 48012，仍以原 OBJ 为创建者。
    pub fn receive_monster_act_warning<const N: usize>(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.owner.is_none_or(|id| id[0] != passive_network(seat as u8) || id[0] != p.identity[0])
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
        {
            return Ok(false);
        }
        for m in &mut self.monsters {
            let previous = std::mem::replace(&mut m.objects.remote, true);
            let received = m.objects.receive_act_warning(pvf, p, now);
            m.objects.remote = previous;
            if received? {
                self.summons.shots.insert(p.identity);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 仅动作真正发出的 CREATE 才能创建物件。新物件首帧也可以立即发出召唤。
    pub(super) fn resolve_last_actions(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        let seat = self
            .roster
            .members
            .iter()
            .position(|s| *s == Some(local))
            .context("missing last action controller")?;
        let mut requests = vec![];
        for i in 0..self.monsters.len() {
            let (before, rest) = self.monsters.split_at_mut(i);
            let (m, after) = rest.split_first_mut().unwrap();
            // AEBA74 的创建者可为仍在运行的被动对象。按 PTL 分流到 4FA3A0 或 4FA610，
            // 保留该实例的身份和控制席，不能等父怪物死亡才处理。
            let network = passive_network(seat as u8);
            // 523287 同帧落地和注销，上一轮已提交的固定召唤沿用末动作的单次交付校验。
            for (me, def, action) in m.objects.last_sources.extract_if(.., |(me, _, _)|
                me.network.is_some_and(|id| id[0] == network)) {
                if let Some(source) = Source::from_program(local, me, def.program_at(action))?
                    && !self.summons.delivered_actions.contains(&source.packet.source) {
                    self.summons.last_sources.entry(source.packet.source).or_insert(source);
                }
            }
            // 非末动作同样能向自身提交多条 SUMMON MONSTER。只在控制席交付实际行为，
            // 观察席的 33h 可以重放动画和粒子，但不能据其本地随机序列再次生成怪物。
            for (origin, _, cmd) in m.objects.directed.extract_if(.., |(origin, target, cmd)| {
                matches!(cmd, Command::SpawnSummon(s) if s.kind == dnf_pvf::summon::Kind::Monster && !s.circle)
                    && origin.network == target.network
                    && origin.network.is_some_and(|id| !self.summons.last_sources.contains_key(&id))
            }) {
                if let Some(id) = origin.network && id[0] == network && let Command::SpawnSummon(spec) = cmd {
                    requests.push(packet(id, &spec)?);
                }
            }
            if !m.objects.outputs.is_empty() {
                let children: Vec<_> = m.objects.outputs.extract_if(.., |(_, _, _, cmd)| {
                    matches!(cmd, Command::Create(c) if c.parent.is_some_and(|id|id[0]==network)
                        && c.controller.is_some_and(|id|id[0]==network))
                }).collect();
                for (_, _, _, cmd) in children {
                    let Command::Create(c) = cmd else { unreachable!() };
                    m.objects.reserved_summons.extend(player.objects.summon_ids.iter().copied());
                    let spawn = crate::passive_object::ObjectSpawn {
                        definition: ObjectDefinition::load(pvf, c.index)?.into(),
                        level: c.level,
                        master: c.master,
                    };
                    let parent = c.parent.context("missing ACT child owner")?;
                    let direction = c.direction.context("missing child direction")?;
                    let uid = if c.warning.is_some() {
                        let particle = (!c.particle.is_empty())
                            .then(|| crate::passive_object::load_motion(pvf, &c.particle))
                            .transpose()?;
                        m.objects.act_warning(pvf, spawn.definition, particle, &c, direction, now)?
                    } else if c.particle.is_empty() {
                        m.objects.send_child(parent, network, spawn, c.position, direction, now)?
                    } else {
                        let motion = crate::passive_object::load_motion(pvf, &c.particle)?;
                        m.objects.create_moving(spawn, motion, c.position, direction.initial_right(),
                            now, Some((parent, network)))?
                    } as u16;
                    let id = [network,uid];
                    player.objects.summon_ids.insert(uid);
                    m.objects.published.insert(id);
                    self.summons.shots.insert(id);
                }
            }
            if m.data.last_action.is_none() || m.death.is_none() {
                // 怪物的普通攻击也能创建拥有独立召唤行为的物件，不依赖怪物自身死亡。
                if !m.objects.directed.is_empty() {
                    self.summons.take_last_requests(&mut m.objects, local, &mut requests)?;
                }
                continue;
            }
            // 命中可能发生在该怪物的物件更新之后。只补本次入场与第零帧，不重复推进物理。
            if m.death.as_ref().is_some_and(|d| !d.last_started) {
                m.advance_last_action(
                    m.master() == Some(local),
                    before.iter().chain(after.iter()),
                )?;
                m.objects.resolve_directed(now)?;
            }
            let parent = [MAP_OBJECT_NETWORK, m.identity()[1]];
            let creations: Vec<_> = m.objects.outputs.extract_if(.., |(_, _, _, cmd)| {
                matches!(cmd, Command::Create(c) if c.parent == Some(parent) && c.particle.is_empty())
            }).collect();
            for (_, _, _, cmd) in creations {
                let Command::Create(c) = cmd else { continue };
                let network = passive_network(seat as u8);
                let used = self
                    .summons
                    .retired
                    .iter()
                    .filter(|id| id[0] == network)
                    .map(|id| id[1])
                    .collect();
                let uid = summon::allocate(player, &used)?;
                let p = StationaryObjectPacket {
                    owner: Some(parent),
                    identity: [network, uid],
                    index: c.index.try_into()?,
                    parameter: c.level,
                    direction: c.direction.context("missing ACT direction")?,
                    position: [
                        c.position[0].try_into()?,
                        c.position[1].try_into()?,
                        c.position[2].try_into()?,
                    ],
                    data: [],
                };
                self.install_last_child(pvf, i, local, &p, now)?;
                player.objects.summon_ids.insert(uid);
            }
            self.summons
                .take_last_requests(&mut self.monsters[i].objects, local, &mut requests)?;
        }
        for p in requests {
            // 同一行为可以有多个位置。上一条成功进入工厂以后，才用下一条声明复核坐标和次数。
            if !self.summons.last_sources.contains_key(&p.source)
                && self.active_summon_source(local, seat, &p, now)?.is_none() {
                continue;
            }
            self.summon(pvf, map, player, p, now)?;
        }
        Ok(())
    }

    /// 普通 33 可晚于可靠 17、16。独立动作复用地图行号，交付过的行为不能再进入角色召唤队列。
    pub fn receive_map_behavior(
        &mut self,
        world: &mut ObjectWorld,
        p: &dnf_protocol::peer::BehaviorPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(o) = world.instances.iter().find(|o| !o.dead && o.peer_id == Some(p.source)) else {
            return Ok(false);
        };
        // 末动作复用的编号可能已过期。仍在场的自定义动作还要处理后续帧的子物件。
        if self.summons.delivered_actions.contains(&p.source)
            && (o.custom_program().is_none() || o.action_pair()? != p.action)
        {
            return Ok(false);
        }
        // AED095、AFD461 由接收者控制端发 FFFF 行为。保留已验证的声明供后续 16 校验，
        // 不能让远端重放的召唤指令在队员召唤表中创建第二份怪物。
        let external = p.trigger == u16::MAX && o.action_pair()? == [0, 0]
            && o.definition.basic_program().is_some_and(|a| a.external_only());
        let source = if external {
            Source::load(self.host_actor(), o.candidate(), &o.definition)?
        } else { None };
        let start = world.directed.len();
        world.receive_behavior(p, now)?;
        if let Some(mut source) = source {
            for (origin, target, command) in &world.directed[start..] {
                if origin.network == Some(p.source) && target.network == origin.network
                    && let Command::SpawnSummon(s) = command
                {
                    source.triggered(s)?;
                    self.summons.last_sources.insert(p.source, source);
                    break;
                }
            }
        }
        Ok(true)
    }

    /// 4ADB1E 的 MAP 末动作由房主管理。房主只负责发包，不把角色能力传给投石车的指挥官。
    pub fn resolve_map_last_actions(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        world: &mut ObjectWorld,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        self.register_map_actions(world)?;
        // AFE35E 的被动对象选择包含 MAP 行。先复核当房来源和行为，再让对象自身排队，
        // 保留 FFFF 行为及其后 17、16 的先后次序。APC 仍交给公共 APC 召唤入口。
        for (id, cmd) in std::mem::take(&mut self.summons.map_behaviors) {
            if self.local_actor() != self.host_actor() || self.summons.delivered_actions.contains(&id) {
                continue;
            }
            let Some(obj) = world.instances.iter().find(|o| !o.dead && o.peer_id == Some(id)) else { continue };
            let me = obj.candidate();
            if obj.action_pair()? == [0, 0] && obj.definition.basic_program().is_some_and(|a| a.external_only())
                && let Some(source) = Source::load(self.host_actor(), me, &obj.definition)?
            {
                self.summons.last_sources.insert(id, source);
            }
            world.apply_to_object(me.key, cmd, now)?;
        }
        // 可靠 16 可能先于普通 33 送达，不能把同一次孵化再交给角色召唤队列。
        world.directed.retain(|(origin, target, cmd)| {
            !matches!(cmd, Command::SpawnSummon(_))
                || origin.network != target.network
                || !origin.network.is_some_and(|id| self.summons.delivered_actions.contains(&id))
        });
        for (origin, target, cmd) in &world.directed {
            if matches!(cmd, Command::SpawnSummon(_))
                && let Some(id @ [MAP_OBJECT_NETWORK, _]) = origin.network
                && target.network == Some(id)
            {
                self.register_map_custom(world, id)?;
            }
        }
        let mut requests = vec![];
        self.summons
            .take_last_requests(world, self.local_actor(), &mut requests)?;
        for p in requests {
            self.summon(pvf, map, player, p, now)?;
        }
        Ok(())
    }

    /// 只在当前动作实际发出召唤或收到对应 16 时查找来源，保留原地图行号。
    pub(super) fn register_map_custom(&mut self, world: &ObjectWorld, id: Identity) -> Result<()> {
        if !self.summons.delivered_actions.contains(&id)
            && !self.summons.last_sources.contains_key(&id)
            && let Some(o) = world.instances.iter().find(|o| o.peer_id == Some(id))
            && let Some(program) = o.custom_program()
            && program.declarations().any(|cmd| matches!(cmd, Command::Destroy))
            && let Some(source) = Source::from_program(
                self.host_actor(), o.candidate(), Some(program),
            )?
        {
            self.summons.last_sources.insert(id, source);
        }
        Ok(())
    }

    /// 远端可能先收到 16，保留原地图物件的末动作声明直至该次交付。
    pub(super) fn register_map_actions(&mut self, world: &mut ObjectWorld) -> Result<()> {
        for (me, def, action) in world.last_sources.drain(..) {
            if let Some(source) = Source::from_program(self.host_actor(), me, def.program_at(action))?
                && !self
                    .summons
                    .delivered_actions
                    .contains(&source.packet.source)
            {
                self.summons
                    .last_sources
                    .insert(source.packet.source, source);
            }
        }
        Ok(())
    }
}

impl summon::Registry {
    /// 普通 ACT 召唤继续交给角色系统，末动作生成的物件按实际身份消费一次。
    pub(super) fn take_last_requests(
        &mut self,
        world: &mut ObjectWorld,
        local: u16,
        out: &mut Vec<SummonPacket>,
    ) -> Result<()> {
        let selected: Vec<_> = world
            .directed
            .extract_if(.., |(_, target, cmd)| {
                matches!(cmd, Command::SpawnSummon(_))
                    && target
                        .network
                        .is_some_and(|id| self.last_sources.contains_key(&id))
            })
            .collect();
        for (_, target, cmd) in selected {
            let Command::SpawnSummon(spec) = cmd else {
                continue;
            };
            let id = target.network.context("missing ACT summon source")?;
            let source = self
                .last_sources
                .get_mut(&id)
                .context("unregistered ACT source")?;
            if source.controller == local {
                source.triggered(&spec)?;
                out.push(source.packet.clone());
            }
        }
        Ok(())
    }
}
