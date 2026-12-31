//! CNBraze、火球命中附加和 CNAdor 命令。按活动对象完整身份保存倒计时。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::motion::IsMovablePosCollisionObject;
use super::*;
use crate::action::{Candidate, Key, Kind};
use crate::passive_object::{EffectClip, GraphicObject, GraphicReference};
use dnf_protocol::peer::{
    MonsterMessagePacket, ParticleMovement, PassiveObjectPacket, passive_network,
};

pub(super) struct Parameters {
    meteor: Meteor,
    fireball: Projectile,
    casting: EffectClip,
    layers: [Motion; 4],
    limit: i32,
}

pub(super) struct Meteor {
    star: Arc<crate::passive_object::ObjectDefinition>,
    path: Arc<dnf_pvf::particle::ParticleDocument>,
    warning: crate::passive_object::MonsterWarning,
    level: i32,
}

impl Meteor {
    /// 83BCDE、87256E 取同一个全局 +1C 的路径。目标坐标与飞行偏移分别交给 4FAA40。
    pub(super) fn load(pvf:&Archive,index:u32,level:i32)->Result<Self> {
        Ok(Self {
            star: Arc::new(crate::passive_object::ObjectDefinition::load(pvf,index)?),
            path: crate::passive_object::moving::load_motion(
                pvf,
                "passiveobject/common/particle/shootingstarpath.ptl",
            )?,
            warning: crate::passive_object::MonsterWarning::load(
                pvf,
                &[-500, 0, 100, 2].map(crate::action::Number::Fixed),
            )?,
            level,
        })
    }
}

#[derive(Default)]
pub(super) struct Instance {
    armed: bool,
    frame: usize,
    previous: Vec<[u16; 2]>,
}

#[derive(Default)]
pub(super) struct Counters {
    active: Vec<(Key, i32)>,
    text: Vec<([u16; 2], i32)>,
}

impl Counters {
    /// 6C34E0 只在没有本目标的同类附加时创建，后续来源不能续时或偷换目标。
    pub(super) fn attach(&mut self, target: Key, now: i32) {
        if !self.active.iter().any(|(key, _)| *key == target) {
            self.active.push((target, now));
        }
    }
}

/// 6C31C0 保留原整数取整；最后一秒和到期当帧均显示零。
fn remaining(elapsed: i32) -> i32 {
    5000i32.wrapping_sub(elapsed).max(1) / 1000
}

impl Battle {
    /// 每帧同一对象最后一次 539A70 请求交给现有发言气泡，不在战斗层伪造伤害。
    pub fn take_counter_balloons(&mut self) -> Vec<([u16; 2], i32)> {
        std::mem::take(&mut self.fireball_counters.text)
    }

    /// 6C31C0 的有效位属于附加。各端按世界怪物顺序发 1D，本机回送复用相同的控制权检查。
    pub(super) fn advance_fireball_counters(
        &mut self,
        player: &PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let counters = &mut self.fireball_counters;
        counters.text.clear();
        if counters.active.is_empty() {
            return Ok(());
        }
        let mut expired = Vec::new();
        counters.active.retain(|&(key, started)| {
            let (Key::Character(id) | Key::Monster(id)) = key else {
                return false;
            };
            if !self.target_registry.contains(key) {
                return false;
            }
            let elapsed = now.wrapping_sub(started);
            counters.text.push((id, remaining(elapsed)));
            if elapsed < 5000 {
                return true;
            }
            expired.push(id);
            false
        });
        if expired.is_empty() {
            return Ok(());
        }
        let sender = self.local_actor();
        let members = self
            .monsters
            .iter()
            .filter(|m| !m.acknowledged && m.data.ador.is_some())
            .map(Monster::identity)
            .collect::<Vec<_>>();
        for target in expired {
            for &object in &members {
                let packet = MonsterMessagePacket {
                    object,
                    controller: sender,
                    command: 0xe,
                    arguments: object.into_iter().chain(target).map(i32::from).collect(),
                };
                if self.roster.members.iter().flatten().count() > 1 {
                    self.summons.created.push(packet.message()?);
                }
                self.apply_ador_message(sender, &packet, player, now)?;
            }
        }
        Ok(())
    }

