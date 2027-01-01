//! 82A200→825060→82B270的原诱饵选择、状态17/18/19及68C830吞食。
use crate::global::animation::IsEnd;
use super::*;
use crate::action::{Candidate,Kind};

#[derive(Default)]
pub(super) struct Instance {
    pub(super) absorbed:Option<i32>,
    pub(super) target:Option<[u16;2]>,
    pub(super) packet_target:Option<[u16;2]>,
    body:Option<State>,
    feedback:bool,
    consume:bool,
}

/// 82A346保留首个等距对象；82A395在距离等于视野时拒绝，不检查敌我队伍。
pub(super) fn nearest(scene:&[Candidate],position:[i32;3],sight:i32)->Option<[u16;2]> {
    scene.iter().filter(|c|c.alive && matches!(c.kind,Kind::Passive(23001)) && c.network.is_some())
        .min_by_key(|c|crate::global::motion::GetDistanceObject(position,c.position, false))
        .filter(|c|crate::global::motion::GetDistanceObject(position,c.position, false)<sight).and_then(|c|c.network)
}

impl Monster {
    /// 17和19只通知/清引用，不调用50EF20，不重启既有主体或移动时钟。
    pub(super) fn retain_spirit_state(&mut self,state:State)->bool {
        if state==State::Spirit(22) && native_rtti::spirit(self.info.monster_index) {
            self.ador.decoy.body=Some(self.spirit_body_state(self.state));
            self.state=state;self.state_changed=true;return true;
        }
        if (self.data.ador.is_none() && self.data.lower_spirit.is_none()) || !matches!(state,State::Spirit(17|19)) {return false;}
        if !matches!(self.state,State::Spirit(17|19)) {self.ador.decoy.body=Some(self.state);}
        self.state=state;self.state_changed=true;true
    }
    /// 保留的主体声明与仍在运行的ANI配对，不能在17通知时把移动图层换成待机。
    pub(super) fn spirit_body_state(&self,state:State)->State {
        if matches!(state,State::Spirit(17|19|22)) {self.ador.decoy.body.unwrap_or(State::Waiting)}else{state}
    }
    /// 82B270的17取得CNDecoy后使用公共感叹号，未知或已离场的对象不产生反馈。
    fn decoy_feedback(&mut self,now:i32)->Result<()> {
        let Some(feedback)=self.data.ador.as_ref().map(|p|&p.feedback)
            .or_else(||self.data.lower_spirit.as_ref().map(|p|&p.feedback)) else{return Ok(())};
        let id=self.identity();let position=self.position();let height=self.hit_height();let floating=self.data.floating_height;
        feedback.exclamation(&mut self.objects,id,position,height,floating,now)
    }
    /// 原+238入口仍使用普通05；先保存完整身份，下一帧的实际世界库存完成RTTI查找。
    pub(super) fn receive_ador_decoy_state(&mut self,state:u8,args:&[i32],now:i32)->Result<Option<bool>> {
        if (self.data.ador.is_none() && self.data.lower_spirit.is_none()) || !matches!(state,17..=19) {return Ok(None)}
        if self.hp<=0 {return Ok(Some(false))}
        match (state,args) {
            (17,[a,b])=>{
                let (Ok(a),Ok(b))=(u16::try_from(*a),u16::try_from(*b)) else{return Ok(Some(false))};
                self.ador.decoy.target=Some([a,b]);self.ador.decoy.packet_target=Some([a,b]);self.ador.decoy.feedback=true;
            },
            (18,[]) if self.ador.decoy.target.is_some()=>{},
            (19,[])=>{self.ador.decoy.target=None;self.ador.decoy.feedback=false;},
            _=>return Ok(Some(false)),
        }
        self.switch(State::Spirit(state),now)?;self.state_changed=false;Ok(Some(true))
    }
    /// 82B847、82B858 的 +4B0 清平面两轴，已由 switch_at 停步和重置运动。保留攻击开关与冷却。
    pub(super) fn enter_ador_decoy(&mut self) {
        if self.state==State::Spirit(18) && self.ador.decoy.target.is_some() {
            // 82B802…82B837 只有 +3090 仍指向目标才读 +3040。火精灵和其余三类共用此门。
            let tag = match self.data.lower_spirit.as_ref().map(|p| p.class) {
                Some(lower_spirit::Class::Naias) => "WATERSOUL_CAST",
                Some(lower_spirit::Class::Stalker) => "DARKSOUL_CAST",
                Some(lower_spirit::Class::Wisp) => "LIGHTSOUL_CAST",
                None if self.data.ador.is_some() => "FIRESOUL_CAST",
                None => return,
            };
            self.native.sound_groups.push((-1, Some(tag)));
            self.ador.decoy.consume=true;
        }
    }
    /// 8241A0清离场引用；8272D0只在状态18动画结束且本机控制时回到状态零。
    pub(super) fn advance_ador_decoy(&mut self,controller:bool,now:i32)->Result<()> {
        if self.data.ador.is_none() && self.data.lower_spirit.is_none(){return Ok(())}
        if let Some(id)=self.ador.decoy.target {
            if !self.vapor.scene.iter().any(|c|c.network==Some(id) && c.alive && matches!(c.kind,Kind::Passive(23001))) {
                self.ador.decoy.target=None;self.ador.decoy.consume=false;self.ador.decoy.feedback=false;
            } else if std::mem::take(&mut self.ador.decoy.feedback) {self.decoy_feedback(now)?;}
        }
        if controller && self.state==State::Spirit(18) && IsEnd(&self.animation) {self.switch(State::Waiting,now)?;}
        Ok(())
    }
    /// 825060已绑定时不再按角色选敌：大于等于视野放弃、小于51吞食，其余进入固定目的地模式25。
    pub(super) fn advance_ador_decoy_ai(&mut self,now:i32)->Result<bool> {
        if let Some(id)=self.ador.decoy.target {
            let target=self.vapor.scene.iter().find(|c|c.network==Some(id) && c.alive).copied();
            let Some(target)=target else{self.ador.decoy.target=None;return Ok(false)};
            let distance=crate::global::motion::GetDistanceObject(self.position(),target.position, false);
            if distance>=self.sight.unwrap_or(0) {
                self.ador.decoy.target=None;self.switch(State::Spirit(19),now)?;return Ok(true)
            }
            if distance<51 {
                self.switch(State::Spirit(18),now)?;self.change_native_ai_mode(13,now)?;return Ok(true)
            }
            if self.native_ai_mode.mode!=25 {self.set_native_ai_destination(target.position[..2].try_into().unwrap(),now)?;}
            return Ok(false)
        }
        if self.state_packet().state!=0 {return Ok(false)}
        if let Some(id)=nearest(&self.vapor.scene,self.position(),self.sight.unwrap_or(0)) {
            self.ador.decoy.target=Some(id);self.ador.decoy.packet_target=Some(id);self.ador.decoy.feedback=false;
            self.switch(State::Spirit(17),now)?;self.decoy_feedback(now)?;return Ok(true)
        }
        Ok(false)
    }
}

