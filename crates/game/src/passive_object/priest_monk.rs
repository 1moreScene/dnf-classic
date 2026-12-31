//! 615A65、615A9F 的定点物件。幻影仅在指定受体走 4FAF50，飓风保留 OBJ 的普通碰撞。
use crate::global::attack::{GetAttackInfoHitDelayRateDamager, SetAttackInfoHitDelayRateDamager, SetCurrentAttackeHitStunTime};
use crate::global::animation::{GetAniFrameNumber, SetAnimationCurrentTimeByFrame};
use crate::global::attack::{
    GetCurrentAttackeDamageAct, SetCurrentAttackBonusRate, SetCurrentAttackDirection,
    SetCurrentAttackPower, SetCurrentAttackeDamageAct, SetCurrentAttacknBackForce,
    SetCurrentAttacknUpForce,
};
use super::*;
use crate::{
    collision::CollisionBox,
    interval_timer::IntervalTimer,
    particle_scene::{GraphicSource, ParticleScene},
};
use dnf_protocol::peer::HitPacket;

pub(crate) const CORKSCREW: u16 = 24025;
pub(crate) const SHADOW: u16 = 24007;
pub(crate) const HURRICANE: u16 = 24008;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShadowHit {
    pub target: Identity,
    pub strikes: Vec<(i32, i16)>,
    pub position: [i32; 3],
    pub delay: u16,
    pub react: bool,
}

impl ShadowHit {
    /// 5E0C2F…5E0E4F。数量在 15 的 parameter，附加区没有第二个次数。
    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(13 + self.strikes.len() * 6);
        for id in self.target {
            data.extend(id.to_le_bytes());
        }
        for (damage, percent) in &self.strikes {
            data.extend(damage.to_le_bytes());
            data.extend(percent.to_le_bytes());
        }
        for p in self.position {
            data.extend((p as u16).to_le_bytes());
        }
        data.extend(self.delay.to_le_bytes());
        data.push(u8::from(self.react));
        data
    }
}

pub(super) struct Pursuit {
    hit: ShadowHit,
    last: [i32; 3],
    offset: [i32; 3],
    max_distance: i32,
    timer: IntervalTimer,
    delivered: Vec<(u32, [i16; 5], u16)>,
}

pub(crate) struct HurricaneResources {
    spin: AttachedClip,
    dust: [AttachedClip; 2],
    dust_move: Arc<GraphicSource>,
    sources: [Arc<GraphicSource>; 3],
    turn_ms: i32,
    retarget: i32,
    hp_bonus: i32,
    retarget_bonus: i32,
}

impl HurricaneResources {
    /// 6A97F0。方向、选敌和图形源分别来自 SD 与三条独立 PTL。
    pub(crate) fn load(a: &Archive, sd: &dnf_pvf::sd::Document) -> Result<Arc<Self>> {
        let owner = "passiveobject/character/priest/hurricaneofjudgement.obj";
        let source = |n| {
            crate::global::particle::CreateParticleCreater(
                a,
                &format!("passiveobject/character/priest/particle/hurricaneofjudgement{n}.ptl"),
            )
        };
        let turn_ms = sd.int("hoj set direction term")?;
        let retarget = sd.int("hoj set target term")?;
        ensure!(turn_ms > 0 && retarget > 0, "invalid hurricane timer");
        Ok(Arc::new(Self {
            spin: AttachedClip::load(
                a,
                owner,
                "animation/hurricaneofjudgement/spincore.ani",
                0,
                2,
            )?,
            dust: [
                AttachedClip::load(
                    a,
                    owner,
                    "animation/hurricaneofjudgement/dustdown.ani",
                    0,
                    -1,
                )?,
                AttachedClip::load(a, owner, "animation/hurricaneofjudgement/dustup.ani", 0, 3)?,
            ],
            dust_move: crate::global::particle::CreateParticleCreater(a, "common/commoneffect/particle/dustmove.ptl")?,
            sources: [source(1)?, source(2)?, source(3)?],
            turn_ms,
            retarget,
            hp_bonus: sd.int("hoj hp max distance bonus")?,
            retarget_bonus: sd.int("hoj retarget distance bonus")?,
        }))
    }
}

pub(super) struct Hurricane {
    clips: Arc<HurricaneResources>,
    emitters: [Option<Emitter>; 3],
    life: i32,
    hits: IntervalTimer,
    dust: IntervalTimer,
    speed: [i32; 2],
    bonus: f32,
    reaction: bool,
    turn: IntervalTimer,
    pub(super) reference_hp: Option<i32>,
    target: Option<Key>,
    reselect: i32,
    saved: Option<(f32, i32)>,
}

