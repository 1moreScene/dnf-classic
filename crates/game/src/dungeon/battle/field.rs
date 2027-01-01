//! 51D8C0 的活动目标包含已创建的召唤物。挂接、地刺计时和命中记录各自随实例回收。
use crate::global::attack::AddHitObject;
use crate::global::object::{IsBoss, IsInCategory};
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::{
    character::active_status::{ActiveStatus, ActiveStatusSource},
    combat::hit_receive::hit_contact,
    passive_object::PassiveObject,
};
use dnf_pvf::equipment::ChangeStatus;
use crate::passive_object::breakable::plants::Target as PlantTarget;

impl Battle {
    /// 54D240 在场 APC 和怪物共用房间重力，正在浮空的轴保留原速度。
    pub fn set_map_gravity(&mut self, adjustment: i32) -> Result<()> {
        use crate::physics::{BASE_GRAVITY, GravityParameters};
        self.summons.map_adjustment = adjustment;
        for apc in &mut self.apcs {
            apc.player.runtime.set_map_gravity(adjustment)?;
        }
        for m in &mut self.monsters {
            let previous = m.reaction.map_adjustment;
            if previous == adjustment {
                continue;
            }
            m.reaction.map_adjustment = adjustment;
            // 8360E0 仅在原状态零按房间重力重算目标，不能改写正在下压的加速度。
            if m.zepplin.is_some() && matches!(m.state, State::Waiting | State::Moving) {
                m.enter_zepplin_hover()?;
            }
            if let Some(axes) = m.summon.as_mut().and_then(|s| s.launch.as_mut()) {
                axes[2].acceleration = BASE_GRAVITY + adjustment;
            }
            if m.state == State::Damage && let Some(axes) = &mut m.reaction.axes {
                axes[2].acceleration = BASE_GRAVITY + adjustment;
            }
            if let Some(axes) = &mut m.attack_motion.axes {
                if matches!(m.state, State::Jump(_)) && let Some((_, speed)) = m.data.attack_motion.jump {
                    axes[2].acceleration = GravityParameters {
                        base_gravity: BASE_GRAVITY, actor_adjustment: 0,
                        map_adjustment: Some(adjustment), jump_speed: speed, jump_speed_multiplier: 1.,
                    }.acceleration(false)?;
                } else if axes[2].acceleration == BASE_GRAVITY + previous {
                    axes[2].acceleration = BASE_GRAVITY + adjustment;
                }
            }
        }
        Ok(())
    }

