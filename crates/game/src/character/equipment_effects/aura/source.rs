//! 578030、5D8340、5D8360：同类别附加按来源等级保留整组，退出时只撤销实际持有者。
use crate::action::Key;
use dnf_pvf::equipment::ChangeStatus;

#[derive(Clone)]
pub(crate) struct SourceAuraGroup {
    pub source:Key,pub target:Key,pub category:i32,pub level:i32,pub changes:Vec<ChangeStatus>,pub provocation:bool,pub scanned:bool,
}
pub(crate) struct SourceAuraDelta {pub group:SourceAuraGroup,pub enter:bool}
#[derive(Default)]
pub(crate) struct SourceAuraGroups {installed:Vec<SourceAuraGroup>}
impl SourceAuraGroups {
    /// 每个场地先完成自己的原扫描周期，再统一处理重叠来源；等级相同保留既有组。
    pub fn reconcile(&mut self,candidates:Vec<SourceAuraGroup>)->Vec<SourceAuraDelta> {
        let mut targets:Vec<((Key,i32),Vec<SourceAuraGroup>)>=Vec::new();
        for group in candidates {
            let key=(group.target,group.category);
            if let Some((_,groups))=targets.iter_mut().find(|(k,_)|*k==key) {groups.push(group);}
            else {targets.push((key,vec![group]));}
        }
        let mut next=Vec::new();let mut changes=Vec::new();
        for (key,groups) in targets {
            let old=self.installed.iter().position(|g|(g.target,g.category)==key).map(|i|self.installed.remove(i));
            let mut selected=old.as_ref().and_then(|old|groups.iter().find(|g|g.source==old.source)).cloned();
            for group in groups.into_iter().filter(|g|g.scanned) {
                if selected.as_ref().is_none_or(|s|group.level>s.level) {selected=Some(group);}
            }
            let Some(selected)=selected else {
                if let Some(group)=old {changes.push(SourceAuraDelta{group,enter:false});}
                continue;
            };
            if old.as_ref().is_none_or(|old|old.source!=selected.source) {
                if let Some(group)=old {changes.push(SourceAuraDelta{group,enter:false});}
                changes.push(SourceAuraDelta{group:selected.clone(),enter:true});
            }
            next.push(selected);
        }
        for group in std::mem::take(&mut self.installed) {changes.push(SourceAuraDelta{group,enter:false});}
        self.installed=next;changes
    }
}
