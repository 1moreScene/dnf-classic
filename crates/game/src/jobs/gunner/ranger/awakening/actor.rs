//! 676588 的 +2C(0x11) 同样允许角色。死亡角色保留本次施放，控制席用普通 05 申请状态九和四。
use crate::character::damage::FallKind;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::Targets;
use crate::character::{runtime::CharacterRuntime, state::CharacterState};
use std::sync::Weak;

#[derive(Default)]
pub(crate) struct ActorContact {
    shots: Vec<([u16; 2], Weak<Targets>)>,
    held: bool,
    closed: bool,
}

impl CharacterRuntime {
    /// 13 先于受体控制席 14 抵达。即使期间弹体消失，也能用本次实际弹体身份确认。
    pub(crate) fn note_desperado_actor(&mut self, owner: Weak<Targets>, bullet: [u16; 2]) {
        if self.queue.object_flags & 0x111 != 0x111
            || IsMyControlObject(self) && !self.hp.dead
            || owner.upgrade().is_none_or(|cast| cast.closed())
        {
            return;
        }
        let c = self.desperado_victim.get_or_insert_with(Default::default);
        if c.closed || c.held || c.shots.iter().any(|(id, _)| *id == bullet) {
            return;
        }
        c.shots.push((bullet, owner));
        if IsMyControlObject(self) {
            self.confirm_desperado_actor(bullet);
        }
    }

    /// 707670 先撤销待发送的受击，再用 9 参数 0、0、1 保持死亡受体。观察席等待 05。
    pub(crate) fn confirm_desperado_actor(&mut self, bullet: [u16; 2]) {
        let Some(c) = self.desperado_victim.as_mut() else {
            return;
        };
        if c.held || c.closed {
            return;
        }
        if !self.hp.dead {
            c.shots.retain(|(id, _)| *id != bullet);
            return;
        }
        let Some(cast) = c
            .shots
            .iter()
            .find(|(id, _)| *id == bullet)
            .and_then(|(_, owner)| owner.upgrade())
            .filter(|v| !v.closed())
        else {
            return;
        };
        let Some(id) = self.network_identity else {
            return;
        };
        c.shots.retain(|(id, _)| *id == bullet);
        c.held = true;
        cast.record(id, self.position(), self.height);
        if IsMyControlObject(self) {
            self.queue.clear();
            AddSetStatePacketActiveObject(
                &mut self.queue,
                CharacterState::Down,
                vec![0, 0, 1],
                3,
                true,
            );
        }
        self.hit_enabled = false;
        self.attack_enabled = false;
        self.damage_box_enabled = false;
    }

    /// 709B99 恢复碰撞门。4BAEAE 对 0x111 返回 4，不检查怪物的 +5C8。
    pub(crate) fn end_desperado_actor(&mut self) {
        if self.desperado_victim.take().is_some_and(|v| v.held) {
            self.hit_enabled = true;
            self.attack_enabled = true;
            self.damage_box_enabled = true;
        }
    }

    /// 709CC8 再查当前是否仍是九。施放者退出、消失或被打断后，只有受体控制席申请落地。
    pub(crate) fn advance_desperado_actor(&mut self) {
        let Some(c) = self.desperado_victim.as_mut() else {
            return;
        };
        c.shots.retain(|(_, w)| w.strong_count() != 0);
        if !c.held {
            if c.shots.is_empty() && !c.closed {
                self.desperado_victim = None;
            }
            return;
        }
        if !self.hp.dead {
            self.end_desperado_actor();
            return;
        }
        if !self.controlling
            || !c.shots.is_empty()
            || GetState(&self.action) != CharacterState::Down
        {
            return;
        }
        self.end_desperado_actor();
        AddSetStatePacketActiveObject(
            &mut self.queue,
            CharacterState::Damage,
            FallKind::Distance.impact(300, 100),
            3,
            true,
        );
    }

    /// 435152 清场使关联枪神在下一次更新走 709B20。
    pub(crate) fn close_desperado_actor(&mut self) {
        let c = self.desperado_victim.get_or_insert_with(Default::default);
        c.closed = true;
        if c.held
            && let Some(cast) = c.shots.first().and_then(|(_, w)| w.upgrade())
        {
            cast.boss_checked();
        }
    }

    /// 保护状态九，阻止没有附加对象时使用的普通死亡落地覆盖 709B20。
    pub(crate) fn held_desperado_actor(&self) -> bool {
        self.desperado_victim.as_ref().is_some_and(|c| c.held)
    }
}
