//! AEBD44 → 4FAB70。直接召唤和跳出当场交付，方式二等待 48024 的触发帧或主体结束。
use crate::global::animation::{IsEnd, ProcAnimation};
use super::*;
use crate::{
    action::Command,
    character::equipment_effects::summon::{circle_layers, circle_ready},
};
use dnf_protocol::peer::{
    DestroyObjectPacket, SUMMON_CIRCLE, StationaryObjectPacket, SummonCircleData, SummonOptions,
    SummonPacket, passive_network,
};

pub struct MonsterCircle {
    pub(super) id: [u16; 2],
    pub layers: Vec<(&'static str, crate::animation::CNRDAnimation)>,
    pub position: [i32; 3],
    pub right: bool,
    controller: u16,
    pending: Option<SummonPacket>,
    // MAP 生成器等待独立的 16h；交付后动画仍继续播放到结束。
    pub(super) generator: Option<[u16; 2]>,
}

/// 621577..6215CC 由 MAP 来源、当前波次和落点构造无扩展的 48024。
fn generator_packet(packet: &SummonPacket, identity: [u16; 2]) -> StationaryObjectPacket<10> {
    let row = &packet.monsters[0];
    StationaryObjectPacket {
        owner: Some(packet.source),
        identity,
        index: SUMMON_CIRCLE,
        parameter: 0,
        direction: (row.direction != 0).into(),
        position: row.position,
        data: SummonCircleData::base(row.index, packet.team, row.level),
    }
}

impl MonsterCircle {
    /// 6BD930 方式一到四各自只有一个主体，6BDE4C 给最终召唤位置加四十高度。
    fn spirit_position(p:&StationaryObjectPacket<10>)->[i16;3] {
        let [x,y,z]=p.position;
        [x,y,z.wrapping_add(40)]
    }

    /// 6BD638 的默认触发帧是 -1，此时 6BE1E0 等主体结束。零号效果走原三层实现。
    fn native_layers(pvf:&Archive,mode:u8,now:i32)->Result<Vec<(&'static str,CNRDAnimation)>> {
        let path=match mode {
            0=>return circle_layers(pvf,now),
            1=>"monster/spirit/fireanimation/summon.ani",
            2=>"monster/spirit/wateranimation/summon.ani",
            3=>"monster/spirit/darkanimation/summon.ani",
            4=>"monster/spirit/lightanimation/summon.ani",
            _=>anyhow::bail!("unknown summon circle mode {mode}"),
        };
        let clip=crate::passive_object::EffectClip::load(pvf,path)?;
        Ok(vec![(path,clip.start(now)?)])
    }

    /// 精灵使用唯一主动画，普通三层法阵使用中层。
    fn finished(&self) -> bool {
        IsEnd(&self.layers[usize::from(self.layers.len() > 1)].1)
    }

    /// 822B16 在召唤阵建立时已经计入子代，不能在尚未交付 16h 时重放召唤。
    pub(super) fn pending_owner(&self) -> Option<[u16;2]> {
        self.pending.as_ref().map(|p|p.source)
    }

    /// MAP 和 MOB 按首字节选择 48024 的动画，阵的身份不作为怪物身份。
    fn generator(pvf: &Archive, p: &StationaryObjectPacket<10>, controller: u16, now: i32) -> Result<Self> {
        Ok(Self {
            id: p.identity,
            layers: Self::native_layers(pvf,p.data[0],now)?,
            position: p.position.map(i32::from),
            right: p.direction.initial_right(),
            controller,
            pending: None,
            generator: p.owner,
        })
    }

