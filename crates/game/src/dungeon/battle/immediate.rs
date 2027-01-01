//! 4C0150 的 ATK 异常及 6BE920 指定目标的即时攻击。复用 13 的六次回调和 14 的控制端结算。
use crate::global::attack::GetCurrentAttackeDamageAct;
use super::*;
use crate::character::{
    active_status::{ActiveStatus, ActiveStatusSource, StatusAttack},
    runtime::CharacterRuntime,
};
use dnf_protocol::peer::{StatusObjectPacket, passive_network};

impl Monster {
    /// 0E 的怪物来源也使用当前实例的等级和智力。
    pub fn status_source(&self) -> ActiveStatusSource {
        let stats = self.attack_values();
        ActiveStatusSource {
            control: Default::default(),
            identity: Some(self.identity()),
            parent: None,
            user: false,
            level: stats.level.into(),
            intelligence: stats.intelligence as i32,
        }
    }
    /// 4C0150 按三槽顺序请求。独立对象和发射角色保留各自身份。
    pub(super) fn attack_statuses(
        &mut self,
        r: &mut CharacterRuntime,
        attack: &AttackInfo,
        attacker: [u16; 2],
        monster_source: Option<ActiveStatusSource>,
        now: i32,
    ) -> Result<()> {
        let thaw = self
            .statuses
            .as_ref()
            .is_some_and(|s| s.has(ActiveStatus::Freeze))
            && attack
                .elemental_properties
                .contains(&dnf_pvf::attack::elemental_property("[fire element]"));
        let wake = self
            .statuses
            .as_ref()
            .is_some_and(|s| s.wakes_on_attack(self.damage_phase(), GetCurrentAttackeDamageAct(attack)));
        if !thaw
            && !wake
            && !attack
                .active_status
                .iter()
                .any(|s| !s.is_empty() && s.level > 0)
        {
            return Ok(());
        }
        self.install_hit_statuses(r, &attack.active_status, attacker, monster_source, now,
            Some(attack.human_active_status_rate), wake, thaw)
    }

    /// 4C2328 → 526D53 在攻击槽和受击请求之后检查旧睡眠。新装的槽还没有计时。
    pub(super) fn sleep_after_hit(&mut self, was_down: bool, now: i32) -> Result<()> {
        let target = self.identity();
        let Some(states) = &mut self.statuses else { return Ok(()) };
        let slot = states.get(ActiveStatus::Sleep);
        if slot.elapsed(None) <= 200 {
            return Ok(());
        }
        let Some(source) = slot.instances.first().map(|v| v.source) else { return Ok(()) };
        if states.request_monster_status(target, ActiveStatus::Sleep, &Default::default(), source, now)?
            && was_down
        {
            self.end_sleep(now)?;
        }
        Ok(())
    }

