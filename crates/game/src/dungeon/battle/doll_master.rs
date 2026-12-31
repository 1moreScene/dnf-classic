//! 7FABD0、7FB8C0 和 7FBEB0。施法状态 17 的参数与普通攻击槽是两张不同的表。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsSetActiveStatus, IsValidActiveStatus, ReleaseActiveStatus};
use super::*;
use crate::interval_timer::IntervalTimer;
use crate::{
    action::Key, character::active_status::ActiveStatus, passive_object::ObjectDefinition,
};
use dnf_protocol::peer::{
    MonsterMessagePacket, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
    SummonPacket,
};

pub(super) struct Parameters {
    ints: Vec<i32>,
    layers: BTreeMap<usize, Motion>,
    ground: Arc<ObjectDefinition>,
    level: i32,
    bubble: Option<Projectile>,
    field: Option<Arc<ObjectDefinition>>,
    power: Option<Arc<crate::particle_scene::GraphicSource>>,
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) cast: i32,
    pub(super) used: bool,
    buff_targets: Option<Vec<[u16; 2]>>,
    summoned: bool,
    pub(super) registered: bool,
    angle: i32,
    sound: bool,
    release: Vec<[u16; 2]>,
    stage: usize,
    // +30AD 只在构造和周期切换时改写，退出会卸下状态和动画，但保留下一轮方向。
    confuse_phase: bool,
    control: Option<Control>,
    pub(super) pending_fields: usize,
    pub(super) linked: Option<[u16; 2]>,
    scan: i32,
    buff: i32,
    pub(super) command: i32,
    pub(super) last_target: Option<[u16; 2]>,
}

struct Control {
    age: i32,
    toggle: IntervalTimer,
    drain: IntervalTimer,
    targets: Vec<[u16; 2]>,
    layers: AttachedLayers,
    captured: bool,
}

impl Parameters {
    /// 7FC5DC…7FC6C0 读取基础数值和地刺等级。7FAB10 为多格里另取混乱参数。
    pub(super) fn load(
        pvf: &Archive,
        info: &MapMonster,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Arc<Self>>> {
        let id = info.monster_index;
        let count = match id {
            37..=39 | 50094 | 56109 => 7,
            40 => 17,
            50006 => 8,
            _ => return Ok(None),
        };
        let row = mob.field("[int data]")?;
        let ints = (0..count)
            .map(|i| row.integer(i))
            .collect::<Result<Vec<_>>>()?;
        if id == 40 {
            ensure!(
                [7, 9, 11, 13].into_iter().all(|i| ints[i] > 0),
                "invalid Dogri timer"
            );
        }
        let [min, max] = mob.field("[level]")?.numbers()?;
        let ice = id == 50006;
        let level = if ice {
            1
        } else {
            crate::random::interpolate_range(
                ints[5] as f32,
                ints[6] as f32,
                i32::from(info.monster_level) - min,
                max - min,
            ) as i32
        };
        let mut layers = BTreeMap::new();
        for i in 0..mob.field("[etc motion]")?.values.len() {
            let m = motion("[etc motion]", i)?.context("missing CNDollMaster animation")?;
            if i == 0 {
                custom.insert(0, m);
            } else {
                layers.insert(i, m);
            }
        }
        let required = match id {
            40 => 8,
            37 | 39 => 3,
            _ => 2,
        };
        ensure!(
            (1..=required).all(|i| layers.contains_key(&i)),
            "incomplete CNDollMaster layers"
        );
        let bubble = match id {
            37 | 40 => Some(48010),
            39 => Some(48014),
            _ => None,
        };
        Ok(Some(Arc::new(Self {
            ints,
            layers,
            level,
            ground: ObjectDefinition::load(pvf, if ice { 30025 } else { 30069 })?.into(),
            bubble: bubble
                .map(|i| Projectile::load(pvf, i, "passiveobject/common/particle/stonebubble.ptl"))
                .transpose()?,
            power: (id == 38)
                .then(|| {
                    crate::global::particle::CreateParticleCreater(
                        pvf,
                        "common/commoneffect/particle/attackpowerup.ptl",
                    )
                })
                .transpose()?,
            field: (id == 40)
                .then(|| ObjectDefinition::load(pvf, 48013).map(Arc::new))
                .transpose()?,
        })))
    }
}

/// 7F98C0 判定石巨人登记号。7FA0F0、7FAF60 还要求同队和有效目标。
fn golem(m: &Monster, team: u16) -> bool {
    matches!(m.info.monster_index, 31..=35 | 3001)
        && m.team() == team
        && m.hp > 0
        && !m.acknowledged
        && m.active()
}

impl Monster {
    /// 7FB160…7FB6BC 各派生类只接受自己的施法参数。
    pub(super) fn permits_doll_cast(&self, cast: i32) -> bool {
        matches!(
            (self.info.monster_index, cast),
            (37..=40 | 50006, 0 | 1) | (38, 2) | (40, 3) | (37 | 40, 4) | (39, 5)
        )
    }

