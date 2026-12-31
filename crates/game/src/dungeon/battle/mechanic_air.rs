//! 67C3E0、682130 和 7CFC76。空投和工厂发出的 16h 仍直接归属神枪手，攻击则归机器本身。
use crate::global::animation::{
    CreateAnimation, GetAnimationFrameIndex, IsEnd, SetAnimationCurrentTimeByFrame,
    SetfRotateAngle,
};
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use super::*;
mod at_mechanic;
use at_mechanic::{Phase, Rush};
mod command;
mod apc;
mod sparrow;
mod drop;
mod hover;
mod missile;
use crate::{
    interval_timer::IntervalTimer,
    jobs::gunner::mechanic::air::Tempester,
    particle_scene::GraphicSource,
    passive_object::{AimCone, AimTarget, ObjectDefinition, Projectile, mechanic_air::Flight},
};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, SummonMonster, SummonPacket,
    passive_network,
};

pub(super) struct Machine {
    strike: Option<command::Strike>,
    body: Body,
    child: Option<[u16; 2]>,
}
enum Body {
    Tempester {
        order: Option<[i32; 2]>,
        rush: Rush,
        vertical: Option<crate::physics::MotionAxis>,
        skill: Tempester,
        gun: Projectile,
        explosion: Arc<ObjectDefinition>,
        timer: IntervalTimer,
        slot: usize,
        shots: i32,
        smoke: Arc<GraphicSource>,
        launcher:Box<missile::Launcher>,
    },
    Dropped {
        extra:drop::Extra,
        order:Option<mechanic::GroundOrder>,
        speed: [i32; 2],
        warning: Option<Arc<crate::passive_object::EffectClip>>,
        origin: [i32; 3],
        landed: Option<i32>,
        life: Option<i32>,
        explosion: Arc<ObjectDefinition>,
        data: [u8; 4],
    },
    Sparrow {
        factory: u32,
        range: [i32; 2],
        gun: Arc<Projectile>,
        damage: i32,
        speed:i32,
        explosion:Arc<ObjectDefinition>,
        data:[u8;4],
        patrol:sparrow::Patrol,
        angle: i32,
    },
}

/// 7CF7B0…7CF850 共用同序七档俯仰，女机体偏移取自 E62EE8、E62F04，角度取 E62F20。
const MUZZLE: [[i32; 3]; 7] = [
    [76, 83, 25],
    [79, 69, 0],
    [78, 54, -25],
    [70, 39, -35],
    [62, 23, -45],
    [52, 14, -55],
    [31, 9, -70],
];

/// 7CF749 在目标半高和自身 Z 加七十之间取俯仰，等距时保持较早的一档。
fn aim(pos: [i32; 3], target: Option<([i32; 3], i32)>) -> usize {
    let Some(([x, _, z], height)) = target else {
        return 3;
    };
    let angle = crate::global::math::ToDegree(crate::global::math::Atan2((z + height / 2 - pos[2] - 70) as f64, (x - pos[0]).abs() as f64)) as i32;
    MUZZLE
        .iter()
        .enumerate()
        .min_by_key(|(_, m)| (m[2] - angle).abs())
        .unwrap()
        .0
}

