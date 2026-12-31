//! 86C750 和 86CD40 只在第二个攻击命中时申请抓咬，17 共用受体悬挂和指定命中。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::motion::{SetVelocity, SetZVelocityByHeight};
use crate::global::object::{GetDirection, GetState};
use super::*;
use crate::{
    character::{
        grab::{HoldShake, Suspension},
        state::CharacterState,
    },
    passive_object::EffectClip,
};

/// 7BD980、7BDA60 对应 CNIceTiger 和 CNShavante 的两张虚表。
pub(in crate::dungeon::battle) fn family(id: u16) -> bool {
    matches!(id, 1016 | 1017 | 10000 | 50086 | 60111)
}

pub(super) struct Parameters {
    offset: i32,
    effect: EffectClip,
    counter: Option<Counter>,
}

impl Parameters {
    /// 86C540 将前三个 int data 依次写进 +3024..+302C，前两列由公共抓咬读取器插值。
    pub(super) fn load(pvf: &Archive, mob: &Doc, id: u16) -> Result<Option<Box<Self>>> {
        if !family(id) {
            return Ok(None);
        }
        let path = if matches!(id, 1017 | 50086) {
            "common/commoneffect/animation/sbitelayer.ani"
        } else {
            "common/commoneffect/animation/itbitelayer.ani"
        };
        Ok(Some(Box::new(Self {
            counter: if matches!(id, 1017 | 50086) {
                let row = mob.field("[int data]")?;
                Some(Counter {
                    get_up: row.integer(3)?,
                    ranged: row.integer(5)?,
                    melee: row.integer(6)?,
                })
            } else {
                None
            },
            offset: mob.field("[int data]")?.integer(2)?,
            effect: EffectClip::load(pvf, path)?,
        })))
    }
}

impl Monster {
    /// 86C750 要求状态八、原攻击号一，已经登记的 17 和正在松口的 18 不再扫描受体。
    pub(in crate::dungeon::battle) fn ice_tiger_slot(&self) -> Option<usize> {
        let State::Attack(i) = self.state else {
            return None;
        };
        (self.data.attack_motion.tiger.is_some()
            && self.data.skills[i].index == 1
            && self.attack_motion.extra.is_none()
            && self.bite_packet().is_none())
        .then_some(i)
    }

    /// 86D23B 先进入状态 17，再解析受体身份。离地目标交给 86BB10 释放。
    pub(in crate::dungeon::battle) fn receive_tiger_contact(
        &mut self,
        victim: &PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if let Some(id) = victim.runtime.network_identity
            && self.ice_tiger_slot().is_some()
        {
            self.start_bite(id, now)?;
            self.bind_tiger(victim);
        }
        Ok(())
    }

    /// 接收席的 13 可以紧随 05 抵达，不依赖受体是否已更新本地动画。
    pub(in crate::dungeon::battle) fn tiger_bound(&self) -> bool {
        self.data.attack_motion.tiger.is_some() && self.attack_motion.bite.is_some()
    }

    /// 86C010 读取等级插值后的次数，每个完整主体周期计一次。
    pub(in crate::dungeon::battle) fn tiger_limit(&self) -> i32 {
        self.initial_bite_count()
    }

    /// 86BD80 保存受体原点，86BE22 以两者高度差和浮空高度决定抓咬位置。
    fn bind_tiger(&mut self, actor: &PlayerCharacter) {
        let r = &actor.runtime;
        let origin = r.position();
        if origin[2] > 0 || self.attack_motion.attachment.is_some() {
            return;
        }
        let offset = self.data.attack_motion.tiger.as_ref().unwrap().offset;
        let [x, y, _] = self.position();
        let z = self.data.floating_height + (self.hit_height() - r.height).max(0);
        self.attack_motion.attachment = Some(Box::new(attached::Binding {
            hold: Suspension {
                origin,
                position: [x + if self.right { offset } else { -offset }, y - 1, z],
                facing: GetDirection(&r.resources),
                impulse: Some([200, 200]),
                shakeable: false,
                protect_target: false,
                attached_at: Some([x, y, 0]),
            },
            limit: self.tiger_limit(),
            shake: HoldShake::new(r),
        }));
        self.native.sounds.push("HOLD");
    }

