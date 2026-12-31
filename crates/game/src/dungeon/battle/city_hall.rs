//! 7C4D57 → 7C0580，CNCityHallGateMonster 的状态八和本体移除共用 8743C0。
use super::*;
use crate::particle_scene::GraphicSource;
use dnf_protocol::peer::{SummonMonster, SummonPacket};

pub(super) struct Parameters {
    index: u16,
    interval: i32,
    jitter: i32,
    limit: usize,
    threshold: i32,
    fast_interval: i32,
    fast_limit: usize,
    counts: [usize; 6],
    debris: Arc<GraphicSource>,
}

impl Parameters {
    /// 874691…874714 读前七项，874ACA…874B2B 按存活时钟选择后六项。
    pub(super) fn load(pvf: &Archive, mob: &Doc, id: u16) -> Result<Option<Self>> {
        if id != 1093 {
            return Ok(None);
        }
        let [
            index,
            interval,
            jitter,
            limit,
            threshold,
            fast_interval,
            fast_limit,
            a,
            b,
            c,
            d,
            e,
            f,
        ] = mob
            .last("[int data]")
            .context("missing CNCityHallGateMonster parameters")?
            .numbers()?;
        ensure!(jitter > 0, "invalid city hall interval");
        Ok(Some(Self {
            index: index.try_into()?,
            interval,
            jitter,
            limit: limit.try_into()?,
            threshold,
            fast_interval,
            fast_limit: fast_limit.try_into()?,
            counts: [
                a.try_into()?,
                b.try_into()?,
                c.try_into()?,
                d.try_into()?,
                e.try_into()?,
                f.try_into()?,
            ],
            debris: crate::global::particle::CreateParticleCreater(pvf, "monster/cityhallgate/particle/destroy.ptl")?,
        }))
    }

    /// 874ACA 的五次有符号比较为严格小于，边界当帧进入下一档。
    pub(super) fn removal_count(&self, age: i32) -> usize {
        self.counts[[8000, 11000, 14000, 17000, 20000].partition_point(|&end| age >= end)]
    }
}

pub(super) struct Instance {
    last: i32,
    offset: i32,
    normal: usize,
    fast: usize,
    accelerated: bool,
    pub(super) leaving_attack: bool,
    after_death: usize,
    damage_at: Option<i32>,
    voiced: bool,
}

impl Instance {
    /// 地图登记 4954EE 之后的首次 8742C8 只重启召唤计时，不回拨本体寿命。
    pub(super) fn begin_summoning(&mut self, now: i32) {
        self.last = now;
    }

    /// 8745F0 清两份计数，8742C8 在初始阶段启动第一次召唤计时。
    pub(super) fn new(now: i32) -> Self {
        Self {
            last: now,
            offset: 0,
            normal: 0,
            fast: 0,
            accelerated: false,
            leaving_attack: false,
            after_death: 0,
            damage_at: None,
            voiced: false,
        }
    }
}

impl Monster {
    /// 从怪物工厂取模板，不依据房间或贴图判断派生类。
    pub(super) fn hall(&self) -> Option<&Parameters> {
        self.data.native.as_ref()?.hall.as_ref()
    }

    /// 8744C0 先安装新动作，随后按旧状态检查退出。被击中断也执行一次。
    pub(super) fn city_hall_state(&mut self, previous: State, now: i32) -> Result<()> {
        if matches!(self.state, State::Attack(_)) {
            self.native_layer(1, 100, [0, 0], now)?;
        }
        if matches!(previous, State::Attack(_)) {
            let s = self
                .native
                .hall
                .as_mut()
                .context("missing city hall instance")?;
            s.leaving_attack = true;
            s.last = now;
        }
        let s = self
            .native
            .hall
            .as_mut()
            .context("missing city hall instance")?;
        if matches!(self.state, State::Knockback(_)) {
            s.damage_at = Some(now);
        }
        // 8745BC 与 87480C 的受击时钟独立于主体换动作。
        if s.damage_at.is_some_and(|at| now.wrapping_sub(at) < 200) {
            self.native_layer(2, -100, [97, 21], now)?;
            self.native_layer(3, -100, [97, 21], now)?;
        }
        Ok(())
    }

