//! 抓取与受体姿态的同步，保留直接命中的实际受体。
use super::*;

impl PlayerCharacter {
    /// 在双方状态通知生效后更新抓取关系。直接命中仍由场景通过公共分派编码。
    pub fn sync_target(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        self.sync_target_with(target, id, map, None)
    }

    /// 地图 APC 参与的双向抓取以目标的完整组合身份匹配试探，不使用碰撞历史的局部编号。
    pub fn sync_apc_grab(
        &mut self,
        target: &mut Self,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        let Some([domain, uid]) = target.runtime.network_identity else {
            return Ok(None);
        };
        let key = crate::global::network::GetObjectId([domain, uid]);
        if self.priest_actions.smasher.is_some() {
            return self.sync_target_with(target, key, map, out);
        }
        self.sync_monk_landing(&target.runtime)?;
        self.sync_job_grab(target, key, map, out)
    }

    /// APC 与玩家共用抓取身份、跟随和释放。这里不推进其他职业的附加对象。
    pub(super) fn sync_job_grab(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        if let Some(x)=&mut self.priest_actions.exorcist && x.tracks(id) {
            return x.sync(&self.runtime,target,id,map,out);
        }
        if let Some(key) = target.runtime.network_identity
            && let Some(contact) = self.dance_direct(key) {
            return Ok(Some(contact));
        }
        if let Some(f) = self.profession.fighter_mut() {
            let hit = f.suplex.sync(
                &mut self.runtime, &mut self.skill_environment.modifier, &mut self.objects,
                target, id, map, out,
            )?;
            if hit.is_none()
                && target
                    .runtime
                    .network_identity
                    .is_some_and(|k| self.fighter_direct_target(k))
            {
                return Ok(self.direct_contact(
                    target.runtime.network_identity.unwrap(),
                    GetYPos(&target.runtime),
                ));
            }
            return Ok(hit);
        }
        if let Some(mage)=self.profession.mage_mut() {return mage.battle.sync(&self.runtime,target,id,map,out);}
        if self.gunner_actions.punisher.is_some() {
            self.gunner_actions.sync_grab(&self.runtime, &self.objects, target, id, map, out)?;
            return Ok(None);
        }
        let Profession::Swordman(s) = &mut self.profession else {
            return Ok(None);
        };
        s.techniques.grab.sync(&self.runtime, target, id, map, out)
    }

    /// 946D55 → 729440 只更新当前受体对应的附加对象。受击者和攻击者可以分属不同控制席。
    pub(crate) fn grab_impact(&self, key: u32, now: i32) {
        if let Some(h) = &self.gunner_actions.heavy {
            h.impact(key, now);
        }
    }

    /// +538、+530、+534 使用实时受体阶段。玩家与 APC 无论有无抓取均可被观察。
    pub(super) fn sync_monk_landing(&mut self, t: &CharacterRuntime) -> Result<()> {
        if self.priest_actions.monk.is_some()
            && !t.hp.dead
            && let Some(id) = t.network_identity
        {
            let landed = GetState(&t.action) == CharacterState::Damage
                && t.damage.landed_after_bounce(crate::global::state::GetDownState(&t.action));
            self.check_landing(id, t.position(), landed, self.runtime.resources.now_ms)?;
        }
        Ok(())
    }