    /// 与 ACT 场景共用双标识，额外保存植物使用的伪装、束缚及足迹。无植物的房间无需建立。
    pub(super) fn plant_targets<'a>(
        &self,
        players: impl Iterator<Item = &'a PlayerCharacter>,
    ) -> std::sync::Arc<[PlantTarget]> {
        let player = |p: &PlayerCharacter| {
            Some(PlantTarget {
                id: p.runtime.network_identity?,
                camouflaged: p.effects.camouflaged,
                held: IsValidActiveStatus(&p.runtime, ActiveStatus::Hold),
                foot: p.runtime.collision_footprint(),
            })
        };
        players
            .filter_map(player)
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .filter_map(|a| player(&a.player)),
            )
            .chain(self.monsters.iter().filter(|m| !m.acknowledged).map(|m| {
                PlantTarget {
                    id: m.identity(),
                    camouflaged: m.camouflaged(),
                    held: m
                        .statuses
                        .as_ref()
                        .is_some_and(|s| s.has(ActiveStatus::Hold)),
                    foot: m.footprint(),
                }
            }))
            .collect()
    }
    /// MAP 在当前帧移动后、机关扫描前安装同一份活动对象表。
    pub fn install_map_plant_targets<'a>(
        &self,
        world: &mut ObjectWorld,
        players: impl Iterator<Item = &'a PlayerCharacter>,
    ) {
        if world.instances.iter().any(PassiveObject::plant_device) {
            world.plant_targets = self.plant_targets(players);
        }
    }
    /// 609DB0 动态创建的悲鸣草与地图机关共用场景和脚印。无植物的角色不构造候选表。
    pub fn install_player_plant_targets(&self,members:&mut [&mut PlayerCharacter]) {
        if !members.iter().any(|p|p.objects.instances.iter().any(PassiveObject::plant_device)) {return;}
        let targets=self.plant_targets(members.iter().map(|p|&**p));
        for p in members {p.objects.plant_targets=targets.clone();}
    }
    /// 944CEE 用来源标识定位 MAP 机关或动态植物，席位和新对象身份仍按 4FA519 检查。
    pub fn receive_device_creation<const N: usize>(
        &mut self,
        sender: u16,
        world: Option<&mut ObjectWorld>,
        actor: &mut ObjectWorld,
        p: &dnf_protocol::peer::StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(owner) = p.owner else {
            return Ok(None);
        };
        let device = |o: &PassiveObject| o.network_identity() == Some(owner) && (o.plant_device() || o.definition.index == 1028);
        let map = owner[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK;
        let monster = if map {
            if !world
                .as_ref()
                .is_some_and(|w| w.instances.iter().any(device))
            {
                return Ok(None);
            }
            None
        } else {
            let Some(i) = self
                .monsters
                .iter()
                .position(|m| m.objects.instances.iter().any(device))
            else {
                return Ok(None);
            };
            Some(i)
        };
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || actor
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
            || self.summons.retired.contains(&p.identity)
        {
            return Ok(Some(false));
        }
        if let Some(i) = monster {
            if owner[0] != p.identity[0] {
                return Ok(Some(false));
            }
            if let Some(accepted) = self.monsters[i].objects.receive_monster_rock(p, now)? {
                if accepted { self.summons.shots.insert(p.identity); }
                return Ok(Some(accepted));
            }
            self.monsters[i].objects.receive_plant_child(p, None, now)
        } else {
            if sender != self.host_actor() {
                return Ok(Some(false));
            }
            let world = world.context("missing MAP object table")?;
            if let Some(o) = world.instances.iter_mut().find(|o| o.network_identity() == Some(owner) && o.definition.index == 1028) {
                return o.receive_rock_child(p, actor, now).map(Some);
            }
            world.receive_plant_child(p, Some(actor), now)
        }
    }
    /// 61E9E0 按房间对象顺序选首个 3/8 领主，已死亡但未回收的本体仍保留身份。
    pub fn map_boss_states(&self) -> Vec<([u16; 2], bool)> {
        self.monsters
            .iter()
            .filter(|m| IsBoss(m.info.monster_type))
            .map(|m| (m.identity(), m.hp <= 0))
            .chain(
                self.apcs
                    .iter()
                    .filter(|a| IsBoss(a.info.monster_type))
                    .map(|a| (a.identity(), a.player.runtime.hp.dead)),
            )
            .collect()
    }
    /// 632710 沿用沼泽扫描。6315C0 排除 CNStarFish 及其派生类，普通地图怪物也参与。
    pub fn advance_egg_fields(
        &mut self,
        world: &ObjectWorld,
        map: &CNRDMap,
        changes: &mut Vec<([u16; 2], ChangeStatus)>,
        now: i32,
    ) -> Result<()> {
        let mut rows = Vec::new();
        for a in &mut self.apcs {
            let live = !a.acknowledged && !a.unsummoning();
            a.field
                .advance(world, &mut a.player.runtime, map, &mut rows, live, now)?;
            let id = a.identity();
            changes.extend(rows.drain(..).map(|v| (id, v)));
        }
        for m in &mut self.monsters {
            let live = !m.acknowledged
                && m.hp > 0
                && m.summon.as_ref().is_none_or(|s| !s.exiting)
                && m.data.floating_height <= 0;
            m.scan_fields(world, live, now);
            let id = m.identity();
            changes.extend(m.field.swamp_changes(true).map(|v| (id, v)));
        }
        Ok(())
    }

    /// 632080 对普通副本和决斗场共用足迹扫描；仅决斗场设置 APC 的战场队伍及回复时钟。
    pub fn advance_summon_fields(
        &mut self,
        world: &ObjectWorld,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        changes: &mut Vec<([u16; 2], ChangeStatus)>,
        movement: bool,
        active: bool,
        now: i32,
    ) -> Result<()> {
        let mut rows = Vec::new();
        let pvp = player.runtime.regeneration_scene.pvp_elapsed_ms.is_some();
        for a in &mut self.apcs {
            let live = active && !a.acknowledged && !a.unsummoning() && !a.player.runtime.hp.dead;
            let r = &mut a.player.runtime;
            if pvp {
                r.pvp_group = live.then_some(a.team);
                r.regeneration_scene.pvp_elapsed_ms = player.runtime.regeneration_scene.pvp_elapsed_ms;
            }
            if movement {
                a.field.advance(world, r, map, &mut rows, live, now)?;
                let id = a.identity();
                changes.extend(rows.drain(..).map(|v| (id, v)));
            }
        }
        if !movement {
            return Ok(());
        }
        for m in &mut self.monsters {
            let live = active && m.field_target() && m.data.floating_height <= 0;
            let foot = m.footprint();
            m.scan_fields(world, live, now);
            let id = m.identity();
            changes.extend(m.field.swamp_changes(true).map(|v| (id, v)));
            let controller = m.master() == Some(self.roster.local);
            if let Some((source, status, level)) = m.field.swamp_request(
                m.walking_velocity != [0.; 2],
                controller,
                foot.position[2],
                now,
            ) {
                let kind = ActiveStatus::from_id(status)?;
                if !m.statuses.as_ref().is_some_and(|s| s.has(kind)) {
                    let mut slot =
                        kind.parameters(&player.runtime.resources.statuses.table, level, MONSTER);
                    slot.probability = 100.;
                    let origin = ActiveStatusSource {
                        identity: Some(source),
                        ..Default::default()
                    };
                    m.install_hit_statuses(
                        &mut player.runtime,
                        &[slot],
                        source,
                        Some(origin),
                        now,
                        None,
                        false,
                        false,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// 51D914 只让当前控制者检测。场地对象没有角色攻击归属，随机源仍来自本机。
    pub fn attack_summons(
        &mut self,
        o: &mut PassiveObject,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if !o.device_attack() {
            return Ok(());
        }
        for target in &mut self.monsters {
            if target.master() != Some(self.roster.local) || !target.field_target() {
                continue;
            }
            let Some(bounds) = target.field_contact(o) else {
                continue;
            };
            let key = target.hit_key();
            if let Some(timer) = o.field_timer() {
                if !timer(&mut target.field, now) {
                    continue;
                }
            } else if !AddHitObject(&mut o.history, key) {
                continue;
            }
            let attack = o.attack.as_ref().context("missing device attack")?;
            let rate = target.stuck_chance(
                attack,
                o.direction(target.position()[0]),
                o.history.objects.len().saturating_sub(1),
                o.local_identity(),
                false,
                0.,
                now,
            );
            let stuck = StuckAttackValues::roll(rate, || player.runtime.damage.random_value());
            let p = crate::global::network::SendHitObjectPacket(
                player,
                o.local_identity(),
                target.identity(),
                bounds,
                stuck,
            );
            if target.receive_device(player, o, &p, true, now, &self.rules, &mut self.effects)? {
                self.hits.push(p);
            }
        }
        Ok(())
    }

    /// 944433 旁观端只回放 13 的命中特效，实际异常和生命由受击控制者的 0E、14 决定。
    pub fn receive_summon_field_hit(
        &mut self,
        sender: u16,
        o: &mut PassiveObject,
        player: &mut PlayerCharacter,
        p: &HitPacket,
        now: i32,
    ) -> Result<bool> {
        let Some(target) = self.monsters.iter_mut().find(|m| m.identity() == p.target) else {
            return Ok(false);
        };
        let bounds = hit_contact(p);
        if sender == self.roster.local
            || target.master() != Some(sender)
            || !target.field_target()
            || !o.attacks_field_target(target.team())
            || p.attacker != o.local_identity()
            || !bounds.origin[0].is_finite()
            || bounds.size.iter().any(|v| *v < 0.)
            || (o.field_timer().is_none() && !AddHitObject(&mut o.history, target.hit_key()))
        {
            return Ok(false);
        }
        target.receive_device(player, o, p, false, now, &self.rules, &mut self.effects)
    }
}

impl Monster {
    /// 6316C0 排除 lugaru，6315C0 排除 CNStarFish，631600 仅排除 CNBurningHela。
    fn scan_fields(&mut self, world: &ObjectWorld, live: bool, now: i32) {
        let lugaru = IsInCategory(&self.display().categories, 23);
        let starfish = native_rtti::starfish(self.info.monster_index);
        let hela = native_rtti::hela(self.info.monster_index);
        let foot = self.footprint();
        self.field.scan_swamp_filtered(world, foot, live, now, |index| {
            match index {
                1031 => !starfish,
                1056 => !hela,
                // DA2DF4 +3CC → 631650 恒返回 0，不排除任何怪物类别。
                1057 => true,
                _ => !lugaru,
            }
        });
    }

    /// 退场和死亡实例即使还在渲染，也不再作为本帧碰撞受体。
    fn field_target(&self) -> bool {
        self.summon.as_ref().is_none_or(|s| !s.exiting) && !self.acknowledged && self.hp > 0
    }

    /// 629270 在普通动画交集之后才记入本体计时。沿用怪物当前帧的受击类型。
    fn field_contact(&self, o: &PassiveObject) -> Option<CollisionBox> {
        if self.damage_protected() { return None; }
        let frame = self.animation.current_frame()?;
        if !matches!(frame.damage_type, None | Some(0 | 1)) || !o.attacks_field_target(self.team())
        {
            return None;
        }
        intersect_animation_boxes(
            o.attack_box_slice(),
            o.position(),
            o.motion.right,
            &frame.damage_boxes,
            self.position(),
            self.right,
        )
    }
}