impl Flight {
    /// 67C56A 和 6821D9 每次只有一只，未设置跳跃模板、附加参数或继承等级。
    pub(super) fn packet(&self, source: [u16; 2], team: u16, id: [u16; 2]) -> SummonPacket {
        SummonPacket {
            channel: false,
            source,
            team,
            inherited: 0,
            monsters: vec![SummonMonster {
                index: self.index,
                level: self.level,
                identity: id,
                direction: self.right.into(),
                position: self.position.map(|x| x as i16),
                action: 0,
                data: vec![],
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        }
    }
}

impl Battle {
    /// 7CFC76 风暴在 16h 被接受后建立两套武器的时钟。72321D 的 16h 传 Z 为零，MOB 悬浮高度同时决定待机 Z 轴与地图通行。
    pub(super) fn install_tempester(
        &mut self,
        pvf: &Archive,
        id: [u16; 2],
        skill: Tempester,
    ) -> Result<()> {
        let m = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id)
            .context("missing Tempester")?;
        let gun = Projectile::load(pvf, 22224, "monster/gunner/robot/particle/tempestergun.ptl")?;
        let explosion = Arc::new(ObjectDefinition::load(pvf, 22226)?);
        let smoke = crate::global::particle::CreateParticleCreater(pvf, "monster/gunner/robot/particle/tempesterboom.ptl")?;
        // 9458E0 先写 16h 的坐标，94590F 仍调用 +620。500BEB…500C19 按 +214 与 +210 设置实际高度。
        if m.data.floating_height > 0 {
            let [x, y, _] = m.position();
            m.set_attack_position([x, y, m.data.floating_height]);
        }
        m.native.sounds.push("TEMPESTER_APPEAR");
        m.tempester_boost(m.created)?;
        m.air_machine = Some(Box::new(Machine {
            strike:None,
            body: Body::Tempester {
                order: None,
                rush: Rush::load(m, skill)?,
                vertical: None,
                skill,
                gun,
                explosion,
                smoke,
                launcher:Box::new(missile::Launcher::load(pvf,skill)?),
                // 7CFE09 和 7CFE29 都压零，机枪首发等待 S0，导弹首发立即触发。
                timer: IntervalTimer::new(skill.gun_timer[0], skill.gun_timer[1], false, false),
                slot: 3,
                shots: 0,
            },
            child: None,
        }));
        m.last.get_or_insert(m.created);
        m.enter_tempester_hover(None)
    }
    /// 7CC47B 与 7CEA10 从实际技能持有人读取，工厂的耐久不充当拦截机技能等级。
    pub(super) fn install_air_unit(
        &mut self,
        pvf: &Archive,
        p: &PlayerCharacter,
        id: [u16; 2],
        f: &Flight,
        now: i32,
    ) -> Result<()> {
        let m = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id)
            .context("missing air summon")?;
        Self::configure_air_unit(m,pvf,p,f,now)
    }

