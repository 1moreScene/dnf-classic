//! 578320 的范围成员与 +42C/+428 异常回调；进入直接安装，离开由受体控制端请求解除。
use crate::character::active_status::ActiveStatus;
use super::*;
use crate::character::{active_status::ActiveStatusSource,equipment_effects::{AuraActor,scan_members}};
use std::collections::BTreeSet;

/// 每个范围实例保留自己的成员；同一异常的来源合并仍由 CNRDActiveStatus 处理。
pub(super) struct Aura {
    radius:i32,
    interval:i32,
    last:Option<i32>,
    members:BTreeSet<Identity>,
    keys:Vec<(Identity,Key)>,
    slot:crate::attack::AttackActiveStatus,
}

impl Aura {
    /// 577F10 保存构造参数；B2FAA0 首轮立即扫描，之后从实际扫描时刻重新计时。
    fn new(radius:i32,interval:i32,slot:crate::attack::AttackActiveStatus)->Self {
        Self{radius,interval,last:None,members:Default::default(),keys:Vec::new(),slot}
    }

    /// 578030 只对新成员调用进入；578260 与 5782C0 对原成员退出和来源注销调用解除。
    fn advance(&mut self,now:i32,owner:Candidate,actors:&[NativeTarget],source:ActiveStatusSource,removed:bool)
        ->Vec<NativeTargetCommand> {
        let previous=self.members.clone();
        if removed {self.members.clear();}
        else if let (Some(identity),Some(team))=(owner.network,owner.team) {
            let point=AuraActor{identity,position:owner.position,team:team as u16,excluded:false};
            let targets=actors.iter().filter_map(|t| {
                let c=t.candidate;
                Some(AuraActor{identity:c.network?,position:c.position,team:c.team? as u16,excluded:!c.alive})
            }).collect::<Vec<_>>();
            scan_members(&mut self.last,&mut self.members,now,self.interval,self.radius,point,&targets,true);
        }
        let mut commands=Vec::new();
        for t in actors {
            let c=t.candidate;
            let Some(id)=c.network else{continue};
            if self.members.contains(&id) && !previous.contains(&id) {
                self.keys.push((id,c.key));
                commands.push(NativeTargetCommand{target:c.key,action:NativeTargetAction::ActiveStatus{
                    slot:self.slot.clone(),source,request:false}});
            }
        }
        for (id,key) in self.keys.extract_if(..,|(id,_)|!self.members.contains(id)) {
            debug_assert!(previous.contains(&id));
            commands.push(NativeTargetCommand{target:key,action:NativeTargetAction::ActiveStatus{
                slot:crate::attack::AttackActiveStatus{status:self.slot.status,..Default::default()},
                source:Default::default(),request:true}});
        }
        commands
    }
}

impl PassiveObject {
    /// 6C6B90→5E41C0 为生成器安装半径300、标志12h、250ms的敌队异常范围，参数来自 int4/5。
    pub(super) fn start_status_aura(&mut self)->Result<()> {
        if !matches!(self.definition.class,factory::Class::CNCosmoFiendAdorGenerator(_)){return Ok(())}
        let d=&self.definition.document.int_data;
        ensure!(d.len()>=6,"incomplete generator aura");
        self.status_aura=Some(Aura::new(300,250,crate::attack::AttackActiveStatus{
            status: ActiveStatus::Burn as i32,level:d[4],duration:86400000,parameters:vec![d[5].wrapping_mul(86400),1,0,3000],
            ..Default::default()
        }));
        Ok(())
    }

    /// 6C3680 在所有席执行扫描；6C5460 直接设置完整参数，不计算 ATK 概率或发送进入 0E。
    pub(super) fn advance_status_aura(&mut self,now:i32) {
        let owner=self.candidate();
        let source=self.inherited_attack.map(|s|s.status_source(self.local_identity())).unwrap_or(ActiveStatusSource{
            identity:Some(self.local_identity()),level:self.source_level,..Default::default()});
        if let Some(aura)=&mut self.status_aura {
            self.native_target_commands.extend(aura.advance(now,owner,&self.native_targets,source,self.dead));
        }
    }

    /// 6C1330→5782C0 在世界注销时解除成员；移出实例表前先保存最终请求。
    pub(super) fn remove_status_aura(&mut self) {
        if self.dead {self.advance_status_aura(self.last);}
    }
}

impl ObjectWorld {
    /// 范围模块和绑定受体两类来源都需要房间成员表。绑定来源只遍历一次。
    pub(crate) fn has_object_auras(&self) -> bool {
        self.object_auras().next().is_some()
            || self.instances.iter().any(|o| {
                !o.dead && (o.rasa_binding().is_some() || o.c4_target().is_some())
            })
    }

    /// 范围扫描之后按实际对象顺序投影受体属性，再合并疫病附着的同源变化。
    pub(crate) fn collect_target_changes(
        &self,
        actors: &[AuraActor],
        out: &mut Vec<(Identity, dnf_pvf::equipment::ChangeStatus)>,
        skills: &mut crate::character::equipment_effects::AuraChanges,
    ) {
        for object in &self.instances {
            object.c4_changes(actors, out, skills);
            object.collect_hyunmoo_defense(out, skills);
        }
        self.collect_rasa(out, skills);
    }
}
