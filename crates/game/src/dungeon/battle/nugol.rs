//! 7EDC10 → 7EC730 与 7ECAB0。CNKingNugol 的状态号沿用 05，Custom 从 17 起算。
use crate::global::animation::{
    AnimationProc, GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind,
    SetAnimationCurrentTimeByFrame,
};
use super::*;
use crate::{particle::Emitter, particle_scene::GraphicSource};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, SummonPacket};

const APPEAR: State = State::Custom(0);
const HIDE: State = State::Custom(1);
const OUT: State = State::Custom(2);
const SPIN: State = State::Custom(3);
const RETRACT: State = State::Custom(4);
const MOVE_OUT: State = State::Custom(6);
const MOVE_SPIN: State = State::Custom(7);
const EAT: State = State::Custom(8);

pub(super) struct Parameters {
    duration: [i32; 2],
    threshold: i32,
    pub(super) speed: [i32; 2],
    probability: i32,
    count: i32,
    streams: [Arc<GraphicSource>; 6],
    needles: Vec<Projectile>,
    heal: Box<underfoot::Heal>,
}

impl Parameters {
    /// 7EB760、7EE510 取原槽，19 和 23 共用起手，20 和 24 共用循环主体。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        if id != 1085 {
            return Ok(None);
        }
        let d = mob.last("[int data]").context("CNKingNugol int data")?;
        for (state, index) in [(0, 0), (1, 1), (2, 5), (3, 6), (4, 7), (6, 5), (7, 6)] {
            custom.insert(
                state,
                motion("[etc motion]", index)?.context("CNKingNugol ETC")?,
            );
        }
        custom.insert(
            8,
            motion("[attack motion]", 0)?.context("CNKingNugol Spit")?,
        );
        let mut needles = vec![];
        for n in [1, 2, 3, 4, 6, 7, 8, 9] {
            needles.push(Projectile::load(
                pvf,
                30545,
                &format!("monster/nugol/particle/needle{n}.ptl"),
            )?);
        }
        Ok(Some(Box::new(Self {
            duration: [d.integer(0)?, d.integer(5)?],
            threshold: d.integer(2)?,
            speed: [d.integer(6)?, d.integer(7)?],
            probability: d.integer(8)?,
            count: d.integer(9)?,
            streams: [
                "bug-move-kemuri",
                "bug-move-stone1",
                "bug-move-stone2",
                "bug-twist-kaze11",
                "bug-twist-kaze12",
                "bug-twist-kaze13",
            ]
            .map(|name| crate::global::particle::CreateParticleCreater(pvf, &format!("monster/nugol/particle/{name}.ptl")))
            .into_iter()
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .ok()
            .context("CNKingNugol PTL")?,
            needles,
            heal: underfoot::Heal::load(pvf)?,
        })))
    }
}

#[derive(Default)]
pub(super) struct Instance {
    stones: AttachedLayers,
    streams: [Option<Emitter>; 6],
    underground: bool,
    pub(super) damage: i32,
    started: i32,
    previous_frame: usize,
    regeneration: Option<[i32; 2]>,
    broods: i32,
    fired: bool,
    searched: bool,
    prey: Option<[u16; 2]>,
    pull: Option<(i32, [i32; 3], i32)>,
}

impl Battle {
    /// 62F219 只向 CNKingNugol 分派。7EB2F0 在控制权和地下标志检查后立即请求消失。
    pub fn siroco_scream(&mut self, now: i32) -> Result<()> {
        self.scream_runes();
        let local = self.local_actor();
        for m in &mut self.monsters {
            // 62F24F→62F25D 按 CNSkillHuntress 分派 7F5770。目标控制权在选招时另查。
            if m.info.monster_index == 1091 && !m.acknowledged && m.active() {
                m.huntress_scream = true;
            }
            if m.nugol.as_ref().is_some_and(|s| !s.underground)
                && m.master() == Some(local)
                && m.hp > 0
                && !m.acknowledged
            {
                m.switch(HIDE, now)?;
            }
        }
        Ok(())
    }
}
impl Monster {
    /// 7EAFD0 的两次 AD9230 在普通绘制的外侧。保留 ETC 动画实例，换招不撤下也不重播。
    pub(super) fn init_nugol(&mut self, now: i32) -> Result<()> {
        self.native.sounds.push("R_B_IMAGO");
        let s = self.nugol.as_mut().unwrap();
        for (slot, layer) in [(9, -100), (8, 100)] {
            let motion = self.data.extra_motion(slot).context("CNKingNugol stones")?;
            Self::attach_layer(&mut s.stones, motion, layer, [0; 2], now)?;
        }
        Ok(())
    }