    /// 7FB0E0 在切换状态前复制一个整数，05 接收端不重复抽取招式。
    pub(super) fn start_doll_cast(&mut self, cast: i32, now: i32) -> Result<()> {
        self.doll_master.as_mut().unwrap().cast = cast;
        self.switch(State::Custom(0), now)
    }

    /// 7FABD0 先调用 50B180，再处理目标的丢失和重新取得。
    pub(super) fn doll_ai_mode(&mut self, target: bool, now: i32) -> Result<()> {
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now),
            4 | 5 if !target => self.change_native_ai_mode(13, now),
            13..=15 if target => self.change_native_ai_mode(4, now),
            _ => Ok(()),
        }
    }

    /// 7F98F0 以视野比例的截断值分档。召唤判定优先于各职业独立的随机分支。
    pub(super) fn choose_doll_cast(
        &mut self,
        target: [i32; 3],
        hero: Option<&PlayerCharacter>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<bool> {
        if !matches!(self.state, State::Waiting | State::Moving) {
            return Ok(false);
        }
        let id = self.info.monster_index;
        // 7FAC75 调到 CNGolemMaster 的 7F9CC0，连低血量召唤也不执行。
        if matches!(id,50094|56109) {return Ok(false);}
        let p = self.data.doll_master.as_ref().unwrap();
        let origin = self.position();
        let sight = self.sight.unwrap_or_default().max(1);
        let distance = crate::global::motion::GetDistanceObject(origin, target, false) * 100 / sight;

        let threshold = (self.max_hp() as f32 * (f64::from(p.ints[0]) * 0.01) as f32) as i32;
        let elapsed = now.wrapping_sub(self.created);
        let d = self.doll_master.as_mut().unwrap();

        let linked = d.linked.is_some();

        let mid = (11..=50).contains(&distance);
        let stoneable = hero.is_some_and(|a| !IsValidActiveStatus(&a.runtime, ActiveStatus::Stone));
        let mode = if !d.summoned && self.hp <= threshold {
            0
        } else if id == 40 && roll() % 100 < 10 && linked {
            3
        } else if id == 50006 && distance > 10 && (roll() % 100) < p.ints[7] as u32 {
            1
        } else if id != 50006 && distance > 50 && roll() % 100 < if id == 40 { 15 } else { 2 } {
            1
        } else if id == 38 && linked && roll() % 100 < 15 && elapsed - d.buff > 5000 {
            2
        } else if matches!(id, 37 | 40)
            && mid
            && matches!(self.control.target, Some(Key::Character(_)))
            && stoneable
            && roll() % 100 < 10
        {
            4
        } else if id == 39 && mid && roll() % 100 < 10 {
            5
        } else {
            return Ok(false);
        };
        if mode >= 4 {
            d.angle = crate::passive_object::projectile_direction(origin, target);
        }
        self.start_doll_cast(mode, now)?;
        match (id, mode) {
            (39 | 40, 1) => self.request_speech(24, Some(1), false),
            (38, 1) | (_, 4 | 5) => self.request_speech(24, Some(0), false),
            _ => {}
        }
        Ok(true)
    }

    /// 7F9E20、7F96D0 按施法参数重启不同的附层。退出时由 switch_at 统一卸下。
    pub(super) fn enter_doll_master(&mut self, previous: State, now: i32) -> Result<()> {
        let d = self.doll_master.as_mut().unwrap();
        if let Some(c) = d.control.take() {
            d.release.extend(c.targets);
        }
        d.sound = false;
        if matches!(self.state, State::Waiting | State::Moving)
            && !matches!(previous, State::Waiting | State::Moving)
        {
            self.native
                .sound_groups
                .extend([(0x4d5c, None), (0x4d5c, Some("DOLL_FLOAT_LOOP"))]);
        } else if matches!(self.state, State::Down | State::Knockback(_)) {
            self.native.sound_groups.push((0x4d5c, None));
        }
        let p = self.data.doll_master.as_ref().unwrap();
        if self.state == State::Custom(0) {
            d.used = false;
            if d.cast == 0 {
                d.summoned = true;
            }
            let layers: &[(usize, i32)] = if matches!(d.cast, 4 | 5) {
                &[(3, 1)]
            } else {
                &[(1, 1), (2, 3)]
            };
            for &(slot, layer) in layers {
                Self::attach_layer(&mut self.attached, &p.layers[&slot], layer, [0; 2], now)?;
            }
            self.native.sounds.push("DOLL_CAST");
        } else if let State::Attack(i) = self.state
            && self.data.skills[i].index == 2
            && p.field.is_some()
        {
            let period = p.ints[9 + d.stage.min(2) * 2];
            d.stage += 1;
            let mut layers = Vec::new();
            for (slot, layer) in [(4, 100), (8, 200)] {
                Self::attach_layer(&mut layers, &p.layers[&slot], layer, [0, 15], now)?;
            }
            d.control = Some(Control {
                age: 0,
                toggle: IntervalTimer::new(period, -1, true, true),
                drain: IntervalTimer::new(1000, -1, true, true),
                targets: vec![],
                layers,
                captured: false,
            });
            for slot in [6, 7] {
                Self::attach_layer(&mut self.attached, &p.layers[&slot], 100, [0; 2], now)?;
            }
        }
        Ok(())
    }

    /// 7F9CE0 继承阵营、来源等级和朝向，不额外创建召唤阵。
    pub(super) fn permits_doll_golem(&self, p: &SummonPacket) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        let Some(d) = &self.doll_master else {
            return false;
        };
        if self.acknowledged
            || !d.summoned
            || self.state != State::Custom(0)
            || d.cast != 0
            || d.registered
        {
            return false;
        }
        let index = self.data.doll_master.as_ref().unwrap().ints[2] as u16;
        let [x, y, z] = row.position.map(i32::from);
        let [sx, sy, _] = self.position();
        if z != 0 || (x - sx - if self.right { 75 } else { -75 }).abs() > 50 || (y - sy).abs() > 50
        {
            return false;
        }
        let Ok(mut expected) = crate::passive_object::native_summon_packet(
            self.identity(),
            index,
            self.team(),
            self.info.monster_level,
            [x, y, z],
            self.right,
            0,
            0,
        ) else {
            return false;
        };
        expected.monsters[0].identity = row.identity;
        *p == expected
    }

    /// 7F9662 指定方向零、步长十，查询失败仍保留原坐标交给 4FA3A0。
    fn rock_position(&self, map: &CNRDMap, point: [i32; 2]) -> [i32; 3] {
        let [x, y] = CNRDMap::find_position_horizontal(point, 300, 10, |x, y| {
            let mut foot = self.footprint();
            foot.position = [x, y, 0];
            map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage)
        })
        .unwrap_or(point);
        [x, y, 0]
    }

    /// 7FB6C0、7FB7C0 共用 StoneBubble.ptl，仅改本次飞行的平面角度。
    fn doll_bubble(&self, angle: i32) -> Result<Projectile> {
        let object = self
            .data
            .doll_master
            .as_ref()
            .unwrap()
            .bubble
            .as_ref()
            .context("missing doll bubble")?;
        let mut motion = object.parameters().clone();
        motion.rotation[0] = angle;
        Ok(object.with_parameters(motion))
    }

    /// 7FB8C0 只在第六帧执行一次。副本由 15、召唤包或 1D 安装结果。
    fn release_doll_cast(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let p = self.data.doll_master.clone().unwrap();
        let pos @ [x, y, z] = self.position();
        let target = self.control.target.and_then(|key| {
            player
                .objects
                .action_scene()
                .iter()
                .find(|a| a.key == key)
                .map(|a| a.position)
                .or_else(|| {
                    std::iter::once(&*player)
                        .chain(party.others.iter().copied())
                        .find(|a| a.runtime.network_identity.map(Key::Character) == Some(key))
                        .map(|a| a.runtime.position())
                })
        });
        let team = self.team();
        let d = self.doll_master.as_mut().unwrap();
        if d.used {
            return Ok(());
        }
        d.used = true;
        match d.cast {
            0 => {
                if let Some(at) = self.forward_summon_position(map) {
                    self.queue_native_summon(p.ints[2] as u16, self.info.monster_level, false, at)?;
                    self.native.sounds.push("DOLL_SUMMON");
                }
            }
            1 => {
                if let Some([tx, ty, _]) = target {
                    let at = if p.ground.index == 30025 {
                        [tx, ty, 0]
                    } else {
                        let mut delta = || (player.runtime.damage.random_value() % 180) as i32 - 90;
                        self.rock_position(map, [tx + delta(), ty + delta()])
                    };
                    self.native_stationary(
                        player,
                        party,
                        now,
                        self.identity(),
                        p.ground.clone(),
                        at,
                        self.right.into(),
                        p.level,
                        false,
                    )?;
                    if p.ground.index == 30069 {
                        self.native.sounds.push("STONE_SET");
                    }
                }
            }
            2 => {
                d.buff = now.wrapping_sub(self.created);
                let targets = party
                    .before
                    .iter()
                    .chain(party.after.iter())
                    .filter(|m| golem(m, team) && self.sees(m.position()))
                    .map(Monster::identity)
                    .collect();
                self.doll_master.as_mut().unwrap().buff_targets = Some(targets);
            }
            // 7FA240 在找到存活的石巨人后直接返回，没有调用 7F97F0。
            3 => {}
            4 | 5 => {
                let angle = target
                    .map(|t| crate::passive_object::projectile_direction(pos, t))
                    .unwrap_or(d.angle);
                let shot = self.doll_bubble(angle)?;
                self.native_moving(player, party, now, &shot, [x + 15, y, z + 55], true, 0)?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// 7FB6C0 平面方向由控制端提供，其余运动字段逐项按本地 PTL 复算。
    pub(super) fn receive_doll_bubble(
        &mut self,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        let d = self.doll_master.as_ref().unwrap();
        let yaw = p.motion.rotation[0];
        if self.state != State::Custom(0)
            || !matches!(d.cast, 4 | 5)
            || d.used
            || !(0..360).contains(&yaw)
        {
            return Ok(false);
        }
        let [x, y, z] = self.position();
        let pos = [x + 15, y, z + 55];
        let shot = self.doll_bubble(yaw.into())?;
        if shot.definition.index != u32::from(p.index) || shot.movement(pos, true, yaw)? != p.motion
        {
            return Ok(false);
        }
        let attack = self.attack_values();
        let o = shot.fire(
            &mut self.objects,
            now,
            pos,
            true,
            shot.lifetime().unwrap_or(-1),
            [yaw.into(), shot.pitch()],
        )?;
        o.inherit_monster(&attack);
        o.set_monster_creator(p.owner);
        o.receive_projectile(p.identity);
        self.doll_master.as_mut().unwrap().used = true;
        Ok(true)
    }

    /// 受击反击 48013 和指向地面的落石、冰柱共用 4FA3A0。
    pub(super) fn receive_doll_stationary(
        &mut self,
        p: &StationaryObjectPacket<0>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let params = self.data.doll_master.as_ref().unwrap();
        let d = self.doll_master.as_ref().unwrap();
        let at @ [x, y, z] = p.position.map(i32::from);
        if p.direction.initial_right() != self.right {
            return Ok(false);
        }
        if p.index == 48013
            && let Some(field) = &params.field
        {
            if at != self.position() || p.parameter != 10 {
                return Ok(false);
            }
            self.install_stationary(p, field.clone(), now)?;
        } else {
            if self.state != State::Custom(0)
                || d.cast != 1
                || d.used
                || params.ground.index != u32::from(p.index)
                || p.parameter != params.level
                || z != 0
                || !(0..map.columns() as i32 * 16).contains(&x)
                || !(0..map.rows() as i32 * 12).contains(&y)
            {
                return Ok(false);
            }
            self.install_stationary(p, params.ground.clone(), now)?;
            self.doll_master.as_mut().unwrap().used = true;
        }
        Ok(true)
    }

    /// 7F93F0 的点名通知与普通范围仇恨分开，等本次受击归属确定再取攻击者。
    pub(super) fn doll_master_hit(&mut self, now: i32) -> Result<()> {
        if self.dogri_controlling() && !self.script_protects(false) {
            self.switch(State::Waiting, now)?;
        }
        let d = self.doll_master.as_mut().unwrap();
        if d.linked.is_some()
            && now.wrapping_sub(self.created) - d.command
                > self.data.doll_master.as_ref().unwrap().ints[1]
            && let Some(Key::Character(id) | Key::Monster(id)) = self.control.recent_attacker
        {
            d.last_target = Some(id);
        }
        Ok(())
    }

    /// 7FAC7B…7FAD20 仅在 +60C 检查且施法后仍为状态零时提交跟随方向。
    pub(super) fn track_golem(&mut self, party: &PartyFrame<'_>, now: i32) {
        if !matches!(self.state, State::Waiting | State::Moving) {
            return;
        }
        let origin = self.position();
        let sight = self.sight.unwrap_or_default();
        let team = self.team();
        let mut allies = party.before.iter().chain(party.after.iter()).filter(|m| golem(m, team));
        let d = self.doll_master.as_ref().unwrap();
        let ally = if let Some(id) = d.linked {
            // 7F94D0 对已绑定对象直接比较实际视野，失效当次不重新选取。
            allies.find(|m| m.identity() == id && crate::global::motion::GetDistanceObject(origin, m.position(), false) <= sight)
        } else {
            let elapsed = now.wrapping_sub(self.created);
            if elapsed.wrapping_sub(d.scan) < 500 {
                return;
            }
            self.doll_master.as_mut().unwrap().scan = elapsed;
            // 7FA1F0 初次选择走 +46C 的可见性检查。
            allies.find(|m| self.sees(m.position()))
        };
        self.doll_master.as_mut().unwrap().linked = ally.map(Monster::identity);
        if let Some(ally) = ally
            && crate::global::motion::GetDistanceObject(origin, ally.position(), false) > sight - 30
            && let Some(kind) = self.data.attack_kinds.first()
        {
            let step = ai_mode::source_axes(origin, ally.position(), kind.ranges);
            self.redirect_walk(step);
        }
    }

    /// 7FBCB0 的普通攻击音效和 7FBEB0 的血量检测共用怪物更新时钟。
    pub(super) fn advance_doll_master(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        dt: i32,
        now: i32,
    ) -> Result<()> {
        let p = self.data.doll_master.clone().unwrap();
        if party.controller {
            for _ in 0..std::mem::take(&mut self.doll_master.as_mut().unwrap().pending_fields) {
                let field = p.field.as_ref().context("missing force field")?;
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    field.clone(),
                    self.position(),
                    self.right.into(),
                    10,
                    false,
                )?;
            }
            if self.state == State::Custom(0) && GetAnimationFrameIndex(&self.animation) == Some(6)
            {
                self.release_doll_cast(player, party, map, now)?;
            }
        }
        if let (State::Attack(i), Some(frame)) =
            (self.state, GetAnimationFrameIndex(&self.animation))
        {
            let d = self.doll_master.as_mut().unwrap();
            match (self.data.skills[i].index, frame, d.sound) {
                (0, 1, false) => {
                    self.native.sounds.push("SWING_SHORT");
                    d.sound = true;
                }
                (0, 6, true) => {
                    self.native.sounds.push("STONE_DMG");
                    d.sound = false;
                }
                (1, 3, false) => {
                    self.native.sounds.push("JEWEL_HIT");
                    d.sound = true;
                }
                _ => {}
            }
        }
        if p.field.is_none() {
            return Ok(());
        }
        if party.controller && self.dogri_controlling() && !self.script_protects(false) {
            return self.switch(State::Waiting, now);
        }
        let stage = self.doll_master.as_ref().unwrap().stage;
        if party.controller
            && !self.dogri_controlling()
            && stage < 3
            && self.hp < self.max_hp() * p.ints[8 + stage * 2] / 100
        {
            let i = self.data.attack_slot(2).context("missing Dogri Cast2")?;
            self.switch(State::Attack(i), now)?;
            self.advance_dogri(player, party, &p, 0, now)?;
        } else if self.dogri_controlling() {
            self.advance_dogri(player, party, &p, dt, now)?;
        }
        Ok(())
    }

    /// 7FB9B0 在攻击槽 2 的循环动作中保持控制，退出该动作统一释放目标层。
    pub(super) fn dogri_controlling(&self) -> bool {
        self.doll_master
            .as_ref()
            .is_some_and(|d| d.control.is_some())
    }

    /// 7FA6C0 捕获角色名单。各角色仅由本机受控实例写 HP 和 0E，观察席回放同一组动画。
    fn advance_dogri(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        p: &Parameters,
        dt: i32,
        now: i32,
    ) -> Result<()> {
        let source = self.status_source();
        let d = self.doll_master.as_mut().unwrap();
        let c = d.control.as_mut().unwrap();
        let actors = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .filter_map(|a| {
                let id = a.runtime.network_identity?;
                (id[0] == 0x111 && !a.runtime.hp.dead).then_some(id)
            });
        if !c.captured {
            c.targets = actors.collect();
            c.captured = true;
        } else {
            c.targets.retain(|id| actors.clone().any(|key| key == *id));
        }
        c.age = (c.age + dt).min(p.ints[7]);
        let r = &mut player.runtime;
        let local =
            IsMyControlObject(r) && c.targets.iter().any(|id| Some(*id) == r.network_identity);
        // 7FBF22 的扣血检查在发动判定之前，7FC249 的混乱检查在发动之后。
        if c.age > 0 && c.drain.isOnEvent(c.age) && local && r.hp.value > p.ints[16] {
            r.request_hp(r.hp.value - p.ints[16], true)?;
        }
        if c.toggle.isOnEvent(c.age) {
            d.confuse_phase = !d.confuse_phase;
            if d.confuse_phase {
                if local {
                    let mut slot = ActiveStatus::Confuse.parameters(
                        &r.resources.statuses.table,
                        15,
                        r.queue.object_flags,
                    );
                    slot.level = i32::from(self.info.monster_level) + p.ints[15];
                    slot.probability = p.ints[14] as f32;
                    IsSetActiveStatus(r, &slot, source)?;
                }
                Self::attach_layer(&mut c.layers, &p.layers[&5], 200, [0, 15], now)?;
            } else {
                if local && IsValidActiveStatus(r, ActiveStatus::Confuse) {
                    ReleaseActiveStatus(r, ActiveStatus::Confuse, true)?;
                }
                c.layers.retain(|(a, _)| a.path != p.layers[&5].body);
            }
        }
        Motion::advance_layers(&mut c.layers, now)?;
        if c.age >= p.ints[7] && party.controller {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }

    /// 7FBB00 把同一段控制动画分别锚在进入时选中的各个角色。
    pub fn dogri_layers(
        &self,
    ) -> impl Iterator<Item = ([u16; 2], &str, &CNRDAnimation, [i32; 2], bool)> {
        self.doll_master
            .iter()
            .filter_map(|d| d.control.as_ref())
            .flat_map(move |c| {
                c.targets.iter().flat_map(move |id| {
                    c.layers.iter().map(move |(a, [dx, dy])| {
                        (
                            *id,
                            a.path.as_str(),
                            &a.clock,
                            [*dx, *dy],
                            a.path == self.data.doll_master.as_ref().unwrap().layers[&5].body,
                        )
                    })
                })
            })
    }
}

impl Battle {
    /// 7FA4A3 将 EBX 清零，按包中完整名单给每个石巨人附加两种攻击力。
    fn apply_golem_buff(&mut self, i: usize, targets: &[[u16; 2]], now: i32) {
        let power = self.monsters[i]
            .data
            .doll_master
            .as_ref()
            .unwrap()
            .power
            .clone()
            .unwrap();
        for id in targets {
            if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == *id) {
                m.attach_attack_power(50, 5000, now, power.clone());
            }
        }
    }

    /// 在本帧怪物迭代结束后统一提交强化，控制端与副本共用附加处理。
    pub(super) fn finish_doll_masters(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            let Some(d) = &mut m.doll_master else {
                continue;
            };
            // 7FBAE1 退出动作同样调用 7FAA30，即使当前周期尚未到期。
            let r = &mut player.runtime;
            if IsMyControlObject(r)
                && d.release.iter().any(|v| Some(*v) == r.network_identity)
                && IsValidActiveStatus(r, ActiveStatus::Confuse)
            {
                ReleaseActiveStatus(r, ActiveStatus::Confuse, true)?;
            }
            d.release.clear();
            if let Some(ids) = d.buff_targets.take() {
                if self.roster.members.iter().flatten().count() > 1 {
                    let mut arguments = vec![ids.len().try_into()?, 50, 5000];
                    arguments.extend(ids.iter().flatten().copied().map(i32::from));
                    self.summons.created.push(
                        MonsterMessagePacket {
                            object: m.identity(),
                            controller: self.roster.local,
                            command: 2,
                            arguments,
                        }
                        .message()?,
                    );
                }
                self.apply_golem_buff(i, &ids, now);
            }
        }
        Ok(())
    }

    /// 接收端按施法、来源、阵营和对象身份逐一验证，不允许重放或重复目标。
    pub(super) fn receive_golem_buff(
        &mut self,
        p: &MonsterMessagePacket,
        now: i32,
    ) -> Result<bool> {
        let Some(i) = self.monsters.iter().position(|m| {
            m.identity() == p.object
                && m.master() == Some(p.controller)
                && m.state == State::Custom(0)
                && m.hp > 0
                && m.doll_master
                    .as_ref()
                    .is_some_and(|d| d.cast == 2 && !d.used)
        }) else {
            return Ok(false);
        };
        let [n, 50, 5000, ids @ ..] = p.arguments.as_slice() else {
            return Ok(false);
        };
        if *n < 0 || ids.len() != *n as usize * 2 {
            return Ok(false);
        }
        let team = self.monsters[i].team();
        let mut targets = vec![];
        for pair in ids.chunks_exact(2) {
            let Some(m) = self
                .monsters
                .iter()
                .find(|m| m.identity().map(i32::from) == pair && golem(m, team))
            else {
                return Ok(false);
            };
            if targets.contains(&m.identity()) {
                return Ok(false);
            }
            targets.push(m.identity());
        }
        self.monsters[i].doll_master.as_mut().unwrap().used = true;
        self.apply_golem_buff(i, &targets, now);
        Ok(true)
    }
}