impl PassiveObject {
    /// 6AEB00 的 +374。只继承主体命中的反应、推力、浮空和命中样式；伤害不能直接复制主体值。
    pub(crate) fn install_shadow(
        &mut self,
        hit: ShadowHit,
        target: [i32; 3],
        source: &AttackInfo,
        max_distance: i32,
    ) -> Result<()> {
        ensure!(
            [u32::from(SHADOW), u32::from(CORKSCREW)].contains(&self.definition.index)
                && self.level > 0
                && self.level as usize == hit.strikes.len()
                && hit.delay > 0,
            "invalid shadow attack queue"
        );
        let atk = self.attack.as_mut().context("missing ShadowBoxerHit ATK")?;
        SetCurrentAttackPower(atk, hit.strikes[0].0 as f32);
        SetCurrentAttackBonusRate(atk, i32::from(hit.strikes[0].1));
        SetCurrentAttackeDamageAct(
            atk,
            if hit.react {
                GetCurrentAttackeDamageAct(source)
            } else {
                0
            },
        );
        SetCurrentAttacknBackForce(atk, source.push_aside);
        SetCurrentAttacknUpForce(atk, source.lift_up);
        atk.knuck_back = source.knuck_back;
        atk.bounce = source.bounce;
        atk.hit_wav.clone_from(&source.hit_wav);
        SetCurrentAttackDirection(atk, source.attack_direction);
        atk.hit_attack_type = source.hit_attack_type;
        atk.blood = source.blood;
        SetCurrentAttackeHitStunTime(atk, source.hit_integer);
        SetAttackInfoHitDelayRateDamager(atk, GetAttackInfoHitDelayRateDamager(source));
        let delay = i32::from(hit.delay);
        self.shadow = Some(Box::new(Pursuit {
            offset: std::array::from_fn(|i| i32::from(hit.position[i] as u16) - target[i]),
            hit,
            last: target,
            max_distance,
            timer: IntervalTimer::new(delay, self.level, false, false),
            delivered: Vec::new(),
        }));
        Ok(())
    }

    /// 6A8DE0、6A91F0。附加四个 WORD，一个 BYTE 和一个 DWORD；初始状态的五层共用自身时钟。
    pub(crate) fn install_hurricane(
        &mut self,
        clips: Arc<HurricaneResources>,
        data: &[u8],
        now: i32,
    ) -> Result<()> {
        ensure!(
            self.definition.index == u32::from(HURRICANE) && data.len() == 13,
            "invalid hurricane data"
        );
        let word = |i: usize| i32::from(u16::from_le_bytes([data[i], data[i + 1]]));
        let interval = word(0);
        let life = i32::from_le_bytes(data[9..].try_into()?);
        ensure!(
            life > 0 && interval > 0 && data[8] <= 1,
            "invalid hurricane timing"
        );
        self.attack
            .as_mut()
            .context("missing HurricaneOfJudgement ATK")?
            .damage = self.level as f32;
        self.enable_native_physics();
        for (dy, scale) in [(-60, 0.7), (-115, 1.), (-140, 1.2)] {
            let mut layer = clips.spin.start(now, 0.)?;
            layer.scale = scale;
            layer.offset[1] = dy;
            let frame = self.random.next_value() as usize % GetAniFrameNumber(&layer.clock);
            SetAnimationCurrentTimeByFrame(&mut layer.clock, frame as i32, now)?;
            self.attached.push(layer);
        }
        for dust in &clips.dust {
            self.attached.push(dust.start(now, 0.)?);
        }
        self.hurricane = Some(Box::new(Hurricane {
            turn: IntervalTimer::new(clips.turn_ms, -1, true, true),
            clips,
            emitters: Default::default(),
            life,
            hits: IntervalTimer::new(interval, -1, false, true),
            dust: IntervalTimer::new(120, -1, false, true),
            speed: [word(2), word(4)],
            bonus: word(6) as f32 * 0.01,
            reaction: data[8] != 0,
            reference_hp: None,
            target: None,
            reselect: 0,
            saved: None,
        }));
        Ok(())
    }

