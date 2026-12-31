//! AF0435、AF3420、5BBFD0。风力附着在目标身上，动作换段不重置其独立时钟。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::motion::IsMovablePosCollisionObject;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::action::{Identity, Subject};
use dnf_protocol::peer::BehaviorPacket;

struct Wind {
    source: Identity,
    speed: [f32; 2],
    start: i32,
    duration: i32,
    blizzard:Option<i32>,
    last: i32,
}

#[derive(Default)]
pub(super) struct Winds(BTreeMap<Identity, Wind>);

impl Winds {
    /// 8683C0 以本次攻击和目标去重。6358F0 → 5BBF00 与 5BBFD0 同样以三十毫秒计算一次位移。
    pub(super) fn push_actor(&mut self,source:Identity,cast:i32,target:Identity,speed:[f32;2],now:i32)->bool {
        if self.0.get(&target).is_some_and(|w|w.source==source && w.blizzard==Some(cast)) {return false;}
        self.0.insert(target,Wind{source,speed,start:now,last:now,duration:0,blizzard:Some(cast)});
        true
    }

    /// AF0274、5BBE00 先转换方向再取反。AF0350 使目标已有的同类附加状态失效。
    pub(super) fn install(
        &mut self,
        p: &BehaviorPacket,
        [x, y, dx, dy, duration]: [i32; 5],
        now: i32,
    ) {
        let speed = [
            if dx == 2 { -(x as f32) } else { x as f32 },
            if dy == 1 { -(y as f32) } else { y as f32 },
        ];
        for &id in &p.targets {
            self.0.insert(
                id,
                Wind {
                    source: p.source,
                    speed,
                    start: now,
                    last: now,
                    duration,
                    blizzard:None,
                },
            );
        }
    }
}

impl Battle {
    /// 946928 从来源怪物当前 ACT 取风力及命中拘束行为。接收端不采信外部速度、时长或越过选择域的目标。
    pub fn receive_wind(
        &mut self,
        sender: u16,
        p: &BehaviorPacket,
        player: &PlayerCharacter,
        now: i32,
    ) -> bool {
        if sender == self.roster.local || !self.roster.members.contains(&Some(sender)) {
            return false;
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == p.source && m.master() == Some(sender))
        else {
            return false;
        };
        let State::Attack(i) = m.state else {
            return false;
        };
        let Some(me) = m.object_candidate() else {
            return false;
        };
        let Some(program) = m
            .changed_motion
            .as_deref()
            .unwrap_or(&m.data.skills[i].motion)
            .movement
            .as_deref()
        else {
            return false;
        };
        if p.action != [9, m.data.skills[i].index as u16] {
            return false;
        }
        let behavior = usize::from(p.behavior);
        let hold=program.hold_frame(usize::from(p.trigger),behavior);
        if hold.is_none() && program.wind(behavior).is_none(){return false;}
        let Some(exec) = &mut m.act_movement else {
            return false;
        };
        let objects = player.objects.action_scene();
        let subject = Subject {
            me,
            objects,
            master: me.master,
            hit: hold.and_then(|_|p.targets.first().copied().map(crate::action::Key::Character)),
            attacker: None,
            removed: None,
            frame: GetAnimationFrameIndex(&m.animation).map_or(-1, |n| n as i32),
        };
        let Some(keys) = p
            .targets
            .iter()
            .map(|id| {
                objects
                    .iter()
                    .find(|o| o.network == Some(*id) && o.alive)
                    .map(|o| o.key)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if !exec
            .state
            .accepts_targets(program, usize::from(p.trigger), behavior, &subject, &keys)
            || !exec.behaviors_received.insert((p.trigger, p.behavior, 0))
        {
            return false;
        }
        if let Some(frame)=hold {
            if keys.len()!=1 || !matches!(keys[0],crate::action::Key::Character(_)){return false;}
            exec.state.grabbable.insert(keys[0],true);
            exec.successes.push((Some(keys[0]),frame));
        } else if let Some(params)=program.wind(behavior) {
            self.winds.install(p, params, now);
        }
        true
    }

    /// 先按来源生命周期失效，再按目标控制权推进。到期的最后一次更新仍可满足三十毫秒门槛。
    pub(super) fn advance_wind(&mut self, player: &mut PlayerCharacter, map: &CNRDMap, now: i32) {
        self.winds.0.retain(|id, wind| {
            if !self
                .monsters
                .iter()
                .any(|m| m.identity() == wind.source && m.object_candidate().is_some()
                    && wind.blizzard.is_none_or(|cast| m.attack_motion.started==cast &&
                        matches!(m.state,State::Attack(i) if m.data.skills[i].index==5)))
            {
                return false;
            }
            let keep = wind.duration == 0 || now.wrapping_sub(wind.start) < wind.duration;
            let delta = crate::physics::wind_step(wind.speed, &mut wind.last, now);
            if let Some(actor) = std::iter::once(&mut *player)
                .chain(
                    self.apcs
                        .iter_mut()
                        .filter(|a| !a.acknowledged)
                        .map(|a| &mut a.player),
                )
                .find(|a| a.runtime.network_identity == Some(*id))
            {
                let r = &mut actor.runtime;
                if r.hp.dead {
                    return false;
                }
                if IsMyControlObject(r)
                    && let Some([dx, dy]) = delta
                {
                    let mut foot = r.collision_footprint();
                    let [x, y, _] = foot.position;
                    foot.position = [x + dx, y + dy, 0];
                    if IsMovablePosCollisionObject(map, &foot, r.floating_height, &[]) {
                        r.physics.axes[0].position = foot.position[0] as f32;
                        r.physics.axes[1].position = foot.position[1] as f32;
                    }
                }
            } else if let Some(m) = self.monsters.iter_mut().find(|m| m.identity() == *id) {
                if m.object_candidate().is_none()
                    || crate::global::object::IsFixture(&m.display().categories)
                {
                    return false;
                }
                if m.master() == Some(self.roster.local)
                    && let Some([dx, dy]) = delta
                {
                    let mut foot = m.footprint();
                    let [x, y, _] = foot.position;
                    foot.position = [x + dx, y + dy, 0];
                    if map.can_place_instance(&foot, m.data.floating_height, &[], &m.passage) {
                        m.position[0] = foot.position[0] as f32;
                        m.position[1] = foot.position[1] as f32;
                    }
                }
            }
            keep
        });
    }
}
