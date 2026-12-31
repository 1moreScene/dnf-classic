//! 地下城独立构造器的受击、分段与控制端时钟。共用 13h、SET_STATE 和 17h。
use crate::global::animation::{
    AnimationSetPause, GetAniFrameNumber, GetAnimationFrameIndex, IsEnd, ProcAnimation,
    SetAnimationCurrentTimeByFrame,
};
use crate::global::object::{GetXPos, GetZPos};
use crate::global::status::IsSetActiveStatus;
use super::*;
use Breakable::*;

#[derive(Default)]
pub(in crate::passive_object) struct Mechanism {
    pub(super) seal_hp: Option<i32>,
    pub(super) wave: usize,
    pub(super) pending: usize,
    pub(super) retire: bool,
    pub(super) spawn_side: i32,
    pub(super) impact: i32,
    pub(in crate::passive_object) amount: i32,
    pub(super) started: bool,
    pub(super) occupied: bool,
    pub(super) water_bubbles: bool,
    pub(super) cycle: usize,
    pub(super) timer: Option<i32>,
    pub(super) switch: Option<bool>,
}

impl ObjectDefinition {
    /// 495ED2 的 +B8 指向基准等级，和 +A4 的最低等级分开。
    pub fn uses_basis_level(&self) -> bool {
        matches!(
            self.breakable.as_ref().map(|d| d.kind),
            Some(RollingStone | GrenselosBunker | MineTrap)
        )
    }
    /// 62E260 和 62B950 使用当前地下城等级插值，不使用 MAP 行号。
    pub fn uses_dungeon_level(&self) -> bool {
        self.uses_basis_level()
            || matches!(
                self.breakable.as_ref().map(|d| d.kind),
                Some(Bunker | SealedGateOfHellDungeon)
            )
    }
}

impl PassiveObject {
    /// 独立反应物件不用正 HP 作为 13h 的前置条件。
    pub(super) fn contact_only(&self) -> bool {
        matches!(
            self.kind(),
            Some(
                SkeletonPile
                    | Bell
                    | SeaGrass
                    | DarkFlower
                    | BookcaseTrap
                    | MineTrap
                    | MinePressure
                    | EntangleVineTrigger
                    | Chandelier
                    | ChandelierWithSwitch
                    | ChandelierWithAction
                    | HallucinationFlower
                    | VehemosWen
            )
        )
    }

    /// 62E2E8、62E367、62E39D 三对参数共用 BC7400，等级下标从零开始。
    pub(super) fn stone_parameter(&self, first: usize) -> f64 {
        let d = &self.definition.document.int_data;
        crate::random::interpolate_range(
            d[first] as f32,
            d[first + 1] as f32,
            self.level.saturating_sub(1).max(0),
            98,
        )
    }

    /// 62E0CF…62E101 给 X 轴设置与运动方向相反的加速度，由公共物理时钟一起积分。
    pub(in crate::passive_object) fn stone_acceleration(&self) -> i32 {
        let v = self.motion.velocity[0];
        if v == 0. || self.kind() != Some(RollingStone) {
            return 0;
        }
        if v > 0. { -20 } else { 20 }
    }

    /// 62E060 限速。62E650 先推进原动作，再按当前速度切换方向、暂停位与通行类型。
    pub(in crate::passive_object) fn roll(&mut self, velocity: f32, now: i32) -> Result<()> {
        let v = if velocity.abs() < 5. {
            0.
        } else {
            velocity.clamp(-1000., 1000.)
        };
        self.motion.velocity[0] = v;
        self.attack_enabled = v != 0.;
        let rolling_right = self.animation_path() != self.definition.basic.path;
        let mut clock = self.animation.as_mut().context("missing rolling stone animation")?;
        if v == 0. {
            // 62E6F7、62E70E 停在当前画面，恢复 OBJ 的禁止通行，停车不换回左滚动作。
            AnimationSetPause(clock, true, now)?;
            self.pass_type.clone_from(&self.definition.document.pass_type);
            self.stop_object_loop();
            return Ok(());
        }
        AnimationSetPause(clock, false, now)?;
        ProcAnimation(clock, now)?;
        if (v > 0.) != rolling_right {
            let reverse = GetAniFrameNumber(clock)
                - 1
                - GetAnimationFrameIndex(clock).context("missing stone frame")?;
            // 62E7EC…62E808 两份 ANI 的 IMG 帧序相反，按旧帧的逆序下标定位。
            self.switch_map_motion((v > 0.).then_some(0), now)?;
            self.scale_motion(self.definition.document.int_data[7] as f32 * 0.01)?;
            clock = self.animation.as_mut().context("missing reversed stone animation")?;
            SetAnimationCurrentTimeByFrame(clock, reverse.try_into()?, now)?;
            self.pending_frames = ProcAnimation(clock, now)?;
        }
        // 62E83F → 4A9DE0 改为 PASS ALL，62E864 → ADE170 直接以水平速率作为播放百分比。
        self.pass_type = None;
        clock.setSpeedRate(v.abs(), now)?;
        if !self.stage.looping {
            self.start_object_loop("TRAP_STONE_ROLLING_LOOP");
        }
        Ok(())
    }

