//! 房间对象引用和控制权。跨实例执行时用对象标识重新查找，绝不把 Vec 下标当成网络号。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use dnf_protocol::peer::StationaryObjectPacket;
use super::peer::state::StateReceiver;

/// 4AA360 在创建调用内读取父物件。Rust 分批处理时只保存仍有创建请求的来源。
pub(super) struct CreationSource {
    pub(super) attack: Option<crate::combat::character_damage::InheritedAttack>,
    pub(super) map_level: Option<i32>,
    pub(super) team: Option<i32>,
}

/// 先收到越地 17h 时仅保存同一条 ACT 的定点创建。33h 匹配后才允许接收子 15h。
pub(crate) struct LandingChild {
    pub(crate) behavior: BehaviorPacket,
    request: crate::action::Create,
    source: Option<CreationSource>,
}

impl ObjectWorld {
    /// 即便 17h 已释放父物件，后续 15h 仍复用原来源和 expected_child 的完整声明检查。
    pub(crate) fn expect_landing_child(&mut self, child: Box<LandingChild>) {
        if let Some(Key::Passive(owner, id)) = child.request.master
            && owner == self.owner && let Some(source) = child.source
        {
            self.pending_sources.insert(id, source);
        }
        self.expected_children.push((child.behavior.source, child.request));
    }
}

impl PassiveObject {
    /// 4AA383 的队伍与属性来自同一父物件。地图机关借用房主的编号，不继承角色武器。
    pub(super) fn creation_source(&self) -> Option<CreationSource> {
        (self.inherited_attack.is_some() || self.map_source_level.is_some()).then_some(CreationSource {
            attack: self.inherited_attack,
            map_level: self.map_source_level,
            team: self.team,
        })
    }
}

/// 6BA400 在收到自身移除时产生的 0x15。原对象已经销毁，后续验证不能再从活动表读取它。
pub(crate) struct RemovalChild {
    creature: Option<crate::creature::Attack>,
    master: Key,
    parent: Option<Identity>,
    network: Option<u16>,
    position: [i32; 3],
    right: bool,
    definition: Arc<ObjectDefinition>,
    level:i32,
    landing: Option<moving::ThrowLanding>,
}
impl RemovalChild {
    /// 在原实例退出后使用移除时的坐标与方向，只对具备网络身份的来源发布。
    pub(crate) fn publish(self, world:&mut ObjectWorld, now:i32) -> Result<()> {
        let id = if let (Some(parent), Some(net)) = (self.parent, self.network) {
            crate::global::projectile::SendCreatePassiveObjectPacketFromPassivePos(world,
                parent,
                net,
                ObjectSpawn {
                    definition: self.definition,
                    level: self.level,
                    master: Some(self.master),
                },
                self.position,
                self.right.into(),
                now,
            )?
        } else {
            world.create_at_level(self.definition, self.position.map(|v| v as f32), self.right, now,self.level)?
        };
        if let Some(attack) = self.creature
            && let Some(o) = world.instances.iter_mut().find(|o| o.id == id) {
            o.creature = Some(attack);
        }
        Ok(())
    }

    /// 原生结束回调和销毁回调共用单次后继验收，直接父对象仍取原调用中的怪物。
    pub(super) fn native(c:super::sunken::Creation, network:u16) -> Self {
        Self {creature:None,master:Key::Monster(c.source),parent:Some(c.source),network:Some(network),
            position:c.position,right:c.right,definition:c.definition,level:c.level,landing:None}
    }

    /// 6CB520 取投掷角色和当前弹体方向。怪物表由 publish_followup_range 分配同席编号。
    pub(super) fn character_bomb(o: &PassiveObject, check_time: bool) -> Option<Self> {
        if o.dead || !matches!(o.definition.class, factory::Class::CNKagelBomb(..)) {
            return None;
        }
        let master @ Key::Character(owner) = o.getParent()? else { return None };
        let (definition, level) = o.followup(check_time)?;
        let (parent, direction) = o.followup_source(Some(owner), o.local_identity());
        Some(Self {
            master,
            parent: Some(parent),
            network: o.peer_id.map(|id| id[0]),
            position: o.position(),
            right: direction.initial_right(),
            definition,
            level,
            landing: moving::ThrowLanding::from_throw(o),
            creature: o.creature,
        })
    }
    /// 6BA2C3 取直接创建者，为空时退回到自身。6BA313 的创建参数固定为零。
    fn from_removed(o: &PassiveObject) -> Option<Self> {
        let (definition,level,clamp_z)=match &o.definition.class {
            factory::Class::GhoulSkullBomb(d)=>(d,0,false),
            factory::Class::CNFallingBone(d)=>(d,0,true),
            factory::Class::CNCreateOnDestroyObject(Some(d),level)=>(d,*level,true),
            _=>return None,
        };
        let (master, parent) = match o.getParent() {
            Some(key @ Key::Character(id)) => (key, Some(id)),
            Some(key) if let Some(c) = o.scene.iter().find(|c| c.key == key && c.alive) => {
                (key, c.network)
            }
            _ => (o.candidate().key, o.peer_id),
        };
        Some(Self {
            master,
            parent,
            network: o.peer_id.map(|id| id[0]),
            position: {let mut p=o.position();
                if matches!(o.definition.class, factory::Class::CNFallingBone(_)) {p[2]=0;}
                else if clamp_z{p[2]=p[2].max(0);}p},
            right: o.motion.right,
            definition: definition.clone(),
            level,
            landing: moving::ThrowLanding::from_throw(o),
            creature: o.creature,
        })
    }
    /// 同一名角色可以同时有多个未落地的炸弹，按移除位置和方向区分。
    pub(super) fn accepts(&self, p: &StationaryObjectPacket<0>) -> bool {
        self.accepts_at(p, None)
    }

