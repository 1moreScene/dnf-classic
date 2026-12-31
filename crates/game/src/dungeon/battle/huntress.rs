//! CNSkillHuntress。+6EC 发出状态请求，+6F4 绑定角色，+238 在离开招式时消费职业。
use crate::jobs::constants::job;
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::object::{GetState, GetZPos, getJob};
use super::*;
use crate::character::grab::{Grab, Suspension};
use crate::passive_object::{ObjectDefinition, launch_jol};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, SummonMonster, SummonPacket,
    passive_network,
};

const BIND: State = State::Custom(0);
const RELEASE: State = State::Custom(1);

pub(super) struct Parameters {
    d: [i32; 18],
    bound: AttackInfo,
    wave: Projectile,
    ball: Projectile,
    jol: Arc<ObjectDefinition>,
    launch: Arc<launch_jol::Parameters>,
    layers: [Motion; 3],
}

impl Parameters {
    /// 7F6660、7F7F27 和 7F8D18…7F9032 按原槽装入动作、附层、投射物和创建参数。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        if id != 1091 {
            return Ok(None);
        }
        let ints = mob.field("[int data]")?;
        let mut d = [0; 18];
        for (i, v) in d.iter_mut().enumerate() {
            *v = ints.integer(i)?;
        }
        let etc = |i| motion("[etc motion]", i)?.context("CNSkillHuntress ETC");
        custom.insert(0, etc(0)?);
        custom.insert(1, etc(1)?);
        let jol = Arc::new(ObjectDefinition::load(pvf, 23008)?);
        let mut data = [0; 5];
        for (v, &n) in data.iter_mut().zip(&d[12..17]) {
            *v = u16::try_from(n)?;
        }
        let launch = launch_jol::Parameters::load(pvf, &jol, data)?;
        Ok(Some(Box::new(Self {
            // 513052 装入 +428。原 MOB 的 [etc attack info] 是空表，7F6868 → 4FD263 调 43B330。
            bound: AttackInfo::default(),
            wave: Projectile::load(pvf, 20019, "monster/wraith/particle/grandwave.ptl")?
                .with_speed(d[4]),
            ball: Projectile::load(pvf, 21002, "monster/wraith/particle/energyball.ptl")?
                .with_speed(d[9]),
            layers: [etc(5)?, etc(6)?, etc(7)?],
            jol,
            launch,
            d,
        })))
    }

    /// 7F8D59、7F8D92 在 4FA610 的附加区连续写两个小端 WORD。
    fn wave_data(&self) -> Vec<u8> {
        self.d[6..8]
            .iter()
            .flat_map(|&n| (n as u16).to_le_bytes())
            .collect()
    }
}

#[derive(Default)]
pub(super) struct Instance {
    target: Option<[u16; 2]>,
    held: Option<Suspension>,
    job: Option<i32>,
    flower: bool,
    window: Option<[i32; 2]>,
    exit: Option<i32>,
    pub(super) creation: Option<i32>,
    pub(super) robot: Option<SummonPacket>,
}

/// 7F5780 对 111h 的六组受体偏移，本地贴附和观察席高度校验共用。
const OFFSETS: [(i32, i32); 6] = [(34, 12), (52, 5), (44, 32), (40, 2), (40, 17), (44, 20)];