    /// 15h 保留发射当时的纵向差值。接收时角色可能已移动，核对 PTL 的所有字段而不重新选敌。
    pub fn receive_braze_fireball(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 30502 {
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
        let Some(parameters) = &m.data.braze else {
            return Ok(Some(false));
        };
        let shot = parameters.shot(p.parameter);
        let yaw = shot.initial_yaw()?;
        if shot.movement(p.motion.position, p.motion.right, yaw)? != p.motion {
            return Ok(Some(false));
        }
        let attack = m.attack_values();
        m.objects
            .install_native_scene(p.owner, m.objects.snapshot());
        let previous = std::mem::replace(&mut m.objects.remote, true);
        let result = shot
            .fire_at_level(
                &mut m.objects,
                now,
                p.motion.position,
                p.motion.right,
                shot.lifetime().unwrap_or(-1),
                [yaw.into(), shot.pitch()],
                p.parameter,
            )
            .map(|o| {
                o.receive_projectile(p.identity);
                o.inherit_monster(&attack);
                o.set_monster_creator(p.owner);
            });
        m.objects.remote = previous;
        result?;
        Ok(Some(true))
    }
}

impl Parameters {
    /// 8718F0 的四个附层、8722A0 的独立施法图形及 872060 的原 PTL 均在怪物模板初始化时装载。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Option<Arc<Self>>> {
        if cosmofiend::Kind::from_index(id) != Some(cosmofiend::Kind::CNBraze) {
            return Ok(None);
        }
        let layers = (0..4)
            .map(|i| motion("[etc motion]", i)?.context("missing CNBraze motion"))
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .ok()
            .unwrap();
        Ok(Some(Arc::new(Self {
            layers,
            limit: mob.field("[int data]")?.integer(1)?,
            meteor: Meteor::load(pvf,30500,1)?,
            fireball: Projectile::load(pvf, 30502, "monster/cosmofiend/particle/fireball.ptl")?,
            casting: EffectClip::load(
                pvf,
                "monster/cosmofiend/animation_braze/ef_fireballcasting.ani",
            )?,
        })))
    }

    /// 87224E 写入 +0E 和 +1A/+1E，只改变本次 Y 轴，不污染下次创建。
    fn shot(&self, delta: i32) -> Projectile {
        let mut doc = self.fireball.parameters().clone();
        doc.axes[1].kind = "[straight line]".into();
        crate::global::particle::SetSpeedToMoveParticle(&mut doc, 1, delta.wrapping_mul(3));
        self.fireball.with_parameters(doc)
    }
}

/// 872060 先按世界登记顺序找严格前方未使用的敌人，已选目标仅更新回退纵差。
pub(super) fn fireball_delta(
    scene: &[Candidate],
    previous: &mut Vec<[u16; 2]>,
    team: i32,
    [x, y, _]: [i32; 3],
    right: bool,
) -> i32 {
    let mut delta = 0;
    for c in scene {
        if matches!(c.kind, Kind::Passive(_)) || c.team == Some(team) {
            continue;
        }
        let Some(id) = c.network else { continue };
        if previous.contains(&id) {
            delta = c.position[1].wrapping_sub(y);
            continue;
        }
        if if right {
            c.position[0] > x
        } else {
            c.position[0] < x
        } {
            previous.push(id);
            return c.position[1].wrapping_sub(y);
        }
    }
    delta
}

impl Monster {
    /// 8718F0 按槽重置施法标志，原 +104 的层号由共享附层列表排序。
    pub(super) fn enter_braze(&mut self, now: i32) -> Result<()> {
        let Some(p) = &self.data.braze else {
            return Ok(());
        };
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        self.braze.armed = matches!(slot, 2..=4);
        let layers: &[(usize, i32)] = match slot {
            2 => &[(0, 100)],
            3 => {
                self.braze.frame = 0;
                self.braze.previous.clear();
                &[]
            }
            4 => &[(1, 100), (2, -1), (3, 200)],
            _ => &[],
        };
        for &(index, layer) in layers {
            Self::attach_layer(&mut self.attached, &p.layers[index], layer, [0; 2], now)?;
        }
        Ok(())
    }