    /// 只为角色投掷的落地动作重采样。其他后继及在空中被销毁的油瓶仍须匹配移除点。
    fn accepts_at(&self, p: &StationaryObjectPacket<0>, now: Option<i32>) -> bool {
        self.parent == p.owner
            && self.network == Some(p.identity[0])
            && self.definition.index == u32::from(p.index)
            && p.parameter == self.level
            && p.direction == self.right.into()
            && (self.position.map(|v| v as i16) == p.position
                || self.landing.as_ref().is_some_and(|l| l.accepts(p.position.map(i32::from), now)))
    }
}
impl PassiveObject {
    /// ACT 按 ANI 越过的帧、首次结束、每帧事件依次交付。换动作、注销或同刻循环跳帧时中止本次推进。
    pub(super) fn advance_action_events(&mut self, now: i32) -> Result<bool> {
        let finished = self.animation.as_ref().is_some_and(|v| IsEnd(v));
        let mut frames = std::mem::take(&mut self.pending_frames);
        if let Some(v) = &mut self.animation {
            frames.extend(ProcAnimation(v, now)?);
        }
        let mut jumps = std::collections::BTreeSet::new();
        'timeline: loop {
            for frame in frames {
                self.event(Event::Frame(frame), now)?;
                if !self.started || self.dead || self.pending_append_removal {
                    return Ok(false);
                }
                if let Some(&target) = self.pending_frames.first() {
                    // 跳帧的声音和生成原点与目标帧同步。脚本在同一时刻循环跳转时，
                    // 保留待处理帧到下次推进，避免在一次更新中无限执行。
                    if !jumps.insert(target) {
                        return Ok(false);
                    }
                    frames = std::mem::take(&mut self.pending_frames);
                    continue 'timeline;
                }
            }
            break;
        }
        if !finished && self.animation.as_ref().is_some_and(|v| IsEnd(v)) {
            self.event(Event::End, now)?;
        }
        if !self.started || self.dead || self.pending_append_removal {
            return Ok(false);
        }
        self.event(Event::Tick, now)?;
        Ok(self.started && !self.dead && !self.pending_append_removal)
    }

    /// 9446C3…944736 用已安装的攻击资料回放 13h。延时光束的本地 ANI 只控制发起判交的时刻，
    /// 收件席可在预警末帧之前收到首击。主炮仍须先收到对应的开火状态，收炮后不得再命中。
    pub(crate) fn accepts_notified_attack(&self) -> bool {
        self.attack_enabled || (!self.native_controls() && !self.stopping() && self.attack.is_some()
            && self.notified_contacts.is_some())
    }

    /// 4AAEDA、4AB375 先查控制权。678F16 的范围弹经 +170(0) 也只由创建席提交 17h。
    /// 只在普通攻击体确实走到注销处时停掉图形与本地判交，保留 13h 所需的攻击资料和命中历史。
    /// 转态、附着、落地后继续运动的对象仍先经过各自的运动回调。
    pub(super) fn finish_projectile(&mut self) -> Result<()> {
        if self.native_controls() || self.attack.is_none() {
            return self.destroy();
        }
        self.awaiting_removal = true;
        self.animation = None;
        self.attached.clear();
        self.motion_emitters.clear();
        self.tail = None;
        self.piercing_trail = None;
        Ok(())
    }

    /// 43EE30 从 +528 递归查活动来源。这里只处理直接属于怪物、不会另发子物件的普通攻击 PTL。
    /// 含召唤、预警、末动作或另行绑定控制者的物件仍由原有的发射及接收路径管理。
    pub(crate) fn follows_monster_control(&self, owner: Identity) -> bool {
        !self.dead && self.peer_id.is_some() && self.master == Some(Key::Monster(owner))
            && self.separate_control.is_none() && self.particle.is_some() && self.attack.is_some()
            && matches!(self.definition.class, factory::Class::Generic | factory::Class::RedRock | factory::Class::CNZepplinBullet(_))
            && self.definition.last_action.is_none()
            && self.definition.document.destroy.indexes.is_empty()
            && self.definition.document.destroy.on_attack_indexes.is_empty()
            && self.definition.program_at(self.action).is_none_or(|p| {
                p.declarations().all(|cmd| matches!(cmd, Command::Destroy))
            })
    }

    /// 93D453 清除存活位后，4AAEF5、4AB360 只允许创建席注销。保留首次终点，避免观察席在
    /// 等待 17h 时继续按累计年龄积分。64E432 若先收到爆炸状态，复用该实例并解除等待。
    pub(super) fn hold_for_removal(&mut self) -> bool {
        // 67BF50 的附着和 600460 的引爆都可能晚于本席 PTL 终点。
        // 不在观察席提前丢掉 13、子物件 15 和 17 校验所需的来源身份。
        self.awaiting_removal = !self.native_controls()
            // 679410 的首次地形爆炸在父弹 17h 之前。PTL 先结束时仍须保留这发弹的来源。
            && ((self.remote && self.peer_id.is_some() && self.flame_bullet())
                // 523287 负高度同帧仍会先发 33h、16h，再发 17h。保留当前 ACT 和终点核验召唤。
                || (self.remote && self.peer_id.is_some()
                    && self.definition.program_at(self.action).is_some_and(|program|
                        program.declarations().any(|cmd| matches!(cmd, Command::Summon(s) if s.is_monster()))))
                // D70334 的 +194 在 4AAEDA 检查控制权后才因 PTL 寿命申请 17h。
                || self.additional.baekho_orb.is_some()
                || matches!(self.definition.class, factory::Class::CNCreateOnDestroyObject(Some(_), _)
                | factory::Class::CNEnergyBall(_))
                || matches!(self.sub_weapon.as_deref(), Some(heavy::Bullet::Steyr(_) | heavy::Bullet::Cannon(_))));
        self.awaiting_removal
    }

    /// 只向存活、装有对应 ACT 的本地对象派发别的对象离场的事件。
    fn observes_removal(&self) -> bool {
        !self.dead
            && !self.remote
            && self
                .definition
                .action(self.action)
                .and_then(|a| a.program.as_ref())
                .is_some_and(Program::observes_removal)
    }

    /// AEF7E1..AEF913 的接触点取行为源当时的坐标，只有 X 随朝向翻转。
    pub(super) fn append_hit(&mut self, target: Candidate, offset: [crate::action::Number; 3]) {
        if self.remote && self.peer_id.is_none() {
            return;
        }
        let Key::Character(id) = target.key else {
            return;
        };
        let mut delta = offset.map(|n| n.draw(&mut self.random));
        if !self.motion.right {
            delta[0] = delta[0].wrapping_neg();
        }
        let pos = self.position();
        let origin = std::array::from_fn(|i| pos[i].wrapping_add(delta[i]) as f32);
        self.append_hits.push((
            id,
            crate::collision::CollisionBox {
                origin,
                size: [0.; 3],
            },
        ));
    }
    /// 消费当帧全部请求。目标离场或切换房间后不再重放。
    pub fn take_append_hits(&mut self) -> Vec<(Identity, crate::collision::CollisionBox)> {
        if self.remote {
            return Vec::new();
        }
        std::mem::take(&mut self.append_hits)
    }
    /// 独立怪物物件的 ACT 手动命中由行为源控制席提交，不能借用普通动画框的受体回报入口。
    pub(crate) fn monster_appends_hit(&self) -> bool {
        self.attack.is_some() && matches!(self.definition.class, factory::Class::Generic)
            && self.definition.program_at(self.action).is_some_and(Program::appends_hit)
    }
    /// AEF8FF、AEF901 向 4FAF50 传入两个 1。只消费本席 ACT，不动远端 33 登记的接触或移动碰撞。
    pub(crate) fn take_monster_append_hits(&mut self, hits: &mut Vec<(Identity, NativeHit)>) {
        if self.append_hits.is_empty() || self.remote || !self.monster_appends_hit() {
            return;
        }
        let source = self.local_identity();
        hits.extend(self.take_append_hits().into_iter().map(|(id, contact)| {
            (source, NativeHit { target: Key::Character(id), contact, flags: [1, 1] })
        }));
    }
    /// 处理完同一行为的全部受体后继续 ACT 的销毁请求。受体无敌或已离场也不应留下空物件。
    pub(crate) fn finish_monster_append_hits(&mut self) -> Result<bool> {
        let pending = std::mem::take(&mut self.pending_append_removal);
        if pending {
            self.destroy()?;
        }
        Ok(pending)
    }
    /// 回放 33 时只登记预期接触。13 必须匹配同一实例、目标和全部量化坐标，每次只认一次。
    pub fn accept_append_hit(&mut self, p: &dnf_protocol::peer::HitPacket) -> bool {
        if !self.remote
            || self.dead
            || !self.attack_enabled
            || self.attack.is_none()
            || self.peer_id != Some(p.attacker)
        {
            return false;
        }
        let Some(i) = self.append_hits.iter().position(|&(id, contact)| {
            id == p.target
                && crate::combat::hit_dispatch::quantize_hit_contact(contact)
                    == (p.contact_x_bits, p.contact_remaining)
        }) else {
            return false;
        };
        self.append_hits.remove(i);
        true
    }
    /// 目标即使是别的实例也只从源对象的随机序列取值。
    pub(super) fn place(&mut self, target: Candidate, command: Command) -> Result<()> {
        let me = self.candidate();
        let (dest, cmd) = match command {
            Command::Summon(s) => (
                target,
                Command::SpawnSummon(s.resolve(me, target, &mut self.random)?),
            ),
            Command::Teleport(t) => {
                let dest = if t.move_me { me } else { target };
                let (p, _) = t.resolve(me, target, &mut self.random, None);
                (dest, Command::MoveTo(p))
            }
            _ => unreachable!(),
        };
        self.outputs.push((
            self.id,
            me.position,
            me.right,
            Command::Directed(dest, Box::new(cmd)),
        ));
        Ok(())
    }
    /// 仅返回实例已经切入的自定义动作，不能用尚未进入的槽位确认地图召唤。
    pub(crate) fn custom_program(&self) -> Option<&Program> {
        let ActionTarget::Custom(_) = self.action else {
            return None;
        };
        self.definition.action(self.action)?.program.as_ref()
    }

    /// 4AC9B8 安装的基本动作和自定义动作使用不同的动作类别。
    pub fn action_pair(&self) -> Result<[u16; 2]> {
        Ok(match self.action {
            ActionTarget::Stand => [0, 0],
            ActionTarget::Custom(i) => [10, i.try_into()?],
        })
    }
    /// 43ED20 返回 +528 中的直接父对象。父对象不再存在时不能退回到发起角色。
    pub(super) fn master_position(&self, point: [i32; 3], alive: bool) -> ([i32; 3], bool) {
        match self.getParent() {
            Some(key) if Some(key) != self.owner.map(Key::Character) => self
                .scene
                .iter()
                .find(|o| o.key == key)
                .map_or((point, false), |o| (o.position, o.alive)),
            _ => (point, alive),
        }
    }
    /// 世界合并多个物件表时以所属表的双标识区分同号实例，保留真实网络标识和来源关系。
    pub fn candidate_in(&self, world: Identity) -> Candidate {
        Candidate { key: Key::Passive(Some(world), self.id), ..self.candidate() }
    }
    /// 读取 ACT 检查需要的实时数据，队伍优先取对象自己的覆盖值。
    pub fn candidate(&self) -> Candidate {
        let master = self.getParent();
        Candidate {
            key: Key::Passive(self.owner, self.id),
            network: self.peer_id,
            kind: Kind::Passive(self.definition.index),
            team: self
                .team
                .or_else(|| self.scene.iter().find(|o| Some(o.key) == master)?.team),
            position: self.position(),
            right: self.motion.right,
            level: self.level,
            hp: self.hp,
            max: self.max_durability(),
            mp: None,
            alive: !self.dead,
            confused: false,
            master,
            ai_target: None,
            attack: self.attack.as_ref().map(Into::into),
            velocity: Some(self.motion.velocity),
        }
    }
    /// 观察席可以先收到 16h 再更新本帧。仅在普通 PTL 未停顿时按 93D260 取本帧坐标，
    /// 保留实际物件的时钟和碰撞状态，不能通过提前收包触发本地 ACT 或绕过落地检查。
    pub(crate) fn summon_candidate(&self, now: i32) -> Result<Option<Candidate>> {
        let delta = now.wrapping_sub(self.last);
        if delta < 0 {
            return Ok(None);
        }
        let mut me = self.candidate();
        if self.remote && delta > 0 && !self.awaiting_removal && self.hit_pause.is_none()
            && self.tracking.is_none() && matches!(self.definition.class, factory::Class::Generic)
            && let Some(particle) = &self.particle
        {
            let mut motion = self.motion.clone();
            motion.step(particle, now)?;
            me.position = motion.position.map(round_coordinate);
            me.velocity = Some(motion.velocity);
        }
        Ok(Some(me))
    }

    /// 已过地面的普通物件在 523287 后仍可执行本轮动作。按原实例的触发次数排除已回放的 33h。
    pub(crate) fn landing_summon(&mut self, me: Candidate)
        -> Result<Option<(crate::action::SpawnSummon, [bool; 3], Option<Box<LandingChild>>)>>
    {
        let definition = self.definition.clone();
        let Some(program) = definition.basic_program() else { return Ok(None) };
        let Some(summon) = program.landing_monster_summon(me, &self.state)? else { return Ok(None) };
        let child = if let Some((behavior, mut request)) = summon.child
            && self.resolve_creation(&mut request, &definition.basic.owner, me)?
            && request.parent == me.network && request.controller == me.network
        {
            Some(Box::new(LandingChild { behavior, request, source: self.creation_source() }))
        } else { None };
        Ok(Some((summon.spec, summon.fixed, child)))
    }
    /// AE5820 在触发成功事件前保存本次命中对象。
    pub(crate) fn record_hit(&mut self, target: Identity) {
        self.hit_target = Some(Key::Character(target));
    }
    /// 4F952D 仅在 STUCK 时跳过 +290，4F954F 仍把实际受体交给 AE5820 事件九。
    /// 只由行动控制端补发，普通命中已经经过 hit_result。这里不触发伤害、音效或其他命中后继。
    pub(super) fn stuck_attack_event(&mut self, target: Identity, now: i32) -> Result<()> {
        if !self.native_controls() || !self.definition.program_at(self.action)
            .is_some_and(Program::observes_attack_success) {
            return Ok(());
        }
        if target[0] == 0x111 {
            self.record_hit(target);
        } else {
            self.record_monster_hit(target);
        }
        self.event(Event::AttackSuccess, now)
    }
    /// 51D914 在受体席判交。4AA6D0 的成功事件和贯穿抽样依赖 13h 回到物件控制席。
    pub(crate) fn target_reports_contact(&self) -> bool {
        self.peer_id.is_some() && self.attack.is_some() && match self.definition.class {
            factory::Class::CNFallingStone(_) | factory::Class::CNFallingStoneSpark(..)
            | factory::Class::CNDarkElfSpiritHunterArrow { .. } => true,
            // D564B4 的 +268 先于 6BBB03 释放碰撞粒子，随后仍调用 4AA6D0 处理零贯穿。
            factory::Class::RedRock => true,
            // 5EEDEF 安装 D50344，+248 仍为 4FED50。ACT 的派生爆炸由受体席独立判交。
            factory::Class::FireExplosion(_) => self.monster_object_child(),
            // 角色贯穿抗性按现有接口为零。4F97C0 的万分抽样只有百分值低于 100 时可能停止。
            factory::Class::Generic | factory::Class::CNZepplinBullet(_) => !self.has_native_contact()
                && (self.piercing_power.is_some_and(|power| power < 100)
                    || self.definition.program_at(self.action).is_some_and(Program::observes_attack_success)),
            _ => false,
        }
    }
    /// 4AA6FC → 4F9350 → AE5820 保存本次受体并交付命中事件。4AA706 后仅控制席能按贯穿请求 17h。
    pub(crate) fn target_reported_hit(
        &mut self,
        packet: &dnf_protocol::peer::HitPacket,
        now: i32,
        draw: impl FnMut() -> u32,
    ) -> Result<()> {
        // 控制席供 AE5820 取用，观察席只以已确认的 13 验证随后指向 LAST ATTACKSUCCESS 的 33。
        self.record_hit(packet.target);
        self.native_notified_hit(packet, now)?;
        if self.native_controls() {
            if packet.stuck {
                self.stuck_attack_event(packet.target, now)?;
            }
            self.resolve_piercing(0, draw)?;
        }
        Ok(())
    }
    /// 对战斗表目标保留双标识，使 ON ATTACKSUCCESS 的 TARGET 不会误指同号玩家。
    pub(crate) fn record_monster_hit(&mut self, target: Identity) {
        self.hit_target = Some(Key::Monster(target));
    }
    /// AE5320 在进入触发器时保留攻击者，后续 LAST ATTACKER 和伤害条件共用这个来源。
    pub fn damage_from(&mut self, source: Key, amount: i32, alive: bool, now: i32) -> Result<()> {
        self.apply_damage(Some(source), amount, alive, now)
    }
    /// AFD450 可靠分支用 FFFF 代替触发器号。保留动作对，下一次回调前核对槽位。
    pub(super) fn queue_behavior(&mut self, index: usize) -> Result<()> {
        let Some(p) = self
            .definition
            .action(self.action)
            .and_then(|a| a.program.as_ref())
        else {
            return Ok(());
        };
        if !p.has_behavior(index) {
            return Ok(());
        }
        let action = self.action_pair()?;
        if let Some(id) = self.peer_id {
            self.messages.push(
                BehaviorPacket {
                    source: id,
                    action,
                    trigger: u16::MAX,
                    behavior: index.try_into()?,
                    targets: vec![id],
                }
                .message()?,
            );
        }
        self.pending_behaviors.push((action, index));
        Ok(())
    }
    /// 分批取出 SEND 请求，行为自引用时不会在一次推进中无限递归。
    pub(super) fn flush_behaviors(&mut self, now: i32) -> Result<()> {
        for (action, index) in std::mem::take(&mut self.pending_behaviors) {
            if self.dead || self.action_pair()? != action {
                continue;
            }
            let p = self
                .definition
                .action(self.action)
                .and_then(|a| a.program.as_ref())
                .context("missing ACT for sent behavior")?;
            let s = crate::action::Subject {
                frame: self
                    .animation
                    .as_ref()
                    .and_then(|a| GetAnimationFrameIndex(a))
                    .map_or(-1, |i| i as i32),
                me: self.candidate(),
                objects: &self.scene,
                master: self.master,
                hit: self.hit_target,
                attacker: self.attacker,
                removed: None,
            };
            let commands =
                self.state
                    .sent_behavior(p, index, &s, &mut self.vars, &mut self.random, now)?;
            self.execute(commands, now)?;
        }
        Ok(())
    }
    /// 不让旧动作的行为号命中新动作的同号槽位。
    fn replay(&mut self, p: &BehaviorPacket, now: i32) -> Result<()> {
        ensure!(p.action == self.action_pair()?, "mismatched ACT action");
        let me = self.candidate();
        let subject = crate::action::Subject {
            frame: self
                .animation
                .as_ref()
                .and_then(|a| GetAnimationFrameIndex(a))
                .map_or(-1, |i| i as i32),
            me,
            objects: &self.scene,
            master: self.master,
            hit: self.hit_target,
            attacker: self.attacker,
            removed: None,
        };
        let mut targets = vec![];
        for &id in &p.targets {
            let key = if Some(id) == self.peer_id {
                me.key
            } else {
                self.scene
                    .iter()
                    .find(|o| o.network == Some(id))
                    .context("unknown ACT target")?
                    .key
            };
            ensure!(!targets.contains(&key), "duplicate ACT target");
            targets.push(key);
        }
        let program = self
            .definition
            .action(self.action)
            .and_then(|a| a.program.as_ref())
            .context("missing ACT program")?;
        let mut commands = if p.trigger == u16::MAX {
            ensure!(targets == [me.key], "invalid sent ACT target");
            self.state.sent_behavior(
                program,
                p.behavior.into(),
                &subject,
                &mut self.vars,
                &mut self.random,
                now,
            )?
        } else {
            self.state.receive(
                program,
                p.trigger.into(),
                p.behavior.into(),
                &targets,
                crate::action::BehaviorContext {
                    subject: &subject,
                    vars: &mut self.vars,
                    random: &mut self.random,
                    now,
                },
            )?
        };
        // 动作和销毁另有可靠的 05、17 消息，不在远端再次提交控制请求。
        commands.retain(|c| !matches!(c, Command::Destroy | Command::SetAction(_)));
        self.execute(commands, now)
    }
}