impl Monster {
    /// 状态 17 的 04 只能引入对应职业的高度，不能顺带允许其他原生动作飞行。
    pub(super) fn huntress_height(&self, z: f32) -> bool {
        self.state == BIND
            && self
                .huntress
                .as_ref()
                .and_then(|h| h.job)
                .and_then(|job| OFFSETS.get(job as usize))
                .is_some_and(|v| z == v.1 as f32)
    }
    /// 7F5780 经 +5D4 读职业。偏移来自 7F57ED 至 7F5B4D，朝左时施术者在受体右方。
    fn huntress_bind(&mut self, player: &PlayerCharacter) {
        let Some(h) = self.huntress.as_mut() else {
            return;
        };
        let r = &player.runtime;
        if h.target != r.network_identity || h.held.is_some() || GetZPos(r) > 0 {
            return;
        }
        let Some(&(dx, dz)) = OFFSETS.get(getJob(&player.skill_environment) as usize) else {
            return;
        };
        let [x, y, z] = r.position();
        let attached = [x + if self.right { -dx } else { dx }, y + 1, z + dz];
        h.held = Some(Suspension {
            origin: [x, y, z],
            position: [x, y, z],
            facing: facing(!self.right),
            impulse: Some([100, 100]),
            shakeable: false,
            protect_target: true,
            attached_at: Some(attached),
        });
        self.set_attack_position(attached);
    }

    /// 7F5D79 在目标自己的控制席请求 9，7F6E71 的退出走公共抓取解除。
    pub(super) fn huntress_hold(&self, target: [u16; 2]) -> Option<Suspension> {
        let h = self.huntress.as_ref()?;
        if self.state != BIND || self.hp <= 0 || self.acknowledged || h.target != Some(target) {
            return None;
        }
        h.held
    }

