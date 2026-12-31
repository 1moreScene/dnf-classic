//! CNRobotRX78 7BAAA0，怪物来源的 60002 沿用 7CC150 初值，碰撞和伤害由 22214 独立处理。
use crate::global::animation::{GetFrameStartTime, IsEnd};
use crate::global::motion::{SetVelocity, SetZVelocity};
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{
    jobs::gunner::{ordnance::Robot,mechanic::{is_robot,robots::Model}},
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::{EffectClip, ObjectDefinition},
    physics::BASE_GRAVITY,
};
use dnf_protocol::peer::{ObjectMessage, StationaryObjectPacket, SummonMonster, SummonPacket};

const EXPLOSION: u16 = 22214;
const CREATION: [u8; 4] = [100, 0, 0, 0];

pub(super) struct Parameters {
    explosion: Arc<ObjectDefinition>,
    quake: EffectClip,
    debris: Arc<GraphicSource>,
    viper: Option<super::mechanic::Viper>,
}

impl Parameters {
    /// 7CD001、7CD09A 与 7CD158 分别指定两种演出和唯一的伤害物件，四只召唤物共用资源。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        Self::for_model(pvf,60002)
    }

    /// 7CD515 到 7CD59F 独立落地动画保持构造方向，坐标由当前落地点给出。
    pub(super) fn landing_quake(&self,particles:&mut ParticleScene,pos:[i32;3],now:i32)->Result<()> {
        self.quake.emit(particles,pos,true,None,now)
    }

    /// 7CD001 和 7CD09A 的震地与粒子共用爆炸坐标，只有震地把 Y 加一。
    pub(super) fn emit_explosion(&self,particles:&mut ParticleScene,pos:[i32;3],right:bool,now:i32)->Result<()> {
        if let Some(v)=&self.viper { particles.emit_at_position(&v.debris,pos,right,now); }
        let [x, y, z] = pos;
        self.quake.emit(particles,[x,y+1,z],right,None,now)?;
        // 7CD0EC 的 +28 覆盖发射原点。93BE5B 对默认方向 4 取机器人的 +CC。
        particles.emit_at_position(&self.debris,pos,right,now);
        Ok(())
    }

    /// 7CB70C、7CA16F、7CA239 按实际模板解析碎片和爆炸，视觉粒子不能参与命中。
    pub(super) fn for_model(pvf:&Archive,index:u16)->Result<Self>{
        let (id,ptl)=match index {
            60002=>(EXPLOSION,"monster/gunner/robot/particle/rx78_boom.ptl"),
            60003=>(22215,"monster/gunner/robot/particle/ez8_boom.ptl"),
            60004=>(22216,"monster/gunner/robot/particle/exs_boom.ptl"),
            _=>anyhow::bail!("invalid stationary robot"),
        };
        Ok(Self {
            explosion: Arc::new(ObjectDefinition::load(pvf, id.into())?),
            viper:(index==60004).then(||super::mechanic::Viper::load(pvf)).transpose()?,
            quake: EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani")?,
            debris: crate::global::particle::CreateParticleCreater(pvf, ptl)?,
        })
    }
}

pub(super) struct Instance {
    data: Arc<Parameters>,
    // 机械师召唤物与机械改良均从同一战斗实例取当次技能快照。
    pub(super) skill: Option<Robot>,
    pub(super) timer: super::mechanic::Clock,
    pub(super) order:Option<super::mechanic::GroundOrder>,
    child: Option<[u16; 2]>,
    loops: bool,
    moving: bool,
}

impl Instance {
    /// 7CC150 初始化引爆标志。工作声和移动声在各自的入口启动。
    pub(super) fn new(data: Arc<Parameters>) -> Box<Self> {
        Box::new(Self {
            data,
            skill: None,
            timer:Default::default(),order:None,
            child: None,
            loops: false,
            moving: false,
        })
    }

    /// 7CD13A 读取创建者留下的爆炸等级、半径和百分比，非神枪手来源使用基础值。
    fn creation(&self) -> (i32, [u8; 4]) {
        self.skill.map_or((0, CREATION), |s| (s.fixed, s.data))
    }
}

impl Monster {
    /// 观察端只向已安装的毒蛇炮实例借用发射模板。
    pub(super) fn viper_shot(&self)->Option<(&super::mechanic::Viper,Model)> {
        let robot=self.rx78.as_ref()?;
        Some((robot.data.viper.as_ref()?,robot.skill?.model))
    }

