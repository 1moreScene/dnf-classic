//! 50F1C5 的 +5F4 和派生类 +238 各有创建点，资格取本实例的 +2268。
use crate::global::object::IsBoss;
use super::*;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{MonsterMessagePacket, StationaryObjectPacket};
mod factory;
mod jump;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    None,
    Boss,
    CosmoFiend,
    Platany,
    Knight,
    MetaCow,
    Captain,
    Heart,
    Hunter,
    Alex,
    Master,
}

pub(super) struct Definition {
    route: Route,
    wave: Option<Arc<ObjectDefinition>>,
    landing: Option<Arc<ObjectDefinition>>,
}

#[derive(Clone, Copy)]
pub(super) struct Pending {
    position: [i32; 3],
    right: bool,
    transition: Transition,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transition {
    Sit,
    Stand,
    Landing,
}

/// 81DD32、81DE69 的 +301D 开关，和落地虚表对应。
pub(super) fn can_jump(index: u16) -> bool {
    hunter_master(index) || native_rtti::alex(index)
}

/// 8658D3 的班图短跳和 81D2DE 的猎人跳跃共享三阶段，附带攻击只在后者上存在。
pub(super) fn has_jump_motion(index:u16)->bool {
    can_jump(index) || matches!(index,50079|50089) || native_rtti::spider_jump(index)
}

/// +6F0 的 81C340 与 CNHunterMaster 原工厂同域，选敌、吐毒、台词和起身复用。
pub(super) fn hunter_master(index: u16) -> bool {
    factory::route(index) == Route::Master
}

/// 81C290 的三个派生入口都经过 CNHunter 的 81D190 和 81BC00。
pub(super) fn hunter(index: u16) -> bool {
    factory::route(index).hunter()
}

impl Route {
    /// 81C290 归猎人族共用，+6F0 决定是否有落地物件。
    fn hunter(self) -> bool {
        matches!(self, Self::Hunter | Self::Alex | Self::Master)
    }
}

/// 按原工厂预载可能创建的对象。未登记坐起动作的骑士仍有 4 → 0。
pub(super) fn definition(pvf: &Archive, index: u16, role: u8) -> Result<Option<Definition>> {
    let route = factory::route(index);
    let boss = IsBoss(role);
    if route == Route::None || (!boss && matches!(route, Route::Boss | Route::Platany)) {
        return Ok(None);
    }
    let load = |id| ObjectDefinition::load(pvf, id).map(Arc::new);
    let wave = if route.hunter() {
        boss.then(|| load(48001)).transpose()?
    } else {
        Some(load(30022)?)
    };
    let landing = match route {
        Route::Alex => Some(load(30022)?),
        Route::Master => Some(load(30064)?),
        _ => None,
    };
    Ok(Some(Definition {
        route,
        wave,
        landing,
    }))
}

impl Monster {
    /// 保存换态瞬间的地面坐标。后续咆哮、位移和控制权交接不能重新计算创建位置。
    pub(super) fn queue_get_up(&mut self, old: State, new: State) {
        let transition = match (old, new) {
            (State::Damage, State::Sitting) => Transition::Sit,
            (State::Damage, State::Waiting | State::Moving)
                if self.data.get_up.as_ref().is_some_and(|d| {
                    d.route == Route::Captain || d.route == Route::Knight && !self.camouflaged()
                }) =>
            {
                Transition::Stand
            }
            (State::Jump(_), State::Waiting | State::Moving) => Transition::Landing,
            _ => return,
        };
        let [x, y, _] = self.position();
        self.pending_get_up = Some(Pending {
            position: [x, y, 0],
            right: self.right,
            transition,
        });
    }

    /// 只有当前控制者抽取。843800 在 50EF20 之前的直接创建与后续领主抽取都有独立身份。
    pub(super) fn flush_get_up(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        loop {
            // 81D906 在没有 +2430 时立即转回站立，同一轮仍要消费 6 → 0。
            if party.controller
                && self.control.target.is_none()
                && !self.directional_jump()
                && matches!(
                    self.state,
                    State::Jump(crate::character::state::JumpPhase::Preparing)
                )
            {
                self.switch(State::Waiting, now)?;
            }
            let Some(p) = self.pending_get_up.take() else {
                return Ok(());
            };
            self.apply_get_up(p, player, party, now)?;
            if p.transition == Transition::Sit && party.controller && self.data.attack_motion.bantu.is_some() {
                self.bantu_get_up(now,|| player.runtime.damage.random_value())?;
            }
        }
    }