/// 区分按登记号注销与已获准的强制销毁。两者共用同一个后继记录。
enum Removal {
    Registered,
    Forced,
}

impl ObjectWorld {
    /// 归还命中判交暂借的实例表。命中回调创建的物件依次接到表尾，下一轮再判交。
    pub fn restore_hit_instances(&mut self, mut previous: Vec<PassiveObject>) {
        previous.append(&mut self.instances);
        self.instances = previous;
    }

    /// 先通知移除并取出末动作的来源，再结算已到期预警。归档同帧生灭的投掷物后才能删父对象。
    pub(super) fn retire_objects(&mut self, now: i32, warnings: Vec<(Warning, bool)>) -> Result<()> {
        self.notify_removals(now)?;
        self.create_removal_children(now)?;
        self.create_oil_children(now)?;
        let mut last_actions = Vec::new();
        for object in self.instances.iter_mut().filter(|o| o.dead) {
            // 604FA0 只处理本体的 +168。落地时两层固定在零高，空中按方向取其中一份烟雾。
            if let factory::Class::CNZepplinBullet(effects) = &object.definition.class {
                let mut pos = object.position();
                let right = object.motion.right;
                let clips = if pos[2] <= 0 {
                    pos[2] = 0;
                    &effects[..2]
                } else if right {
                    &effects[2..3]
                } else {
                    &effects[3..]
                };
                for clip in clips {
                    self.effects.push(clip.CreateDrawOnlyObject(now, pos, right)?);
                }
            }
            if object.bead.is_some() {
                object.remove_bead(now, &mut self.effects)?;
            }
            if let Some(last) = &object.definition.last_action {
                // 4ADB1B 固定以21h登记末动作，沿408880复用父UID；父网络域可以是玩家/APC控制座位。
                let source = object.peer_id.map(|id|[dnf_protocol::peer::MAP_OBJECT_NETWORK,id[1]]);
                last_actions.push((last.clone(), object.position(), object.motion.right, source,object.creation_controller.or(object.peer_id)));
            }
        }
        // 6CBEB9 的子对象创建先于标记销毁请求。
        for (item, equipment_source) in warnings {
            // 6CBDEA、6CBEDD 在延后发射子物件时恢复预警的装备来源。
            if equipment_source {
                self.with_equipment_source(|w| w.finish_warning(item, now))?;
            } else {
                self.finish_warning(item, now)?;
            }
        }
        self.collect_outputs();
        self.retired_shots.clear();
        for o in self.instances.iter_mut().filter(|o| o.dead) {
            if let Some(p) = o.creation.take() {
                self.retired_shots.push((p, o.emitted_before_state));
            }
            if let Some(def) = &o.definition.breakable {
                for clip in &def.removal {
                    self.map_animations.push((o.position(), clip.start(now, 0.)?, None));
                }
            }
            // AEBD44 的召唤与 AECE83 的销毁允许同帧。保留实际执行槽，供房主和接收端核对 16。
            if !o.remote && o.peer_id.is_some_and(|id| id[0] != dnf_protocol::peer::MAP_OBJECT_NETWORK)
                && self.directed.iter().any(|(from, to, cmd)| from.network == o.peer_id
                    && to.network == o.peer_id && matches!(cmd, Command::SpawnSummon(_)))
            {
                // 4A8B4D 的落地行为已执行。到此才保存实际提交过召唤的同帧注销来源。
                self.last_sources.push((o.candidate(), o.definition.clone(), o.action));
            } else if o.peer_id.is_some_and(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK)
                && o.custom_program().is_some_and(|p| p.declarations().any(|c| matches!(c, Command::Summon(_)))
                    && p.declarations().any(|c| matches!(c, Command::Destroy)))
            {
                self.last_sources.push((o.candidate(), o.definition.clone(), o.action));
            }
            if o.destroying && !o.definition.is_pooled()
                && o.peer_id.is_some_and(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK)
            {
                self.destroyed_map_objects.push(o.definition.index);
            }
            self.released_vines
                .extend(o.vine_targets.drain(..).map(|mut v| {
                    v.ended = true;
                    v
                }));
        }
        self.collect_native_summons()?;
        self.collect_native_target_commands();
        self.preserve_creation_sources();
        // 销毁、末动作与注销照常执行。仅练习局仍在等待交付的碰撞源保留到最后一份接触。
        self.retired_contacts.retain(|o| o.queued_contacts.strong_count() != 0);
        for o in self.instances.extract_if(.., |o| o.dead) {
            if o.queued_contacts.strong_count() != 0 {
                self.retired_contacts.push(o);
            }
        }
        // 4ADA00..4ADB66 在移出场景时另建对象，沿用移除时的整数坐标和朝向。
        for (last, position, right, source,controller) in last_actions {
            self.spawn_last_action(last,position,right,source,controller,now)?;
        }
        Ok(())
    }

