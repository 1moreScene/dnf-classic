//! 7DAC70、7D8A10。四种骷髅的状态 17、18 沿用攻击槽 3 的冷却和控制权。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd};
use super::*;

#[derive(Default)]
pub(super) struct Underground {
    since: i32,
    healed: i32,
    located: bool,
}

impl Monster {
    /// 7D8E1A 和 7D8E74 在基础更新后按高度覆写槽 3 和 2。
    /// 7D8DBF 的 +300A 只限制槽 3。未打开下潜的骷髅也要执行 7D8E74 的槽 2 覆写。
    pub(super) fn update_burrow_attacks(&mut self) {
        if self.data.attack_motion.skeleton.is_none() { return; }
        let grounded = self.position()[2] <= 0;
        if matches!(self.info.monster_index, 50073..=50076)
            && let Some(slot) = self.data.attack_slot(3) {
            self.attack_timers[slot].set_enabled(grounded);
        }
        if let Some(slot) = self.data.attack_slot(2) {
            self.attack_timers[slot].set_enabled(grounded);
        }
    }

    /// 7DAE10 按原槽分派。状态 17 仍用 BurrowDown 作主体，附加动作零仅作附层。
    pub(super) fn burrowing(&self) -> bool {
        matches!(self.info.monster_index, 1006 | 50073..=50076)
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==3)
    }

    /// 7DAE8B 用附加动作一替换主体，切换时解除下潜附层，重置两只计时器。
    fn underground(&mut self, now: i32) -> Result<()> {
        self.set_extra(1, now, &mut Vec::new())?;
        self.attack_motion.underground = Some(Underground {
            since: now,
            healed: now,
            located: false,
        });
        self.state_changed = true;
        Ok(())
    }

    /// 05 可以直接恢复地下状态。接收方不再选目标、回血或重复创建预警。
    pub(super) fn receive_burrow(&mut self, state: u8, now: i32) -> Result<bool> {
        if !matches!(self.info.monster_index, 1006 | 50073..=50076) || !matches!(state, 17 | 18) {
            return Ok(false);
        }
        let Some(i) = self.data.attack_slot(3) else {
            return Ok(false);
        };
        if state == 17 || !self.burrowing() {
            self.switch(State::Attack(i), now)?;
        }
        if state == 18 && self.attack_motion.underground.is_none() {
            self.underground(now)?;
        }
        Ok(true)
    }

    /// 7D85A0遍历角色登记表并动态转换IRDCharacter，同分保留首个；+8第二项一不缩放纵轴。
    pub(super) fn nearest_burrow_target(&self, scene: &[crate::action::Candidate]) -> Option<[i32; 3]> {
        let [x, y, _] = self.position();
        // 本入口没有4FB700、死亡或保留队伍门；+10角色向量与+90活动敌人向量不能混用。
        scene.iter().filter(|o|matches!(o.kind,crate::action::Kind::Character(_)|crate::action::Kind::Apc)
            && o.team.is_some_and(|team|team!=i32::from(self.team())))
            .filter_map(|o| {
                let [tx, ty, _] = o.position;
                let dx=tx.wrapping_sub(x);let dy=ty.wrapping_sub(y);
                let distance=crate::numeric::truncate_i32(f64::from(dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy))).sqrt());
                (distance<999999).then_some((o.position,distance))
            }).min_by_key(|(_,distance)|*distance).map(|(position,_)|position)
    }

    /// 7D8B98、7D8A42。原计时器到期和定位标志同时成立才可现身，定位和现身分两次更新。
    pub(super) fn advance_burrow(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if !party.controller {
            return Ok(());
        }
        let max_hp = self.max_hp();
        let Some(b) = self.attack_motion.underground.as_mut() else {
            if GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 10)
                || IsEnd(&self.animation)
            {
                self.underground(now)?;
            }
            return Ok(());
        };
        let age = now.wrapping_sub(b.since);
        if now.wrapping_sub(b.healed) >= 1000 {
            b.healed = now;
            self.hp = act::restored(self.hp, max_hp, 10, false);
        }
        if b.located && age >= 2500 {
            // 7DAD38 经状态零投递原槽 2。附层由两端在换招时各自登记。
            self.switch(
                State::Attack(self.data.attack_slot(2).context("missing JumpAttack")?),
                now,
            )?;
        } else if !b.located && age > 4000 {
            b.located = true;
            if let Some([x, y, _]) = self.nearest_burrow_target(player.objects.action_scene()) {
                self.position[0] = x as f32;
                self.position[1] = y as f32;
                self.native_stationary(
                    player,
                    party,
                    now,
                    self.identity(),
                    self.data.attack_motion.stationary[&48012].clone(),
                    [x, y, 0],
                    self.right.into(),
                    1,
                    false,
                )?;
                self.attack_motion.emitted += 1;
            }
        }
        Ok(())
    }
}
