//! CNNenFlower DF6634 使用 16h 召唤物槽；17 飞行、18 吸收、19 引爆是同一个实例的 05 状态。
use crate::global::animation::{
    GetAnimationFrameIndex, IsEnd, ProcAnimation, Rewind,
    SetAnimationCurrentTimeByFrame, SetfRotateAngle,
};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::IsMyControlObject;
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::character::state::CharacterState;
use crate::{
    jobs::fighter::nen_flower::{Cast, MONSTER, SEED, FIRST_BLOOM, FULL_BLOOM},
    numeric::truncate_i32,
    passive_object::EffectClip,
    random::{interpolate_curve, interpolate_range},
};
use dnf_protocol::peer::{MotionPacket, SetStatePacket};

/// CNNenFlower 的 05 状态。花的成长阶段是吸收状态的参数。
pub(super) const FLYING: u8 = 17;
const ABSORBING: u8 = 18;
pub(super) const DETONATING: u8 = 19;

pub(super) struct Parameters {
    disappear: [EffectClip; 2],
    petals: std::sync::Arc<crate::particle_scene::GraphicSource>,
}
pub(super) struct Instance {
    cast: Cast,
    index: i32,
    phase: u8,
    stage: i32,
    start: i32,
    charge: i32,
    hit: Option<i32>,
    spark: bool,
    group: i32,
    last: i32,
    blasting: bool,
    emitted: bool,
}

impl Parameters {
    /// 7D5A60、7D6A26 在 MOB 动作后装载三档爆炸的三层，不让不同实例共用时钟。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        load: impl Fn(&str, usize, Option<&str>) -> Result<Option<Motion>>,
        extra: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        if id != MONSTER {
            return Ok(None);
        }
        for i in 0..11 {
            extra.insert(
                i,
                load("[etc motion]", i, None)?.context("missing NenFlower motion")?,
            );
        }
        for stage in FIRST_BLOOM as usize..=FULL_BLOOM as usize {
            for layer in 1..=3 {
                let slot = 11 + (stage - 1) * 3 + layer;
                let path = format!("monster/fighter/animation/nenflower/{stage}-blast{layer}.ani");
                extra.insert(
                    slot,
                    load("[etc motion]", slot, Some(&path))?.context("missing NenFlower blast")?,
                );
            }
        }
        let rapid = "monster/fighter/animation/nenflower/hitrapid.ani";
        extra.insert(
            11,
            load("[etc motion]", 11, Some(rapid))?.context("missing NenFlower HitRapid")?,
        );
        Ok(Some(Box::new(Self {
            petals: crate::global::particle::CreateParticleCreater(
                pvf,
                "passiveobject/character/fighter/particle/nenflowerdisappear.ptl",
            )?,
            disappear: [
                EffectClip::load(pvf, "monster/fighter/animation/nenflower/disappear1.ani")?,
                EffectClip::load(pvf, "monster/fighter/animation/nenflower/disappear2.ani")?,
            ],
        })))
    }
}

impl Instance {
    /// 7D65BB 用 500 毫秒平移；Z 分为上行 166 和下行 334 毫秒，顶点高于创建处二十。
    fn position(&self, t: i32) -> [i32; 3] {
        let [x, y, z] = self.cast.point(self.index, false);
        let [tx, ty, _] = self.cast.point(self.index, true);
        let height = if t < 166 {
            interpolate_curve(z as f32, (z + 20) as f32, t, 166, true)
        } else {
            interpolate_curve((z + 20) as f32, 0., t - 166, 334, false)
        };
        [
            GetUniformVelocity(x as f32, tx as f32, t, 500),
            GetUniformVelocity(y as f32, ty as f32, t, 500),
            truncate_i32(height),
        ]
    }
    /// 6DEC15、6DEC35 三组依序为序号三、二与四、其余两个。缺组时不空等一个间隔。
    fn order(&self) -> usize {
        match self.index {
            3 => 0,
            2 | 4 => 1,
            _ => 2,
        }
    }
}