    /// 6A9340、6A93B0。目标专属的伤害倍率只在此次 +264…+26C 间存在。
    pub(crate) fn hurricane_contact(&mut self, bonus_target: bool, counter: bool, before: bool) {
        let (Some(h), Some(a)) = (&mut self.hurricane, &mut self.attack) else {
            return;
        };
        if before {
            h.saved = Some((a.damage_rate_percent, GetCurrentAttackeDamageAct(a)));
            if bonus_target {
                a.damage_rate_percent *= h.bonus;
            }
            SetCurrentAttackeDamageAct(a, i32::from(h.reaction && counter));
        } else if let Some((rate, reaction)) = h.saved.take() {
            a.damage_rate_percent = rate;
            SetCurrentAttackeDamageAct(a, reaction);
        }
    }

    /// 6A96A4。三路粒子共享位置，不以动画粒子重新登记攻击物件。
    pub(super) fn hurricane_particles(
        &mut self,
        scene: &mut ParticleScene,
        now: i32,
    ) -> Result<()> {
        let [x, y, z] = self.position();
        let Some(h) = &mut self.hurricane else {
            return Ok(());
        };
        let age = now.wrapping_sub(self.motion.spawn.at);
        if age >= 160 && h.dust.isOnEvent(age) {
            scene.emit_at_position(&h.clips.dust_move, [x, y, z], self.motion.right, now);
        }
        for (source, clock) in h.clips.sources.iter().zip(&mut h.emitters) {
            let emitter = clock.get_or_insert_with(|| scene.emitter(self.motion.spawn.at));
            scene.emit_following(source, emitter, [x, y, z + 25], now, None)?;
        }
        Ok(())
    }

    /// 6AE9D0。控制端每次定时最多交一次，第二次仍用同一物件标识，等待实际 13 消费完才注销。
    pub(super) fn advance_shadow(&mut self, age: i32) -> Result<()> {
        if !self.native_controls() {
            return Ok(());
        }
        let pos = self.position();
        let Some(p) = &mut self.shadow else {
            return Ok(());
        };
        let pending = !self.native_hits.is_empty();
        if !pending {
            if p.timer.count() as usize >= p.hit.strikes.len() {
                return self.destroy();
            }
            if !p.timer.isOnEvent(age) {
                return Ok(());
            }
        }

        let Some(t) = self.scene.iter().find(|t| {
            t.alive
                && (t.network == Some(p.hit.target)
                    || matches!(t.key,Key::Monster(id)|Key::Character(id) if id==p.hit.target))
        }) else {
            return self.destroy();
        };

        // 6AE860 的解绑在最后一发仍待判交时也生效，已离场的受体不能把队列永久卡在末项。
        if pending {
            return Ok(());
        }
        if crate::global::motion::GetDistanceObject(p.last, t.position, false) >= p.max_distance
            && crate::global::motion::GetDistanceObject(pos, t.position, false) >= crate::global::motion::GetDistanceObject(pos, p.last, false)
        {
            return Ok(());
        }
        p.last = t.position;
        let origin = std::array::from_fn(|i| (p.last[i] + p.offset[i]) as f32);
        self.history.reset_for_attack();
        self.native_hits.push(NativeHit {
            target: t.key,
            contact: CollisionBox {
                origin,
                size: [0.; 3],
            },
            flags: [1, 1],
        });
        Ok(())
    }

    /// 51CC50 按受体双标识限定，不能把一次指定命中当作通常碰撞攻击旁人。
    pub(super) fn shadow_target(&self, key: Key) -> bool {
        self.shadow
            .as_ref()
            .is_none_or(|s| matches!(key,Key::Character(id)|Key::Monster(id) if s.hit.target==id))
    }

    /// 角色接收回调中，控制端刚取走本次直击，观察席已在 accept_character_contact 消费。
    pub(crate) fn accepts_local_pursuit(&mut self, packet: &HitPacket) -> bool {
        self.shadow.is_none() || self.remote || self.shadow_contact(packet)
    }

    /// 6AEA30。原始 13 逐次取两列队首，观察席没有本地定时器，拒绝重复报文和超额命中。
    pub(crate) fn shadow_contact(&mut self, packet: &HitPacket) -> bool {
        let local = self.native_controls();
        let Some(p) = &mut self.shadow else {
            return false;
        };
        let index = p.delivered.len();
        let signature = (
            packet.contact_x_bits,
            packet.contact_remaining,
            packet.random_seed,
        );
        if packet.target != p.hit.target
            || packet.contact_remaining[2..] != [0; 3]
            || (local && index >= p.timer.count() as usize)
            || p.delivered.contains(&signature)
        {
            return false;
        }
        let Some(&(fixed, bonus)) = p.hit.strikes.get(index) else {
            return false;
        };
        let Some(a) = &mut self.attack else {
            return false;
        };
        SetCurrentAttackPower(a, fixed as f32);
        SetCurrentAttackBonusRate(a, i32::from(bonus));
        p.delivered.push(signature);
        true
    }