    /// 7CC47B 和 7CEA10 只从施术者读取技能，不借用控制席位玩家的数据。
    fn configure_air_unit(m:&mut Monster,pvf:&Archive,p:&PlayerCharacter,f:&Flight,now:i32)->Result<()> {
        let mut modify = p.skill_environment.modifier.clone();
        let skill = if f.index == 60025 { 83 } else { 59 };
        let s = GetSkill(&p.runtime.skills, skill).context("missing air skill")?;
        if let Some(sum) = m.summon.as_mut() {
            sum.launch = None;
        }
        let settings=&p.gunner_actions.mechanic_air.as_ref().context("missing air resources")?.settings;
        let body = if f.index == 60025 {
            let gun = settings.sparrow(pvf)?;
            m.native.sounds.push("SPARROW_CREATE");
            Body::Sparrow {
                factory: f.parent,
                range: f.range,
                gun,
                damage: GetAttackBonusRate(s, 3, Some(&mut modify)) - 100,
                speed: settings.exp_velocity,
                explosion: settings.explosion(pvf, 22257)?,
                data: {
                    let [a, b] = (GetIntData(s, 7, Some(&mut modify)) as u16).to_le_bytes();
                    let [c, d] =
                        ((GetAttackBonusRate(s, 4, Some(&mut modify)) - 100) as i16).to_le_bytes();
                    [a, b, c, d]
                },
                patrol: sparrow::Patrol::new(
                    settings,
                    f.position,
                    GetIntData(s, 5, Some(&mut modify)),
                    GetIntData(s, 6, Some(&mut modify)),
                    now,
                ),
                angle: settings.angle,
            }
        } else {
            let speed = [6, 7].map(|i| GetIntData(s, i, Some(&mut modify)));
            let fire = f.index == 60014;
            let life = fire.then(|| GetIntData(s, 4, Some(&mut modify)));
            let bonus = GetAttackBonusRate(s, if fire { 7 } else { 5 }, Some(&mut modify)) - 100;
            // 7CC1DC 在构造时写 100，7CC69C、7CC704 的恢复机器人没有改写大小。
            let scale = if matches!(f.index, 60016 | 60017) {
                100
            } else {
                GetLevelData(s, if fire { 8 } else { 6 }, s.level, Some(&mut modify))
            };
            let [a, b] = (scale as u16).to_le_bytes();
            let [c, d] = (bonus as i16).to_le_bytes();
            let explosion = settings.explosion(pvf,if fire {22222} else {22227})?;
            m.set_extra(1, now, &mut vec![])?;
            m.begin_air_drop_motion(speed, now)?;
            m.native_layer(2, 1, [0; 2], now)?;
            m.attached.push((settings.drop_red.start(now,0.)?,[0;2]));
            m.native.sounds.push("R_DROP");
            Body::Dropped {
                extra:drop::Extra::load(m,pvf,s,&mut modify)?,
                order:None,
                speed,
                warning: (f.index==60013).then(||settings.drop_warning.clone()),
                origin: f.position,
                landed: None,
                life,
                explosion,
                data: [a, b, c, d],
            }
        };
        m.air_machine = Some(Box::new(Machine { strike:None,body, child: None }));
        Ok(())
    }
    /// 场景对本轮 16h 一次分配一个身份，完成交付后再让投放器走 17h。
    pub(super) fn resolve_air_units(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        p: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if p.gunner_actions.mechanic_air.is_none() || !IsMyControlObject(&p.runtime) {
            return Ok(());
        }
        let Some(source) = p.runtime.network_identity else {
            return Ok(());
        };
        if source != [0x111, self.local_actor()] {
            return Ok(());
        }
        let mut pending = vec![];
        for o in &mut p.objects.instances {
            if !o.dead
                && let Some(f) = &mut o.mechanic_air
            {
                if f.factory() {
                    f.live(self.live_sparrows(source, o.id));
                }
                pending.append(&mut f.pending);
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        let team = self.roster.group(source[1]).context("missing air team")?;
        for f in pending {
            let [x, y, _] = f.position;
            if (0..map.columns() as i32 * 16).contains(&x)
                && (0..map.rows() as i32 * 12).contains(&y)
            {
                let ids = self.summon(pvf, map, p, f.packet(source, team, [u16::MAX; 2]), now)?;
                self.install_air_unit(pvf, p, ids[0], &f, now)?;
            }
            if let Some(o) = p.objects.instances.iter_mut().find(|o| o.id == f.parent) {
                o.finish_air_delivery()?;
            }
        }
        Ok(())
    }

    /// 16h 没有把 22223 或 22255 写为直接所有者，因此用实际施法者的实例和已交付槽位反查。
    pub(super) fn verify_air_unit(
        &self,
        p: &PlayerCharacter,
        packet: &SummonPacket,
        commit: bool,
    ) -> Option<Flight> {
        let source=p.runtime.network_identity?;
        self.verify_air_team(p,packet,self.roster.group(source[1])?,commit)
    }

    /// 角色本体使用队伍席位，APC 取 AIC 实例队伍，敌对 APC 的队伍可为一百。
    fn verify_air_team(&self,p:&PlayerCharacter,packet:&SummonPacket,team:u16,commit:bool)->Option<Flight>{
        let [row] = packet.monsters.as_slice() else {
            return None;
        };
        let source = p.runtime.network_identity?;
        let mut f = Flight {
            index: row.index,
            level: row.level,
            position: row.position.map(i32::from),
            right: row.direction == 1,
            parent: 0,
            range: [0; 2],
        };
        if &f.packet(source, team, row.identity) != packet {
            return None;
        }
        for o in &p.objects.instances {
            if !o.dead
                && let Some(field) = &o.mechanic_air
                && (!field.factory() || field.free(self.live_sparrows(source, o.id)))
                && let Some(range) = field.accept(f.index, f.position, f.level, f.right, commit)
            {
                f.parent = o.id;
                f.range = range;
                return Some(f);
            }
        }
        None
    }
}

impl Monster {
    /// 7CD50C、7CE4E7 与 7D1BA5 的 04 可独立于地面 ACT 改变高度。风暴冲刺以爆点减三十为目标。
    pub(super) fn air_motion_height(&self, z: f32) -> bool {
        self.air_machine.as_ref().is_some_and(|m| m.child.is_none() && match &m.body {
            Body::Dropped { .. } | Body::Sparrow { .. } => z >= 0.,
            Body::Tempester { rush, .. } => match rush.phase {
                Phase::Dash => z >= -30.,
                _ => (0.0..=self.data.floating_height as f32).contains(&z),
            },
        })
    }

    /// 7CD50C 的下落与 7CEB4D 的悬停不进入地面巡逻。终结物件独立播放期间也不再选招。
    pub(super) fn air_controls_motion(&self) -> bool {
        self.air_machine.as_ref().is_some_and(|m| {
            m.child.is_some()
                || m.strike.is_some()
                || (matches!(&m.body, Body::Dropped { .. })
                    && self.attack_motion.extra == Some(3)
                    && !IsEnd(&self.animation))
                || matches!(&m.body, Body::Tempester { rush, .. } if rush.phase != Phase::Active)
                || matches!(
                    m.body,
                    Body::Dropped { landed: None, .. } | Body::Dropped{order:Some(_),..} | Body::Dropped{extra:drop::Extra::Heal{..},..} | Body::Sparrow { .. }
                )
        })
    }
    /// 7D0DB0、7CF2EA 的射击使用 PTL 副本。ATK 贯穿仍由物件本身与目标抗性计算。
    fn fire_air(
        &mut self,
        p: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
        gun: &Projectile,
        position: [i32; 3],
        angle: [i32; 2],
        damage: i32,
    ) -> Result<()> {
        if !party.controller {
            return Ok(());
        }
        let mut doc = gun.parameters().clone();
        doc.rotation[0] = angle[0];
        doc.rotation[1] = angle[1];
        let projectile = gun.with_parameters(doc);
        let handle =
            self.native_moving(p, party, now, &projectile, position, self.right, damage)?;
        let shot = self
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == handle)
            .context("missing air bullet")?;
        shot.install_air_bullet(damage, self.info.monster_index == 60041, now)
    }
    /// 7D1A25 仅在机枪主体第二帧推进。7D172C、7CDD50 在控制席创建独立爆炸。
    pub(super) fn advance_air_unit(
        &mut self,
        p: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map:&CNRDMap,
        apcs:&mut [Apc],
        now: i32,
        dt:i32,
    ) -> Result<()> {
        self.advance_tempester_hover(dt)?;
        // 7CF6F0 只记录目标。7D1C03 以当前机体控制者为准，换主后也不依赖施术角色是否本机。
        if party.controller {
            self.dispatch_tempester_order(now)?;
        }
        let Some(mut machine) = self.air_machine.take() else {
            return Ok(());
        };
        let age = now.wrapping_sub(self.created);
        if let Some(child) = machine.child {
            if party.controller {
                self.finish_robot_explosion(party, now, Some(child))?;
            }
            self.air_machine = Some(machine);
            return Ok(());
        }
        let target = self.control.target.and_then(|key| {
            if let Some(m) = party
                .before
                .iter()
                .chain(party.after)
                .find(|m| m.hp > 0 && crate::action::Key::Monster(m.identity()) == key)
            {
                return Some((m.position(), m.hit_height()));
            }
            std::iter::once(&*p)
                .chain(party.others.iter().copied())
                .chain(apcs.iter().filter(|a|!a.acknowledged && !a.unsummoning()).map(|a|&a.player))
                .find(|a| {
                    a.runtime
                        .network_identity
                        .map(crate::action::Key::Character)
                        == Some(key)
                        && !a.runtime.hp.dead
                })
                .map(|a| (a.runtime.position(), a.runtime.height))
        });
        let [x, y, z] = self.position();
        match &mut machine.body {
            Body::Tempester {
                skill,
                gun,
                explosion,
                timer,
                slot,
                shots,
                smoke,
                launcher,
                rush,
                ..
            } => {
                launcher.salvo.update(self, now, age, skill.lifetime, rush.phase);
                // 7D16AF…7D173E 仅待机时检查寿命。7D1AF9…7D1B24 由控制席计满 500 ms 后请求 18。
                if rush.phase == Phase::Active && party.controller && self.state == State::Waiting && age >= skill.lifetime {
                    self.tempester_warning(now)?;
                    rush.phase = Phase::Warning(now);
                    self.state_changed = true;
                }
                if let Phase::Warning(start) = rush.phase {
                    if !party.controller || now.wrapping_sub(start) < 500 {
                        self.air_machine = Some(machine);
                        return Ok(());
                    }
                    let to = target.map_or([x,y,0], |([tx,ty,tz],h)| [tx,ty,tz+h/2-30]);
                    machine.strike = Some(command::Strike::tempester([x,y,z], to, now, skill.distance)?);
                    rush.phase = Phase::Dash;
                    self.tempester_rush(now)?;
                    self.state_changed = true;
                }
                if rush.phase == Phase::Dash {
                    self.tempester_rush_frame(now)?;
                    if machine.strike.is_none() {
                        self.air_machine = Some(machine);
                        return Ok(());
                    }
                } else {
                    self.tempester_boost(now)?;
                }
                if let Some(strike)=&machine.strike {
                    if !strike.advance(self,now) || !party.controller {
                        self.air_machine=Some(machine);
                        return Ok(());
                    }
                    let [x,y,z]=self.position();
                    let pos = [x, y, z + 30];
                    self.publish_robot_impact_motion(party,now);
                    let (_, id) = self.bind_stationary(
                        p,
                        party.summons,
                        party.seat,
                        now,
                        explosion.clone(),
                        pos,
                        self.right.into(),
                        skill.self_destruct,
                    )?;
                    if !party.others.is_empty() {
                        party.summons.created.push(
                            StationaryObjectPacket {
                                owner: Some(self.identity()),
                                identity: id,
                                index: 22226,
                                position: pos.map(|n| n as i16),
                                direction: self.right.into(),
                                parameter: skill.self_destruct,
                                data: [],
                            }
                            .message(),
                        );
                    }
                    self.native.sounds.push("BOMB_04");
                    p.particles
                        .emit_at_position(smoke, [x, y, z], self.right, now);
                    machine.child = Some(id);
                } else if matches!(self.state,State::Attack(i) if self.data.skills[i].index==0) {
                    if GetAnimationFrameIndex(&self.animation) == Some(1) && timer.isOnEvent(now) {
                        // 7D0DD6 在射击前只让控制席重算角度，1Ah 先于 22224 通知对端，观察端不自行改档。
                        if party.controller {
                            *slot = aim([x, y, z], target);
                            self.tempester_angle(*slot)?;
                            if !party.others.is_empty() {
                                party.summons.created.push(dnf_protocol::peer::SkillEffectPacket {
                                    identity: self.identity(), skill: *slot as u8, data: [],
                                }.message());
                            }
                        }
                        let [dx, dz, pitch] = skill.muzzle()[*slot];
                        let origin = [x + if self.right { dx } else { -dx }, y, z + dz];
                        self.native.sounds.push("TEMPESTER_GATLING");
                        // 7D0EB1…7D0F9D 的炮口与音效先于 4A8E70，两端各按动作时钟播放一次。
                        let mut effect = launcher.flash.CreateDrawOnlyObject(now, origin, self.right)?;
                        SetfRotateAngle(
                            &mut effect.animation,
                            pitch as f32 * f32::from_bits(0x3c8e_e7a7),
                        );
                        self.objects.effects.push(effect);
                        if party.controller {
                            let candidates = party
                                .before
                                .iter()
                                .chain(party.after)
                                .filter(|m| m.team() != self.team() && m.object_candidate().is_some())
                                .map(|m| {
                                    AimTarget::bounds(m.position(), m.data.width, m.hit_height())
                                })
                                .chain(
                                    std::iter::once(&*p)
                                        .chain(party.others.iter().copied())
                                        .chain(apcs.iter().filter(|a|!a.acknowledged && !a.unsummoning()).map(|a|&a.player))
                                        .filter(|a| {
                                            a.runtime.network_identity != self.source()
                                                && a.runtime
                                                    .network_identity
                                                    .map(crate::action::Key::Character)
                                                    == self.control.target
                                        })
                                        .filter_map(|a| AimTarget::character(&a.runtime)),
                                )
                                .collect::<Vec<_>>();
                            let extent = gun.parameters().axes[0].first[0]
                                * gun.lifetime().context("missing Tempester PTL lifetime")?
                                / 1000;
                            let (_, [yaw, delta]) = crate::global::projectile::FindShootingTarget(
                                &candidates,
                                &AimCone {
                                    origin,
                                    right: self.right,
                                    base: [0, pitch],
                                    limits: skill.spread,
                                    range: extent,
                                    size: [30; 3],
                                },
                            );
                            self.fire_air(
                                p,
                                party,
                                now,
                                gun,
                                origin,
                                [yaw, pitch + delta],
                                skill.gun,
                            )?;
                        }
                        if timer.count() == timer.getEventMaxCount() {
                            SetAnimationCurrentTimeByFrame(&mut self.animation, 2, now)?;
                        }
                    }
                } else if matches!(self.state,State::Attack(i) if self.data.skills[i].index==1) {
                    launcher.launch(self,p,party,now,*skill,target)?;
                } else {
                    launcher.timer.reset();
                    launcher.received=0;
                    timer.reset();
                    *shots = 0;
                }
            }
            Body::Dropped {
                extra,
                order,
                speed,
                warning,
                origin,
                landed,
                life,
                explosion,
                data,
            } => {
                if landed.is_none() {
                    // 7CDCDC...7CDD33 只计算一次预测落点。6CC211 强制 Z 为零。
                    if let Some(clip)=warning.take() {
                        anyhow::ensure!(speed[1]!=0,"zero vertical drop velocity");
                        let dx=-(origin[2]*speed[0]/speed[1]);
                        let x=origin[0]+if self.right{dx}else{-dx};
                        clip.emit(&mut p.particles,[x,origin[1],0],true,None,now)?;
                    }
                    if self.advance_air_drop_motion(map,dt)? {
                        *landed = Some(now);
                        if self.info.monster_index != 60013 {
                            self.set_extra(3, now, &mut vec![])?;
                            // 7CD46E、7CD576...7CD5B4，特殊型落地时先震地，攻击仍由之后的独立物件处理。
                            let [x,y,z]=self.position();
                            party.summons.rx78.as_ref().context("missing landing source")?
                                .landing_quake(&mut p.particles,[x+if self.right{60}else{-60},y,z],now)?;
                            self.native.sounds.push("R_BOMB");
                        }
                    }
                }
                if landed.is_some() && order.is_none() {
                    if self.attack_motion.extra==Some(3) {
                        if !IsEnd(&self.animation) {
                            self.air_machine=Some(machine);
                            return Ok(());
                        }
                        // 7CD2DB 记录的是离开落地状态十八时的本体时钟。
                        *landed = Some(now);
                        self.attack_motion.extra = None;
                        self.animation =
                            CreateAnimation(self.data.motion(State::Waiting).clip.clone(), now)?;
                        self.refresh_instance_clip();
                    }
                    if extra.recover(self,p,party,apcs,map,now,dt)? {
                        self.air_machine=Some(machine);
                        return Ok(());
                    }
                    if matches!(self.state, State::Attack(_)) && party.controller {
                        self.advance_robot_jump(map, now, dt)?;
                        if IsEnd(&self.animation)
                            && matches!(extra,drop::Extra::Heading{remaining,..} if *remaining > 0)
                        {
                            self.switch(State::Waiting, now)?;
                        }
                    }
                }
                let commanded=if let Some(command)=*order {
                    command.arrived(self,map,now,dt,party.controller)?
                }else{false};
                if party.controller && (commanded || landed.is_some() && (self.info.monster_index == 60013
                        || life.is_some_and(|t|t>0 && landed.is_some_and(|start|now.wrapping_sub(start)>=t))
                        || matches!(self.state, State::Attack(_)) && IsEnd(&self.animation)))
                {
                    let pos = self.robot_explosion_position(matches!(self.state, State::Attack(_)));
                    self.publish_robot_impact_motion(party,now);
                    machine.child = Some(self.publish_robot_explosion(
                        p,
                        party,
                        now,
                        explosion.clone(),
                        pos,
                        0,
                        *data,
                    )?);
                    self.drop_effect(party.summons,&mut p.particles,pos,now)?;
                }
            }
            Body::Sparrow {
                factory,
                range,
                gun,
                damage,
                patrol,
                speed,
                angle,
                data,
                explosion,
                ..
            } => {
                if let Some(strike)=&machine.strike {
                    if strike.advance(self,now) && party.controller{
                        self.publish_robot_impact_motion(party,now);
                        machine.child=Some(self.publish_robot_explosion(p,party,now,explosion.clone(),self.position(),0,*data)?);
                    }
                    self.air_machine=Some(machine);
                    return Ok(());
                }
                let owner = std::iter::once(&*p)
                    .chain(party.others.iter().copied())
                    .chain(apcs.iter().filter(|a|!a.acknowledged && !a.unsummoning()).map(|a|&a.player))
                    .find(|actor| actor.runtime.network_identity == self.source());
                let source =
                    owner.and_then(|actor| {
                        actor.objects.instances.iter().find(|obj| {
                            obj.id == *factory && !obj.dead && obj.mechanic_air.is_some()
                        })
                    });
                if let Some((position,finish))=source.map(|o|(o.position(),o.mechanic_air.as_ref().is_some_and(|f|f.dispatching()))) {
                    if finish && party.controller {
                        machine.strike=Some(patrol.finish(self,p,party,apcs,position,range[1],*speed,now)?);
                        self.state_changed=true;
                    } else if !finish {
                        patrol.advance(self,p,party,apcs,position,*range,gun,*angle,*damage,now)?;
                    }
                } else if party.controller {
                    self.exit_summon(now)?;
                }
            }
        }
        self.air_machine = Some(machine);
        Ok(())
    }
}

impl Monster {
    /// 本体在子爆炸的 17h 前保留为网络来源，绘制和碰撞均停止。
    pub(super) fn air_detonated(&self) -> bool {
        self.air_machine.as_ref().is_some_and(|m| m.child.is_some())
    }
}
impl Battle {
    /// 682493 同一角色的两个不同工厂不能混用拦截机存活数。
    fn live_sparrows(&self, owner: [u16; 2], parent: u32) -> i32 {
        Self::count_sparrows(&self.monsters,owner,parent)
    }
    /// 682493 统计时只读场内机器，允许实际工厂在一次补员前更新存活数。
    fn count_sparrows(monsters:&[Monster],owner:[u16;2],parent:u32)->i32 {
        monsters
            .iter()
            .filter(|m| {
                m.info.monster_index == 60025
                    && m.hp > 0
                    && !m.acknowledged
                    && m.source() == Some(owner)
                    && !m.air_detonated()
                    && m.air_machine.as_ref().is_some_and(
                        |a| matches!(a.body,Body::Sparrow{factory,..} if factory==parent),
                    )
            })
            .count() as i32
    }
    /// 944F0D 的运动物件走怪物自身的发送席。核对完整 PTL，观察端不再计算扇区和生成第二颗子弹。
    pub fn receive_air_gun(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if !matches!(p.index, 22224 | 22256)
            || sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.hp > 0
                && !m.air_detonated()
        }) else {
            return Ok(false);
        };
        let [yaw, pitch, _] = p.motion.rotation.map(i32::from);
        // 944F0D → 93CDB0 的三轴是枪口位置。由 1Ah 和 7D0DE7 的枪口表核对角度及机身高度，
        // 绕飞中两席的 04 及插值可能不同，不用本地机体平面坐标重算控制席的 PTL 原点。
        let pz = p.motion.position[2];
        let right = p.motion.right;
        let Some(machine) = m.air_machine.as_deref() else {
            return Ok(false);
        };
        let gun = match &machine.body {
            Body::Tempester {
                skill, gun, shots, slot, ..
            } if p.index == 22224
                && p.parameter == skill.gun
                && *shots < skill.gun_timer[1]
                && m.right == right
                && yaw.abs() <= skill.spread[0]
                && {
                    let [_, dz, base] = skill.muzzle()[*slot];
                    pz.checked_sub(dz).is_some_and(|z| m.air_motion_height(z as f32))
                        && (pitch - base).abs() <= skill.spread[1]
                } =>
            {
                gun
            }
            Body::Sparrow {
                gun, damage, angle, ..
            } if p.index == 22256
                && p.parameter == *damage
                && pitch == *angle
                && {
                    let heading = if right { yaw } else { 180 - yaw };
                    let ([_, _, dz], _) = sparrow::muzzle([0; 3], heading, right);
                    (0..360).contains(&heading)
                        && sparrow::sector(heading).0 == right
                        && pz.checked_sub(dz).is_some_and(|z| m.air_motion_height(z as f32))
                } =>
            {
                gun
            }
            _ => return Ok(false),
        };
        let mut doc = gun.parameters().clone();
        doc.rotation[0] = yaw;
        doc.rotation[1] = pitch;
        let shot = gun.with_parameters(doc);
        if shot.movement(p.motion.position, right, shot.initial_yaw()?)? != p.motion {
            return Ok(false);
        }
        let attack = m.attack_values();
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = shot
            .fire_at_level(
                &mut m.objects,
                now,
                p.motion.position,
                right,
                shot.lifetime().unwrap_or(-1),
                [yaw, pitch],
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
            .context("missing peer air projectile")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        o.install_air_bullet(p.parameter, m.info.monster_index == 60041, now)?;
        if let Body::Tempester { shots, .. } = &mut m.air_machine.as_mut().unwrap().body {
            *shots += 1;
        }
        // 15h 仅装入实际弹体，施放声由两端各自的机体动作负责。
        Ok(true)
    }

