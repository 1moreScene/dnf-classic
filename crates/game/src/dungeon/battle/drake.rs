//! CNDrake (E411FC) 与 CNSacrificeOfDrake (E418EC)。共用攻击槽、附加动作、物件工厂和同步队列。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetFrameStartTime, IsEnd,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::object::{GetDirection, GetXPos, GetZPos, IsMyControlObject};
use crate::global::status::sendSetActiveStatusPacket;
use super::*;
use crate::interval_timer::IntervalTimer;
use crate::particle::Emitter;
use crate::particle_scene::GraphicSource;
use crate::passive_object::{EffectClip, ObjectDefinition};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, SkillEffectPacket, StationaryObjectPacket,
    passive_network,
};
mod objects;
mod peer;
use objects::Objects;

/// E66160 吐息各帧口部锚点。E661D8 是连锁攻击抽取的九个格点。
const MOUTH: [[i32; 2]; 15] = [
    [44, 105],
    [49, 106],
    [50, 107],
    [54, 107],
    [62, 105],
    [67, 103],
    [71, 100],
    [72, 100],
    [78, 100],
    [82, 101],
    [87, 101],
    [92, 100],
    [96, 101],
    [99, 96],
    [103, 97],
];
const GRID: [[i32; 2]; 9] = [
    [300, -60],
    [300, 0],
    [300, 60],
    [525, -60],
    [525, 0],
    [525, 60],
    [750, -60],
    [750, 0],
    [750, 60],
];

pub(super) enum Parameters {
    Head(Box<Head>),
    Offering {
        delay: i32,
        slower: Arc<ObjectDefinition>,
        die: EffectClip,
    },
}
pub(super) struct Head {
    args: [i32; 17],
    breath: Arc<ObjectDefinition>,
    chain: Projectile,
    blast: Arc<ObjectDefinition>,
    warning: EffectClip,
    smoke: [Arc<GraphicSource>; 6],
    objects: Objects,
}
impl Parameters {
    /// 7E4F00 按类加载发射器。槽号、坐标、数量、时长仍来自 MOB 和 OBJ。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Arc<Self>>> {
        let v = match id {
            1010 => Self::Head(Box::new(Head {
                args: mob.field("[int data]")?.numbers()?,
                breath: Arc::new(ObjectDefinition::load(pvf, 30395)?),
                chain: Projectile::load(pvf, 30511, "monster/drake/particle/chain.ptl")?,
                blast: Arc::new(ObjectDefinition::load(pvf, 30512)?),
                warning: EffectClip::load(
                    pvf,
                    "passiveobject/common/animation/magictargetwarningterrible.ani",
                )?,
                smoke: [
                    "mouthsmog",
                    "firebreathfloor",
                    "dragonfirebreathfloor",
                    "dragonfirebreathkemuri",
                    "breath",
                    "nosesmog",
                ]
                .map(|name| crate::global::particle::CreateParticleCreater(pvf, &format!("monster/drake/particle/{name}.ptl")))
                .into_iter()
                .collect::<Result<Vec<_>>>()?
                .try_into()
                .ok()
                .unwrap(),
                objects: Objects::load(pvf)?,
            })),
            id if native_rtti::sacrifice_of_drake(id) => Self::Offering {
                delay: mob.field("[int data]")?.integer(0)?,
                slower: Arc::new(ObjectDefinition::load(pvf, 30396)?),
                die: EffectClip::load(pvf, "monster/drake/animation_sacrificeofdrake/die.ani")?,
            },
            _ => return Ok(None),
        };
        Ok(Some(Arc::new(v)))
    }
}
impl Template {
    /// 7E2B40 和 7E2B60 调用 +C8、+C4 写零。固定类别只约束位移。
    pub(super) fn direction(&self, requested: bool) -> bool {
        requested
            && self.attack_motion.lotus.is_none() // 81E710 的 +C4 总是调用 4A5D70(0)。
            && !matches!(
                self.native.as_ref().and_then(|n| n.drake.as_deref()),
                Some(Parameters::Head(_))
            )
    }
    /// 4A927F 的一般初值仍为向右。
    pub(super) fn initial_direction(&self) -> bool {
        self.direction(true)
    }
}

