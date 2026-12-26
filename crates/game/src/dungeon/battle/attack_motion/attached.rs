//! 7F32D0 常驻攻击资料与 7F11C0 附着。受体和来源分别由各自控制席更新。
use super::*;
use crate::character::{
    grab::{Grab, HoldShake, Suspension},
    state::CharacterState,
};

pub(super) struct Binding {
    hold: Suspension,
    shake: HoldShake,
    limit: i32,
}

impl Battle {
    /// 触手与附着怪物只提供一份角色约束，客户端统一提交状态九和解除时的状态四。
    pub fn monster_hold(&self, target: [u16; 2]) -> Option<Suspension> {
        self.monsters.iter().find_map(|m| m.script_hold(target)).or_else(|| self.lotus_hold(target)).or_else(|| {
            self.monsters
                .iter()
                .filter(|m| m.biting(target))
                .find_map(|m| m.attack_motion.attachment.as_ref().map(|b| b.hold))
        })
    }
}

impl Monster {
    /// 工厂 +268 的实际覆盖决定能力，不能对所有带待机框的怪物强行启用抓取。
    pub(in crate::dungeon::battle) fn attaches_on_contact(&self) -> bool {
        crate::passive_object::native_rtti::attached_contact(self.info.monster_index.into())
    }

    /// 7EF430 附着期间和 816AC0 雕像起身之前均拒绝 +42C。
    pub(in crate::dungeon::battle) fn blocks_status_install(&self) -> bool {
        self.data.statue.is_some() && self.soldier_sleeping()
            || self.attaches_on_contact() && self.attack_motion.bite.is_some()
    }

    /// 7F0F90 取原位置和本级次数。附着者随角色移动，不能反向拖动角色到出生点。
    fn bind_character(&mut self, target: &PlayerCharacter, map: &CNRDMap) {
        let actor = &target.runtime;
        let binding = self.attack_motion.attachment.get_or_insert_with(|| {
            Box::new(Binding {
                hold: Suspension {
                    origin: actor.position(),
                    position: actor.position(),
                    facing: actor.resources.facing,
                    impulse: [200, 200],
                    shakeable: true,
                    attached_at: None,
                },
                shake: HoldShake::new(actor),
                limit: self.data.attack_motion.bites,
            })
        });
        binding.hold.position = actor.position();
        binding.hold.facing = actor.resources.facing;
        binding.shake.advance(
            actor,
            &self.animation,
            map,
            &mut binding.hold,
            &mut binding.limit,
        );
        // 7EFB60 将 +302C 清零，7EF629 的首项为 (0,-20)。
        let [x, y, z] = binding.hold.position;
        binding.hold.attached_at = Some([x,y+1,z+20]);
        self.position = [x as f32, (y + 1) as f32, (z + 20) as f32];
    }