    /// 决斗与离线对打使用同一附加对象。命中由职业指定控制端，目标只发自己的状态。
    pub fn sync_target_with(
        &mut self,
        target: &mut Self,
        id: u32,
        map: &crate::world::CNRDMap,
        out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<crate::collision::CollisionBox>> {
        self.sync_monk_landing(&target.runtime)?;
        let hit = if self.priest_actions.exorcist.as_ref().is_some_and(|x|x.tracks(id)) ||
            !matches!(self.profession, Profession::Priest) {
            self.sync_job_grab(target, id, map, out)?
        } else if let Some(s) = &mut self.priest_actions.smasher {
            s.sync(&mut self.runtime, &mut self.objects, target, id, map,out)?
        } else {
            None
        };
        let t = &target.runtime;
        let hit = hit.or_else(|| t.network_identity.and_then(|id|
            self.runtime.ghost_slash_contact(id, t.position(), t.height)));
        for o in self
            .objects
            .instances
            .iter_mut()
            .filter(|o| o.body_target == Some(id) && !o.dead && o.definition.index!=u32::from(crate::jobs::mage::melee::PALM_BODY))
        {
            o.follow_thrown_body(t)?;
            if o.thrown_by_skill()
                && let Some(target) = t.network_identity
            {
                o.follow_throw(
                    target,
                    crate::combat::hit_history::HitHistory::party_target(target),
                    t.position(),
                    GetDirection(&t.resources)
                        == crate::character::movement::MovementDirection::Right,
                    t.height,
                    GetObjectWeight(&t.resources.attributes),
                    t.horizontal_motion == crate::physics::AxisMotionState::Blocked,
                    self.runtime.resources.now_ms,
                    &mut self.objects.effects,
                )?;
            }
        }
        Ok(hit)
    }

    /// 角色和怪物的 13 命中回调只在试探期额外查询抓取防御。
    pub(crate) fn probing_grab(&self) -> bool {
        self.priest_actions.probing_grab(&self.runtime)
            || matches!(&self.profession, Profession::Swordman(s) if s.techniques.grab.trying(&self.runtime))
            || self.profession.mage().is_some_and(|m| m.broom.collecting() || m.battle.checking())
            || self.profession.fighter().is_some_and(|f| f.suplex.trying())
            || self.gunner_actions.probing_grab(&self.runtime)
    }

    /// 在试探和首帧绑定时沿用同一虚表入口。70A4F8 踏射传零，70A713 的 BBQ 传一。
    pub(crate) fn grab_check(&self) -> crate::character::grab::GrabCheck {
        if self.priest_actions.exorcist.as_ref().is_some_and(|x|x.atomic(&self.runtime)){return crate::character::grab::GrabCheck::Unarmored;}
        use crate::character::grab::GrabCheck;
        if let Some(f) = self.profession.fighter() {
            return f.suplex.grab_check();
        }
        if let Some(check) = self.gunner_actions.grab_check(&self.runtime) {
            return check;
        }
        // 73705C、737218 均调用 +310，圆舞棍 736F9D 仍走 +30C(1)。
        if self.holds_until_release() || self.profession.mage().is_some_and(|m| m.broom.collecting()) {
            return GrabCheck::Hittable;
        }
        GrabCheck::Standard
    }

    /// 6DF7CF 在取试探结果时读取受体状态，普通拳与派生不能提前在输入阶段选择。
    pub(crate) fn grab_contact_with_state(
        &mut self, target:[u16;2], bounds:crate::collision::CollisionBox, damage:bool,
        count:i32, position:[i32;3], facing:crate::character::movement::MovementDirection, offset:Option<i32>,
    ) -> Result<()> {
        if let Some(mage)=self.profession.mage_mut() && mage.broom.collecting() {
            mage.broom.contact(&mut self.runtime,target,position,facing);
            return Ok(());
        }
        if let Some(f) = self.profession.fighter_mut() && f.suplex.trying() {
            return f.suplex.grab_contact_with_state(&mut self.runtime, &mut self.usage,
                &mut self.skill_environment, &mut self.objects, target, bounds, damage, count,
                position, facing, offset);
        }
        self.grab_contact(target,bounds);
        Ok(())
    }

    /// 6E881C 与 6E7B17 在当前帧重新查目标，异常过期后不沿用试探时的数量。
    pub(crate) fn observe_abnormal_count(&mut self,target:[u16;2],count:i32) {
        if let Some(f)=self.profession.fighter_mut() {
            f.suplex.brawler.observe(crate::global::network::GetObjectId(target), count);
        }
    }

    /// 78572B 对怪物和角色使用相同的组合身份和接触框。
    pub(crate) fn grab_contact(&mut self, target: [u16; 2], bounds: crate::collision::CollisionBox) {
        if let Some(x)=&mut self.priest_actions.exorcist && x.probing(&self.runtime) {x.contact(&mut self.runtime,target);return;}
        if let Some(s)=&mut self.priest_actions.smasher {
            s.contact(&mut self.runtime,crate::global::network::GetObjectId(target));
            return;
        }
        if let Some(mage)=self.profession.mage_mut() {mage.battle.grab(&mut self.runtime,target);return;}
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques.grab.contact(&mut self.runtime, target, bounds);
        } else if let Some(f) = self.profession.fighter_mut() {
            f.suplex.contact(&mut self.runtime, target);
        } else {
            self.gunner_actions.grab_contact(&mut self.runtime, target);
        }
    }

