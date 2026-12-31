//! 角色装备事件只从本机控制端发起。各队员以同一份穿戴声明回放已选中的条目。
use dnf_game::global::animation::IsEnd;
use dnf_game::global::motion::{GetVelocity, IsMovablePosCollisionObject};
use dnf_game::global::object::{GetDirection, GetObjectTime, GetState, IsMyControlObject, getJob};
use dnf_game::global::skill::{GetCastTime, GetSkill, GetSkillLevel};
use dnf_game::global::status::{IsValidActiveStatus, sendSetActiveStatusPacket};
use super::*;
use dnf_game::character::player_skill_environment::SkillInventory;
use dnf_game::{
    attack::AttackInfo,
    character::{
        active_status::ActiveStatusSource, equipment_effects::*, movement::MovementDirection,
        player_skill_environment::PlayerSkillOutput, state::CharacterState,
    },
};
use dnf_protocol::{
    inventory::{CNRDInventory, Material},
    peer::{EquipmentEffectPacket, EquipmentState, EquipmentStatusPacket},
};
use dnf_pvf::equipment::EquipmentEffect as Effect;
use std::collections::BTreeMap;
#[cfg(test)]
pub(super) mod tests;
mod native;

#[derive(Default)]
pub(crate) struct Materials {
    available: BTreeMap<u32, u32>,
    slots: BTreeMap<u32, u16>,
    request: Option<Vec<Material>>,
    in_flight: bool,
    pending: Vec<Activation>,
    missing_since: BTreeMap<u32, i32>,
    notices: Vec<u32>,
}
impl Materials {
    /// 离屏回放等待频道确认，正常游戏仍可在响应前继续处理输入与移动。
    pub(crate) fn pending(&self) -> bool {
        self.in_flight || self.request.is_some() || !self.pending.is_empty()
    }

    /// 频道按请求顺序回复，上一批耗材的库存更新前不允许发出下一批。
    pub(crate) fn take_request(&mut self) -> Option<Vec<Material>> {
        let rows = self.request.take()?;
        self.in_flight = true;
        Some(rows)
    }

    /// 换房只放弃旧效果。已发送的扣料仍要等回执，避免拿它确认新房间里的触发。
    pub(super) fn change_room(&mut self, local: &mut ActiveCharacter) -> Result<()> {
        self.pending.clear();
        if self.request.take().is_some()
            && local.attack_instances.settle_status(false, local.player.runtime.resources.now_ms)
        {
            local.sync_attack_status()?;
        }
        self.available.clear();
        self.slots.clear();
        self.notices.clear();
        Ok(())
    }

    /// 464242 按实际堆叠检查数量，不把多个不足的格子伪装成一个整堆。
    pub(crate) fn refresh(&mut self, bag: &CNRDInventory, skills: &mut SkillInventory) {
        self.available.clear();
        self.slots.clear();
        let blocked = self.pending();
        skills.refresh(blocked);
        for item in bag.spaces.get(&0).into_iter().flat_map(|m| m.values()) {
            skills.observe(item);
            if !blocked && item.additional > self.available.get(&item.id).copied().unwrap_or_default() {
                self.available.insert(item.id, item.additional);
                self.slots.insert(item.id, item.slot);
            }
        }
    }

    /// 4EEE22 先于 4EEFCE。预留技能使用的槽位后，装备事件只能消费该堆余量。
    pub(super) fn reserve_skill(&mut self, skills: &mut SkillInventory) -> Result<()> {
        if let Some(rows) = skills.take_request() {
            anyhow::ensure!(!self.pending(), "material request already pending");
            for row in &rows {
                if self.slots.get(&row.id) == Some(&row.slot) {
                    let n = self.available.get_mut(&row.id).context("missing material")?;
                    *n = n.checked_sub(row.amount).context("insufficient material")?;
                }
            }
            self.request = Some(rows);
        }
        Ok(())
    }

    /// 487D50 同帧的技能与装备共用槽位请求，余量由各自的触发检查预留。
    fn queue_cost(&mut self, id: u32, amount: u32) -> Result<()> {
        let slot = *self.slots.get(&id).context("missing material slot")?;
        let rows = self.request.get_or_insert_with(Vec::new);
        if let Some(row) = rows.iter_mut().find(|r| r.slot == slot) {
            row.amount = row.amount.checked_add(amount).context("material overflow")?;
        } else {
            rows.push(Material { slot, id, amount });
        }
        Ok(())
    }

    /// 只在实际尝试挂接时提示缺料。同一材料按效果时长限制提示，不限制补料后重试。
    fn reserve_status(&mut self, id: u32, amount: u32, now: i32, duration: i32) -> Result<bool> {
        if self.in_flight {
            return Ok(false);
        }
        let available = self.available.get(&id).copied().unwrap_or_default();
        if available < amount {
            if self.missing_since.get(&id)
                .is_none_or(|&last| now.wrapping_sub(last) >= duration)
            {
                self.notices.push(id);
                self.missing_since.insert(id, now);
            }
            return Ok(false);
        }
        self.queue_cost(id, amount)?;
        self.available.insert(id, available - amount);
        self.missing_since.remove(&id);
        Ok(true)
    }

    /// 对等命中也可能在帧更新之前到达，统一在本机地下城界面交付。
    pub(super) fn notify_missing(
        &mut self,
        ui: &mut crate::game_ui::GameUi,
        assets: &Assets,
    ) -> Result<()> {
        for id in self.notices.drain(..) {
            ui.missing_item_notice(assets, id)?;
        }
        Ok(())
    }

    /// 同帧多个来源可以使用同一堆，按槽合并为一次频道请求，未确认前不创建需付费的对象。
    fn defer(&mut self, activation: Activation) -> Result<()> {
        for effect in &activation.effects {
            if let Effect::ConsumeItem(id, n) = effect {
                self.queue_cost(*id, (*n).try_into()?)?;
            }
        }
        self.pending.push(activation);
        Ok(())
    }
}

/// 首房中已安装的角色均为同队，来源和目标始终使用网络对象的两段标识。
fn actor(active: &ActiveCharacter, team: u16) -> Result<AuraActor> {
    let r = &active.player.runtime;
    Ok(AuraActor {
        identity: r.network_identity.context("missing equipment owner")?,
        position: r.position(),
        team,
        excluded: r.hp.dead,
    })
}

/// 在命中时保存有效槽的编号，避免派发后重新读取已发生变化的状态。
fn statuses(active: &ActiveCharacter) -> Vec<dnf_game::character::active_status::ActiveStatus> {
    active
        .player
        .runtime
        .resources
        .statuses
        .active()
        .map(|(kind, _)| kind)
        .collect()
}

/// 461330 所用的攻击类型、元素和状态均取自已经安装的攻击对象。
pub(super) fn attack_context(other: &ActiveCharacter, attack: &AttackInfo) -> EventContext {
    EventContext {
        target: other.player.runtime.network_identity,
        target_type: Some("human"),

        target_statuses: statuses(other),
        ..EventContext::from_attack(attack)
    }
}

impl DungeonScene {
    /// 项目扩展随可靠命中队列分发，不依赖怪物目标、房主或当前控制者。
    pub(super) fn publish_timed_equipment(&mut self, local: &ActiveCharacter, now: i32) -> Result<()> {
        if self.others.is_empty() || !IsMyControlObject(&local.player.runtime) {
            return Ok(());
        }
        let owner = local.player.runtime.network_identity.context("missing equipment owner")?;
        for (slot, item, remaining_ms) in local.attack_instances.timed_states(now) {
            self.outgoing.push(EquipmentStatusPacket {
                owner,
                position: self.combat.position,
                seed: local.player.runtime.resources.statuses.room_seed,
                slot,
                item,
                state: EquipmentState::Timed(remaining_ms),
            }.message());
        }
        Ok(())
    }

    /// 复用可靠装备状态通道。只有档位改变或重发房间基准时才同步，不向队友公开库存。
    pub(super) fn publish_quick_slots(&mut self, local: &ActiveCharacter) -> Result<()> {
        if self.others.is_empty() || !IsMyControlObject(&local.player.runtime) {
            return Ok(());
        }
        if let Some((slot, item, additional, count)) = local.attack_instances.quick_slot_state() {
            self.outgoing.push(EquipmentStatusPacket {
                owner: local.player.runtime.network_identity.context("missing equipment owner")?,
                position: self.combat.position,
                seed: local.player.runtime.resources.statuses.room_seed,
                slot,
                item,
                state: EquipmentState::QuickSlots { additional, count },
            }.message());
        }
        Ok(())
    }

