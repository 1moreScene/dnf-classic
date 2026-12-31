//! 822120 的命中回调和 8211C0 的状态十七，复用抓取关系、13、21h 和受体控制者。
use crate::character::damage::FallKind;
use crate::global::animation::{IsEnd, ProcAnimation, SetAnimationCurrentTimeByFrame};
use crate::global::object::{GetDirection, GetState, GetZPos};
use super::*;

impl Monster {
    /// 822120 控制席成功命中后才申请 17。无效抓取在当帧返回待机。
    pub(in crate::dungeon::battle) fn sister_contact(
        &mut self,
        player: &PlayerCharacter,
        eligible: bool,
        now: i32,
    ) -> Result<bool> {
        let Some(target) = player.runtime.network_identity else {
            return Ok(false);
        };
        if !eligible || GetZPos(&player.runtime) > 0 {
            self.switch(State::Waiting, now)?;
            return Ok(false);
        }
        self.start_bite(target, now)?;
        self.bind_sister(player);
        Ok(true)
    }

    /// 821580 保存受体原点并给其 +494。姐妹落在目标前后 20、纵向加 1，受体保留朝向。
    fn bind_sister(&mut self, player: &PlayerCharacter) {
        let actor = &player.runtime;
        let origin = actor.position();
        let [x, y, z] = origin;
        self.position = [x + if self.right { -20 } else { 20 }, y + 1, z].map(|v| v as f32);
        self.attack_motion.attachment = Some(Box::new(Binding {
            hold: Suspension {
                origin,
                position: origin,
                facing: GetDirection(&actor.resources),
                impulse: None,
                shakeable: true,
                protect_target: false,
                attached_at: None,
            },
            shake: HoldShake::new(actor),
            // 82128C 为严格大于。保留最后一次 Catch 播放，故挣脱次数还需再加一。
            limit: self.data.attack_motion.bites + 1,
        }));
    }

    /// 820E30 每次输入横移双方。82128C 挣脱数大于参数零才在本轮末帧解开，并由控制席提交 18。
    pub(in crate::dungeon::battle) fn advance_sister(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        if self.attack_motion.releasing {
            if party.controller {
                self.enter_reaction(State::Damage, FallKind::Power.impact(200, 200), now)?;
            }
            return Ok(());
        }
        let Some(target) = self.bite_target() else {
            return Ok(());
        };
        let Some(actor) = std::iter::once(player)
            .chain(party.others.iter().copied())
            .find(|a| a.runtime.network_identity == Some(target))
        else {
            if party.controller {
                self.release_bite(now)?;
            }
            return Ok(());
        };
        if self.attack_motion.attachment.is_none() {
            if GetZPos(&actor.runtime) > 0 {
                if party.controller {
                    self.release_bite(now)?;
                }
                return Ok(());
            }
            self.bind_sister(actor);
        }
        let b = self.attack_motion.attachment.as_mut().unwrap();
        let r = &actor.runtime;
        // 公共计数器令最后一次动作不可被跳过。这里只需它消费输入，零次仍等到末帧。
        let mut left = b.limit + 1;
        let dx = b.shake.advance_group(r, map, &mut b.hold, &mut left, 1);
        b.limit = left - 1;
        self.position[0] += dx as f32;
        if IsEnd(&self.animation) && (GetState(&r.action) == CharacterState::Down || r.hp.dead) {
            if !r.hp.dead && b.limit > 0 {
                SetAnimationCurrentTimeByFrame(&mut self.animation, 0, now)?;
                ProcAnimation(&mut self.animation, now)?;
            } else if party.controller {
                self.release_bite(now)?;
            }
        }
        Ok(())
    }
}