    /// 7EB011、7EB077 只在已入地下且未出土时跳过这两次绘制。
    pub fn nugol_stone(&self, back: bool) -> Option<&crate::passive_object::AttachedAnimation> {
        let s = self.nugol.as_ref()?;
        if s.underground && self.state != APPEAR {
            return None;
        }
        Some(&s.stones[usize::from(!back)].0)
    }

    /// 7EC904 和 7EDD57 在基类启动普通攻击之前改态。旋转被状态三打断时转到吐球。
    pub(super) fn nugol_state(&self, state: State) -> State {
        match state {
            State::Attack(i) => match self.data.skills[i].index {
                1 => OUT,
                2 => MOVE_OUT,
                _ => state,
            },
            State::Knockback(_) if self.nugol_spinning() && self.hp > 0 => {
                State::Attack(self.data.attack_slot(0).unwrap())
            }
            _ => state,
        }
    }

    /// 7EAED0 两个旋转阶段均接收 PTL 反射。
    pub(super) fn nugol_spinning(&self) -> bool {
        self.nugol.is_some() && matches!(self.state, SPIN | MOVE_SPIN)
    }

    /// 7EAD90、7EB100 地下暂停普通选招和按目标切换的 HP 恢复。
    pub(super) fn nugol_busy(&self) -> bool {
        self.nugol
            .as_ref()
            .is_some_and(|s| s.underground || self.state == HIDE)
    }

    /// 7ED563 和 7ED9AE 只在帧号发生变化时重置同一份命中历史。
    pub(super) fn reset_nugol_contact(&mut self, frame: usize) -> bool {
        self.nugol_spinning()
            && std::mem::replace(&mut self.nugol.as_mut().unwrap().previous_frame, frame) != frame
    }

    /// 7EAFD0 对出土石块分两遍绘制。其余层按 +104 和 +108 随状态进入退出。
    pub(super) fn enter_nugol(&mut self, previous: State, now: i32) -> Result<()> {
        let max = self.max_hp();
        let s = self.nugol.as_mut().unwrap();
        s.started = now;
        if previous == HIDE && self.state == State::Waiting {
            s.underground = true;
        }
        if previous == APPEAR {
            s.damage = 0;
            s.underground = false;
        }
        if previous == EAT {
            s.prey = None;
            s.pull = None;
        }
        match self.state {
            HIDE => {
                let base = self
                    .selected_regeneration
                    .unwrap_or(self.data.hp_regeneration);
                let rates = s.regeneration.get_or_insert_with(|| {
                    [0.15f32, 0.60]
                        .map(|r| (f64::from(base as f32) + f64::from(max) * f64::from(r)) as i32)
                });
                self.selected_regeneration = Some(rates[1]);
                self.native_layer(11, -100, [0; 2], now)?;
                self.native_layer(10, 100, [0; 2], now)?;
            }
            APPEAR => {
                if let Some(rates) = s.regeneration {
                    self.selected_regeneration = Some(rates[0]);
                }
                // 7EC89E、7EC8B3 分别调用 AD9BC0 重启前后景。
                for (stone, _) in &mut s.stones {
                    Rewind(&mut stone.clock, now)?;
                    ProcAnimation(&mut stone.clock, now)?;
                }
            }
            OUT => self.native.sounds.push("R_B_IMAGO_ATK"),
            SPIN | MOVE_SPIN => {
                self.native_layer(if self.state == SPIN { 12 } else { 13 }, 100, [0; 2], now)?;
            }
            State::Attack(i) => match self.data.skills[i].index {
                0 => self.native.sounds.push("IMAGO_STONE"),
                4 => {
                    s.fired = false;
                    s.searched = false;
                    s.prey = None;
                    s.pull = None;
                }
                _ => {}
            },
            _ => {}
        }
        // 4CB816…4CB84A 由 +488 按请求的攻击下标取 ATK。转入原生阶段后不改成 ETC 下标。
        if matches!(self.state, OUT | SPIN | MOVE_OUT | MOVE_SPIN) {
            let slot = if matches!(self.state, MOVE_OUT | MOVE_SPIN) {
                2
            } else {
                1
            };
            self.installed_attack = self.data.attack_slot(slot);
        }
        Ok(())
    }