    /// 7CDE58 按创建时钟计算，追击、攻击和受创切换不重置寿命。
    fn rx78_remaining(&self, now: i32) -> Option<i32> {
        let lifetime = self.rx78.as_ref()?.skill?.lifetime;
        (lifetime > 0).then(|| lifetime.saturating_sub(now.wrapping_sub(self.created)))
    }

    /// 7CDEF4 的最后一千五百毫秒，复用 4A2510 的往复计时。
    pub(super) fn rx78_tint(&self, now: i32) -> Option<[u8; 4]> {
        let ms = self.rx78_remaining(now).or_else(||self.air_drop_remaining(now))?;
        if self.info.monster_index==60003 || ms > 1500 {
            return None;
        }
        let phase =
            crate::animation::triangle_phase(now.wrapping_sub(self.created) as u64, 250).ok()?;
        Some([255, 0, 0, (50 + 205 * phase / 250) as u8])
    }
    /// 7CBCF0 在普通模式更新后选择前进或追击。7CBCD0 清除跟随来源，不改变召唤归属。
    pub(super) fn rx78_mode(&mut self, now: i32) -> Result<()> {
        if self.info.monster_index!=60002 || self.rx78_detonated()
            || self.rx78.as_ref().is_some_and(|r| r.order.is_some()) {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => {
                self.change_native_ai_mode(23, now)?;
                self.native.sound_groups.extend([
                    (16, Some("ROBOT_WORK_LOOP")),
                    (18, Some("SPRING_UNWINDS_LOOP")),
                ]);
                self.rx78.as_mut().unwrap().loops = true;
                Ok(())
            }
            21 => Ok(()),
            5 if target => Ok(()),
            _ => self.change_native_ai_mode(if target { 5 } else { 23 }, now),
        }
    }

    /// 7CD2A5、7CD8E8 按原状态零切换声音。7CD71A…7CD834 在攻击首帧挂附层并写入跳跃轴。
    pub(super) fn enter_rx78(&mut self, previous: State, now: i32) -> Result<()> {
        if self.info.monster_index!=60002 { return self.enter_stationary_robot(previous,now); }
        let moving = matches!(self.state, State::Waiting | State::Moving);
        let r = self.rx78.as_mut().unwrap();
        if moving && !r.moving {
            self.native.sound_groups.push((17, Some("ROBOT_MOVE_LOOP")));
            r.moving = true;
        } else if !moving
            && matches!(previous, State::Waiting | State::Moving)
            && std::mem::take(&mut r.moving)
        {
            self.native.sound_groups.push((17, None));
        }
        if matches!(self.state, State::Attack(_)) {
            self.native_layer(0, 1000, [0; 2], now)?;
            self.start_robot_jump()?;
        }
        Ok(())
    }

    /// 7D382A 与 7CD71A 按相同初速度、重力和帧时长开始起跳。
    pub(super) fn start_robot_jump(&mut self) -> Result<()> {
        self.native
            .sounds
            .extend(["ROBOT_EX_SET", "ROBOT_EX_READY"]);
        let gravity = BASE_GRAVITY + self.reaction.map_adjustment;
        let mut motion = self.attack_physics();
        motion.set_acceleration(2, gravity)?;
        SetVelocity(&mut motion, 0, if self.right { 225. } else { -225. })?;
        // 522BB0 取 AD6F00 返回的前三帧总时长的一半，以重力反推初速。
        if let Some(v) = crate::physics::control::vertical_time_velocity(
            gravity,
            GetFrameStartTime(&self.animation, 3) / 2,
        ) {
            SetZVelocity(&mut motion, v)?;
        }
        self.attack_motion.axes = Some(motion.axes);
        Ok(())
    }

    /// 7CC7CE 撤销三个对象声音组，重复查询注销对象不会重复发停止命令。
    pub(super) fn stop_rx78_sound(&mut self) {
        let Some(r) = &mut self.rx78 else { return };
        if self.info.monster_index==60003 {self.native.sound_groups.extend([(16,None),(17,None)]);}
        if std::mem::take(&mut r.loops) {
            self.native.sound_groups.extend([(16, None), (18, None)]);
        }
        if std::mem::take(&mut r.moving) {
            self.native.sound_groups.push((17, None));
        }
    }