#[derive(Default)]
pub(super) struct Instance {
    stage: u8,
    start: i32,
    command_at: Option<i32>,
    landing: Option<i32>,
    end: Option<i32>,
    flight: i32,
    points: Vec<[i32; 2]>,
    warned: usize,
    fired: usize,
    streams: BTreeMap<usize, Emitter>,
    issued: bool,
    goal: Option<[i32; 2]>,
    striker: Option<u16>,
    commanded: bool,
    suicide: Option<i32>,
    blast_at: Option<([u16; 2], [i32; 3], bool)>,
    stream: Option<Arc<GraphicSource>>,
    warning: Option<IntervalTimer>,
    fire: Option<IntervalTimer>,
    landed: std::collections::BTreeSet<u32>,
    repeat: Option<IntervalTimer>,
    aim: Option<IntervalTimer>,
    check: Option<IntervalTimer>,
    other_monster: bool,
    flash_until: Option<i32>,
}
impl Instance {
    /// 模板只共享资源和脚本，网络两端分别保存阶段与已消费的门槛。
    pub(super) fn install(data: &Template, now: i32) -> Option<Box<Self>> {
        data.native.as_ref()?.drake.as_ref()?;
        Some(Box::new(Self {
            start: now,
            other_monster: matches!(
                data.native.as_ref()?.drake.as_deref(),
                Some(Parameters::Head(_))
            ),
            check: Some(IntervalTimer::new(100, -1, true, true)),
            ..Default::default()
        }))
    }
}

impl Monster {
    /// 7E3A70 在换招前清除上个槽的持续效果，召唤后的独立指令时钟不随换招清除。
    pub(super) fn enter_drake(&mut self, previous: State, now: i32) -> Result<()> {
        self.right = self.data.direction(self.right);
        let origin = self.position();
        let d = self.drake.as_mut().unwrap();
        if matches!(previous,State::Attack(i) if self.data.skills[i].index==2) {
            self.native.sound_groups.push((16, None));
            d.streams.clear();
            d.landing = None;
            d.end = None;
            for o in &mut self.objects.instances {
                if o.definition.index == 30395 && !o.dead {
                    o.destroy()?;
                }
            }
        }
        if matches!(previous,State::Attack(i) if matches!(self.data.skills[i].index,3|4))
            && d.stage < 3
        {
            if let Some(Parameters::Head(h)) =
                self.data.native.as_ref().and_then(|n| n.drake.as_deref())
            {
                Self::pull_chains(&mut self.objects, h, now)?;
            }
        }
        if let Some(Parameters::Head(h)) =
            self.data.native.as_ref().and_then(|n| n.drake.as_deref())
        {
            // 7E3BBD、7E3CAF、7E3CDD、7E3CF1 读取本次动作折算时长后交 548E20。
            let total =
                GetFrameStartTime(&self.animation, GetAniFrameNumber(&self.animation) as i32);
            let shake = match self.state {
                State::Attack(i) => match self.data.skills[i].index {
                    1 => Some([5, 2000]),
                    2 => Some([1, total.saturating_add(h.args[1])]),
                    3 | 4 => Some([1, GetFrameStartTime(&self.animation, 10)]),
                    _ => None,
                },
                State::Ritual(Ritual::DrakeCommand) => Some([1, total]),
                _ => None,
            };
            if let Some(shake) = shake {
                self.objects.outputs.push((
                    0,
                    origin,
                    self.right,
                    crate::action::Command::Shake(shake),
                ));
            }

            match self.state {
                State::Attack(_) => self.native.sounds.push("R_DEATH_DRAGON_ATK"),
                State::Damage | State::Knockback(_) => {
                    self.native.sounds.push("R_DEATH_DRAGON_DMG")
                }
                State::Down => self.native.sounds.push("DEATH_DRAGON_DIE"),
                _ => {}
            }
        }
        d.stage = 0;
        d.start = now;
        d.warned = 0;
        d.fired = 0;
        d.warning = None;
        d.fire = None;
        d.repeat = None;
        d.aim = None;
        d.streams.clear();
        d.stream = None;
        d.points.clear();
        Ok(())
    }