    /// 4FA3A0 无 PTL 的对象从同一创建入口安装，控制端自动取号，对端沿用包内编号。
    pub fn create_stationary(
        &mut self,
        definition: Arc<ObjectDefinition>,
        position: [i32; 3],
        right: bool,
        level: i32,
        now: i32,
        (network, object_id): (u16, Option<u16>),
    ) -> Result<u32> {
        let master = self.owner.map(|owner| {
            self.scene.iter().find(|c| c.network == Some(owner)).map_or(Key::Character(owner), |c| c.key)
        });
        self.stationary(
            ObjectSpawn {
                definition,
                level,
                master,
            },
            position,
            right,
            now,
            network,
            object_id,
        )
    }
    /// 创建者与控制端分开保存，子对象跟随直接父对象。
    pub(super) fn stationary(
        &mut self,
        spawn: ObjectSpawn,
        position: [i32; 3],
        right: bool,
        now: i32,
        network: u16,
        object_id: Option<u16>,
    ) -> Result<u32> {
        self.stationary_with_binding(spawn, position, right, now, Some((network, object_id)))
    }

    /// 4FA3A0 单人与组队均传入实际创建者，单人子对象不分配对等网络号。
    pub(crate) fn stationary_with_binding(
        &mut self,
        spawn: ObjectSpawn,
        position: [i32; 3],
        right: bool,
        now: i32,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<u32> {
        let motion = crate::particle::Spawn {
            object: 0,
            at: now,
            position: position.map(|n| n as f32),
            rotation: [0.; 3],
            variation: Default::default(),
        };
        crate::global::projectile::AddObject(self,
            spawn,
            None,
            ParticleMotion::new(motion, right),
            false,
            binding,
        )
    }
    /// 4FA3A0 与 94500B 的定点技能对象共用附加区读取，控制权由施放席决定。
    pub(crate) fn spawn_skill_stationary(
        &mut self,
        definition: Arc<ObjectDefinition>,
        packet: StationaryObjectPacket<0>,
        data: Vec<u8>,
        now: i32,
        controlling: bool,
    ) -> Result<u32> {
        crate::global::projectile::SendCreatePassiveObjectPacket(self, definition, packet, data, now, controlling, |object, bytes| {
            object.apply_creator_data(bytes, controlling)
        })
    }

    /// 4FA3A0 先登记定点物件，再调用该类的创建参数读取器。仅控制席发布 15h，观察席沿用来包编号。
    pub(crate) fn spawn_skill_stationary_with(
        &mut self,
        definition: Arc<ObjectDefinition>,
        packet: StationaryObjectPacket<0>,
        data: Vec<u8>,
        now: i32,
        controlling: bool,
        install: impl FnOnce(&mut PassiveObject, &[u8]) -> Result<()>,
    ) -> Result<u32> {
        ensure!(definition.index == u32::from(packet.index), "skill OBJ template mismatch");
        let [network, uid] = packet.identity;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition,
                level: packet.parameter,
                master: packet.owner.map(Key::Character),
            },
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            now,
            (!controlling).then_some((network, Some(uid))),
        )?;
        let object = self.instances.last_mut().filter(|o| o.id == id).context("skill OBJ not registered")?;
        install(object, &data)?;
        // 94500B 先读附加区。945067→4512F0→B28F52 再按直接来源登记定点物件。
        // 两个字段分别做整数 × 行倍率 × 从属倍率，不复用召唤怪预先单精度相乘的结果。
        if let Some((rate, slave)) = self.owner_hp_scaling
            && packet.owner.is_some() && packet.owner == self.owner
            && let Some(max) = object.max_durability().filter(|&hp| hp > 0)
        {
            let scale = |hp| crate::numeric::truncate_i32(f64::from(hp) * f64::from(rate) * f64::from(slave));
            object.additional.registered_max_hp = Some(scale(max));
            object.hp = object.hp.map(scale);
        }
        if !controlling {
            object.receive_projectile(packet.identity);
        } else if packet.owner.is_some() {
            object.stationary_creation = Some(Box::new(StationaryCreation::Additional(packet, data)));
        }
        Ok(id)
    }

    /// 4FA3A0 的父身份和控制席不同。即使 MAP 行已在本帧注销，15h 仍带有它的原始网络域。
    pub(super) fn bind_child_source(&mut self, parent: Identity) {
        if parent[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK {
            let child = self.instances.last_mut().expect("已创建子物件");
            child.map_source_level = Some(child.source_level);
        }
    }

    /// 4FA3A0 以发出请求的对象为归属，网络号沿用其控制端。创建消息先于首帧行为。
    pub(crate) fn send_child(
        &mut self,
        parent: Identity,
        network: u16,
        spawn: ObjectSpawn,
        position: [i32; 3],
        direction: dnf_protocol::peer::ObjectDirection,
        now: i32,
    ) -> Result<u32> {
        ensure!(!self.remote, "remote child creation");
        let from_monster = matches!(spawn.master, Some(Key::Monster(_)));
        let index = spawn.definition.index.try_into()?;
        let level = spawn.level;
        let id = self.stationary(
            spawn,
            position,
            direction.initial_right(),
            now,
            network,
            None,
        )?;
        self.bind_child_source(parent);
        // 与怪物 ACT 的 15 相同，首帧即有攻击权。单人模式没有 collect_peer，不能等网络发包才登记。
        if from_monster {
            self.published.insert([network, id as u16]);
        }
        self.messages.push(
            StationaryObjectPacket {
                owner: Some(parent),
                identity: [network, id as u16],
                index,
                parameter: level,
                position: position.map(|v| v as i16),
                direction,
                data: [],
            }
            .message(),
        );
        Ok(id)
    }
    /// 6BA410..6BA41B 只在自身被移除时创建一次。先提交 0x17，再让 4FA3A0 发送子对象。
    pub(super) fn create_removal_children(&mut self, now: i32) -> Result<()> {
        if self.remote {
            return Ok(());
        }
        let children: Vec<_> = self
            .instances
            .iter()
            .filter(|o| o.dead &&!o.remote)
            .filter_map(|o| {
                let child = RemovalChild::from_removed(o)?;
                if let Some(id) = o.peer_id {
                    self.removal_parents.push(id);
                }
                Some(child)
            })
            .collect();
        if children.is_empty() {
            return Ok(());
        }
        self.collect_outputs();
        for c in children {
            crate::global::projectile::SendCreatePassiveObjectPacketFromPassive(self, c, now)?;
        }
        Ok(())
    }
    /// 目标可以是角色。必须同时匹配已回放行为中的创建者、控制端、编号和等级。
    fn expected_child(&self, p: &StationaryObjectPacket<0>) -> Option<usize> {
        self.expected_children.iter().position(|(id, c)| {
            Some(*id) == p.owner
                && (!c.map_position || c.position == p.position.map(i32::from))
                && (c.object_z || c.position[2]==i32::from(p.position[2]))
                && c.warning.is_none()
                && c.particle.is_empty()
                && c.controller.is_some_and(|who| who[0] == p.identity[0])
                && c.level == p.parameter
                && c.direction.map_or_else(|| p.direction.horizontal(), |dir| dir == p.direction)
                && (c.index == u32::from(p.index) || c.choices.contains(&u32::from(p.index)))
        })
    }

    /// 6BC9DD 的递减创建没有 ACT 记录。分发与安装使用同一个父对象及其一次性标志。
    fn snow_parent(&self, p: &StationaryObjectPacket<0>) -> Option<usize> {
        let parent = p.owner?;
        if !matches!(p.index, 48045 | 48049 | 48053)
            || p.identity == parent || p.identity[0] != parent[0] || p.identity[1] == u16::MAX
        {
            return None;
        }
        self.instances.iter().position(|o| {
            o.peer_id == Some(parent)
                && !o.dead
                && !o.snow_emitted
                && matches!(o.definition.class, factory::Class::SnowFall)
                && o.definition.index == u32::from(p.index)
                && o.level > 0
                && p.parameter == o.level - 1
                && p.direction == o.motion.right.into()
                && o.position()[..2] == p.position.map(i32::from)[..2]
                && (5..400).contains(&p.position[2])
        })
    }

    /// 角色作为 ACT 创建者时与装备对象共用 15，先按已登记行为分流。
    pub fn awaits_child(&self, p: &StationaryObjectPacket<0>) -> bool {
        self.remote
            && (self.expected_child(p).is_some()
                || self.character_bomb_parent(p, None).is_some()
                || self.falling_stone_parent(p).is_some()
                || self.snow_parent(p).is_some()
                || self.expected_removals.iter().any(|c| c.accepts(p)))
    }

    /// 6CB57B 先发爆炸再注销弹体。接收端用仍在场的投掷实例核对，不用本地落地动画时钟代替控制席。
    fn character_bomb_parent(&self, p: &StationaryObjectPacket<0>, now: Option<i32>) -> Option<(usize, RemovalChild)> {
        if p.identity[1] == u16::MAX || p.position[2] != 0 {
            return None;
        }
        self.instances.iter().enumerate().find_map(|(i, o)| {
            let child = RemovalChild::character_bomb(o, false)?;
            (o.remote && child.accepts_at(p, now)).then_some((i, child))
        })
    }

    /// 同一怪物可同时留有换主前后的对象。只有在本席已回放对应 CREATE 后才承接子 15。
    pub fn receive_registered_child(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        // 695317 从前一枚物件的 +81C/+820 转交参数。怪物 ACT 没有角色蓄力字节。
        if let Some([network, _]) = p.owner
            && self.owns_source_child(p)
        {
            let previous = std::mem::replace(&mut self.remote, true);
            let result = self.receive_source_child(p, network, now);
            self.remote = previous;
            return result.map(Some);
        }
        if self.expected_child(p).is_none() && self.shooting_star_parent(p).is_none()
            && self.falling_stone_parent(p).is_none() {
            return Ok(None);
        }
        let previous = std::mem::replace(&mut self.remote, true);
        let result = self.receive_child(pvf, p, now);
        self.remote = previous;
        result.map(Some)
    }

    /// 6BBD66 只承接已登记且仍在飞行的星体，接收和预筛共用相同的真实父对象校验。
    fn shooting_star_parent(&self,p:&StationaryObjectPacket<0>)->Option<usize> {
        let parent=p.owner?;
        self.instances.iter().position(|o| {
            o.peer_id==Some(parent) && !o.dead && o.remote
                && matches!(o.falling,Some(warning::Falling::ShootingStar(_)))
                && o.definition.index+1==u32::from(p.index)
                && p.parameter==o.impact_level() && p.identity[0]==parent[0]
                && p.direction==dnf_protocol::peer::ObjectDirection::Neutral && p.position[2]==0
        })
    }

    /// 只接受已回放的 ACT 声明或已登记的雪片、陨石派生；不凭外部编号直接加载任意 OBJ。
    pub fn receive_child(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        let parent = p.owner.context("missing child owner")?;
        ensure!(self.remote && p.identity != parent, "invalid child owner");
        if self.instances.iter().any(|o| o.peer_id == Some(p.identity)) {
            return Ok(false);
        }
        ensure!(
            p.identity[0] == parent[0] || self.awaits_child(p),
            "invalid child owner"
        );
        let source = self.instances.iter().position(|o| o.peer_id == Some(parent));
        let master = source.map(|i| self.instances[i].candidate().key);
        if let Some((i, child)) = self.character_bomb_parent(p, Some(now)) {
            self.stationary(
                ObjectSpawn { definition: child.definition, level: child.level, master: Some(child.master) },
                p.position.map(i32::from), child.right, now, p.identity[0], Some(p.identity[1]),
            )?;
            self.instances[i].class_emitted = true;
            return Ok(true);
        }
        if let Some(i) = source && self.instances[i].is_explosive_oil() {
            return self.receive_oil_child(p, now);
        }
        // 6B95A9 只承接已经登记的 MAP 火弹。落地 15h 可先于观察席本轮物理步，子物件安装后等待父弹 17h。
        if let Some(i) = source
            && let o = &self.instances[i]
            && o.map_source_level.is_some()
            && let factory::Class::CNFireMissile(_, child) = &o.definition.class
        {
            let (_, direction) = o.followup_source(None, parent);
            if !o.remote || o.dead || o.class_emitted || parent[0] != p.identity[0]
                || p.identity[1] == u16::MAX || p.direction != direction
                || child.index != u32::from(p.index) || p.parameter != o.level
                || p.position[2] != 0 || p.position.map(i32::from) != o.particle_position_at(now)?
            {
                return Ok(false);
            }
            self.stationary(
                ObjectSpawn { definition: child.clone(), level: p.parameter, master },
                p.position.map(i32::from), direction.initial_right(), now,
                p.identity[0], Some(p.identity[1]),
            )?;
            self.instances[i].finish_followup()?;
            return Ok(true);
        }
        if let Some(i) = self.falling_stone_parent(p) {
            self.receive_stone_spark(i, p, now)?;
            return Ok(true);
        }
        if let Some(i) = self.snow_parent(p) {
            let def = self.instances[i].definition.clone();
            self.stationary(
                ObjectSpawn {
                    definition: def,
                    level: p.parameter,
                    master,
                },
                p.position.map(i32::from),
                p.direction.initial_right(),
                now,
                p.identity[0],
                Some(p.identity[1]),
            )?;
            self.instances[i].snow_emitted = true;
            return Ok(true);
        }
        if let Some(i) = self.shooting_star_parent(p) {
            let Some(warning::Falling::ShootingStar(def)) = &self.instances[i].falling else {
                unreachable!()
            };
            self.stationary(
                ObjectSpawn {
                    definition: def.clone(),
                    level: p.parameter,
                    master,
                },
                p.position.map(i32::from),
                p.direction.initial_right(),
                now,
                p.identity[0],
                Some(p.identity[1]),
            )?;
            self.instances[i].impact_shake();
            self.instances[i].falling = None;
            return Ok(true);
        }
        if let Some(i) = self.expected_removals.iter().position(|c| c.accepts_at(p, Some(now))) {
            let c = &self.expected_removals[i];
            self.stationary(
                ObjectSpawn {
                    definition: c.definition.clone(),
                    level: c.level,
                    master: Some(c.master),
                },
                p.position.map(i32::from),
                c.right,
                now,
                p.identity[0],
                Some(p.identity[1]),
            )?;
            let child = self.expected_removals.remove(i);
            if let Some(attack) = child.creature
                && let Some(o) = self.instances.iter_mut().find(|o| o.peer_id == Some(p.identity)) {
                o.creature = Some(attack);
            }
            return Ok(true);
        }
        let Some(i) = self.expected_child(p) else {
            return Ok(false);
        };
        let def = ObjectDefinition::load(pvf, p.index.into())?;
        let pending = self.expected_children.remove(i);
        let master = pending.1.master.or(master);
        let result = self.stationary(
            ObjectSpawn {
                definition: def.into(),
                level: p.parameter,
                master,
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            p.identity[0],
            Some(p.identity[1]),
        );
        if let Err(error) = result {
            self.expected_children.insert(i, pending);
            return Err(error);
        }
        self.bind_child_source(pending.0);
        Ok(true)
    }
    /// 当前对象世界的本地编号和其他角色的相同编号属于不同实例。
    pub(crate) fn local_key(&self, id: u32) -> Key {
        Key::Passive(self.owner, id)
    }
    /// B00535 按具体实例读取已有额外动作的开关。不同来源的同号对象不能共用一份。
    pub fn room_triggers<'a>(
        worlds: impl Iterator<Item = &'a Self>,
    ) -> Arc<crate::action::TriggerScene> {
        let mut table = crate::action::TriggerScene::default();
        for o in worlds.flat_map(|w| &w.instances).filter(|o| !o.dead) {
            if let Some((id,slot))=o.rasa_binding(){
                table.rasa.get_or_init(Default::default).lock().unwrap().entry(id).or_default()[slot]=true;
            }
            let key = Key::Passive(o.owner, o.id);
            if matches!(o.kalla.as_deref(), Some(kalla::State::Fire { .. })) {
                table.kalla.push((key, o.motion.spawn.at));
            }
            if !o.state.flags.custom.is_empty() {
                table.custom.insert(key, o.state.flags.custom.clone());
            }
            if !o.state.saved.is_empty() {
                table.saved.insert(key, o.state.saved.clone());
            }
        }
        Arc::new(table)
    }
    /// 同一房间内的所有玩家共用这一轮开关快照，下一轮由场景重新采集。
    pub fn install_trigger_scene(&mut self, flags: Arc<crate::action::TriggerScene>) {
        self.shared_triggers = Some(flags);
    }
    /// 独立对象世界也能检查自己的其他对象，内部当前 ACT 的开关始终实时读取。
    pub(super) fn trigger_scene(&self) -> Arc<crate::action::TriggerScene> {
        self.shared_triggers
            .clone()
            .unwrap_or_else(|| Self::room_triggers(std::iter::once(self)))
    }
    /// 7863DA 从同一份活动对象表取双方实际队伍，未登记的对象不因同为未知而算作友方。
    pub(crate) fn same_team(&self, actor: Identity, other: Identity) -> bool {
        let team = |id| self.scene.iter().find(|c| c.network == Some(id)).and_then(|c| c.team);
        actor == other || team(actor).is_some_and(|a| team(other) == Some(a))
    }

    /// 房间快照不复制自己管理的被动对象，更新和创建时再读取它们。
    pub fn install_scene(&mut self, owner: Identity, remote: bool, scene: Arc<[Candidate]>) {
        self.install_candidates(Some(owner), remote, scene);
    }
    /// 怪物换控制席时只更新来源场景，新旧投射物各自保留创建时的控制标志。
    pub(crate) fn install_native_scene(&mut self, owner:Identity, scene:Arc<[Candidate]>) {
        self.owner=Some(owner);
        self.source_last = None;
        self.scene = scene.into();
    }
    /// 51FC50 的地图机关没有角色父对象。场景里的首个玩家不能成为机关的属性来源。
    pub fn install_map_scene(&mut self, scene: Arc<[Candidate]>) {
        self.install_map_control(scene, false);
    }
    /// 换房主只移交现存对象的控制权，保留原行号和 ACT 计时。
    pub fn install_map_control(&mut self, scene: Arc<[Candidate]>, remote: bool) {
        self.install_candidates(None, remote, scene);
    }
    /// 两类创建来源共用离场检查和同一份活动对象快照。
    fn install_candidates(
        &mut self,
        owner: Option<Identity>,
        remote: bool,
        scene: Arc<[Candidate]>,
    ) {
        // 当前所有者的实例由回收循环通知。队员、召唤物和对端 OBJ 由相邻两次房间快照发现移除。
        if !remote
            && self.owner == owner
            && self
                .instances
                .iter()
                .any(|o| o.observes_removal() || !o.state.saved.is_empty())
        {
            let present: std::collections::HashSet<_> = scene.iter().map(|c| c.key).collect();
            self.departures
                .extend(self.scene.iter().copied().filter(|c| {
                    !matches!(c.key, Key::Passive(id, _) if id == self.owner)
                        && !present.contains(&c.key)
                }));
        }
        let track_removals = self.owner == owner && !self.scene.is_empty();
        self.shared_triggers = None;
        self.owner = owner;
        self.remote = remote;
        self.source_last = None;
        let previous = std::mem::replace(&mut self.scene, scene.into());
        if track_removals {
            self.owner_hit_table.retire(&previous, &self.scene);
        }
        for object in &mut self.instances {
            // 64DE80 在接收席也注销被排除的直击身份，不影响 64DFA0 的普通历史重置。
            if track_removals {
                object.retire_exclusions(&previous, &self.scene);
            }
            object.owner = self.owner;
            if object.master.is_none() && !object.is_explosive_oil() {
                object.master = owner.map(Key::Character);
            }
            object.remote = object.separate_control.map_or(remote, |local| !local);
        }
        if self.instances.is_empty() { return; }
        let current = self.snapshot();
        for object in &mut self.instances {
            object.scene = current.clone();
        }
    }
    /// AE6BFB 仅控制端处理移除。连锁销毁可能产生新的移除，每个实例仅派发一次。
    pub(super) fn notify_removals(&mut self, now: i32) -> Result<()> {
        let mut removed = std::mem::take(&mut self.departures);
        if self.remote
            || !self
                .instances
                .iter()
                .any(|o| o.observes_removal() || !o.state.saved.is_empty())
        {
            return Ok(());
        }
        let mut notified = std::collections::HashSet::new();
        loop {
            removed.extend(
                self.instances
                    .iter()
                    .filter(|o| o.dead && notified.insert(o.id))
                    .map(PassiveObject::candidate),
            );
            if removed.is_empty() {
                break;
            }
            let current = self.snapshot();
            for target in removed.drain(..) {
                for watcher in &mut self.instances {
                    // 4FEAFD → 4A8720 删除所有引用离场对象的槽位，避免同号对象复用旧目标。
                    watcher.state.saved.retain(|_, v| *v != target.key);
                    if !watcher.observes_removal() {
                        continue;
                    }
                    watcher.scene = current.clone();
                    watcher.event_with_removal(Event::Destroy, now, Some(&target))?;
                }
            }
            self.resolve_directed(now)?;
        }
        Ok(())
    }

    /// 本地对象即使没有网络编号也能参加 WHICH PASSIVE。
    pub(crate) fn snapshot(&self) -> Arc<[Candidate]> {
        let mut result = Vec::with_capacity(self.scene.len() + self.instances.len());
        if let Some(key) = self.source_last {
            result.extend_from_slice(&self.scene);
            if let Some(i) = result.iter().position(|c| c.key == key) {
                result[i..].rotate_left(1);
            }
        } else {
            result.extend(self.scene.iter().copied()
                .filter(|o| !matches!(o.key,Key::Passive(owner,_) if owner==self.owner)));
        }
        result.extend(self.inactive_candidates(None));
        result.extend(self.instances.iter().filter(|o| !o.dead).map(PassiveObject::candidate));
        result.into()
    }
    /// 4E2407 精通通知排在同一对象的创建之后。
    pub(crate) fn queue_throw_mastery(&mut self,p:dnf_protocol::peer::ThrowMasteryPacket){
        self.messages.push(p.message());
    }
    /// 在创建来源执行前记录世界队列位置，不接触实例命中、行为和退场队列。
    pub fn creation_message_cursor(&self) -> usize {
        self.messages.len()
    }

    /// 仅取出该来源刚刚追加的创建与附加通知。此前的消息仍由原战斗流程按命中顺序发布。
    pub fn append_creation_messages(&mut self, cursor: usize, out: &mut Vec<PeerMessage>) {
        out.extend(self.messages.drain(cursor..));
    }

    /// 单人房不会调用 take_messages。释放本帧的对等消息，保留继续执行所需的角色和场景输出。
    pub(crate) fn discard_peer_messages(&mut self) {
        self.contact_messages.clear();
        self.removal_parents.clear();
        self.messages.clear();
        for o in &mut self.instances {
            o.messages.clear();
            if let Some(queue) = &mut o.action_requests {
                queue.clear();
            }
        }
    }

    /// 取出尚未发送的请求，包含已在本帧被回收的实例。
    pub fn take_messages(&mut self) -> Vec<PeerMessage> {
        self.removal_parents.clear();
        for o in &mut self.instances {
            self.messages.append(&mut o.messages);
        }
        self.messages.append(&mut self.contact_messages);
        std::mem::take(&mut self.messages)
    }
    /// 4FA519、4FA7E2 从控制角色 +708 取网络域，生成者仍是 21h 的 MAP 行。
    /// 控制者和副本都转交给对应席位，随后用该席位与技能共用的编号分配器和收包表。
    pub fn route_map_children(&mut self, seat: u8, actor: &mut ObjectWorld) {
        self.collect_outputs();
        self.bind_child_controller(seat);
        for (parent, request) in self.expected_children.drain(..) {
            actor.expected_children.push((parent, request));
        }
        if self
            .outputs
            .iter()
            .any(|o| matches!(o.3, Command::Create(_)))
        {
            for output in std::mem::take(&mut self.outputs) {
                if matches!(output.3,Command::Create(_)) {
                    actor.outputs.push(output);
                } else {
                    self.outputs.push(output);
                }
            }
        }
    }
    /// 4FA519 从控制角色的 +708 取子15网络域，末动作自身的21h身份仍保留为创建来源。
    pub(crate) fn bind_child_controller(&mut self,seat:u8) {
        let network=dnf_protocol::peer::passive_network(seat);
        for (_,request) in &mut self.expected_children {
            if let Some(id)=&mut request.controller {id[0]=network;}
        }
        for (_,_,_,command) in &mut self.outputs {
            if let Command::Create(request)=command
                && let Some(id)=&mut request.controller {id[0]=network;}
        }
    }
    /// 只查找这个发送席位已登记的受控实例。
    fn received(&mut self, id: Identity) -> Result<&mut PassiveObject> {
        let scene = self.snapshot();
        let object = self
            .instances
            .iter_mut()
            .find(|o| o.peer_id == Some(id) && !o.dead && o.remote)
            .context("unknown peer object")?;
        object.scene = scene;
        Ok(object)
    }
    /// 946928 的行为接收入口。
    pub fn receive_behavior(&mut self, p: &BehaviorPacket, now: i32) -> Result<()> {
        self.received(p.source)?.replay(p, now)?;
        self.resolve_directed(now)
    }
    /// 942C54 的被动对象状态不共用角色的状态编号。
    pub fn receive_object_state(&mut self, p: &SetStatePacket, now: i32) -> Result<()> {
        self.receive_state_with_source(p, now, None)
    }
    /// 63F3A4 从当前状态的来源取技能，不把预警时刻的等级当成异常等级。
    pub(crate) fn receive_state_with_source(&mut self, p: &SetStatePacket, now: i32, source: Option<crate::skill::SkillSource<'_>>) -> Result<()> {
        self.receive_object_transition(p, now, source, None)
    }

    /// 地图机关优先使用原通道。角色报文复用入口已选定的处理函数，其他来源在定位后选取。
    pub(super) fn receive_object_transition(
        &mut self,
        p: &SetStatePacket,
        now: i32,
        mut source: Option<crate::skill::SkillSource<'_>>,
        selected: Option<StateReceiver>,
    ) -> Result<()> {
        if p.network_id == dnf_protocol::peer::MAP_OBJECT_NETWORK
            && self.receive_gravity(p, now)?
        {
            return Ok(());
        }
        // 62CE30、62DA40 也接收由怪物 15h 创建的实例。所属席位仍由外层按网络域核对。
        if p.network_id != dnf_protocol::peer::MAP_OBJECT_NETWORK
            && self.instances.iter().any(|o| o.peer_id == Some([p.network_id, p.object_id]) && o.plant_device()) {
            let o = self.received([p.network_id,p.object_id])?;
            ensure!(o.receive_device_state(p.state,&p.arguments,now)?, "invalid plant state");
            return Ok(());
        }
        // 620520 的预警只属于地图中的可破坏物件。角色及 APC 创建的 OBJ 仍以 2 为首个自定义状态。
        if p.network_id == dnf_protocol::peer::MAP_OBJECT_NETWORK
            && p.state == 2
            && p.arguments.is_empty()
        {
            let o = self.received([p.network_id, p.object_id])?;
            if o.receive_device_state(p.state, &p.arguments, now)? {
                return Ok(());
            }
            if o.stage.warning_until.is_some() || o.stage.trap.is_some() {
                return o.trap_warning(now);
            }
        }
        if p.network_id == dnf_protocol::peer::MAP_OBJECT_NETWORK
            && p.state != super::state::DAMAGE
            && self
                .received([p.network_id, p.object_id])?
                .receive_device_state(p.state, &p.arguments, now)?
        {
            return Ok(());
        }
        let o = self.received([p.network_id, p.object_id])?;
        let receiver = selected
            .or_else(|| o.state_receiver(p, false))
            .context("unknown object state")?;
        match receiver {
            StateReceiver::Native(receive) => return receive(o, p.state, &p.arguments, now),
            StateReceiver::Damage => return o.receive_damage_state(&p.arguments, now),
            StateReceiver::Rasa => return o.rasa_state(&p.arguments, now, source.as_mut()),
            StateReceiver::Typhoon([direct, area, size]) => {
                if let Some(floor) = o.end_typhoon(now, [direct, area], size)? {
                    self.effects.push(floor);
                }
                return Ok(());
            }
            StateReceiver::Action => {}
        }
        ensure!(p.arguments.is_empty(), "unsupported object state arguments");
        if o.additional.twin.is_some() { return o.twin_state(p.state,now); }
        if o.black_hole.is_some() || o.ancient_trigger.is_some() {return o.receive_action_state(p.state,now);}
        if o.additional.priest_magic.is_some() { return o.receive_action_state(p.state, now); }
        if o.apocalypse.is_some() { return o.receive_action_state(p.state, now); }
        if o.will_driver.is_some() {
            ensure!(matches!(p.state, 3 | 4), "invalid WillDriver object state");
            return o.receive_action_state(p.state, now);
        }
        ensure!(
            p.state == super::state::STAND
                || (p.state == nugol_ball::NUGOL_BURST
                    && o.received_state == Some(nugol_ball::NUGOL_FLYING)
                    && matches!(o.definition.class, factory::Class::CNNugolBall(_)))
                || (p.state == launcher_bomb::STINGER_IMPACT
                    && o.received_state == Some(launcher_bomb::STINGER_FLYING)
                    && matches!(o.definition.class, factory::Class::CNStinger(_) | factory::Class::CNStingerSub(_)))
                || o.overgrowth_state_allowed(p.state)
                || (p.state == spitfire_tactical::FLASH_EXPLODE
                    && o.received_state == Some(spitfire_tactical::FLASH_ARMED)
                    && o.additional.mine.is_some())
                || (matches!(p.state, at_spitfire_emp::EMP_FIELD..=at_spitfire_emp::EMP_END) && o.additional.emp.is_some())
                || o.scope_transition(p.state)
                || (p.state == mechanic_gseries::BULLET_EXPLODE
                    && o.received_state == Some(mechanic_gseries::BULLET_FLYING)
                    && o.definition.index == mechanic_gseries::CORONA_BULLET)
                || (o.definition.index == spitfire_squad_rose::ROSE_GRENADE
                    && p.state == spitfire_squad_rose::ROSE_DETONATE
                    && o.received_state != Some(spitfire_squad_rose::ROSE_DETONATE))
                || o.grenade_transition(p.state)
                || p.state.checked_sub(o.definition.first_custom_state())
                    .and_then(|i| o.definition.action(ActionTarget::Custom(usize::from(i))))
                    .is_some(),
            "unknown object state"
        );
        o.receive_action_state(p.state, now)
    }
    /// 4A5DD0(1) 可由受击者发出 17。本机控制的物件仍由自身正常的发布队列处理。
    pub(crate) fn intercept(&mut self, o: &mut PassiveObject) -> Result<()> {
        if !o.dead && o.remote && let Some(id) = o.peer_id {
            self.messages.push(dnf_protocol::peer::DestroyObjectPacket(id).message());
        }
        o.destroy()
    }

    /// 4A5DD0(0)消费已由世界回调确认的完整身份，远端不取得控制权或额外发送17。
    pub fn consume_registered_object(&mut self,id:Identity)->Result<bool> {
        let Some(o)=self.instances.iter_mut().find(|o|!o.dead && o.network_identity()==Some(id)) else{return Ok(false)};
        if o.remote {self.published.remove(&id);}
        o.destroy()?;Ok(true)
    }

    /// 已经核对发起席和目标的 4A5DD0(1)，同一登记号不能重复触发后继或再次发布。
    pub(crate) fn receive_forced_removal(
        &mut self, id: Identity, permitted: impl Fn(&PassiveObject) -> bool,
    ) -> Result<bool> {
        self.remove_peer_object(id, Removal::Forced, permitted)
    }

    /// 强制销毁只接受经过 13、方向和拦截窗口校验的那位角色，不回送 17。
    pub fn receive_interception(&mut self, id: Identity, target: Identity) -> Result<bool> {
        self.receive_forced_removal(id, |o| o.interceptor == Some(target) && o.permits_forced_removal())
    }

    /// 51D332…51D39B 只由控制端销毁指定队伍的必毁物件，保留普通物件的触发器和计时。
    pub fn destroy_required_objects(&mut self, team: i32) -> Result<()> {
        for o in &mut self.instances {
            if !o.dead && !o.remote && o.team == Some(team)
                && o.definition.document.must_be_destroyed()
            {
                o.destroy()?;
            }
        }
        Ok(())
    }

    /// 93D260 按创建时刻计算当前坐标。6BA400 的后继和 4ADA00 的末动作读取的是回收帧，
    /// 已经落地或暂停者保留原坐标，制导和自定义运动继续使用各自的回调。
    pub(crate) fn finish_peer_particle(&mut self, id:Identity, now:i32) -> Result<bool> {
        if !self.remote {return Ok(false);}
        let Some(o) = self.instances.iter_mut().find(|o| o.peer_id == Some(id) && !o.dead) else {return Ok(false)};
        if o.awaiting_removal || o.last >= now
            || !(matches!(o.definition.class,factory::Class::CNCreateOnDestroyObject(..))
                || o.definition.last_action.is_some()) {return Ok(false);}
        let Some(d) = &o.particle else {return Ok(false)};
        // 判交在 PTL 之前，命中引发的 17 沿用该次接触点。自然结束则与 update_on_map 共用追踪及普通积分。
        if o.peer_contact_ms != Some(now) {
            if o.tracking.is_some() {
                o.advance_homing_particle(now, now.wrapping_sub(o.motion.spawn.at), now.wrapping_sub(o.last))?;
            } else {
                o.motion.step(d, now)?;
            }
        }
        self.receive_destroy(id)?;
        self.received_removals+=1;
        Ok(true)
    }

    /// 9459A1 对已经回收的实例不会再次创建销毁效果。
    pub fn receive_destroy(&mut self, id: Identity) -> Result<()> {
        ensure!(self.remote, "local object cannot receive peer command");
        self.expect_sunken_children();
        self.receive_registered_removal(id)?;
        Ok(())
    }

    /// 9459A1 在发射席和对象号核对后调用。怪物表可同时包含换主之前和之后的投掷物。
    pub(crate) fn receive_registered_removal(&mut self, id: Identity) -> Result<bool> {
        self.remove_peer_object(id, Removal::Registered, |_| true)
    }

    /// 4A9980 读取当前控制者，4A5DD0 仍写入 15h 分配的双标识。不能改用新席的编号。
    pub(crate) fn transfer_projectiles(&mut self, owner: Identity, local: bool) {
        for o in &mut self.instances {
            if o.remote != local || !o.follows_monster_control(owner) {
                continue;
            }
            o.remote = !local;
            let id = o.peer_id.unwrap();
            if local {
                self.published.insert(id);
            } else {
                self.published.remove(&id);
            }
        }
    }

    /// 17h 先核对双标识、存活和发起条件。只有普通移除触发蛋池，强制移除撤发布记录且不能回送。
    fn remove_peer_object(
        &mut self, id: Identity, kind: Removal, permitted: impl Fn(&PassiveObject) -> bool,
    ) -> Result<bool> {
        let Some(o) = self.instances.iter_mut().find(|o| !o.dead && o.peer_id == Some(id) && permitted(o))
        else { return Ok(false); };
        match kind {
            Removal::Registered => {
                o.egg_pool();
                o.destroy()?;
            }
            Removal::Forced => {
                self.published.remove(&id);
                o.destroy_with_request(false)?;
            }
        }
        if let Some(child) = RemovalChild::from_removed(o) {
            self.expected_removals.push(child);
        }
        Ok(true)
    }
    /// 4AA360 的父对象读取在原创建调用内完成。这里 ACT、PTL 和收包分批处理，跨批次只保留属性。
    pub(super) fn preserve_creation_sources(&mut self) {
        if self.pending_sources.is_empty()
            && !self.instances.iter().any(|o| o.dead && o.creation_source().is_some()) {
            return;
        }
        let sources = self.outputs.iter().filter_map(|(id, _, _, command)| {
            if let Command::Create(c) = command {
                Some(c.master.unwrap_or_else(|| self.local_key(*id)))
            } else { None }
        }).chain(self.expected_children.iter().filter_map(|(_,c)| c.master))
            // 6CBE6D 在预警结束才创建子对象；发出预警的短命 OBJ 可能已经销毁。
            .chain(self.instances.iter().filter(|o| o.warning.is_some()).filter_map(|o| o.master))
            .chain(self.expected_removals.iter().map(|c| c.master))
            .filter_map(|key| match key {
                Key::Passive(owner, id) if owner == self.owner => Some(id),
                _ => None,
            }).collect::<std::collections::HashSet<_>>();
        self.pending_sources.retain(|id,_| sources.contains(id));
        if !sources.is_empty() {
            for o in &self.instances {
                if o.dead && sources.contains(&o.id) && let Some(saved) = o.creation_source() {
                    self.pending_sources.insert(o.id, saved);
                }
            }
        }
    }

    /// 只把被动对象有明确消费者的命令递交给目标实例。
    pub fn apply_to_object(&mut self, key: Key, cmd: Command, now: i32) -> Result<()> {
        if let Key::Passive(owner, id) = key
            && self.owner == owner
            && let Some(o) = self.instances.iter_mut().find(|o| !o.dead && o.id == id)
        {
            match cmd {
                Command::Trigger(slot, enabled) => o.state.change_trigger(slot, enabled),
                // AEE016 的异常状态需要活动对象，普通被动对象没有该接口。
                Command::ActiveStatus(_) => {}
                Command::Assign(..)
                | Command::SelectCustom(_)
                | Command::RandomCustom(_)
                | Command::ChangeAttack(_) => {
                    anyhow::bail!("unsupported cross-object ACT command {cmd:?}")
                }
                _ => o.execute(vec![cmd], now)?,
            }
        }
        Ok(())
    }
    /// 先收齐本批目标再修改实例集合，销毁产生的新事件继续按原顺序消费。
    pub(crate) fn resolve_directed(&mut self, now: i32) -> Result<()> {
        loop {
            let mut pending = Vec::new();
            for o in &mut self.instances {
                for (id, pos, right, cmd) in std::mem::take(&mut o.outputs) {
                    if o.remote && matches!(&cmd,Command::Create(c) if c.parent.is_some()) {
                        if let Command::Create(c) = cmd {
                            self.expected_children.push((c.parent.unwrap(), c));
                        }
                    } else if let Command::Directed(target, c) = cmd {
                        let mut origin = o.candidate();
                        origin.position = pos;
                        origin.right = right;
                        pending.push((origin, target, *c))
                    } else {
                        self.outputs.push((id, pos, right, cmd));
                    }
                }
            }
            if pending.is_empty() {
                break;
            }
            for (source, target, cmd) in pending {
                if !matches!(cmd, Command::SpawnSummon(_))
                    && matches!(target.key,Key::Passive(owner,_) if owner==self.owner)
                {
                    self.apply_to_object(target.key, cmd, now)?;
                } else {
                    self.directed.push((source, target, cmd));
                }
            }
        }
        Ok(())
    }
}