    /// 7CD133 在伤害对象存续期禁止再次移动、受击或创建爆炸。
    pub(super) fn rx78_detonated(&self) -> bool {
        self.rx78.as_ref().is_some_and(|r| r.child.is_some())
    }

    /// 7CCF10 两端只播放一次震地和碎片。7CBEA0 把引爆后的本体移出房间。
    fn rx78_effect(
        &mut self,
        particles: &mut ParticleScene,
        id: [u16; 2],
        pos: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let r = self.rx78.as_mut().unwrap();
        r.child = Some(id);
        if self.info.monster_index==60003 {
            self.native.sounds.push("ROBOT_EX_02");
        } else if self.info.monster_index==60002 {self.native.sounds.push("ROBOT_EX_01");}
        r.data.emit_explosion(particles,pos,self.right,now)?;
        self.set_attack_position([-10000, -10000, 0]);
        Ok(())
    }

    /// 7CDB90 在第三帧停止平移，动画结束后由 4A8E70 选出的控制端执行 4FA3A0。
    pub(super) fn advance_rx78(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        apcs: &[Apc],
        now: i32,
        dt: i32,
    ) -> Result<()> {
        if self.rx78_detonated() { return Ok(()); }
        let mobile=self.info.monster_index==60002;
        let attacking = mobile && matches!(self.state, State::Attack(_));
        let order=self.rx78.as_ref().and_then(|r|r.order);
        let expired=if let Some(command)=order {
            if !command.arrived(self,map,now,dt,party.controller)? {return Ok(())}
            true
        }else{self.rx78_remaining(now).is_some_and(|ms|ms<=0)};
        if !mobile && !expired {
            let remaining=self.rx78_remaining(now).unwrap();
            let r=self.rx78.as_mut().unwrap();
            let skill=r.skill.unwrap();
            let viper=r.data.clone();
            let mut timer=std::mem::take(&mut r.timer);
            let result=self.advance_stationary_robot(player,party,apcs,now,remaining,skill.model,viper.viper.as_ref(),&mut timer);
            self.rx78.as_mut().unwrap().timer=timer;
            return result;
        }
        if !attacking && !expired {
            return Ok(());
        }
        if party.controller && attacking {
            self.advance_robot_jump(map,now,dt)?;
        }
        if !expired && !IsEnd(&self.animation) || !party.controller {
            return Ok(());
        }
        let pos = self.robot_explosion_position(attacking);
        let r = self.rx78.as_ref().unwrap();
        let def = r.data.explosion.clone();
        let (parameter, data) = r.creation();
        // 7CD133、7CBEA0 退场前将 04 定格到攻击点，不能同步本体的场外隐藏坐标。
        self.publish_robot_impact_motion(party,now);
        let id=self.publish_robot_explosion(player,party,now,def,pos,parameter,data)?;
        self.rx78_effect(&mut player.particles, id, pos, now)
    }

    /// 7D3CCA 和 7CDB90 以第三帧为界停止横向运动。
    pub(super) fn advance_robot_jump(&mut self, map: &CNRDMap, now: i32, dt: i32) -> Result<()> {
        // 大帧跨越第 3 帧时只让前一段保持平移，后半段继续积分高度。
        let elapsed = now.wrapping_sub(self.attack_motion.started).max(0);
        let dt = dt.min(elapsed);
        let stop = GetFrameStartTime(&self.animation, 3);
        let moving = (stop - (elapsed - dt)).clamp(0, dt);
        if moving > 0 {
            self.fly(map, moving)?;
        }
        if elapsed >= stop
            && let Some(axes) = &mut self.attack_motion.axes
        {
            axes[0].velocity = 0.;
        }
        if dt > moving {
            self.fly(map, dt - moving)?;
        }
        Ok(())
    }

    /// 7CCF10、7D3A50 的攻击自爆和非攻击退场共用同一组位移。
    pub(super) fn robot_explosion_position(&self, attacking:bool)->[i32;3] {
        let [x,y,z]=self.position();
        if attacking {[x+if self.right{38}else{-38},y,z+20]}else{[x,y,z+30]}
    }