    /// 跨帧推进各层，不能因为一帧跨过第九帧而漏交付。
    fn advance(&mut self, now: i32) -> Result<bool> {
        for (_, clock) in &mut self.layers {
            ProcAnimation(clock, now)?;
        }
        Ok(if self.layers.len()==1 {self.finished()} else {circle_ready(&self.layers[1].1)})
    }
}

impl Battle {
    /// 86F0B0 的无七字节扩展法阵；声明核对使用原生类和房间等级，不借用 ACT 选项。
    pub fn receive_native_monster_circle(&mut self,pvf:&Archive,sender:u16,p:&StationaryObjectPacket<10>,now:i32)->Result<bool> {
        let Some(seat)=self.roster.members.iter().position(|v|*v==Some(sender)) else{return Ok(false)};
        let Some(i)=self.monsters.iter().position(|m|Some(m.identity())==p.owner) else{return Ok(false)};
        let m=&self.monsters[i];
        let declared = match (&m.data.vapor,m.spirit_child()) {
            (Some(v),_) => p.data == SummonCircleData::base(v.ints[9].try_into()?,m.team(),self.summon_basis.try_into()?),
            (None,Some((id,level,element)))=> {
                let mut expected=SummonCircleData::base(id,m.team(),level);
                expected[0]=element;
                m.accepts_spirit_circle() && p.data==expected
            }
            (None,None) => m.toy_circle(&p.data,self.summon_basis) || m.native_circle_child(self.summon_basis).is_some_and(|(id, level)| p.data == SummonCircleData::base(id, m.team(), level)),
        };
        if sender==self.local_actor() || m.master()!=Some(sender) || m.acknowledged
            || p.identity[0]!=passive_network(seat as u8) || p.identity[1]==u16::MAX
            || self.has_object(p.identity) || self.summons.retired.contains(&p.identity)
            || !p.direction.horizontal() || p.parameter!=0 || p.index!=SUMMON_CIRCLE || p.position[2]!=0
            || !declared {
            return Ok(false)
        }
        let mut circle=MonsterCircle::generator(pvf,p,sender,now)?;
        if p.data[0]!=0 {
            self.monsters[i].native.spirit_circle=Some((MonsterCircle::spirit_position(p),circle.right));
        }
        circle.generator=None;
        self.summons.circles.push(circle);
        Ok(true)
    }

    /// 6210E0 的状态二先于 15h，逐项核对来源、方向、十字节正文和未完成的波次数量。
    pub fn receive_generator_circle(
        &mut self, pvf: &Archive, world: &ObjectWorld, sender: u16,
        p: &StationaryObjectPacket<10>, now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        let Some(o) = world.instances.iter().find(|o| p.owner == Some(o.local_identity())) else {
            return Ok(false);
        };
        if sender != self.host_actor() || sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8) || p.identity[1] == u16::MAX
            || self.has_object(p.identity) || self.summons.retired.contains(&p.identity)
            || self.summons.circles.iter().filter(|c| c.generator == p.owner).count()
                >= o.generator_wave().unwrap_or(0)
        {
            return Ok(false);
        }
        let Some(packet) = o.mechanism_packet(self.summon_basis, [u16::MAX; 2])? else {
            return Ok(false);
        };
        if generator_packet(&packet, p.identity) != *p {
            return Ok(false);
        }
        self.summons.circles.push(MonsterCircle::generator(pvf, p, sender, now)?);
        Ok(true)
    }

    /// 控制端先建阵，只有已到触发帧的阵才能放行对应的一只怪物。
    pub(super) fn generator_ready(
        &mut self, pvf: &Archive, player: &mut PlayerCharacter, packet: &SummonPacket,
        count: usize, now: i32,
    ) -> Result<bool> {
        let local = self.local_actor();
        let mut waiting = 0;
        for circle in self.summons.circles.iter_mut().filter(|c| c.generator == Some(packet.source)) {
            if circle.advance(now)? {
                circle.generator = None;
                return Ok(true);
            }
            waiting += 1;
        }
        let seat = self.roster.members.iter().position(|v| *v == Some(local))
            .context("missing generator controller")?;
        for _ in waiting..count {
            let id = player.objects.allocate_summon(passive_network(seat as u8), now)?;
            let p = generator_packet(packet, id);
            let circle = MonsterCircle::generator(pvf, &p, local, now)?;
            player.objects.summon_ids.insert(id[1]);
            if self.roster.members.iter().flatten().count() > 1 {
                self.summons.created.push(p.message());
            }
            self.summons.circles.push(circle);
        }
        Ok(false)
    }