    /// 785A38 命中回调注册吸附，每个实例拥有独立的命中计时。
    pub(crate) fn draw_contact(&mut self,id:[u16;2],kind:TargetKind,key:u32){
        if let Profession::Swordman(s)=&mut self.profession {s.techniques.draw_contact(&self.runtime,id,kind,key);}
    }

    /// 锁链截击只登记本次动作实际命中且能被吸附的受体。
    pub(crate) fn twin_contact(&mut self, id: [u16; 2], pos: [i32; 3], can_pull: bool) {
        if let Some(t) = &mut self.gunner_actions.twin { t.contact(&self.runtime, id, pos, can_pull); }
    }

    /// 6855E1、6858BD、685DB8 先取主视角，再由物件类型选择本地刀光或闪屏。
    pub(crate) fn twin_object_contact(&mut self, i:usize, bounds:crate::collision::CollisionBox)->Result<()> {
        if self.particles.frame().local_owner && let Some(t)=&mut self.gunner_actions.twin {
            let index=self.objects.instances[i].definition.index;
            t.object_impact(&self.runtime,&mut self.effects,&mut self.objects,index,bounds)?;
        }
        Ok(())
    }

    /// 有效接触使用当帧相交范围，和受击随机计数分开处理。
    pub(crate) fn draw_contact_effect(&mut self,bounds:crate::collision::CollisionBox,y:i32,movable:bool)->Result<()> {
        if let Some(t) = &mut self.gunner_actions.twin { t.impact(&self.runtime, &mut self.objects, bounds, y, self.particles.frame().local_owner, movable)?; }
        if let Profession::Swordman(s)=&self.profession {
            s.techniques.rave_contact_effect(&mut self.runtime,&mut self.objects,bounds,y)?;
        }
        Ok(())
    }

    /// 返回 5AC9A0 的目标点和两轴速度，动作中断时自动解除绑定。
    pub(crate) fn suction(&self,id:[u16;2])->Option<SuctionTarget>{
        if let Some(t) = &self.gunner_actions.twin { return t.suction(&self.runtime, id); }
        let Profession::Swordman(s)=&self.profession else{return None};
        s.techniques.suction(&self.runtime,id)
    }

    /// 职业解析自己的确认参数，场景只验证组合身份、阵营、控制端和之前的接触。
    pub fn peer_grab_request(&self, state: u8, args: &[i32]) -> Option<[u16; 2]> {
        let action = CharacterState::from_native(state.into());
        match &self.profession {
            Profession::Mage(_) => crate::jobs::mage::peer_grab_request(action, args),
            Profession::Fighter(_) => crate::jobs::fighter::throw::Suplex::peer_grab_request(action, args),
            Profession::Swordman(s) => s.techniques.grab.peer_grab_request(action, args),
            Profession::Gunner(_) | Profession::AtGunner(_) => crate::jobs::gunner::Actions::peer_grab_request(action, args),
            Profession::Priest => self.priest_actions.peer_grab_request(action, args),
        }
    }