    /// 怪物自爆都以本体为 15h 来源。各自的 WORD 附加区直接交给 CNFireExplosion。
    pub(super) fn publish_robot_explosion<const N:usize>(&mut self,player:&mut PlayerCharacter,party:&mut PartyFrame<'_>,
        now:i32,def:Arc<ObjectDefinition>,pos:[i32;3],parameter:i32,data:[u8;N])->Result<[u16;2]> {
        let index=def.index.try_into()?;
        let direction = self.right.into();
        let (_, id) = self.bind_stationary(
            player,
            party.summons,
            party.seat,
            now,
            def,
            pos,
            direction,
            parameter,
        )?;
        self.objects
            .instances
            .last_mut()
            .unwrap()
            .apply_creation_data(&data)?;
        if !party.others.is_empty() {
            party.summons.created.push(
                StationaryObjectPacket {
                    owner: Some(self.identity()),
                    identity: id,
                    index,
                    parameter,
                    position: pos.map(|v| v as i16),
                    direction,
                    data,
                }
                .message(),
            );
        }
        Ok(id)
    }

    /// 7CC7FE 只响应本体所建 CNFireExplosion 的移除，沿用召唤物独立的 17 通知。
    pub(super) fn finish_rx78(&mut self, party: &mut PartyFrame<'_>, now: i32) -> Result<()> {
        let child = self.rx78.as_ref().unwrap().child;
        self.finish_robot_explosion(party,now,child)
    }

    /// 房间持有者等子物件完成命中和移除后再注销召唤源，避免提前丢弃最后一段伤害。
    pub(super) fn finish_robot_explosion(&mut self,party:&mut PartyFrame<'_>,now:i32,child:Option<[u16;2]>)->Result<()>{
        if !self.acknowledged
            && !self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == child && !o.dead)
        {
            if !party.others.is_empty() {
                party
                    .summons
                    .removed
                    .push(ObjectMessage::Destroy(self.identity()).message()?);
            }
            self.retire_immediately(now)?;
        }
        Ok(())
    }
}

impl Apc {
    /// 723279 和 709946 由 APC 直接出手的 16h 与 AIC 的 KEY 召唤分别验证。
    pub(super) fn pending_robot(&self,p:&SummonPacket)->Option<(Robot,Option<Robot>)>{
        let [row]=p.monsters.as_slice() else{return None};
        if self.unsummoning() || p.source!=self.identity() || p.team!=self.team {return None}
        let o=self.player.gunner_actions.ordnance.as_ref()?;
        let robot=if row.action==1 {o.mechanic.crisis.get()?}else{o.pending.get()?};
        Some((robot,robot.accepts(p)?))
    }
}

impl Robot {
    /// 7231D4 登记的是主动设置时的召唤编号。709946 受击弹射没有这次登记。
    pub(super) fn runner_speed(self, owner: &PlayerCharacter) -> Option<dnf_pvf::equipment::ChangeStatus> {
        if self.model != Model::Runner || self.launch.is_some() {
            return None;
        }
        owner.runtime.resources.equipment_damage.specific
            .runner_speed(owner.skill_environment.modifier.slots[9].item_index)
    }

