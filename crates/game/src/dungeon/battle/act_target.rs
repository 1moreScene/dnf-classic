//! AE4013、AE40E6。拘束关系随 ACT 销毁，坐标只在声明帧有效。
use super::*;
use crate::action::{Candidate, Command, Identity, Key, PositionBinding};

#[derive(Default)]
pub(super) struct Targets {
    holds: BTreeMap<Identity, Target>,
    hits: Vec<(Identity, usize, CollisionBox)>,
    pub(super) packets: Vec<dnf_protocol::peer::BehaviorPacket>,
}
#[derive(Default)]
struct Target {
    overturn: bool,
    binding: Option<(i32, PositionBinding, Candidate)>,
    down: Option<[i32; 5]>,
}
/// 角色侧和物件的 HOLD 合并后只进行一次优先级判定。
#[derive(Default)]
pub struct ActControl {
    pub held: bool,
    pub ground_x: Option<(i32, bool)>,
    pub position: Option<[i32; 3]>,
    pub down: Option<[i32; 5]>,
    pub overturn: bool,
}
impl Targets {
    /// AEF97B 新一批位置覆盖上一批，不解除 HOLD。
    pub(super) fn clear_force(&mut self) {
        for t in self.holds.values_mut() {
            t.binding = None;
        }
    }
    /// AF19D0 只改变已抓取目标的姿态，强制位置和抛出各自读取 ACT 参数。
    pub(super) fn command(
        &mut self,
        me: Candidate,
        target: Candidate,
        cmd: Command,
        frame: i32,
        random: &mut crate::random::SeededRandom,
    ) {
        let Key::Character(id) = target.key else {
            return;
        };
        if !target.alive {
            return;
        }
        if matches!(cmd, Command::Hold) {
            self.holds.entry(id).or_default();
            return;
        }
        let Some(t) = self.holds.get_mut(&id) else {
            return;
        };
        match cmd {
            Command::Force(spec) => {
                t.binding = Some((frame, spec.bind(target.key, random), target))
            }
            Command::Overturn => t.overturn = true,
            Command::Down {
                direction,
                phase,
                kind,
                values,
            } => {
                let [x, z] = values.map(|n| n.draw(random));
                t.down = Some([direction, phase, kind, x, z]);
            }
            Command::AppendHit(offset) => {
                let mut delta = offset.map(|n| n.draw(random));
                if !me.right {
                    delta[0] = delta[0].wrapping_neg();
                }
                let origin = std::array::from_fn(|i| me.position[i].wrapping_add(delta[i]) as f32);
                self.hits.push((
                    id,
                    frame as usize,
                    CollisionBox {
                        origin,
                        size: [0.; 3],
                    },
                ));
            }
            _ => {}
        }
    }
}
impl Monster {
    /// 长帧越过判交帧时，ON ATTACKSUCCESS 读取相交帧而非下一次动画采样值。
    pub(super) fn contact_frame(&mut self, f: usize) {
        if let Some(hit) = self
            .act_movement
            .as_mut()
            .and_then(|e| e.successes.last_mut())
        {
            hit.1 = Some(f);
        }
    }
    /// APPEND HIT 调用当前帧 ATK，不重复检测原攻击框，不受该招普攻已消费的限制。
    pub(super) fn append_act_hits(
        &mut self,
        player: &mut PlayerCharacter,
        apcs: &mut [Apc],
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let Some(exec) = &mut self.act_movement else {
            return Ok(());
        };
        for (id, f, bounds) in std::mem::take(&mut exec.targets.hits) {
            if party.controller {self.champion_actor_hit(player,apcs,party.others,party.summons,id)?;}
            let Some(target) = std::iter::once(&mut *player)
                .chain(
                    apcs.iter_mut()
                        .filter(|a| !a.acknowledged)
                        .map(|a| &mut a.player),
                )
                .find(|a| {
                    a.runtime.controlling
                        && a.runtime.network_identity == Some(id)
                        && !a.runtime.hp.dead
                })
            else {
                continue;
            };
            let Some(attack) = self.attack_skill(&self.data.skills,i).active_attack(self.attack_body(),self.act_movement.as_deref(), f) else {
                continue;
            };
            let enchant = self.enchanted_attack(attack);
            let attack = enchant.as_ref().unwrap_or(attack);
            let facing = facing(self.right);
            let direction = HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: self.position()[0],
                target_x: target.runtime.position()[0],
                attacker_facing: facing,
                attacker_horizontal_motion: 0,
            }
            .direction();
            let (_, pause) = Self::strike(
                (&self.data, MONSTER, self.attack_stuck_penalty()),
                &self.attack_values(),
                self.identity(),
                self.position(),
                party.equipment_hits,
                target,
                rules,
                attack,
                1,
                Contact {
                    bounds,
                    direction,
                    facing,
                    custom: None,
                },
                effects,
            )?;
            if let Some(ms) = pause {
                self.pause_object(ms, now)?;
            }
        }
        Ok(())
    }
    /// 仅在提交给对应角色时消费一次 DOWN。打断、死亡或换动作后公共状态机解除剩余拘束。
    pub(super) fn take_act_control(&mut self, id: Identity) -> Option<ActControl> {
        if let Some(control) = self.take_throw_control(id) {
            return Some(control);
        }
        if self.act_movement.as_ref()?.targets.holds.is_empty() {
            return None;
        }
        let me = self.object_candidate()?;
        let exec = &mut self.act_movement.as_mut()?.targets;
        let target = exec.holds.get(&id)?;
        let mut result = ActControl {
            held: target.down.is_none(),
            down: target.down,
            overturn: target.overturn,
            ..Default::default()
        };
        if let Some((frame, binding, destination)) = &target.binding
            && self.animation.frame == Some(*frame as usize)
        {
            result.position = Some(
                binding.position(
                    me,
                    *destination,
                    self.animation.frame_elapsed_ms(),
                    self.animation
                        .frame_end_ms
                        .wrapping_sub(self.animation.frame_start_ms),
                ),
            );
        }
        if result.down.is_some() {
            exec.holds.remove(&id);
        }
        Some(result)
    }
}
impl Battle {
    /// 多个怪物遵循房间实例顺序，场上无拘束时不干预其他来源。
    pub fn monster_control(&mut self, id: Identity) -> ActControl {
        self.monsters
            .iter_mut()
            .find_map(|m| m.take_act_control(id))
            .unwrap_or_default()
    }
}