    /// 7ECB00、7ED399、7ED6A4 将发射器直接放在世界坐标。只有移动烟尘用反向。
    fn nugol_particles(&mut self, player: &mut PlayerCharacter, now: i32) -> Result<()> {
        let spinning = self.nugol_spinning();
        let [x, y, z] = self.position();
        let s = self.nugol.as_mut().unwrap();
        if !s.underground || self.state == APPEAR {
            for (stone, _) in &mut s.stones {
                AnimationProc(&mut stone.clock, now)?;
            }
        }
        let moving = s.underground || self.state == MOVE_SPIN;
        let sources = &self.data.nugol.as_ref().unwrap().streams;
        // 独立时钟保留 PTL 频率。只更新本批的发射原点，离开阶段不回收已经发出的粒子。
        for i in [3, 4, 5, 0, 1, 2] {
            let wind = i >= 3;
            let enabled = if wind { spinning } else { moving };
            if !enabled {
                s.streams[i] = None;
                continue;
            }
            let clock = s.streams[i].get_or_insert_with(|| player.particles.emitter(now));
            let point = [x, y, z + if wind { 50 } else { 0 }];
            player.particles.emit_directed(
                &sources[i],
                clock,
                point,
                if wind { self.right } else { !self.right },
                now,
                None,
            )?;
        }
        Ok(())
    }

    /// 7ED649 的原地旋转由控制席创建，接收端只接受原 PTL 八种运动和未缩放的 Z+135。
    pub(super) fn receive_needle(
        &mut self,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        let [x, y, z] = self.position();
        if self.state != SPIN
            || p.index != 30545
            || p.motion.position != [x, y, z + 135]
            || !p.motion.right
        {
            return Ok(false);
        }
        let stats = self.attack_values();
        for shot in &self.data.nugol.as_ref().unwrap().needles {
            let yaw = shot.initial_yaw()?;
            if shot.movement(p.motion.position, true, yaw)? != p.motion {
                continue;
            }
            let o = shot.fire(
                &mut self.objects,
                now,
                p.motion.position,
                true,
                shot.lifetime().unwrap_or(-1),
                [yaw.into(), shot.pitch()],
            )?;
            o.inherit_monster(&stats);
            o.set_monster_creator(p.owner);
            o.receive_projectile(p.identity);
            return Ok(true);
        }
        Ok(false)
    }

    /// 7ED10A…7ED291 的喷吐点与原始投掷声明相同。三轴速度按动作一的八字节正文生成。
    fn spit_larvae(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        let [x, y, z] = self.position();
        let pos = [x + if self.right { 190 } else { -190 }, y, z + 127];
        for _ in 0..self.data.nugol.as_ref().unwrap().count {
            let mut packet = crate::passive_object::native_summon_packet(
                self.identity(),
                1083,
                self.team(),
                self.info.monster_level,
                pos,
                self.right,
                self.inheritance(),
                0,
            )?;
            let row = &mut packet.monsters[0];
            row.action = 1;
            row.data = summon::starfish_launch(|n| player.runtime.damage.random_value() % n);
            self.native_summons.push((false, packet));
        }
        Ok(())
    }

    /// 16h 先由公共收包检查来源和身份，再核对攻击槽与幼虫起跳参数。
    pub(super) fn permits_larva(&self, p: &SummonPacket) -> bool {
        let [row] = p.monsters.as_slice() else {
            return false;
        };
        let [x, y, z] = self.position();
        matches!(self.state,State::Attack(i) if self.data.skills[i].index==4)
            && row.direction == u8::from(self.right)
            && row.position.map(i32::from) == [x + if self.right { 190 } else { -190 }, y, z + 127]
            && row.index == 1083
            && row.level == self.info.monster_level
            && p.inherited == self.inheritance()
            && row.parameters.is_none()
            && row.factory_argument == 0
            && row.field_2d50 == 0
            && summon::valid_starfish_launch(row)
    }