    /// 870170 按全世界 30503 的个数限制陨石，包含其他来源的生成器。
    pub(super) fn braze_attack_enabled(&self, slot: usize) -> bool {
        if slot != 2 {
            return true;
        }
        self.data.braze.as_ref().is_none_or(|p| {
            (self
                .vapor
                .scene
                .iter()
                .filter(|c| matches!(c.kind, Kind::Passive(30503)))
                .count() as i32)
                < p.limit
        })
    }

    /// 8723C0 只消费当前帧，重复更新或跨过中间帧均不补发。咆哮由各端播放。
    pub(super) fn advance_braze(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let Some(p) = self.data.braze.clone() else {
            return Ok(());
        };
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let Some(frame) = GetAnimationFrameIndex(&self.animation) else {
            return Ok(());
        };
        if !self.braze.armed {
            return Ok(());
        }
        let pos = self.position();
        let [x, y, z] = pos;
        match self.data.skills[i].index {
            2 if party.controller && frame > 1 => {
                self.braze.armed = false;
                let foot = self.footprint();
                let fallback = CNRDMap::find_position_step([x, y], 300, 3, |a, b| {
                    IsMovablePosCollisionObject(
                        map,
                        &crate::world::CollisionFootprint {
                            position: [a, b, 0],
                            ..foot
                        },
                        self.data.floating_height,
                        &[],
                    )
                });
                let Some(goal) = self
                    .control
                    .target
                    .and_then(|k| self.vapor.scene.iter().find(|c| c.key == k))
                    .map(|c| [c.position[0], c.position[1]])
                    .or(fallback)
                else {
                    return Ok(());
                };
                let id = [
                    passive_network(party.seat),
                    summon::allocate(player, &Default::default())?,
                ];
                let packet = self
                    .install_meteor_warning(id, goal, goal[0] <= x, self.right, now, None)?
                    .context("missing meteor marker")?;
                self.objects.published.insert(id);
                party.summons.shots.insert(id);
                player.objects.summon_ids.insert(id[1]);
                if !party.others.is_empty() {
                    party.summons.created.push(packet);
                }
            }
            3 if party.controller && frame > 1 && self.braze.frame != frame => {
                let owner = self.identity();
                let sign = if self.right { 1 } else { -1 };
                let effect = p.casting.referenced(
                    now,
                    [x + sign * 50, y, z],
                    self.right,
                    Some(GraphicReference {
                        object: GraphicObject::Network(owner),
                        before: false,
                    }),
                )?;
                self.objects.effects.push(effect);
                let team = self.team().into();
                let delta = fireball_delta(
                    &self.vapor.scene,
                    &mut self.braze.previous,
                    team,
                    pos,
                    self.right,
                );
                self.objects
                    .install_native_scene(owner, self.objects.snapshot());
                self.native_moving(
                    player,
                    party,
                    now,
                    &p.shot(delta),
                    [x + sign * 60, y, z + 110],
                    self.right,
                    delta,
                )?;
                self.braze.frame = frame;
                self.braze.armed = frame <= 5;
            }
            4 if frame > 3 => {
                self.native.sounds.push("ROF_OUT");
                self.objects.outputs.push((
                    0,
                    pos,
                    self.right,
                    crate::action::Command::Shake([5, 1000]),
                ));
                self.braze.armed = false;
            }
            _ => {}
        }
        Ok(())
    }
}

