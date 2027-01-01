//! 7DDAF0、7DE060、7DE3F0、838E80。熔岩穴派生回调复用属性类别、附层、异常及原对象工厂。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::IsBoss;
use super::*;
use crate::action::Command;
use crate::{character::active_status::ActiveStatus, passive_object::EffectClip};

pub(super) struct Parameters {
    pub(super) ints: Vec<i32>,
    charge: Vec<Motion>,
    impact: Option<EffectClip>,
    dust: Option<Arc<crate::particle_scene::GraphicSource>>,
    web: Option<EffectClip>,
    explosion: Option<Arc<crate::passive_object::ObjectDefinition>>,
}
#[derive(Default)]
pub(super) struct Instance {
    summoned: u8,
    accelerated: bool,
    armor_announced: bool,
    dispel_announced: bool,
    charge: u8,
    impact: bool,
    web: bool,
}
impl Parameters {
    /// 7DC180/7DC2E0 原序读取整数；7DD790 和 7DE267 的隐式动画保持原完整路径。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Option<Arc<Self>>> {
        let len = match id {
            _ if native_rtti::atlas(id) => 2,
            _ if native_rtti::goliath(id) => 7,
            _ if native_rtti::titan(id) => 1,
            _ if native_rtti::hela(id) => 6,
            50034 => 3,
            _ => return Ok(None),
        };
        let row = mob.field("[int data]")?;
        let ints = (0..len).map(|i| row.integer(i)).collect::<Result<_>>()?;
        let giant = native_rtti::abom(id);
        let mut charge = Vec::new();
        if giant {
            for i in 0..if native_rtti::atlas(id) { 2 } else { 3 } {
                charge.push(motion("[etc motion]", i)?.context("missing magma charge")?);
            }
        }
        Ok(Some(Arc::new(Self {
            ints,
            charge,
            dust: giant
                .then(|| {
                    crate::global::particle::CreateParticleCreater(
                        pvf,
                        "common/commoneffect/particle/dustmove.ptl",
                    )
                })
                .transpose()?,
            impact: giant
                .then(|| {
                    EffectClip::load(pvf, "monster/magma/animation_common/downattackeffect.ani")
                })
                .transpose()?,
            web: native_rtti::atlas(id)
                .then(|| EffectClip::load(pvf, "monster/magma/animation_atlas/throwwebeffect.ani"))
                .transpose()?,
            explosion: native_rtti::hela(id)
                .then(|| crate::passive_object::ObjectDefinition::load(pvf, 30320).map(Arc::new))
                .transpose()?,
        })))
    }
}
impl Monster {
    /// 4729C0 的 CNSuperArmor 在普通攻击期间安装；歌利亚、泰坦另由各自 HP 槽维持。
    pub(super) fn magma_armor(&self) -> bool {
        let Some(p) = &self.data.magma else {
            return false;
        };
        if p.charge.is_empty() {
            return false;
        }
        let low = match self.info.monster_index {
            id if native_rtti::goliath(id) => Some(p.ints[6]),
            id if native_rtti::titan(id) => Some(p.ints[0]),
            _ => None,
        };
        matches!(self.state, State::Attack(_))
            || low.is_some_and(|v| {
                let rate = v as f32 * 0.01_f32;
                f64::from(self.hp as f32) <= f64::from(self.max_hp() as f32) * f64::from(rate)
            })
    }
    /// 状态回调卸下旧充能节点；每次攻击独立登记，不能让共享 ANI 留下上一次的帧号。
    pub(super) fn enter_magma(&mut self) {
        if self.data.magma.is_some() {
            self.magma.charge = 0;
            self.magma.impact = false;
            self.magma.web = false;
            self.magma.dispel_announced = false;
        }
    }
    /// 7DDAF0 两个一次性阈值分别召唤亚德炎和吞灵者；4FAB70 统一处理对象身份和 16h。
    pub(super) fn advance_magma(
        &mut self,
        player: &PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let Some(p) = self.data.magma.clone() else {
            return Ok(());
        };
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        match self.info.monster_index {
            id if native_rtti::atlas(id)
                && controller
                && IsBoss(self.info.monster_type)
                && !self.magma.accelerated
                && self.hp < self.max_hp().wrapping_mul(p.ints[0]) / 100 =>
            {
                // 7DE0E6 和 7DE111 向类别零的 230/240 字段各加 1.5，最终属性再由公共接口读取。
                for kind in [stat::ATTACK_SPEED, stat::MOVE_SPEED] {
                    *self.native_multipliers.entry(kind).or_insert(1.) += 1.5;
                }
                self.magma.accelerated = true;
            }
            id if native_rtti::goliath(id) && controller => {
                for stage in 0..2 {
                    if self.magma.summoned & (1 << stage) != 0
                        || self.hp >= self.max_hp().wrapping_mul(p.ints[stage]) / 100
                    {
                        continue;
                    }
                    let [x, y, z] = self.position();
                    let count = p.ints[4 + stage];
                    let level = p.ints[2 + stage] as u8;
                    for n in 0..count {
                        // E64C48 是原 double 51.42857142857143，原 EXE 直接送入 fsin/fcos，保留这一行为。
                        let angle = f64::from(n) * 51.42857142857143;
                        self.queue_native_summon(
                            601,
                            level,
                            false,
                            [
                                (f64::from(x) + crate::global::math::Cos(angle) * 100.) as i32,
                                (f64::from(y) + crate::global::math::Sin(angle) * 100.) as i32,
                                z + 10,
                            ],
                        )?;
                    }
                    self.queue_native_summon(50069, p.ints[2] as u8, false, [x, y, z])?;
                    // 7DDD69、7DDEF9 各段创建吞灵者后均请求相同下标。
                    self.request_speech(24, Some(2), false);
                    self.magma.summoned |= 1 << stage;
                }
            }
            id if native_rtti::titan(id) && !self.magma.armor_announced => {
                let rate = p.ints[0] as f32 * 0.01_f32;
                if f64::from(self.hp as f32) <= f64::from(self.max_hp() as f32) * f64::from(rate) {
                    // 7DE4C3 只在首次创建霸体附加时发言，恢复后重挂走 7DE4C9。
                    self.magma.armor_announced = true;
                    self.request_speech(24, Some(4), false);
                }
            }
            id if native_rtti::hela(id) => {
                let missing = self
                    .statuses
                    .as_deref()
                    .is_none_or(|s| !s.has(ActiveStatus::Burn));
                if missing {
                    // 838E80 直接调用 +42C，而非 +428 的概率/等级差请求；不移除公共灼伤的传播消费者。
                    let slot = crate::attack::AttackActiveStatus {
                        status: ActiveStatus::Burn as i32,
                        level: p.ints[2],
                        probability: 100.,
                        duration: 999999999,
                        parameters: vec![0, p.ints[3], p.ints[4], p.ints[5]],
                    };
                    let source = self.status_source();
                    let states = self.statuses.get_or_insert_with(|| {
                        Box::new(player.runtime.resources.statuses.empty_like())
                    });
                    states.set_monster(ActiveStatus::Burn, &slot, source, now)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 7DD790 地面攻击的独立动画、震屏和声音；充能附层始终由公共 Motion 时钟推进。
    pub(super) fn magma_frames(&mut self, player: &mut PlayerCharacter, now: i32) -> Result<()> {
        let (Some(p), State::Attack(i), Some(frame)) = (
            self.data.magma.clone(),
            self.state,
            GetAnimationFrameIndex(&self.animation),
        ) else {
            return Ok(());
        };
        if p.charge.is_empty() {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        // 7DE6B8 只跳过控制端建物，7DE6EB 两端均在第十一帧发言一次。
        if native_rtti::titan(self.info.monster_index) && slot == 2 && frame == 11 && !self.magma.dispel_announced {
            self.magma.dispel_announced = true;
            self.request_speech(24, Some(5), false);
        }
        let charge = if native_rtti::atlas(self.info.monster_index) {
            slot == 2
        } else {
            slot == 1
        };
        if charge && self.magma.charge == 0 {
            for clip in p.charge.iter().take(2) {
                Self::attach_layer(&mut self.attached, clip, 0, [0; 2], now)?;
            }
            self.magma.charge = 1;
            player.runtime.resources.play("ENERGY_CHARGE");
        }
        if charge && frame >= 1 && self.magma.charge == 1 && p.charge.len() == 3 {
            self.attached.retain(|(a, _)| {
                !p.charge
                    .iter()
                    .take(2)
                    .any(|m| Arc::ptr_eq(&m.clip, &a.clock.clip))
            });
            Self::attach_layer(&mut self.attached, &p.charge[2], 0, [0; 2], now)?;
            self.magma.charge = 2;
            player
                .runtime
                .resources
                .play(if native_rtti::goliath(self.info.monster_index) {
                    "SIZZLE_CREATE"
                } else {
                    "UPPER_HIT"
                });
        }
        if slot == 0 && frame == 2 && !self.magma.impact {
            self.magma.impact = true;
            let [x, y, z] = self.position();
            let clip = p.impact.as_ref().unwrap();
            clip.emit(
                &mut player.particles,
                [x + if self.right { 150 } else { -150 }, y, z + 21],
                !self.right,
                None,
                now,
            )?;
            let dz = (player.runtime.damage.random_value() % 10) as i32;
            player.particles.emit_at_position(
                p.dust.as_ref().unwrap(),
                [x + if self.right { 110 } else { -110 }, y + 20, z + dz],
                !self.right,
                now,
            );
            player.runtime.resources.play("TAU_GROUND_HIT");
            self.objects
                .outputs
                .push((0, self.position(), self.right, Command::Shake([4, 400])));
        }
        if native_rtti::atlas(self.info.monster_index)
            && slot == 2
            && frame >= 2
            && !self.magma.web
        {
            self.magma.web = true;
            let [x, y, z] = self.position();
            let clip = p.web.as_ref().unwrap();
            clip.emit(
                &mut player.particles,
                [x + if self.right { 65 } else { -65 }, y - 10, z + 50],
                self.right,
                None,
                now,
            )?;
        }
        if native_rtti::atlas(self.info.monster_index)
            && slot == 2
            && frame >= 4
            && self.magma.charge == 1
        {
            self.magma.charge = 2;
            self.attached
                .retain(|(a, _)| !p.charge.iter().any(|m| Arc::ptr_eq(&m.clip, &a.clock.clip)));
            player.runtime.resources.play("QUICK_TURN");
        }
        Ok(())
    }
    /// 8393A0 成功且有效的攻击有百分之二十五创建 30320；使用实际接触起点和公共 15h。
    pub(super) fn magma_contact(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        attack: &AttackInfo,
        contact: CollisionBox,
        stuck: bool,
        now: i32,
    ) -> Result<()> {
        if !native_rtti::hela(self.info.monster_index)
            || !party.controller
            || stuck
            || !attack.can_combo()
            || player.runtime.damage.random_value() % 100 >= 25
        {
            return Ok(());
        }
        let def = self
            .data
            .magma
            .as_ref()
            .unwrap()
            .explosion
            .as_ref()
            .unwrap()
            .clone();
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            def,
            contact
                .origin
                .map(|v| crate::numeric::truncate_i32(f64::from(v))),
            self.right.into(),
            0,
            false,
        )?;
        Ok(())
    }
}

impl Battle {
    /// 原 15 的销毁后继和点燃后继都先查已登记父对象；控制席和对象域仍由同一房间名册核对。
    pub fn receive_native_child(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
        {
            return Ok(false);
        }
        for m in &mut self.monsters {
            let remote = m.objects.remote;
            m.objects.remote = true;
            m.objects.expect_sunken_children();
            m.objects.expect_drop_bomb_child(p);
            if p.index == 30417 && m.bones.is_some() && p.owner == Some(m.identity()) {
                m.objects.remote = remote;
                return m.receive_rising_bone(sender,p,now);
            }
            let result = if let Some(accepted)=m.objects.receive_meteor_child(p,now).transpose() {
                accepted
            } else if m.objects.awaits_child(p) {
                m.objects.receive_child(pvf, p, now)
            } else {
                m.objects.receive_oil_child(p, now)
            };
            m.objects.remote = remote;
            if result? {
                if p.owner == Some(m.identity()) {
                    let owner = m.identity();
                    let attack = m.attack_values();
                    let o = m.objects.instances.last_mut().context("missing native child")?;
                    o.inherit_monster(&attack);
                    // 6B8480 保留投放者，6B8540 已主动清空当前创建者。
                    if !o.is_explosive_oil() {
                        o.set_monster_creator(owner);
                    }
                }
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// 7E61D0 从原 MOB 的整数槽读取油瓶编号，空寿命由落地/动画消费者回收。
pub(super) fn projectiles(
    pvf: &Archive,
    mob: &Doc,
    id: u16,
    slot: usize,
    out: &mut Vec<Throw>,
) -> Result<()> {
    if id != 50034 || slot > 1 {
        return Ok(());
    }
    let (index, path) = if slot == 0 {
        (30321, "passiveobject/monster/magma/particle/redrock.ptl")
    } else {
        (
            mob.field("[int data]")?.integer(1)? as u32,
            "passiveobject/monster/magma/particle/redoilflask.ptl",
        )
    };
    let object = Projectile::load(pvf, index, path)?;
    let life = object.lifetime().unwrap_or(-1);
    out.push(Throw {
        reverse: None,
        object,
        offset: [20, 0, 50],
        after_frame: 2,
        yaw: 0,
        life,
    });
    Ok(())
}

use crate::combat::hit_attempt::{AttackPermissions, RelationQuery};
use crate::passive_object::PassiveObject;

struct FireContact {
    attacker: [u16; 2],
    root: [u16; 2],
    team: i32,
    confused: bool,
    permissions: AttackPermissions,
}
impl FireContact {
    /// +2B4 与队伍分别筛选。6B8480 的油迹仍属投放者，6B8540 的油迹已脱离投放者。
    fn permits(&self, oil: &PassiveObject) -> bool {
        self.attacker != oil.local_identity()
            && self
                .permissions
                .permits_relation(|q| {
                    Ok(match q {
                        RelationQuery::SameOwner => self.root == oil.attack_root(),
                        RelationQuery::BypassFriend => oil.definition.document.allow_friend_hit,
                        RelationQuery::Enemy => {
                            crate::combat::relation::EnemyRelationContext::dungeon(
                                self.team,
                                oil.candidate().team.unwrap_or(200),
                                self.confused,
                                self.root == oil.local_identity(),
                                oil.object_flags(),
                            )
                        }
                    })
                })
                .unwrap_or(false)
    }

    /// 投掷物按自身 ATK 和当前队伍判断，独立机关没有怪物父对象。
    fn object(o: &PassiveObject, network: u16, owner: Option<&Monster>) -> Option<Self> {
        let attacker = o.peer_id?;
        if attacker[0] != network || o.dead || !o.attack_enabled {
            return None;
        }
        let attack = o.attack.as_ref()?;
        attack.elemental_properties.contains(&0).then(|| Self {
            attacker,
            root: o.attack_root(),
            team: o
                .candidate()
                .team
                .unwrap_or_else(|| owner.map_or(200, |m| m.team().into())),
            confused: owner.is_some_and(Monster::confused),
            permissions: attack.into(),
        })
    }
}

impl Monster {
    /// 当前原攻击槽和主体帧共同决定火属性；接收端不以槽名或怪物名称代替 ATK。
    fn fire_body(&self, sender: u16) -> Option<FireContact> {
        if self.hp <= 0 || self.acknowledged || self.master() != Some(sender) {
            return None;
        }
        let State::Attack(i) = self.state else {
            return None;
        };
        let attack = self.attack_skill(&self.data.skills, i).active_attack(
            self.attack_body(),
            self.act_movement.as_deref(),
            GetAnimationFrameIndex(&self.animation)?,
        )?;
        attack
            .elemental_properties
            .contains(&0)
            .then(|| FireContact {
                attacker: self.identity(),
                root: self.identity(),
                team: self.team().into(),
                confused: self.confused(),
                permissions: attack.into(),
            })
    }
}
impl FireContact {
    /// 角色与 APC 的本体读取当前攻击信息。投射物另查自身 ATK，不能套用投手的武器属性。
    fn character(player: &PlayerCharacter) -> Option<Self> {
        let r = &player.runtime;
        let attacker = r.network_identity?;
        let attack = &r.resources.motions.attack;
        (r.attack_enabled && !r.hp.dead && attack.elemental_properties.contains(&0)).then(|| Self {
            attacker,
            root: attacker,
            team: r.combat_team().into(),
            confused: IsValidActiveStatus(r, ActiveStatus::Confuse),
            permissions: attack.into(),
        })
    }

    /// 944433 按发起席的本体或已创建物件复查属性。对端不拿到包时刻的动画重新判交。
    fn from_actor(player: &PlayerCharacter, attacker: [u16; 2], network: u16) -> Option<Self> {
        if player.runtime.network_identity == Some(attacker) {
            return Self::character(player);
        }
        let o = player
            .objects
            .instances
            .iter()
            .find(|o| o.peer_id == Some(attacker))?;
        Self::object(o, network, None)
    }
}

impl Battle {
    /// 4FA010 按首个有效火属性攻击判交。未铺油时不分配攻击框，也不复制房间对象。
    pub(super) fn attack_explosive_oils(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        online: bool,
    ) -> Result<()> {
        use std::borrow::Cow;
        let oils = |o: &PassiveObject| {
            !o.dead && o.is_explosive_oil() && !o.oil_ignited() && o.damage_box_enabled
        };
        let actors = std::iter::once(&*player)
            .chain(self.apcs.iter().map(|a| &a.player))
            .chain(others.iter().copied());
        let mut targets = self
            .monsters
            .iter()
            .flat_map(|m| &m.objects.instances)
            .map(|o| (o, true))
            .chain(
                actors
                    .flat_map(|a| &a.objects.instances)
                    .map(|o| (o, false)),
            )
            .filter(|(o, _)| oils(o))
            .peekable();
        if targets.peek().is_none() {
            return Ok(());
        }
        let local = self.local_actor();
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(local)) else {
            return Ok(());
        };
        let network = dnf_protocol::peer::passive_network(seat as u8);
        let mut sources = vec![];
        for m in &self.monsters {
            if let Some(source) = m.fire_body(local)
                && let Some(frame) = m.animation.current_frame()
            {
                sources.push((
                    source,
                    Cow::Borrowed(frame.attack_boxes.as_slice()),
                    m.position(),
                    m.right,
                    false,
                ));
            }
            for o in &m.objects.instances {
                if let Some(source) = FireContact::object(o, network, Some(m)) {
                    sources.push((
                        source,
                        Cow::Borrowed(o.attack_box_slice()),
                        o.position(),
                        o.motion.right,
                        false,
                    ));
                }
            }
        }
        // 本机角色对怪物对象的普通命中已经由 attack_grabbing_legs 交给完整的六次回调。
        let apcs = self
            .apcs
            .iter()
            .filter(|a| a.master == Some(local) && !a.acknowledged && !a.unsummoning())
            .map(|a| (&a.player, false));
        for (actor, hero) in std::iter::once((&*player, true)).chain(apcs) {
            if let Some(source) = FireContact::character(actor) {
                let r = &actor.runtime;
                sources.push((
                    source,
                    Cow::Owned(r.resources.motions.current_attack_boxes()),
                    r.position(),
                    GetDirection(&r.resources) == MovementDirection::Right,
                    hero,
                ));
            }
            for o in &actor.objects.instances {
                if let Some(source) = FireContact::object(o, network, None) {
                    sources.push((
                        source,
                        Cow::Borrowed(o.attack_box_slice()),
                        o.position(),
                        o.motion.right,
                        hero && !o.device_attack(),
                    ));
                }
            }
        }
        let mut pending = vec![];
        for (oil, monster) in targets {
            for (source, boxes, position, right, ordinary) in &sources {
                if monster && *ordinary || boxes.is_empty() || !source.permits(oil) {
                    continue;
                }
                if let Some(bounds) = crate::collision::intersect_animation_boxes(
                    boxes,
                    *position,
                    *right,
                    oil.damage_boxes(),
                    oil.position(),
                    oil.motion.right,
                ) {
                    pending.push((source.attacker, oil.local_identity(), bounds));
                    break;
                }
            }
        }
        for (attacker, target, bounds) in pending {
            if let Some(oil) = self
                .monsters
                .iter_mut()
                .flat_map(|m| &mut m.objects.instances)
                .chain(
                    self.apcs
                        .iter_mut()
                        .flat_map(|a| &mut a.player.objects.instances),
                )
                .chain(&mut player.objects.instances)
                .find(|o| o.local_identity() == target && o.is_explosive_oil())
            {
                oil.explosive_oil_contact(true);
            } else if !self.record_remote_oil(player, attacker, target) {
                continue;
            }
            let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                player, attacker, target, bounds,
            );
            if online {
                self.hits.push(packet);
            }
        }
        Ok(())
    }

    /// 其他队员的油迹只由其控制席结算。在 17h 到达前，同一攻击的历史阻止逐帧重发 13h。
    fn record_remote_oil(
        &mut self,
        player: &mut PlayerCharacter,
        attacker: [u16; 2],
        target: [u16; 2],
    ) -> bool {
        let key = crate::global::network::GetObjectId(target);
        for p in std::iter::once(player).chain(self.apcs.iter_mut().map(|a| &mut a.player)) {
            if p.runtime.network_identity == Some(attacker) {
                return AddHitObject(&mut p.runtime.resources.motions.hit_history, key);
            }
            if let Some(o) = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.peer_id == Some(attacker))
            {
                return o.with_collision_history_mut(|h| AddHitObject(h, key));
            }
        }
        for m in &mut self.monsters {
            if m.identity() == attacker {
                return AddHitObject(&mut m.grass_history, key);
            }
            if let Some(o) = m
                .objects
                .instances
                .iter_mut()
                .find(|o| o.peer_id == Some(attacker))
            {
                return o.with_collision_history_mut(|h| AddHitObject(h, key));
            }
        }
        false
    }

    /// 944433 的非活动受体没有 STUCK。13h 只登记点燃，油迹的控制席随后单独发 15h 和 17h。
    pub fn receive_oil_hit(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::HitPacket,
        player: &mut PlayerCharacter,
        other: Option<&mut PlayerCharacter>,
    ) -> Option<bool> {
        let lookup =
            |o: &&PassiveObject| o.peer_id == Some(p.target) && o.is_explosive_oil() && !o.dead;
        let monster = self
            .monsters
            .iter()
            .flat_map(|m| &m.objects.instances)
            .find(lookup);
        let target = monster.or_else(|| {
            self.apcs
                .iter()
                .map(|a| &a.player)
                .chain(std::iter::once(&*player))
                .chain(other.as_deref())
                .flat_map(|a| &a.objects.instances)
                .find(lookup)
        })?;
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Some(false);
        };
        if sender == self.roster.local
            || player.runtime.network_identity != Some([0x111, sender])
            || p.stuck
            || !f32::from_bits(p.contact_x_bits).is_finite()
            || p.contact_remaining[2..].iter().any(|&v| v < 0)
        {
            return Some(false);
        }
        let network = dnf_protocol::peer::passive_network(seat as u8);
        let from_player = FireContact::from_actor(player, p.attacker, network);
        if monster.is_some()
            && from_player.is_some()
            && !player
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.attacker) && o.device_attack())
        {
            return None;
        }
        let fire = from_player.is_some_and(|v| v.permits(target))
            || self.apcs.iter().any(|a| {
                a.master == Some(sender)
                    && !a.acknowledged
                    && !a.unsummoning()
                    && FireContact::from_actor(&a.player, p.attacker, network)
                        .is_some_and(|v| v.permits(target))
            })
            || self.monsters.iter().any(|m| {
                m.identity() == p.attacker && m.fire_body(sender).is_some_and(|v| v.permits(target))
                    || m.objects.instances.iter().any(|o| {
                        o.peer_id == Some(p.attacker)
                            && FireContact::object(o, network, Some(m))
                                .is_some_and(|v| v.permits(target))
                    })
            });
        if !fire || target.oil_ignited() || !target.damage_box_enabled {
            return Some(false);
        }
        let oil = self
            .monsters
            .iter_mut()
            .flat_map(|m| &mut m.objects.instances)
            .chain(
                self.apcs
                    .iter_mut()
                    .flat_map(|a| &mut a.player.objects.instances),
            )
            .chain(&mut player.objects.instances)
            .chain(other.into_iter().flat_map(|a| &mut a.objects.instances))
            .find(|o| o.peer_id == Some(p.target) && o.is_explosive_oil())?;
        oil.explosive_oil_contact(true);
        Some(true)
    }
}