    /// 4C0150 的 ATK 槽和 ACT 明确发给命中对象的请求共用抗性、等级校正和 0E。
    /// 后者没有第二次攻击，不再唤醒、解冻或套用 ATK 的人型倍率。
    pub(super) fn install_hit_statuses(
        &mut self,
        r: &mut CharacterRuntime,
        slots: &[crate::attack::AttackActiveStatus],
        attacker: [u16; 2],
        monster_source: Option<ActiveStatusSource>,
        now: i32,
        human_rate: Option<f32>,
        wake: bool,
        thaw: bool,
    ) -> Result<()> {
        let source = if let Some(mob) = monster_source {
            mob
        } else {
            let mut source = ActiveStatusSource::character(r)?;
            if source.identity != Some(attacker) {
                source.parent = source.identity;
                source.identity = Some(attacker);
            }
            source
        };
        let target = self.identity();
        let intelligence = self.attack_values().intelligence as i32;
        let human = human_rate.filter(|_| r.resources.statuses.uses_human_rate() && self.human_armor());
        let mut resistances = self.data.resistances;
        if self.has_attribute_changes() {
            for slot in slots {
                if let Ok(kind) = ActiveStatus::from_id(slot.status) {
                    resistances[kind as usize] = self.resistance(kind);
                }
            }
        }
        let can_sleep = self.data.down.is_some();
        let target_level = self.info.monster_level;
        let states = self.monster_statuses(&r.resources.statuses);
        let mut install =
            |kind: ActiveStatus, slot: &crate::attack::AttackActiveStatus| -> Result<()> {
                if kind != ActiveStatus::Sleep || can_sleep || slot.level <= 0 {
                    states.request_monster_status(target, kind, slot, source, now)?;
                }
                Ok(())
            };
        let table = &r.resources.statuses.table;
        if thaw {
            install(ActiveStatus::Freeze, &Default::default())?;
        }
        if wake {
            install(ActiveStatus::Sleep, &Default::default())?;
        }
        for slot in slots {
            if slot.is_empty() || slot.level <= 0 {
                continue;
            }
            let kind = ActiveStatus::from_id(slot.status)?;
            // 4C02C6..4C0372 在概率判定前仅缩放本次命中的参数副本。
            let human_slot;
            let slot = if let Some(rate) = human {
                human_slot = kind.human_attack(slot, rate);
                &human_slot
            } else {
                slot
            };
            // 523F70..523F9C 与 52447F 使用同一模式分派。召唤怪物与施加者等级可能不同。
            let delta = r.resources.statuses.level_delta(slot.level, source, target_level);
            let chance = kind.probability_for(
                table,
                slot.probability,
                delta,
                intelligence,
                resistances[kind as usize],
            );
            if chance * 100. <= f64::from(r.damage.random_value() % 10000) {
                continue;
            }
            let mut adjusted = slot.clone();
            source.adjust_request(kind, &mut adjusted);
            let delta = r.resources.statuses.level_delta(adjusted.level, source, target_level);
            kind.adjust(table, delta, &mut adjusted);
            install(kind, &adjusted)?;
        }
        Ok(())
    }
    /// 远端扩散必须匹配当前控制对象仍在生效的灼伤参数与范围。
    fn permits_burn(&self, p: &StatusObjectPacket, target_team: Option<u16>) -> bool {
        self.identity() != p.target
            && self.hp > 0
            && self.statuses.as_ref().is_some_and(|s| {
                s.get(ActiveStatus::Burn).instances.iter().any(|v| {
                    v.parameters[1] == p.parameter
                        && (target_team != Some(self.team()) || v.parameters[2] == 0)
                })
            })
            && StatusAttack::in_burn_range(
                self.position(),
                [p.contact[0].into(), p.contact[1].into(), 0],
            )
    }
    /// 灼伤扩散排除自身、指定队伍与抵抗达到一百的对象。
    pub fn burn_target(&self, origin: [u16; 2], pos: [i32; 3], team: u16, filter: bool) -> bool {
        self.identity() != origin
            && self.hp > 0
            && self.active()
            && !self.acknowledged
            && (!filter || self.team() != team)
            && self.resistance(ActiveStatus::Burn) < 100
            && StatusAttack::in_burn_range(pos, self.position())
    }
    /// 6BE920 将目标和六分量写入 18 字节的即时对象附加数据。
    pub fn immediate_packet(
        &self,
        index: u16,
        parameter: i32,
        owner: Option<[u16; 2]>,
    ) -> StatusObjectPacket {
        let [x, y, z] = self.position();
        StatusObjectPacket {
            keep_damage_reaction: StatusAttack::keep_damage_reaction(index),
            index,
            parameter,
            owner,
            identity: [0; 2],
            target: self.identity(),
            position: [0; 3],
            contact: [
                x as i16,
                y as i16,
                (z + self.hit_height() / 2) as i16,
                0,
                0,
                0,
            ],
        }
    }
}
impl Battle {
    /// 6BE920 的同一对象正文也能指定敌对 MOB；属性来自已核对的骑士，不取控制角色的装备。
    pub fn native_immediate_monster(&mut self,pvf:&Archive,player:&mut PlayerCharacter,sender:u16,mut p:StatusObjectPacket,received:Option<HitPacket>,right:bool)->Result<Option<HitPacket>> {
        let Some(stats)=self.native_contact_source(sender,&p)else{return Ok(None)};
        let now=player.runtime.resources.now_ms;let local=self.local_actor();
        let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==p.target &&m.hp>0 &&!m.acknowledged)else{return Ok(None)};
        let mut o=crate::character::active_status::StatusAttack::create(pvf,&mut player.objects,&mut p,None,now)?;
        if p.owner.is_some(){o.inherit_monster(&stats);}o.motion.right=right;o.independent=true;
        let bounds=CollisionBox{origin:[p.contact[0],p.contact[1],p.contact[2]].map(f32::from),size:[p.contact[3],p.contact[4],p.contact[5]].map(f32::from)};
        let packet=if let Some(hit)=received {
            if hit.attacker!=p.identity ||hit.target!=p.target ||(hit.contact_x_bits,hit.contact_remaining)!=quantize_hit_contact(bounds){return Ok(None);}
            hit
        } else {
            let attack = o.attack.as_ref().context("missing native immediate ATK")?;
            crate::global::network::SendHitObjectPacketByAttackInfo(
                &mut player.runtime.damage, p.identity, p.target, bounds, attack,
                |info| m.stuck_chance(info, o.direction(m.position()[0]), 0,
                    p.owner.unwrap_or(p.identity), false, 0., now),
            )
        };
        let controller=m.master()==Some(local);
        Ok(m.receive_device(player,&mut o,&packet,controller,now,&self.rules,&mut self.effects)?.then_some(packet))
    }
    /// 5274A0 灼伤的第三个参数排除同队。战场按 57B31C 的八席登记取组，其余场景沿用原零组。
    pub fn burn_player_team(&self, actor: u16) -> Option<u16> {
        if self.monster_difficulty.war_room {
            self.roster.group(actor)
        } else {
            Some(0)
        }
    }

    /// 15h 和 13h 同用控制席的灼伤实例。战场玩家、召唤 APC 和怪物分别按当前身份取组。
    pub fn permits_monster_burn(&self, sender: u16, p: &StatusObjectPacket) -> bool {
        let target_team = if self.monster_difficulty.war_room {
            let team = if p.target[0] == 0x111 {
                self.roster.group(p.target[1]).or_else(|| {
                    self.apcs.iter().find(|a| a.identity() == p.target).map(|a| a.team)
                })
            } else {
                self.monsters.iter().find(|m| m.identity() == p.target).map(Monster::team)
            };
            if team.is_none() {
                return false;
            }
            team
        } else {
            (p.target[0] == 0x111).then_some(0)
        };
        self.monsters.iter().any(|m| m.master() == Some(sender) && m.permits_burn(p, target_team))
    }

    /// 5274A0 的即时对象没有父对象；按当前控制席位、灼伤实例、队伍和接触坐标核对。
    pub fn permits_apc_burn(&self, sender: u16, p: &StatusObjectPacket) -> bool {
        if p.index != StatusAttack::BURN
            || p.owner.is_some()
            || self.roster.local == sender
            || !self.roster.members.contains(&Some(sender))
        {
            return false;
        }
        let target_team = if let Some(a) = self.apcs.iter().find(|a| a.identity() == p.target) {
            if a.acknowledged
                || a.player.runtime.hp.dead
                || !a.player.runtime.hit_enabled
                || a.player
                    .runtime
                    .attributes
                    .integer("[burn resistance]")
                    .is_ok_and(|v| v >= 100)
            {
                return false;
            }
            a.team
        } else if let Some(m) = self.monsters.iter().find(|m| m.identity() == p.target) {
            m.team()
        } else if p.target[0] == 0x111 && self.roster.members.contains(&Some(p.target[1])) {
            let Some(team) = self.burn_player_team(p.target[1]) else { return false };
            team
        } else {
            return false;
        };
        self.apcs.iter().any(|a| {
            let r = &a.player.runtime;
            a.master == Some(sender)
                && !a.acknowledged
                && !r.hp.dead
                && a.identity() != p.target
                && StatusAttack::in_burn_range(
                    r.position(),
                    [p.contact[0].into(), p.contact[1].into(), 0],
                )
                && r.resources
                    .statuses
                    .get(ActiveStatus::Burn)
                    .instances
                    .iter()
                    .any(|s| {
                        s.parameters[1] == p.parameter
                            && (s.parameters[2] == 0 || a.team != target_team)
                    })
        })
    }

    /// 944ABA 先查实际投掷物及所属怪物。控制席位相同的敌人不能染成本人的颜色。
    pub fn damage_owner(&self, attacker: [u16; 2], player: &PlayerCharacter) -> bool {
        let local = player.runtime.network_identity;
        if Some(attacker) == local {
            return true;
        }
        if attacker[0] == 0x111 {
            return false;
        }
        if player
            .objects
            .instances
            .iter()
            .any(|o| o.local_identity() == attacker)
        {
            return true;
        }
        let source = self.monsters.iter().find(|m| {
            m.identity() == attacker
                || m.objects
                    .instances
                    .iter()
                    .any(|o| o.peer_id == Some(attacker))
        });
        source.is_some_and(|m| {
            self.attack_owner(m.identity())
                .is_some_and(|id| Some([0x111, id]) == local)
        })
    }
    /// 4FA3A0、6BE9D0 每次只执行一次命中。缓存模板，仅分配协议编号和本次攻击参数。
    /// 目标控制者代发状态攻击时，另传本机角色，按实际创建者判断个人连击。
    pub fn immediate_hit(
        &mut self,
        pvf: &Archive,
        player: &mut PlayerCharacter,
        p: StatusObjectPacket,
        received: Option<HitPacket>,
        viewer: Option<&PlayerCharacter>,
    ) -> Result<Option<(StatusObjectPacket, HitPacket)>> {
        self.immediate_parameters(pvf,player,p,received,viewer,None)
    }

    /// 5D9BDB 由受体席取号和确定闪避，攻击资料仍来自 +38 的法师。尾部按本次 48011 解析。
    pub fn immediate_mark(&mut self,pvf:&Archive,player:&mut PlayerCharacter,
        mark:&crate::jobs::mage::MarkContact,received:Option<HitPacket>,viewer:Option<&PlayerCharacter>)->Result<Option<HitPacket>>{
        let packet=mark.status();
        if player.runtime.network_identity!=packet.owner || received.as_ref().is_some_and(|p|!mark.matches(p)){
            return Ok(None);
        }
        Ok(self.immediate_parameters(pvf,player,packet,received,viewer,Some(mark))?.map(|(_,p)|p))
    }

    /// 统一读取原始攻击表、绑定创建者和受体，创建者已分配身份时保留其席位域。
    fn immediate_parameters(&mut self,pvf:&Archive,player:&mut PlayerCharacter,mut p:StatusObjectPacket,
        received:Option<HitPacket>,viewer:Option<&PlayerCharacter>,mark:Option<&crate::jobs::mage::MarkContact>)
        ->Result<Option<(StatusObjectPacket,HitPacket)>>{
        // 6BE8A9 → 4AA6D0。异常由目标控制端发送，归属仍沿创建者查询，不能取发送席。
        let local = viewer.unwrap_or(player);
        let now = local.runtime.resources.now_ms;
        let own = local.runtime.network_identity == Some([0x111, self.roster.local])
            && p.owner.is_some_and(|id| self.damage_owner(id, local));
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.target && m.active() && !m.acknowledged)
        else {
            return Ok(None);
        };
        // 只有已触发的装备追加段可以在主击致死后继续显示。其它即时攻击仍须命中活体。
        if m.hp <= 0 && p.index != StatusAttack::ABSOLUTE {
            return Ok(None);
        }
        ensure!(
            (StatusAttack::THORN.contains(&p.index)
                || (p.owner == player.runtime.network_identity && p.keep_damage_reaction
                    && crate::character::equipment_effects::attack::native::permits_element(
                        player.runtime.resources.worn_ids[9],p.index,p.parameter))
                || matches!(
                    p.index,
                    StatusAttack::ABSOLUTE
                        | StatusAttack::REVENGE
                        | StatusAttack::LIGHTNING
                        | StatusAttack::STONE
                        | StatusAttack::BURN
                ))
                && p.parameter >= 0,
            "invalid immediate attack"
        );
        if let std::collections::btree_map::Entry::Vacant(e) = self.immediate_attacks.entry(p.index)
        {
            let def = crate::passive_object::ObjectDefinition::load(pvf, p.index.into())?;
            e.insert(def.attack.context("missing immediate ATK")?);
        }
        let mut attack = self.immediate_attacks[&p.index].clone();
        StatusAttack::configure_attack(&p, &mut attack);
        if let Some(mark)=mark {mark.configure(&mut attack);}
        if received.is_none() && mark.is_none() {
            let seat = self
                .roster
                .members
                .iter()
                .position(|id| *id == Some(self.roster.local))
                .context("missing attack seat")?;
            p.identity = [passive_network(seat as u8), player.objects.allocate_id()?];
        }
        // 6C1FD0 以附加所在的活动对象发动反击。编号仍由控制席统一分配。
        let player = if p.index == StatusAttack::REVENGE && p.owner != player.runtime.network_identity {
            let Some(apc) = self.apcs.iter_mut().find(|a| {
                Some(a.identity()) == p.owner && !a.acknowledged && !a.unsummoning()
                    && a.master.is_some_and(|id| player.runtime.network_identity == Some([0x111, id]))
            }) else { return Ok(None) };
            &mut apc.player
        } else { player };
        let [x, y, z, w, d, h] = p.contact.map(f32::from);
        let bounds = CollisionBox {
            origin: [x, y, z],
            size: [w, d, h],
        };
        let direction = HitDirectionContext {
            hit_direction: attack.hit_direction,
            attacker_flags: 0,
            attacker_x: p.position[0].into(),
            target_x: m.position()[0],
            attacker_facing: facing(true),
            attacker_horizontal_motion: 0,
        }.direction();
        let packet = if let Some(packet) = received {
            if packet.attacker != p.identity
                || packet.target != p.target
                || (packet.contact_x_bits, packet.contact_remaining) != quantize_hit_contact(bounds)
            {
                return Ok(None);
            }
            packet
        } else if m.hp == 0 {
            // 已经命中的致死攻击没有第二次闪避判定，仍用 13 的种子计算完整显示值。
            crate::global::network::SendHitObjectPacketWithNoStuck(
                player, p.identity, p.target, bounds,
            )
        } else {
            // 6BEA9D..6BEAA7 的两个开关均为一。远端已经在 13 中给出抽取结果。
            let r = &mut player.runtime;
            let modifier = if p.owner.is_some() && p.owner == r.network_identity {
                r.attributes.stuck_on_attack
            } else {
                0.
            };
            crate::global::network::SendHitObjectPacketByAttackInfo(
                &mut r.damage, p.identity, p.target, bounds, &attack,
                |info| m.stuck_chance(info, direction, 0, p.owner.unwrap_or(p.identity),
                    false, modifier, r.resources.now_ms),
            )
        };
        let scoring = own.then(|| m.scoring_hit(&attack, direction));
        let accepted = m.receive_immediate(
            player,
            &p,
            &attack,
            &packet,
            m.master() == Some(self.roster.local),
            &self.rules,
            &mut self.effects,
        )?;
        if accepted && let Some(scoring) = scoring {
            let start=self.score.pending.len();
            self.score.attack(self.roster.local, now, scoring, packet.stuck);
            if player.mage_chasers_enabled(){
                player.chaser_score(self.score.combo_counts()[0],&self.score.pending[start..])?;
            }
        }
        Ok(accepted.then_some((p, packet)))
    }
}
