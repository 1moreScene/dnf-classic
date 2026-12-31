//! 693890 选敌与 5D7720 命中分属不同控制席。附着以后，接触点随目标移动。
use crate::global::animation::{IsEnd, ProcAnimation, SetAnimationCurrentTimeByFrame};
use super::*;
use crate::{combat::hit_history::HitHistory, interval_timer::IntervalTimer};
use dnf_protocol::{nudp::PeerMessage, peer::SkillTargetPacket};

impl Device {
    /// 693D80 等在阶段四开始解体。69ED14 仅在阶段五进入同一批 6B8810。
    pub(super) fn fusion_exit(&self, index: u32) -> bool {
        matches!((index, self.phase), (FLUORE_RASA | LANTERN_FACTORY | FROST_SPIN_MACHINE, FUSION_ENDING) | (FUSION_END, PLUTO_END))
    }
}

impl ObjectWorld {
    /// 693C9E、693890 逐次补充未登记的敌人，按场景原顺序发送 WORD 计数，保留已移出范围的受体。
    pub(crate) fn fluore_targets(
        &mut self,
        owner: Identity,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| !o.dead && o.fluore_circle() && o.isMyControlObject())
        else {
            return Ok(());
        };
        let o = &mut self.instances[i];
        let center = o.position();
        let Some(s) = o.mage_device.as_mut() else {
            return Ok(());
        };
        if s.phase != FUSION_OPERATING || !s.scan.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            return Ok(());
        }
        let (radius, height) = (s.radius, s.height);
        let o = &self.instances[i];
        let targets = self.collect_area(owner, center, radius, false, |c, _| {
            let id = c.network?;
            (c.position[2] <= height && !o.mage_device.as_ref()?.rasa.contains_key(&id))
                .then_some(id)
        });
        if targets.is_empty() {
            return Ok(());
        }
        let o = &mut self.instances[i];
        o.bind_fluore(&targets, now);
        if let Some(identity) = o.peer_id {
            out.push(
                SkillTargetPacket {
                    identity,
                    skill: FLUORE_TARGETS,
                    targets,
                }
                .message()?,
            );
        }
        Ok(())
    }

    /// 693E50 逐项按双标识查对象，远端不再按位置筛选。迟到名单不能重置已挂接的时钟。
    pub(crate) fn receive_fluore_targets(&mut self, p: SkillTargetPacket, now: i32) -> bool {
        let Some(o) = self
            .instances
            .iter_mut()
            .find(|o| o.remote && !o.dead && o.fluore_circle() && o.peer_id == Some(p.identity))
        else {
            return false;
        };
        let Some(s) = o.mage_device.as_ref() else {
            return false;
        };
        if s.phase == FUSION_ENDING || p.skill != FLUORE_TARGETS || p.targets.is_empty() {
            return false;
        }
        let mut ids = std::collections::BTreeSet::new();
        if p.targets
            .iter()
            .any(|id| !ids.insert(*id) || s.rasa.contains_key(id))
        {
            return false;
        }
        let targets: Vec<_> = p
            .targets
            .into_iter()
            .filter(|id| {
                self.scene.iter().any(|c| {
                    c.network == Some(*id)
                        && c.alive
                        && !matches!(c.kind, crate::action::Kind::Passive(_))
                })
            })
            .collect();
        if targets.is_empty() {
            return false;
        }
        o.bind_fluore(&targets, now);
        true
    }
}

impl PassiveObject {
    /// 693190 只给电圈安装异常及选人计时器，其他三个觉醒物件各自推进。
    pub fn fluore_circle(&self) -> bool {
        self.definition.index == FLUORE_RASA && self.mage_device.is_some()
    }

    /// 5D74F0、5D7706 按第一幅 Hold 的第零帧时长建立首个期限，后续按 S1 取计划时刻。
    fn bind_fluore(&mut self, targets: &[Identity], now: i32) {
        let factory::Class::Device(d) = &self.definition.class else {
            return;
        };
        let first = rasa_render::delay(&d.rasa_clips);
        let Some(s) = self.mage_device.as_mut() else {
            return;
        };
        for &id in targets {
            let mut t = IntervalTimer::new(s.interval[0], -1, false, true);
            t.resetInstant(now.wrapping_add(first));
            s.rasa.insert(id, t);
            s.rasa_bound.insert(id, now);
        }
        self.attack_enabled = true;
    }

