//! CNColdBoy、CNColdHeart 与 CNToy。召唤、法阵和死亡沿用房间的控制席与对象表。
use dnf_pvf::equipment::change_status as stat;
use crate::character::damage::FallKind;
use crate::global::animation::{CreateAnimation, GetAnimationFrameIndex, ProcAnimation};
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::particle_scene::{GraphicSource, ParticleScene};
use dnf_protocol::peer::{SummonCircleData, SummonPacket, WarningData};

/// CNColdHeart 是可受击的友方地图怪物，登记控制席和死亡，但不参与必杀、经验或掉落。
pub fn nonblocking_monster(id: u16) -> bool {
    cold_heart(id)
}

/// 86A4F0 注销 CNColdHeart，86A638 仅在该保护目标破坏后禁止使用复活币。
pub fn cold_heart(id: u16) -> bool {
    id == 1034
}

/// 7BE470、7BE990、7BEA80、7BEB90、7BEC80 以及四种隐藏玩具的构造分支。
pub(super) fn supported(id: u16) -> bool {
    matches!(id,1030..=1034|50080..=50083)
}

/// 86D770、86D7F0、86AC20 共用 +2CC。随机三选一由发射者决定，观察端只接受其中一枚。
pub(super) fn projectiles(
    pvf: &Archive,
    id: u16,
    slot: usize,
    mob: &Doc,
    out: &mut Vec<Throw>,
) -> Result<()> {
    let mut add = |object: Projectile, offset, after_frame| {
        out.push(Throw {
            reverse: Some(false),
            life: object.lifetime().unwrap_or(-1),
            object,
            offset,
            after_frame,
            yaw: 0,
        });
    };
    match (id, slot) {
        (1032, 1) => add(
            Projectile::linear(
                pvf,
                30419,
                mob.last("[int data]")
                    .context("missing CNToy speed")?
                    .integer(1)?,
            )?,
            [40, 0, 87],
            2,
        ),
        (1032, 2) => {
            for id in 30420..=30422 {
                add(
                    Projectile::load(pvf, id, "monster/toy/particle/toyparticle.ptl")?,
                    [40, 0, 87],
                    2,
                );
            }
        }
        (50081, 2) => add(
            Projectile::load(pvf, 30070, "monster/toy/particle/thunderbolt.ptl")?,
            [0; 3],
            5,
        ),
        _ => {}
    }
    Ok(())
}

pub(super) struct Parameters {
    values: Vec<i32>,
    lightning: i32,
    body: Option<body_hit::Parameters>,
    basis: u8,
    effects: Vec<Arc<GraphicSource>>,
}

impl Parameters {
    /// 869305…86959A 按原下标保留四种附加模板和各自数量。效果路径来自三个 456850。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        basis: i32,
        level: i32,
        mob: &Doc,
    ) -> Result<Option<Arc<Self>>> {
        if !supported(id) {
            return Ok(None);
        }
        let mut values = Vec::new();
        if let Some(row) = mob.last("[int data]") {
            for i in 0..row.values.len() {
                values.push(row.integer(i)?);
            }
        }
        // 86B266…86B2CC 只有 4、5 的插值写入 +3014。前两组写在怪物自身的攻击数据内。
        let lightning = if id == 50081 {
            let [min, max] = mob
                .last("[level]")
                .context("missing Hidden B level")?
                .numbers()?;
            ensure!(values.len() >= 6, "missing Hidden B lightning");
            crate::random::interpolate_range(
                values[4] as f32,
                values[5] as f32,
                level - min,
                max - min,
            ) as i32
        } else {
            0
        };
        let paths: &[&str] = match id {
            1030 => {
                ensure!(
                    values.len() >= 26
                        && values[13] > 0
                        && values[14] > 0
                        && values[22] > 0
                        && values[23] > 0,
                    "invalid CNColdBoy parameters"
                );
                &[
                    "monster/coldboy/particle/coldboykemuri.ptl",
                    "monster/coldboy/particle/punchkemuri.ptl",
                    "monster/coldboy/particle/dashkemuri.ptl",
                ]
            }
            50083 => {
                ensure!(values.first().is_some_and(|v| *v > 0), "missing HiddenD HP");
                &[]
            }
            1031 => {
                ensure!(values.len() >= 7, "invalid CheapToy parameters");
                &[]
            }
            1033 => {
                ensure!(values.len() >= 10, "invalid CNExpensiveToy parameters");
                &[]
            }
            1034 => &["monster/coldheart/particle/coldheartpiece.ptl"],
            _ => &[],
        };
        let effects = paths
            .iter()
            .map(|file| crate::global::particle::CreateParticleCreater(pvf, file))
            .collect::<Result<_>>()?;
        Ok(Some(Arc::new(Self {
            lightning,
            body: (id == 1031)
                .then(|| body_hit::Parameters::load(pvf, 48028, values[2], values[3], values[4]))
                .transpose()?,
            values,
            basis: basis.try_into()?,
            effects,
        })))
    }
}
#[derive(Default)]
pub(super) struct Instance {
    pub(super) body: body_hit::Tracker,
    pub(super) waves: i32,
    checked: i32,
    choice: Option<usize>,
    pending: bool,
    released: bool,
    pub(super) stage: Option<usize>,
    glow: Option<CNRDAnimation>,
    pub(super) goal: Option<[i32; 3]>,
    smoke: Option<crate::particle::Emitter>,
    attack_effect: bool,
    warning: bool,
    received_wind: usize,
    initialized: bool,
    buff: bool,
    notices: Vec<(i32, Option<usize>)>,
    aim: Option<[i32; 3]>,
    pub(super) trait_index: Option<u32>,
}