    /// 944736 只在本体当前原槽 3 处理这次抓取，状态 17 的末帧命中另走 7F7610。
    pub(super) fn huntress_trying(&self) -> bool {
        self.huntress.is_some()
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==3)
    }

    /// 7F7490 先清尖叫许可，再查 111h、+30C、状态零和未提交 17。只从控制席命中事件进入。
    pub(super) fn huntress_hit(&mut self, player: &PlayerCharacter, now: i32) -> Result<()> {
        if !self.huntress_trying() {
            return Ok(());
        }
        self.huntress_scream = false;
        let r = &player.runtime;
        let Some([0x111, uid]) = r.network_identity else {
            return Ok(());
        };
        if GetState(&r.action) != crate::character::state::CharacterState::Standing || !Grab::eligible(r) || self.hp <= 0 {
            return Ok(());
        }
        self.begin_huntress([0x111, uid], getJob(&player.skill_environment), now, false)?;
        self.huntress_bind(player);
        Ok(())
    }

    /// 7F67B8 的职业号独立于受体指针，职业零同样有效。05 接收端等待角色快照，不重新抽取职业。
    pub(super) fn begin_huntress(
        &mut self,
        target: [u16; 2],
        job: i32,
        now: i32,
        received: bool,
    ) -> Result<bool> {
        if self.huntress.is_none()
            || self.hp <= 0
            || self.acknowledged
            || self.state == BIND
            || target[0] != 0x111
            || target[1] == u16::MAX
            || !(job::SWORDMAN..=job::AT_GUNNER).contains(&job)
        {
            return Ok(false);
        }
        self.switch_from(BIND, now, None, received)?;
        if self.state != BIND {
            return Ok(false);
        }
        let h = self.huntress.as_mut().unwrap();
        h.target = Some(target);
        h.job = Some(job);
        h.flower = true;
        self.attack_motion.bite_hits = 0;
        self.native.sounds.push("HOLD");
        let p = self.data.huntress.as_ref().unwrap();
        for (index, layer) in [(2, 1), (0, 10)] {
            Self::attach_layer_at_speed(
                &mut self.attached,
                &p.layers[index],
                layer,
                [0; 2],
                now,
                self.animation.speed_percent,
            )?;
        }
        Ok(true)
    }

    /// 05 的 17 只附带两个目标字段和职业，18 不再附带目标。
    pub(super) fn huntress_packet(&self) -> Option<(u8, Vec<i32>)> {
        let h = self.huntress.as_ref()?;
        match self.state {
            BIND => {
                let [a, b] = h.target?;
                Some((17, vec![a.into(), b.into(), h.job?]))
            }
            RELEASE => Some((18, vec![])),
            _ => None,
        }
    }

    /// 7F8BF0 读取切换前的状态。职业释放发生在离开 4 时。创建接口的控制权在发出时另验。
    pub(super) fn enter_huntress(&mut self, previous: State, now: i32, received: bool) {
        let h = self.huntress.as_mut().unwrap();
        let p = self.data.huntress.as_ref().unwrap();
        match previous {
            BIND => {
                h.held = None;
                h.target = None;
                h.flower = false;
                self.attached
                    .retain(|(a, _)| !p.layers.iter().any(|m| Arc::ptr_eq(&m.clip, &a.clock.clip)));
            }
            RELEASE => h.window = Some([now.wrapping_add(p.d[0]), now.wrapping_add(p.d[1])]),
            State::Attack(i) if self.data.skills[i].index == 4 && !received => h.exit = h.job,
            _ => {}
        }
        if matches!(self.state,State::Attack(i) if self.data.skills[i].index==4) {
            h.creation = h.job;
        }
    }

    /// 7F5DD7 只向 +3024 保存的受体提交一次指定接触，使用 +428 的当前攻击资料。
    pub(super) fn huntress_contact(&self, id: [u16; 2]) -> Option<&AttackInfo> {
        let h = self.huntress.as_ref()?;
        if self.state != BIND || h.target != Some(id) || self.attack_motion.bite_hits != 0 {
            return None;
        }
        Some(&self.data.huntress.as_ref()?.bound)
    }

    /// 7F5CF0 先按受体与主体状态推进，7F7310 再查时钟。7F73B0 的除数是随机值。
    pub(super) fn advance_huntress(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<()> {
        let data = self.data.clone();
        let p = data.huntress.as_ref().unwrap();
        if self.state == BIND {
            let id = self.huntress.as_ref().unwrap().target;
            let actor = std::iter::once(&*player)
                .chain(party.others.iter().copied())
                .find(|a| a.runtime.network_identity == id);
            if let Some(v) = actor {
                self.huntress_bind(v);
            }
            let h = self.huntress.as_mut().unwrap();
            if h.flower && GetAnimationFrameIndex(&self.animation).is_some_and(|i| i >= 2) {
                h.flower = false;
                Self::attach_layer_at_speed(
                    &mut self.attached,
                    &p.layers[1],
                    12,
                    [0; 2],
                    now,
                    self.animation.speed_percent,
                )?;
            }
            if party.controller
                && (IsEnd(&self.animation)
                    || h.held.is_none()
                    || actor.is_none_or(|a| a.runtime.hp.value <= 0))
            {
                if IsEnd(&self.animation)
                    && h.held.is_some()
                    && let Some(a) = actor
                    && GetState(&a.runtime.action) == crate::character::state::CharacterState::Down
                    && let Some(id) = id
                    && let Some(&(dx, dz)) = OFFSETS.get(getJob(&a.skill_environment) as usize)
                {
                    let [x, y, z] = a.runtime.position();
                    let at = [x + if self.right { -dx } else { dx }, y + 1, z + dz];
                    self.bound_target_hit(
                        player,
                        party,
                        rules,
                        effects,
                        now,
                        id,
                        0,
                        at.map(|v| v as f32),
                    )?;
                    self.native.sounds.push("ZOMBIE_BITE");
                }
                self.switch(RELEASE, now)?;
            }
        } else if self.state == RELEASE && party.controller && IsEnd(&self.animation) {
            self.switch(State::Waiting, now)?;
        }
        let h = self.huntress.as_mut().unwrap();
        if !party.controller || self.hp <= 0 || self.acknowledged {
            h.exit = None;
            return Ok(());
        }
        if let Some([end, due]) = h.window {
            if now > end {
                h.window = None;
                h.job = None;
            } else if h.job.is_some() && now > due {
                let draw = player.runtime.damage.random_value() as i32;
                let delta = (p.d[2] - p.d[1])
                    .checked_rem(draw)
                    .context("CNSkillHuntress 7F73B0")?;
                h.window = Some([end, now.wrapping_add(p.d[1] + delta)]);
                self.start_native_slot(4, now)?;
            }
        }
        let Some(job) = self.huntress.as_mut().unwrap().exit.take() else {
            return Ok(());
        };
        let [x, y, z] = self.position();
        let right = self
            .enemy_in_rectangle([100, 100], player, party, apcs)
            .map_or(self.right, |v| v[0] > x);
        match job {
            job::SWORDMAN | job::FIGHTER => {
                // 7F8DF9 改 PTL 的反向位，4FA9AD 随后按传入的方向覆盖。格斗分支传方向四。
                let (shot, dir, dx, dz, level, params) = if job == job::SWORDMAN {
                    (&p.wave, right, 80, 0, p.d[5], p.wave_data())
                } else {
                    (&p.ball, self.right, 70, 63, p.d[8], vec![])
                };
                let handle = self.native_moving_data(
                    player,
                    party,
                    now,
                    shot,
                    [x + if dir { dx } else { -dx }, y, z + dz],
                    dir,
                    level,
                    params,
                )?;
                if job == job::SWORDMAN {
                    self.objects
                        .instances
                        .iter_mut()
                        .find(|o| o.id == handle)
                        .context("20019")?
                        .grand_wave(p.d[6], p.d[7], now)?;
                }
            }
            job::GUNNER | job::AT_GUNNER => {
                let mut r = |n| player.runtime.damage.random_value() % n;
                let mut buf = vec![];
                for v in [25 + r(50), 25 + r(50)] {
                    buf.extend((v as i16).to_le_bytes());
                }
                let axes = [1 - r(2) as u8, 3 - r(2) as u8];
                buf.extend(((40 + r(60)) as i16).to_le_bytes());
                buf.extend(axes);
                self.huntress.as_mut().unwrap().robot =
                    Some(self.huntress_robot([u16::MAX; 2], buf)?);
            }
            job::MAGE => {
                let pos = [x + if right { 68 } else { -68 }, y, z + 30];
                let (_, identity) = self.bind_stationary(
                    player,
                    party.summons,
                    party.seat,
                    now,
                    p.jol.clone(),
                    pos,
                    right.into(),
                    p.d[11],
                )?;
                self.objects
                    .instances
                    .last_mut()
                    .context("23008")?
                    .install_jol(p.launch.clone())?;
                if !party.others.is_empty() {
                    party.summons.created.push(
                        StationaryObjectPacket {
                            owner: Some(self.identity()),
                            identity,
                            index: 23008,
                            parameter: p.d[11],
                            position: pos.map(|v| v as i16),
                            direction: right.into(),
                            data: p.launch.data,
                        }
                        .message(),
                    );
                }
            }
            job::PRIEST => {
                if let Some(w) = &mut self.huntress.as_mut().unwrap().window {
                    w[0] = now;
                }
                self.hp = self.requested_hp(self.hp.wrapping_sub(p.d[17]), now)?;
                if self.hp == 0 {
                    self.record_lethal_hit(None);
                    self.switch(State::Down, now)?;
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 7F8E3A → 4FAB70。创建位置、队伍和等级均由施术者给出，八字节参数交给公共出场运动。
    fn huntress_robot(&self, identity: [u16; 2], data: Vec<u8>) -> Result<SummonPacket> {
        let p = self.data.huntress.as_ref().unwrap();
        Ok(SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index: 60002,
                level: p.d[10].try_into()?,
                identity,
                position: self.position().map(|v| v as i16),
                direction: self.right.into(),
                action: 1,
                data,
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        })
    }

    /// 16h 按发射者已记录的职业和原始随机区间验证，禁止同一个 4 重复召唤。
    pub(super) fn permits_huntress(&self, packet: &SummonPacket) -> bool {
        let [m] = packet.monsters.as_slice() else {
            return false;
        };
        if !matches!(self.huntress.as_ref().unwrap().creation, Some(2 | 5)) || self.acknowledged {
            return false;
        }
        let &[a, b, c, d, e, f, x, y] = m.data.as_slice() else {
            return false;
        };
        (25..75).contains(&i16::from_le_bytes([a, b]))
            && (25..75).contains(&i16::from_le_bytes([c, d]))
            && (40..100).contains(&i16::from_le_bytes([e, f]))
            && x <= 1
            && (2..=3).contains(&y)
            && self
                .huntress_robot(m.identity, m.data.clone())
                .is_ok_and(|expected| expected == *packet)
    }
}

impl Battle {
    /// 944CEE 按 05 保存的职业核对 15h 的参数、来源、运动和附加数据，不允许借用同编号角色投射物。
    pub fn receive_huntress_moving(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 20019 | 21002) {
            return Ok(None);
        }
        let Some(i) = self
            .monsters
            .iter()
            .position(|m| m.identity() == p.owner && m.huntress.is_some())
        else {
            return Ok(None);
        };
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || p.secondary != [u16::MAX, 0]
        {
            return Ok(Some(false));
        }
        let m = &mut self.monsters[i];
        if m.master() != Some(sender) || m.acknowledged || m.hp <= 0 {
            return Ok(Some(false));
        }
        let r = m.data.huntress.as_ref().unwrap();
        let (shot, dx, dz, level, bytes) = match (p.index, m.huntress.as_ref().unwrap().creation) {
            (20019, Some(0)) => (&r.wave, 80, 0, r.d[5], r.wave_data()),
            (21002, Some(1)) if p.motion.right == m.right => (&r.ball, 70, 63, r.d[8], vec![]),
            _ => return Ok(Some(false)),
        };
        let [x, y, z] = m.position();
        let at = [x + if p.motion.right { dx } else { -dx }, y, z + dz];
        if p.data != bytes
            || p.parameter != level
            || shot.movement(at, p.motion.right, shot.initial_yaw()?)? != p.motion
        {
            return Ok(Some(false));
        }
        let attack = m.attack_values();
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = shot
            .fire_at_level(
                &mut m.objects,
                now,
                at,
                p.motion.right,
                shot.lifetime().unwrap_or(-1),
                [
                    i32::from(p.motion.rotation[0]),
                    i32::from(p.motion.rotation[1]),
                ],
                level,
            )
            .map(|o| o.id);
        m.objects.remote = remote;
        let id = result?;
        let o = m
            .objects
            .instances
            .iter_mut()
            .find(|v| v.id == id)
            .context("CNSkillHuntress projectile")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        if p.index == 20019 {
            o.grand_wave(r.d[6], r.d[7], now)?;
        }
        m.huntress.as_mut().unwrap().creation = None;
        Ok(Some(true))
    }
}
impl Monster {
    /// 7F8FF9 使用五个 WORD，后续 23016 与雕像共用 69AE40 的处理。
    pub(super) fn receive_huntress_jol(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<10>,
        now: i32,
    ) -> Result<bool> {
        let r = self.data.huntress.as_ref().unwrap();
        let [x, y, z] = self.position();
        let pos = [
            x + if p.direction.initial_right() { 68 } else { -68 },
            y,
            z + 30,
        ];
        if self.master() != Some(sender)
            || self.hp <= 0
            || self.acknowledged
            || self.huntress.as_ref().unwrap().creation != Some(3)
            || p.parameter != r.d[11]
            || p.position.map(i32::from) != pos
            || p.data != r.launch.data
        {
            return Ok(false);
        }
        let launch = r.launch.clone();
        self.install_stationary(p, r.jol.clone(), now)?;
        self.objects
            .instances
            .last_mut()
            .unwrap()
            .install_jol(launch)?;
        self.huntress.as_mut().unwrap().creation = None;
        Ok(true)
    }
}
