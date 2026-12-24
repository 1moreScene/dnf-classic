//! B48AA0/B48940 的延时回调队列；回调内容、对象登记和通知派发由所属对象持有。

pub(crate) struct TimedEvents<T> {
    pending: Vec<(i32,i32,T)>,
}

impl<T> Default for TimedEvents<T> {
    /// 空事件表不要求具体通知值提供虚假的默认命令。
    fn default()->Self {Self {pending:Vec::new()}}
}

impl<T> TimedEvents<T> {
    /// B48AA0 保留入队时间和原持续值；相同命令不会覆盖更早的独立回调。
    pub(crate) fn schedule(&mut self,now:i32,duration:i32,event:T) {
        self.pending.push((now,duration,event));
    }

    /// B48940 按入队次序交付已达到持续值的项，并原序保留其余项；零与负值也走原有比较。
    pub(crate) fn drain_ready(&mut self,now:i32)->Vec<T> {
        self.pending.extract_if(..,|(start,duration,_)|now.wrapping_sub(*start)>=*duration)
            .map(|(_,_,event)|event).collect()
    }

    /// 对象和房间生命周期撤销尚未投递的记录，调用者决定是否需要先派发清理回调。
    pub(crate) fn drain_all(&mut self)->impl Iterator<Item=T> {
        self.pending.drain(..).map(|(_,_,event)|event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原队列完整执行包含对象登记查询；未登记对象的到期项被消费，但不进入对象 +4。
    #[test]
    fn noirpera_original_timed_events()->anyhow::Result<()> {
        let data:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),
            "/../../docs/pvf-script/evidence/noirpera-ador.json"))?)?;
        for row in data["original_timed_events"].as_array().unwrap() {
            let mut queue=TimedEvents::default();
            for event in row["declared"].as_array().unwrap() {
                let values=event.as_array().unwrap().iter().map(|v|v.as_i64().unwrap() as i32).collect::<Vec<_>>();
                queue.schedule(1000,values[0],[values[1],0,0x12345678,values[2],values[3]]);
            }
            let ready=queue.drain_ready(row["now"].as_i64().unwrap() as i32);
            let callbacks=if row["active"].as_bool().unwrap(){ready}else{vec![]};
            assert_eq!(serde_json::to_value(callbacks)?,row["messages"],"{row}");
            assert_eq!(queue.pending.len()*8,row["after"].as_array().unwrap().len(),"{row}");
            let retained=queue.drain_all().collect::<Vec<_>>();
            let raw=row["after"].as_array().unwrap();
            for (i,event) in retained.iter().enumerate() {
                assert_eq!([event[2],event[0],event[3],event[4]],
                    std::array::from_fn(|column|raw[i*8+4+column].as_i64().unwrap() as i32));
            }
        }
        Ok(())
    }
}