    /// 723104…723279 每次都由 +2DC 创建一行 16h。附加爆炸参数留在怪物自身，不放进 16h。
    fn packet(self, source: [u16; 2], team: u16, id: [u16; 2], dy: i32) -> SummonPacket {
        let [x, y] = self.origin;
        SummonPacket {
            channel: false,
            source,
            inherited: 0,
            team,
            monsters: vec![SummonMonster {
                index: self.model.template(),
                level: self.level,
                identity: id,
                direction: self.right.into(),
                position: [x as i16, (y + dy) as i16, self.launch.map_or(0,|v|v.0)],
                action: u8::from(self.launch.is_some()),
                data: self.launch.map_or_else(Vec::new,|v|v.1.to_vec()),
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        }
    }

    /// 72312D 的双召判定只在角色控制端抽取。观察端只验证技能资格、模板和两次坐标次序。
    pub(super) fn accepts(mut self, p: &SummonPacket) -> Option<Option<Self>> {
        let row = p.monsters.first()?;
        if self.launch.is_some() {
            // 709946 的受击弹射由 19h 授权，位置只见于 16h。主动设置仍须与状态 29 及分身偏移逐项相符。
            let [x,y,z]=row.position;
            if z<0 || !crate::jobs::gunner::mechanic::robots::valid_launch(&row.data){return None;}
            self.origin=[x.into(),y.into()];
            self.launch=Some((z,row.data.as_slice().try_into().ok()?));
        }
        let dy = i32::from(row.position[1]) - self.origin[1];
        if self.packet(p.source, p.team, row.identity, dy) != *p {
            return None;
        }
        match (dy, self.second, self.double) {
            (0, false, _) | (20, true, true) => Some(None),
            (-20, false, true) => {
                self.second = true;
                Some(Some(self))
            }
            _ => None,
        }
    }
}

/// 19h 不含被击位置，16h 传递发射点和八字节速度。主动设置机器人仍须同时符合 05 指定的落点。
#[cfg(test)]
#[test]
fn mechanic_crisis_peer_packet() -> Result<()> {
    use crate::character::skill_use::SkillUseNotification;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 2, [315., 240., 0.], 0, 0, 60, 3)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = false;
    p.objects.install_scene(owner, true, [].into());
    p.install_skills(&a, &[[27, 5], [42, 1]])?;
    p.receive_skill_use(&SkillUseNotification {
        skill: 42, level: 1, remaining_mp: p.usage.mp.value, run_skill_hooks: false,
    })?;
    let viewer = p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().context("missing crisis authorization")?;
    let mut owner_robot = viewer;
    owner_robot.origin[0] += 3;
    owner_robot.origin[1] -= 1;
    owner_robot.launch = Some((9, crate::jobs::gunner::mechanic::robots::launch_data(|| 7)));
    let wire = owner_robot.packet(owner, 0, [0x211, 9], 0);
    assert_eq!(viewer.accepts(&wire), Some(None));
    let mut invalid = wire.clone();
    invalid.monsters[0].position[2] = -1;
    assert_eq!(viewer.accepts(&invalid), None);
    let mut invalid = wire.clone();
    invalid.monsters[0].data[7] = 0;
    assert_eq!(viewer.accepts(&invalid), None);
    let mut placed = viewer;
    placed.launch = None;
    owner_robot.launch = None;
    assert_eq!(placed.accepts(&owner_robot.packet(owner, 0, [0x211, 9], 0)), None);
    Ok(())
}

impl Battle {
    /// 7CC38C 构造完成、第一次推进前安装所有者快照。怪物来源不读角色技能。
    pub(super) fn set_robot_skill(&mut self, pvf: &Archive, id: [u16; 2], skill: Robot,
        speed: Option<dnf_pvf::equipment::ChangeStatus>) -> Result<()> {
        if let Model::Tempester(s)=skill.model {return self.install_tempester(pvf,id,s);}
        if skill.model!=Model::Runner {
            let m=self.monsters.iter_mut().find(|m|m.identity()==id).context("missing stationary robot")?;
            let index=skill.model.template();
            let cache=&mut self.summons.stationary_robots[usize::from(index-60003)];
            let data=match cache {
                Some(data)=>data.clone(),
                None=>cache.insert(Arc::new(Parameters::for_model(pvf,index)?)).clone(),
            };
            let mut instance=Instance::new(data);
            instance.skill=Some(skill);
            m.rx78=Some(instance);
            return m.enter_stationary_robot(State::Waiting,m.created);
        }
        let monster = self.monsters.iter_mut().find(|m| m.identity() == id)
            .context("missing CNRobotRX78")?;
        let r = monster.rx78.as_mut().context("missing CNRobotRX78 instance")?;
        if r.skill.replace(skill).is_none() && let Some(speed) = speed {
            monster.attach_lifetime_stat(speed);
        }
        Ok(())
    }

    /// 723104 在设置动作完成后交给 4FAB70。控制席、席位域编号和目标登记共用召唤工厂。
    pub(super) fn resolve_gunner_robot(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let Some(o) = player.gunner_actions.ordnance.as_ref() else {
            return Ok(());
        };
        let source = [0x111, self.local_actor()];
        let pending=[o.pending.take(),o.mechanic.crisis.take()];
        for robot in pending.into_iter().flatten() {
            let team = self
                .roster
                .group(source[1])
                .context("missing RobotRX78 team")?;
            let [x, y] = robot.origin;
            let offsets: &[i32] = if robot.double { &[-20, 20] } else { &[0] };
            for &dy in offsets {
                if !(0..map.columns() as i32 * 16).contains(&x)
                    || !(0..map.rows() as i32 * 12).contains(&(y + dy))
                {
                    continue;
                }
                let p = robot.packet(source, team, [u16::MAX; 2], dy);
                let ids = self.summon(pvf, map, player, p, now)?;
                self.set_robot_skill(pvf, ids[0], robot, robot.runner_speed(player))?;
            }
        }
        // 703920 的 DD4D28 表与直接来源共同确定三十只的上限。
        player.gunner_actions.ordnance.as_mut().unwrap().robots = self
            .monsters
            .iter()
            .filter(|m| {
                !m.acknowledged
                    && m.source() == Some(source)
                    && is_robot(i32::from(m.info.monster_index))
            })
            .count();
        Ok(())
    }