    /// 6EFD36、6E8070 和 6EA5B9 的两项开关均为一，伏虎各次直击仍检查防御和 STUCK。
    pub fn checked_direct_hit(&self) -> bool {
        self.runtime
            .common_skills
            .delayed_hits
            .direct_offset
            .is_some()
            || self.dance_striking()
            || self.profession.fighter().is_some()
                && GetState(&self.runtime.action).job::<crate::jobs::fighter::FighterState>()
                    == Some(crate::jobs::fighter::FighterState::Mount)
    }

    /// 763622、763917 的两次直击检查受体 +308，但不抽 STUCK。只供已经选出直击点的主体调用。
    pub fn direct_hit_flags(&self) -> [bool; 2] {
        if self.priest_actions.exorcist.is_some()
            && GetState(&self.runtime.action).job::<crate::jobs::priest::PriestState>()
                == Some(crate::jobs::priest::PriestState::HomeRun)
        {
            [true, false]
        } else {
            [self.checked_direct_hit(); 2]
        }
    }

    /// 73589D 的两个检查开关都为零，接收时仍须核对已抓取的唯一身份。
    pub(crate) fn poke_throw_direct(&self) -> bool {
        self.profession.mage().is_some_and(|mage| mage.battle.target().is_some())
    }

    /// 已验证受体身份后为需要倒地图像的职业动作提供本帧姿态。
    pub fn bind_peer_grab_pose(&mut self, target: &CharacterRuntime) {
        if !IsMyControlObject(&self.runtime)
            && let Some(f) = self.profession.fighter_mut()
        {
            f.suplex.brawler.bind_pose(target);
        }
    }

    /// 只有收到已验证的确认状态才能把非控制端的试探转为抓取，不能在接收旧 13 时自行发起。
    pub fn bind_peer_grab(&mut self, target: [u16; 2], state: u8) -> bool {
        if IsMyControlObject(&self.runtime) {
            return false;
        }
        let action = CharacterState::from_native(state.into());
        let key = crate::global::network::GetObjectId(target);
        if let Some(result) = self.priest_actions.bind_home_run(&self.runtime, action, key) {
            return result;
        }
        if let Some(mage) = self.profession.mage_mut() && let Some(result) = mage.battle.bind_poke(action, key) {
            return result;
        }
        if let Some(f) = self.profession.fighter_mut() {
            return f.suplex.bind_peer_grab(action, key);
        }
        if let Some(accepted) = self.gunner_actions.bind_peer_grab(&self.runtime, action, key) {
            return accepted;
        }
        if GetState(&self.runtime.action) != action {
            return false;
        }
        match &mut self.profession {
            Profession::Swordman(s) => s
                .techniques
                .grab
                .bind_peer(&self.runtime, key),
            _ => self
                .priest_actions.smasher
                .as_ref()
                .is_some_and(|s| s.trying(&self.runtime)),
        }
    }

    /// 70D8C0 确认后从膝撞第二帧继续判交。枪手抓取只跟随受体，不消费 4FAF50 的直击次数。
    pub fn held_knee_contact(&self, id: [u16; 2]) -> bool {
        !IsMyControlObject(&self.runtime)
            && self.gunner_actions.heavy.as_ref().is_some_and(|h| {
                h.confirmed() && h.target() == Some(crate::global::network::GetObjectId(id))
            })
    }