    /// 6A93E0。每次重选先清空本轮最佳目标，分数相同保留前项。最大 HP 用场景的 A4ADD0 分母。
    fn hurricane_target(&self, h: &Hurricane) -> Option<Key> {
        let me = self.candidate();
        let subject = crate::action::Subject {
            me,
            objects: &self.scene,
            frame: 0,
            master: me.master,
            hit: None,
            removed: None,
            attacker: None,
        };
        let mut best = None;
        for v in subject.enemies() {
            if !self
                .hold_targets
                .iter()
                .any(|t| t.key == v.key && t.hittable)
            {
                continue;
            }
            let bonus = h
                .reference_hp
                .filter(|x| *x > 0)
                .zip(v.max)
                .map_or(0, |(div, hp)| hp.wrapping_mul(h.clips.hp_bonus) / div);
            let mut score = crate::global::motion::GetDistanceObject(me.position, v.position, false).wrapping_sub(bonus);
            if best.is_some_and(|(_, key)| key == v.key) {
                score = score.wrapping_sub(h.clips.retarget_bonus);
            }
            if best.is_none_or(|(old, _)| score < old) {
                best = Some((score, v.key));
            }
        }
        best.map(|(_, k)| k)
    }

    /// 6A9540。公共物理先推进，控制端重算下段速度，远端只接受 04；重置攻击历史与转向独立计时。
    pub(super) fn advance_hurricane(&mut self, age: i32) -> Result<()> {
        let Some(mut h) = self.hurricane.take() else {
            return Ok(());
        };
        if age >= h.life {
            self.hurricane = Some(h);
            return self.destroy();
        }
        if h.hits.isOnEvent(age) {
            self.history.reset_for_attack();
        }
        if age >= 160 && h.turn.isOnEvent(age) {
            if h.turn.count() == 1 {
                self.play_motion_sound(10000, "HOJ_LOOP");
            }
            if self.native_controls() {
                if h.turn.count() >= h.reselect.wrapping_add(h.clips.retarget)
                    || !self
                        .scene
                        .iter()
                        .any(|c| Some(c.key) == h.target && c.alive)
                {
                    h.target = self.hurricane_target(&h);
                    // 6A95C6 读 +898（目标周期），不会把 +894（已触发次数）写进 +8DC。
                    h.reselect = h.clips.retarget;
                }
                let to = self
                    .scene
                    .iter()
                    .find(|v| Some(v.key) == h.target)
                    .map(|v| v.position);
                self.motion.velocity = hurricane_velocity(self.position(), to, h.speed);
            }
        }
        self.hurricane = Some(h);
        Ok(())
    }
}

/// 6A8E80 取两个非零轴按各自速度行进的较长时间，再同时抵达目标。
fn hurricane_velocity(from: [i32; 3], to: Option<[i32; 3]>, limit: [i32; 2]) -> [f32; 3] {
    let Some(to) = to else { return [0.; 3] };
    let time = (0..2)
        .filter_map(|i| {
            (to[i] - from[i])
                .abs()
                .saturating_mul(1000)
                .checked_div(limit[i])
        })
        .max()
        .unwrap_or(0);
    std::array::from_fn(|i| {
        if i < 2 && limit[i] != 0 && time > 0 {
            (to[i] - from[i]) as f32 * 1000. / time as f32
        } else {
            0.
        }
    })
}

/// 对照原 6A8E96…6A8FC5 的 x87 写回位模式，包含斜向和某轴最大速度为零。
#[test]
fn monk_apparition_velocity() -> Result<()> {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/pvf-script/evidence/monk-apparition.json"
    ))?;
    for c in data["movement"].as_array().unwrap() {
        let [x, y, sx, sy] = std::array::from_fn(|i| c[i].as_i64().unwrap() as i32);
        let v = hurricane_velocity([400, 230, 0], Some([400 + x, 230 + y, 0]), [sx, sy]);
        assert_eq!(
            v.map(f32::to_bits),
            [
                c[4].as_u64().unwrap() as u32,
                c[5].as_u64().unwrap() as u32,
                0
            ]
        );
    }
    Ok(())
}