    /// 874922…874A86 先检查本帧间隔，再以最大生命百分比更新下帧的快速分支。
    pub(super) fn advance_city_hall(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let p = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.hall.as_ref())
            .context("missing city hall")?;
        let s = self
            .native
            .hall
            .as_mut()
            .context("missing city hall instance")?;
        // 87471A 写入 +2698。50B54C 取得 +2430 目标后播放一次并清空声音名。
        if self.control.target.is_some() && !s.voiced {
            player.runtime.resources.play("R_DOOR_VOICE");
            s.voiced = true;
        }
        let age = now.wrapping_sub(s.last);
        let ready = if s.accelerated {
            if age > p.fast_interval && s.fast >= p.fast_limit {
                s.accelerated = false;
            }
            age > p.fast_interval && s.fast < p.fast_limit
        } else {
            age > p.interval + s.offset && s.normal < p.limit
        };
        if ready {
            let attack = self
                .data
                .attack_slot(0)
                .context("missing city hall attack")?;
            self.switch(State::Attack(attack), now)?;
        }
        Ok(())
    }

    /// 874770 强制朝右。874A3F 在本帧动作判定之后检查血量，攻击过程中也可切换计数。
    pub(super) fn finish_city_hall_frame(&mut self, now: i32) {
        if let Some(s) = &mut self.native.hall
            && s.damage_at.is_some_and(|at| now.wrapping_sub(at) >= 200)
        {
            s.damage_at = None;
            self.attached.retain(|(layer, _)| layer.layer != -100);
        }
        self.right = true;
        let maximum = self.max_hp();
        if let Some(p) = self.data.native.as_ref().and_then(|n| n.hall.as_ref())
            && let Some(s) = &mut self.native.hall
            && self.hp < maximum.wrapping_mul(p.threshold) / 100
            && s.fast < p.fast_limit
        {
            s.accelerated = true;
        }
    }

    /// 874833、87486A 的 AD7F30 作用于受击的两份背景层，主体和出怪动作不变色。
    pub fn attached_color(&self, clock: &CNRDAnimation) -> Option<[u8; 4]> {
        self.native.hall.as_ref()?.damage_at?;
        self.attached
            .iter()
            .any(|(layer, _)| layer.layer == -100 && crate::global::animation::IsSameAni(clock, &layer.clock))
            .then_some([0x50, 0, 0x50, 0xff])
    }

    /// 4FAD0B…4FAD41 取当前力量和智力的较大值，发送有符号短整数。
    pub(super) fn inheritance(&self) -> i16 {
        let stats = self.attack_values();
        stats.strength.max(stats.intelligence).max(-1500.) as i32 as i16
    }

    /// 8743E8…874498 复用来源队伍和等级。位移、出生动作和轴方向分别写入 16h。
    fn thief(&self, identity: [u16; 2], data: Vec<u8>) -> Result<SummonPacket> {
        let [x, y, _] = self.position();
        Ok(SummonPacket {
            channel: false,
            source: self.identity(),
            inherited: self.inheritance(),
            team: self.team(),
            monsters: vec![SummonMonster {
                index: self.hall().context("missing city hall")?.index,
                level: self.info.monster_level,
                identity,
                position: [(x + 11).try_into()?, (y + 25).try_into()?, 0],
                direction: 1,
                action: 1,
                data,
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        })
    }

    /// 87440A 三次独立随机，接收端只检查参数而不重新取样。
    pub(super) fn city_hall_packet(&self, player: &mut PlayerCharacter) -> Result<SummonPacket> {
        let mut roll = |n| (player.runtime.damage.random_value() % n) as i16;
        let mut data = Vec::with_capacity(8);
        for v in [roll(300) - 100, roll(300) + 10, 20] {
            data.extend(v.to_le_bytes());
        }
        data.extend([1 - roll(2) as u8, 3]);
        self.thief([u16::MAX; 2], data)
    }

    /// 945597 的来源核验。跨频道的 38 和 16 可能先后抵达，仍须匹配专用模板、坐标、跳跃和上限。
    pub(super) fn permits_city_hall(&self, packet: &SummonPacket) -> bool {
        let (Some(p), Some(s), [row]) =
            (self.hall(), &self.native.hall, packet.monsters.as_slice())
        else {
            return false;
        };
        let [a, b, c, d, 20, 0, 0..=1, 3] = row.data[..] else {
            return false;
        };
        // 退出攻击的最后一只可以和击毁同帧。接收端不以本机时钟重算控制端选择的档位。
        let allowed = if self.hp <= 0 || self.acknowledged {
            let extra = usize::from(s.normal + s.fast < p.limit + p.fast_limit);
            s.after_death < p.counts.iter().copied().max().unwrap_or_default() + extra
        } else {
            s.normal + s.fast < p.limit + p.fast_limit
        };
        allowed
            && (-100..200).contains(&i16::from_le_bytes([a, b]))
            && (10..310).contains(&i16::from_le_bytes([c, d]))
            && self
                .thief(row.identity, row.data.clone())
                .is_ok_and(|expected| expected == *packet)
    }

    /// 87449D 的两份累计次数跟随来源实例，移交控制权时以成功接收的 16 为准。
    pub(super) fn register_monster_summon(&mut self) {
        if let Some(h)=&mut self.huntress {h.creation=None;}
        if let Some(g)=&mut self.golem {g.replaced=true;}
        if let Some(d)=&mut self.doll_master {d.registered=true;d.used=true;}
        if let Some(s) = &mut self.native.hall {
            if self.hp <= 0 || self.acknowledged {
                s.after_death += 1;
            } else if s.accelerated {
                s.fast += 1;
            } else {
                s.normal += 1;
            }
        }
    }

    /// 874B6E…874CAC 独立残骸和原位 PTL 不依赖已隐藏的怪物主体。
    pub(super) fn city_hall_removed(
        &self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<usize> {
        let native = self
            .data
            .native
            .as_ref()
            .context("missing native monster")?;
        let p = native.hall.as_ref().context("missing city hall")?;
        let motion = native.extra.get(&0).context("missing city hall remains")?;
        let [x, y, z] = self.position();
        scene.animation(&motion.body, &motion.clip, [x + 29, y, z], now)?;
        scene.emit_at_position(&p.debris, [x, y, z], self.right, now);
        Ok(p.removal_count(now.wrapping_sub(self.created)))
    }

    /// 87456F 用模数减去完整振幅，范围为负振幅至负一。
    pub(super) fn reset_city_hall_interval(&mut self, player: &mut PlayerCharacter) {
        if let Some(p) = self.hall() {
            let jitter = p.jitter;
            if let Some(s) = &mut self.native.hall {
                s.offset = (player.runtime.damage.random_value() % jitter as u32) as i32 - jitter;
            }
        }
    }
}
