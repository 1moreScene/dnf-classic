//! 4FAB70 的原生直接召唤：不补造空的七字节 options，保留 factory_argument 与继承字段。
use super::*;
use dnf_protocol::peer::{SummonMonster, SummonPacket};

#[derive(Default)]
pub(super) struct Sources {
    declared: std::collections::BTreeMap<Identity, SummonPacket>,
    delivered: std::collections::BTreeSet<Identity>,
    pub(super) ready: Vec<SummonPacket>,
}

impl ObjectWorld {
    /// 物件可在同帧先发 16 再发 17；保存声明直至该来源的一次召唤真正装入房间。
    pub(super) fn collect_native_summons(&mut self) -> Result<()> {
        for o in &mut self.instances {
            if let Some(packet) = o.overgrowth_summon_declaration()? {
                self.native_summons.declared.insert(packet.source, packet);
            }
            if let Some(packet)=o.meteor.as_mut().and_then(|s|s.ready.take()) {
                self.native_summons.ready.push(packet);
            }
            if let Some(packet) = o.take_overgrowth_summon() {
                self.native_summons.ready.push(packet);
            }
        }
        Ok(())
    }

    /// 15 后的首个更新之前也能按原类声明验收 16，不把滞后的本地孵化帧当作网络字段。
    pub(crate) fn native_summoner(&self, source: Identity, index: u16) -> Result<Option<SummonPacket>> {
        if self.native_summons.delivered.contains(&source) { return Ok(None); }
        if let Some(o) = self.instances.iter().find(|o| o.peer_id == Some(source)) {
            if let Some(packet) = o.rune_declaration(index) {return Ok(Some(packet));}
            if o.meteor.as_ref().is_some_and(|s|s.count>0) && !o.dead {return o.generator_declaration();}
            if let Some(packet) = o.overgrowth_summon_declaration()? { return Ok(Some(packet)); }
        }
        Ok(self.native_summons.declared.get(&source).cloned())
    }

    /// 固定位置生成器的 16 必须与其 15 实例使用同一组坐标。
    pub(crate) fn stationary_summoner(&self, source: Identity) -> bool {
        self.instances.iter().any(|o|o.peer_id==Some(source) && o.generator_durability().is_some())
    }

    /// 普通怪物与原生 OBJ 共用同一席位编号；这里仅交付原回调已经排入的请求。
    pub(crate) fn take_native_summons(&mut self) -> Vec<SummonPacket> {
        std::mem::take(&mut self.native_summons.ready)
    }

    /// 收到有效 16 后核销来源；不同 UID 不能让同一颗种子再次召唤。
    pub(crate) fn delivered_native_summon(&mut self, source: Identity, index: u16) {
        if self.instances.iter_mut().any(|o|o.peer_id==Some(source) && o.finish_rune_summon(index)) { return; }
        if let Some(o)=self.instances.iter_mut().find(|o|o.peer_id==Some(source) && o.generator_durability().is_some())
            && let Some(state)=&mut o.meteor {
            state.count-=1;
            if state.count>0 {return;}
        }
        if self.native_summons.declared.remove(&source).is_some()
            || self.instances.iter().any(|o| o.peer_id == Some(source))
        {
            self.native_summons.delivered.insert(source);
        }
    }
}

/// 原 +2DC 的无动作、无扩展分支；召唤阵仍由调用者按同一份最终 16 数据建立。
pub(crate) fn packet(
    source: Identity,
    index: u16,
    team: u16,
    level: u8,
    position: [i32; 3],
    right: bool,
    inherited: i16,
    factory_argument: u32,
) -> Result<SummonPacket> {
    packet_direction(source,index,team,level,position,right.into(),inherited,factory_argument)
}

/// 4FAB70 原样写出方向字节，Neutral 四交原 4A5D90→521C80 保持构造器初始朝右。
pub(crate) fn packet_direction(source:Identity,index:u16,team:u16,level:u8,position:[i32;3],
    direction:dnf_protocol::peer::ObjectDirection,inherited:i16,factory_argument:u32)->Result<SummonPacket> {
    Ok(SummonPacket {
        channel: false,
        source,
        inherited,
        team,
        monsters: vec![SummonMonster {
            index,
            level,
            identity: [u16::MAX; 2],
            direction: direction as u8,
            position: [position[0].try_into()?, position[1].try_into()?, position[2].try_into()?],
            action: 0,
            data: Vec::new(),
            parameters: None,
            factory_argument,
            field_2d50: 0,
        }],
    })
}
