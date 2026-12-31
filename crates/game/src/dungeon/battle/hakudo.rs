//! CNThiefHakudo 的反击、变身及受击恢复。保留各自时钟，换动作不撤回已经发出的召唤。
use dnf_pvf::equipment::change_status as stat;
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::{active_status::ActiveStatus, native_aura::CNAuraChangeStatusMaster},
    passive_object::EffectClip,
};

pub(super) struct Parameters {
    pub basis: i32,
    pub child: (u16, usize),
    delay: i32,
    speed: [i32; 2],
    burn: [i32; 2],
    stay: Arc<Motion>,
    walk: Arc<Motion>,
    cloud: EffectClip,
    warp: EffectClip,
}

impl Parameters {
    /// 878CD0 从各自 MOB 读第 4 至 10 列，879643 的犬形移动没有在 MOB 中另列一行。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        basis: i32,
        doc: &Doc,
        load: impl Fn(&str, usize, Option<&str>) -> Result<Option<Motion>>,
    ) -> Result<Option<Arc<Self>>> {
        if !native_rtti::hakudo(id) {
            return Ok(None);
        }
        let d = doc.field("[int data]")?;
        Ok(Some(Arc::new(Self {
            basis,
            child: (d.integer(5)?.try_into()?, d.integer(6)?.try_into()?),
            delay: d.integer(4)?,
            speed: [d.integer(7)?, d.integer(8)?],
            burn: [d.integer(9)?, d.integer(10)?],
            stay: Arc::new(
                load(
                    "[waiting motion]",
                    0,
                    Some("monster/thief/hakudoanimation/dogstay.ani"),
                )?
                .context("DogStay")?,
            ),
            walk: Arc::new(
                load(
                    "[move motion]",
                    0,
                    Some("monster/thief/hakudoanimation/dogmove.ani"),
                )?
                .context("DogMove")?,
            ),
            cloud: EffectClip::load(pvf, "monster/thief/hakudoanimation/warpcloud.ani")?,
            warp: EffectClip::load(pvf, "monster/thief/commonani/changeeffect.ani")?,
        })))
    }
}

#[derive(Default)]
pub(super) struct Instance {
    attempts: u8,
    counter: Option<i32>,
    origin: Option<([i32; 3], bool)>,
    dog: Option<i32>,
    transform: Option<([i32; 3], bool)>,
    pub aura: Option<CNAuraChangeStatusMaster>,
    pub armor: bool,
}

impl Monster {
    /// 8790EB 检查形态标志，行走和站立都属于原状态零。
    pub(super) fn hakudo_dog(&self) -> bool {
        self.hakudo.as_ref().is_some_and(|s| s.dog.is_some())
    }

    /// 879643…879785 只替换动作表前两项，受击、倒地等仍然读原表。
    pub(super) fn dog_motion(&self, state: State) -> Option<Arc<Motion>> {
        let p = self.data.hakudo.as_ref()?;
        if !self.hakudo_dog() {
            return None;
        }
        match state {
            State::Moving => Some(p.walk.clone()),
            State::Waiting => Some(p.stay.clone()),
            _ => None,
        }
    }

    /// 879450 保存进入原槽时的位置，避免后到的 04 改变法阵和消失层的原点。
    pub(super) fn enter_hakudo(&mut self, previous: State, now: i32) {
        let origin = (self.position(), self.right);
        let s = self.hakudo.as_mut().unwrap();
        if matches!(previous,State::Attack(i) if self.data.skills[i].index==0)
            || matches!(self.state, State::Waiting | State::Moving)
        {
            s.armor = false;
        }
        let State::Attack(i) = self.state else { return };
        match self.data.skills[i].index {
            0 | 1 => {
                self.native.sounds.push("R_THIEF_KNIFE_ATK");
                self.request_speech(24, Some(2), false);
            }
            3 => {
                self.native.sounds.push("HAKUDO_LAUGH");
                s.origin = Some(origin);
                s.counter = Some(now);
            }
            4 if s.dog.is_none() => {
                s.transform = Some(origin);
                s.dog = Some(now);
                let p = self.data.hakudo.as_ref().unwrap();
                // 879895 与 82382B 的虚表一致，3000 在这里是光环半径。
                s.aura = Some(CNAuraChangeStatusMaster::owner(
                    3000,
                    [stat::MOVE_SPEED, stat::ATTACK_SPEED]
                        .into_iter()
                        .zip(p.speed)
                        .map(|(kind, value)| crate::global::status::CreateChangeStatus(
                            kind,
                            true,
                            value as f32,
                        ))
                        .collect(),
                ));
                self.native.sounds.push("WAVE_CREATE");
            }
            5 => self.native.sounds.push("SQUARESWDC_01"),
            _ => {}
        }
    }