    /// 7E3A00、7E4A14 的 17、18 各自负责后续状态，不能由通用动画结束分支立即退出。
    pub(super) fn drake_controls_action(&self) -> bool {
        matches!(
            self.state,
            State::Ritual(Ritual::DrakeWait | Ritual::DrakeCommand)
        ) || self.drake.as_ref().is_some_and(|d| d.suicide.is_some())
    }
    /// 7E40F0 在基类处理动画结束前更新派生动作，两端共用帧门，创建行为只由控制端发起。
    pub(super) fn advance_drake(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        let params = self.data.native.as_ref().unwrap().drake.clone().unwrap();
        self.right = self.data.direction(self.right);
        if self.hp <= 0 {
            return Ok(());
        }
        let Parameters::Head(h) = params.as_ref() else {
            return self.advance_offering(player, party, map, now, &params);
        };
        // 7E526C、7E4AC9、7E37A0 原槽 1 每 100 毫秒按场景里的其他怪物重判。
        let d = self.drake.as_mut().unwrap();
        if d.check.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            d.other_monster = party
                .before
                .iter()
                .chain(party.after)
                .any(|m| !m.acknowledged && m.hp > 0);
        }
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or(0);
        let [x, y, z] = self.position();
        let count = || {
            party
                .before
                .iter()
                .chain(party.after)
                .filter(|m| m.info.monster_index == 1011 && !m.acknowledged && m.hp > 0)
                .count()
        };
        match self.state {
            State::Waiting
                if party.controller
                    && self
                        .drake
                        .as_ref()
                        .unwrap()
                        .command_at
                        .is_some_and(|t| now.wrapping_sub(t) >= 0) =>
            {
                self.drake.as_mut().unwrap().command_at = None;
                self.switch(
                    State::Ritual(if count() > 0 {
                        Ritual::DrakeCommand
                    } else {
                        Ritual::DrakeWait
                    }),
                    now,
                )?;
            }
            State::Ritual(Ritual::DrakeCommand) => {
                let d = self.drake.as_mut().unwrap();
                if frame >= 7 && d.stage == 0 {
                    d.stage = 1;
                    d.issued = true;
                }
                if IsEnd(&self.animation) && party.controller {
                    self.switch(State::Ritual(Ritual::DrakeWait), now)?;
                }
            }
            State::Ritual(Ritual::DrakeWait) => {
                self.emit_drake(player, h, 5, [x - 183, y, z + 68], now)?;
                if party.controller
                    && now.wrapping_sub(self.drake.as_ref().unwrap().start) >= h.args[16]
                {
                    self.switch(
                        State::Attack(
                            self.data
                                .skills
                                .iter()
                                .position(|s| s.index == 4)
                                .context("missing ChainRapid")?,
                        ),
                        now,
                    )?;
                }
            }
            State::Attack(i) => match self.data.skills[i].index {
                1 => {
                    // 7E4175、7E41B3、7E41E6。一次更新至多推进一个门槛。
                    match (self.drake.as_ref().unwrap().stage, frame) {
                        (0, 4..) => {
                            self.native_layer(3, 100, [0, 0], now)?;
                            self.drake.as_mut().unwrap().stage = 1;
                        }
                        (1, 7..) => {
                            self.drake.as_mut().unwrap().stage = 2;
                            let r = &mut player.runtime;
                            if IsMyControlObject(r) && !r.hp.dead {
                                use crate::character::active_status::ActiveStatus;
                                let slot = ActiveStatus::Stun.parameters(
                                    &r.resources.statuses.table,
                                    10,
                                    r.queue.object_flags,
                                );
                                sendSetActiveStatusPacket(r, &slot, self.status_source())?;
                            }
                        }
                        (2, 13..) => {
                            let d = self.drake.as_mut().unwrap();
                            d.stage = 3;
                            d.command_at = Some(now.wrapping_add(h.args[15]));
                            if party.controller && count() <= 15 {
                                for _ in 0..h.args[14] {
                                    let a = player.runtime.damage.random_value() % 100;
                                    let b = player.runtime.damage.random_value() % 50;
                                    self.queue_native_summon(
                                        1011,
                                        h.args[4].try_into()?,
                                        true,
                                        [x - 100 - a as i32, y + b as i32, 0],
                                    )?;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                2 => self.drake_breath(player, party, h, now, entered)?,
                slot @ (3 | 4) => self.drake_chains(player, party, map, h, slot, now)?,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    /// 520160 保留每个 PTL 的发射时钟，已生成粒子由场景独立推进。
    fn emit_drake(
        &mut self,
        player: &mut PlayerCharacter,
        h: &Head,
        index: usize,
        point: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let d = self.drake.as_mut().unwrap();
        let stream = d
            .streams
            .entry(index)
            .or_insert_with(|| player.particles.emitter(now));
        let source = if index == 4 {
            d.stream.as_ref().unwrap_or(&h.smoke[index])
        } else {
            &h.smoke[index]
        };
        player
            .particles
            .emit_directed(source, stream, point, self.right, now, None)?;
        Ok(())
    }
    /// 7E2D00 在发射和 6C7B8F 的预判更新上共用口部帧、飞行时长与三轴速度。
    fn aim_drake_breath(&mut self, h: &Head, [tx, ty, _]: [i32; 3], now: i32) -> Result<()> {
        let [x, y, z] = self.position();
        let distance = ((x - tx).abs() - 108).clamp(0, 147);
        let frame = distance * 14 / 147;
        let d = self.drake.as_mut().unwrap();
        d.flight = 200 + distance * 200 / 147;
        let [dx, dz] = MOUTH[frame as usize];
        let source = d.stream.get_or_insert_with(|| h.smoke[4].clone());
        let p = Arc::make_mut(source).parameters();
        p.life = Some(d.flight);
        for (axis, delta) in p
            .axes
            .iter_mut()
            .zip([x - dx - tx, (ty - y) * 100 / 29, -z - dz])
        {
            axis.first = [delta * 1000 / d.flight; 2];
        }
        SetAnimationCurrentTimeByFrame(&mut self.animation, frame, now)?;
        Ok(())
    }
    /// 7E2BE0 按目标坐标创建物件。准备阶段不命中，喷射和收招共用该对象。
    fn drake_breath(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        h: &Head,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        let [x, y, z] = self.position();
        if self.drake.as_ref().unwrap().stage == 0 {
            self.drake.as_mut().unwrap().stage = 1;
            if party.controller {
                let target = self
                    .control
                    .target
                    .and_then(|key| player.objects.action_scene().iter().find(|o| o.key == key))
                    .map(|o| o.position);
                let [tx, ty, _] = target.unwrap_or_else(|| {
                    if self.control.target.is_some() {
                        player.runtime.position()
                    } else {
                        [
                            x - h.args[0],
                            y + (player.runtime.damage.random_value() % 100) as i32 - 50,
                            0,
                        ]
                    }
                });
                let id = self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    h.breath.clone(),
                    [tx, ty, 0],
                    false.into(),
                    i32::from(x - tx > h.args[2]),
                    false,
                )?;
                if let Some(o) = self.objects.instances.iter_mut().find(|o| o.id == id) {
                    o.attack_enabled = false;
                }
            }
        }
        let point = self
            .objects
            .instances
            .iter()
            .find(|o| !o.dead && o.definition.index == 30395)
            .map(|o| o.position());
        if self.attack_motion.extra.is_none() && IsEnd(&self.animation) {
            self.set_extra(0, now, entered)?;
            self.aim_drake_breath(h, point.unwrap_or([x - h.args[0], y, 0]), now)?;
            let d = self.drake.as_mut().unwrap();
            d.landing = Some(now.wrapping_add(d.flight));
            d.start = now;
            d.stage = 2;
            d.streams.clear();
            self.native
                .sound_groups
                .push((16, Some("DEATH_BREATH_LOOP")));
        }
        if self.attack_motion.extra != Some(0) {
            return Ok(());
        }
        let [dx, dz] = MOUTH[GetAnimationFrameIndex(&self.animation)
            .unwrap_or(0)
            .min(MOUTH.len() - 1)];
        let mouth = [x - dx, y, z + dz];
        self.emit_drake(player, h, 0, mouth, now)?;
        // 7E444E 也是地面三只发射器循环的出口，落地后口部仍持续发射。
        self.emit_drake(player, h, 4, mouth, now)?;
        let d = self.drake.as_ref().unwrap();
        if now.wrapping_sub(d.start) >= h.args[1] {
            let d = self.drake.as_mut().unwrap();
            d.end = Some(now.wrapping_add(d.flight));
            d.streams.clear();
            self.set_extra(1, now, entered)?;
        } else if d.landing.is_some_and(|t| now.wrapping_sub(t) >= 0) {
            if let Some(point) = point {
                for index in 1..4 {
                    self.emit_drake(player, h, index, point, now)?;
                }
            }
        }
        Ok(())
    }
    /// 7E3DD8、7E45BB 分别为九个不重复格点和一次三排落点选择坐标。1A 携带原短整数。
    fn drake_chains(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        h: &Head,
        slot: usize,
        now: i32,
    ) -> Result<()> {
        let [x, y, _] = self.position();
        let id = self.identity();
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or(0);

        let target = self
            .control
            .target
            .and_then(|key| player.objects.action_scene().iter().find(|o| o.key == key))
            .map(|o| o.position[0]);
        let d = self.drake.as_mut().unwrap();
        if party.controller && d.points.is_empty() {
            if slot == 3 && frame >= 3 {
                let goal = target.unwrap_or_else(|| {
                    if self.control.target.is_some() {
                        GetXPos(&player.runtime)
                    } else {
                        h.args[8]
                    }
                });
                let tx = (goal + (player.runtime.damage.random_value() % 200) as i32 - 100)
                    .clamp(0, map.columns() as i32 * 16);
                d.points
                    .extend(h.args[11..14].iter().map(|off| [tx, y + off]));
                if !party.others.is_empty() {
                    party.summons.created.push(
                        SkillEffectPacket {
                            identity: id,
                            skill: 3,
                            data: (tx as u16).to_le_bytes(),
                        }
                        .message(),
                    );
                }
            } else if slot == 4 {
                let mut grid = GRID.to_vec();
                let mut bytes = [0; 36];
                for pair in bytes.chunks_exact_mut(4) {
                    let [a, b] =
                        grid.remove(player.runtime.damage.random_value() as usize % grid.len());
                    let point = [
                        x - a + 20 - (player.runtime.damage.random_value() % 40) as i32,
                        y + b + (player.runtime.damage.random_value() % 20) as i32 - 10,
                    ];
                    for (dst, n) in pair.chunks_exact_mut(2).zip(point) {
                        dst.copy_from_slice(&(n as i16).to_le_bytes());
                    }
                    d.points.push(point);
                }
                if !party.others.is_empty() {
                    party.summons.created.push(
                        SkillEffectPacket {
                            identity: id,
                            skill: 4,
                            data: bytes,
                        }
                        .message(),
                    );
                }
            }
        }
        // 7E3D13、7E3D4C 分别创建两只 B2FA40 计时器，首轮立即触发，掉帧时每轮只取一格。
        let timer = || {
            if slot == 3 {
                IntervalTimer::new(0, 1, false, true)
            } else {
                IntervalTimer::new(h.args[3], 9, false, true)
            }
        };
        if frame >= 3 && d.warned < d.points.len() && d.warning.get_or_insert_with(timer).isOnEvent(now)
        {
            let end = if slot == 3 {
                d.points.len()
            } else {
                d.warned + 1
            };
            for &[a, b] in &d.points[d.warned..end] {
                self.objects
                    .effects
                    .push(h.warning.CreateDrawOnlyObject(now, [a, b, 0], self.right)?);
            }
            d.warned = end;
        }
        if party.controller
            && frame >= 11
            && d.fired < d.points.len()
            && d.fire.get_or_insert_with(timer).isOnEvent(now)
        {
            let end = if slot == 3 {
                d.points.len()
            } else {
                d.fired + 1
            };
            let shots = d.points[d.fired..end].to_vec();
            d.fired = end;
            for [a, b] in shots {
                self.native_moving(
                    player,
                    party,
                    now,
                    &h.chain,
                    [a - h.args[9], b, h.args[10]],
                    self.right,
                    a,
                )?;
            }
        }
        let d = self.drake.as_mut().unwrap();
        if d.stage < 2 && frame >= [15, 19][d.stage as usize] {
            for o in &mut self.objects.instances {
                if o.definition.index == 30511 && !o.dead && GetZPos(o) <= 0 {
                    o.play_effect_motion(&h.objects.pull, now)?;
                }
            }
            d.stage += 1;
        } else if d.stage == 2 && frame >= 23 {
            Self::pull_chains(&mut self.objects, h, now)?;
            d.stage = 3;
        }
        Ok(())
    }

    /// 7E3270 在通知 13 收到目标时启动计时器，7E33E0 到期以召唤者为爆炸来源。
    fn advance_offering(
        &mut self,
        _player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        params: &Parameters,
    ) -> Result<()> {
        let Parameters::Offering { .. } = params else {
            return Ok(());
        };
        let Some(deadline) = self.drake.as_ref().unwrap().suicide else {
            return Ok(());
        };
        if !party.controller {
            return Ok(());
        }
        if now.wrapping_sub(deadline) < 0 {
            if let Some([x, y]) = self.drake.as_ref().unwrap().goal {
                self.move_to(
                    map,
                    [x, y, 0],
                    now.wrapping_sub(self.drake.as_ref().unwrap().start).max(0),
                    now,
                )?;
                self.drake.as_mut().unwrap().start = now;
            }
            return Ok(());
        }
        let parent = self.summon.as_ref().and_then(|s| s.source);
        self.drake.as_mut().unwrap().blast_at = parent.map(|id| (id, self.position(), self.right));
        self.hp = 0;
        self.switch(State::Down, now)
    }
}

impl Battle {
    /// 7E3F60 从当前敌方活动对象中选一次目标，7E40C2 对场景内所有祭品发送同一目标。
    pub(super) fn resolve_drake_command(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let mut blasts = Vec::new();
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            if let Some(b) = m.drake.as_mut().and_then(|d| d.blast_at.take()) {
                blasts.push(b);
            }
            if !m
                .drake
                .as_mut()
                .is_some_and(|d| std::mem::take(&mut d.issued))
            {
                continue;
            }

            let targets = player
                .objects
                .action_scene()
                .iter()
                .filter(|v| v.alive && matches!(v.key, crate::action::Key::Character(_)))
                .map(|v| [v.position[0], v.position[1]])
                .collect::<Vec<_>>();
            let goal = if targets.is_empty() {
                let [x, y, _] = player.runtime.position();
                [x, y]
            } else {
                targets[player.runtime.damage.random_value() as usize % targets.len()]
            };
            for child in &mut self.monsters {
                if child.hp <= 0 || child.acknowledged {
                    continue;
                }
                if let Some(Parameters::Offering { delay, .. }) =
                    child.data.native.as_ref().and_then(|n| n.drake.as_deref())
                {
                    let controller = child.master();
                    let d = child.drake.as_mut().unwrap();
                    d.commanded = true;
                    if controller != Some(self.roster.local) {
                        continue;
                    }
                    d.goal = Some(goal);
                    d.suicide = Some(now.wrapping_add(*delay));
                    d.start = now;
                    child.switch(State::Waiting, now)?;
                }
            }
        }
        for (parent, point, right) in blasts {
            let local = self.local_actor();
            let Some(seat) = self.roster.members.iter().position(|v| *v == Some(local)) else {
                continue;
            };
            if let Some(master) = self
                .monsters
                .iter_mut()
                .find(|m| m.identity() == parent && !m.acknowledged)
                && let Some(Parameters::Head(h)) =
                    master.data.native.as_ref().and_then(|n| n.drake.as_deref())
            {
                master.publish_stationary(
                    player,
                    &mut self.summons,
                    seat as u8,
                    self.roster.members.iter().flatten().count() > 1,
                    now,
                    parent,
                    h.blast.clone(),
                    point,
                    right.into(),
                    0,
                    false,
                )?;
            }
        }
        Ok(())
    }
}
impl Monster {
    /// 7E4134 在待机时派发到期指令，不能被同帧重选技能跳过。
    pub(super) fn drake_command_due(&self, now: i32) -> bool {
        self.drake
            .as_ref()
            .and_then(|d| d.command_at)
            .is_some_and(|t| now.wrapping_sub(t) >= 0)
    }
    /// 7E3360、7E2B80 受击后按 MOB 第六项保持主体颜色。
    pub(super) fn drake_hit_color(&mut self, attack: &AttackInfo, now: i32) {
        if (attack.weapon_damage_apply || attack.damage > 0. || attack.absolute_damage > 0)
            && let Some(Parameters::Head(h)) =
                self.data.native.as_ref().and_then(|n| n.drake.as_deref())
        {
            self.drake.as_mut().unwrap().flash_until = Some(now.wrapping_add(h.args[5]));
        }
    }
    /// AD7F30 的颜色参数 FF0000FF 按低字节为红色展开。
    pub(super) fn drake_flashing(&self, now: i32) -> bool {
        self.drake
            .as_ref()
            .and_then(|d| d.flash_until)
            .is_some_and(|t| now.wrapping_sub(t) <= 0)
    }
    /// 7E3903、7E39B4 第三个实参从 4FABBC 写到召唤阵偏移 4 的等级字节。
    pub(super) fn offering_row(&self) -> Option<(u16, u8)> {
        let Parameters::Head(h) = self.data.native.as_ref()?.drake.as_deref()? else {
            return None;
        };
        Some((1011, h.args[4].try_into().ok()?))
    }
    /// 7E4AF1 写入 +2610 表第二行的开关。
    pub(super) fn drake_attack_locked(&self, index: usize) -> bool {
        index == 1
            && self
                .drake
                .as_ref()
                .is_some_and(|d| d.other_monster || d.command_at.is_some())
    }
    /// 7E3270 的追击倍率与走路动画一起使用。
    pub(super) fn drake_charging(&self) -> bool {
        self.drake.as_ref().is_some_and(|d| d.suicide.is_some())
    }
    /// 7E4D50 只在实际角色命中后触发，独立的 Die.ani 与本体退场时钟分开。
    pub(super) fn hit_offering(&mut self, owner: u16, controller: bool, now: i32) -> Result<bool> {
        if self.hp <= 0 {
            return Ok(false);
        }
        let Some(Parameters::Offering { die, .. }) =
            self.data.native.as_ref().and_then(|n| n.drake.as_deref())
        else {
            return Ok(false);
        };
        self.objects
            .effects
            .push(die.CreateDrawOnlyObject(now, self.position(), self.right)?);
        self.drake.as_mut().unwrap().striker = Some(owner);
        if controller {
            self.hp = 1;
            self.apply_damage(
                1,
                Some(owner),
                &AttackInfo::default(),
                facing(self.right),
                0,
                now,
            )?;
        }
        Ok(true)
    }
    /// 7E3040 自身注销时只有击杀者所在席创建。收到献祭命令后不再反馈减速。
    pub(super) fn remove_offering(
        &self,
        player: &mut PlayerCharacter,
        local: u16,
        seat: u8,
        now: i32,
    ) -> Result<()> {
        if !self
            .drake
            .as_ref()
            .is_some_and(|d| d.striker == Some(local) && !d.commanded)
        {
            return Ok(());
        }
        let Some(Parameters::Offering { slower, .. }) =
            self.data.native.as_ref().and_then(|n| n.drake.as_deref())
        else {
            return Ok(());
        };
        let Some(id) = player.runtime.network_identity else {
            return Ok(());
        };
        let mut x = (player.runtime.damage.random_value() % 30) as i32;
        let z = (player.runtime.damage.random_value() % 100) as i32;
        if player.runtime.damage.random_value() % 2 == 0 {
            x = -x;
        }
        player.objects.send_child(
            id,
            passive_network(seat),
            crate::passive_object::ObjectSpawn {
                definition: slower.clone(),
                level: 0,
                master: Some(crate::action::Key::Character(id)),
            },
            [x, 0, z],
            (GetDirection(&player.runtime.resources) == MovementDirection::Right).into(),
            now,
        )?;
        Self::install_drake_slow(player, slower, now);
        Ok(())
    }
    /// 6C801B → 4770B0 的第 11 项是固定值，同一角色可以持有多份不同来源的附加。
    fn install_drake_slow(player: &mut PlayerCharacter, def: &ObjectDefinition, now: i32) {
        let a = &def.document.int_data;
        player.runtime.common_skills.append_timed_changes(
            def.index as i32,
            now,
            a[1],
            vec![crate::global::status::CreateChangeStatus(stat::MOVE_SPEED, false, a[0] as f32)],
        );
    }
}
