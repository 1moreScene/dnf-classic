//! 枪手抓取沿用动作自己的试探、确认和发射资格；角色受体额外保留首次原点及解抓速度。
use super::{Actions, GunnerState, heavy::BBQ};
use crate::{
    character::{
        grab::{Grab, GrabCheck, GrabFrame, GrabTarget},
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::CharacterState,
    },
    global::object::{GetDirection, GetState, IsMyControlObject},
    passive_object::ObjectWorld,
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::Result;

impl Actions {
    /// 13 只有当前动作处于试探期时额外查询抓取防御。
    pub(in crate::jobs) fn probing_grab(&self, r: &CharacterRuntime) -> bool {
        self.punisher.as_ref().is_some_and(|t| t.trying(r))
            || self.heavy.as_ref().is_some_and(|h| h.trying(r))
    }

    /// 70A4F8 踏射忽略不可抓取标志，70A713 的 BBQ 沿用公共标准检查。
    pub(in crate::jobs) fn grab_check(&self, r: &CharacterRuntime) -> Option<GrabCheck> {
        self.punisher
            .as_ref()
            .is_some_and(|t| t.trying(r) || t.target().is_some())
            .then_some(GrabCheck::IgnoreGrabFlag)
    }

    /// 试探命中只允许当前动作请求确认，观察席等待收到的 05。
    pub(in crate::jobs) fn grab_contact(&mut self, r: &mut CharacterRuntime, target: [u16; 2]) {
        if let Some(t) = &mut self.punisher
            && t.trying(r)
        {
            t.contact(r, target);
        } else if let Some(h) = &mut self.heavy
            && h.trying(r)
        {
            h.contact(r, target);
        }
    }

    /// 22 按完整对象号查找，20 的 BBQ 分别传组与实例，禁止截断越界参数。
    pub(in crate::jobs) fn peer_grab_request(
        action: CharacterState,
        args: &[i32],
    ) -> Option<[u16; 2]> {
        match (action.job::<GunnerState>()?, args) {
            (GunnerState::TreadShoot, &[super::punisher::CAPTURE, key]) => Some(Grab::target_identity(key)),
            (GunnerState::AerialKnee, &[BBQ, network, uid]) => {
                Some([network.try_into().ok()?, uid.try_into().ok()?])
            }
            _ => None,
        }
    }

    /// 通过席位和敌对检查后再登记本动作的待确认身份，拒绝与未接管分开返回。
    pub(in crate::jobs) fn bind_peer_grab(
        &mut self,
        r: &CharacterRuntime,
        action: CharacterState,
        key: u32,
    ) -> Option<bool> {
        match action.job::<GunnerState>()? {
            GunnerState::TreadShoot => Some(self.punisher.as_mut()?.bind_peer(r, key)),
            GunnerState::AerialKnee => Some(self.heavy.as_mut()?.bind_peer(r, key)),
            _ => None,
        }
    }

    /// 抓取只跟随已确认且仍受拘束的对象，迟到的子弹不恢复抓取。
    pub(in crate::jobs) fn grab_target(&self) -> Option<u32> {
        self.punisher
            .as_ref()
            .and_then(|t| t.target())
            .or_else(|| self.heavy.as_ref()?.target())
    }

    /// 5D11C0 装入 BBQ 的受体才按实际脚底试探墙边。
    pub(in crate::jobs) fn check_grab_wall(
        &self,
        r: &CharacterRuntime,
        key: u32,
        map: &CNRDMap,
        foot: CollisionFootprint,
        height: i32,
    ) {
        if let Some(h) = &self.heavy
            && h.target() == Some(key)
        {
            h.check_wall(r, map, foot, height);
        }
    }

    /// 两种动作均按同一控制权撤销拘束，接收端保留在途射击的确认身份。
    pub(in crate::jobs) fn lose_grab_target(&mut self, r: &CharacterRuntime, key: u32) {
        if let Some(p) = &mut self.punisher {
            p.lost(key, IsMyControlObject(r));
        }
        if let Some(h) = &mut self.heavy {
            h.lost(key, IsMyControlObject(r));
        }
    }

    /// 踏射保持原地解抓方式，BBQ 使用当前动作的推力和浮空力。
    pub(in crate::jobs) fn grab_release(&self) -> [i32; 3] {
        if self.punisher.as_ref().and_then(|t| t.target()).is_some() {
            return [2, 0, 0];
        }
        let [push, lift] = self.heavy.as_ref().expect("gunner grab").release_speed();
        [0, push, lift]
    }

    /// 怪物与角色共用相同的动作帧和受体首次位置。
    pub(in crate::jobs) fn grab_position(
        &self,
        r: &CharacterRuntime,
        key: u32,
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        self.punisher
            .as_ref()
            .and_then(|t| t.follow(r, key))
            .or_else(|| self.heavy.as_ref()?.follow(r, key, origin, height))
    }

    /// CNTrodden 按施放帧切换受击动作，BBQ 维持状态九的普通受击姿势。
    pub(in crate::jobs) fn grab_frame(&self, r: &CharacterRuntime) -> Option<GrabFrame> {
        self.punisher
            .as_ref()
            .and_then(|t| t.grab_frame(r))
            .or_else(|| self.heavy.as_ref()?.target().map(|_| GrabFrame::Damage1))
    }

    /// 5D4ED0 在已确认的身份上维持状态九；原受体注销后才允许切换原点。
    pub(in crate::jobs) fn sync_grab(
        &mut self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
        target: &mut (impl GrabTarget + ?Sized),
        id: u32,
        map: &CNRDMap,
        mut out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<()> {
        if let Some((g, _)) = self.hold
            && g.target != id
        {
            let previous = Grab::target_identity(g.target as i32);
            if self.grab_target() != Some(id)
                || w.snapshot().iter().any(|c| c.network == Some(previous))
            {
                return Ok(());
            }
            self.hold = None;
        }
        if self.grab_target() == Some(id) && !r.hp.dead && !target.runtime().hp.dead {
            let mut held = self.hold.map(|(g, _)| g);
            let impact = target.take_held_impact();
            if held.is_none() {
                let t = target.runtime();
                self.check_grab_wall(r, id, map, t.collision_footprint(), t.floating_height);
            } else if let Some(at) = impact
                && let Some(h) = &self.heavy
            {
                h.impact(id, at);
            }
            Grab::maintain(&mut held, target, id, out.as_deref_mut())?;
            if let Some(g) = held {
                self.hold = Some((g, self.grab_release()));
                let t = target.runtime_mut();
                if let Some([x, y, z]) = self.grab_position(r, id, g.origin, t.height) {
                    let [ox, oy, oz] = r.position();
                    if GetState(&t.action) == CharacterState::Down {
                        let dx = if GetDirection(&r.resources) == MovementDirection::Right {
                            x - ox
                        } else {
                            ox - x
                        };
                        Grab::follow(r, t, [dx, y - oy, z - oz])?;
                        if let Some(p) = &mut self.punisher {
                            p.pose(r, t)?;
                        }
                    }
                    return Ok(());
                }
            }
        }
        if let Some((g, release)) = self.hold.take() {
            self.lose_grab_target(r, id);
            g.release_phase(map, r, target.runtime_mut(), release)?;
            if IsMyControlObject(target.runtime()) {
                target.apply_state_notification(out)?;
            }
        }
        Ok(())
    }
}
