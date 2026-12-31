//! 63F02E..63F1DA 由施法者一侧的阵选择目标，子对象真正命中后才开始附身。
use crate::jobs::constants::swordman as skill_id;
use crate::global::object::IsMyControlObject;
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::action::{Key, Kind};
use crate::character::equipment_effects::object_in_range;
use crate::combat::relation::EnemyRelationContext;
use crate::passive_object::epidemic_rasa::Parameters;
use dnf_protocol::peer::WarningData;

/// 63EE40..63EFE6 按当前 HP 严格递增，HP 相等时保留先遇到的对象。
fn select(
    w: &ObjectWorld,
    occupied: &std::collections::HashMap<[u16; 2], [bool; 3]>,
    center: [i32; 3],
    owner: [u16; 2],
    team: i32,
    confused: bool,
    mode: i32,
) -> Option<[i32; 3]> {
    let mut best = 0;
    let mut position = None;
    for c in w.action_scene() {
        let Some(hp) = c.hp.filter(|&hp| hp > best) else {
            continue;
        };
        let (Some(id), Some(other)) = (c.network, c.team) else {
            continue;
        };
        if !c.alive || c.key == Key::Character(owner) || matches!(c.kind, Kind::Passive(_)) {
            continue;
        }
        let character = matches!(c.kind, Kind::Character(_) | Kind::Apc);
        if !object_in_range(center, c.position, 233)
            || !EnemyRelationContext::character(mode, team, other, confused, false, character)
            || occupied
                .get(&id)
                .is_some_and(|slots| slots.iter().all(|&v| v))
        {
            continue;
        }
        best = hp;
        position = Some(c.position);
    }
    position
}

/// 63F0D3..63F164 的两个时长使用短整数，余下四个短整数按角色、阵的顺序写入。
fn parameters(v: &mut Values<'_>, owner: [u16; 2], field: [u16; 2], seed: u32) -> Box<Parameters> {
    let mut data = [0; 12];
    let values = [
        v.level(skill_id::EPIDEMIC_RASA, 1) as u16,
        v.level(skill_id::EPIDEMIC_RASA, 5) as u16,
        owner[0],
        owner[1],
        field[0],
        field[1],
    ];
    for (slot, n) in data.chunks_exact_mut(2).zip(values) {
        slot.copy_from_slice(&n.to_le_bytes());
    }
    Box::new(Parameters { data, seed })
}

impl Techniques {
    /// 63F066 以阵心为原点寻找敌人，施法者可以离开阵的范围。
    pub(super) fn advance_rasa(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if !IsMyControlObject(r) || !self.objects.contains_key(&20042) {
            return Ok(());
        }
        let Some(owner) = r.network_identity else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let mut due = Vec::new();
        for o in &mut w.instances {
            if o.definition.index == 20040 && o.rasa_warning_due(now) {
                due.push((o.id, o.position(), o.local_identity()));
            }
        }
        if due.is_empty() {
            return Ok(());
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let confused =
            IsValidActiveStatus(r, crate::character::active_status::ActiveStatus::Confuse);
        let team = w
            .action_scene()
            .iter()
            .find(|c| c.network == Some(owner))
            .and_then(|c| c.team)
            .unwrap_or_else(|| r.combat_team().into());
        let occupied = w.rasa_occupancy();
        for (field, center, identity) in due {
            if let Some(p) = select(w, &occupied, center, owner, team, confused, v.modifier.mode) {
                let params = parameters(&mut v, owner, identity, r.resources.statuses.room_seed);
                w.rasa_warning(self.objects[&20042].clone(), field, p, params, None, now)?;
            }
        }
        Ok(())
    }
    /// 63E8B0 收到的两个对象标识分别指向施法角色与本次召唤的阵。
    pub(in crate::jobs::swordman::techniques) fn receive_rasa(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let (Some(owner), Some(def)) = (r.network_identity, self.objects.get(&20042)) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || h.index != 48012
            || h.parameter != 1
            || h.identity[0] != passive_network(seat)
            || h.identity[1] == u16::MAX
            || w.instances.iter().any(|o| o.local_identity() == h.identity)
        {
            return Ok(false);
        }
        let Some(o) = w.instances.iter().find(|o| {
            o.definition.index == 20040 && !o.dead && o.peer_id.is_some() && o.peer_id == h.owner
        }) else {
            return Ok(false);
        };
        let Ok(p) = StationaryObjectPacket::<36>::decode_body(body) else {
            return Ok(false);
        };
        let [x, y, z] = p.position;
        if z != 0
            || p.direction != o.motion.right.into()
            || !object_in_range(o.position(), p.position.map(i32::from), 233)
        {
            return Ok(false);
        }
        // 63E8D5、63E907 读取发包时确定的两个时长。身份仍须绑定本角色和实际召唤阵。
        let mut data = [0; 12];
        data[..4].copy_from_slice(&p.data[24..28]);
        if data[..2] == [0; 2] || data[2..4] == [0; 2] {
            return Ok(false);
        }
        for (d, value) in data[4..]
            .chunks_exact_mut(2)
            .zip(owner.into_iter().chain(o.local_identity()))
        {
            d.copy_from_slice(&value.to_le_bytes());
        }
        let params = Box::new(Parameters {
            data,
            seed: r.resources.statuses.room_seed,
        });
        let position = [x, y, i16::from_le_bytes([p.data[10], p.data[11]])];
        let expected = WarningData {
            index: 20042,
            level: 0,
            position,
            direction: params.right().into(),
            speed: 100,
        };
        if p.data != expected.with_rasa(params.data) {
            return Ok(false);
        }
        w.rasa_warning(
            def.clone(),
            o.id,
            position.map(i32::from),
            params,
            Some(p.identity),
            now,
        )?;
        Ok(true)
    }
}

#[cfg(test)]
include!("rasa_test.rs");