    /// 4FAF50 的主动直击只绑定本次职业动作已经确认的目标。
    pub fn receive_direct(&mut self, id: [u16; 2]) -> bool {
        if !IsMyControlObject(&self.runtime)
            && let Some(x) = &mut self.priest_actions.exorcist
            && x.receive_direct(crate::global::network::GetObjectId(id))
        {
            return true;
        }
        let hits = &mut self.runtime.common_skills.delayed_hits;
        if !self.runtime.controlling && hits.started && hits.targets.contains_key(&id) {
            return hits.received.insert(id);
        }
        if let Some(mage) = self.profession.mage_mut() {
            return !IsMyControlObject(&self.runtime)
                && mage
                    .battle
                    .poke
                    .strike(crate::global::network::GetObjectId(id), true);
        }
        if let Some(f) = self.profession.fighter_mut() {
            if f.combo.receive_direct(&self.runtime, id) {
                return true;
            }
            return !IsMyControlObject(&self.runtime)
                && f.suplex
                    .strike(crate::global::network::GetObjectId(id), true);
        }
        let Profession::Swordman(s) = &mut self.profession else {return false};
        !IsMyControlObject(&self.runtime) && s.techniques.grab.receive_direct(crate::global::network::GetObjectId(id))
    }

    /// 多目标抓取按组合身份逐个核对附着状态。
    pub(crate) fn holds_target(&self,key:u32)->bool{
        if self.priest_actions.exorcist.as_ref().is_some_and(|x|x.holds(key)){return true;}
        self.grab_target()==Some(key)||self.profession.mage().is_some_and(|v|v.battle.holds(&self.runtime,key))
    }

    /// 当前施放者实际抓取的网络对象。未施放时不遍历怪物的受击框。
    pub fn grab_target(&self) -> Option<u32> {
        match &self.profession {
            Profession::Priest => self.priest_actions.grab_target(&self.runtime),
            Profession::Mage(mage) => mage.battle.target(),
            Profession::Fighter(fighter) => fighter.suplex.target(),
            Profession::Swordman(s) => s.techniques.grab.target(),
            _ => self.gunner_actions.grab_target(),
        }
    }

    /// 5CD864 在背摔强化下不反转受体；姿势和释放参数取同一个方向。
    pub(crate) fn held_facing(&self) -> crate::character::movement::MovementDirection {
        let facing = GetDirection(&self.runtime.resources);
        if self
            .profession.fighter()
            .is_some_and(|f| f.suplex.same_facing())
        {
            facing
        } else {
            GetOppositeDirection(facing)
        }
    }

    /// 5D11C0 首次绑定时按受体实际底面试探落点。角色与怪物使用同一个墙边判定。
    pub(crate) fn check_grab_wall(&self, key:u32, map:&CNRDMap, foot:crate::world::CollisionFootprint, height:i32) {
        self.gunner_actions.check_grab_wall(&self.runtime, key, map, foot, height);
    }

    /// 只在抓取中按组合身份查询本帧活动表，不把不可再次抓取的状态九视为已离场。
    pub(crate) fn check_grab_target(&mut self, scene:&[crate::action::Candidate]) {
        if let Some(s)=&mut self.priest_actions.smasher {s.retain_target(&mut self.runtime,scene);}
        if let Some(mage)=self.profession.mage_mut() {mage.battle.retain_targets(scene);}
        if let Some(fighter) = self.profession.fighter_mut() {
            fighter.retain_targets(scene, &mut self.objects.instances);
        }
        if (self.profession.fighter().is_some() || self.gunner_actions.punisher.is_some()) && let Some(key) = self.grab_target() {
            let id = crate::character::grab::Grab::target_identity(key as i32);
            let found = scene.iter().find(|c| c.network == Some(id));
            if let Some(f) = self.profession.fighter_mut() {
                f.suplex.track_target(&mut self.runtime, key, found);
            } else if !found.is_some_and(|c| c.alive && c.hp.is_none_or(|hp|hp>0)) {
                self.gunner_actions.lose_grab_target(&self.runtime, key);
            }
        }
    }

    /// 6DDFA0 抛投第二段才产生最终的水平速度和浮空力。
    pub(crate) fn fighter_release(&self)->Option<[i32;3]>{
        if let Some(v)=self.priest_actions.exorcist.as_ref().and_then(|x|x.release()){return Some(v);}
        self.profession.fighter()?.suplex.holds.release}