    /// 86B8E0、86BB40 等待状态九，再在主体结束时向登记的受体提交一次 13。
    pub(super) fn tiger_hit(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
        target: [u16; 2],
        count: i32,
    ) -> Result<bool> {
        let Some(actor) = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .find(|p| p.runtime.network_identity == Some(target))
        else {
            return Ok(true);
        };
        self.bind_tiger(actor);
        if self.attack_motion.attachment.is_none() {
            if party.controller {
                self.release_bite(now)?;
            }
            return Ok(true);
        }
        if GetState(&actor.runtime.action) != CharacterState::Down
            || !IsEnd(&self.animation)
            || count >= self.tiger_limit()
        {
            return Ok(true);
        }
        if party.controller {
            let [x, y, z] = self.position();
            let point = [
                (x + if self.right { 15 } else { -15 }) as f32,
                y as f32,
                (z + 45) as f32,
            ];
            self.bound_target_hit(player, party, rules, effects, now, target, count, point)?;
            if player.runtime.network_identity == Some(target) && player.runtime.hp.dead {
                self.release_bite(now)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 86BA0D、86BC6A 仅在还有下一轮时播放音效并通过 50EE10 创建一层特效。
    pub(super) fn replay_tiger_bite(&mut self, now: i32) -> Result<()> {
        if let Some(tiger) = &self.data.attack_motion.tiger {
            self.native.sounds.push("R_ICETIGER_BITE");
            self.objects.effects.push(tiger.effect.CreateDrawOnlyObject(
                now,
                self.position(),
                self.right,
            )?);
        }
        Ok(())
    }
}

/// 86B780 初始化的伤害累计和近身反击请求由实例持有，换状态时不丢弃。
#[derive(Default)]
pub(in crate::dungeon::battle) struct Shavante {
    damage: i32,
    last_hit: Option<i32>,
    melee: bool,
}

/// 86C600 的 +3040、+3048 对应第六、第七个整数，分别处理远程和近身受击。
struct Counter {
    get_up: i32,
    ranged: i32,
    melee: i32,
}

impl Monster {
    /// 86C5D1 在第一次发现目标时消费 +2698。普通冰虎和沙凡特共用构造函数。
    pub(in crate::dungeon::battle) fn install_ice_tiger(&mut self) {
        if self.data.attack_motion.tiger.is_some() {
            self.native.first_target_sound = Some("R_ICETIGER");
        }
    }

    /// 86D260 在离开冲锋时先停止组 408，避免受击中断或切换动作时原声音残留。
    pub(in crate::dungeon::battle) fn enter_ice_tiger(&mut self, previous: State) {
        if self.data.attack_motion.tiger.is_none() {
            return;
        }
        let special = self.shavante.is_some();
        if special && matches!(previous,State::Attack(i) if self.data.skills[i].index==6) {
            self.native.sound_groups.push((0x408, None));
        }
        if let State::Attack(i) = self.state {
            let slot = self.data.skills[i].index;
            if special {
                match slot {
                    0 => self.native.sounds.push("DDASH"),
                    5 => self.native.sounds.push("ICETIGER_JUMP"),
                    6 => {
                        self.native.sounds.push("ICETIGER_DASH");
                        self.native
                            .sound_groups
                            .push((0x408, Some("R_ICETIGER_DASHATK")));
                    }
                    _ => {}
                }
            }
        } else if self.state == State::Down && self.death.is_some() {
            if special {
                self.request_speech(24, Some(2), false);
            }
        }
    }

    /// 86B800 在 5074E0 返回后累加并重启计时，不能按当前生命与上限之差倒推。
    pub(in crate::dungeon::battle) fn shavante_damage(&mut self, damage: i32, now: i32) {
        if let Some(s) = &mut self.shavante {
            s.damage = s.damage.wrapping_add(damage);
            s.last_hit = Some(now);
        }
    }

    /// 86CD90 检查直接攻击者 +1C0。远程只在此处抽一次，近身将请求留至状态八。
    pub(in crate::dungeon::battle) fn shavante_contact(
        &mut self,
        ranged: bool,
        now: i32,
        draw: impl FnOnce() -> u32,
    ) -> Result<()> {
        let Some(s) = &mut self.shavante else {
            return Ok(());
        };
        if self.hp <= 0 || matches!(self.state, State::Attack(_)) {
            return Ok(());
        }
        if !ranged {
            s.melee = true;
        } else if ((draw() % 100) as i32)
            < self
                .data
                .attack_motion
                .tiger
                .as_ref()
                .unwrap()
                .counter
                .as_ref()
                .unwrap()
                .ranged
        {
            self.start_native_slot(6, now)?;
        }
        Ok(())
    }

    /// 86CEAD 先走 500A60，再抽取独立的起身攻击。两个原始 MOB 的概率均为零。
    pub(in crate::dungeon::battle) fn shavante_get_up(
        &mut self,
        player: &mut PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if !party.controller
            || !matches!(self.info.monster_type, 3 | 8)
            || self.hp <= 0
            || self.acknowledged
        {
            return Ok(());
        }
        let Some(counter) = self
            .data
            .attack_motion
            .tiger
            .as_ref()
            .and_then(|t| t.counter.as_ref())
        else {
            return Ok(());
        };
        if ((player.runtime.damage.random_value() % 100) as i32) >= counter.get_up {
            return Ok(());
        }
        for (range, slot) in [(100, 1), (300, 3)] {
            if let Some([x, _, _]) = self.enemy_in_rectangle([range, 50], player, party, apcs) {
                self.right = self.position()[0] < x;
                self.start_native_slot(slot, now)?;
                break;
            }
        }
        Ok(())
    }

    /// 86CAB0 每次受击后超过三秒才清零；累计值严格超过生命上限的 15% 才提交 6。
    pub(in crate::dungeon::battle) fn advance_shavante(
        &mut self,
        player: &mut PlayerCharacter,
        controller: bool,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        if self.hp <= 0 {
            return Ok(());
        }
        let max = self.max_hp();
        let Some(s) = &mut self.shavante else {
            return Ok(());
        };
        if s.last_hit.is_some_and(|t| now.wrapping_sub(t) > 3000) {
            s.damage = 0;
            s.last_hit = None;
        }
        if f64::from(s.damage) > 0.15 * f64::from(max) {
            s.damage = 0;
            if controller {
                self.start_native_slot(6, now)?;
                entered.clear();
                return Ok(());
            }
        }
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        let pending = std::mem::take(&mut self.shavante.as_mut().unwrap().melee);
        if !matches!(slot, 7 | 8) && !pending {
            return Ok(());
        }
        // 86C050 按原对象登记顺序查找 0x3F6，注销后重查才可再次选定。
        let trainer = player
            .objects
            .action_scene()
            .iter()
            .find(|a| a.kind == crate::action::Kind::Monster(1014) && a.alive)
            .map(|a| a.position);
        if controller
            && pending
            && trainer.is_some()
            && ((player.runtime.damage.random_value() % 100) as i32)
                < self
                    .data
                    .attack_motion
                    .tiger
                    .as_ref()
                    .unwrap()
                    .counter
                    .as_ref()
                    .unwrap()
                    .melee
        {
            self.start_native_slot(7, now)?;
            entered.clear();
            return Ok(());
        }
        if !matches!(slot, 7 | 8) {
            return Ok(());
        }
        // 86C3C0 与 86C100。第七帧开始跳向驯兽师，X/Y 分别限幅后按向量长度分配速度。
        if !self.attack_motion.landed
            && controller
            && self.attack_motion.axes.is_none()
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 7)
        {
            let mut physics = self.attack_physics();
            if self.control.target.is_some()
                && let Some([x, y, _]) = trainer
            {
                let [px, py, _] = self.position();
                let dx = (x - px).clamp(-200, 200) as f64;
                let dy = (y - py).clamp(-200, 200) as f64;
                let ms = (dx.hypot(dy) / 500.0 * 1000.0) as f32;
                if ms > 0. {
                    for (axis, v) in [dx, dy].into_iter().enumerate() {
                        SetVelocity(
                            &mut physics,
                            axis,
                            ((v * 1000.0 / f64::from(ms)) as f32).trunc(),
                        )?;
                    }
                }
            }
            physics.set_acceleration(2, BASE_GRAVITY + self.reaction.map_adjustment)?;
            SetZVelocityByHeight(&mut physics, 120)?;
            self.attack_motion.axes = Some(physics.axes);
            return Ok(());
        }
        if self.attack_motion.axes.is_some() {
            if controller {
                self.fly(map, dt)?;
            }
            if self.position[2] <= 0. && self.attack_motion.axes.as_ref().unwrap()[2].velocity <= 0.
            {
                self.attack_motion.axes = None;
                self.attack_motion.landed = true;
                self.seek_attack_frame(10, now, entered)?;
                if controller {
                    if slot == 8 {
                        self.start_native_slot(6, now)?;
                    } else {
                        self.switch(State::Waiting, now)?;
                    }
                    entered.clear();
                }
            }
        }
        Ok(())
    }
}