impl Battle {
    /// 68C830向同一受体安装一份category10，上限FD63D8[10]=1，四项共享期限与解除位。
    pub(super) fn consume_ador_decoys(&mut self,player:&mut PlayerCharacter,others:&[&PlayerCharacter],now:i32)->Result<()> {
        for i in 0..self.monsters.len() {
            if !std::mem::take(&mut self.monsters[i].ador.decoy.consume) {continue;}
            let Some(id)=self.monsters[i].ador.decoy.target.take() else{continue;};
            if self.consumed_objects.contains(&id){continue;}
            let effect=std::iter::once(&*player).chain(others.iter().copied()).chain(self.apcs.iter().map(|a|&a.player))
                .flat_map(|p|&p.objects.instances).chain(self.monsters.iter().flat_map(|m|&m.objects.instances))
                .find(|o|!o.dead && o.network_identity()==Some(id) && o.definition.index==23001)
                .and_then(|o|o.decoy_spirit_changes());
            let Some((duration,changes))=effect else{continue;};
            self.monsters[i].attach_stat_group(changes,duration,now,true,Some((10,1)));
            self.consumed_objects.push(id);
            self.apply_consumed_objects(std::iter::once(&mut *player))?;
            for m in &mut self.monsters {m.objects.consume_registered_object(id)?;}
            for a in &mut self.apcs {a.player.objects.consume_registered_object(id)?;}
        }
        Ok(())
    }
    /// 对各角色真实ObjectWorld消费+170(0)。远端副本不回发，原控制席仍由公共发布器发17。
    pub fn apply_consumed_objects<'a>(&self,players:impl IntoIterator<Item=&'a mut PlayerCharacter>)->Result<()> {
        for p in players {for &id in &self.consumed_objects {p.objects.consume_registered_object(id)?;}}
        Ok(())
    }
}
