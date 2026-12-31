//! 745021 的煌龙偃月。刺中与未命中在第十一帧分开，独立炫纹只负责显示，爆炸由物件命中。

pub(super) const THRUST: i32 = 0;
pub(super) const CHASERS: i32 = 1;
pub(super) const FINISH: i32 = 2;

use crate::jobs::constants::mage::{self as skill_id, DRAGON_SPEAR};

use crate::global::animation::{
    CurrentAnimationProc, GetAnimationFrameIndex, GetCurrentFrameIndex, IsEnd, ProcAnimation,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetObjectTime, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData};
use super::*;
use crate::character::grab::Grab;
use std::collections::BTreeMap;

struct Resources {
    attack: u32,
    layers: [usize; 8],
    pairs: Vec<[usize; 2]>,
    positions: [Vec<[i32; 2]>; 2],
    radius: i32,
    interval: i32,
    final_delay: i32,
    last_delay: i32,
}
struct Orb {
    slots: [usize; 2],
    vector: [i32; 2],
    half: [i32; 2],
}
#[derive(Default)]
pub(in crate::jobs) struct Spear {
    data: Option<Resources>,
    stage: Option<i32>,
    distance: Option<i32>,
    contacts: Vec<(Option<[u16; 2]>, i32)>,
    targets: BTreeMap<u32, i32>,
    pub(in crate::jobs) grips: BTreeMap<u32, Grab>,
    sounded: bool,
    orbs: Vec<Orb>,
    launched: usize,
    exploded: usize,
    last: i32,
}
impl Resources {
    /// 74544F…745538 按当次 S0 准备两列动画。保留已卸下的槽供下次复用，不能移动其他技能的索引。
    fn prepare_chasers(&mut self, fx: &mut PlayerEffects, count: usize) {
        while self.pairs.len() < count {
            let pair = self.pairs[0].map(|template| {
                let mut copy = fx.animations[template].clone();
                copy.attached = false;
                let index = fx.animations.len();
                fx.animations.push(copy);
                index
            });
            self.pairs.push(pair);
        }
    }
}
impl Spear {
    /// 枪击阶段只在第一段登记新的附着目标。
    pub(super) fn trying(&self) -> bool {
        self.stage == Some(THRUST)
    }
    /// 7450DC 的三组附层与 7453BA 的两份炫纹模板。切到命中阶段时再按实际数量扩充。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if !learned(r, skill_id::DRAGON_SPEAR) || self.data.is_some() {
            return Ok(());
        }
        let now = r.resources.now_ms;
        r.resources.motions.load_extra(a, 17, now)?;
        let mut layers = [0; 8];
        for (i, slot) in layers.iter_mut().enumerate() {
            let group = ["spearattack", "spearchaser", "speardisappear"][i / 3];
            *slot = layer(
                a,
                fx,
                now,
                &format!("dragonspear/{group}{}", i % 3 + 1),
                1 + (i % 3) as i32,
                // 745884 仅收招第一层用 1，7457DF 和 7457FB 的两份单帧枪身必须持续可见。
                i == 6,
            )?;
        }
        let mut positions = [vec![], vec![]];
        for (j, p) in positions.iter_mut().enumerate() {
            let path = format!(
                "character/mage/effect/animation/dragonspear/chaser{}.ani",
                j + 1
            );
            let ani = dnf_pvf::ani::Animation::parse_for_playback(&a.read(&path)?)?;
            *p = ani.frames.iter().map(|f| f.image_position).collect();
            ensure!(p.len() >= 8, "DragonSpear chaser sequence too short");
        }
        let pairs = vec![[
            layer(a, fx, now, "dragonspear/chaser1", 2, false)?,
            layer(a, fx, now, "dragonspear/chaser2", 2, false)?,
        ]];
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/mage.sd")?)?;
        self.data = Some(Resources {
            attack: load_attack(a, r, 15)?,
            layers,
            pairs,
            positions,
            radius: sd.int("ds chaser distance")?,
            interval: sd.int("ds chaser term")?,
            final_delay: sd.int("ds final bomb delay")?,
            last_delay: sd.int("ds last delay")?,
        });
        Ok(())
    }
    /// 737015 确认攻击段已接触的活动目标，5D7ED0 的独立偏移只抽取一次。
    pub(in crate::jobs) fn bind(&mut self, r: &mut CharacterRuntime, key: u32) {
        if self.stage == Some(THRUST) {
            self.targets
                .entry(key)
                .or_insert_with(|| (r.damage.random_value() % 30) as i32 - 15);
        }
    }
    /// 未附着目标时不扫描地图。
    pub(super) fn has_targets(&self) -> bool {
        !self.targets.is_empty()
    }
    /// 原目标离场时不再让同一编号的下一实例沿用旧偏移。
    pub(super) fn retain(&mut self, present: impl Fn(u32) -> bool) {
        self.targets.retain(|&k, _| present(k));
    }
    /// 5D7F45 以枪尖推进的三段位置夹持，同一攻击可同时夹持多个目标。
    pub(in crate::jobs) fn offset(
        &self,
        r: &CharacterRuntime,
        key: u32,
        height: i32,
    ) -> Option<[i32; 3]> {
        let delta = self.targets.get(&key)?;
        let f = r.resources.motions.motion_snapshot()?.frame;
        Some([
            [135, 173, 322][(f - 7).clamp(0, 2) as usize] + delta,
            0,
            (42 - height / 2).max(0),
        ])
    }
    /// 737048 先记录命中的每一个活动对象，随后才检查其是否可抓取。
    pub(super) fn contact(&mut self, target: Option<[u16; 2]>, position: [i32; 3]) {
        if self.stage == Some(THRUST) {
            self.contacts.push((target, position[0]));
        }
    }
    /// 7453DF…745444 读取确认时的横坐标，按面向求距，从零开始取最大值。
    fn farthest(&self, r: &CharacterRuntime, scene: &[crate::action::Candidate]) -> i32 {
        // 7453B0 观察席收到阶段一而尚未取得 13 的命中表时直接写 0x142。
        if self.contacts.is_empty() {
            return 0x142;
        }
        let x = GetXPos(r);
        let sign = if GetDirection(&r.resources) == MovementDirection::Right {
            1
        } else {
            -1
        };
        self.contacts
            .iter()
            .map(|&(id, start)| {
                let at = id.and_then(|identity| scene.iter().find(|v| v.network == Some(identity)));
                let current = at.map_or_else(
                    || {
                        // 在本帧的场景快照尚未建立时，已附着者可从共用位置函数取回当前偏移。
                        let key = id.map(crate::global::network::GetObjectId);
                        key.and_then(|k| self.offset(r, k, 0))
                            .map_or(start, |pos| x + sign * pos[0])
                    },
                    |v| v.position[0],
                );
                sign * (current - x)
            })
            .fold(0, i32::max)
    }
    /// 745367 与 745849 共用原主体第十一帧；结束层的时钟独立于已发出的 23031/23032。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        mut e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        impacts: &mut impact::Impacts,
        scene: &[crate::action::Candidate],
    ) -> Result<()> {
        let &[stage] = e.arguments.as_slice() else {
            anyhow::bail!("bad DragonSpear stage")
        };
        ensure!(
            learned(r, skill_id::DRAGON_SPEAR)
                && matches!(
                    (self.stage, stage),
                    (None, THRUST) | (Some(THRUST), CHASERS | FINISH) | (Some(CHASERS), FINISH)
                ),
            "invalid DragonSpear transition"
        );
        let data = self.data.as_ref().context("missing DragonSpear")?;
        let now = r.resources.now_ms;
        basic::begin_extra(r, 17, (stage == THRUST).then_some(data.attack))?;
        super::super::melee::Melee::stop(r, 2, speed(r, DRAGON_SPEAR, m))?;
        let s = &r.skills.skills[&DRAGON_SPEAR];
        if stage == THRUST {
            SetCurrentAttackBonusRate(
                &mut r.resources.motions.attack,
                GetAttackBonusRate(s, 0, Some(m)) - 100,
            );
        }
        if stage != THRUST {
            e.reset_body_motion = false;
        }
        basic::finish_motion(r, e)?;
        if stage != THRUST {
            r.resources.motions.seek_frame(11, now)?;
            CurrentAnimationProc(&mut r.resources.motions, now)?;
        }
        for i in data.layers {
            fx.animations[i].attached = false;
        }
        for &i in &data.layers[match stage {
            THRUST => 0..3,
            CHASERS => 3..6,
            _ => 6..8,
        }] {
            show(r, fx, i)?;
        }
        self.stage = Some(stage);
        match stage {
            THRUST => {
                impacts.clear();
                self.distance = None;
                self.contacts.clear();
                self.sounded = false;
                self.targets.clear();
                r.resources.play("YELLOWD_CHARGE");
                r.resources.play("WZ_YELLOWD_01");
            }
            CHASERS => {
                let x = self.farthest(r, scene);
                let n = usize::try_from(GetIntData(&r.skills.skills[&DRAGON_SPEAR], 0, Some(m)))?;
                ensure!(n > 0, "invalid DragonSpear count");
                let data = self.data.as_mut().context("missing DragonSpear")?;
                data.prepare_chasers(fx, n);
                self.distance = Some(x);
                self.launched = 0;
                self.exploded = 0;
                self.orbs.clear();
                impacts.expect(None, n as i32);
                let initial = r.damage.random_value() % 30;
                let mut angles = (0..n)
                    .map(|i| ((i * 360 / n) as u32 + initial) as f64)
                    .collect::<Vec<_>>();
                for (i, &slots) in data.pairs[..n].iter().enumerate() {
                    let angle = crate::global::math::ToRadian(angles
                        .remove(r.damage.random_value() as usize % angles.len()));
                    let delta = [crate::global::math::Cos(angle) as f32, crate::global::math::Sin(angle) as f32]
                        .map(|v| f64::from(v) * f64::from(data.radius));
                    self.orbs.push(Orb {
                        slots,
                        vector: delta.map(|v| v as i32),
                        half: delta.map(|v| (v * 0.5) as i32),
                    });
                    for slot in slots {
                        let l = &mut fx.animations[slot];
                        l.offset = [x, -43];
                        crate::global::animation::SetFrameDelayTime(&mut std::sync::Arc::make_mut(&mut l.animation.clip).frames[5], data.interval * i as i32);
                        show(r, fx, slot)?;
                    }
                }
                r.resources.play("YELLOWD_BALLOUT");
            }
            _ => {
                self.targets.clear();
                for o in self.orbs.drain(..) {
                    for i in o.slots {
                        fx.animations[i].attached = false;
                    }
                }
                r.resources.play("YELLOWD_DISAPPEAR");
            }
        }
        Ok(())
    }
    /// 73CE20、73CF87、73FF4E 按首层动画的实际结束位、爆炸时钟和尾段延时依次推进。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        impacts: &mut impact::Impacts,
    ) -> Result<()> {
        let Some(stage) = self.stage else {
            return Ok(());
        };
        let data = self.data.as_ref().context("missing DragonSpear")?;
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let t = GetObjectTime(r);
        let state = GetState(&r.action);
        match stage {
            THRUST => {
                if GetCurrentFrameIndex(&body) >= 7 && !self.sounded {
                    r.resources.play("YELLOWD_ATK");
                    r.resources.play("WZ_YELLOWD_02");
                    self.sounded = true;
                }
                if GetCurrentFrameIndex(&body) >= 11 {
                    phase(r, state, vec![if self.contacts.is_empty() { FINISH } else { CHASERS }]);
                }
            }
            CHASERS => {
                let count = self.orbs.len();
                for orb in &self.orbs[self.exploded.min(count)..] {
                    for (j, &slot) in orb.slots.iter().enumerate() {
                        let clock = &mut fx.animations[slot].animation;
                        ProcAnimation(clock, r.resources.now_ms)?;
                        if let Some(f @ 0..=6) = GetAnimationFrameIndex(clock) {
                            let points = &data.positions[j];
                            let d = if f == 0 { orb.half } else { orb.vector };
                            clock.image_position_offset =
                                std::array::from_fn(|i| points[7][i] + d[i] - points[f][i]);
                        } else {
                            clock.image_position_offset = [0; 2];
                        }
                    }
                }
                if self.launched < count
                    && GetAnimationFrameIndex(
                        &fx.animations[self.orbs[self.launched].slots[0]].animation,
                    )
                    .is_some_and(|f| f >= 6)
                {
                    self.launched += 1;
                    r.resources.play("YELLOWD_BALLIN");
                }
                let last = self.exploded == count;
                if self.exploded > count {
                    if t.wrapping_sub(self.last) >= data.last_delay {
                        phase(r, state, vec![FINISH]);
                    }
                } else if if last {
                    t.wrapping_sub(self.last) >= data.final_delay
                } else {
                    IsEnd(&fx.animations[self.orbs[self.exploded].slots[0]].animation)
                } {
                    if IsMyControlObject(r) {
                        let mut p = r.position();
                        let mut x = self.distance.context("missing spear distance")?;
                        let z = if last {
                            43
                        } else {
                            (r.damage.random_value() % 60) as i32 + 13
                        };
                        if !last {
                            x += (r.damage.random_value() % 60) as i32 - 30;
                        }
                        p[0] += if GetDirection(&r.resources) == MovementDirection::Right {
                            x
                        } else {
                            -x
                        };
                        p[2] += z;
                        impacts.create(r, m, w, if last { impact::DRAGON_SPEAR_FINAL } else { impact::DRAGON_SPEAR_EXPLOSION }, p, None)?;
                    }
                    if !last {
                        for i in self.orbs[self.exploded].slots {
                            fx.animations[i].attached = false;
                        }
                    }
                    let shake = if last {
                        Some([8, 500])
                    } else {
                        r.skills.skills[&DRAGON_SPEAR].shake_screen(-1)
                    };
                    if let Some(v) = shake {
                        w.outputs.push((
                            0,
                            r.position(),
                            GetDirection(&r.resources) == MovementDirection::Right,
                            crate::action::Command::Shake(v),
                        ));
                    }
                    self.last = t;
                    self.exploded += 1;
                }
            }
            _ => {
                if IsEnd(&fx.animations[data.layers[7]].animation) {
                    phase(r, CharacterState::Standing, vec![]);
                }
            }
        }
        Ok(())
    }
    /// 离开枪击动作时移除持有的原始层和身份，独立物件保持原有的剩余生命周期。
    pub(super) fn clear(&mut self, fx: &mut PlayerEffects) {
        if self.stage.take().is_none() {
            return;
        }
        self.targets.clear();
        self.contacts.clear();
        if let Some(data) = &self.data {
            for i in data.layers {
                fx.animations[i].attached = false;
            }
        }
        for o in self.orbs.drain(..) {
            for i in o.slots {
                fx.animations[i].attached = false;
            }
        }
    }
}