impl Battle {
    /// 16h 校验完毕后才登记来源和创建序号，初始位置由接收的原报文确定。
    pub(super) fn install_nen_flower(&mut self, id: [u16; 2], cast: Cast, now: i32) -> Result<()> {
        let m = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == id)
            .context("missing CNNenFlower")?;
        let index = cast.next - 1;
        m.nen_flower = Some(Box::new(Instance {
            cast,
            index,
            phase: FLYING,
            stage: SEED,
            start: now,
            charge: 0,
            hit: None,
            spark: false,
            group: 0,
            last: 0,
            blasting: false,
            emitted: false,
        }));
        m.native.sounds.push("NENWHA_SEED");
        m.set_attack_position(cast.point(index, false));
        m.state_changed = true;
        Ok(())
    }

    /// 6DEB00 先筛选同一创建者的活花。有至少一朵达到第一档才接受主动引爆，超时则强制清空。
    pub(super) fn resolve_nen_flowers(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if !IsMyControlObject(&player.runtime) {
            return Ok(());
        }
        let Some(mut cast) = player.nen_cast().and_then(|slot| slot.get()) else {
            return Ok(());
        };
        let source = [0x111, self.local_actor()];
        let team = self
            .roster
            .group(source[1])
            .context("missing NenFlower team")?;
        while let Some(packet) = cast.next_packet(source, team, [u16::MAX; 2], map, false) {
            let ids = self.summon(pvf, map, player, packet, now)?;
            self.install_nen_flower(ids[0], cast, now)?;
        }
        if let Some(slot) = player.nen_cast() {
            slot.set(Some(cast));
        }
        let mut groups = [false; 3];
        let mut live = false;
        let mut expired = false;
        for m in &self.monsters {
            if m.hp <= 0 || m.acknowledged || m.source() != Some(source) {
                continue;
            }
            let Some(f) = &m.nen_flower else { continue };
            if f.phase == DETONATING {
                continue;
            }
            live = true;
            if f.phase == ABSORBING {
                expired |= now.wrapping_sub(f.start) >= f.cast.duration;
                if f.stage >= FIRST_BLOOM {
                    groups[f.order()] = true;
                }
            }
        }
        let pressed = player.finish_nen_cast(live);
        let count = groups.iter().filter(|&&g| g).count() as i32;
        if !expired && (!pressed || count == 0) {
            return Ok(());
        }
        if count > 0 {
            player.announce_nen_blast();
        }
        for m in &mut self.monsters {
            if m.hp <= 0 || m.acknowledged || m.source() != Some(source) {
                continue;
            }
            let Some(f) = &mut m.nen_flower else { continue };
            if f.phase == DETONATING {
                continue;
            }
            // 6DECEF、6DED4E、6DEE49 的 +2A0 均传强制位 1。控制席相同时沿用普通 05 发布。
            let (state, argument) = if f.stage == SEED {
                (CharacterState::Dead.native_code() as u8, 0)
            } else {
                f.last = count - 1;
                (
                    DETONATING,
                    groups[..f.order()].iter().filter(|&&g| g).count() as i32,
                )
            };
            if m.master() != Some(source[1]) {
                self.summons
                    .queue_target_state(m.identity(), state, vec![argument])?;
            }
            m.apply_nen_order(state, argument, now)?;
        }
        if count == 0 {
            player.finish_nen_cast(false);
        }
        Ok(())
    }
}

impl Monster {
    /// 05 只提交原状态对应的一列。进入死亡以后交还公共 05 和 17 回收。
    pub(super) fn nen_flower_packet(&self) -> Option<SetStatePacket> {
        let f = self.nen_flower.as_ref()?;
        if self.hp <= 0 || self.state == State::Down {
            return None;
        }
        let [network_id, object_id] = self.identity();
        Some(SetStatePacket {
            network_id,
            object_id,
            state: f.phase,
            arguments: match f.phase {
                FLYING => vec![],
                ABSORBING => vec![f.stage],
                _ => vec![f.group],
            },
        })
    }

    /// 飞行中的 04 只能在同一条已验证轨迹上校正。落地后不允许改变花的位置。
    pub(super) fn receive_nen_motion(&mut self, p: &MotionPacket) -> bool {
        let Some(f) = &self.nen_flower else {
            return false;
        };
        if p.direction > 1 || (p.direction != 0) != self.right {
            return false;
        }
        let valid = if f.phase == FLYING {
            (0..=500).any(|t| f.position(t).map(|v| v as f32) == p.position)
        } else {
            f.cast.point(f.index, true).map(|v| v as f32) == p.position
        };
        if valid {
            self.position = p.position;
        }
        valid
    }