/// 867DE0 每次尝试扩大 100，未指定多个半径时只查 30。
fn point(m: &Monster, map: &CNRDMap, origin: [i32; 2], attempts: i32) -> Option<[i32; 3]> {
    let foot = m.footprint();
    (0..attempts)
        .find_map(|n| {
            crate::global::motion::SimpleMoveToNearMovablePos(origin, 30 + 100 * n, |x, y| {
                IsMovablePosCollisionObject(
                    map,
                    &crate::world::CollisionFootprint {
                        position: [x, y, 0],
                        ..foot
                    },
                    m.data.floating_height,
                    &[],
                )
            })
        })
        .map(|[x, y]| [x, y, 0])
}

impl Monster {
    /// 86ADB0 在构造 Hidden A 时由工厂参数选择一项。加值取构造时的能力，后续减抗不重复计算。
    pub(super) fn hidden_a_defense(&self, values: &mut DefenderDamageProperties) {
        let index = self.cold.as_ref().and_then(|s| s.trait_index).unwrap_or(0) as usize;
        match index {
            0..=3 => {
                values.elemental_resistance[index] += self.data.defender.elemental_resistance[index]
            }
            4 => values.defense[0] += self.data.defender.vitality as i32,
            5 => values.defense[1] += self.data.defender.spirit as i32,
            _ => {}
        }
    }

    /// 867E70 只有释放后才交给 50A220。使用登记时刻启动一次独立检查时钟。
    pub(super) fn cold_protected(&self) -> bool {
        self.info.monster_index == 1030 && self.cold.as_ref().is_some_and(|s| !s.released)
    }

    /// 868929…86894E 用附加动作三代替等待。心脏在自己的待机台座上挂 1050 层。
    pub(super) fn init_cold(&mut self, now: i32) -> Result<()> {
        self.cold.as_mut().unwrap().checked = now;
        if self.cold_protected() {
            self.set_extra(3, now, &mut Vec::new())?;
        } else if self.info.monster_index == 1034 {
            let clip = self
                .data
                .extra_motion(5)
                .context("missing CNColdHeart light")?
                .clip
                .clone();
            self.cold.as_mut().unwrap().glow = Some(CreateAnimation(clip, now)?);
            self.heart_stage(now)?;
        }
        Ok(())
    }

    /// 86A100 只在前景绘制 ETC 五。4A2510 以对象时钟往返，颜色高字节保留原整数透明度。
    pub fn heart_light(&self) -> Option<(&str, &CNRDAnimation, u8)> {
        let s = self.cold.as_ref()?;
        let glow = s.glow.as_ref()?;
        let (low, high, half) = match s.stage? {
            1 => (10, 30, 1000),
            2 => (30, 60, 500),
            3 => (50, 80, 300),
            4 => (60, 100, 100),
            _ => return None,
        };
        let elapsed = self
            .last
            .unwrap_or(self.created)
            .wrapping_sub(self.created)
            .max(0);
        let phase = crate::animation::triangle_phase(elapsed as u64, half).ok()?;
        let alpha =
            crate::random::interpolate_range(low as f32, high as f32, phase as i32, half as i32)
                as u8;
        (self.hp > 0).then_some((&self.data.extra_motion(5)?.body, glow, alpha))
    }

    /// 86A220 先按 x87 计算 5−5×HP/MAX 求阶段。+108 只取下上一个心脏层。
    fn heart_stage(&mut self, now: i32) -> Result<()> {
        if self.state == State::Down {
            return Ok(());
        }
        let stage =
            ((5. * f64::from(self.max_hp() - self.hp) / f64::from(self.max_hp())) as usize).min(4);
        let s = self.cold.as_mut().unwrap();
        if let Some(glow) = &mut s.glow {
            ProcAnimation(glow, now)?;
        }
        if s.stage != Some(stage) {
            // 86A4B6 先提示保护目标。86A2D0 只在阶段发生变化时提示剩余百分比。
            if s.stage.is_none() {
                s.notices.push((0x1055, None));
            } else {
                s.notices.push((0x1054, Some((5 - stage) * 20)));
            }
            s.stage = Some(stage);
            self.attached.retain(|(a, _)| a.layer != 1050);
            let tag = [
                "HEARTBEAT_100_LOOP",
                "HEARTBEAT_80_LOOP",
                "HEARTBEAT_60_LOOP",
                "HEARTBEAT_40_LOOP",
                "HEARTBEAT_20_LOOP",
            ][stage];
            self.native.sound_groups.push((0, Some(tag)));
        }
        if !self.attached.iter().any(|(a, _)| a.layer == 1050) {
            self.native_layer(stage, 1050, [0; 2], now)?;
        }
        Ok(())
    }