    /// 常驻攻击与普通攻击共用当前动画框、STUCK、13 和角色受击结算。+268 在目标回调前检查抓取门。
    pub(in crate::dungeon::battle) fn contact_body(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
    ) -> Result<()> {
        let hold = self.hold_slot();
        if !party.controller
            || !self.hostile
            || self.consumed
            || (hold.is_none() && !matches!(self.state, State::Waiting | State::Moving))
        {
            return Ok(());
        }
        let Some(frame) = self.animation.current_frame() else {
            return Ok(());
        };
        if frame.attack_boxes.is_empty() {
            return Ok(());
        }
        let slot = hold.or_else(|| self.data.attack_slot(0))
            .context("missing body contact slot")?;
        let Some(attack) = self.data.skills[slot].attack.as_ref() else {
            return Ok(());
        };
        let mut hit = None;
        for victim in std::iter::once(&*player).chain(party.others.iter().copied()) {
            let r = &victim.runtime;
            let Some(id @ [0x111, _]) = r.network_identity else {
                continue;
            };
            if !r.can_receive_checked_hit()
                || !self.enemy_of_character(victim, r.pvp_group.unwrap_or(0))
            {
                continue;
            }
            let Some(body) = r.resources.motions.current_frame() else {
                continue;
            };
            let Some(bounds) = intersect_animation_boxes(
                &frame.attack_boxes,
                self.position(),
                self.right,
                &body.damage_boxes,
                r.position(),
                r.resources.facing == MovementDirection::Right,
            ) else {
                continue;
            };
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: self.position()[0],
                target_x: r.position()[0],
                attacker_facing: facing(self.right),
                attacker_horizontal_motion: 0,
            }
            .direction();
            let back = HitDirectionContext::back_attack(attack, direction, r.resources.facing);
            let chance = StuckAttackValues::from(attack).chance(
                1,
                r.damage.last_hit.recent_other(now, self.identity()),
                back,
                self.attack_stuck_penalty(),
                r.stuck_defense(back)?,
                None,
            );
            hit = Some((
                id,
                bounds,
                chance,
                r.position()[2] <= 0 && r.action.state != CharacterState::Down && Grab::eligible(r),
            ));
            break;
        }
        let Some((id, bounds, chance, mut eligible)) = hit else {
            return Ok(());
        };
        let local = Some(id) == player.runtime.network_identity;
        if eligible && local {
            eligible = Grab::can_grab(player, self.identity()[1].into())?;
        }
        let stuck = StuckAttackValues::roll(chance, || player.runtime.damage.random_value());
        let packet = hit::contact_packet(player, self.identity(), id, bounds, stuck);
        self.champion_actor_hit(player,&mut [],party.others,party.summons,id)?;
        if local {
            self.apply_body_hit(&packet, player, party.equipment_hits, rules, effects)?;
        }
        if !party.others.is_empty() {
            party.hits.push(packet);
        }
        self.consumed = true;
        // 50839E 与 7B0DE0 在同一份 13 之后检查抓取条件，观察端只结算本席受击。
        if hold.is_some(){
            if !stuck && let Some(victim)=std::iter::once(&*player).chain(party.others.iter().copied())
                .find(|v|v.runtime.network_identity==Some(id)){
                self.hold_contact(victim, eligible, now)?;
            }
            return Ok(());
        }
        // 94464D 仍会对 STUCK 调用 +268，7F11C0 自身没有 STUCK 条件。
        if eligible {
            self.switch(State::Attack(slot), now)?;
            self.start_bite(id, now)?;
            if local {
                self.bind_character(player, map);
            } else if let Some(v) = party
                .others
                .iter()
                .find(|v| v.runtime.network_identity == Some(id))
            {
                self.bind_character(v, map);
            }
        }
        Ok(())
    }

    /// 7F03E0 在受体状态九且主体结束时计次。18 的下一次更新走原频道死亡或召唤物移除。
    pub(in crate::dungeon::battle) fn advance_attachment(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
    ) -> Result<()> {
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        if self.attack_motion.releasing {
            if party.controller {
                self.fly(map, dt)?;
                self.die()?;
                if self.is_map_monster() {
                    self.killer = Some(u16::MAX);
                }
            }
            return Ok(());
        }
        let Some((id, count)) = self.attack_motion.bite else {
            return self.contact_body(player, party, map, now, rules, effects);
        };
        let target = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .find(|v| v.runtime.network_identity == Some(id) && !v.runtime.hp.dead);
        let Some(target) = target else {
            if party.controller {
                self.release_bite(now)?;
            }
            return Ok(());
        };
        self.bind_character(target, map);
        if target.runtime.action.state == CharacterState::Down && self.animation.finished {
            let limit = self.attack_motion.attachment.as_ref().unwrap().limit;
            if count + 1 >= limit {
                if party.controller {
                    self.release_bite(now)?;
                }
            } else {
                self.attack_motion.bite = Some((id, count + 1));
                self.set_extra(1, now, &mut vec![])?;
            }
        }
        Ok(())
    }
}
