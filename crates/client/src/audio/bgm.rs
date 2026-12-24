//! 584CD0/584D80 的 CNRDBgmPlayer：较小编号优先，六号累计，其余编号重复登记保留一份。
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct CNRDBgmPlayer {active:BTreeMap<i32,(i32,Vec<String>)>}
impl CNRDBgmPlayer {
    /// 业务入口用同一通道递交登记或撤销，调用方不自行计算优先级。
    pub(crate) fn change(&mut self,kind:i32,tags:Option<Vec<String>>)->bool {
        if let Some(tags)=tags {self.register(kind,tags)}else{self.unregister(kind)}
    }
    /// 584CD0只对六号累加计数；被选中项的重复登记仍允许上层重交同一组。
    pub(crate) fn register(&mut self,kind:i32,tags:Vec<String>)->bool {
        let count=if kind==6 {self.active.get(&kind).map_or(1,|v|v.0.wrapping_add(1))}else{1};
        self.active.insert(kind,(count,tags));self.active.first_key_value().is_some_and(|(&first,_)|first==kind)
    }
    /// 584D80减到不足一时移除，仅当离场编号位于新首项之前才重选。
    pub(crate) fn unregister(&mut self,kind:i32)->bool {
        let Some(entry)=self.active.get_mut(&kind) else{return false};entry.0=entry.0.wrapping_sub(1);
        if entry.0<1 {self.active.remove(&kind);}
        self.active.first_key_value().is_some_and(|(&first,_)|kind<first)
    }
    /// 584930读取有序表首项，标签来源仍由各业务入口或MAP声明提供。
    pub(crate) fn selected(&self)->Option<(i32,&[String])> {self.active.first_key_value().map(|(&kind,(_,tags))|(kind,tags.as_slice()))}
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 原有序容器的实际键值和音频分派记录同时核验，包含七号重复覆盖及六号引用计数。
    #[test]
    fn noirpera_darksteel_original_bgm_priority()->anyhow::Result<()> {
        let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-darksteel.json"))?)?;
        for sequence in evidence["bgm_priority"].as_array().unwrap() {
            let mut player=CNRDBgmPlayer::default();
            for row in sequence.as_array().unwrap() {
                let kind=row["kind"].as_i64().unwrap() as i32;
                let refresh=player.change(kind,row["add"].as_bool().unwrap().then(||vec![format!("{kind}")]));
                let played=row["events"].as_array().unwrap().iter().any(|e|e[0]=="play");assert_eq!(refresh,played,"{row}");
                assert_eq!(player.selected().unwrap().0,row["selected"].as_i64().unwrap() as i32,"{row}");
                let entries=player.active.iter().map(|(&key,&(count,_))|[key,count]).collect::<Vec<_>>();
                let expected=row["entries"].as_array().unwrap().iter().map(|v|[v[0].as_i64().unwrap() as i32,v[1].as_i64().unwrap() as i32]).collect::<Vec<_>>();
                assert_eq!(entries,expected,"{row}");
            }
        }Ok(())
    }
}
