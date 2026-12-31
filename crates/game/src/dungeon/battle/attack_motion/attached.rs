//! 7F32D0 常驻攻击资料与 7F11C0 附着。受体和来源分别由各自控制席更新。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::attack::IsGrabable;
use crate::global::object::{GetDirection, GetState, GetXPos, GetZPos, getJob};
use super::*;
mod rebirth;
use crate::character::{
    grab::{Grab, HoldShake, Suspension},
    state::CharacterState,
};

pub(super) struct Binding {
    pub(super) hold: Suspension,
    pub(super) shake: HoldShake,
    pub(super) limit: i32,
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

    /// 7F03E0 在状态 18 的下一轮更新调用 +67C。此时 +42C 已能登记异常。
    pub(in crate::dungeon::battle) fn releasing_attachment(&self) -> bool {
        self.attack_motion.releasing && self.attaches_on_contact()
    }

    /// 7EF430 附着期间和 816AC0 雕像起身之前均拒绝 +42C。
    pub(in crate::dungeon::battle) fn blocks_status_install(&self) -> bool {
        self.cold_protected() || self.lotus.is_some() // CNLotus 的 +42C → 81EA30 直接返回。
            || self.data.statue.is_some() && self.soldier_sleeping()
            || self.info.monster_index == 501 && (self.rooted() || self.bite_target().is_some())
            || (self.attaches_on_contact() || self.direct_bite_actor() || native_rtti::devourer(self.info.monster_index))
                && self.attack_motion.bite.is_some()
    }

    /// 8380E0、85C090、853E50、85ECA0、82EDFC 都使用双标识、状态九和 4FAF50 指定命中。
    pub(in crate::dungeon::battle) fn direct_bite_actor(&self) -> bool {
        (self.starfish_actor() && !native_rtti::devourer(self.info.monster_index)) || self.jungle_lugaru()
            || native_rtti::zombie(self.info.monster_index)
    }

    /// 82D440 按职业校正章鱼位置，85C12A 按猫妖朝向校正。838480 以原点对齐僵尸。
    pub(super) fn bind_pounce(&mut self, target: &PlayerCharacter, map: &CNRDMap) {
        let actor = &target.runtime;
        let cat = self.jungle_lugaru();
        let zombie = native_rtti::zombie(self.info.monster_index);
        if self.attack_motion.attachment.is_none() {
            if cat {
                let mut clock=actor.damage.clock;
                let roll=crate::random::next_time_random(None,&mut actor.damage.random.borrow_mut(),&mut clock);
                self.request_speech(24,Some((roll%2) as usize),false);
            }
            let origin = actor.position();
            self.position = self.bite_position(origin, getJob(&target.skill_environment));
            self.attack_motion.attachment = Some(Box::new(Binding {
                hold: Suspension {
                    origin,
                    position: origin,
                    facing: if cat || zombie {
                        GetDirection(&actor.resources)
                    } else {
                        facing(!self.right)
                    },
                    impulse: Some([200, 200]),
                    shakeable: true,
                    protect_target: zombie,
                    attached_at: Some(self.position()),
                },
                shake: HoldShake::new(actor),
                limit: self.initial_bite_count(),
            }));
        }
        let binding = self.attack_motion.attachment.as_mut().unwrap();
        // 837C40、85B5F5、853405 按当前咬击动作时长累计挣脱。章鱼每次输入均缩短一次。
        let delta = if cat || zombie {
            binding.shake.advance(actor, &self.animation, map, &mut binding.hold, &mut binding.limit)
        } else {
            binding
                .shake
                .advance_group(actor, map, &mut binding.hold, &mut binding.limit, 1)
        };
        self.position[0] += delta as f32;
        if !cat && !zombie {binding.hold.position[1] = crate::physics::round_coordinate(self.position[1]) - 1;}
        binding.hold.attached_at = Some(self.position.map(crate::physics::round_coordinate));
    }

    /// 82FF50 取槽零、85C600 取槽三。17 和 18 的主体不再重扫周围角色。
    pub(in crate::dungeon::battle) fn pounce_contact(&self) -> bool {
        self.direct_bite_actor()
            && self.attack_motion.bite.is_none()
            && !self.attack_motion.releasing
            && matches!(self.state,State::Attack(i) if bite_slot(self.info.monster_index,self.data.skills[i].index))
    }