    /// 5D80E0 仅煌龙偃月的附加状态在解除时补交致死请求。
    pub(crate) fn holds_until_release(&self) -> bool {
        self.profession.mage().is_some_and(|mage| mage.battle.holds_until_release(&self.runtime))
    }

    /// 状态四的第三项由抓取动作决定，未指定时沿用普通击飞。
    pub(crate) fn grab_release_mode(&self)->i32{self.profession.fighter().map_or(1,|f|f.suplex.holds.release_mode())}

    /// 785280、785410 将受击参数和目标一同交给场景，打断也保留对应的释放速度。
    pub(crate) fn grab_release(&self) -> [i32; 3] {
        if let Some(speed) = self.priest_actions.grab_release() { return speed; }
        if let Some(mage) = self.profession.mage() { return mage.battle.grab_release(); }
        if let Some(f)=self.profession.fighter() { return f.suplex.release_speed(); }
        let [push, lift] = match &self.profession {
            Profession::Swordman(s) => s.techniques.grab.release_speed(),
            _ => return self.gunner_actions.grab_release(),
        };
        [0, push, lift]
    }

    /// 抓取期间从怪物本帧状态表同步出血标志，使用组合身份防止错绑。
    pub(crate) fn observe_grab_status(&mut self, target: [u16; 2], bleeding: bool) {
        if let Profession::Swordman(s) = &mut self.profession {
            s.techniques
                .grab
                .observe_status(crate::global::network::GetObjectId(target), bleeding);
        }
    }

    /// 无双击的受体先退出抓取再取得末击坐标，仍以当前所有者为准。
    pub(crate) fn grab_landing(&self, target:u32)->Option<[i32;3]> {
        self.priest_actions.exorcist.as_ref()?.landing(&self.runtime,target)
    }

    /// 场景按目标身份查询抓取位置，失去所有者或被打断即解抓。
    pub(crate) fn grab_position(
        &self,
        target: [u16; 2],
        origin: [i32; 3],
        height: i32,
    ) -> Option<[i32; 3]> {
        let key = crate::global::network::GetObjectId(target);
        match &self.profession {
            Profession::Priest => self.priest_actions.grab_position(&self.runtime, key, origin, height),
            Profession::Mage(mage) => mage.battle.position(&self.runtime,key,height),
            Profession::Fighter(fighter) => fighter.suplex.follow(&self.runtime, key, height),
            Profession::Swordman(s) => s.techniques.grab.follow(&self.runtime, key, origin, height),
            _ => self.gunner_actions.grab_position(&self.runtime, key, origin, height),
        }
    }

    /// 5D4F72 只有踏射的抓取者会按受体重量触发踩踏声。
    pub(crate) fn tread_step_sounds(&self) -> bool {
        self.gunner_actions.punisher.as_ref().is_some_and(|t| t.stomps())
    }

    /// CNTrodden 按施放帧切换受击动作，BBQ 维持状态九的普通受击姿势。
    pub(crate) fn grab_frame(&self) -> Option<crate::character::grab::GrabFrame> {
        if self.holds_until_release() || self.priest_actions.smasher.as_ref().is_some_and(|s|s.target(&self.runtime).is_some()) {
            return Some(crate::character::grab::GrabFrame::Damage1);
        }
        if let Some(f) = self.profession.fighter() {return f.suplex.brawler.frame(&self.runtime);}
        self.gunner_actions.grab_frame(&self.runtime)
    }

    /// 5CD7E0 返回本帧受体姿态，6DDA34 在解绑前留下供受体控制端查询的地图落点。
    pub(crate) fn grab_pose(&self, y: i32, height: i32) -> Option<crate::character::grab::GrabPose> {
        if let Some(mage)=self.profession.mage(){return mage.battle.pose(&self.runtime);}
        self.profession.fighter()?.suplex.pose(&self.runtime, y, height)
    }
}