    /// 8799A6 直接调用 +42C，双方从状态八各自装入灼伤。首项为零，范围伤害由公用状态时钟产生。
    fn start_hakudo_dog(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        let s = self.hakudo.as_mut().unwrap();
        let Some((point, right)) = s.transform.take() else {
            return Ok(());
        };
        let now = s.dog.unwrap();
        let p = self.data.hakudo.as_ref().unwrap();
        p.cloud
            .emit(&mut player.particles, point, right, None, now)?;
        let [damage, interval] = p.burn;
        let kind = ActiveStatus::Burn;
        let slot = AttackActiveStatus {
            status: kind as i32,
            level: 30,
            duration: 3000,
            parameters: vec![0, damage, 0, interval],
            ..Default::default()
        };
        let source = self.status_source();
        self.monster_statuses(&player.runtime.resources.statuses)
            .set_monster(kind, &slot, source, now)?;
        Ok(())
    }

    /// 879170、879ACE 共用原形动作。即使仍停在状态零也必须重新绑定当前主体。
    fn end_hakudo_dog(&mut self, player: &mut PlayerCharacter, now: i32) -> Result<()> {
        let s = self.hakudo.as_mut().unwrap();
        s.dog = None;
        s.aura = None;
        self.data.hakudo.as_ref().unwrap().cloud.emit(
            &mut player.particles,
            self.position(),
            self.right,
            None,
            now,
        )?;
        if matches!(self.state, State::Waiting | State::Moving) {
            self.changed_motion = self
                .action_files
                .get(&self.action_slot(self.state))
                .cloned();
            self.animation = CNRDAnimation::from_action(self.attack_body().clip.clone(), now)?;
            if let Some(speed) = self.motion_speed(self.state) {
                self.animation.set_speed(speed)?;
            }
            self.refresh_instance_clip();
        }
        Ok(())
    }

    /// 879AA0 先解除犬形，879D6C 由控制端通过 +428 通知解除灼伤，然后才进入 50A220。
    pub(super) fn hit_hakudo(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        if !self.hakudo_dog() {
            return Ok(());
        }
        self.start_hakudo_dog(player)?;
        self.end_hakudo_dog(player, now)?;
        if controller {
            let source = self.status_source();
            let id = self.identity();
            let kind = ActiveStatus::Burn;
            let slot = AttackActiveStatus {
                status: kind as i32,
                ..Default::default()
            };
            self.monster_statuses(&player.runtime.resources.statuses)
                .request_monster_status(id, kind, &slot, source, now)?;
        }
        Ok(())
    }

    /// 87956F 只限制召唤次数。7B29B0 在原地发一次特效，越过最远目标后由 04 同步新位置。
    fn hakudo_warp(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        controller: bool,
    ) -> Result<()> {
        let s = self.hakudo.as_mut().unwrap();
        let Some((point, right)) = s.origin.take() else {
            return Ok(());
        };
        let now = s.counter.unwrap();
        let p = self.data.hakudo.clone().unwrap();
        if controller && s.attempts < 3 {
            s.attempts += 1;
            self.summon_circle_children(map, p.basis, &[p.child], point, right);
        }
        let players = std::iter::once(&*player).chain(others.iter().copied());
        if let Some(([x, y, _], _)) = self.warp_target(point, 0, players) {
            p.warp
                .emit(&mut player.particles, point, right, None, now)?;
            if controller {
                let forward = point[0] < x;
                self.place_warp(
                    map,
                    [x + if forward { 50 } else { -50 }, y, point[2]],
                    forward,
                );
            }
        }
        Ok(())
    }

    /// 8790C0 变犬期间返回状态零。879351 严格超过 D4 才经 7B22E0 追击，05 决定接收端动作。
    pub(super) fn advance_hakudo(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        controller: bool,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        let old = self.state;
        self.hakudo_warp(player, others, map, controller)?;
        if let Some(start) = self.hakudo.as_ref().unwrap().dog {
            self.start_hakudo_dog(player)?;
            let expired = now.wrapping_sub(start) > 3000;
            if expired {
                self.end_hakudo_dog(player, now)?;
                entered.clear();
            }
            if controller && (expired || !matches!(self.state, State::Waiting | State::Moving)) {
                self.switch(State::Waiting, now)?;
            }
        }
        if self
            .hakudo
            .as_ref()
            .unwrap()
            .counter
            .is_some_and(|start| now.wrapping_sub(start) > self.data.hakudo.as_ref().unwrap().delay)
        {
            self.request_speech(24, Some(3), false);
            self.native.sounds.push("HAKUDO_SKILL");
            if self.state_packet().state == 17 {
                return Ok(());
            }
            self.hakudo.as_mut().unwrap().counter = None;
            if controller
                && self.hold_packet().is_none_or(|(state, _)| state != 14)
                && let Some(slot) = self.data.attack_slot(0)
            {
                self.switch(State::Attack(slot), now)?;
                entered.clear();
            }
            self.hakudo.as_mut().unwrap().armor = true;
        }
        if self.state != old {
            entered.clear();
        }
        Ok(())
    }
}