    /// 82F206 以指定受体为唯一目标，末帧由攻击者计算 STUCK、量化碰撞框并发送 13。
    /// 82F79B 等待角色控制端进入状态九，缺失受体的观察席不自行结束抓取。
    pub(super) fn direct_bite(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
        target: [u16; 2],
        count: i32,
    ) -> Result<bool> {
        let Some(actor) = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .find(|v| v.runtime.network_identity == Some(target))
        else {
            return Ok(true);
        };
        if self.attack_motion.attachment.is_none() && GetZPos(&actor.runtime) > 0 {
            if party.controller {
                self.release_bite(now)?;
            }
            return Ok(true);
        }
        self.bind_pounce(actor, map);
        if GetState(&actor.runtime.action) != CharacterState::Down {
            return Ok(true);
        }
        if !IsEnd(&self.animation) || (!party.controller && count >= self.bite_count()) {
            return Ok(false);
        }
        if self.jungle_lugaru() {
            if count==0 {self.native.sound_groups.push((0x21,Some("FOX_BITE_LOOP")));}
        } else if self.starfish_actor() {
            self.native.sounds.push("ZGM_ATTACH");
        }
        if !party.controller {
            return Ok(false);
        }
        let origin = if self.jungle_lugaru() {
            let [x,y,z]=self.position();
            [(x+if self.right{15}else{-15}) as f32,y as f32,(z+45) as f32]
        } else if native_rtti::zombie(self.info.monster_index) {
            // 8381BE 用受体高度的一半定位，挣脱导致的 X 位移沿用抓取者当前坐标。
            let [x, y, z] = self.position();
            [
                (x + if self.right { 40 } else { -40 }) as f32,
                y as f32,
                (z + actor.runtime.height / 2) as f32,
            ]
        } else {
            self.bite_position(actor.runtime.position(), getJob(&actor.skill_environment))
        };
        if count == 0 {
            self.king_first_bite(|| player.runtime.damage.random_value());
        }
        self.bound_target_hit(player, party, rules, effects, now, target, count, origin)?;
        // 8381F0…838207 在本轮 4FAF50 返回后立即读受体 HP。致死一击不再播放续咬声。
        if self.zombie.is_some() && player.runtime.network_identity == Some(target) && player.runtime.hp.value <= 0 {
            self.release_bite(now)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// 4FAF50 为已登记的受体生成唯一 13，沿用当前附加 ATK 与角色侧结算。
    pub(in crate::dungeon::battle) fn bound_target_hit(&mut self,player:&mut PlayerCharacter,party:&mut PartyFrame<'_>,
        rules:&DamageRules,effects:&mut Vec<HitEffect>,now:i32,target:[u16;2],count:i32,origin:[f32;3])->Result<()> {
        let Some(actor)=std::iter::once(&*player).chain(party.others.iter().copied())
            .find(|v|v.runtime.network_identity==Some(target)) else {return Ok(())};
        let attack = if let Some(atk)=self.huntress_contact(target) {atk} else {
            let State::Attack(i)=self.state else {return Ok(())};
            self.contact_attack(i).context("missing bite ATK")?
        };
        let r = &actor.runtime;
        let direction = HitDirectionContext {
            hit_direction: attack.hit_direction,
            attacker_flags: MONSTER,
            attacker_x: self.position()[0],
            target_x: GetXPos(r),
            attacker_facing: facing(self.right),
            attacker_horizontal_motion: 0,
        }
        .direction();
        let back = HitDirectionContext::back_attack(attack, direction, GetDirection(&r.resources));
        let chance = StuckAttackValues::from(attack).chance(
            count + 1,
            r.damage.last_hit.recent_other(now, self.identity()),
            back,
            self.attack_stuck_penalty(),
            r.stuck_defense(back)?,
            None,
        );
        let bounds = CollisionBox {
            origin,
            size: [0.; 3],
        };
        let stuck = StuckAttackValues::roll(chance, || player.runtime.damage.random_value());
        let packet = crate::global::network::SendHitObjectPacket(
            player,
            self.identity(),
            target,
            bounds,
            stuck,
        );
        self.champion_actor_hit(player, &mut [], party.others, party.summons, target)?;
        if self.huntress.is_some(){self.native.sounds.push("WRAITH_KISS");}
        if self.starfish_actor() {self.native.sounds.push("ZGM_ATTACK");}
        if player.runtime.network_identity == Some(target) {
            self.apply_body_hit(&packet, player, party.equipment_hits, rules, effects)?;
            self.record_bite_hit(&packet);
            self.king_bite_status(player)?;
        }
        if !party.others.is_empty() {
            party.hits.push(packet);
        }
        Ok(())
    }

    /// 13 与 05 来自同一控制者，接收席无需按自身动画速度重掷或补击。
    pub(in crate::dungeon::battle) fn accepts_bite_hit(
        &self,
        p: &dnf_protocol::peer::HitPacket,
    ) -> bool {
        if self.huntress.is_some() {
            return self.huntress_contact(p.target).is_some() && p.contact_remaining[2..]==[0;3];
        }
        let limit = if self.tiger_bound() {
            self.tiger_limit()
        } else if self.tree.is_some() || self.bantu_bound() {
            self.attack_motion.tree_limit
        } else {
            self.initial_bite_count()
        };
        (self.direct_bite_actor() || self.tree.is_some() || self.tiger_bound() || self.bantu_bound())
            && self.biting(p.target)
            && p.contact_remaining[2..] == [0; 3]
            && self.attack_motion.bite_hits < limit
            && self.attack_motion.last_bite_hit.as_deref() != Some(p)
    }

    /// 最后一击按 82F506 的计数处理失明，STUCK 也计入动画轮次。
    pub(in crate::dungeon::battle) fn record_bite_hit(
        &mut self,
        p: &dnf_protocol::peer::HitPacket,
    ) {
        self.attack_motion.bite_hits += 1;
        if let Some(last) = self.attack_motion.last_bite_hit.as_deref_mut() {
            last.clone_from(p);
        } else {
            self.attack_motion.last_bite_hit = Some(Box::new(p.clone()));
        }
        if self.starfish_actor() && self.starfish_slot(0) && self.attack_motion.bite_hits >= self.data.attack_motion.bites {
            self.starfish_completed();
        }
    }

    /// 7F0F90 取原位置和本级次数。附着者随角色移动，不能反向拖动角色到出生点。
    fn bind_character(&mut self, target: &PlayerCharacter, map: &CNRDMap) {
        let actor = &target.runtime;
        let binding = self.attack_motion.attachment.get_or_insert_with(|| {
            Box::new(Binding {
                hold: Suspension {
                    origin: actor.position(),
                    position: actor.position(),
                    facing: GetDirection(&actor.resources),
                    impulse: Some([200, 200]),
                    shakeable: true,
                    protect_target: false,
                    attached_at: None,
                },
                shake: HoldShake::new(actor),
                limit: self.data.attack_motion.bites,
            })
        });
        binding.hold.position = actor.position();
        binding.hold.facing = GetDirection(&actor.resources);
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
        let Some(frame) = GetAnimationFrameIndex(&self.animation) else {
            return Ok(());
        };
        self.contact_body_frame(player, party, map, now, rules, effects, frame)
    }

    /// 沿公共 13 发送角色接触。飞扑检查本轮进入过的帧，避免长帧跳过攻击框。
    pub(in crate::dungeon::battle) fn contact_body_frame(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        frame: usize,
    ) -> Result<()> {
        let tree = self.tree_grab_slot();
        let tiger = self.ice_tiger_slot();
        let hold = self.hold_slot().or(tree).or(tiger);
        let pounce = self.pounce_contact();
        if !party.controller
            || !self.hostile
            || self.consumed
            || (hold.is_none() && !pounce && !matches!(self.state, State::Waiting | State::Moving))
        {
            return Ok(());
        }
        let Some(frame) = self.animation.clip.frames.get(frame) else {
            return Ok(());
        };
        if frame.attack_boxes.is_empty() {
            return Ok(());
        }
        let slot = hold
            .or_else(|| if let State::Attack(i)=self.state && pounce {Some(i)} else {None})
            .or_else(|| self.data.attack_slot(0))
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
                || !self.enemy_of_character(victim, r.combat_team())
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
                GetDirection(&r.resources) == MovementDirection::Right,
            ) else {
                continue;
            };
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: self.position()[0],
                target_x: GetXPos(r),
                attacker_facing: facing(self.right),
                attacker_horizontal_motion: 0,
            }
            .direction();
            let back =
                HitDirectionContext::back_attack(attack, direction, GetDirection(&r.resources));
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
                tiger.is_some() || GetZPos(r) <= if tree.is_some() { 50 } else { 0 },
                GetState(&r.action) != CharacterState::Down && Grab::eligible(r),
            ));
            break;
        }
        let Some((id, bounds, chance, in_range, mut eligible)) = hit else {
            return Ok(());
        };
        let local = Some(id) == player.runtime.network_identity;
        eligible &= in_range;
        if eligible && local {
            eligible = IsGrabable(player, self.identity()[1].into())?;
        }
        let stuck = StuckAttackValues::roll(chance, || player.runtime.damage.random_value());
        let packet =
            crate::global::network::SendHitObjectPacket(player, self.identity(), id, bounds, stuck);
        self.champion_actor_hit(player, &mut [], party.others, party.summons, id)?;
        if local {
            self.apply_body_hit(&packet, player, party.equipment_hits, rules, effects)?;
        }
        if !party.others.is_empty() {
            party.hits.push(packet);
        }
        self.consumed = true;
        if tree.is_some() {
            if !stuck && eligible && let Some(actor)=std::iter::once(&*player)
                .chain(party.others.iter().copied()).find(|v|v.runtime.network_identity==Some(id)) {
                self.start_tree_grab(id,now)?;
                self.bind_tree(actor,map);
            }
            return Ok(());
        }
        // 86C750 入 17 前排除 STUCK 和状态九，离地受体由 17 自己转入 18。
        if tiger.is_some() {
            if !stuck && eligible && let Some(actor) = std::iter::once(&*player)
                .chain(party.others.iter().copied()).find(|v|v.runtime.network_identity==Some(id)) {
                self.receive_tiger_contact(actor, now)?;
            }
            return Ok(());
        }
        if pounce {
            if !stuck
                && eligible
                && let Some(victim) = std::iter::once(&*player)
                    .chain(party.others.iter().copied())
                    .find(|v| v.runtime.network_identity == Some(id))
            {
                self.start_bite(id, now)?;
                self.bind_pounce(victim, map);
            }
            return Ok(());
        }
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
        if GetState(&target.runtime.action) == CharacterState::Down && IsEnd(&self.animation) {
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
