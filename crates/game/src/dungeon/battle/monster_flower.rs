//! CNMonsterFlower：7D4470 重置发射标志，7D40B0 在共享更新器前检查已经推进的主体帧。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, WarningData,
};

pub(super) struct Parameters {
    gas: Arc<crate::passive_object::ObjectDefinition>,
    gas_level: i32,
    bug: Projectile,
    levels: [i32; 3],
}

#[derive(Default)]
pub(super) struct Instance {
    armed: u8,
    transform_at: Option<i32>,
    transforming: bool,
}

impl Parameters {
    /// 7BC640 的三个登记共用原类；普通工厂第三项为零，16 的 factory_argument 可另行开放变换。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Arc<Self>>> {
        if !matches!(id, 903 | 905 | 55025) {
            return Ok(None);
        }
        let data = mob.field("[int data]")?;
        // 43E640 对不存在的 int data 项返回零；905 只声明四项。
        let get = |i| {
            data.values
                .get(i)
                .map(|_| data.integer(i))
                .transpose()
                .map(|v| v.unwrap_or(0))
        };
        Ok(Some(Arc::new(Self {
            gas: Arc::new(crate::passive_object::ObjectDefinition::load(pvf, 48021)?),
            gas_level: get(0)?,
            bug: Projectile::load(
                pvf,
                get(3)?.try_into()?,
                "monster/monsterflower/particle/poisonbug.ptl",
            )?,
            levels: [get(4)?, get(5)?, get(6)?],
        })))
    }

    /// 7D4340 的首个比较跳到下一条指令，EBX 只能是 0/1；保留原二、三招的关闭门。
    pub(super) fn enabled(&self, level: i32, slot: usize) -> bool {
        level <= 0
            || level >= self.levels[2]
            || match slot {
                1 => level >= self.levels[1],
                2 => false,
                _ => true,
            }
    }
}

impl Monster {
    /// 945796 把 16 的 factory_argument 交原工厂；7D3E10 只在有符号正值时启动独立变换时钟。
    pub(super) fn install_native_factory_argument(&mut self,argument:u32,now:i32)->bool {
        if self.data.nen_flower.is_some(){return true;}
        if self.info.monster_index==crate::jobs::fighter::illusion::BOMB {
            let Ok(rank)=i32::try_from(argument) else {return false;};
            self.illusion_rank=rank;
            return rank>0;
        }
        if matches!(self.info.monster_index,50080..=50083) {
            if argument>=6{return false;}
            self.cold.as_mut().unwrap().trait_index=Some(argument);
            return true;
        }
        if self.data.doll.is_some() {
            if argument>3{return false;}
            self.doll.grade=argument;
            return true;
        }
        if self.data.flower.is_some() {
            self.flower.transform_at=((argument as i32)>0).then(||now.wrapping_add(argument as i32));
            return true;
        }
        argument==0
    }

    /// 7D40B0 的计时门在控制者派生更新开放，暂停期间不越过整个对象更新器提前回调。
    pub(super) fn check_flower_transformation(&mut self,controller:bool,now:i32) {
        if controller && !self.acknowledged
            && self.flower.transform_at.is_some_and(|at|now.wrapping_sub(at)>=0) {
            self.flower.transforming=true;
        }
    }

    /// 原定时变换只声明同队伍、原等级、地面位置的 CNMistylime，不接受额外跳出或 options 数据。
    pub(super) fn permits_flower_transformation(&self,p:&dnf_protocol::peer::SummonPacket)->bool {
        let [row]=p.monsters.as_slice() else {return false};
        if self.acknowledged || self.flower.transform_at.is_none() || row.position[2]!=0 {return false}
        let Ok(mut expected)=crate::passive_object::native_summon_packet(self.identity(),1060,self.team(),
            self.info.monster_level,row.position.map(i32::from),row.direction!=0,self.inheritance(),0) else {return false};
        expected.monsters[0].identity=row.identity;*p==expected
    }

    /// 每个攻击原槽只重置自己的标志，受击或待机不额外恢复已经发射的对象。
    pub(super) fn enter_flower(&mut self) {
        if self.data.flower.is_none() {
            return;
        }
        if let State::Attack(i) = self.state {
            self.flower.armed |= match self.data.skills[i].index {
                0 => 1,
                1 => 2,
                2 => 12,
                _ => 0,
            };
        }
    }