    /// 单次换态只消费一次。起跳后的站立请求在外层循环处理，不重入本次抽取。
    fn apply_get_up(
        &mut self,
        p: Pending,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        // 861840 覆盖 +5F4，控制端保留除以 100 的抽取，再以同一除数作为严格上界。
        if p.transition == Transition::Sit && self.data.amazones_voice.is_some() && party.controller {
            let _ = player.runtime.damage.random_value();
            return self.start_native_slot(3, now);
        }
        let Some(d) = self.data.get_up.as_ref() else {
            return Ok(());
        };
        let route = d.route;
        if p.transition == Transition::Landing {
            let Some(def) = d.landing.clone() else {
                return Ok(());
            };
            // 81C353、81C3E3 在控制权判断前震屏并发出通知，两端都执行。
            self.objects.outputs.push((
                0,
                p.position,
                p.right,
                crate::action::Command::Shake([3, 100]),
            ));
            self.enter_timed_mode_16(now, 400)?;
            if party.controller {
                self.emit_get_up(p, def, 0, player, party, now)?;
            }
            return Ok(());
        }
        if !party.controller {
            return Ok(());
        }
        if route.hunter() {
            // 81C2B7 先发 1D/10。没有跳跃能力的子类也播放声音，不能继续抽 48001。
            if player.runtime.damage.random_value() % 100 < 10 {
                if !party.others.is_empty() {
                    party.summons.created.push(
                        MonsterMessagePacket {
                            object: self.identity(),
                            controller: self.master().context("missing jump controller")?,
                            command: 0x10,
                            arguments: vec![],
                        }
                        .message()?,
                    );
                }
                return self.start_hunter_jump(now);
            }
            if let Some(def) = d.wave.clone()
                && player.runtime.damage.random_value() % 100 < 50
            {
                self.emit_get_up(p, def, 2, player, party, now)?;
                self.enter_timed_mode_16(now, 1000)?;
            }
            return Ok(());
        }
        let def = d.wave.clone().context("missing get-up object")?;
        if p.transition == Transition::Stand {
            return self.emit_get_up(p, def, 0, player, party, now);
        }
        if route == Route::Platany {
            // 806D86 不满足反击抽取时才走 806E19。未找到近敌也不会补抽。
            if player.runtime.damage.random_value() % 100 >= 50
                && player.runtime.damage.random_value() % 100 < 25
            {
                self.emit_get_up(p, def, 0, player, party, now)?;
            }
            return Ok(());
        }
        // 843958 和 85ABB1 先于 50EF20。83F9D2 则先调用基类，再于 83FD4E 直接创建。
        if route == Route::MetaCow && self.state == State::Sitting {
            self.start_native_slot(5, now)?;
        }
        if matches!(route, Route::MetaCow | Route::Heart) {
            self.emit_get_up(p, def.clone(), 0, player, party, now)?;
        }
        if (route == Route::CosmoFiend || IsBoss(self.info.monster_type))
            && player.runtime.damage.random_value() % 100 < 30
        {
            self.emit_get_up(p, def.clone(), 0, player, party, now)?;
        }
        if route == Route::Captain {
            self.emit_get_up(p, def, 0, player, party, now)?;
        }
        Ok(())
    }

    /// 每次 4FA3A0 都登记独立的来源、实例编号和 15h，不合并同坐标的两次创建。
    fn emit_get_up(
        &mut self,
        p: Pending,
        def: Arc<ObjectDefinition>,
        parameter: i32,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        self.objects
            .install_native_scene(self.identity(), self.objects.snapshot());
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            def,
            p.position,
            p.right.into(),
            parameter,
            false,
        )?;
        Ok(())
    }
}

impl Battle {
    /// 944CEE 的 15h 可先于 05h。核对派生类、角色、创建参数和身份，不按滞后的坐标或状态重抽。
    pub fn receive_get_up(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30022 | 30064) && !(p.index == 48001 && p.parameter == 2) {
            return Ok(None);
        }
        let accepted = self.accepts_stationary(sender, p);
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| Some(m.identity()) == p.owner)
        else {
            // 48001 模式二还由角色和 APC 的狂龙之吼使用。
            return Ok(if p.index == 48001 { None } else { Some(false) });
        };
        // 806377 和 83ECCF 的 30022 来自攻击槽，交给原槽核对方向、位置和次数。
        if p.index == 30022 && m.data.attack_motion.stationary.contains_key(&p.index)
            && (m.data.get_up.is_none() || matches!(m.state, State::Attack(_)))
        {
            return Ok(None);
        }
        // 战斗动作也能创建同号波。不得把 ACT 的方向、连续落点及重复检查降为起身资格检查。
        if m.changed_motion.as_deref().unwrap_or_else(|| m.attack_motion.body(&m.data, m.state))
            .creations.iter().any(|c| c.stationary_index(p.index))
        {
            return Ok(None);
        }
        if !accepted
            || m.master() != Some(sender)
            || m.acknowledged
            || !p.direction.horizontal()
            || p.position[2] != 0
            || (p.index != 48001 && p.parameter != 0)
        {
            return Ok(Some(false));
        }
        let Some(d) = &m.data.get_up else {
            return Ok(Some(false));
        };
        let Some(def) = d
            .wave
            .iter()
            .chain(d.landing.iter())
            .find(|o| o.index == u32::from(p.index))
            .cloned()
        else {
            return Ok(Some(false));
        };
        m.objects
            .install_native_scene(m.identity(), m.objects.snapshot());
        m.install_stationary(p, def, now)?;
        self.summons.shots.insert(p.identity);
        Ok(Some(true))
    }
}