    /// 只修改本房间发送者的穿戴副本。这里不重走本机触发、库存或缺料消息。
    pub(super) fn receive_equipment_status(
        &mut self,
        sender: u16,
        packet: EquipmentStatusPacket,
        local: &ActiveCharacter,
    ) -> Result<bool> {
        let r = &local.player.runtime;
        if sender == local.actor_id || packet.position != self.combat.position
            || packet.seed != r.resources.statuses.room_seed
        {
            return Ok(false);
        }
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let actor = &mut member.active;
        if IsMyControlObject(&actor.player.runtime)
            || actor.player.runtime.network_identity != Some(packet.owner)
        {
            return Ok(false);
        }
        let changed = match packet.state {
            EquipmentState::Timed(ms) => actor.attack_instances.receive_status(
                packet.slot, packet.item, ms, r.resources.now_ms,
            ),
            EquipmentState::QuickSlots { additional, count } => actor.attack_instances.receive_quick_slots(
                packet.slot, packet.item, additional, count,
            ),
        };
        if !changed {
            return Ok(false);
        }
        actor.sync_attack_status()?;
        Ok(true)
    }

    /// 先统一扫描，再一次性替换每个角色的能力，队伍遍历顺序不影响其他人的距离判断。
    pub(super) fn update_auras(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        now: i32,
    ) -> Result<()> {
        use dnf_game::action::{Candidate, Key, Kind};
        let timed = local.attack_instances.advance_status(now);
        if IsMyControlObject(&local.player.runtime) && !local.player.runtime.hp.dead {
            local.attack_instances.reserve_guard(|id,amount,duration|self.materials.reserve_status(id,amount,now,duration))?;
        }
        let quick = local.attack_instances.apply_quick_slots(&local.catalog, now);
        let growth = local.attack_instances.advance_growth(now, local.player.runtime.attributes.level);
        if timed || quick || growth {
            local.sync_attack_status()?;
            if timed {
                self.publish_timed_equipment(local, now)?;
            }
            if quick {
                self.publish_quick_slots(local)?;
            }
        }
        let mut inflicted=Vec::new();
        // 撤销包即使因离线丢失，副本也会按本地时钟到期。
        for member in &mut self.others {
            let active = &mut member.active;
            let growth = active.attack_instances.advance_growth(now, active.player.runtime.attributes.level);
            if active.attack_instances.advance_status(now) || growth {
                active.sync_attack_status()?;
            }
            if let Some(pvp)=&self.pvp && let Some(owner)=local.player.runtime.network_identity {
                let r=&mut active.player.runtime;
                let count=r.resources.statuses.take_inflicted_by(owner);
                if !count.is_empty() && pvp.team(local.actor_id)?!=pvp.team(active.actor_id)?
                    && let Some(target)=r.network_identity {
                    for kind in count {inflicted.push((target,r.position(),kind));}
                }
            }
        }
        for (target,position,kind) in inflicted {
            self.inflicted_status(local,pvf,target,position,now,kind)?;
        }
        let seats = std::iter::once(self.local_seat.unwrap_or_default())
            .chain(self.others.iter().map(|m| m.seat))
            .collect::<Vec<_>>();
        let members = std::iter::once(local)
            .chain(self.others.iter_mut().map(|m| &mut m.active))
            .collect::<Vec<_>>();
        // 4954EE 的地下城玩家队伍为 0，与召唤物沿用相同的队伍域。
        let mut actors = members
            .iter()
            .map(|m| {
                let mut a = actor(m, 0)?;
                if let Some(p) = &self.pvp {
                    a.team = p.team(m.actor_id)?;
                    a.excluded |= !p.live(m.actor_id);
                }
                Ok(a)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut identities: Vec<_> = actors.iter().map(|a| a.identity).collect();
        self.summons.advance_on_map(now, &identities, Some(self.world.collision_map()))?;
        let mut members = members;
        if !self.summons.0.is_empty() || members.len() > 1 {
            // 0x2E 在角色域分配编号，避开房间内现有的 APC。
            identities.extend(self.combat.battle.apcs.iter().map(|a| a.identity()));
            members[0].player.refresh_skill_delivery(&mut self.summons)?;
            if !self.summons.0.is_empty() {
                for a in &self.combat.battle.apcs {
                    if IsMyControlObject(&a.player.runtime) && !a.acknowledged && !a.unsummoning() {
                        a.player.refresh_skill_delivery(&mut self.summons)?;
                    }
                }
            }
            let messages = self.summons.publish(
                &mut members[0].player.objects,
                &identities,
                now,
            )?;
            if !self.summons.0.is_empty() || !self.combat.battle.apcs.is_empty() {
                let active = &mut *members[0];
                let room = self.entry.room().context("missing equipment summon room")?;
                self.combat.battle.install_equipment_summons(
                    pvf, self.world.collision_map(), room, &active.catalog, &active.equipment_rules,
                    &mut self.summons, &actors, &mut active.player, now,
                )?;
                for i in (0..self.combat.battle.apcs.len()).rev() {
                    if self.combat.battle.retired_equipment_apc(i) {
                        self.combat.battle.apcs.remove(i);
                        if i < self.combat.apc_views.len() {
                            self.combat.apc_views.remove(i);
                        }
                    }
                }
            }
            if members.len() > 1 {
                self.outgoing.extend(messages);
            } else {
                self.combat.battle.drain_solo_removals(&mut self.outgoing);
                // 单人频道也需在 42 前登记装备召唤的角色域编号。
                self.outgoing.extend(messages.into_iter().filter(|p| p.opcode == dnf_protocol::peer::CREATE_APC));
            }
        }
        // 5AC180 的牵引先落到角色和怪物，再为同帧判交、场地与 ACT 建立坐标快照。
        let collision = super::objects::blockers(members.iter().map(|m| &**m));
        if members.iter().any(|m| m.player.charging_stand_alone() || m.player.objects.has_deflect_pull() || m.player.objects.has_black_hole_pull() || m.player.charging_strongest() || m.player.has_device_pull())
            || self.combat.battle.apcs.iter().any(|a| a.player.charging_stand_alone() || a.player.objects.has_deflect_pull() || a.player.objects.has_black_hole_pull() || a.player.charging_strongest() || a.player.has_device_pull())
        {
            self.combat.battle.append_aura_actors(&mut actors);
            self.combat.battle.advance_pull_fields(now, &actors,
                members.iter_mut().map(|m| &mut m.player), self.world.collision_map(), &collision);
            actors.truncate(members.len());
            for (point, member) in actors.iter_mut().zip(&members) {
                point.position = member.player.runtime.position();
            }
        }
        let mut scene = vec![];
        for ((m, point), &seat) in members.iter().zip(&actors).zip(&seats) {
            let r = &m.player.runtime;
            scene.push(Candidate {
                key: Key::Character(point.identity),
                network: Some(point.identity),
                kind: Kind::Character(seat),
                team: Some(i32::from(point.team)),
                position: point.position,
                right: GetDirection(&r.resources) == MovementDirection::Right,
                level: i32::from(r.level),
                hp: Some(r.hp.value),
                max: Some(r.attributes.integer("[hp max]")?),
                mp: Some(m.player.usage.mp.value),
                alive: !point.excluded,
                confused: IsValidActiveStatus(
                    r,
                    dnf_game::character::active_status::ActiveStatus::Confuse,
                ),
                master: None,
                ai_target: None,
                attack: Some((&r.resources.motions.attack).into()),
                velocity: Some(std::array::from_fn(|i| GetVelocity(&r.physics, i))),
            });
            scene.extend(
                m.player
                    .objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead)
                    .map(|o| {
                        let mut c = o.candidate_in(point.identity);
                        c.team = c.team.or(Some(i32::from(point.team)));
                        c
                    }),
            );
        }
        for s in self.summons.0.iter().filter(|s| !s.in_battle && s.waiting.is_some()) {
            let master = scene
                .iter()
                .find(|c| !s.map_source && c.network == Some(s.summoner()))
                .map(|c| c.key);
            scene.push(Candidate {
                key: Key::Summon(s.id),
                network: s.network,
                kind: if s.kind == dnf_pvf::summon::Kind::Monster {
                    Kind::Monster(s.index)
                } else {
                    Kind::Apc
                },
                team: Some(s.team),
                position: s.position,
                right: s.right,
                level: s.level,
                hp: None,
                max: None,
                mp: None,
                alive: true,
                confused: false,
                master,
                ai_target: s.ai_target,
                velocity: s.velocity(),
                attack: None,
            });
        }
        for a in self.combat.battle.apcs.iter().filter(|a|!a.acknowledged){
            scene.push(a.candidate()?);
            scene.extend(a.player.objects.instances.iter().filter(|o|!o.dead).map(|o|o.candidate_in(a.identity())));
        }
        // 采用战斗表的双标识，不把地图怪物序号当成装备召唤物序号。
        scene.extend(
            self.combat
                .battle
                .monsters
                .iter()
                .filter_map(|m| m.object_candidate()),
        );
        // 先在同一份位置快照上计算牵引与疾病，再投递感染，避免遍历顺序改变结果。
        let map = self.world.collision_map();
        let mut spread = vec![];
        for (member, point) in members.iter_mut().zip(&actors) {
            let me = scene
                .iter()
                .find(|c| c.key == Key::Character(point.identity))
                .context("missing ACT member")?;
            spread.extend(
                member
                    .player
                    .runtime
                    .advance_appendages(*me, &scene, now, map, &collision)?,
            );
        }
        for summon in &mut self.summons.0 {
            let Some(me) = scene.iter().find(|c| c.key == Key::Summon(summon.id)) else {
                continue;
            };
            let foot = summon.footprint();
            // 5BC0C0 读取类别表 FECC90 的 24，固定物件仍计时但不移动。
            let fixed = summon.document.categories.iter().any(|c| c == "[fixture]");
            let update = summon.appendages.advance(*me, &scene, now, |position| {
                !fixed
                    && IsMovablePosCollisionObject(
                        map,
                        &dnf_game::world::CollisionFootprint { position, ..foot },
                        summon.document.floating_height.unwrap_or_default(),
                        &collision,
                    )
            });
            summon.appendages.advance_visuals(pvf, now)?;
            if let Some(pos) = update.position {
                summon.position = pos;
            }
            spread.extend(update.spread);
        }
        for s in spread {
            match s.target {
                Key::Character(id) => {
                    if let Some(m) = members
                        .iter_mut()
                        .find(|m| m.player.runtime.network_identity == Some(id))
                    {
                        m.player.runtime.appendages.infect(s, now);
                    }
                }
                Key::Summon(id) => {
                    if let Some(m) = self.summons.0.iter_mut().find(|m| m.id == id) {
                        m.appendages.infect(s, now);
                    }
                }
                _ => {}
            }
        }
        // 当前帧的 ACT 选择器使用已经完成牵引的坐标。
        for candidate in &mut scene {
            match candidate.key {
                Key::Character(id) => {
                    if let Some(m) = members
                        .iter()
                        .find(|m| m.player.runtime.network_identity == Some(id))
                    {
                        let r = &m.player.runtime;
                        candidate.position = r.position();
                        candidate.hp = Some(r.hp.value);
                        candidate.alive = !r.hp.dead;
                    }
                }
                Key::Summon(id) => {
                    if let Some(m) = self.summons.0.iter().find(|m| m.id == id) {
                        candidate.position = m.position;
                    }
                }
                _ => {}
            }
        }
        use dnf_game::passive_object::MovementBody;
        let mut bodies = Vec::new();
        for (m, point) in members.iter().zip(&actors) {
            let r = &m.player.runtime;
            if !r.hp.dead {
                let damage = if r.hit_enabled && r.damage_box_enabled {
                    r.resources
                        .motions
                        .current_frame()
                        .map(|f| f.damage_boxes.clone())
                        .unwrap_or_default()
                } else {
                    vec![]
                };
                bodies.push(MovementBody {
                    key: Key::Character(point.identity),
                    foot: r.collision_footprint(),
                    pass: None,
                    passage: Default::default(),
                    damage,
                });
            }
            bodies.extend(
                m.player
                    .objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead)
                    .map(MovementBody::passive),
            );
        }
        for m in self.summons.0.iter().filter(|m| !m.in_battle && m.waiting.is_some()) {
            bodies.push(MovementBody {
                key: Key::Summon(m.id),
                foot: m.footprint(),
                pass: None,
                passage: Default::default(),
                damage: m.damage_boxes().to_vec(),
            });
        }
        let mut scene: std::sync::Arc<[_]> = scene.into();
        if let Some(traps) = &mut self.world.traps {
            traps.world.map_cleared = self.combat.room_clear == Some(true);
            traps.world.install_bodies(bodies.clone().into());
            self.combat.battle.install_map_plant_targets(&mut traps.world,members.iter().map(|a|&a.player));
            let host = members.iter().position(|a| a.actor_id == self.combat.battle.host_actor())
                .context("missing MAP controller")?;
            self.world.advance_traps(pvf, now, scene.clone(), host != 0,
                Some((seats[host], &mut members[host].player.objects)))?;
            if let Some(traps) = &self.world.traps && traps.world.gravity_changed() {
                let adjustment = traps.world.map_gravity().adjustment;
                for member in &mut members {
                    member.player.runtime.set_map_gravity(adjustment)?;
                }
                self.combat.battle.set_map_gravity(adjustment)?;
            }
            if let Some(traps) = &mut self.world.traps
                && self.combat.battle.update_map_summons(
                    pvf, &self.world.collision_map, &mut members[host].player, &mut traps.world, now,
                )?
            {
                self.world.refresh_map_collision();
            }
            if let Some(traps) = &mut self.world.traps {
                traps
                    .world
                    .apply_observer_status(&mut members[0].player.runtime)?;
                traps.world.update_gate_keepers(&self.gate_kills, now)?;
                traps.world.advance_boss_gates(&self.combat.battle.map_boss_states(), now)?;
                bodies.extend(
                    traps
                        .world
                        .instances
                        .iter()
                        .filter(|o| !o.dead)
                        .map(MovementBody::passive),
                );
                scene = scene
                    .iter()
                    .copied()
                    .chain(
                        traps
                            .world
                            .instances
                            .iter()
                            .filter(|o| !o.dead)
                            .map(|o| o.candidate()),
                    )
                    .collect();
            }
        }
        let bodies: std::sync::Arc<[_]> = bodies.into();
        // 4EA230、64B984 共享目标高度。只在房间有人修得范围拘束或觉醒时收集。
        use dnf_game::passive_object::HoldTarget;
        let characters=members.iter().map(|a|&a.player).chain(self.combat.battle.apcs.iter().map(|a|&a.player));
        let hold_targets: std::sync::Arc<[_]> = if characters.clone().any(|p|
            p.objects.instances.iter().any(|o|o.definition.index==24019) ||
            p.runtime.has_delayed_hits() ||
            [57,73,74,88,105].iter().any(|k|GetSkillLevel(&p.runtime.skills, *k) > 0)) {
            characters.filter_map(|a|HoldTarget::character(&a.runtime))
                .chain(self.combat.battle.monsters.iter().filter_map(|m|m.hold_target())).collect()
        }else{std::sync::Arc::default()};
        for a in &mut self.combat.battle.apcs{
            a.player.objects.hold_targets=hold_targets.clone();
            a.player.objects.install_scene(a.identity(),!IsMyControlObject(&a.player.runtime),scene.clone());
            a.player.objects.install_bodies(bodies.clone());
        }
        if self.combat.battle.has_pending_sacrifice() || members.iter().any(|a|a.player.runtime.common_skills.has_area_changes())
            || self.combat.battle.apcs.iter().any(|a|a.player.runtime.common_skills.has_area_changes()) {
            self.combat.battle.deliver_area_changes(members.iter_mut().map(|a| &mut a.player))?;
        }
        // 578320 只扫描活动对象。召唤槽、被动对象和场景触发器都不占玩家席位。
        let fields = self.combat.battle.has_monster_auras()
            || members.iter().any(|m| m.player.has_auras())
            || self.combat.battle.apcs.iter().any(|a| a.player.has_auras());
        if fields || members.iter().any(|m| !m.effects.auras.is_empty()) {
            self.combat.battle.append_aura_actors(&mut actors);
        }
        for (i, (a, &point)) in members.iter_mut().zip(&actors).enumerate() {
            a.player
                .objects
                .install_scene(point.identity, i != 0, scene.clone());
            a.player.objects.install_bodies(bodies.clone());
            a.effects.advance(now, point, &actors);
            a.player.objects.hold_targets=hold_targets.clone();
            a.effects.advance_fortune_coins(&mut a.player, pvf, now)?;
            a.effects.advance_restores(&mut a.player, now)?;
        }
        // 原+308、原生状态目标与AI技能使用同一份活动表，不以技能57/74/88学习门限制原生物件。
        {
            let mut players=members.iter_mut().map(|m|&mut m.player).collect::<Vec<_>>();
            self.combat.battle.resolve_player_status_attempts(&mut players,self.world.collision_map(),now)?;
            self.combat.battle.install_player_native_targets(&mut players)?;
            self.combat.battle.install_player_plant_targets(&mut players);
            self.combat.battle.install_hyunmoo_targets(&mut players,self.world.collision_map());
            // 5DD8D0、5DD490 查询实际施法者，同一控制席下的 APC 也需结算分摊。
            let battle = &mut self.combat.battle;
            if players.iter().any(|p| p.runtime.needs_protection_source())
                || battle.apcs.iter().any(|a| a.player.runtime.needs_protection_source()) {
                players.extend(battle.apcs.iter_mut().filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| &mut a.player));
                dnf_game::jobs::player::PlayerCharacter::sync_priest_protection(&mut players,
                    |id| battle.monsters.iter().find(|m| m.identity() == id).map(|m| m.position()))?;
            }
        }
        let triggers = dnf_game::passive_object::ObjectWorld::room_triggers(
            members
                .iter()
                .map(|m| &m.player.objects)
                .chain(self.world.traps.iter().map(|t| &t.world)),
        );
        for m in &mut members {
            m.player.objects.install_trigger_scene(triggers.clone());
        }
        let mut field_changes = if fields {
            self.combat.battle.object_aura_changes(now, &actors,
                members.iter_mut().map(|m| &mut m.player))
        } else {Vec::new()};
        if fields {
            self.combat.battle.advance_damage_auras(now, &actors, members.iter_mut().map(|m| &mut m.player))?;
        }
        if let Some(traps) = &self.world.traps {
            self.combat.battle.advance_summon_fields(
                &traps.world, self.world.collision_map(), &mut members[0].player,
                &mut field_changes, traps.field_movement,
                self.pvp.as_ref().is_none_or(|pvp| !pvp.finished), now,
            )?;
        }
        // 15 的子物件在房主被动对象表中，地图来源移除后仍须继续处理脚底接触。
        let egg_host = self.world.traps.as_ref().filter(|t| t.has_eggs)
            .and_then(|_| members.iter().position(|a| a.actor_id == self.combat.battle.host_actor()));
        if let Some(i) = egg_host {
            self.combat.battle.advance_egg_fields(
                &members[i].player.objects,
                self.world.collision_map(),
                &mut field_changes,
                now,
            )?;
        }
        for (member,actor) in members.iter().zip(&actors) {
            self.combat.battle.equipped_monster_fields(&member.player.runtime,*actor,&mut field_changes);
        }
        self.combat.battle.sync_equipment_auras(members.iter().map(|m| &m.effects), &field_changes)?;
        // 4E7CC0 依据席位排列，接收端和控制端使用同一套在场成员，排除召唤物和 APC。
        let mut party = members
            .iter()
            .zip(&seats)
            .zip(&actors)
            .filter_map(|((m, seat), actor)| {
                let r = &m.player.runtime;
                (!r.hp.dead && !actor.excluded).then_some((
                    *seat,
                    r.network_identity?,
                    r.position(),
                    actor.team,
                    m.player.absorbing_blood(),
                    getJob(&m.player.skill_environment),
                ))
            })
            .collect::<Vec<_>>();
        party.sort_by_key(|row| row.0);
        let casters = party
            .iter()
            .filter(|row| row.4)
            .map(|row| (row.1, row.2))
            .collect::<Vec<_>>();
        for i in 0..members.len() {
            // 4E7D64 → 6FDFE0 在方向分配前检查目标职业。
            members[i].player.set_party_members(party.iter()
                .filter(|row|row.3==actors[i].team).map(|row|(row.1,row.2,row.5)));
            while let Some(effect) = members[i].player.runtime.take_party_effect() {
                if let Some((target, _)) = members.iter_mut().zip(&actors).find(|(m, actor)|
                    !actor.excluded && actor.team == actors[i].team
                    && m.player.runtime.network_identity == Some(effect.target)) {
                    target.player.runtime.apply_party_effect(effect, now);
                }
            }
        }
        // 787800 在职业状态分派前扫描。多个角色在同一帧查询同类异常只遍历一次房间。
        let mut affected = Vec::new();
        let mut scanned = None;
        for i in 0..members.len() {
            if let Some(kind) = members[i].player.status_scan_due(now) {
                if scanned != Some(kind) {
                    affected.clear();
                    affected.extend(members.iter().map(|m| &m.player.runtime)
                        .filter(|r| !r.hp.dead && r.resources.statuses.has(kind)).map(|r| r.position()));
                    affected.extend(self.combat.battle.affected_positions(kind));
                    scanned = Some(kind);
                }
            }
            members[i].player.observe_bleeding_enemies(now,self.combat.battle.bleeding_enemies().map(|(id,_)|id));
            members[i].player.advance_bleeding_absorption(now,&casters,self.combat.battle.bleeding_enemies());
            members[i].player.refresh_scene_passives(now, &affected)?;
        }
        let mut changes = vec![vec![]; members.len()];
        for (i, m) in members.iter().enumerate() {
            // 角色附加由 sync_actor_sources 统一采集，此处只提交本次场景扫描的来源。
            changes[i].extend(m.effects.changes.iter().chain(&m.effects.fairy_changes).map(|(c, _)| c.clone()));
            changes[i].extend(field_changes.iter().filter(|(id,_)| *id==actors[i].identity).map(|(_,v)|v.clone()));
            let party_size=if self.pvp.is_none() {members.len()}else{
                actors[..members.len()].iter().filter(|a|a.team==actors[i].team && !a.excluded).count().max(1)
            };
            m.attack_instances.party_changes(party_size, &mut changes[i]);
            m.attack_instances.conditional_changes(&m.player.runtime,m.bonuses.weapon(),party_size,&mut changes[i])?;
            for (a, out) in actors.iter().zip(&mut changes) {
                m.effects.append_changes(a.identity, out);
            }
        }
        if let (Some(p), Some(traps)) = (&mut self.pvp, &self.world.traps)
            && traps.field_movement
        {
            for ((actor, seat), out) in members.iter_mut().zip(&seats).zip(&mut changes) {
                let eligible = p.hittable(actor.actor_id, now);
                p.field[usize::from(*seat)].advance(&traps.world, &mut actor.player.runtime,
                    self.world.collision_map(), out, eligible, now)?;
            }
        }
        if self.pvp.is_none()
            && let Some(traps) = &mut self.world.traps
            && traps.field_movement
        {
            for (actor, out) in members.iter_mut().zip(&mut changes) {
                traps.egg_fields.entry(actor.actor_id).or_default().advance(
                    &traps.world, &mut actor.player.runtime, &self.world.collision_map,
                    out, true, now,
                )?;
            }
        }
        if let (Some(i), Some(traps)) = (egg_host, &mut self.world.traps) {
            let (before, rest) = members.split_at_mut(i);
            let (host, after) = rest.split_first_mut().unwrap();
            let objects = &host.player.objects;
            let actors = before
                .iter_mut()
                .map(|m| (m.actor_id, &mut m.player.runtime))
                .chain(std::iter::once((host.actor_id, &mut host.player.runtime)))
                .chain(
                    after
                        .iter_mut()
                        .map(|m| (m.actor_id, &mut m.player.runtime)),
                );
            for ((id, runtime), out) in actors.zip(&mut changes) {
                traps.egg_fields.entry(id).or_default().advance(
                    objects,
                    runtime,
                    &self.world.collision_map,
                    out,
                    true,
                    now,
                )?;
            }
        }
        for (m, changes) in members.into_iter().zip(changes) {
            m.effects.buffs.sync(&mut m.player, pvf, now)?;
            let expired = m.projection.expire_stats(&mut m.player.runtime.attributes, now)?;
            if m.projection
                .sync_actor_sources(&mut m.player, Some(changes))? || expired
            {
                m.player.on_attributes_changed(true, false)?;
            }
        }
        Ok(())
    }

    /// 4E9D66 与 4EEFCE 只读取已提交的技能使用通知。施法时间由 562520 取当前等级。
    pub(super) fn equipment_skills(
        &mut self,
        active: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        now: i32,
    ) -> Result<()> {
        let skills = active
            .player
            .skill_environment
            .outputs
            .iter()
            .filter_map(|out| match out {
                PlayerSkillOutput::Used(n) => Some(i32::from(n.skill)),
                _ => None,
            })
            .collect::<Vec<_>>();
        for id in skills {
            let job = getJob(&active.player.skill_environment).try_into()?;
            if IsMyControlObject(&active.player.runtime)
                && active
                    .attack_instances
                    .summon_skill(job, id, || active.player.runtime.damage.random_value())
                && let Some((req, options)) =
                    active
                        .attack_instances
                        .extra_summon(&mut active.player, Some(id), None)
            {
                let team = self.pvp.as_ref().map(|p| p.team(active.actor_id)).transpose()?.unwrap_or(0);
                if self.summons.create_at(pvf, req, now, team.into(), true)? {
                    let seat = self.local_seat.unwrap_or_default();
                    let stats = active.player.runtime.attributes.primary_stats()?;
                    self.summons
                        .0
                        .last_mut()
                        .context("missing additional summon")?
                        .bind_equipment(
                            dnf_protocol::peer::passive_network(seat),
                            false,
                            options,
                            [stats[0], stats[1]],
                        )?;
                }
            }
            // 4EEF55..4EEFCE 的所有路径均分派事件 3。指令优惠位只供 19 的接收者读取。
            // 4E9D05..4E9D66 的四个空参数不传敌人，不能借用上一击或自动选敌。
            let ctx = EventContext {
                skill: Some((job, id)),
                ..Default::default()
            };
            self.event(
                active,
                pvf,
                EquipmentEvent::EventUseSkill { job, id },
                ctx.clone(),
                now,
            )?;
            let player = &mut active.player;
            let casting = GetSkill(&player.runtime.skills, id)
                .is_some_and(|s| GetCastTime(s, &mut player.skill_environment) > 0);
            self.event(
                active,
                pvf,
                EquipmentEvent::UseSkill { job, id, casting },
                ctx,
                now,
            )?;
        }
        self.equipment_state_changed(active, pvf, now)?;
        if active.player.runtime.hp.dead != self.equipment_dead {
            self.equipment_dead = active.player.runtime.hp.dead;
            if self.equipment_dead {
                self.event(active, pvf, EquipmentEvent::Death, Default::default(), now)?;
            }
        }
        self.event(active, pvf, EquipmentEvent::Timer, Default::default(), now)
    }

    /// 4E994D 按动作进入分派。保留职业独立换状态的通知，重复读取同一动作不重抽概率。
    pub(super) fn equipment_state_changed(
        &mut self,
        active: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        now: i32,
    ) -> Result<()> {
        let r = &active.player.runtime;
        let entry = (GetState(&r.action), r.resources.equipment_state_entries);
        if self.equipment_state != Some(entry) {
            self.equipment_state = Some(entry);
            self.event(active, pvf, EquipmentEvent::StateChanged, Default::default(), now)?;
        }
        Ok(())
    }

    /// 本帧碰撞、应用层回送和受体控制席提交的场地攻击共用一个出口。先取走主击报告再执行追加段。
    pub(super) fn dispatch_equipment_hits(
        &mut self,
        active: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        start: usize,
    ) -> Result<()> {
        let now = active.player.runtime.resources.now_ms;
        // 4FB1F3 发生在发送 13 之前。保留每次碰撞前后的消息，不把所有事件 4 提到第一击之前。
        let mut cursor = start;
        for (event, ctx) in std::mem::take(&mut self.combat.battle.equipment_hits) {
            use dnf_protocol::peer::{HIT, HitPacket};
            // 远程怪物的 14 尚未到达，保留此次攻击参数，不能用 0 代替结算值。
            if matches!(event, EquipmentEvent::AttackSuccess)
                && active.effects.requires_damage_report
                && !ctx.damage_known
                && self.combat.battle.monsters.iter().any(|m| {
                    Some(m.identity()) == ctx.target && m.master() != Some(active.actor_id)
                })
            {
                self.combat.pending_damage.push(ctx);
                continue;
            }
            let before = self.outgoing.len();
            let target = ctx.target;
            self.event(active, pvf, event, ctx, now)?;
            if matches!(event, EquipmentEvent::EventAttackSuccess) && !self.others.is_empty() {
                let owner = active.player.runtime.network_identity;
                if let Some(offset) = self.outgoing[cursor..before].iter().position(|message| {
                    message.opcode == HIT
                        && HitPacket::decode_body(&message.body)
                            .is_ok_and(|p| Some(p.attacker) == owner && Some(p.target) == target)
                }) {
                    let index = cursor + offset;
                    let count = self.outgoing.len() - before;
                    self.outgoing[index..].rotate_right(count);
                    cursor = index + count + 1;
                }
            }
        }
        Ok(())
    }

    /// 只有已通过受体控制权校验的 14 能核销一次命中。百分比按计算伤害取值，不按剩余 HP 截断。
    pub(super) fn complete_equipment_hit(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        report: &dnf_protocol::peer::HpDamagePacket,
        before: i32,
        maximum: i32,
    ) -> Result<()> {
        let Some(i) = self.combat.pending_damage.iter().position(|ctx| ctx.matches_report(report)) else {
            return Ok(());
        };
        let mut ctx = self.combat.pending_damage.remove(i);
        ctx.record_attack(before, maximum, report.damage, report.critical);
        self.event(local, pvf, EquipmentEvent::AttackSuccess, ctx, local.player.runtime.resources.now_ms)
    }

    /// 本机事件在选择来源、概率抽取和扣料前检查角色控制权。
    pub(super) fn event(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        event: EquipmentEvent,
        mut ctx: EventContext,
        now: i32,
    ) -> Result<()> {
        let r = &local.player.runtime;
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let owner = r.network_identity.context("equipment owner missing")?;
        if matches!(event,EquipmentEvent::AttackSuccess|EquipmentEvent::Hit|EquipmentEvent::EventUseSkill{..}) {
            ctx.combo=local.player.equipment_combo();
            if ctx.distance.is_none() && let Some(id)=ctx.target {
                ctx.distance=self.others.iter().find(|m|m.active.player.runtime.network_identity==Some(id))
                    .map(|m|object_distance(r.position(),m.active.player.runtime.position()));
            }
            let activations=local.attack_instances.activate(event,&ctx,now,||local.player.runtime.damage.random_value());
            for activation in activations {
                self.apply_registration(local,pvf,event,&ctx,activation,now)?;
            }
        }
        // 4BEB34 → 5A3FE0 只检查持有者和耗材，不依赖目标的坐标或预警对象。
        if matches!(event, EquipmentEvent::AttackSuccess)
            && local.attack_instances.start_status(now, !self.others.is_empty(), |id, amount, duration| {
                self.materials.reserve_status(id, amount, now, duration)
            })?
        {
            local.sync_attack_status()?;
        }
        if matches!(event, EquipmentEvent::AttackSuccess)
            && local.attack_instances.has_attack()
            && let Some(target) = ctx.target
            && let Some(hit) = self
                .combat
                .battle
                .monsters
                .iter()
                .find(|m| m.identity() == target)
                .map(|m| m.position())
                .or_else(|| {
                    self.others
                        .iter()
                        .find(|m| m.active.player.runtime.network_identity == Some(target))
                        .map(|m| m.active.player.runtime.position())
                })
        {
            let r = &mut local.player.runtime;
            let net = self
                .local_seat
                .filter(|_| !self.others.is_empty())
                .map(dnf_protocol::peer::passive_network);
            for warning in local.attack_instances.attack(
                target,
                r.position(),
                hit,
                GetObjectTime(r),
                r.hit_damage_type(),
                || r.damage.random_value(),
            ) {
                if let Some(message) = local.player.objects.attack_warning(
                    pvf,
                    warning,
                    owner,
                    GetDirection(&r.resources) == MovementDirection::Right,
                    net,
                    now,
                )? {
                    self.outgoing.push(message);
                }
            }
        }
        let r = &local.player.runtime;
        ctx.mode = local.player.skill_environment.modifier.mode;
        // 13 与 14 之间可能解除或获得失明。命中时的空列表也必须保留。
        if ctx.hit.is_none() {
            ctx.my_statuses = statuses(local);
        }
        ctx.status_probability = r.attributes.status_control.probability;
        if ctx.distance.is_none()
            && let Some(target) = ctx.target
        {
            ctx.distance = self
                .others
                .iter()
                .find(|m| m.active.player.runtime.network_identity == Some(target))
                .map(|m| object_distance(r.position(), m.active.player.runtime.position()));
        }
        if ctx.hp_mp[0].1 <= 0 {
            ctx.hp_mp[0] = (r.hp.value, r.attributes.integer("[hp max]")?);
        }
        ctx.hp_mp[1] = (
            local.player.usage.mp.value,
            r.attributes.integer("[mp max]")?,
        );
        ctx.state = match GetState(&r.action) {
            CharacterState::Standing => Some("stand"),
            CharacterState::Running => Some("dash"),
            CharacterState::DashAttack => Some("dash attack"),
            CharacterState::JumpAttack => Some("jump attack"),
            CharacterState::NormalAttack => Some("attack"),
            CharacterState::Down => Some("down"),
            _ => None,
        };
        for activation in
            local
                .effects
                .trigger(owner, event, &ctx, now, &mut self.materials.available)?
        {
            if activation
                .effects
                .iter()
                .any(|e| matches!(e, Effect::ConsumeItem(..)))
            {
                self.materials.defer(activation)?;
            } else {
                self.execute_equipment(local, pvf, activation, true)?;
            }
        }
        Ok(())
    }

    /// 频道工人已先安装余量。失败与离场均不能让待处理的付费效果落到其他人身上。
    pub(crate) fn material_result(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        ok: bool,
    ) -> Result<()> {
        self.materials.in_flight = false;
        let now = local.player.runtime.resources.now_ms;
        if local.attack_instances.settle_status(ok, now) {
            local.sync_attack_status()?;
            self.publish_timed_equipment(local, now)?;
        }
        for activation in std::mem::take(&mut self.materials.pending) {
            if ok
                && Some(activation.packet.owner) == local.player.runtime.network_identity
                && local.effects.still_equipped(&activation)
            {
                self.execute_equipment(local, pvf, activation, true)?;
            }
        }
        Ok(())
    }

    /// 只注入同一时刻的攻击成功事件。保留穿戴、概率、冷却、耐久请求和频道回执的正式路径。
    #[cfg(test)]
    pub(crate) fn fixture_weapon_wear(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &Assets,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        for _ in 0..1024 {
            self.event(
                local,
                &assets.pvf,
                EquipmentEvent::AttackSuccess,
                Default::default(),
                now,
            )?;
        }
        ensure!(
            local
                .player
                .runtime
                .resources
                .statuses
                .durability_requests
                .as_slice()
                == [9],
            "expected exactly one weapon durability request"
        );
        Ok(())
    }

    /// 只在测试端提供受击或命中事件。真实穿戴、概率、冷却、创建和发送仍由正式代码决定。
    #[cfg(test)]
    pub(crate) fn fixture_summon_hit(&mut self, local: &mut ActiveCharacter, pvf: &dnf_pvf::Archive,
        attack: bool, count: usize) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        let target = self.combat.battle.monsters.first().context("missing test attacker")?.identity();
        let before = self.summons.0.len();
        let event = if attack { EquipmentEvent::AttackSuccess } else { EquipmentEvent::Hit };
        for _ in 0..2048 {
            self.event(local, pvf, event, EventContext { target: Some(target), damage_known: attack, ..Default::default() }, now)?;
            if self.summons.0.len().saturating_sub(before) >= count { return Ok(()); }
        }
        anyhow::bail!("no summon after test hits")
    }

    /// 双端从同一 EQU 取运动声明。仅在测试程序中复制为同一事件的两条必触发条件。
    #[cfg(test)]
    pub(crate) fn fixture_equipment(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &Assets,
        send: bool,
    ) -> Result<()> {
        use dnf_pvf::equipment::{EquipmentCondition, EquipmentTest};
        let item = 33656;
        let equ = assets.equipped_catalog()?.get(item)?;
        let object = equ
            .parameters
            .as_ref()
            .context("missing test EQU")?
            .ability
            .conditions
            .iter()
            .flat_map(|c| &c.effects)
            .find_map(|effect| match effect {
                Effect::PassiveObject(list) => list.iter().find(|o| o.index == 30065),
                _ => None,
            })
            .context("missing Redrock")?;
        let condition = EquipmentCondition {
            tests: vec![EquipmentTest::EventAttackSuccess(1)],
            effects: vec![
                Effect::Target("myself".into(), None),
                Effect::PassiveObject(vec![object.clone()]),
            ],
        };
        let actor = if send {
            &mut *local
        } else {
            &mut self.others.first_mut().context("missing test peer")?.active
        };
        actor.effects.install(&[EffectSource {
            enchant: None,
            item,
            slot: equ.slot,
            set: None,
            aura: None,
            conditions: vec![condition; 2],
        }]);
        if send {
            self.event(
                local,
                &assets.pvf,
                EquipmentEvent::EventAttackSuccess,
                Default::default(),
                local.player.runtime.resources.now_ms,
            )?;
        }
        Ok(())
    }

    /// 946318 用发送者实际穿戴资料还原效果，消息不能传入能力值或指定其他队员为来源。
    pub(super) fn receive_equipment(
        &mut self,
        sender: u16,
        p: EquipmentEffectPacket,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        ensure!(
            Some(p.owner) == m.active.player.runtime.network_identity,
            "equipment owner mismatch"
        );
        let Some(activation) = m.active.effects.receive(p, m.active.player.skill_environment.modifier.mode)? else {
            return Ok(false);
        };
        m.expected_damage.clear();
        m.equipment_objects.clear();
        self.execute_equipment(local, pvf, activation, false)?;
        Ok(true)
    }

    /// 46C270 依序改变目标集合，能力与异常使用同一个持续时间，物件使用发射者的世界。
    fn execute_equipment(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        a: Activation,
        send: bool,
    ) -> Result<()> {
        let packet = &a.packet;
        let now = local.player.runtime.resources.now_ms;
        let owner = std::iter::once(&*local)
            .chain(self.others.iter().map(|m| &m.active))
            .find(|m| m.player.runtime.network_identity == Some(packet.owner))
            .context("missing equipment actor")?;
        let source = ActiveStatusSource::character(&owner.player.runtime)?;
        let mode = owner.player.skill_environment.modifier.mode;
        let owner_knockback = GetState(&owner.player.runtime.action) == CharacterState::Knockback;
        let right = GetDirection(&owner.player.runtime.resources) == MovementDirection::Right;
        let origin = owner.player.runtime.position();
        let summon_stats = owner.player.runtime.attributes.primary_stats()?;
        let summon_seat = if send {
            Some(self.local_seat.unwrap_or_default())
        } else {
            self.others
                .iter()
                .find(|m| m.active.player.runtime.network_identity == Some(packet.owner))
                .map(|m| m.seat)
        };
        let mut targets = Vec::new();
        let mut moving_created = false;
        if send && !self.others.is_empty() {
            self.outgoing.push(packet.message()?);
        }
        let owner_team=self.pvp.as_ref().map(|p|p.team(packet.owner[1])).transpose()?.unwrap_or(0);
        let native=a.native_item();
        if let Some(item @ (10092|10094|33630|26033))=native
            && let Some(m)=std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m|&mut m.active))
                .find(|m|m.player.runtime.network_identity==Some(packet.owner)) {
            if item==26033 && packet.condition>=3 {
                let coin=m.catalog.1.stackables.get(&1047).and_then(|s|s.consumable.as_ref()?.coin).context("missing fortune coin")?;
                m.effects.start_fortune_coin(&mut m.player,pvf,coin,u32::from(packet.condition==4),now)?;
            }else if item!=26033 {m.player.equipment_spell(pvf,item)?;}
        }
        let mut timing = EffectDuration::default();
        for (effect, duration) in a.timed_effects() {
            match effect {
                Effect::ReduceDuration(tag, n) => timing.reduce(mode, tag, *n, duration),
                Effect::Target(kind, radius) => {
                    targets.clear();
                    if let Some(radius) = radius {
                        targets = self
                            .combat
                            .battle
                            .equipment_targets(origin, owner_team, kind, *radius);
                    }
                    for m in std::iter::once(&*local).chain(self.others.iter().map(|m| &m.active)) {
                        let Some(id)=m.player.runtime.network_identity else {continue};
                        let same=self.pvp.as_ref().map(|p|p.team(m.actor_id)).transpose()?.unwrap_or(0)==owner_team;
                        let position=m.player.runtime.position();
                        let alive=!m.player.runtime.hp.dead && self.pvp.as_ref().is_none_or(|p|p.live(m.actor_id));
                        let chosen=match kind.as_str() {
                            "myself"=>id==packet.owner,
                            "enemy"=>Some(id)==packet.target && !same && self.pvp.as_ref().is_some_and(|p|
                                p.info.enemies(packet.owner[1],m.actor_id) && p.hittable(m.actor_id,now)),
                            "party"=>same && alive,
                            "all enemy"|"enemy near"|"enemy far"|"enemy hp min"|"enemy hp max" if !same && alive && self.pvp.as_ref().is_some_and(|p|p.hittable(m.actor_id,now))=>{
                                let distance=object_distance(origin,position);
                                let limit=radius.unwrap_or_default();
                                if distance>=limit && (limit>0 || kind!="all enemy") {continue;}
                                if kind!="all enemy" && let Some((_,old))=targets.first() {
                                    let previous=object_distance(origin,*old);
                                    if !matches!((kind.as_str(),distance.cmp(&previous)),
                                        ("enemy near",std::cmp::Ordering::Less)|("enemy far",std::cmp::Ordering::Greater)) {continue;}
                                    targets.clear();
                                }
                                true
                            }
                            _=>false,
                        };
                        if chosen {targets.push((id,position));}
                    }
                    // 指定敌方的被动对象与召唤需要命中目标的位置。怪物与队员共用网络标识。
                    if kind == "enemy"
                        && let Some(id) = packet.target
                        && let Some(m) = self
                            .combat
                            .battle
                            .monsters
                            .iter()
                            .find(|m| m.identity() == id && m.team()!=owner_team)
                    {
                        targets.push((id, m.position()));
                    }
                    // 46CD7A..46CDE7 过滤标志来自控制端，不再抽取。
                    if packet.arguments.first() == Some(&1) {
                        targets.retain(|(id, _)| {
                            self.combat
                                .battle
                                .monsters
                                .iter()
                                .any(|m| m.identity() == *id && !m.human_armor())
                        });
                    }
                }
                Effect::Restore(stat, unit, amount, ms) => {
                    for m in std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                    {
                        let r = &m.player.runtime;
                        if IsMyControlObject(r)
                            && !r.hp.dead
                            && targets
                                .iter()
                                .any(|(id, _)| Some(*id) == r.network_identity)
                        {
                            m.effects
                                .restore(stat, unit, *amount, *ms, now, &m.player)?;
                        }
                    }
                }
                // 46E8B1 校验来源槽。耐久由既有 Wear 回执更新，远端不重复请求。
                Effect::Reduction(name, _) if send && name == "weapon" && packet.slot == 9 => {
                    local
                        .player
                        .runtime
                        .resources
                        .statuses
                        .durability_requests
                        .push(packet.slot);
                }
                // 46E4F8 按目标高度加 60，只有拥有者创建，接收端由同一条 2D 确认模板和伤害。
                Effect::Thorn(percent) => {
                    let hits = dnf_game::character::active_status::StatusAttack::thorn(
                        &packet.arguments,
                        *percent,
                    );
                    for &(target, _) in &targets {
                        for &(index, value) in &hits {
                            self.equipment_damage_object(local,pvf,packet.owner,target,index,value,send)?;
                        }
                    }
                }
                // 46D338 虽读取第一个选择值，百分比计算只取事件伤害与第三个值。
                Effect::AddAbsoluteDamage(_, unit, amount) => {
                    let Some(value) = a.absolute_damage(unit, *amount) else {
                        continue;
                    };
                    // 主击可能已经扣到零。保留同次命中的目标，追加段由目标控制端决定是否只显示。
                    for &(target, _) in &targets {
                        self.equipment_damage_object(local,pvf,packet.owner,target,
                            dnf_game::character::active_status::StatusAttack::ABSOLUTE,value,send)?;
                    }
                }
                Effect::Knockback(_) | Effect::Disenchant(_) => {
                    for t in std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m|&mut m.active)) {
                        if !targets.iter().any(|(id,_)|Some(*id)==t.player.runtime.network_identity) {
                            continue;
                        }
                        if matches!(effect, Effect::Disenchant(_)) {
                            t.player.disenchant()?;
                        } else {
                            t.player.runtime.equipment_knockback(owner_knockback);
                        }
                    }
                    let controller = self.combat.battle.local_actor();
                    for m in &mut self.combat.battle.monsters {
                        if !targets.iter().any(|(id, _)| *id == m.identity()) {
                            continue;
                        }
                        if matches!(effect, Effect::Disenchant(_)) {
                            m.disenchant();
                        } else {
                            m.equipment_knockback(controller, owner_knockback, now)?;
                        }
                    }
                }
                Effect::SkillLevelup(job, id, amount) => {
                    if let Some(owner) = std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                        .find(|m| m.player.runtime.network_identity == Some(packet.owner))
                    {
                        owner.player.equipment_skill_level(job, *id, *amount);
                    }
                }
                // 46EA12、46EA1D 两次均取装备拥有者，独立于当前目标集合。
                Effect::ElementalWeapon(name) => {
                    for owner in std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                    {
                        if native==Some(29119) {
                            if !targets.iter().any(|(id,_)|Some(*id)==owner.player.runtime.network_identity) {continue;}
                        }else if owner.player.runtime.network_identity!=Some(packet.owner) {continue;}
                        owner.player.runtime.enchant_weapon(
                            dnf_pvf::equipment::condition_element(name),
                            timing.resolve(duration,true),
                            now,
                        );
                    }
                }
                Effect::SummonMonster(index, level, limit)
                | Effect::SummonApc(index, level, limit) => {
                    use dnf_pvf::summon::Kind;
                    for (_, position) in &targets {
                        let summon_duration = timing.resolve(duration, false);
                        let team = self.pvp.as_ref().map(|p| p.team(packet.owner[1])).transpose()?.unwrap_or(0);
                        let created = self.summons.create_at(
                            pvf,
                            summon::SummonRequest {
                                owner: packet.owner,
                                target: *position,
                                right,
                                index: *index,
                                kind: if matches!(effect, Effect::SummonMonster(..)) {
                                    Kind::Monster
                                } else {
                                    Kind::Apc
                                },
                                level: if *level == -1 { source.level } else { *level },
                                limit: *limit,
                                duration: summon_duration,
                            },
                            now, team.into(), true,
                        )?;
                        if created && let Some(seat) = summon_seat {
                            let summon = self
                                .summons
                                .0
                                .last_mut()
                                .context("missing equipment summon")?;
                            summon.bind_equipment(
                                dnf_protocol::peer::passive_network(seat),
                                !send,
                                dnf_protocol::peer::SummonOptions::equipment(summon_duration),
                                [summon_stats[0], summon_stats[1]],
                            )?;
                        }
                    }
                }
                Effect::PassiveObject(list) => {
                    for (_, position) in &targets {
                        for obj in list {
                            let stationary = obj.mode == 0 && obj.particle.is_empty();
                            let moving = obj.mode == 0 && !obj.particle.is_empty();
                            if !send && matches!(obj.mode, 0..=2) {
                                if let Some(m) = self.others.iter_mut().find(|m| {
                                    m.active.player.runtime.network_identity == Some(packet.owner)
                                }) {
                                    m.equipment_objects.push(obj.clone());
                                }
                                continue;
                            }
                            let network = self
                                .local_seat
                                .filter(|_| send && stationary && !self.others.is_empty());
                            let movement_net = self
                                .local_seat
                                .filter(|_| send && moving && !self.others.is_empty());
                            let warning_net = self.local_seat.filter(|_| {
                                send && matches!(obj.mode, 1 | 2) && !self.others.is_empty()
                            });
                            let owner = std::iter::once(&mut *local)
                                .chain(self.others.iter_mut().map(|m| &mut m.active))
                                .find(|m| m.player.runtime.network_identity == Some(packet.owner))
                                .context("missing object owner")?;
                            let world = &mut owner.player.objects;
                            let created = if let Some(seat) = movement_net {
                                world.create_equipment_particle(
                                    pvf,
                                    obj,
                                    origin,
                                    right,
                                    now,
                                    Some((packet.owner, dnf_protocol::peer::passive_network(seat))),
                                )
                            } else if let Some(seat) = network {
                                dnf_game::passive_object::ObjectDefinition::load(pvf, obj.index)
                                    .and_then(|d| {
                                        world.create_equipment_stationary(
                                            d.into(),
                                            *position,
                                            right,
                                            obj.level,
                                            now,
                                            Some((dnf_protocol::peer::passive_network(seat), None)),
                                        )
                                    })
                            } else {
                                world.create_equipment(pvf, obj, origin, *position, right, now)
                            };
                            match created {
                                Ok(id) => {
                                    moving_created |= movement_net.is_some();
                                    if let Some(seat) = warning_net {
                                        self.outgoing.push(world.register_warning(
                                            id,
                                            packet.owner,
                                            dnf_protocol::peer::passive_network(seat),
                                        )?);
                                    }
                                    if let Some(seat) = network {
                                        let identity =
                                            [dnf_protocol::peer::passive_network(seat), id as u16];
                                        self.outgoing.push(
                                            dnf_protocol::peer::StationaryObjectPacket {
                                                owner: Some(packet.owner),
                                                identity,
                                                index: obj.index.try_into()?,
                                                parameter: obj.level,
                                                position: position.map(|v| v as i16),
                                                direction: right.into(),
                                                data: [],
                                            }
                                            .message(),
                                        );
                                    }
                                }
                                Err(e) => eprintln!("EQU passive object {}: {e:#}", obj.index),
                            }
                        }
                    }
                }
                Effect::Stat(_)
                | Effect::AuraActive(_)
                | Effect::ActiveStatus(..)
                | Effect::Buff(_) => {
                    let networked = !self.others.is_empty();
                    let owner = std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                        .find(|m| m.player.runtime.network_identity == Some(packet.owner))
                        .context("missing status owner")?;
                    let kind = match effect {
                        Effect::ActiveStatus(name, _, _) => {
                            owner.effects.equipment_status_kind(name)
                        }
                        _ => None,
                    };
                    let table = &owner.player.runtime.resources.statuses.table;
                    let make_slot = |effective: i32, flags: u32| {
                        status_request(effect, kind?, table, flags, effective)
                    };
                    let controller = self.combat.battle.local_actor();
                    for m in &mut self.combat.battle.monsters {
                        if !targets.iter().any(|(id, _)| *id == m.identity()) {
                            continue;
                        }
                        let effective = timing.resolve(duration, m.human_armor());
                        if let Some(slot) = make_slot(effective, u32::from(m.identity()[0])) {
                            if let Some(p) =
                                m.equipment_status(pvf, controller, slot, source, now, mode)?
                                && networked
                            {
                                self.outgoing.push(p.message()?);
                            }
                        } else if let Effect::Stat(change) = effect {
                            m.equipment_stat(change, effective, now);
                        }
                    }
                    for t in std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                    {
                        let r = &mut t.player.runtime;
                        if !targets
                            .iter()
                            .any(|(id, _)| Some(*id) == r.network_identity)
                        {
                            continue;
                        }
                        let effective = timing.resolve(duration, true);
                        if let Some(kind) = kind {
                            if IsMyControlObject(r)
                                && let Some(slot) = status_request(
                                    effect,
                                    kind,
                                    &r.resources.statuses.table,
                                    r.queue.object_flags,
                                    effective,
                                )
                            {
                                sendSetActiveStatusPacket(r, &slot, source)?;
                            }
                        } else {
                            t.effects.apply_change(effect, effective, now);
                        }
                    }
                }
                _ => {}
            }
        }
        // PTL 的 0x15 由对象世界排队。接收端在下一条 0x2D 时替换声明，
        // 因此必须在本次激活内交付创建和首帧消息，不能等到整帧结束。
        if moving_created {
            self.collect_objects(local)?;
        }
        self.update_auras(local, pvf, now)
    }

    /// 召唤物和角色共用地图脚底排序。APC 的装扮层执行同一套 CHR、EQU 和 LAY 选择。
    pub(super) fn draw_summon(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        index: usize,
    ) -> Result<()> {
        use dnf_pvf::ui::{Control, Parameters};
        let s = &self.summons.0[index];
        if !s.visible_circle() && s.waiting.is_none() {
            return Ok(());
        }
        let position = self.world.screen_position(s.position, Layer::Normal);
        if s.circle_effect == 6 && !s.circle.is_empty() {
            return super::summoner::draw_door(s, scene, assets, position);
        }
        let draw = |scene: &mut Scene,
                    assets: &mut Assets,
                    layer: usize,
                    path: &str,
                    clock: &dnf_game::animation::CNRDAnimation|
         -> Result<()> {
            let id = scene.add_control(
                Control::new(
                    format!("summon-{index}-{layer}"),
                    position,
                    Parameters::Animation {
                        path: path.to_owned(),
                    },
                )?,
                assets,
            )?;
            if s.waiting
                .as_ref()
                .is_some_and(|body| std::ptr::eq(body, clock))
            {
                let color = s.color.and_then(|c| c.sample(s.last));
                scene.states[id.index()].animation_color = color.map(|c| c.0);
                if let Some(alpha) = s.buffs.alpha(s.last, true) {
                    scene.set_alpha(id, alpha)?;
                }
                scene.sync_game_animation(id, clock, !s.right, color.map_or(1., |c| c.1))
            } else {
                scene.sync_game_animation(id, clock, !s.right, 1.)
            }
        };
        for (i, (path, clock)) in s.circle.iter().enumerate().take(2) {
            if !IsEnd(clock) {
                draw(scene, assets, i, path, clock)?;
            }
        }
        if !s.in_battle && let Some(clock) = &s.waiting {
            // 只登记已经出现的召唤主体。进入战斗后交还怪物或 APC，法阵不重复投影。
            let first = scene.states.len();
            let body_layer = if let Some(ai) = &s.document.apc {
                let catalog = assets.equipment()?;
                let mut appearance = Vec::new();
                for &[item, _, _] in &ai.equipment {
                    let item = item.try_into()?;
                    let slot = catalog.get(item)?.slot;
                    appearance.push(dnf_protocol::Appearance {
                        slot,
                        item,
                        attribute: 0,
                        look: 0,
                        enchant: 0,
                    });
                }
                let character = Character {
                    slot: index.try_into()?,
                    name: String::new(),
                    job: ai.job,
                    growth: ai.growth,
                    level: s.level.try_into()?,
                    pvp_grade: 0,
                    appearance,
                };
                let motion = crate::appearance::AppearanceMotion::load(
                    assets,
                    &character,
                    "[waiting motion]",
                )?;
                for (i, path) in motion.layers.iter().enumerate() {
                    draw(scene, assets, i + s.circle.len(), path, clock)?;
                }
                motion.body_layer
            } else {
                draw(scene, assets, s.circle.len(), s.animation_path(), clock)?;
                0
            };
            scene.shadows.register(first..scene.states.len(), body_layer, position, s.position);
        }
        if let Some((path, clock)) = s.circle.get(2)
            && !IsEnd(clock)
        {
            draw(scene, assets, 2, path, clock)?;
        }
        for (n, layer) in s.appendages.layers().enumerate() {
            let id = scene.add_control(
                Control::new(
                    format!("summon-appendage-{index}-{n}"),
                    position,
                    Parameters::Animation {
                        path: layer.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &layer.animation, false, 1.)?;
        }
        Ok(())
    }
}