    /// 7CD21F、7CFF8B 两个静止自爆入口的追加区长度不同，检查当前角色机器的实际攻击快照。
    pub fn receive_air_explosion<const N: usize>(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<N>,
        particles: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<bool> {
        if !self.accepts_stationary(sender, p) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.hp > 0
                && !m.air_detonated()
        }) else {
            return Ok(false);
        };
        let Some(machine) = m.air_machine.as_deref() else {
            return Ok(false);
        };
        let pos = p.position.map(i32::from);
        if p.direction != m.right.into() {
            return Ok(false);
        }
        let (def, smoke) = match &machine.body {
            Body::Tempester {
                skill,
                explosion,
                smoke,
                ..
            } if N == 0
                && p.index == 22226
                && p.parameter == skill.self_destruct
                && pos == m.robot_explosion_position(false) =>
            {
                (explosion.clone(), Some(smoke.clone()))
            }
            Body::Sparrow {data,explosion,..} if p.index==22257 && p.parameter==0 && p.data.as_slice()==data
                && machine.strike.is_some() && pos==m.position()=>(explosion.clone(),None),
            Body::Dropped {
                data, explosion, ..
            } if p.data.as_slice() == data
                && u32::from(p.index) == explosion.index
                && p.parameter == 0
                && pos == m.robot_explosion_position(matches!(m.state, State::Attack(_))) =>
            {
                (explosion.clone(), None)
            }
            _ => return Ok(false),
        };
        m.install_stationary(p, def, now)?;
        if let Some(smoke) = smoke {
            m.native.sounds.push("BOMB_04");
            particles.emit_at_position(&smoke, m.position(), m.right, now);
        } else {
            m.objects
                .instances
                .last_mut()
                .unwrap()
                .apply_creation_data(&p.data)?;
            if matches!(p.index,22222|22227) {
                m.drop_effect(&self.summons,particles,pos,now)?;
            }
        }
        m.air_machine.as_mut().unwrap().child = Some(p.identity);
        Ok(true)
    }
}