impl Monster {
    /// 87256E 和 46DCDD 取同一个全局 +1C 的 ShootingStarPath，内层飞行方向与外层朝向分开。
    pub(super) fn install_meteor_warning(
        &mut self,
        id: [u16; 2],
        target: [i32; 2],
        right: bool,
        source_right: bool,
        now: i32,
        received: Option<&dnf_protocol::nudp::PeerMessage>,
    ) -> Result<Option<dnf_protocol::nudp::PeerMessage>> {
        let p = self
            .data
            .braze
            .as_ref()
            .map(|b| &b.meteor)
            .or_else(||self.data.summon_skill.as_ref()?.meteor.as_deref())
            .context("missing shooting star parameters")?;
        let mut me = self.instance_candidate();
        me.right = source_right;
        let pos = [target[0] + if right { -500 } else { 500 }, target[1], 400];
        let c = crate::action::Create {
            parent: me.network,
            controller: Some(id),
            master: Some(me.key),
            target_team: false,
            index: p.star.index,
            level: p.level,
            position: pos,
            coordinates: None,
            particle: String::new(),
            base_position: false,
            warning: Some(p.warning.params),
            warning_parameters: None,
            creator_right: source_right,
            no_effect: false,
            choices: Vec::new(),
            object_z: false,
            map_position: true,
            my_direction: false,
            direction: Some(right.into()),
        };
        self.objects
            .install_native_scene(self.identity(), self.objects.snapshot());
        p.warning.install(
            &mut self.objects,
            me,
            id,
            p.star.clone(),
            Some(p.path.clone()),
            c,
            now,
            received,
        )
    }

    /// 15h 的预警附加区含完整 PTL，使用收到的落点重建并逐字节比对，不从当前 AI 目标反推。
    pub(super) fn receive_meteor_warning(
        &mut self,
        id: [u16; 2],
        message: &dnf_protocol::nudp::PeerMessage,
        now: i32,
    ) -> Result<bool> {
        use dnf_protocol::peer::{StationaryObjectPacket, WarningData};
        let Ok(p) = StationaryObjectPacket::<127>::decode_body(&message.body) else {
            return Ok(false);
        };
        let Ok(data) = WarningData::header(&p.data) else {
            return Ok(false);
        };
        let limit = self.luis_departure_limit();
        if self.acknowledged
            || !p.direction.horizontal()
            || match limit {
                Some(n) => self.native.departure_markers >= n || data.index!=30362
                    || p.direction!=self.right.into()
                    || data.direction!=u8::from(self.position()[0]<i32::from(p.position[0])),
                None => data.index!=30500 || self.data.braze.is_none(),
            }
            || data.direction > 1
        {
            return Ok(false);
        }
        let [x, y, _] = p.position;
        let accepted=self
            .install_meteor_warning(
                id,
                [x.into(), y.into()],
                data.direction == 1,
                p.direction.initial_right(),
                now,
                Some(message),
            )?
            .is_some();
        if accepted && limit.is_some() {self.native.departure_markers+=1;}
        Ok(accepted)
    }
}

impl Monster {
    /// 86FFB0 在公共 507FA0 前处理非 STUCK 接触，只有第四槽对活动受体挂接反击。
    pub(super) fn braze_contact(
        &mut self,
        target: &mut crate::action::appendage::Appendages,
        stuck: bool,
        now: i32,
    ) {
        if self.data.braze.is_none() || stuck {
            return;
        }
        self.native.sounds.push("BLAZE_HIT");
        if matches!(self.state,State::Attack(i) if self.data.skills[i].index==4) {
            target.revenge.attach(now);
        }
    }
}

impl Battle {
    /// 15h 只能消耗同一席刚刚受理的角色或其 APC 对原目标的成功命中。
    pub fn accept_revenge(
        &mut self,
        sender: u16,
        player: &mut PlayerCharacter,
        p: &dnf_protocol::peer::StatusObjectPacket,
    ) -> bool {
        if p.identity[1] == u16::MAX || self.has_object(p.identity) || sender == self.local_actor()
        {
            return false;
        }
        if p.owner == Some([0x111, sender]) && player.runtime.network_identity == p.owner {
            return player.runtime.appendages.revenge.accept(p);
        }
        self.apcs
            .iter_mut()
            .find(|a| Some(a.identity()) == p.owner && a.master == Some(sender) && !a.acknowledged)
            .is_some_and(|a| a.player.runtime.appendages.revenge.accept(p))
    }
}