    /// CNRollingStone 的 +288 → 609FE0 清除水平运动并调用 62E060，不进入普通投射物销毁。
    pub(in crate::passive_object) fn stop_on_map_collision(&mut self, now: i32) -> Result<bool> {
        if self.kind() != Some(RollingStone) {
            return Ok(false);
        }
        self.roll(0., now)?;
        Ok(true)
    }

    /// 62BDC0 的主体与门按破损状态独立选择，62BE30 只在临时受击切换门。
    pub(super) fn war_bunker(&mut self, hit: bool, now: i32) -> Result<()> {
        let (body, door) = match (self.stage.damaged, hit) {
            (false, false) => (2, 7),
            (true, false) => (4, 10),
            (false, true) => (2, 6),
            (true, true) => (4, 9),
        };
        self.switch_map_motion(Some(body), now)?;
        self.attach_slots(now, &[(door, 100)])
    }

    /// 6394F0 按层起点和步长装配灯火，620F60 在主体下方装配生成器底座。
    pub(super) fn start_mechanism(&mut self, now: i32) -> Result<()> {
        let Some(kind) = self.kind() else {
            return Ok(());
        };
        let d = &self.definition.document.int_data;
        match kind {
            RollingStone => {
                ensure!(d.len() >= 8, "incomplete rolling stone");
                let direction = d[4];
                let scale = d[7] as f32 * 0.01;
                let damage = self.stone_parameter(0) as f32;
                // 62E30F 将浮点插值写到 +5D8，62E361 把这份攻击信息装回实例。
                self.attack
                    .as_mut()
                    .context("missing rolling stone attack")?
                    .damage = damage;
                self.scale_motion(scale)?;
                self.hp = self.max_durability();
                self.roll(
                    match direction {
                        1 => -200.,
                        2 => 200.,
                        _ => 0.,
                    },
                    now,
                )?;
            }
            GrenselosBunker => {
                self.hp = self.max_durability();
                self.war_bunker(false, now)?;
            }
            LightStick => {
                let layers = (2..self.definition.document.motions.len())
                    .map(|i| (i, d[7] + (i as i32 - 2) * d[8]))
                    .collect::<Vec<_>>();
                self.attach_slots(now, &layers)?;
            }
            // 61CE36…61CEF4 依次将五个原附层挂到同一个层号，首次命中时由 +108 移除。
            DarkFlower => self.attach_slots(now, &[(0,100),(1,100),(2,100),(3,100),(4,100)])?,
            MobGenerator => self.attach_slots(now, &[(0, d[9])])?,
            Victim => self.attach_slots(now, &[(0, 0)])?,
            Spiner => {
                self.start_spiner(now)?;
            }
            TwistFootHold => self.attach_slots(now, &[(0, 0), (1, 1)])?,
            ActiveObserver | DogPost | SpiderSpawn => {
                self.team = Some(100);
            }
            _ => {}
        }
        Ok(())
    }

    /// 62EE1D、630C9A 使用 DB97C0 的同一份粒子，在物体正下方的地面发射。
    fn sea_grass_bubbles(&mut self) {
        let [x, y, _] = self.position();
        self.outputs.push((
            self.id,
            [x, y, 0],
            true,
            Command::Particle("passiveobject/mapobject/breakableobject/particle/seagrassbubble.ptl".into(), [0; 3]),
        ));
    }