    /// 原 7D40B0 先执行派生帧门，再调用 50D200；掉帧只消费一次各自的阈值。
    pub(super) fn advance_flower(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let Some(p) = self.data.flower.clone() else {
            return Ok(());
        };
        if self.hp <= 0 || self.acknowledged {
            return Ok(());
        }
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or(0);
        let slot = self.data.skills[i].index;
        if slot == 0 && frame > 3 && self.flower.armed & 1 != 0 {
            self.flower.armed &= !1;
            self.native.sounds.push("TRAP_GRASS_UP");
        }
        if !party.controller {
            return Ok(());
        }
        self.objects
            .install_native_scene(self.identity(), self.objects.snapshot());
        self.objects
            .install_monster_source(self.instance_candidate(), if self.vapor.scene.is_empty(){player.objects.action_scene()}else{&self.vapor.scene});
        if slot == 1 && frame > 1 && self.flower.armed & 2 != 0 {
            self.flower.armed &= !2;
            // 7D3E40 没有目标也会消费本次标志；目标的 Z 不参与预警坐标。
            if let Some(target) = self
                .control
                .target
                .and_then(|key| self.objects.action_scene().iter().find(|t| t.key == key))
            {
                let [x, y, _] = target.position;
                self.native.lotus.push(WarningData {
                    index: 30351,
                    level: 0,
                    position: [x as i16, y as i16, 0],
                    direction: u8::from(self.right),
                    speed: 100,
                });
            }
        }
        if slot == 2 && frame > 2 && self.flower.armed & 4 != 0 {
            self.flower.armed &= !4;
            let [x, y, z] = self.position();
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                p.gas.clone(),
                [x + if self.right { 100 } else { -100 }, y + 1, z],
                self.right.into(),
                p.gas_level,
                false,
            )?;
        }
        if slot == 2 && frame > 3 && self.flower.armed & 8 != 0 {
            self.flower.armed &= !8;
            let [x, y, z] = self.position();
            self.native_moving(
                player,
                party,
                now,
                &p.bug,
                [x, y, z + 50],
                self.right,
                i32::from(self.right),
            )?;
        }
        Ok(())
    }
}

impl Battle {
    /// 原 7D40B0 先创建 1060，再走 50B870 的频道外立即注销；保留一次来源，避免掉落或倒地延迟。
    pub(super) fn resolve_flower_transformations(&mut self,pvf:&Archive,map:&CNRDMap,player:&mut PlayerCharacter,now:i32)->Result<()> {
        let local=self.local_actor();
        let mut requests=Vec::new();
        for m in &self.monsters {
            if m.flower.transforming && !m.acknowledged && m.master()==Some(local) {
                let [x,y,_]=m.position();
                requests.push(crate::passive_object::native_summon_packet(m.identity(),1060,m.team(),m.info.monster_level,
                    [x,y,0],m.right,m.inheritance(),0)?);
            }
        }
        for packet in requests {
            let source=packet.source;
            self.summon(pvf,map,player,packet,now)?;
            let m=self.monsters.iter_mut().find(|m|m.identity()==source).context("missing transformed flower")?;
            m.flower.transforming=false;m.flower.transform_at=None;
            if !m.is_map_monster() {
                m.retire_immediately(now)?;
                if self.roster.members.iter().flatten().count()>1 {
                    self.summons.removed.push(dnf_protocol::peer::DestroyObjectPacket(source).message());
                }
            } else {m.request_act_destroy(now)?;}
        }
        Ok(())
    }

    /// 15 可先于本帧 05 到达；按固定原类、控制席位、模板、创建参数与唯一身份验收。
    pub fn receive_flower_gas(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 48021 || !self.monsters.iter().any(|m| Some(m.identity()) == p.owner && m.data.flower.is_some()) {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || !p.direction.horizontal()
        {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.data.flower.is_some()
        }) else {
            return Ok(None);
        };
        let source = m.data.flower.as_ref().unwrap();
        if p.parameter != source.gas_level {
            return Ok(Some(false));
        }
        let def = source.gas.clone();
        let owner = m.identity();
        let attack = m.attack_values();
        m.objects
            .install_native_scene(m.identity(), m.objects.snapshot());
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = m.objects.create_at_level(
            def,
            p.position.map(f32::from),
            p.direction.initial_right(),
            now,
            p.parameter,
        );
        m.objects.remote = remote;
        result?;
        let o = m
            .objects
            .instances
            .last_mut()
            .context("missing flower gas")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        Ok(Some(true))
    }

    /// 原毒虫使用完整 103 字节 PTL 运动块，参数为本次固定左右；不重复掷方向或补造轨迹。
    pub fn receive_flower_bug(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30349 | 30350) {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
            || p.parameter != i32::from(p.motion.right)
        {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.data.flower.is_some()
        }) else {
            return Ok(Some(false));
        };
        let source = m.data.flower.as_ref().unwrap();
        let bug = source.bug.clone();
        if bug.definition.index != u32::from(p.index)
            || bug.movement(p.motion.position, p.motion.right, bug.initial_yaw()?)? != p.motion
        {
            return Ok(Some(false));
        }
        let owner = m.identity();
        let attack = m.attack_values();
        m.objects.install_native_scene(owner, m.objects.snapshot());
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let handle = bug
            .fire_at_level(
                &mut m.objects,
                now,
                p.motion.position,
                p.motion.right,
                bug.lifetime().unwrap_or(-1),
                [i32::from(bug.initial_yaw()?), bug.pitch()],
                p.parameter,
            )
            .map(|o| o.id);
        m.objects.remote = remote;
        let handle = handle?;
        let o = m
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == handle)
            .context("missing flower bug")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        Ok(Some(true))
    }
}