    /// 7ECAB0 在公共 50D200 之前按当前时钟推进。接收席播本地 PTL，选招和创建只由控制席提交。
    pub(super) fn advance_nugol(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &[usize],
        target: Option<[i32; 3]>,
    ) -> Result<()> {
        self.nugol_particles(player, now)?;
        let max = self.max_hp();
        let data = self.data.clone();
        let p = data.nugol.as_ref().unwrap();
        let s = self.nugol.as_mut().unwrap();
        let finished = IsEnd(&self.animation);
        let controller = party.controller;
        let elapsed = now.wrapping_sub(s.started);
        if let State::Attack(i) = self.state
            && data.skills[i].index == 4
            && !s.fired
            && entered.contains(&8)
        {
            s.fired = true;
            s.broods += 1;
            self.native.sounds.push("R_B_IMAGO_OVEREAT");
            if controller {
                self.spit_larvae(player)?;
            }
            return Ok(());
        }
        if !controller {
            return Ok(());
        }
        match self.state {
            HIDE | APPEAR | RETRACT if finished => self.switch(State::Waiting, now)?,
            OUT if finished => self.switch(SPIN, now)?,
            MOVE_OUT if finished => self.switch(MOVE_SPIN, now)?,
            SPIN | MOVE_SPIN => {
                let moving = self.state == MOVE_SPIN;
                if elapsed >= p.duration[usize::from(moving)] {
                    return self.switch(RETRACT, now);
                }
                if moving {
                    if let Some(pos) = target {
                        self.follow(map, pos, dt)?;
                    }
                } else if ((player.runtime.damage.random_value() % 100) as i32) < p.probability {
                    let index = player.runtime.damage.random_value() as usize % p.needles.len();
                    let [x, y, z] = self.position();
                    self.native_moving(
                        player,
                        party,
                        now,
                        &p.needles[index],
                        [x, y, z + 135],
                        true,
                        0,
                    )?;
                }
            }
            State::Waiting if s.underground => {
                if s.damage > p.threshold {
                    self.switch(APPEAR, now)?;
                }
            }
            State::Waiting if s.prey.is_some() => {
                let mut foot = self.footprint();
                foot.position[0] += if self.right { 190 } else { -190 };
                if !map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
                    self.right = !self.right;
                }
                self.switch(EAT, now)?;
            }
            State::Waiting if self.hp < max * (4 - s.broods) / 5 => {
                self.switch(State::Attack(data.attack_slot(4).unwrap()), now)?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl Battle {
    /// 7EB840 按场景次序选择最近幼虫。7EB0D0 在对象退出时丢弃引用，只在下一次吐虫后重新扫描。
    pub(super) fn resolve_nugol(&mut self, i: usize, now: i32, controller: bool) -> Result<()> {
        let local = self.local_actor();
        let (before, rest) = self.monsters.split_at_mut(i);
        let (king, after) = rest.split_first_mut().unwrap();
        if king.hp <= 0 {
            return Ok(());
        }
        let [x, y, z] = king.position();
        let mouth = [x + if king.right { 190 } else { -190 }, y + 1, z + 127];
        let s = king.nugol.as_mut().unwrap();
        if s.searched && s.prey.is_none() {
            return Ok(());
        }
        let Some(prey) = before
            .iter_mut()
            .chain(after.iter_mut())
            .filter(|m| {
                m.info.monster_index == 1083
                    && m.hp > 0
                    && !m.acknowledged
                    && (!s.searched || Some(m.identity()) == s.prey)
            })
            .min_by_key(|m| {
                let [a, b, _] = m.position();
                (x - a).pow(2) + (y - b).pow(2)
            })
        else {
            s.prey = None;
            s.pull = None;
            return Ok(());
        };
        s.searched = true;
        s.prey = Some(prey.identity());
        if king.state != EAT || GetAnimationFrameIndex(&king.animation) != Some(8) {
            return Ok(());
        }
        // 7ECEB2 将时钟保持在吐球帧，直到幼虫抵达或超时。
        SetAnimationCurrentTimeByFrame(&mut king.animation, 8, now)?;
        let (start, from, hp) = s.pull.get_or_insert((now, [0; 3], 0));
        let elapsed = now.wrapping_sub(*start);
        if elapsed > 5000 {
            s.prey = None;
            s.pull = None;
            return Ok(());
        }
        if elapsed < 1000 {
            return Ok(());
        }
        if *hp == 0 {
            *from = prey.position();
            *hp = prey.hp;
        }
        let duration = (3.
            * (0..3)
                .map(|j| f64::from(mouth[j] - from[j]).powi(2))
                .sum::<f64>()
                .sqrt()) as i32;
        let point = std::array::from_fn(|j| {
            crate::random::interpolate_curve(
                from[j] as f32,
                mouth[j] as f32,
                elapsed - 1000,
                duration,
                false,
            ) as i32
        });
        if let Some(child) = &mut prey.summon {
            child.launch = None;
        }
        prey.set_attack_position(point);
        if prey.master() == Some(local) {
            let remain = crate::random::interpolate_range(
                *hp as f32,
                (prey.max_hp() / 5) as f32,
                elapsed - 1000,
                duration,
            ) as i32;
            prey.assign_act_hp(remain, now)?;
        }
        if (point[0] - mouth[0]).pow(2) + (point[1] - y).pow(2) < 50 * 50 && point[2] > 120 {
            s.prey = None;
            s.pull = None;
            king.native.sounds.push("R_B_IMAGO_EAT");
            if prey.master() == Some(local) {
                prey.assign_act_hp(0, now)?;
            }
            if controller {
                let data = king.data.clone();
                king.start_healing(
                    &data.nugol.as_ref().unwrap().heal,
                    king.max_hp() / 10,
                    500,
                    now,
                )?;
            }
        }
        Ok(())
    }
}