    /// 显示用的阵与进入战斗的怪物分开登记，阵本身不参与敌我扫描。
    pub fn monster_circles(&self) -> &[MonsterCircle] {
        &self.summons.circles
    }

    /// 15h 只登记来源 MOB 声明的召唤阵。远端永远等待 16h，不复制本地发射回调。
    pub fn receive_monster_circle(
        &mut self,
        pvf: &Archive,
        sender: u16,
        p: &StationaryObjectPacket<17>,
        data: SummonCircleData,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        let Some(m) = self.monsters.iter().find(|m| Some(m.identity()) == p.owner) else {
            return Ok(false);
        };
        if p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || p.index != SUMMON_CIRCLE
            || p.parameter != 0
            || !p.direction.horizontal()
            || p.data != data.encode()
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || m.master() != Some(sender)
            || m.team() != data.team
            || data.options != SummonOptions::action(data.options.duration, false)
        {
            return Ok(false);
        }
        let Some(source) = m.object_candidate() else {
            return Ok(false);
        };
        let native_circle = m.circle_child(data.index, self.summon_basis)
            && !m.acknowledged && sender != self.local_actor()
            && i32::from(data.level)==self.summon_basis && data.options.duration==m.piper_child_duration(data.index).unwrap_or_default() && p.position[2]==0;
        let declared = native_circle || m
            .data
            .skills
            .iter()
            .filter_map(|s| s.motion.movement.as_ref())
            .any(|program| {
                program.declarations().any(|cmd| match cmd {
                    Command::Summon(s) => {
                        s.declares_circle(source, data, p.position, p.direction.initial_right())
                    }
                    _ => false,
                })
            });
        if !declared {
            return Ok(false);
        }
        if native_circle && m.info.monster_index==1042 {
            self.monsters.iter_mut().find(|m|Some(m.identity())==p.owner).unwrap().install_bishop_aura();
        }
        self.summons.circles.push(MonsterCircle {
            id: p.identity,
            layers: circle_layers(pvf, now)?,
            position: p.position.map(i32::from),
            right: p.direction.initial_right(),
            controller: sender,
            pending: None,
            generator: None,
        });
        Ok(true)
    }

    /// 17h 只回收法阵，已经交付的怪物有独立身份。
    pub fn remove_monster_circle(&mut self, sender: u16, id: [u16; 2]) -> bool {
        let Some(i) = self
            .summons
            .circles
            .iter()
            .position(|c| c.id == id && c.controller == sender)
        else {
            return false;
        };
        self.summons.circles.remove(i);
        true
    }

