//! 83A7D0、83CDF0 选招，83A530、83C7D0 在退出状态 17 时兑现。施法类型是实例字段。
use super::*;
use crate::character::flame_aura::Definition;
use dnf_protocol::peer::WarningData;

pub(super) struct Parameters {
    pub child: u16,
    fire_cast_rate: u32,
    flame: Option<Arc<Definition>>,
}

impl Parameters {
    /// 43E640 读取原 MOB 的槽 2。两个职业共享施法入口，火焰光环只在 CNVinoshu 装入。
    pub(super) fn load(pvf: &Archive, mob: &Doc, id: u16) -> Result<Option<Self>> {
        let fire = native_rtti::vinoshu(id);
        if !fire && !native_rtti::keraha(id) {
            return Ok(None);
        }
        // 83C8CC → 5E76A0，+7C 是攻击力，+80 是间隔。5E740A 从 +70 子对象取两者。
        Ok(Some(Self {
            child: mob.field("[int data]")?.integer(2)?.try_into()?,
            // 83CE97 的 +1D8 读 D3。悬空城两份三项表没有这项。
            fire_cast_rate: if fire && mob.field("[int data]")?.values.len() > 3 {
                mob.field("[int data]")?.integer(3)?.max(0) as u32
            } else { 0 },
            flame: if fire {
                Some(Definition::load(pvf, 180, 25, 3000)?)
            } else {
                None
            },
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spell {
    Enchant,
    Summon,
    Spike,
}

#[derive(Default)]
pub(super) struct Instance {
    pub hit: Option<i32>,
    pub cast: Option<Spell>,
    pending: Option<Spell>,
    pub summoned: u8,
    cross: bool,
    pub receive_spike: bool,
    spoken: bool,
    pub received_cross: u8,
}

impl Monster {
    /// 83A050、83B8B0 遍历同队活动对象，距离上界不包含在内。
    fn caster_allies(&self) -> usize {
        use crate::action::Kind;
        let radius = self.sight.unwrap_or(0) * 2;
        self.vapor
            .scene
            .iter()
            .filter(|a| {
                a.alive
                    && a.team == Some(self.team().into())
                    && matches!(a.kind, Kind::Monster(_) | Kind::Apc | Kind::Character(_))
                    && crate::global::motion::GetDistanceObject(self.position(), a.position, false) < radius
            })
            .take(2)
            .count()
    }

    /// 83A890、83CE97 的请求共用同一个 +3014。后提交的附魔可以覆盖前一次施法。
    pub(super) fn sorceress_mode(
        &mut self,
        target: bool,
        now: i32,
        mut draw: impl FnMut() -> u32,
    ) -> Result<bool> {
        self.advance_native_ai_mode_base(target, now)?;
        let ice = native_rtti::keraha(self.info.monster_index);
        match self.native_ai_mode.mode {
            0 if ice => self.change_native_ai_mode(16, now)?,
            0 => self.initialize_native_ai_mode(now)?,
            13..=15 if target => self.change_native_ai_mode(4, now)?,
            4 | 16 if !target => self.change_native_ai_mode(13, now)?,
            4 | 16 if self.state != State::Custom(0) => {
                let caster = self.sorceress.as_ref().unwrap();
                let can_summon = caster.summoned < 5 && caster.pending != Some(Spell::Summon);
                if now.wrapping_sub(caster.hit.unwrap_or(self.created)) > 10000 {
                    if ice && self.low_health_condition() && self.native_ai_mode.mode == 4 {
                        self.sorceress.as_mut().unwrap().cross = true;
                    }
                    self.change_native_ai_mode(16, now)?;
                }
                let mut next = None;
                // 83CEA5 即使槽 3 缺失仍消耗一次抽样。悬空城的 CNVinoshu 没有该槽。
                let roll = draw() % 100;
                if !ice && roll < self.data.sorceress.as_ref().unwrap().fire_cast_rate {
                    // 83CEE6 同样写 +3014 = 2，后续附魔或召唤仍可覆盖。
                    next = Some(Spell::Spike);
                    self.native.sounds.push("VINO_CAST");
                }
                if ice && roll < 10 {
                    next = Some(Spell::Spike);
                    if draw() % 100 < 30 {
                        self.native.sounds.push("KERA_CAST");
                    }
                }
                let mut allow_enchant = true;
                if can_summon && draw() % 300 < 5 {
                    if (!ice || matches!(self.condition, Some([2, 0] | [0, _])))
                        && self.caster_allies() < 2
                        && self.hp >= self.max_hp() / 10
                    {
                        next = Some(Spell::Summon);
                        self.native
                            .sounds
                            .push(if ice { "KERA_COMMAND" } else { "VINO_COMMAND" });
                    } else {
                        allow_enchant = false;
                    }
                }
                if allow_enchant && draw() % 100 < if ice { 1 } else { 3 } {
                    next = Some(Spell::Enchant);
                    self.native
                        .sounds
                        .push(if ice { "KERA_CAST" } else { "VINO_CAST" });
                }
                if let Some(spell) = next {
                    self.sorceress.as_mut().unwrap().cast = Some(spell);
                    self.switch(State::Custom(0), now)?;
                    return Ok(true);
                }
            }
            _ => {}
        }
        Ok(false)
    }

    /// 83A54C、83C81E 在 50EF20 前消费上一次施法，火系下标零和一另由帧回调提交。
    pub(super) fn leave_sorceress_speech(&mut self) {
        match self.sorceress.as_ref().and_then(|s| s.cast) {
            Some(Spell::Summon) => self.request_speech(24, Some(3), true), // 83A5A2、83C834
            Some(Spell::Spike) if native_rtti::keraha(self.info.monster_index) =>
                self.request_etc_choice(0, 2, None, true), // 83A589
            _ => {}
        }
    }

    /// 83CBB8…83CC02 的控制端在施法第八帧之后一次性抽句。退招后不能再补发。
    pub(super) fn vinoshu_cast_speech(&mut self) {
        if self.state == State::Custom(0)
            && crate::global::animation::GetAnimationFrameIndex(&self.animation).is_some_and(|f| f > 8)
            && let Some(caster) = self.sorceress.as_mut()
            && caster.cast == Some(Spell::Spike) && !caster.spoken {
            caster.spoken = true;
            self.request_etc_choice(0, 2, None, true);
        }
    }

    /// 83C81E 和 83A54C 在公共换动作前读取旧状态，受击打断也消费一次。
    pub(super) fn enter_sorceress(&mut self, previous: State, now: i32) {
        let ice = native_rtti::keraha(self.info.monster_index);
        let low = self.low_health_condition();
        let caster = self.sorceress.as_mut().unwrap();
        if previous == State::Custom(0) {
            // 839692、83AEA2 将 +3014 初始化为零，状态 17 的空参数不会重写该字段。
            // 83C842 只兑现类型零。火系类型二在 83CC09 有独立入口，不能落入冰针创建。
            caster.pending = match caster.cast {
                Some(Spell::Spike) if !ice => None,
                cast => Some(cast.unwrap_or(Spell::Enchant)),
            };
            caster.receive_spike = ice;
        }
        match self.state {
            State::Custom(0) => {
                self.walking_velocity = [0.; 2];
                caster.receive_spike = false;
                caster.spoken = false;
            }
            State::Attack(i) => self
                .native
                .sounds
                .push(if ice && self.data.skills[i].index != 0 {
                    "KERA_CAST"
                } else {
                    "SOR_SPIN"
                }),
            State::Waiting | State::Moving if low && self.act_effects.flame.is_none() => {
                if let Some(definition) = self.data.sorceress.as_ref().and_then(|v| v.flame.clone())
                {
                    self.act_effects.flame = Some(act_effects::Flame::new(definition, now));
                    self.request_speech(24, Some(2), true); // 83C905
                    self.native.sounds.push("AURA_FURY");
                }
            }
            _ => {}
        }
    }

    /// 839DD0 的距离抽取与未选中目标时的自身散射分别调用两次随机函数。
    fn scatter_spike(
        &self,
        targets: impl Iterator<Item = events::AttackTarget>,
        mut draw: impl FnMut() -> u32,
    ) -> [i32; 2] {
        for t in targets {
            let distance = crate::global::motion::GetDistanceObject(self.position(), t.position, false);
            if t.team == self.team() || distance > 300 {
                continue;
            }
            let threshold = crate::random::interpolate_range(0., 100., distance - 1, 299) as i32;
            if (draw() % 100) as i32 >= threshold {
                return std::array::from_fn(|i| t.position[i] + (draw() % 60) as i32 - 30);
            }
        }
        std::array::from_fn(|i| self.position()[i] + (draw() % 200) as i32 - 100)
    }
    /// 839A10 固定速度 100，839DD0 另按条件取 130。通过共用 48012 消费者建物。
    fn ice_marker(&mut self, [x, y]: [i32; 2], speed: i16) {
        self.native.lotus.push(WarningData {
            index: 30059,
            level: self.info.monster_level.into(),
            position: [x as i16, y as i16, 0],
            direction: 4,
            speed,
        });
    }
}

impl Battle {
    /// 退出施法的同次房间更新中完成对象遍历。05 只携带状态，派生预警和召唤圈各用原创建包。
    pub(super) fn resolve_sorceress(
        &mut self,
        i: usize,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        use events::AttackTarget as T;
        let m = &mut self.monsters[i];
        let controller = m.master() == Some(self.roster.local);
        let caster = m.sorceress.as_mut().unwrap();
        let spell = caster.pending.take();
        if !controller {
            if spell == Some(Spell::Enchant) {
                self.enchant_allies(i, player, now);
            }
            return Ok(());
        }
        if std::mem::take(&mut caster.cross) {
            let [x, y, _] = m.position();
            for point in cross([x, y]) {
                m.ice_marker(point, 100);
            }
        }
        match spell {
            Some(Spell::Summon) => {
                if let Some(pos) = m.forward_summon_position(map)
                    && let Some((child, level)) = m.native_circle_child(self.summon_basis)
                {
                    m.queue_native_summon(child, level, true, pos)?;
                    m.sorceress.as_mut().unwrap().summoned += 1;
                }
            }
            Some(Spell::Enchant) => self.enchant_allies(i, player, now),
            Some(Spell::Spike) => {
                let actors = T::actor(player, player.runtime.combat_team())
                    .into_iter()
                    .chain(
                        others
                            .iter()
                            .filter_map(|p| T::actor(p, p.runtime.combat_team())),
                    )
                    .chain(self.monsters.iter().filter_map(T::monster))
                    .chain(
                        self.apcs
                            .iter()
                            .filter(|a| !a.acknowledged && !a.unsummoning())
                            .filter_map(|a| T::actor(&a.player, a.team)),
                    );
                let point =
                    self.monsters[i].scatter_spike(actors, || player.runtime.damage.random_value());
                let m = &mut self.monsters[i];
                m.ice_marker(point, if m.low_health_condition() { 130 } else { 100 });
            }
            None => {}
        }
        Ok(())
    }

    /// 83C6A0 和 83A400 的附魔包括施法者，距离按对象中心取整，等级读取来源而非受体。
    fn enchant_allies(&mut self, i: usize, player: &mut PlayerCharacter, now: i32) {
        let source = &self.monsters[i];
        let team = source.team();
        let origin = source.position();
        let level = i32::from(source.info.monster_level) - 5;
        let element = i32::from(native_rtti::keraha(source.info.monster_index));
        let max = player.runtime.resources.statuses.table.max_level;
        let position = player.runtime.position();
        let player_team = player.runtime.combat_team();
        let mut effect = || {
            CNEnchantWeapon::spell(
                element,
                level,
                max,
                now,
                player.runtime.damage.random_value(),
            )
        };
        for m in &mut self.monsters {
            if m.active()
                && !m.acknowledged
                && m.hp > 0
                && m.team() == team
                && crate::global::motion::GetDistanceObject(origin, m.position(), false) <= 300
            {
                m.enchantments.retain(|e| !e.expired(now));
                m.enchantments.push(effect());
            }
        }
        for a in &mut self.apcs {
            if !a.acknowledged
                && !a.unsummoning()
                && a.team == team
                && !a.player.runtime.hp.dead
                && crate::global::motion::GetDistanceObject(origin, a.player.runtime.position(), false) <= 300
            {
                a.player.runtime.resources.enchantments.push(effect());
            }
        }
        if player_team == team
            && !player.runtime.hp.dead
            && crate::global::motion::GetDistanceObject(origin, position, false) <= 300
        {
            player.runtime.resources.enchantments.push(effect());
        }
    }
}

/// 839A10 顺序与普通二号攻击及模式四的自身十字一致。
pub(super) fn cross([x, y]: [i32; 2]) -> [[i32; 2]; 4] {
    [[x, y - 50], [x - 60, y], [x, y + 50], [x + 60, y]]
}