    /// 62ED77 和 61CCC9 的计次动作与 61EB00 的耐久段数独立。
    pub(super) fn mechanism_contact(
        &mut self,
        kind: Breakable,
        stuck: bool,
        _positive: bool,
        source_x: i32,
        now: i32,
    ) -> Result<bool> {
        match kind {
            SeaGrass | DarkFlower => {
                let limit = if kind == SeaGrass { 3 } else { 1 };
                if self.stage.hits >= limit {
                    return Ok(true);
                }
                let slot = self.stage.hits as usize;
                self.stage.hits += 1;
                if kind == SeaGrass {
                    self.switch_map_motion(Some(slot), now)?;
                    self.stage.returning = false;
                    // 62EDC5 先卸掉旧附层，再挂上与剩余海草对应的 ETC 槽。石座没有光效。
                    if self.stage.hits < limit {
                        self.attach_slots(now, &[(4 + slot, 100)])?;
                    }
                } else {
                    self.attached.clear();
                }
                if self.stage.hits == limit {
                    self.damage_box_enabled = false;
                }
                self.script_effect(0, 1, [0, 0, 60])?;
                if kind == SeaGrass && self.master.is_none() {
                    self.sea_grass_bubbles();
                }
                Ok(true)
            }
            EventBarrier if !stuck => {
                self.class_sound("WOOD_HIT");
                Ok(false)
            }
            MobGenerator if !stuck => {
                self.class_sound("TRANSMISSION_OBJECT");
                Ok(false)
            }
            SpiderSpawn => {
                self.spider_hatch(2, now)?;
                Ok(false)
            }
            RollingStone => {
                self.stage.mechanism.impact = if source_x <= GetXPos(self) { 1 } else { -1 };
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    /// 62E570 和 62ED0F 的粒子、声音占不同的 string data 槽。
    pub(super) fn script_effect(
        &mut self,
        particle: usize,
        sound: usize,
        offset: [i32; 3],
    ) -> Result<()> {
        let d = &self.definition.document.string_data;
        if let Some(name) = d.get(particle).filter(|v| !v.is_empty()) {
            self.outputs.push((
                self.id,
                self.position(),
                true,
                Command::Particle(relative(&self.definition.owner, name)?, offset),
            ));
        }
        if let Some(name) = d.get(sound).filter(|v| !v.is_empty()) {
            self.outputs
                .push((self.id, self.position(), true, Command::Sound(name.clone())));
        }
        Ok(())
    }

    /// 62FA90、6259D0 必须让 16h 的宿主保留到召唤队列已交给战斗表。
    fn after_summons(&mut self) -> Result<()> {
        self.damage_box_enabled = false;
        if !self.remote && self.stage.mechanism.pending == 0 {
            self.destroy()
        } else {
            self.stage.mechanism.retire = true;
            Ok(())
        }
    }

    /// 4A9ED0 调用 +368。返回真表示派生回调已消费这次耐久更新。
    pub(super) fn mechanism_damage(&mut self, hp: i32, max: i32, now: i32) -> Result<bool> {
        let Some(kind) = self.kind() else {
            return Ok(false);
        };
        match kind {
            SealedGateOfHellDungeon => self.hit_seal(hp, max, now)?,
            ChandelierSwitch => {
                let threshold = self.definition.document.int_data[2];
                if hp <= threshold {
                    self.toggle_chandelier(now)?;
                }
            }
            SpiderSpawn => {
                if hp <= 0 {
                    self.after_summons()?;
                }
            }
            DogPost => {
                if hp <= 0 && !self.stage.damaged {
                    self.stage.damaged = true;
                    self.stage.mechanism.pending = 1;
                    self.after_summons()?;
                }
            }
            Victim | ActiveObserver | FreezingLuna => {
                if hp <= 0 {
                    self.destroy()?;
                }
            }
            TreeCross => {
                if hp <= 0 && !self.stage.damaged {
                    self.stage.damaged = true;
                    let sound = self
                        .definition
                        .document
                        .string_data
                        .first()
                        .filter(|s| !s.is_empty())
                        .cloned();
                    self.class_sound(sound.as_deref().unwrap_or("CROSS_CRASH"));
                    if self.definition.document.motions.is_empty() {
                        self.destroy()?;
                    } else {
                        self.emit_destroy_particle()?;
                        self.switch_map_motion(Some(0), now)?;
                        self.damage_box_enabled = false;
                    }
                }
            }
            RollingStone => {
                if hp <= 0 {
                    self.script_effect(0, 2, [0; 3])?;
                    self.destroy()?;
                } else {
                    let force = self.stage.mechanism.impact as f32
                        * 100.
                        * (self.stage.mechanism.amount as f32)
                        / self.stone_parameter(2) as f32;
                    self.roll(self.motion.velocity[0] + force, now)?;
                    let sound = self.definition.document.string_data[1].clone();
                    self.class_sound(&sound);
                }
            }
            Spiner => {
                self.class_sound("IRON_HIT");
                if hp <= 0 {
                    self.class_sound("SPINNER_BREAK");
                    self.destroy()?;
                } else if !self.remote {
                    self.device_state(3, vec![], now)?;
                }
            }
            TwistFootHold => {
                if hp <= 0 && !self.stage.damaged {
                    self.stage.damaged = true;
                    self.switch_map_motion(Some(6), now)?;
                    self.attack_enabled = false;
                    self.damage_box_enabled = false;
                }
            }
            TwoStoryBox => {
                if hp <= self.definition.document.int_data[8] && !self.stage.damaged {
                    self.stage.damaged = true;
                    self.switch_map_motion(Some(0), now)?;
                    self.map_feedback(2);
                }
                if hp <= 0 {
                    self.release_map(now)?;
                    self.destroy()?;
                }
            }
            GrenselosBunker => {
                self.class_sound("BUNKER_HIT");
                if hp <= 0 {
                    self.class_sound("BUNKER_BREAK");
                    if self.stage.has_box_monsters {
                        self.class_sound("GBN_FRIGHT");
                    }
                    self.destroy()?;
                } else {
                    if !self.stage.damaged && hp < max / 2 {
                        self.transition_particle();
                        self.stage.damaged = true;
                    }
                    self.war_bunker(false, now)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 621200 的状态二携带生成表下标，重复或越界状态不会重置时钟。
    pub(super) fn mechanism_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        if self.contact_device_state(state, args, now)? {
            return Ok(true);
        }
        match self.kind() {
            Some(Spiner) if (2..=4).contains(&state) => {
                let angle = match (state, args) {
                    (4, [a]) if (0..360).contains(a) && a % 45 == 0 => *a,
                    (2 | 3, []) => 0,
                    _ => anyhow::bail!("invalid spiner state"),
                };
                // 6307E6 的碰壁换向不写 +890，也不重置 +88C 的攻击间隔。
                if state == 4 && self.stage.mechanism.cycle != 4 {
                    self.stage.device.last = now;
                }
                self.stage.mechanism.cycle = usize::from(state);
                // 630250 只切换动作，三份 ANI 都保留攻击框。+1AC 的 750ms 计时独立于状态。
                self.stop_object_loop();
                self.switch_map_motion(usize::from(state).checked_sub(3), now)?;
                self.stage.returning = false;
                if state == 4 {
                    self.stage.mechanism.impact = angle;
                    if self.stage.mechanism.water_bubbles {
                        let [x, y, _] = self.position();
                        self.start_map_emitter([x, y, 0], now)?;
                    }
                    self.class_sound("SPINNER_ON");
                    self.start_object_loop("SPINNER_LOOP");
                    self.attach_slots(
                        now,
                        &[(
                            match angle % 180 {
                                0 => 2,
                                90 => 4,
                                _ => 3,
                            },
                            100,
                        )],
                    )?;
                }
            }
            Some(MobGenerator) if state == 2 => {
                let wave = self.stage.mechanism.wave;
                ensure!(args == [wave as i32], "invalid generator wave");
                let d = &self.definition.document.int_data;
                let offset = 11 + wave * 3;
                ensure!(d.get(offset).is_some_and(|t| *t > 0), "generator ended");
                self.stage.mechanism.pending = d[offset + 1].try_into()?;
                self.stage.device.last = now;
                self.class_sound("TRANSMISSION_SUMMON");
            }
            Some(ActiveObserver) if matches!(state, 0 | 2 | 3) && args.is_empty() => {
                ensure!(
                    state != 3 || self.stage.device.active,
                    "observer attack without windup"
                );
                self.stage.device.active = state == 2;
                if state == 2 {
                    self.class_sound("BISHOP_EYE");
                    self.switch_map_motion(Some(0), now)?;
                } else if state == 3 {
                    let d = &self.definition.document.int_data;
                    let x = GetXPos(self);
                    self.stage.device.targets = self
                        .device_targets(d[1], d[2])
                        .filter(|c| {
                            matches!(c.kind, Kind::Character(_))
                                && c.position[0] != x
                                && c.right == (c.position[0] < x)
                        })
                        .filter_map(|c| c.network)
                        .collect();
                    self.switch_map_motion(None, now)?;
                    self.attach_slots(now, &[(1, 0)])?;
                }
                self.stage.device.last = now;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 61D030 的第一阶段等待超时或场上对应怪物消失，第二阶段生成 40008 后回收栅栏。
    fn barrier(&mut self, now: i32) -> Result<()> {
        let d = &self.definition.document.int_data;
        let elapsed = now.wrapping_sub(self.stage.device.last);
        let check = d.len() > 10;
        if !self.stage.device.active {
            if elapsed < if check { d[10] } else { d[8] } {
                return Ok(());
            }
            if check
                && self
                    .scene
                    .iter()
                    .any(|c| c.alive && c.kind == Kind::Monster(d[8] as u32))
            {
                self.stage.device.last = now.wrapping_sub(d[10]).wrapping_add(3000);
                return Ok(());
            }
            self.stage.device.active = true;
            self.stage.device.last = now;
            self.switch_map_motion(Some(0), now)?;
        } else if elapsed >= d[7] && !self.remote {
            let [x, y, z] = self.position();
            self.map_child(
                40008,
                d[9],
                [x, y, z - 10],
                String::new(),
                self.motion.right.into(),
            );
            self.destroy()?;
        }
        Ok(())
    }

    /// 62FEC0、6210E0 等只在对象仍在场时推进，控制权转移保留原计数。
    pub(super) fn advance_mechanism(&mut self, now: i32) -> Result<()> {
        if !self.remote && self.stage.mechanism.retire && self.stage.mechanism.pending == 0 {
            return self.destroy();
        }
        let elapsed = now.wrapping_sub(self.stage.device.last);
        match self.kind() {
            Some(Spiner) => {
                if now.wrapping_sub(self.stage.device.reset) > 750 {
                    self.history.reset_for_attack();
                    self.stage.device.reset = now;
                }
                match self.stage.mechanism.cycle {
                    2 if self.stage.mechanism.timer.is_some_and(|t| now.wrapping_sub(t) > 500) => {
                        self.stage.mechanism.timer = Some(now);
                        if self.device_targets(200, 200).next().is_some() {
                            if !self.remote {
                                self.turn_spiner(self.position(), now)?;
                            }
                            if self.stage.mechanism.water_bubbles {
                                self.sea_grass_bubbles();
                            }
                        }
                        // 630D19 用扩展精度的 HP 比值和单精度常量比较，低耐久分支独立于范围触发。
                        if !self.remote && self.hp.is_some_and(|hp| {
                            f64::from(hp) / f64::from(self.definition.document.int_data[0]) < f64::from(0.3f32)
                        }) {
                            self.turn_spiner(self.position(), now)?;
                        }
                    }
                    3 if !self.remote && self.animation.as_ref().is_some_and(|a| IsEnd(a)) => {
                        self.turn_spiner(self.position(), now)?;
                    }
                    4 if !self.remote && elapsed > 5000 => self.stop_spiner(now)?,
                    _ => {}
                }
                // 630DF4 仅在旋转动作的当前帧为零时重启发射器，原点跟随移动中的机关。
                let [x, y, _] = self.position();
                if let Some(stream) = self.motion_emitters.first_mut() {
                    stream.enabled = self
                        .animation
                        .as_ref()
                        .is_some_and(|a| GetAnimationFrameIndex(a) == Some(0));
                    if stream.enabled {
                        crate::global::particle::RestartParticle(stream, now);
                        crate::global::particle::SetCNRDObjectParticlePos(stream, [x, y, 0]);
                    }
                }
            }
            Some(SpiderSpawn)
                if !self.remote
                    && !self.stage.mechanism.started
                    && self.device_targets(300, 300).next().is_some() =>
            {
                self.spider_hatch(3, now)?
            }
            Some(EventBarrier) => self.barrier(now)?,
            Some(MobGenerator) if !self.remote && self.stage.mechanism.pending == 0 => {
                let wave = self.stage.mechanism.wave;
                let d = &self.definition.document.int_data;
                if d.get(11 + wave * 3)
                    .is_some_and(|&ms| ms > 0 && elapsed > ms)
                    && (d[7] == 0
                        || self
                            .scene
                            .iter()
                            .filter(|c| c.alive && c.kind == Kind::Monster(d[8] as u32))
                            .count()
                            < self.map_summon_limit())
                {
                    self.device_state(2, vec![wave as i32], now)?;
                }
            }
            Some(RollingStone) if self.attack_enabled && elapsed >= 1500 => {
                self.history.reset_for_attack();
                self.stage.device.last = now;
            }
            Some(ActiveObserver) => {
                let d = &self.definition.document.int_data;
                if !self.stage.mechanism.started {
                    let facing = self
                        .device_targets(d[1], d[2])
                        .next()
                        .map(|c| c.position[0] > GetXPos(self));
                    if let Some(right) = facing {
                        self.motion.right = right;
                    }
                    self.stage.mechanism.started = true;
                }

                if GetZPos(self) > 50 {
                    self.motion.position[2] -= 10.;
                }
                if !self.remote && !self.stage.device.active && elapsed > d[3] {
                    let found = self.device_targets(d[1], d[2]).next().is_some();
                    self.stage.device.last = now;
                    if found {
                        self.device_state(2, vec![], now)?;
                    }
                }
                if self.stage.device.active
                    && self.attached.is_empty()
                    && self.animation.as_ref().is_some_and(|a| {
                        GetAnimationFrameIndex(a).is_some()
                            && GetAnimationFrameIndex(a) == GetAniFrameNumber(a).checked_sub(2)
                    })
                {
                    self.attach_slots(now, &[(2, 0)])?;
                    if let Some(shine) = self.attached.last_mut() {
                        shine.offset[0] = 20;
                    }
                }
                if !self.remote
                    && self.stage.device.active
                    && self.animation.as_ref().is_some_and(|a| IsEnd(a))
                {
                    self.device_state(3, vec![], now)?;
                    self.device_state(0, vec![], now)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 62FB80 首击在角色朝向的一侧生成两只，范围触发生成三只。两路共用 +954。
    pub(super) fn spider_hatch(&mut self, count: usize, now: i32) -> Result<()> {
        if !self.remote && !self.stage.mechanism.started {
            self.stage.mechanism.started = true;
            self.stage.mechanism.spawn_side = if self
                .scene
                .iter()
                .filter(|c| matches!(c.kind, Kind::Character(_)))
                .last()
                .is_some_and(|c| !c.right)
            {
                -25
            } else {
                25
            };
            self.stage.mechanism.pending = count;
        }
        self.switch_map_motion(Some(1), now)?;
        self.stage.returning = false;
        Ok(())
    }
}

impl ObjectWorld {
    /// 628A88 和 628ABC 使用异常表的等级参数。每个角色只在自己的控制端请求一次 0E。
    pub fn apply_observer_status(
        &mut self,
        actor: &mut crate::character::runtime::CharacterRuntime,
    ) -> Result<()> {
        use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
        for o in self
            .instances
            .iter_mut()
            .filter(|o| o.kind() == Some(ActiveObserver))
        {
            let targets = std::mem::take(&mut o.stage.device.targets);
            if !actor
                .network_identity
                .is_some_and(|id| targets.contains(&id))
            {
                continue;
            }
            let mut slot = ActiveStatus::from_id(5)?.parameters(
                &actor.resources.statuses.table,
                o.definition.document.int_data[4],
                actor.queue.object_flags,
            );
            slot.probability = 100.;
            IsSetActiveStatus(
                actor,
                &slot,
                ActiveStatusSource {
                    identity: Some(o.local_identity()),
                    ..Default::default()
                },
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("dungeon_devices_test.rs");