    /// 独立于动作时钟推进法阵。阵跨招式存在，到达交付帧重新检查来源和控制权。
    pub(super) fn resolve_act_summons(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if self.summons.circles.is_empty()
            && self
                .monsters
                .iter()
                .all(|m| m.act_summons.is_empty() && m.native_summons.is_empty() && m.vapor.circles.is_empty() && !m.native.leaving_seal)
        {
            return Ok(());
        }
        let local = self.local_actor();
        let seat = self
            .roster
            .members
            .iter()
            .position(|v| *v == Some(local))
            .context("missing summon seat")?;
        let net = passive_network(seat as u8);
        let online = self.roster.members.iter().flatten().count() > 1;
        let mut ready = Vec::new();
        for m in &mut self.monsters {
            let native = std::mem::take(&mut m.native_summons);
            for (circle, packet) in native.into_iter().chain(std::mem::take(&mut m.vapor.circles).into_iter().map(|p| (true,p))) {
                if m.master()!=Some(local) || m.acknowledged {continue;}
                let [x,y,_]=packet.monsters[0].position.map(i32::from);
                if !(0..map.columns() as i32 * 16).contains(&x) || !(0..map.rows() as i32 * 12).contains(&y) {continue;}
                if !circle {
                    ready.push(packet);
                    continue;
                }
                let spirit = m.spirit_child();
                if spirit.is_some() && !m.accepts_spirit_circle() {continue;}
                let id=player.objects.allocate_summon(net,now)?;
                player.objects.summon_ids.insert(id[1]);
                let mut p=generator_packet(&packet,id);
                let mut packet=packet;
                if let Some((_,_,element))=spirit {
                    p.data[0]=element;
                    let pos=MonsterCircle::spirit_position(&p);
                    m.native.spirit_circle=Some((pos,p.direction.initial_right()));
                    packet.monsters[0].position=pos;
                }
                let mut circle=MonsterCircle::generator(pvf,&p,local,now)?;
                circle.generator=None;
                circle.pending=Some(packet);
                if online {self.summons.created.push(p.message());}
                self.summons.circles.push(circle);
            }
            if std::mem::take(&mut m.native.leaving_seal)
                && m.master() == Some(local)
                && let Some(packet) = m.seal_packet(map, player)?
            {
                ready.push(packet);
            }
            if m.act_summons.is_empty() {
                continue;
            }
            let inherited = m.inheritance();
            let source = m.identity();
            // 4FAB79 只要求世界及场景仍在；受击回调可先排入召唤，再在同帧扣至零。
            let owns = m.master() == Some(local) && m.active() && !m.acknowledged;
            for s in m.act_summons.drain(..) {
                if !owns
                    || !(0..map.columns() as i32 * 16).contains(&s.position[0])
                    || !(0..map.rows() as i32 * 12).contains(&s.position[1])
                {
                    continue;
                }
                let mut packet = last_action::packet(source, &s)?;
                packet.inherited = inherited;
                if !s.circle {
                    ready.push(packet);
                    continue;
                }
                let id = player.objects.allocate_summon(net, now)?;
                player.objects.summon_ids.insert(id[1]);
                if online {
                    let row = &packet.monsters[0];
                    let data = SummonCircleData {
                        index: row.index,
                        team: packet.team,
                        level: row.level,
                        options: SummonOptions::action(s.duration, false),
                    };
                    self.summons.created.push(
                        StationaryObjectPacket {
                            owner: Some(source),
                            identity: id,
                            index: SUMMON_CIRCLE,
                            parameter: 0,
                            position: row.position,
                            direction: s.right.into(),
                            data: data.encode(),
                        }
                        .message(),
                    );
                }
                self.summons.circles.push(MonsterCircle {
                    id,
                    layers: circle_layers(pvf, now)?,
                    position: s.position,
                    right: s.right,
                    controller: local,
                    pending: Some(packet),
                    generator: None,
                });
            }
        }
        for c in &mut self.summons.circles {
            // 本地生成器由 update_map_summons 推进。长帧越过整个动画时也必须先交付 16h。
            if c.controller == local && c.generator.is_some() {
                continue;
            }
            if c.advance(now)?
                && let Some(mut p) = c.pending.take()
            {
                // 48024 的十字节正文没有继承值。交付时由 4FAD0B 从当前来源读取。
                if let Some(source) = self.monsters.iter().find(|m| m.identity() == p.source)
                    && (source.native_circle_child(self.summon_basis).is_some()
                        || source.info.monster_index==1030
                        || source.circle_child(p.monsters[0].index,self.summon_basis))
                {
                    p.inherited = source.inheritance();
                }
                ready.push(p);
            }
        }
        for p in ready {
            // 945796 → 7C22C0 对未知编号也会进入通用构造。原归档无 MOB 时本地无法
            // 创建实体，结束这次 ACT 请求，不能令其余动作和整房更新失败。收包校验不变。
            if p.monsters.iter().any(|row| !self.monster_resources.paths.contains_key(&u32::from(row.index))) {
                continue;
            }
            if self.monsters.iter().any(|m| {
                m.identity() == p.source
                    && m.active()
                    && !m.acknowledged
                    && m.master() == Some(local)
                    && m.team() == p.team
            }) {
                self.summon(pvf, map, player, p, now)?;
            }
        }
        for c in self
            .summons
            .circles
            .extract_if(.., |c| c.controller == local && c.finished())
        {
            player.objects.summon_ids.remove(&c.id[1]);
            if online {
                self.summons
                    .created
                    .push(DestroyObjectPacket(c.id).message());
            }
        }
        Ok(())
    }
}
