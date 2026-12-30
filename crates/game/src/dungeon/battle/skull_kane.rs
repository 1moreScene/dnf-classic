//! CNSkullKane 的 +238 退出攻击时创建 CNAuraChangeStatusMaster，+62C 另外检查截止时间。
use super::*;
use crate::character::{equipment_effects::AuraActor, native_aura::CNAuraChangeStatusMaster};
use dnf_pvf::equipment::ChangeStatus;

pub(super) struct Aura {
    until: i32,
    master: CNAuraChangeStatusMaster,
}

impl Monster {
    /// 7D8100 仅拦截原槽 4，恰好到期即可重新进入 505800。与光环成员刷新分开计时。
    pub(super) fn kane_ready(&self, now: i32) -> bool {
        self.kane_aura
            .as_ref()
            .is_none_or(|a| now.wrapping_sub(self.created) >= a.until)
    }

    /// 7D9869…7D99A9 要求旧状态为攻击 4 且新状态不是攻击。05h 接收也沿同一状态入口。
    pub(super) fn leave_kane_attack(&mut self, next: State, now: i32) {
        let Some([radius, duration, speed]) = self.data.attack_motion.kane else {
            return;
        };
        if matches!(next, State::Attack(_))
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4)
        {
            return;
        }
        self.native.sounds.push("SKEL_MAGIC");
        self.request_speech(24, Some(0), false);
        self.kane_aura = Some(Box::new(Aura {
            until: now.wrapping_sub(self.created).wrapping_add(duration),
            master: CNAuraChangeStatusMaster::new(
                radius,
                vec![ChangeStatus {
                    kind: 11,
                    percent: true,
                    value: speed as f32,
                }],
            ),
        }));
    }
}

impl Battle {
    /// 7D98E6、7D9974 向 5E4E90(3) 传一项 1086。5E4B72…5E4BD6 比较 211h 的 +1D8，
    /// 与 5E4B02 的同队分支互斥。只在存在来源时取一次场景成员表。
    pub(super) fn collect_kane_auras(
        &mut self,
        now: i32,
        actors: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        if !self.monsters.iter().any(|m| m.kane_aura.is_some()) {
            return;
        }
        let allowed: Vec<_> = self
            .monsters
            .iter()
            .filter(|m| m.info.monster_index == 1086 && m.active() && !m.acknowledged && m.hp > 0)
            .filter_map(|m| actors.iter().find(|a| a.identity == m.identity()).copied())
            .collect();
        for m in &mut self.monsters {
            if m.kane_aura.is_none() {
                continue;
            }
            if m.kane_ready(now) || m.hp <= 0 || m.acknowledged {
                m.kane_aura = None;
                continue;
            }
            let position = m.position();
            if let Some(aura) = &mut m.kane_aura {
                aura.master
                    .advance_selected(now, position, allowed.iter().copied(), |_| {});
                aura.master.collect(out);
            }
        }
    }
}