    /// 7D6750 的 05 回放，禁止倒回飞行、跳过萌芽或同一花复爆。
    pub(super) fn receive_nen_phase(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        let Some(f) = &self.nen_flower else {
            return Ok(false);
        };
        if self.hp <= 0 {
            return Ok(false);
        }
        match (state, args) {
            (FLYING, []) if f.phase == FLYING => {}
            (ABSORBING, &[stage]) if f.phase != DETONATING && (SEED..=FULL_BLOOM).contains(&stage) && stage >= f.stage => {
                if f.phase == FLYING || stage > f.stage {
                    self.open_nen_flower(stage, now)?;
                }
            }
            (DETONATING, &[group]) if f.phase == ABSORBING && f.stage > SEED && (0..=2).contains(&group) => {
                self.order_nen_blast(group, now)?
            }
            (DETONATING, &[group]) if f.phase == DETONATING && group == f.group => {}
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 7D5FD3、7D6078 的属性三必须来自当前碰撞 ATK，不能只查角色武器。
    pub(super) fn absorbs_light(&self, a: &AttackInfo) -> bool {
        self.nen_flower
            .as_ref()
            .is_some_and(|f| f.phase == ABSORBING && f.stage < FULL_BLOOM)
            && a.elemental_properties
                .contains(&dnf_pvf::attack::elemental_property("[light element]"))
    }

    /// 7D5FEA 已充满的花拒绝任何来源的光攻击，同阵营非光攻击由 7D600E 的敌我门拒绝。
    pub(super) fn accepts_nen_attack(&self, a: &AttackInfo, allied_flower: bool) -> bool {
        let Some(f) = &self.nen_flower else {
            return true;
        };
        if a.elemental_properties
            .contains(&dnf_pvf::attack::elemental_property("[light element]"))
        {
            f.phase == ABSORBING && f.stage < FULL_BLOOM
        } else {
            !allied_flower
        }
    }

    /// 4FB700 与 7D5FB0 在本机判交和 13 回放使用相同的敌我及 ATK 属性，其他 OBJ 走原关系检查。
    pub(super) fn accepts_attacking_object(
        &self,
        o: &crate::passive_object::PassiveObject,
        r: &crate::character::runtime::CharacterRuntime,
        allied_flower: bool,
    ) -> bool {
        if self.nen_flower.is_some()
            && !o
                .attack
                .as_ref()
                .is_some_and(|a| self.accepts_nen_attack(a, allied_flower))
        {
            return false;
        }
        allied_flower
            || o.can_attack_with_source(
                r.combat_team(),
                self.team(),
                &r.damage,
                IsValidActiveStatus(r, crate::character::active_status::ActiveStatus::Confuse),
            )
    }

    /// 7D5AC7、7D6A59 设置实例翻转后交给共用附层绘制，地板不复制命中框。
    fn nen_layer(
        &mut self,
        slot: usize,
        layer: i32,
        offset: [i32; 2],
        flip: i16,
        ground: bool,
        now: i32,
    ) -> Result<()> {
        let m = self
            .data
            .extra_motion(slot)
            .context("missing CNNenFlower layer")?;
        Self::attach_layer(&mut self.attached, m, layer, offset, now)?;
        if let Some((a, _)) = self
            .attached
            .iter_mut()
            .rev()
            .find(|(a, _)| a.path == m.body)
        {
            if flip != 0 {
                a.clock.set_flip_type(flip);
            }
            a.ground = ground;
        }
        Ok(())
    }

    /// 7D60D3 以防御百分比一百求实际攻击量，不扣花的 HP。短于 350 毫秒的连续接触略过 HitStart。
    pub(super) fn charge_nen_flower(
        &mut self,
        damage: i32,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<()> {
        let Some(f) = &mut self.nen_flower else {
            return Ok(());
        };
        if f.phase != ABSORBING || f.stage == FULL_BLOOM {
            return Ok(());
        }
        f.charge = f.charge.saturating_add(damage);
        let quality = f.cast.quality;
        let first = f
            .hit
            .replace(now)
            .is_none_or(|t| now.wrapping_sub(t) >= 350);
        if first {
            self.attached.retain(|(a, _)| a.layer != 10);
            self.nen_layer(10, 10, [0, -33], 0, false, now)?;
        }
        if quality == 0 {
            return Ok(());
        }
        self.nen_layer(11, 11, [0, -33], 0, false, now)?;
        if let Some((a, _)) = self.attached.last_mut() {
            // 7D614B、7D61C6 把第零帧空图延迟写成 70 或 0。默认 ANI 已是零，不能污染下一次连击。
            if first {
                crate::global::animation::SetFrameDelayTime(&mut std::sync::Arc::make_mut(&mut a.clock.clip).frames[0], 70);
                Rewind(&mut a.clock, now)?;
                ProcAnimation(&mut a.clock, now)?;
            }
            // 7D61D1…7D6281 连取四次随机数。AD8080 保留每帧 alpha，AD8EB0 给旋转叠加弧度。
            let mut sample = |lo, hi| interpolate_range(lo, hi, (random() % 100) as i32, 99);
            let green = truncate_i32(sample(0., 255.)) as u8;
            let blue = truncate_i32(sample(0., f32::from(green))) as u8;
            a.clock.rgb_override = Some([255, green, blue]);
            SetfRotateAngle(&mut a.clock, sample(0., f32::from_bits(0x40c8f5c3)) as f32);
            a.scale = sample(0.8, 1.2) as f32;
        }
        Ok(())
    }

    /// 7D6877 切换花与对应的地面层。阶段零额外叠加萌芽地光。
    fn open_nen_flower(&mut self, stage: i32, now: i32) -> Result<()> {
        let f = self.nen_flower.as_mut().context("missing NenFlower")?;
        f.stage = stage;
        f.phase = ABSORBING;
        f.start = now;
        f.spark = false;
        let quality = f.cast.quality;
        let point = f.cast.point(f.index, true);
        self.set_attack_position(point);
        self.set_extra(stage as usize, now, &mut Vec::new())?;
        self.animation.set_flip_type(1);
        if stage == SEED {
            self.native.sounds.push("NEN_FLOWER_BLOW");
            self.native.sounds.push("NENWHA_FLOWER");
            if quality > 0 {
                self.nen_layer(8, 1, [0; 2], 1, true, now)?;
            }
        } else {
            self.native.sounds.push("NEN_FLOWER_LIGHT");
        }
        if quality > 1 {
            self.nen_layer(4 + stage as usize, 1, [0; 2], 1, true, now)?;
        }
        self.state_changed = true;
        Ok(())
    }

    /// 7D5AF0 按播种序号错开火花的初始帧，按当档倍率设置图像。
    fn spark_nen_flower(&mut self, now: i32) -> Result<()> {
        let Some(f) = &mut self.nen_flower else {
            return Ok(());
        };
        if f.spark {
            return Ok(());
        }
        f.spark = true;
        let index = f.index;
        let scale = [0.3, 0.5, 0.8, 1.][f.stage as usize];
        self.nen_layer(9, 1, [0; 2], 0, false, now)?;
        let path = &self.data.extra_motion(9).unwrap().body;
        if let Some((a, _)) = self.attached.iter_mut().find(|(a, _)| &a.path == path) {
            a.clock.setImageRate([scale; 2]);
            let frame = index % GetAniFrameNumber(&a.clock) as i32;
            SetAnimationCurrentTimeByFrame(&mut a.clock, frame, now)?;
            ProcAnimation(&mut a.clock, now)?;
        }
        Ok(())
    }

    /// 6DEB00 的施放者和接收者共用退场与引爆入口。HP 和 17h 仍由花的控制席发布。
    fn apply_nen_order(&mut self, state: u8, argument: i32, now: i32) -> Result<()> {
        if state == DETONATING {
            return self.order_nen_blast(argument, now);
        }
        self.switch(State::Down, now)?;
        self.hp = 0;
        Ok(())
    }

    /// 4FC5C4…4FC5CD 允许来源跨控制席提交一次 05。只接受本次播种的两个强制分支。
    pub(super) fn receive_nen_order(&mut self, p: &SetStatePacket) -> Result<bool> {
        let Some(f) = &self.nen_flower else {
            return Ok(false);
        };
        let [arg] = p.arguments[..] else {
            return Ok(false);
        };
        if self.hp <= 0 || self.acknowledged || f.phase != ABSORBING {
            return Ok(false);
        }
        let valid = if f.stage == SEED {
            p.state == CharacterState::Dead.native_code() as u8 && arg == 0
        } else {
            p.state == DETONATING && (0..=f.order() as i32).contains(&arg)
        };
        if !valid {
            return Ok(false);
        }
        self.apply_nen_order(p.state, arg, self.last.unwrap_or(self.created))?;
        Ok(true)
    }

    /// 7D6986 登记组号；到达起爆间隔前仍保留当前花，不提前创建攻击对象。
    fn order_nen_blast(&mut self, group: i32, now: i32) -> Result<()> {
        let f = self.nen_flower.as_mut().context("missing NenFlower")?;
        f.phase = DETONATING;
        f.group = group;
        f.start = now;
        // 7D67B7 撤销该档的 Floor，火花保留至 Blast1 的第二帧。
        self.attached.retain(|(a, _)| !a.ground);
        self.state_changed = true;
        self.spark_nen_flower(now)
    }

    /// 7D62D0 依次处理飞行、按门槛升一级、预警和爆炸动画结束。攻击仍由来源角色创建。
    pub(super) fn advance_nen_flower(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        let Some(f) = self.nen_flower.as_ref() else {
            return Ok(());
        };
        let t = now.wrapping_sub(f.start);
        match f.phase {
            FLYING => {
                if t >= 500 && controller {
                    self.open_nen_flower(SEED, now)?;
                } else {
                    self.set_attack_position(f.position(t));
                }
            }
            ABSORBING => {
                // 7D64A9 在读下一道门槛前先检查当前 Flower.ani 的结束位。
                if controller
                    && IsEnd(&self.animation)
                    && f.stage < FULL_BLOOM
                    && f.charge >= f.cast.thresholds[f.stage as usize]
                {
                    self.open_nen_flower(f.stage + 1, now)?;
                } else if !f.spark && t >= f.cast.duration - 3000 {
                    self.native.sounds.push("NENWHA_DISAPPEAR_READY");
                    self.spark_nen_flower(now)?;
                }
            }
            DETONATING if !f.blasting && t >= f.cast.term() * f.group => {
                let age = t - f.cast.term() * f.group;
                let quality = f.cast.quality;
                let slot = 12 + (f.stage - 1) as usize * 3;
                let spark = self
                    .data
                    .extra_motion(9)
                    .and_then(|m| self.attached.iter().position(|(a, _)| a.path == m.body))
                    .map(|i| self.attached.remove(i));
                self.nen_flower.as_mut().unwrap().blasting = true;
                self.set_extra(slot, now, &mut Vec::new())?;
                self.animation.set_flip_type(1);
                self.animation.seek_elapsed(age, now)?;
                ProcAnimation(&mut self.animation, now)?;
                if GetAnimationFrameIndex(&self.animation) == Some(0)
                    && let Some(spark) = spark
                {
                    self.attached.push(spark);
                }
                for i in 1..=1 + usize::from(quality > 1) {
                    self.nen_layer(slot + i, 1, [0; 2], if i == 1 { 1 } else { 3 }, i == 2, now)?;
                    let clock = &mut self.attached.last_mut().unwrap().0.clock;
                    clock.seek_elapsed(if i == 1 { age } else { 0 }, now)?;
                    ProcAnimation(clock, now)?;
                }
                self.native.sounds.push("NENWHA_EXPLOSION_READY");
            }
            DETONATING if f.blasting && IsEnd(&self.animation) && !f.emitted => {
                let event = (f.stage, f.group, f.last);
                self.nen_flower.as_mut().unwrap().emitted = true;
                if player.runtime.network_identity == self.source() {
                    player.nen_blast(event.0, event.1, event.2, self.position(), self.right)?;
                }
                if controller {
                    self.switch(State::Down, now)?;
                    self.hp = 0;
                }
            }
            DETONATING if f.blasting
                && f.spark
                && GetAnimationFrameIndex(&self.animation).is_some_and(|frame| frame >= 1) =>
            {
                self.nen_flower.as_mut().unwrap().spark = false;
                if let Some(m) = self.data.extra_motion(9) {
                    self.attached.retain(|(a, _)| a.path != m.body);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 7D6B34、7D6CD3 在死亡状态创建独立消失特效，物件世界负责在 17 后播放剩余帧。
    pub(super) fn end_nen_flower(&mut self, now: i32) -> Result<()> {
        let Some(data) = &self.data.nen_flower else {
            return Ok(());
        };
        self.attached.clear();
        let point = self.position();
        let f = self.nen_flower.as_ref().context("missing CNNenFlower")?;
        // 7D6B94…7D6C4C 两层共用一份图形对象，按当前花的档位分别定位首帧。
        let first = [14, 10, 5, 0][f.stage as usize];
        let mut effect = data.disappear[1].CreateDrawOnlyObject(now, point, self.right)?;
        let mut back = data.disappear[0].start(now)?;
        for clock in [&mut back, &mut effect.animation] {
            clock.set_flip_type(1);
            SetAnimationCurrentTimeByFrame(clock, first, now)?;
            ProcAnimation(clock, now)?;
        }
        effect
            .attached
            .push(crate::passive_object::AttachedAnimation {
                path: data.disappear[0].path.into(),
                clock: back,
                layer: -1,
                offset: [0; 2],
                ground: false,
                scale: 1.,
            });
        self.objects.effects.push(effect);
        // 7D6CA9…7D6DA2 只发一次，先逐粒改倍率再把已发射实例交给公共场景。
        if f.stage > SEED {
            let scene = self.object_particles.get_or_insert_with(Box::default);
            scene.quality = f.cast.quality;
            scene.emit_nen_petals(&data.petals, point, self.right, now)?;
        }
        if let Some(d) = &mut self.death {
            d.action = 0;
            d.finished = true;
        }
        Ok(())
    }
}

#[cfg(test)]
include!("nen_flower_test.rs");
