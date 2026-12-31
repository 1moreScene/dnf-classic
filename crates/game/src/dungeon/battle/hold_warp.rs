//! 514015 和 514233 装入的抓取和瞬移。原攻击编号与主体动画的下标分别保存。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::IsEnd;
use crate::global::object::{GetDirection, GetXPos};
use super::*;
use crate::character::grab::{HoldShake, Suspension};
use crate::passive_object::EffectClip;
use dnf_pvf::monster::additional::{Argument, Field};

#[derive(Clone, Copy)]
struct Hold {
    function: i32,
    slot: usize,
    offset: [i32; 2],
    animation: usize,
    count: i32,
    rates: Option<[i32; 2]>,
}
#[derive(Clone, Copy)]
struct Warp {
    slot: usize,
    style: i32,
    offset: i32,
    follow: usize,
    delay: i32,
    cool: i32,
}
pub(super) struct Parameters {
    hold: Option<Hold>,
    attack: Option<AttackInfo>,
    warps: Vec<Warp>,
    effect: Option<EffectClip>,
}

impl Parameters {
    /// 7B0BA2 取等级差和端点差交给 BC7400。登记的抓取每份一行，瞬移有多个独立原槽。
    pub(super) fn load(
        pvf: &Archive,
        mob: &Doc,
        path: &str,
        level: i32,
        extra: &mut BTreeMap<usize, Motion>,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Option<Box<Self>>> {
        if mob.last("[hold attack]").is_none() && mob.last("[warp attack]").is_none() {
            return Ok(None);
        }
        let mut p = Self {
            hold: None,
            attack: None,
            warps: Vec::new(),
            effect: None,
        };
        for item in mob.additional() {
            let (row, Field::Special { fields, .. }) = item? else {
                continue;
            };
            if !matches!(row.tag.as_str(), "[hold attack]" | "[warp attack]") {
                continue;
            }
            let value = |key: &str| {
                fields
                    .iter()
                    .find_map(|(name, a)| match a {
                        Argument::Value(n) if *name == key => Some(*n),
                        _ => None,
                    })
                    .with_context(|| format!("missing {} {key}", row.tag))
            };
            let slot = value("[attack index]")?.try_into()?;
            if row.tag == "[warp attack]" {
                anyhow::ensure!(value("[function index]")? == 0, "unknown warp function");
                p.warps.push(Warp {
                    slot,
                    style: value("[warp style]")?,
                    offset: value("[target offset]")?,
                    follow: value("[after attack]")?.try_into()?,
                    delay: value("[after appear time]")?,
                    cool: value("[cool time]")?,
                });
                continue;
            }
            let rates = fields.iter().find_map(|(_, a)| match a {
                Argument::Triple([1, x, y]) => Some([*x, *y]),
                _ => None,
            });
            let function = if rates.is_some() {
                1
            } else {
                value("[function index]")?
            };
            let offset = fields
                .iter()
                .find_map(|(_, a)| match a {
                    Argument::Pair(pair) => Some(*pair),
                    _ => None,
                })
                .context("missing hold offset")?;
            let animation = value("[animation index]")?.try_into()?;
            let [min, max] = mob
                .last("[level]")
                .context("missing hold levels")?
                .numbers()?;
            let count = crate::random::interpolate_range(
                value("[min hold]")? as f32,
                value("[max hold]")? as f32,
                level - min,
                max - min,
            ) as i32;
            if let Some(body) = motion("[etc motion]", animation)? {
                extra.insert(animation, body);
            }
            if let Some(owner) = mob.resource(path, "[etc attack info]", animation)? {
                p.attack = Some(AttackInfo::from_monster_script(&pvf.read(&owner)?, level)?);
            }
            p.hold = Some(Hold {
                slot,
                function,
                animation,
                offset,
                count,
                rates,
            });
        }
        if !p.warps.is_empty() {
            p.effect = Some(EffectClip::load(
                pvf,
                "monster/thief/commonani/changeeffect.ani",
            )?);
        }
        Ok(Some(Box::new(p)))
    }
}

struct Binding {
    target: [u16; 2],
    held: Option<(Suspension, HoldShake)>,
    struck: bool,
    remaining: i32,
    releasing: bool,
}
#[derive(Default)]
pub(super) struct Instance {
    binding: Option<Binding>,
    warp: Option<i32>,
    caster: Option<[u16; 2]>,
    cooldowns: Vec<(usize, i32)>,
    applied: bool,
    origin: Option<[i32; 3]>,
}

impl Monster {
    /// 50F136 退出旧动作只释放本次关系，瞬移已使用的冷却独立存续。
    pub(super) fn reset_hold_warp(&mut self) {
        if let Some(s) = &mut self.hold_warp {
            s.binding = None;
            s.warp = None;
            s.caster = None;
            s.origin = None;
        }
    }
    /// 4EA05B、4EA071 经 +678 传入实际使用技能的角色，按第二种方式提交攻击。
    pub(super) fn warp_cube(&mut self, caster: Option<[u16; 2]>, now: i32) -> Result<()> {
        if self.hp <= 0 || self.hold_packet().is_some() {
            return Ok(());
        }
        let Some(slot) = self
            .data
            .attack_motion
            .hold_warp
            .as_ref()
            .and_then(|p| p.warps.iter().find(|w| w.style == 2))
            .and_then(|w| self.data.attack_slot(w.slot))
        else {
            return Ok(());
        };
        self.switch(State::Attack(slot), now)?;
        self.hold_warp.as_mut().unwrap().caster = caster;
        Ok(())
    }
    /// 50D962 每次最多重开一行。瞬移冷却从实际消失起算。
    pub(super) fn warp_timers(&mut self, now: i32) {
        let Some(s) = &mut self.hold_warp else { return };
        if let Some(i) = s
            .cooldowns
            .iter()
            .position(|&(_, end)| now.wrapping_sub(end) > 0)
        {
            let (index, _) = s.cooldowns.remove(i);
            self.attack_timers[index] = AttackTimer::Ready;
        }
    }
    /// 7B2220 只在距离严格增加时更换候选，7B2EA0 按身份找使用无色技能的人。
    pub(super) fn warp_target<'a>(
        &self,
        origin: [i32; 3],
        style: i32,
        players: impl Iterator<Item = &'a PlayerCharacter>,
    ) -> Option<([i32; 3], bool)> {
        let caster = self.hold_warp.as_ref()?.caster;
        let mut far = 0;
        let mut selected = None;
        for p in players {
            let r = &p.runtime;
            if r.hp.dead {
                continue;
            }
            let point = r.position();
            let target = (
                point,
                GetDirection(&r.resources) == MovementDirection::Right,
            );
            if style == 2 {
                if caster.is_some() && caster == r.network_identity {
                    return Some(target);
                }
            } else {
                let distance = crate::global::motion::GetDistanceObject(origin, point, false);
                if distance > far {
                    far = distance;
                    selected = Some(target);
                }
            }
        }
        selected
    }
    /// 50DAE9 检查动画完成。7B2BD0、7B2EA0 在目标背后搜索通行点，04 同步结果，05 同步后续攻击。
    pub(super) fn advance_warp(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        controller: bool,
        now: i32,
    ) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        let data = self.data.clone();
        let Some(p) = &data.attack_motion.hold_warp else {
            return Ok(false);
        };
        let Some(w) = p.warps.iter().find(|w| w.slot == data.skills[i].index) else {
            return Ok(false);
        };
        let s = self.hold_warp.as_mut().unwrap();
        if let Some(start) = s.warp {
            if controller
                && now.wrapping_sub(start) > w.delay
                && let Some(next) = data.attack_slot(w.follow)
            {
                self.switch(State::Attack(next), now)?;
            }
            return Ok(true);
        }
        if !IsEnd(&self.animation) {
            return Ok(false);
        }
        s.warp = Some(now);
        s.cooldowns.retain(|&(slot, _)| slot != i);
        s.cooldowns.push((i, now.wrapping_add(w.cool)));
        self.attack_timers[i] = AttackTimer::Disabled;
        let from = s.origin.take();
        let previous = from.unwrap_or_else(|| self.position());
        if controller {
            let players = std::iter::once(&*player).chain(others.iter().copied());
            let Some(([x, y, _], right)) = self.warp_target(previous, w.style, players) else {
                return Ok(true);
            };
            let behind = x + if right { -w.offset } else { w.offset };
            self.place_warp(map, [behind, y, previous[2]], right);
        }
        if let Some(effect) = &p.effect {
            for point in [previous, self.position()] {
                effect.emit(&mut player.particles, point, self.right, None, now)?;
            }
        }
        Ok(true)
    }
    /// 7B2B46 和 7B2BD0 共用 +BC，找不到通路时不改位置与朝向。
    pub(super) fn place_warp(&mut self, map: &CNRDMap, [x, y, z]: [i32; 3], right: bool) {
        let foot = self.footprint();
        if let Some([a, b]) = CNRDMap::find_position_step([x, y], 100, 5, |x, y| {
            let mut at = foot.clone();
            at.position[0] = x;
            at.position[1] = y;
            map.can_place_instance(&at, self.data.floating_height, &[], &self.passage)
        }) {
            self.right = right;
            self.set_attack_position([a, b, z]);
        }
    }
    /// 记录观察端 04 到来前的位置，供原地消失层使用。
    pub(super) fn warp_motion(&mut self) {
        let old = self.position();
        if let State::Attack(i) = self.state
            && let Some(p) = &self.data.attack_motion.hold_warp
            && p.warps.iter().any(|w| w.slot == self.data.skills[i].index)
            && let Some(s) = &mut self.hold_warp
        {
            s.origin.get_or_insert(old);
        }
    }
    /// 508377 只接受表内原攻击槽，状态十四已经接管主体时不再判交初始框。
    pub(super) fn hold_slot(&self) -> Option<usize> {
        let State::Attack(i) = self.state else {
            return None;
        };
        if self.info.monster_index == 1039 {
            return (self.data.skills[i].index == 0 && self.bite_packet().is_none()).then_some(i);
        }
        if self.data.attack_motion.bantu.is_some() {return self.bantu_grab_slot();}
        let h = self.data.attack_motion.hold_warp.as_ref()?.hold?;
        (self.data.skills[i].index == h.slot && self.hold_packet().is_none()).then_some(i)
    }
    /// 7B0DB0 成功时提交状态十四和双标识，抓取失败则回到待机。
    pub(super) fn hold_contact(
        &mut self,
        player: &PlayerCharacter,
        eligible: bool,
        now: i32,
    ) -> Result<bool> {
        let Some(target) = player.runtime.network_identity else {
            return Ok(false);
        };
        if self.hold_slot().is_none() {
            return Ok(false);
        }
        if self.info.monster_index == 1039 {
            return self.sister_contact(player, eligible, now);
        }
        if self.bantu_grab_slot().is_some() {return self.bantu_contact(player,eligible,now);}
        if !eligible {
            self.switch(State::Waiting, now)?;
        } else if self.enter_hold(target, now)? {
            self.bind_hold(player);
        }
        Ok(true)
    }
    /// 7B09E0、7B0AF4 切换原附加动作，保留攻击槽作为状态恢复依据。
    fn enter_hold(&mut self, target: [u16; 2], now: i32) -> Result<bool> {
        let Some(h) = self
            .data
            .attack_motion
            .hold_warp
            .as_ref()
            .and_then(|p| p.hold)
        else {
            return Ok(false);
        };
        let Some(i) = self.data.attack_slot(h.slot) else {
            return Ok(false);
        };
        if self.state != State::Attack(i) || self.hold_packet().is_some() || self.hp <= 0 {
            return Ok(false);
        }
        self.set_extra(h.animation, now, &mut Vec::new())?;
        self.hold_warp.as_mut().unwrap().binding = Some(Binding {
            target,
            struck: false,
            remaining: h.count,
            held: None,
            releasing: false,
        });
        self.state_changed = true;
        Ok(true)
    }
    /// 7B0A32 用角色当前位置作基准。功能一由怪物贴住角色，另外两种交给角色的状态九。
    fn bind_hold(&mut self, player: &PlayerCharacter) {
        let r = &player.runtime;
        let h = self
            .data
            .attack_motion
            .hold_warp
            .as_ref()
            .unwrap()
            .hold
            .unwrap();
        let b = self.hold_warp.as_mut().unwrap().binding.as_mut().unwrap();
        let [x, y, z] = r.position();
        let hold = Suspension {
            origin: [x, y, z],
            position: [x, y, z],
            facing: GetDirection(&r.resources),
            impulse: Some([200, 200]),
            shakeable: true,
            protect_target: false,
            attached_at: None,
        };
        b.held = Some((hold, HoldShake::new(r)));
        self.set_attack_position([
            x + if self.right {
                -h.offset[0]
            } else {
                h.offset[0]
            },
            y + h.offset[1],
            z,
        ]);
    }
    /// 7B02E0 其他攻击者命中附着者时，控制端结束功能一。
    pub(super) fn interrupt_hold(&mut self, source: Option<[u16; 2]>) {
        if let Some(s) = &mut self.hold_warp
            && let Some(b) = &mut s.binding
            && self
                .data
                .attack_motion
                .hold_warp
                .as_ref()
                .and_then(|p| p.hold)
                .is_some_and(|h| h.function == 1)
            && source != Some(b.target)
        {
            b.releasing = true;
            self.state_changed = true;
        }
    }
    /// 7B0E84 和 7B090D 发送完整对象身份与独立解除状态。
    pub(super) fn hold_packet(&self) -> Option<(u8, Vec<i32>)> {
        let b = self.hold_warp.as_ref()?.binding.as_ref()?;
        Some(if b.releasing {
            (15, vec![])
        } else {
            (14, b.target.map(i32::from).to_vec())
        })
    }
    /// 观察端只接受本次攻击所声明的状态转换，不重算命中。
    pub(super) fn receive_hold(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        match (state, args) {
            (14, [network, id]) => {
                let (Ok(a), Ok(b)) = (u16::try_from(*network), u16::try_from(*id)) else {
                    return Ok(false);
                };
                if a != 0x111 || b == u16::MAX {
                    return Ok(false);
                }
                self.enter_hold([a, b], now)
            }
            (15, []) if self.hold_packet().is_some_and(|(n, _)| n == 14) => {
                self.hold_warp
                    .as_mut()
                    .unwrap()
                    .binding
                    .as_mut()
                    .unwrap()
                    .releasing = true;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    /// 7B0C15 附着减速由对应怪物独立持有，退场时移除该来源。
    pub(super) fn hold_modifier(&mut self, player: &mut PlayerCharacter) {
        let source = crate::action::Key::Monster(self.identity());
        let Some(s) = &mut self.hold_warp else { return };
        let enabled = s.binding.as_ref().is_some_and(|b| {
            !b.releasing && Some(b.target) == player.runtime.network_identity && self.hp > 0
        });
        let rates = self
            .data
            .attack_motion
            .hold_warp
            .as_ref()
            .and_then(|p| p.hold)
            .and_then(|h| h.rates);
        let apply = enabled && rates.is_some();
        if s.applied == apply {
            return;
        }
        s.applied = apply;
        let rows = rates
            .filter(|_| apply)
            .into_iter()
            .flat_map(|rates| [stat::ATTACK_SPEED, stat::MOVE_SPEED].into_iter().zip(rates))
            .map(|(kind, v)| crate::global::status::CreateChangeStatus(kind, false, v as f32))
            .collect();
        player.runtime.appendages.set_native_change(source, rows);
    }
    /// 7B0410 逐轮回到首帧，7B088E 的吸血走普通命中链，开放挣脱输入。
    pub(super) fn advance_hold(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
    ) -> Result<bool> {
        let Some(s) = &self.hold_warp else {
            return Ok(false);
        };
        let Some(b) = &s.binding else {
            return Ok(false);
        };
        if b.releasing {
            if party.controller {
                self.switch(State::Waiting, now)?;
            }
            return Ok(true);
        }
        let target = b.target;
        let local = player.runtime.network_identity == Some(target);
        let victim = if local {
            Some(&*player)
        } else {
            party
                .others
                .iter()
                .copied()
                .find(|r| r.runtime.network_identity == Some(target))
        };
        let data = self.data.clone();
        let p = data.attack_motion.hold_warp.as_ref().unwrap();
        let h = p.hold.unwrap();
        let mut release = true;
        if let Some(v) = victim.filter(|v| !v.runtime.hp.dead) {
            if b.held.is_none() {
                self.bind_hold(v);
            }
            let b = self.hold_warp.as_mut().unwrap().binding.as_mut().unwrap();
            let (hold, shake) = b.held.as_mut().unwrap();
            if h.function == 1 {
                let [x, y, z] = v.runtime.position();
                self.position = [
                    (x + if self.right {
                        -h.offset[0]
                    } else {
                        h.offset[0]
                    }) as f32,
                    (y + h.offset[1]) as f32,
                    z as f32,
                ];
            } else {
                let delta = shake.advance(&v.runtime, &self.animation, map, hold, &mut b.remaining);
                self.position[0] += delta as f32;
            }
            // 7B06C7 才切换撕咬 ATK，按本轮 ANI 攻击框与当前受体判交。吸血另走 7B088E。
            if h.function == 1
                && (local || party.controller && data.display.attack_status().is_some())
                && !b.struck
                && let Some(attack) = &p.attack
                && let Some(frame) = self.animation.current_frame()
                && let Some(body) = v.runtime.resources.motions.current_frame()
                && let Some(bounds) = intersect_animation_boxes(
                    &frame.attack_boxes,
                    self.position.map(crate::physics::round_coordinate),
                    self.right,
                    &body.damage_boxes,
                    v.runtime.position(),
                    GetDirection(&v.runtime.resources) == MovementDirection::Right,
                )
            {
                b.struck = true;
                if party.controller {self.champion_actor_hit(player,&mut [],party.others,party.summons,target)?;}
                if local {self.hold_strike(player, party, rules, effects, attack, bounds)?;}
            }
            if !IsEnd(&self.animation) {
                return Ok(true);
            }
            let b = self.hold_warp.as_mut().unwrap().binding.as_mut().unwrap();
            if b.remaining < 0 {
                return Ok(true);
            }
            b.remaining -= 1;
            b.struck = false;
            release = b.remaining < 0;
            if !release {
                self.set_extra(h.animation, now, &mut Vec::new())?;
            }
            if party.controller && h.function == 2 && p.attack.is_some() {
                self.champion_actor_hit(player,&mut [],party.others,party.summons,target)?;
            }
            if local
                && let Some(attack) = &p.attack
                && h.function == 2
            {
                let [x, y, z] = self.position();
                let center = [x + if self.right { 15 } else { -15 }, y, z + 45];
                self.hold_strike(
                    player,
                    party,
                    rules,
                    effects,
                    attack,
                    CollisionBox {
                        origin: center.map(|v| v as f32),
                        size: [0.; 3],
                    },
                )?;
            }
        }
        if release && party.controller {
            self.hold_warp
                .as_mut()
                .unwrap()
                .binding
                .as_mut()
                .unwrap()
                .releasing = true;
            self.state_changed = true;
        }
        Ok(true)
    }
    /// 7B0B59 的附加 ATK 沿用正常角色受击、命中方向、装备事件和异常处理。
    fn hold_strike(
        &self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        attack: &AttackInfo,
        bounds: CollisionBox,
    ) -> Result<()> {
        let direction = HitDirectionContext {
            hit_direction: attack.hit_direction,
            attacker_flags: MONSTER,
            attacker_x: self.position()[0],
            target_x: GetXPos(&player.runtime),
            attacker_facing: facing(self.right),
            attacker_horizontal_motion: 0,
        }
        .direction();
        Self::strike(
            (&self.data, MONSTER, self.attack_stuck_penalty()),
            &self.attack_values(),
            self.identity(),
            self.position(),
            party.equipment_hits,
            player,
            rules,
            attack,
            1,
            Contact {
                bounds,
                direction,
                facing: facing(self.right),
                custom: None,
            },
            effects,
        )?;
        Ok(())
    }
    /// 只向仍被抓住的角色提交约束，附着减速不会夺取角色的移动输入。
    pub(super) fn script_hold(&self, target: [u16; 2]) -> Option<Suspension> {
        if self.huntress.is_some() {return self.huntress_hold(target); }
        let b = self.hold_warp.as_ref()?.binding.as_ref()?;
        if self.hp <= 0
            || self.acknowledged
            || b.releasing
            || b.target != target
            || self.data.attack_motion.hold_warp.as_ref()?.hold?.function == 1
        {
            return None;
        }
        Some(b.held.as_ref()?.0)
    }
}