    /// 868988…868A50 在进入攻击一时计数，两席都推进，只有控制端会实际创建。
    pub(super) fn enter_cold(&mut self, previous: State, now: i32) -> Result<()> {
        let id = self.info.monster_index;
        // 86D892、6B6B49 离开本次攻击和倒地后不沿用上一次抛出者。
        if self.state != State::Damage && self.body_parameters().is_some() {
            self.cold.as_mut().unwrap().body = Default::default();
        }
        if id == 1034 {
            if self.state == State::Down {
                self.attached.retain(|(a, _)| a.layer != 1050);
            } else {
                self.heart_stage(now)?;
            }
            return Ok(());
        }
        if self.cold_protected() && self.state == State::Waiting {
            return self.set_extra(3, now, &mut Vec::new());
        }
        let slot = if let State::Attack(i) = self.state {
            Some(self.data.skills[i].index)
        } else {
            None
        };
        let protected = self.cold_protected();
        let s = self.cold.as_mut().unwrap();
        s.attack_effect = false;
        s.warning = false;
        s.received_wind = 0;
        s.aim = None;
        if id == 1032 && slot == Some(1) {
            self.native.sounds.push("NORMALTOY_ATK");
            self.native_layer(0, 100, [0; 2], now)?;
            return Ok(());
        }
        if id == 1033 {
            // 86E7C0 从 17 切到伤害状态 3 时中断。其余出口在切换主体前交付增益。
            if previous == State::Custom(0) && !matches!(self.state, State::Knockback(_)) {
                s.buff = true;
            }
            if self.state == State::Custom(0) {
                self.native.sounds.push("EXPENTOY_BUFF");
            }
            match slot {
                Some(2) => self.native.sounds.push("EXPENTOY_BUFF"),
                Some(0 | 1) => self.native.sounds.push("R_EXPENTOY_ATK"),
                _ => {}
            }
        }
        if id == 1030 {
            match slot {
                Some(1) if protected => {
                    let cap = self.data.cold.as_ref().unwrap().values[14];
                    if s.waves >= cap {
                        return Ok(());
                    }
                    let speech = (self.info.monster_unique_id as usize + s.waves as usize) % 4;
                    s.waves += 1;
                    s.pending = true;
                    if let Some(tag) = [
                        "COLDBOY_INVOKE_02",
                        "COLDBOY_INVOKE_03",
                        "COLDBOY_INVOKE_04",
                    ]
                    .get(s.waves as usize - 1)
                    {
                        self.native.sounds.push(tag);
                    }
                    self.request_speech(24, Some(speech), false);
                }
                Some(2) => {
                    self.native
                        .sounds
                        .extend(["COLDBOY_PUNCH", "COLDBOY_PUNCH_READY"]);
                    self.request_speech(24, Some(6), false);
                }
                Some(3) => {
                    self.native.sounds.push("POWER_STEP");
                    self.request_speech(24, Some(5), false);
                }
                Some(5) => {
                    self.native
                        .sounds
                        .extend(["COLDBOY_BLIZZARD", "GIGANTIC_TYPHOON_UP"]);
                    self.request_speech(24, Some(7), false);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// 867F10 与 868190 共用前方 75 的起点，普通和隐藏玩具分别使用自己的横排和斜排间距。
    fn toy_position(
        &self,
        map: &CNRDMap,
        i: i32,
        hidden: bool,
        mut roll: impl FnMut() -> u32,
    ) -> Option<[i32; 3]> {
        let [x, y, _] = self.position();
        let base = [x + if self.right { 75 } else { -75 }, y];
        let mut p = base;
        let dist = if hidden { 500 } else { 300 } + 10 * i;
        match (roll() % 10, hidden) {
            (v @ (1 | 3), _) => {
                let step = if roll() % 3 == 1 { -1 } else { 1 } * i * if hidden { 40 } else { 30 };
                p[0] += step;
                p[1] += if v == 3 { -step } else { step };
            }
            (4 | 7, false) => p[0] += dist + 400,
            (5 | 6, false) | (4 | 5, true) => p[0] += dist + 200,
            (6 | 7, true) => p[0] += dist - 150,
            (v, _) => {
                p[1] -= match (v, hidden) {
                    (8 | 2, false) | (0 | 2, true) => dist,
                    (_, true) => dist - 250,
                    _ => dist + 300,
                };
                if point(self, map, p, 1).is_none() {
                    p = base;
                }
            }
        }
        point(self, map, p, 1).or_else(|| point(self, map, [x + 75, y], 3))
    }

    /// 868107 每只普通玩具使用方式二。868375 同一轮另有同种隐藏玩具，逐只给构造器一个 0…5 的值。
    fn summon_toys(
        &mut self,
        map: &CNRDMap,
        basis: u8,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        let p = self.data.cold.clone().unwrap();
        let v = &p.values;
        let s = self.cold.as_mut().unwrap();
        let choice = *s.choice.get_or_insert_with(|| (roll() % 4) as usize);
        let wave = s.waves;
        for hidden in [false, true] {
            if hidden && wave < v[21] {
                break;
            }
            let count = if hidden { v[17 + choice] } else { v[13] };
            for i in 0..count {
                let Some(pos) = self.toy_position(map, i, hidden, &mut roll) else {
                    return Ok(());
                };
                let (id, argument) = if hidden {
                    (v[9 + choice], roll() % 6)
                } else {
                    (v[6 + (roll() % 3) as usize], 0)
                };
                let packet = crate::passive_object::native_summon_packet(
                    self.identity(),
                    id.try_into()?,
                    self.team(),
                    basis,
                    pos,
                    self.right,
                    self.inheritance(),
                    argument,
                )?;
                self.native_summons.push((!hidden, packet));
            }
        }
        Ok(())
    }

    /// 十字节 48024 仅属于普通组。原 16h 没有传递波次字段，按真实来源和登记表核对。
    pub(super) fn toy_circle(&self, data: &[u8; 10], basis: i32) -> bool {
        if self.info.monster_index != 1030 {
            return false;
        }
        let Ok(level) = u8::try_from(basis) else {
            return false;
        };
        self.data.cold.as_ref().unwrap().values[6..=8]
            .iter()
            .any(|&id| *data == SummonCircleData::base(id as u16, self.team(), level))
    }

    /// 4FAD0B 读取最终交付时的继承值。隐藏玩具没有阵，扩展字节和额外动作都为空。
    pub(super) fn permits_toy(&self, p: &SummonPacket, basis: i32) -> bool {
        let [r] = p.monsters.as_slice() else {
            return false;
        };
        if self.acknowledged
            || self.info.monster_index != 1030
            || i32::from(r.level) != basis
            || r.position[2] != 0
        {
            return false;
        }
        let v = &self.data.cold.as_ref().unwrap().values;
        let n = i32::from(r.index);
        if !(v[6..=8].contains(&n) && r.factory_argument == 0
            || v[9..=12].contains(&n) && r.factory_argument < 6)
        {
            return false;
        }
        let Ok(mut expected) = crate::passive_object::native_summon_packet(
            self.identity(),
            r.index,
            self.team(),
            r.level,
            r.position.map(i32::from),
            r.direction != 0,
            self.inheritance(),
            r.factory_argument,
        ) else {
            return false;
        };
        expected.monsters[0].identity = r.identity;
        *p == expected
    }

    /// 868B90 统计活动对象表中非敌对项和保留队伍，包含自身，不限召唤者或模板。
    fn wave_blockers(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> usize {
        let blocks = |team: u16, flags: u32| {
            (200..=204).contains(&team)
                || !crate::combat::relation::EnemyRelationContext::dungeon(
                    self.team().into(),
                    team.into(),
                    self.confused(),
                    false,
                    flags,
                )
        };
        1 + party
            .before
            .iter()
            .chain(party.after)
            .filter(|m| m.active() && !m.acknowledged && blocks(m.team(), MONSTER))
            .count()
            + std::iter::once(player)
                .chain(party.others.iter().copied())
                .filter(|p| blocks(p.runtime.combat_team(), 0x111))
                .count()
            + apcs
                .iter()
                .filter(|a| !a.acknowledged && !a.unsummoning() && blocks(a.team, 0x111))
                .count()
    }

    /// 869E6E 严格超过槽五后才检查人数，无论是否发动均重新计时。第六次进入后下次更新释放。
    pub(super) fn advance_cold(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        if id == 1034 {
            return self.heart_stage(now);
        }
        // 86AF90 第一次更新用 +1D8(0) 请求一次 HP。上限仍取通用怪物能力表。
        if id == 50083 && !std::mem::replace(&mut self.cold.as_mut().unwrap().initialized, true) {
            self.hp = self.requested_hp(self.data.cold.as_ref().unwrap().values[0], now)?;
        }
        if let State::Attack(i) = self.state {
            if id == 1032
                && self.data.skills[i].index == 1
                && GetAnimationFrameIndex(&self.animation).is_some_and(|v| v > 2)
            {
                self.attached.retain(|(a, _)| a.layer != 100);
            }
            if id == 50081
                && self.data.skills[i].index == 2
                && self.cold.as_ref().unwrap().aim.is_none()
                && let Some((_, [tx, ty, _])) = self.live_target(player, party, apcs)
            {
                let [x, y, z] = self.position();
                self.cold.as_mut().unwrap().aim = Some([tx - x, ty - y, z]);
            }
        }
        if party.controller
            && matches!(id, 1030 | 1033)
            && let State::Attack(i) = self.state
            && !std::mem::replace(&mut self.cold.as_mut().unwrap().warning, true)
        {
            match (id, self.data.skills[i].index) {
                (1030, 5) => self.blizzard(player, party, apcs, map),
                (1033, 2) => {
                    let [x, y, _] = self.position();
                    let v = &self.data.cold.as_ref().unwrap().values;
                    self.native.lotus.push(WarningData {
                        index: 30423,
                        level: 0,
                        position: [x, y, v[0]].map(|i| i as i16),
                        direction: 4,
                        speed: v[2] as i16,
                    });
                }
                _ => {}
            }
        }
        if matches!(id, 1031..=1033) {
            self.cold.as_mut().unwrap().goal = party
                .before
                .iter()
                .chain(party.after)
                .find(|m| {
                    m.info.monster_index == 1034 && m.team() != self.team() && !m.acknowledged
                })
                .map(Monster::position);
        }
        if id != 1030 {
            return Ok(());
        }
        let p = self.data.cold.clone().unwrap();
        let v = &p.values;
        let position = self.position();
        let s = self.cold.as_mut().unwrap();
        let emitter = s.smoke.get_or_insert_with(|| player.particles.emitter(now));
        player
            .particles
            .emit_directed(&p.effects[0], emitter, position, true, now, None)?;
        if !s.released {
            if s.waves >= v[14] && !s.pending {
                s.released = true;
                s.notices.push((0x128e, None));
                // 869DFE 的 +22C(24) 必须和 ACT 同时撤销实例类别及固定坐标。
                self.data.display.change_category(
                    &mut self.dynamic_display,
                    &mut self.fixed_origin,
                    position,
                    24,
                    false,
                );
                self.native.sounds.push("COLDBOY_RELEASE");
                self.request_speech(24, Some(4), false);
                if self.state == State::Waiting {
                    self.attack_motion.extra = None;
                    self.animation = CreateAnimation(self.data.idle.clip.clone(), now)?;
                    ProcAnimation(&mut self.animation, now)?;
                    self.refresh_instance_clip();
                }
            } else if party.controller && now.wrapping_sub(s.checked) > v[5] && !s.pending {
                s.checked = now;
                if self.wave_blockers(player, party, apcs) < v[16] as usize {
                    let attack = self
                        .data
                        .attack_slot(1)
                        .context("missing ColdBoy Casting")?;
                    self.switch(State::Attack(attack), now)?;
                }
            }
            if std::mem::take(&mut self.cold.as_mut().unwrap().pending) && party.controller {
                self.summon_toys(map, self.data.cold.as_ref().unwrap().basis, || {
                    player.runtime.damage.random_value()
                })?;
            }
        }
        if !self.cold_protected()
            && matches!(
                self.control.target,
                None | Some(crate::action::Key::Monster(_))
            )
            && party.controller
        {
            // 868410 在 +D4 对象表中取第一个 111h，不按距离改排。
            let target = std::iter::once(&*player)
                .chain(party.others.iter().copied())
                .chain(apcs.iter().filter(|a| !a.acknowledged).map(|a| &a.player))
                .filter_map(|actor| actor.runtime.network_identity)
                .map(crate::action::Key::Character)
                .min_by_key(|k| self.target_order.get(k).copied().unwrap_or(usize::MAX));
            self.assign_ai_target(target, now, true);
        }
        if let State::Attack(i) = self.state
            && let Some(frame) = GetAnimationFrameIndex(&self.animation)
        {
            if self.data.skills[i].index == 5 && frame > 2 {
                self.blizzard_wind(player, party, apcs, map, now);
            }
            let effect = match self.data.skills[i].index {
                2 if frame > 6 => Some((1, position)),
                3 if frame > 2 => Some((2, [position[0], position[1] + 80, position[2]])),
                _ => None,
            };
            if let Some((k, pos)) = effect
                && !std::mem::replace(&mut self.cold.as_mut().unwrap().attack_effect, true)
            {
                let mut clock = player.particles.emitter(now);
                player
                    .particles
                    .emit_directed(&p.effects[k], &mut clock, pos, true, now, None)?;
            }
        }
        Ok(())
    }

    /// 86DA58 取 0、1 两项交给 +4B0，沿当前朝向积分。
    pub(super) fn start_toy_slide(&mut self) -> Result<()> {
        let v = &self.data.cold.as_ref().unwrap().values;
        self.start_horizontal_slide(self.right, v[0], -v[1])
    }

    /// 86E530 至 86E767 只有普通玩具 1031 的构造器提供此次身体攻击的参数。
    pub(super) fn body_parameters(&self) -> Option<&body_hit::Parameters> {
        self.data.cold.as_ref()?.body.as_ref()
    }

    /// 86E490 攻击中收到状态三，改入状态四的倒地参数。
    pub(super) fn toy_fall(&self) -> Option<Vec<i32>> {
        if self.info.monster_index != 1031 || !matches!(self.state, State::Attack(_)) {
            return None;
        }
        let v = &self.data.cold.as_ref()?.values;
        Some(FallKind::Power.impact(v[5], v[6]))
    }

    /// 86AD07…86AD35 首次锁定的是目标相对偏移。+2CC 在最后发射时才叠加本体位置。
    pub(super) fn hidden_b_shot(&self) -> Option<([i32; 3], i32)> {
        let [dx, dy, dz] = self.cold.as_ref()?.aim?;
        let [x, y, z] = self.position();
        Some(([x + dx, y + dy, z + dz], self.data.cold.as_ref()?.lightning))
    }

    /// 869A78…869C37。每个可见角色独立抽取七次，25、50 两个等值分支都不取反。
    fn blizzard(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
    ) {
        let v = &self.data.cold.as_ref().unwrap().values;
        for (_, [x, y, z]) in self.visible_enemies_by_flags(player, party, apcs, 0x111) {
            let mut roll = |n: i32| (player.runtime.damage.random_value() % n as u32) as i32;
            for _ in 0..v[25] {
                let mut dx = roll(v[22]) - roll(40);
                let mut dy = roll(v[23]) - roll(30);
                let quadrant = roll(100);
                if quadrant < 25 || (26..50).contains(&quadrant) {
                    dx = -dx;
                }
                if quadrant < 25 || (51..75).contains(&quadrant) {
                    dy = -dy;
                }
                let _ = roll(1);
                let pos = [x + dx, y + dy, z + 100 + roll(200)];
                let mut foot = self.footprint();
                foot.position = [pos[0], pos[1], 0];
                if IsMovablePosCollisionObject(map, &foot, self.data.floating_height, &[]) {
                    self.native.lotus.push(WarningData {
                        index: 30510,
                        level: 0,
                        position: pos.map(|i| i as i16),
                        direction: u8::from(self.right),
                        speed: v[24] as i16,
                    });
                }
            }
        }
    }

    /// 869C70 对 111h 对象逐一登记风力，868C90 先看纵向距离，超出 100 时向上或下吹。
    fn blizzard_wind(
        &mut self,
        player: &PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
    ) {
        let [bx, by, _] = self.position();
        for actor in std::iter::once(player)
            .chain(party.others.iter().copied())
            .chain(apcs.iter().filter(|a| !a.acknowledged).map(|a| &a.player))
        {
            let Some(key) = actor.runtime.network_identity else {
                continue;
            };
            let [x, y, _] = actor.runtime.position();
            let (velocity, point, probe, speed) = if y < by - 100 {
                ([0., -3.], [x, y - 100], [x + 200, y - 100], 500)
            } else if y > by + 100 {
                ([0., 3.], [x, y + 100], [x + 200, y + 100], 700)
            } else {
                let check = [x + if self.right { 200 } else { -200 }, y + 10];
                if x >= bx {
                    ([5., 0.], [x + 200, y], check, 700)
                } else {
                    ([-5., 0.], [x - 200, y], check, 500)
                }
            };
            if !party.winds.push_actor(
                self.identity(),
                self.attack_motion.started,
                key,
                velocity,
                now,
            ) || !party.controller
            {
                continue;
            }
            let mut foot = self.footprint();
            foot.position = [probe[0], probe[1], 0];
            let [px, py] =
                if IsMovablePosCollisionObject(map, &foot, self.data.floating_height, &[]) {
                    point
                } else {
                    [x, y]
                };
            self.native.lotus.push(WarningData {
                index: 48053,
                level: 5,
                position: [px as i16, py as i16, 400],
                direction: 4,
                speed,
            });
        }
    }

    /// 86E933 以预警模式二在脚下放置投弹。869C0C 以模式一在目标周围落冰，子对象高度独立。
    pub(super) fn cold_warning(
        &self,
        data: WarningData,
        right: bool,
        owner: [u16; 2],
        identity: [u16; 2],
    ) -> dnf_protocol::peer::StationaryObjectPacket<24> {
        let [x, y, _] = data.position;
        dnf_protocol::peer::StationaryObjectPacket {
            owner: Some(owner),
            identity,
            index: 48012,
            parameter: if self.info.monster_index == 1033 || data.index == 48053 {
                2
            } else {
                1
            },
            position: [x, y, 0],
            direction: right.into(),
            data: data.encode(),
        }
    }

    /// 同一暴风雪先发 30510 的预警，帧 3 起追加 48053。两种数量互不占用。
    pub(super) fn accepts_cold_warning(&self, data: WarningData, actors: usize) -> bool {
        let count = if data.index == 48053 {
            self.cold.as_ref().unwrap().received_wind
        } else {
            usize::from(self.native.received_warning)
        };
        count < self.cold_warning_limit(data, actors)
    }

    /// 只在物件登记成功后消耗次数。
    pub(super) fn receive_cold_warning(&mut self, index: u16) {
        if index == 48053 {
            self.cold.as_mut().unwrap().received_wind += 1;
        } else {
            self.native.received_warning += 1;
        }
    }

    /// 两个攻击的控制席都只发一组。接收席匹配当前槽、原始 MOB、已接收数量与报文中的创建方向。
    pub(super) fn cold_warning_limit(&self, data: WarningData, actors: usize) -> usize {
        let State::Attack(i) = self.state else {
            return 0;
        };
        let v = &self.data.cold.as_ref().unwrap().values;
        let [x, y, z] = data.position.map(i32::from);
        if self.info.monster_index == 1030
            && self.data.skills[i].index == 5
            && data.index == 48053
            && data.direction == 4
            && data.level == 5
            && z == 400
            && matches!(data.speed, 500 | 700)
        {
            return actors;
        }
        if data.level != 0 {
            return 0;
        }
        match (
            self.info.monster_index,
            self.data.skills[i].index,
            data.index,
        ) {
            (1030, 5, 30510)
                if data.direction == u8::from(self.right)
                    && i32::from(data.speed) == v[24]
                    && z >= 100 =>
            {
                actors * v[25] as usize
            }
            (1033, 2, 30423)
                if data.direction == 4
                    && i32::from(data.speed) == v[2]
                    && z == v[0]
                    && self.position()[..2] == [x, y] =>
            {
                1
            }
            _ => 0,
        }
    }

    /// 867CE0 与四种隐藏玩具先走 50B180，86DCF0 后走并把跟随召唤者的 24 改回 13。
    pub(super) fn cold_mode(
        &mut self,
        target: bool,
        now: i32,
        draw: impl Fn() -> u32,
    ) -> Result<()> {
        let ordinary = matches!(self.info.monster_index, 1031..=1033);
        if !ordinary {
            self.advance_native_ai_mode_base(target, now)?;
        }
        match self.native_ai_mode.mode {
            0 => self.initialize_native_ai_mode(now)?,
            4 | 5 if !target => self.change_native_ai_mode(13, now)?,
            13..=15 if target => {
                self.change_native_ai_mode(4, now)?;
                // 867D7E、86A730、86A980、86AA90、86ABB0 只在切入追击的一次抽样。
                if !ordinary && draw() % 100 < 70 {
                    self.native.sounds.push(match self.info.monster_index {
                        50080 => "HIDDEN_A",
                        50081 => "HIDDEN_B",
                        50082 => "HIDDEN_C",
                        50083 => "HIDDEN_D",
                        _ => "COLDBOY_APPEAR",
                    });
                }
            }
            _ => {}
        }
        if ordinary {
            self.advance_native_ai_mode_base(target, now)?;
            if self.native_ai_mode.mode == 24 {
                self.change_native_ai_mode(13, now)?;
            }
            // 86DE00 分别在 4 与 13 的待机状态掷一次。自定义状态 17 由原设置状态包重放。
            if self.info.monster_index == 1033
                && matches!(self.native_ai_mode.mode, 4 | 13)
                && self.state == State::Waiting
                && (draw() % 100) < self.data.cold.as_ref().unwrap().values[9] as u32
            {
                self.switch(State::Custom(0), now)?;
            }
        }
        Ok(())
    }
}

impl crate::passive_object::EraserRemoval {
    /// 6D15E7 和 6D16C5 的 +8 共用 408580 地面距离，半径边界不计入。
    fn includes(&self, origin: i32, team: i32, position: [i32; 3]) -> bool {
        team != self.team.unwrap_or(origin)
            && crate::global::motion::GetDistanceObject(position, self.position, false) < self.radius
    }
}

impl Battle {
    /// B2EB90 的编号和 401CD0 唯一的百分比参数。取出后 UI 重绘不再重复触发。
    pub fn take_cold_notices(&mut self) -> impl Iterator<Item = (i32, Option<usize>)> + '_ {
        self.monsters
            .iter_mut()
            .filter_map(|m| m.cold.as_mut())
            .flat_map(|s| s.notices.drain(..))
    }

    /// 86E050 遍历同队 407h、408h。EBX=1 对四组百分比同时有效，+44 传零，槽 4 读取后被覆盖。
    pub(super) fn expensive_toy_buff(&mut self, i: usize) {
        let caster = &mut self.monsters[i];
        if !std::mem::take(&mut caster.cold.as_mut().unwrap().buff) {
            return;
        }
        let team = caster.team();
        let pos = caster.position();
        let source = crate::action::Key::Monster(caster.identity());
        let p = caster.data.cold.clone().unwrap();
        let v = &p.values;
        for target in &mut self.monsters {
            if !matches!(target.info.monster_index, 1031 | 1032)
                || target.team() != team
                || target.acknowledged
                || target.hp <= 0
                || crate::global::motion::GetDistanceObject(pos, target.position(), false) >= v[3]
            {
                continue;
            }
            // 86E0AC 最后一项再次取 6。单个来源重复施法时以新组替换原组。
            let changes = [(stat::STRENGTH, 5), (stat::VITALITY, 6), (stat::ATTACK_SPEED, 7), (stat::MOVE_SPEED, 6)].map(|(kind, k)| {
                crate::global::status::CreateChangeStatus(kind, true, v[k] as f32)
            });
            target
                .act_attributes
                .get_or_insert_with(Default::default)
                .set_native_change(source, changes.to_vec());
        }
    }

    /// 6D1534 的控制判断只看橡皮擦。观察席执行第二次范围查询，等待发射席的 17h。
    pub(super) fn resolve_erasers(
        &mut self,
        i: usize,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        mut map: Option<&mut ObjectWorld>,
        now: i32,
    ) -> Result<()> {
        let origin = i32::from(self.monsters[i].team());
        let events = std::mem::take(&mut self.monsters[i].objects.erasers);
        for event in events {
            let mut triggered = event.triggered;
            // 4ABA62 → 4A5DD0(1) 允许销毁异席物件。观察席只登记此次范围内的实际实例号。
            let mut erase = |object: &crate::passive_object::PassiveObject, team: i32| {
                if object.dead
                    || !event.includes(origin, object.team.unwrap_or(team), object.position())
                {
                    return false;
                }
                triggered = true;
                if let Some(net) = event.remote_network {
                    if let Some(id) = object.peer_id
                        && id[0] != net
                    {
                        self.summons.eraser_targets.insert((net, id, object.id));
                    }
                    return false;
                }
                if !object.isMyControlObject()
                    && let Some(id) = object.peer_id
                {
                    if self.consumed_objects.contains(&id) {
                        return false;
                    }
                    self.consumed_objects.push(id);
                    self.summons
                        .removed
                        .push(dnf_protocol::peer::DestroyObjectPacket(id).message());
                }
                true
            };
            // 队友表在战斗更新后由 apply_consumed_objects 取可写引用，同帧按完整身份移除。
            for actor in others {
                for o in &actor.objects.instances {
                    erase(o, actor.runtime.combat_team().into());
                }
            }
            let mut scan = |world: &mut ObjectWorld, team: i32| -> Result<()> {
                for o in &mut world.instances {
                    if erase(o, team) {
                        o.destroy()?;
                    }
                }
                Ok(())
            };
            scan(
                &mut player.objects,
                player.runtime.combat_team().into(),
            )?;
            if let Some(world) = map.as_deref_mut() {
                scan(world, 200)?;
            }
            for apc in &mut self.apcs {
                scan(&mut apc.player.objects, apc.team.into())?;
            }
            for m in &mut self.monsters {
                let team = m.team();
                scan(&mut m.objects, team.into())?;
            }
            if triggered {
                for clip in &event.clips[1..] {
                    self.monsters[i].objects.effects.push(clip.CreateDrawOnlyObject(
                        now,
                        event.position,
                        event.right,
                    )?);
                }
            }
        }
        Ok(())
    }

    /// 17h 可与橡皮擦注销连续到达。只有这枚橡皮擦的发射席能删除本次范围内的异队物件。
    pub fn receive_eraser_removal<'a>(
        &mut self,
        sender: u16,
        id: [u16; 2],
        players: impl Iterator<Item = &'a mut PlayerCharacter>,
        map: Option<&mut ObjectWorld>,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(false);
        };
        let net = dnf_protocol::peer::passive_network(seat as u8);
        if sender == self.roster.local || id[0] == net {
            return Ok(false);
        }
        // 13h 或橡皮擦自身的 17h 先到，但下一次世界清扫尚未开始。
        let mut pending = false;
        for m in &mut self.monsters {
            if m.objects
                .instances
                .iter()
                .any(|o| o.dead && o.erases_objects() && o.peer_id.is_some_and(|key| key[0] == net))
            {
                m.objects.collect_outputs();
            }
            pending |= m
                .objects
                .erasers
                .iter()
                .any(|e| e.remote_network == Some(net));
        }
        if !pending && self.summons.eraser_targets.is_empty() {
            return Ok(false);
        }
        let mut actors = players
            .map(|p| (&mut p.objects, i32::from(p.runtime.combat_team())))
            .chain(map.map(|w| (w, 200)))
            .chain(
                self.apcs
                    .iter_mut()
                    .map(|a| (&mut a.player.objects, i32::from(a.team))),
            );
        let external =
            actors.find(|(w, _)| w.instances.iter().any(|o| !o.dead && o.peer_id == Some(id)));
        let Some((instance, team, position)) = external
            .as_ref()
            .map(|(world, team)| (&**world, *team))
            .into_iter()
            .chain(
                self.monsters
                    .iter()
                    .map(|m| (&m.objects, i32::from(m.team()))),
            )
            .find_map(|(w, team)| {
                w.instances
                    .iter()
                    .find(|o| !o.dead && o.peer_id == Some(id))
                    .map(|o| (o.id, o.team.unwrap_or(team), o.position()))
            })
        else {
            return Ok(false);
        };
        let confirmed = self.summons.eraser_targets.remove(&(net, id, instance));
        if !confirmed {
            let mut found = false;
            for m in &mut self.monsters {
                let origin = i32::from(m.team());
                for event in &mut m.objects.erasers {
                    if event.remote_network == Some(net) && event.includes(origin, team, position) {
                        event.triggered = true;
                        found = true;
                    }
                }
            }
            if !found {
                return Ok(false);
            }
        }
        if let Some((world, _)) = external {
            return world.receive_forced_removal(id, |o| o.id == instance);
        }
        for m in &mut self.monsters {
            if m.objects.receive_forced_removal(id, |o| o.id == instance)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 86A4F0 → 51D490。每席只给自己控制、同队且存活的角色、APC 与怪物请求零 HP。
    pub(super) fn team_defeat(&mut self, team: u16, player: &mut PlayerCharacter) -> Result<()> {
        let local = self.local_actor();
        if player.runtime.combat_team() == team
            && IsMyControlObject(&player.runtime)
            && !player.runtime.hp.dead
        {
            player.runtime.request_hp(0, true)?;
        }
        for a in &mut self.apcs {
            if a.team == team
                && !a.acknowledged
                && IsMyControlObject(&a.player.runtime)
                && !a.player.runtime.hp.dead
            {
                a.player.runtime.request_hp(0, true)?;
                a.killer = Some(u16::MAX);
            }
        }
        for m in &mut self.monsters {
            if m.team() == team
                && m.active()
                && !m.acknowledged
                && m.hp > 0
                && m.master() == Some(local)
            {
                m.control.pending_sweep = Some(death::Sweep::Script);
                m.finish_sweep()?;
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 86A564 的心脏碎片只在本体注销时提交一次，脱离台座后独立播放。
    pub(super) fn remove_heart(&mut self, scene: &mut ParticleScene, now: i32) {
        self.native.sound_groups.push((0, None));
        self.cold.as_mut().unwrap().notices.push((0x1056, None));
        scene.emit_at_position(
            &self.data.cold.as_ref().unwrap().effects[0],
            self.position(),
            true,
            now,
        );
    }
}