    /// 693F90 仅撤销退场对象。5D77A6 每个挂接有独立时钟，清理自己的上轮去重键。
    pub(super) fn advance_rasa_holds(&mut self, s: &mut Device, now: i32) -> Result<()> {
        s.targets.clear();
        if s.phase == FUSION_OPERATING || s.phase == FUSION_ENDING && now == s.start {
            s.rasa.retain(|id, t| {
                let key = s
                    .rasa_keys
                    .get(id)
                    .copied()
                    .unwrap_or_else(|| HitHistory::party_target(*id));
                if !self.scene.iter().any(|c| c.network == Some(*id) && c.alive) {
                    self.history.objects.remove(&key);
                    s.rasa_bound.remove(id);
                    s.rasa_hits.remove(id);
                    s.rasa_keys.remove(id);
                    return false;
                }
                if t.isOnEvent(now) {
                    self.history.objects.remove(&key);
                    s.targets.push(*id);
                }
                true
            });
        }
        self.attack_enabled = !s.rasa.is_empty() && (s.phase == FUSION_OPERATING || now == s.start);
        self.advance_rasa_layers(s, now)?;
        Ok(())
    }

    /// 69365D～6936B7 为三份未挂接的雷光各选独立起始帧，693CC2 结束才按 6490E0 取偏移。
    pub(crate) fn fusion_graphics(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        if self.dead {
            return Ok(());
        }
        let [x, y, z] = self.position();
        let factory::Class::Device(d) = &self.definition.class else {
            return Ok(());
        };
        let Some(s) = self.mage_device.as_mut() else {
            return Ok(());
        };
        if s.phase == FUSION_OPERATING && self.definition.index == FLUORE_RASA {
            if s.pending_thunder.is_empty() {
                for clip in &d.etc[11..=13] {
                    let mut layer = clip.start(now, 0.)?;
                    SetAnimationCurrentTimeByFrame(
                        &mut layer.clock,
                        (scene.random_value() % 6) as i32,
                        now,
                    )?;
                    s.pending_thunder.push(layer);
                }
            }
            for (n, first) in s.pending_thunder.iter_mut().enumerate() {
                let clip = &d.etc[n + 11];
                let active = self.attached.iter_mut().find(|a| clip.owns(&a.clock));
                let finished = if let Some(layer) = active.as_ref() {
                    IsEnd(&layer.clock)
                } else {
                    ProcAnimation(&mut first.clock, now)?;
                    IsEnd(&first.clock)
                };
                if !finished {
                    continue;
                }
                let mut next = clip.start(now, 0.)?;
                next.offset = crate::passive_object::tombstone::Rain::area_offset(230, || {
                    scene.random_value()
                });
                next.layer = 3;
                if let Some(a) = active {
                    *a = next
                } else {
                    self.attached.push(next)
                }
            }
        } else if s.fusion_exit(self.definition.index) {
            // DC5318、DC6170、DC5464 / 6B8810。每处四个流，原 +38 达 200 即停，已发出的图形由场景回收。
            let sign = if self.motion.right { 1 } else { -1 };
            let (base, groups): (f32, &[(i32, i32, i32, i32)]) = match self.definition.index {
                FLUORE_RASA => (
                    1.1,
                    &[
                        (150, 130, 30, 10),
                        (100, 20, -50, 10),
                        (0, -130, -20, 10),
                        (50, -20, 45, 10),
                    ],
                ),
                LANTERN_FACTORY => (1.1, &[(80, 50, 5, 20), (0, -30, 5, 80)]),
                FROST_SPIN_MACHINE => (1.2, &[(170, 20, 5, 100), (70, -20, 5, 20)]),
                FUSION_END => (1.1, pluto::FIRE),
                _ => return Ok(()),
            };
            for (i, &(delay, dx, dy, dz)) in groups.iter().enumerate() {
                if now.wrapping_sub(s.start) < delay || s.fire_start[i].is_some() {
                    continue;
                }
                s.fire_start[i] = Some(now);
                let scale = (f64::from(base) + i as f64 * f64::from(0.1_f32)) as f32;
                for source in &d.fire {
                    crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(
                            source,
                            [x + sign * dx, y + dy, z + dz],
                            scale,
                            now,
                        ), &mut self.motion_emitters);
                }
            }
            self.motion_emitters
                .retain(|e| now.wrapping_sub(e.start) < 200);
        }
        Ok(())
    }

    /// 693C3B、699112、69477D 进入状态四，结束声组并开始各自的解体粒子。电圈受体同时淡出。
    pub(crate) fn finish_fusion_device(&mut self, now: i32) {
        let (path, dz) = match self.definition.index {
            FLUORE_RASA => (
                "passiveobject/character/mage/particle/fluorerasadestroy.ptl",
                30,
            ),
            LANTERN_FACTORY => (
                "passiveobject/character/mage/particle/lanternfactorydestroy.ptl",
                50,
            ),
            FROST_SPIN_MACHINE => (
                "passiveobject/character/mage/particle/frostspindestroy.ptl",
                75,
            ),
            _ => return,
        };
        if let Some(s) = self.mage_device.as_mut()
            && s.phase != FUSION_ENDING
        {
            s.phase = FUSION_ENDING;
            s.start = now;
            self.attached.clear();
            self.stop_motion_sound();
            if self.definition.index == FLUORE_RASA {
                self.class_sound("ANTIGRAVITY_EXP");
            }
            let [x, y, z] = self.position();
            self.outputs.push((
                self.id,
                [x, y, z + dz],
                self.motion.right,
                Command::ParticleAt(path.into()),
            ));
        }
    }

    /// 5D77B7 由受体控制席发起，位置取受体的 X、Y 及半身高度，不受施术者后续转向影响。
    pub(in crate::passive_object) fn fluore_contact(
        &self,
        id: Identity,
        [x, y, z]: [i32; 3],
        height: i32,
        received: bool,
    ) -> Option<crate::collision::CollisionBox> {
        let s = self.mage_device.as_ref()?;
        (!self.dead
            && self.attack_enabled
            && s.rasa.contains_key(&id)
            && (received || s.targets.contains(&id)))
        .then(|| crate::global::attack::GetActObjectOffsetBoundRect([x, y, z], [0, 0, height / 2]))
    }

    /// 5D77A6 不到首击或下一次 S1 的帧不遍历全场。
    pub(in crate::passive_object) fn fluore_due(&self) -> bool {
        self.fluore_circle()
            && self.attack_enabled
            && self
                .mage_device
                .as_ref()
                .is_some_and(|s| !s.targets.is_empty())
    }

    /// 地图怪物与召唤物的历史键格式不同，按实际写入的键清除这个受体的上一轮命中。
    pub(crate) fn fluore_history(&mut self, id: Identity, key: u32) {
        if self.fluore_circle()
            && let Some(s) = self.mage_device.as_mut()
        {
            s.rasa_keys.insert(id, key);
        }
    }

    /// 6937C0 首次非 STUCK 对已登记的受体使用 100%，此后使用 69328A 保存的 L1。
    pub(in crate::passive_object) fn fluore_first(&self, id: Identity) -> bool {
        self.fluore_circle()
            && self
                .mage_device
                .as_ref()
                .is_some_and(|d| d.rasa.contains_key(&id) && !d.rasa_hits.contains(&id))
    }

    /// 693866 只在实际命中后计次，未命中不占首击，下一目标独立判断。
    pub(in crate::passive_object) fn fluore_success(&mut self, id: Identity) {
        if self.fluore_circle()
            && let Some(s) = self.mage_device.as_mut()
        {
            s.rasa_hits.insert(id);
        }
    }
}
