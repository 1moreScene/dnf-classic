//! 81B170、819C30。树精在命中后保持原地，目标按抓取类别跟随。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use crate::global::object::{GetDirection, GetState, GetZPos};
use super::*;
use crate::character::{
    grab::{HoldShake, Suspension},
    state::CharacterState,
};

impl Monster {
    /// 1、2 虽引用同一份 TryGrab.ani，17 的第三个参数决定两套附加动作。
    pub(in crate::dungeon::battle) fn tree_grab_slot(&self) -> Option<usize> {
        let State::Attack(i) = self.state else {
            return None;
        };
        (self.tree.is_some()
            && self.attack_motion.extra.is_none()
            && matches!(self.data.skills[i].index, 1 | 2)
            && self.bite_packet().is_none())
        .then_some(i)
    }

    /// 819D93 取条件首列。低血时第二种抓取以对象号加当前 HP 为显式种子。
    pub(super) fn start_tree_grab(&mut self, target: [u16; 2], now: i32) -> Result<()> {
        let i = self.tree_grab_slot().context("missing tree grab")?;
        let kind = self.data.skills[i].index;
        let high = matches!(self.condition, Some([2, _]));
        let limit = match (kind, high) {
            (1, true) => self.data.attack_motion.bites,
            (1, false) => self.data.attack_motion.bites / 2,
            (_, true) => 1,
            (_, false) => {
                1 + (crate::random::SeededRandom {
                    seed: (self.hp as u32).wrapping_add(target[1].into()),
                }
                .next_value()
                    % 3) as i32
            }
        };
        self.start_attack_motion(now);
        self.attack_motion.bite = Some((target, 0));
        self.attack_motion.tree_limit = limit;
        self.native.sounds.push("HOLD");
        self.state_changed = true;
        self.consumed = true;
        self.set_extra(kind + 3, now, &mut vec![])
    }

    /// 05 只登记本次攻击能产生的参数。重发不能重置动画和计数。
    pub(super) fn receive_tree_grab(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        match (state, args) {
            (BITE_START, [0x111, b, kind @ (1 | 2)]) if self.bite_packet().is_none() && !self.rooted() => {
                let Ok(b) = u16::try_from(*b) else {
                    return Ok(false);
                };
                let Some(i) = self.data.attack_slot(*kind as usize) else {
                    return Ok(false);
                };
                if b == u16::MAX || self.tree_grab_slot() != Some(i) {
                    return Ok(false);
                }
                self.start_tree_grab([0x111, b], now)?;
            }
            (BITE_RELEASE, []) if self.attack_motion.bite.is_some() => self.release_tree(now)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 818D00 原动作依次给出八个三维偏移。818C30 只有直线抓取能按组挣脱。
    pub(super) fn bind_tree(&mut self, actor: &PlayerCharacter, map: &CNRDMap) {
        let shakeable = self.attack_motion.extra == Some(4);
        let r = &actor.runtime;
        let origin = r.position();
        let [x, y, _] = self.position();
        let sign = if self.right { 1 } else { -1 };
        let b = self.attack_motion.attachment.get_or_insert_with(|| {
            Box::new(attached::Binding {
                hold: Suspension {
                    origin,
                    position: [x + sign * 350, y - 1, 0],
                    facing: GetDirection(&r.resources),
                    impulse: Some([200, 200]),
                    shakeable,
                    protect_target: false,
                    attached_at: Some([x, y, 0]),
                },
                limit: self.attack_motion.tree_limit,
                shake: HoldShake::new(r),
            })
        });
        if shakeable {
            b.shake
                .advance(r, &self.animation, map, &mut b.hold, &mut b.limit);
        } else {
            const OFFSETS: [[i32; 2]; 8] = [
                [345, 0],
                [258, 232],
                [283, 185],
                [258, 232],
                [283, 185],
                [258, 232],
                [283, 185],
                [313, 0],
            ];
            let [dx, z] = OFFSETS[GetAnimationFrameIndex(&self.animation)
                .unwrap_or_default()
                .min(7)];
            b.hold.position = [x + sign * dx, y - 1, z];
        }
    }

    /// 81B2D0 返回原点或邻近可通行位置，状态四由受体控制端的 Suspension::release 申请。
    pub(super) fn release_tree(&mut self, now: i32) -> Result<()> {
        self.attack_motion.attachment = None;
        self.attack_motion.bite = None;
        self.attack_motion.releasing = true;
        self.state_changed = true;
        self.set_extra(6, now, &mut vec![])
    }

    /// 8195C0 等受体进入状态九，末帧仅提交一次指定命中。松手动画不再重扫 TryGrab。
    pub(in crate::dungeon::battle) fn advance_tree_grab(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<()> {
        let Some((target, count)) = self.attack_motion.bite else {
            if IsEnd(&self.animation) && party.controller {
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        };
        let actor = std::iter::once(&*player)
            .chain(party.others.iter().copied())
            .find(|v| {
                v.runtime.network_identity == Some(target)
                    && !v.runtime.hp.dead
                    && (GetZPos(&v.runtime) <= 50 || self.attack_motion.attachment.is_some())
            });
        let Some(actor) = actor else {
            if party.controller {
                self.release_tree(now)?;
            }
            return Ok(());
        };
        self.bind_tree(actor, map);
        if !IsEnd(&self.animation) || GetState(&actor.runtime.action) != CharacterState::Down {
            return Ok(());
        }
        let binding = self.attack_motion.attachment.as_ref().unwrap();
        if count >= binding.limit {
            if party.controller {
                self.release_tree(now)?;
            }
            return Ok(());
        }
        let [x, y, z] = actor.runtime.position();
        let height = actor.runtime.height;
        let right = GetDirection(&actor.runtime.resources) == MovementDirection::Right;
        let limit = binding.limit;
        let slot = self.attack_motion.extra.unwrap();
        self.native.sounds.push("TRAP_OCTOPUS_TIGHTEN");
        if party.controller {
            let point = [
                x as f32,
                y as f32,
                (z + (height as f32 * 0.7) as i32) as f32,
            ];
            self.bound_target_hit(player, party, rules, effects, now, target, count, point)?;
        }
        if slot == 5 {
            self.objects.outputs.push((
                0,
                self.position(),
                self.right,
                crate::action::Command::Shake([2, 300]),
            ));
        }
        if count + 1 >= limit && party.controller {
            if self.info.monster_index == 502 && slot == 5 {
                self.tree.as_mut().unwrap().splash = Some(([x, y, 0], right));
            }
            return self.release_tree(now);
        }
        self.attack_motion.bite = Some((target, count + 1));
        if count + 1 < limit {
            self.set_extra(slot, now, &mut vec![])?;
        }
        Ok(())
    }
}