    /// APC 与本机共用席位编号池。每个直接来源单独计数，观察端只能消费经过 05 或 19 登记的快照。
    pub(super) fn resolve_apc_robots(&mut self,pvf:&Archive,map:&CNRDMap,player:&mut PlayerCharacter,now:i32)->Result<()> {
        for index in 0..self.apcs.len() {
            let a=&self.apcs[index];
            if a.acknowledged || a.unsummoning() || a.master!=Some(self.local_actor())
                || !IsMyControlObject(&a.player.runtime) || a.player.runtime.hp.dead {continue}
            let Some(o)=a.player.gunner_actions.ordnance.as_ref() else{continue};
            let owner=a.identity();
            let team=a.team;
            let batch=[o.pending.get(),o.mechanic.crisis.get()];
            for robot in batch.into_iter().flatten() {
                let [x,y]=robot.origin;
                let offsets:&[i32]=if robot.double{&[-20,20]}else{&[0]};
                for &dy in offsets {
                    if !(0..map.columns() as i32*16).contains(&x) || !(0..map.rows() as i32*12).contains(&(y+dy)) {break}
                    self.summon(pvf,map,player,robot.packet(owner,team,[u16::MAX;2],dy),now)?;
                }
            }
            let o=self.apcs[index].player.gunner_actions.ordnance.as_mut().unwrap();
            o.pending.set(None);
            o.mechanic.crisis.set(None);
            o.robots=self.monsters.iter().filter(|m|!m.acknowledged && m.source()==Some(owner)
                && is_robot(i32::from(m.info.monster_index))).count();
        }
        Ok(())
    }

    /// 944F0D 同时核对来源、实际控制席、攻击方向和两字附加数据，观察端不派发第二个伤害物件。
    pub fn receive_rx78_explosion(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<4>,
        particles: &mut ParticleScene,
        now: i32,
    ) -> Result<bool> {
        if !(EXPLOSION..=22216).contains(&p.index) || !self.accepts_stationary(sender, p) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.rx78
                    .as_ref()
                    .is_some_and(|r| r.data.explosion.index==u32::from(p.index) && r.creation() == (p.parameter, p.data))
                && !m.rx78_detonated()
                && m.hp > 0
                && !m.acknowledged
                && (matches!(m.state, State::Attack(_)) || m.rx78_remaining(now).is_some())
        }) else {
            return Ok(false);
        };
        let pos = p.position.map(i32::from);
        let [x, y, z] = m.position();
        // 04 可能仍在起跳位置，横向差额至多为本次起跳至第三帧的行程。
        let offset = pos[0] - if m.right { 38 } else { -38 };
        let travel = (225 * GetFrameStartTime(&m.animation, 3) + 999) / 1000;
        let valid = if m.info.monster_index==60002 && matches!(m.state, State::Attack(_)) {
            pos[1] == y && (pos[2] == 20 || pos[2] == z + 20) && (offset - x).abs() <= travel
        } else {
            pos == [x, y, z + 30] || m.rx78.as_ref().is_some_and(|r|
                matches!(r.order,Some(super::mechanic::GroundOrder::Leap{point,..}) if pos==[point[0],point[1],30]))
        };
        if p.direction != m.right.into() || !valid {
            return Ok(false);
        }
        let def = m.rx78.as_ref().unwrap().data.explosion.clone();
        m.install_stationary(p, def, now)?;
        m.objects
            .instances
            .last_mut()
            .unwrap()
            .apply_creation_data(&p.data)?;
        m.rx78_effect(particles, p.identity, pos, now)?;
        Ok(true)
    }
}
