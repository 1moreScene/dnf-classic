//! 职业技能使用、效果和物件通知的角色接口。
use super::*;

impl PlayerCharacter {
    /// 1A 的职业效果先在控制端执行，同一段只发一次。
    pub(crate) fn take_swordman_effect(&mut self) -> Option<dnf_protocol::peer::SkillEffectPacket<1>> {
        if let Some(h) = &mut self.gunner_actions.heavy { return h.notification.take(); }
        let Profession::Swordman(s) = &mut self.profession else { return None };
        s.techniques.illusion.notification.take()
    }

    /// 原 5C37C0 的两字节法师通知在本机消费后交给公共对等发布器。
    pub(crate) fn take_mage_effects(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<2>> {
        self.profession.mage_mut().map_or_else(Vec::new,|m|std::mem::take(&mut m.pierce.notifications))
    }

    /// 73A11B 的暗影斗篷通知包含被拘束者的网络号和对象号。
    pub fn receive_mantle(&mut self,p:dnf_protocol::peer::SkillEffectPacket<4>)->Result<bool> {
        let Some(mage)=self.profession.mage_mut() else{return Ok(false)};
        mage.broom.receive(&mut self.runtime,self.weapon,&mut self.skill_environment.modifier,&mut self.effects,&mut self.objects,p)
    }

    /// 945D8B 经 CNMage+2B0 读取原 WORD，不将二字节速度误解析成其他职业的一字节模式。
    pub fn receive_mage_effect(&mut self,p:dnf_protocol::peer::SkillEffectPacket<2>)->Result<bool> {
        let Some(mage)=self.profession.mage_mut() else{return Ok(false)};
        mage.receive_word_skill_effect(
            &mut self.runtime, self.weapon, &mut self.skill_environment.modifier,
            &mut self.effects, &mut self.objects, p,
        )
    }

    /// 5C6660 只让当前攻击的控制角色累计蓄血，命中伤害由实际结算方提供。
    pub(crate) fn absorb_hit(&mut self,kind:TargetKind,pos:[i32;3]){
        if let Profession::Swordman(s)=&mut self.profession {
            s.techniques.hell.hit(&mut self.runtime,&mut self.skill_environment.modifier,kind,pos,&mut s.techniques.balls);
        }
    }

    /// 77EAF0 只返回仍在蓄血且尚未开始终结动作的角色。
    pub fn absorbing_blood(&self) -> bool {
        crate::jobs::swordman::techniques::Hellbenter::absorbing_blood(&self.runtime)
    }

    /// 5C69B0 只为出血目标计时，已结束的目标会在同一扫描移除。
    pub fn advance_bleeding_absorption(&mut self,now:i32,casters:&[([u16;2],[i32;3])],targets:impl Iterator<Item=([u16;2],[i32;3])>){
        if let Profession::Swordman(s)=&mut self.profession{
            s.techniques.hell.observe(&mut self.runtime,&mut self.skill_environment.modifier,now,casters,targets,&mut s.techniques.balls);
        }
    }

    /// 5C3F20 控制端每百毫秒维护一次出血敌人表。
    pub fn observe_bleeding_enemies(&mut self,now:i32,list:impl Iterator<Item=[u16;2]>){
        if let Profession::Swordman(s)=&mut self.profession{
            s.techniques.balls.observe(&self.runtime,now,list);
        }
    }

    /// 5C4140 只有造成死亡且在上次扫描中出血的敌人进入回血队列。
    pub(crate) fn frenzy_kill(&mut self,id:[u16;2],pos:[i32;3],max_hp:i32){
        if let Profession::Swordman(s)=&mut self.profession{
            s.techniques.balls.kill(&mut self.runtime,&mut self.skill_environment.modifier,id,pos,max_hp);
        }
    }

    /// 5C3CA0 回血量只由攻击控制者结算，接收方播放血球。
    pub(crate) fn take_frenzy_heals(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<10>>{
        if let Profession::Swordman(s)=&mut self.profession {std::mem::take(&mut s.techniques.balls.messages)}else{vec![]}
    }

    /// 786B41 将原始三坐标和整数生命值送入移动对象。
    pub fn receive_frenzy_heal(&mut self,p:dnf_protocol::peer::SkillEffectPacket<10>)->bool{
        if let Profession::Swordman(s)=&mut self.profession {
            return s.techniques.balls.receive_heal(&self.runtime,p);
        }
        false
    }

    /// 63A0C0 只有本机控制的怖拉修本体击杀会触发，沼泽、同主其他物件和补充伤害不重复发球。
    pub fn object_kill(&mut self, attacker: [u16; 2], position: [i32; 3], height: i32) {
        use crate::combat::character_hit::HitCharacter;
        if IsMyControlObject(&self.runtime)
            && let Some(o) = self
                .objects
                .instances
                .iter()
                .find(|o| o.local_identity() == attacker)
        {
            self.object_defeated_target(o.definition.index as u32, position, height);
        }
    }

    /// 同一击可能产生多颗血球，按创建顺序发送。
    pub(crate) fn take_absorptions(&mut self)->Vec<dnf_protocol::peer::SkillEffectPacket<6>>{
        if let Profession::Swordman(s)=&mut self.profession {std::mem::take(&mut s.techniques.balls.coordinates)}else{vec![]}
    }

    /// 786C26、786CF6 由技能 85、87 共用三项短坐标。
    pub fn receive_absorption(&mut self,p:dnf_protocol::peer::SkillEffectPacket<6>)->bool{
        if let Profession::Swordman(s)=&mut self.profession {
            return s.techniques.receive_absorption(&mut self.runtime, &mut self.skill_environment.modifier, p);
        }
        false
    }

    /// 945D8B 空载荷交给实际受体职业。不同职业共享的技能号不能互相解释。
    pub fn receive_empty_skill_effect(&mut self, p: dnf_protocol::peer::SkillEffectPacket<0>) -> Result<bool> {
        match self.profession {
            Profession::Gunner(_) | Profession::AtGunner(_) => self.receive_gunner_effect(p),
            Profession::Fighter(_) => self.receive_fighter_effect(p),
            Profession::Priest => Ok(self.receive_fighting_aura(p)),
            _ => Ok(false),
        }
    }

    /// 两字节的调整速度等通知有独立的接收条件。不能将相同编号的空通知送入此处。
    pub fn receive_word_skill_effect(&mut self, p: dnf_protocol::peer::SkillEffectPacket<2>) -> Result<bool> {
        match self.profession {
            Profession::Fighter(_) => self.receive_fighter_speed(p),
            Profession::Mage(_) => self.receive_mage_effect(p),
            _ => Ok(false),
        }
    }

    /// 1A 由实际角色接收，职业入口根据当前状态、技能和阶段检查附加字节。
    pub fn receive_skill_effect(
        &mut self,
        p: dnf_protocol::peer::SkillEffectPacket<1>,
    ) -> Result<bool> {
        if let Some(job) = self.profession.gunner_job() {
            return self.gunner_actions.onChangeSkillEffect_Gunner(&mut self.runtime, &mut self.effects, job, p);
        }
        match &mut self.profession {
            Profession::Mage(mage) => {
                return mage.onChangeSkillEffect_Mage(
                    &mut self.runtime, self.weapon, &mut self.skill_environment.modifier,
                    &mut self.effects, &mut self.objects, p,
                );
            }
            Profession::Fighter(f) => {
                return f.flower.receive_nen_shield(&mut self.runtime, &mut self.skill_environment.modifier,
                    &mut self.effects, &mut self.objects, p);
            }
            _ => {}
        }
        if let Profession::Swordman(s) = &mut self.profession {
            if IsMyControlObject(&self.runtime)
                || self.runtime.hp.dead
                || Some(p.identity) != self.runtime.network_identity
            {
                return Ok(false);
            }
            return s.techniques.illusion.receive_effect(&mut self.runtime, p);
        }
        if IsMyControlObject(&self.runtime) || self.runtime.hp.dead || Some(p.identity)!=self.runtime.network_identity
            || i32::from(p.skill)!=crate::jobs::priest::will_driver::SKILL || p.data[0]>1 {return Ok(false);}
        let Some(s)=&mut self.priest_actions.will_driver else{return Ok(false)};
        s.effect(&mut self.runtime,&mut self.objects,&mut self.skill_environment,p.data[0]==1)
    }

    /// 离屏观察端复用本房 15 的去重记录，创建和销毁若同帧到达仍能验证实际接收。
    pub fn received_twin_objects(&self) -> impl Iterator<Item=(u16,[u16;2])> + '_ {
        self.gunner_actions.twin.iter().flat_map(|t| t.seen.iter().map(|(id, index)| (*index,*id)))
    }

    /// 15 定点技能物件只接受发送席位的空闲编号，具体附加数据由职业验证。
    pub fn receive_skill_object<const N: usize>(&mut self, p: dnf_protocol::peer::StationaryObjectPacket<N>, seat:u8, now:i32) -> Result<bool> {
        if p.identity[0] != dnf_protocol::peer::passive_network(seat) || p.identity[1]==u16::MAX
            || self.objects.instances.iter().any(|o|o.peer_id==Some(p.identity)) {
            return Ok(false);
        }
        if self.profession.gunner_job().is_some() {
            return self.gunner_actions.receive_stationary(&mut self.runtime, &mut self.objects,
                &mut self.effects, &mut self.skill_environment.modifier, p, now, self.particles.quality);
        }
        if let Some(f) = self.profession.fighter_mut() {
            return f.receive_skill_object(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier, p);
        }
        self.priest_actions.receive_stationary(
            &mut self.runtime, self.weapon, &mut self.skill_environment.modifier,
            &mut self.effects, &mut self.objects, p, now,
        )
    }

    /// 764543 的胜利之矛来自角色，接收端以原技能和 PTL 共同核对。
    pub fn receive_spear_of_victory(&mut self,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>, seat: u8,
    ) -> Result<bool> {
        let Some(s) = &mut self.priest_actions.crusader_attacks else { return Ok(false) };
        s.receive_spear(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier, p, seat)
    }

    /// 944F0D 接收枪炮师运动块或预警。附加区仅由持有原技能资源的角色核验。
    pub fn receive_launcher_bomb(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let Some(heavy) = &mut self.gunner_actions.heavy else { return Ok(false) };
        heavy.receive_bomb(&self.runtime, &mut self.objects, body, seat)
    }

    /// 944F0D 的法师完整 PTL 入口保留变速、重力与角度，不经直线投射物缩减编码。
    pub fn receive_mage_moving(&mut self,p:dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=self.profession.mage() else{return Ok(false)};
        mage.receive_moving(&self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            p, seat, self.particles.quality)
    }

    /// 观察席用已登记物件或当前职业的真实模板校验运动。两条发送连接的先后顺序彼此独立。
    pub(crate) fn copied_light(
        &self, packet: &dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
    ) -> Result<Option<crate::passive_object::reflection::ProjectileSnapshot>> {
        if let Some(shot) = self.objects.light_motion(packet) { return Ok(Some(shot)); }
        let Some(mage) = self.profession.mage() else {return Ok(None)};
        mage.spells.copied_light(&self.runtime, &self.skill_environment.modifier, packet)
    }

    /// 27 号施法先接收预警，带缩放选项的真实后继必须匹配这份声明。
    pub fn receive_mage_warning(&mut self,p:dnf_protocol::peer::StationaryObjectPacket<129>,seat:u8,_now:i32)->Result<bool> {
        let Some(mage)=self.profession.mage() else{return Ok(false)};
        mage.spells.receive_warning(&self.runtime,&mut self.objects,p,seat)
    }

    /// 6CBE6D 的实际子物件在受检创建后立即补齐来源参数，早到的命中不会看到空 ATK。
    pub fn receive_source_warning_child(&mut self,p:&dnf_protocol::peer::WarningChild,now:i32)->Result<bool> {
        let accepted=self.objects.receive_warning_child(p,now)?;
        if accepted {self.objects.install_source_parameters(&self.runtime,&mut self.skill_environment.modifier)?;}
        Ok(accepted)
    }

    /// 原生后继15先匹配本角色持有的生产者，再沿原控制席位和来源参数安装。
    pub fn receive_source_child<const N:usize>(&mut self,p:&dnf_protocol::peer::StationaryObjectPacket<N>,seat:u8,now:i32)->Result<Option<bool>> {
        if !self.objects.owns_source_child(p) {return Ok(None);}
        let accepted=self.objects.receive_source_child(p,dnf_protocol::peer::passive_network(seat),now)?;
        if accepted {self.objects.install_source_parameters(&self.runtime,&mut self.skill_environment.modifier)?;}
        Ok(Some(accepted))
    }

    /// 94500B 卫星射线按是否附带命中率变化读取不同长度的附加区。
    pub fn receive_satellite(&mut self, body: &[u8], seat: u8) -> Result<bool> {
        let Some(s) = &mut self.gunner_actions.satellite else { return Ok(false) };
        let (p, data) = dnf_protocol::peer::StationaryObjectPacket::<0>::decode_stationary_data(body)?;
        s.receive(&self.runtime, &mut self.objects, p, data, seat)
    }

    /// 724684、665FB0 的附加区为六个 WORD，接收方还会核对来源与当前动作。
    pub fn receive_extruder(&mut self, p: dnf_protocol::peer::StationaryObjectPacket<12>, seat:u8)->Result<bool>{
        let Some(h)=&mut self.gunner_actions.heavy else {return Ok(false)};
        h.receive_flame(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, &p, seat)
    }

    /// 94500B 普通定点创建共用身份校验，载荷由实际职业和当前动作解释。
    pub fn receive_gunner_stationary(
        &mut self,
        p: dnf_protocol::peer::StationaryObjectPacket<0>,
        seat: u8,
    ) -> Result<bool> {
        self.gunner_actions.receive_gunner_stationary(
            &self.runtime, &mut self.objects, &mut self.skill_environment.modifier, p, seat,
        )
    }

    /// 94500B 按原类固定宽度读取强化星弹，概率档位不能在接收端再次抽样。
    pub fn receive_mage_stationary<const N:usize>(&mut self,p:dnf_protocol::peer::StationaryObjectPacket<N>,seat:u8,_now:i32)->Result<bool> {
        crate::jobs::mage::native::Mage::receive_stationary(self.profession.mage_mut(), &self.runtime,
            &mut self.objects, &mut self.skill_environment.modifier, p, seat)
    }

    /// 752A02 的普通和大成功各有固定前缀宽度，错误长度不进入对象工厂。
    pub fn receive_mage_stationary_body(&mut self,body:&[u8],seat:u8,now:i32)->Result<bool> {
        crate::jobs::mage::native::Mage::receive_stationary_body(self.profession.mage_mut(), &self.runtime,
            &mut self.objects, &mut self.skill_environment.modifier, body, seat, now)
    }

    /// 技能效果通知 1A 只启动走射的延时发射，不创建接收端本地弹体。
    pub fn receive_walk_shoot(&mut self,p:dnf_protocol::peer::SkillEffectPacket<0>)->bool {
        let (Some(rapid),Some(gun))=(&mut self.gunner_actions.ranger_rapid,self.profession.gunner()) else{return false};
        rapid.receive_effect(&self.runtime,gun,&mut self.skill_environment.modifier,p)
    }

    /// 70F795 的 15 保留 PTL 的落地方式。与普通装备投射物共用完整运动资料，不接受其它席位或第二发。
    pub fn receive_steyr_projectile(
        &mut self,
        p: dnf_protocol::peer::PassiveObjectPacket<dnf_protocol::peer::ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        let Some(h) = &self.gunner_actions.heavy else { return Ok(false) };
        h.steyr.receive(&self.runtime, &mut self.skill_environment.modifier, &mut self.objects, p, seat)
    }

    /// 15h 的发射原点与角色中心不同。只有本次已启用的发射器能声明地图边界外的原点。
    pub(crate) fn permits_area_emission(
        &mut self,
        map: &crate::world::CNRDMap,
        p: &dnf_protocol::peer::PassiveObjectPacket,
    ) -> Result<bool> {
        let Some(gun) = self.profession.gunner() else { return Ok(false) };
        self.gunner_actions.permits_area_emission(
            &self.runtime, &mut self.skill_environment.modifier, gun, map, p,
        )
    }

    /// 接收已登记的被动对象发射器。
    pub fn receive_passive(&mut self, p: dnf_protocol::peer::PassiveObjectPacket) -> Result<()> {
        use crate::passive_object::ObjectFactory;
        let Some(p) = self.gunner_actions.receive_projectile(
            &mut self.runtime, &mut self.objects, &mut self.skill_environment.modifier,
            self.profession.gunner(), p,
        )? else { return Ok(()) };
        self.profession.mage().map(|m| &m.missile)
            .filter(|f| f.supports(p.index))
            .context("unexpected passive object")?
            .receive(
                &mut self.runtime,
                &mut self.objects,
                &mut self.skill_environment.modifier,
                p,
            )
    }

    /// 本地验证接收层和实际对等接收层共用此技能通知入口，冷却在接收时启动。
    pub fn receive_skill_use(
        &mut self,
        notification: &crate::character::skill_use::SkillUseNotification,
    ) -> Result<()> {
        let index = i32::from(notification.skill);
        let skill =
            GetSkill(&self.runtime.skills, index).context("received skill instance missing")?;
        // 77DAF5 再次使用开关技能的通知只结束效果，不重复扣除材料。
        if self.runtime.common_skills.sustained_for(index, self.runtime.resources.now_ms).is_some() {
            // 4E4700 移除维持技能前，先结算到关闭时刻。
            crate::jobs::common::advance_maintain_mp(&mut self.runtime, &mut self.skill_environment, &mut self.usage, true)?;
            return crate::jobs::common::stop_sustain(&mut self.runtime, &mut self.skill_environment, index);
        }
        let wear = skill.data.durability_decrease_rate.map(|rate| (rate, skill.data.weapon_effect_type));
        let kind = skill.data.skill_type;
        // 4E9F54 同一接收入口负责本机与 18h 以外的技能使用通知。按 SKL 逐组派发。
        if skill.data.consume_items.iter().any(|c| c.item == 0xbdd) {
            use crate::character::skill_use::SkillUseEnvironment;
            let second = skill.data.learning.second_type();
            for (item, count) in self.skill_environment.item_requirements(skill)? {
                if item == 0xbdd {
                    self.cube_events.get_mut().push((count, second));
                }
            }
        }
        let auto_cooltime = skill.data.auto_cooltime_apply;
        // 945C54 → 77DA70 → 4D1490 → 4E9CE0。仅控制者在耐久和冷却前遍历实际穿戴的 23 个部位。
        if IsMyControlObject(&self.runtime) && matches!(self.profession,Profession::Swordman(_)) {
            crate::jobs::swordman::buff::equipment_skill_use(&mut self.runtime, &mut self.skill_environment.modifier, index)?;
        }
        if let Some((rate, effect)) = wear {
            let percent = crate::jobs::gunner::at_launcher_overheat::wear_percent(
                &self.runtime, &mut self.skill_environment.modifier, index,
            );
            self.runtime.skill_wear_with_percent(rate, effect, percent);
        }
        // 4E9DCB → 4BBCA0 在技能磨损后写入当前技能号。
        self.runtime.action.current_attack_skill = index;
        if auto_cooltime == 1 {
            let duration_override_ms = if self.gunner_actions.twin.is_some() {
                crate::jobs::at_gunner::at_ranger::cooldown(&self.runtime, &mut self.skill_environment.modifier, index)
            } else if matches!(self.profession, Profession::Swordman(_)) {
                crate::jobs::swordman::buff::cool_time(
                    &self.runtime, &mut self.skill_environment, index, i32::from(notification.level),
                )?
            } else if self.profession.mage().is_some() {
                crate::jobs::mage::buffs::cool_time(&self.runtime,&mut self.skill_environment,index,i32::from(notification.level))?
            } else {None};
            self.runtime.skills.start_cool_time(
                index,
                CoolTimeRequest {
                    level: i32::from(notification.level),
                    multiplier: 1.,
                    duration_override_ms,
                    now_ms: self.runtime.resources.now_ms,
                },
                Some(&mut self.skill_environment.owner()),
            )?;
        } else if auto_cooltime == -1 {
            let now = self.runtime.resources.now_ms;
            self.runtime.skills.reset_cool_time(index, &mut || now)?;
        }
        // 945C54 先按本次指令优惠结算冷却，945C75、945CDB 再经 56BA90 清除 +3C8。
        // 封印后 561800 直接返回，不会在下次快捷键查询时替上一次使用清理该标志。
        if notification.run_skill_hooks {
            self.runtime
                .skills
                .skills
                .get_mut(&index)
                .context("received skill instance missing")?
                .command_advantage = false;
        }
        if let Some(mage)=self.profession.mage_mut() {
            mage.buffs.used(&mut self.runtime,&mut self.skill_environment,&mut self.effects,index)?;
        }
        if let Some(fighter) = self.profession.fighter_mut() {
            fighter.status.used(&mut self.runtime, &mut self.skill_environment, &mut self.effects, index, kind)?;
        }
        self.gunner_actions.observe_skill(index, &self.runtime, &mut self.skill_environment.modifier)?;
        if let Some(a) = &mut self.priest_actions.monk_awakening {
            a.used(&mut self.runtime, &mut self.skill_environment, &mut self.effects, index, kind)?;
        }
        self.effects.body.receive_skill(&self.runtime, kind);
        if let Profession::Swordman(swordman) = &self.profession {
            swordman.after_skill_use(index, &mut self.effects);
        }
        if !IsAiCharacter(&self.skill_environment) {
            self.effects
                .skill_cutscenes
                .push((index, GetDirection(&self.runtime.resources)));
        }
        Ok(())
    }
}
