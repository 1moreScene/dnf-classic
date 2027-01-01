//! 50B180、5009D0 和 5086C0 的公共 AI 模式；动作状态与移动模式分别保存。
use crate::global::motion::GetOppositeDirection;
use crate::global::object::IsBoss;
use super::*;
mod goblin;
mod pursuit;

#[derive(Default)]
pub(super) struct Instance {
    pub(super) mode:i32,
    /// CNSpeedControl 的 +70 经 5BB320 换算后的移动倍率增量。
    pub(super) movement_bonus: f32,
    /// 7EFE8A、7EFE96 在基础状态清除速度前保存两轴方向。
    pub(super) jump_direction: [i32; 2],
    pub(super) entered:i32,
    pub(super) pattern:i32,
    /// 495824、495834 写入的 MAP 固定坐标。与 501050 的临时移动起点独立。
    defence:[i32;2],
    origin:[i32;2],
    destination:[i32;2],
    active:bool,
    checked:i32,
    pub(super) due:Option<i32>,
    pub(super) alignment:Option<(i32,i32)>,
    pub(super) crossing_x: i32,
    pub(super) island_command: Option<i32>,
    /// 84C200 在进入模式 5 时写 +304C，84C280 在退避后清除。
    pub(super) kinol_charge: bool,
    /// 84C99D 的 +3050 只在原条件双列同时变化时按倍数调整。
    pub(super) kinol_command_chance: Option<u32>,
    pub(super) pending_goal:Option<[i32;2]>,
    pub(super) object_goal:Option<crate::action::Key>,
    pub(super) night_vision_lit:bool,
    pub(super) traps:Arc<[crate::action::Candidate]>,
}

impl Instance {
    /// 8EED96、49580C…495834 按实际摆放行写入 +25C4、+25C8、+25CC，(0,0) 也是有效值。
    pub(super) fn install_defence(&mut self, position:[i32;2]) {
        self.pattern = 1;
        self.defence = position;
    }

    /// 509027 的模式 25。控制权改变后仍要用最初的接令位置判断十像素停止门。
    pub(super) fn destination_step(&self,here:[i32;2])->[i32;2] {
        destination_axes(self.origin,self.destination,here)
    }

    /// 509062…5090B4 根据接令起点和终点裁掉两轴时触发 +5FC。
    pub(super) fn destination_stopped(&self) -> bool {
        destination_axes(self.origin, self.destination, self.origin) == [0; 2]
    }
    /// 原 +2668 记录即使动作禁派也已消费的检查；时钟由对象 +2624 的相对值提供。
    pub(super) fn tick(&mut self,elapsed:i32,state:u8)->bool {
        if elapsed.wrapping_sub(self.checked)<=333 {return false}
        self.checked=elapsed;
        !matches!(state,3|4|5|8|9)
    }
}

/// 5086C0 只负责选择方向，实际通行与时钟由公共移动消费者完成。
pub(super) fn axes(mode:i32,pattern:i32,boundary:Option<i32>,mut approach:impl FnMut()->[i32;2],
    mut roll:impl FnMut()->u32)->[i32;2] {
    match mode {
        4 if roll()%100<80=>boundary.map_or_else(&mut approach,|x|[x,0]),
        5|7=>approach(),
        // 5092F7 逃跑时边界优先，否则两个轴各自抽取正负方向。
        29=>boundary.map_or_else(||std::array::from_fn(|_|if roll()%2==0{-1}else{1}),|x|[x,0]),
        13 if roll()%100<40 && !matches!(pattern,2|27)=>{
            let x=boundary.unwrap_or_else(||if roll()%2==0{-1}else{1});
            [x,if roll()%2==0{-1}else{1}]
        },
        _=>[0;2],
    }
}

/// 50B180 中本次已接入原类可达模式的基础转移；派生 +60C 在此之后读取新模式。
pub(super) fn base(mode:i32,target:bool,pattern:i32,elapsed:i32)->Option<i32> {
    match mode {
        1 if !target=>Some(15),
        2 if !target=>Some(1),
        4 if !target=>Some(13),
        6|29 if elapsed>=5001=>Some(if target{4}else{13}),
        9|10 if elapsed>10000=>Some(13),
        13|15|17 if pattern==1=>Some(27),
        13|15|17 if pattern==2=>Some(28),
        21 if elapsed>=501=>Some(4),
        27|28 if target=>Some(4),
        _=>None,
    }
}

/// 5065B0 按首个攻击范围的一半形成跟随偏移；它不调用 505E20 寻路，也不制造停止区。
pub(super) fn source_axes(from:[i32;3],to:[i32;3],ranges:[[i32;2];4])->[i32;2] {
    [if from[0].wrapping_add(ranges[0][0]/2)<to[0]{1}else{-1},
     if from[1].wrapping_add(ranges[2][0]/2)<to[1]{1}else{-1}]
}

/// 50B180 首门只在原状态零、无攻击目标且有来源时开放，等于半视野不会进入模式二十四。
pub(super) fn source_follow(mode:i32,state:u8,target:bool,sight:i32,distance:Option<i32>)->bool {
    !target && state==0 && mode!=24
        && distance.is_some_and(|d|f64::from(sight)*0.5<f64::from(d))
}

/// 5086C0 的模式25以当前点选方向，但十像素停止门比较保存的起点与终点。
pub(super) fn destination_axes(origin:[i32;2],goal:[i32;2],here:[i32;2])->[i32;2] {
    std::array::from_fn(|i|if crate::global::math::Abs(origin[i].wrapping_sub(goal[i]))<11 {0}
        else if here[i]<goal[i] {1}else{-1})
}

impl Monster {
    /// 505BE2、505BF0 分派通知 8 和 9。延时从本次通知起算，不能覆盖先前已登记的回调。
    pub(super) fn enter_timed_mode_16(&mut self, now: i32, delay: i32) -> Result<()> {
        self.change_native_ai_mode(16, now)?;
        self.notification_events.schedule(now, delay, 9);
        Ok(())
    }

    /// 500F50 的 (-1,-1) 分支按当前目标保存退避终点与起点。死亡入口的请求不得把状态 5 改回待机。
    pub(super) fn retreat_from(&mut self, goal: [i32; 3], now: i32) -> Result<()> {
        let [x, y, _] = self.position();
        self.native_ai_mode.destination = [
            x + if x < goal[0] { -300 } else { 300 },
            y + if y < goal[1] { 50 } else { -50 },
        ];
        self.native_ai_mode.origin = [x, y];
        if self.state == State::Down {
            self.set_mode_clock(6, now);
            Ok(())
        } else {
            self.change_native_ai_mode(6, now)
        }
    }

    /// 5089ED 到 508AE5 逐轴判断是否越过终点。目标消失或者两轴都停止，进入模式 13。
    pub(super) fn retreat_axes(&mut self, now: i32) -> Result<[i32; 2]> {
        let point = self.position();
        let step = std::array::from_fn(|axis| {
            if self.control.target.is_none() {
                return 0;
            }
            let goal = self.native_ai_mode.destination[axis];
            let origin = self.native_ai_mode.origin[axis];
            if origin < goal && point[axis] < goal {
                1
            } else if origin > goal && point[axis] > goal {
                -1
            } else {
                0
            }
        });
        if step == [0; 2] {
            self.change_native_ai_mode(13, now)?;
        }
        Ok(step)
    }

    /// 50194F、509062…5090B4 仅在重新选方向且接令时两个轴都被裁掉时调用 +5FC。
    pub(super) fn destination_callback_due(&self, now: i32) -> bool {
        self.native_ai_mode.mode == 25
            && self.pending_walk(now).is_none()
            && self.native_ai_mode.destination_stopped()
    }

    /// 501050 (+648) 同时保存目标与当前起点，再通过公共模式切换进入25。
    pub(super) fn set_native_ai_destination(&mut self,goal:[i32;2],now:i32)->Result<()> {
        self.native_ai_mode.destination=goal;
        self.native_ai_mode.origin=self.position()[..2].try_into().unwrap();
        self.change_native_ai_mode(25,now)
    }
    /// 5018D5…501942 严格超过三百三十三毫秒才检查，禁止动作仍推进检查时钟。
    pub(super) fn tick_native_ai_mode(&mut self,now:i32) {
        self.native_ai_mode.due=None;
        let state=self.state_packet().state;
        if self.native_ai_mode.tick(now.wrapping_sub(self.created),state) {self.native_ai_mode.due=Some(now);}
    }

    /// 本次调度门可供各原生派生 +60C 共用，不由绘制帧率额外消耗随机数。
    pub(super) fn native_ai_mode_due(&self,now:i32)->bool {self.native_ai_mode.due==Some(now)}

    /// 84A161…84A196 初始化哥布林的 +2460，派生构造可覆盖其中一项。
    fn mode_move_speed(&self, mode: i32) -> i32 {
        if !native_rtti::goblin_goblin(self.info.monster_index) {
            return 0;
        }
        match mode {
            4 => 100,
            5 => 350,
            7 if self.ivan() => self.ivan_pursuit_speed(),
            6 | 7 => 500,
            13 => -30,
            _ => 0,
        }
    }

    /// 5009D0 的模式字段和 507A68 时钟在收包、派生动作以及常规思考时共用。
    pub(super) fn set_mode_clock(&mut self,mode:i32,now:i32) {
        self.retry_goblin_alert();
        let old=self.native_ai_mode.mode;
        if matches!(old,9|10) {self.alert_rates(false);}
        self.native_ai_mode.mode=mode;
        self.native_ai_mode.entered=now;
        // 50C069 撤旧值，507D8F 覆写同一附加对象。5BB33D 的单精度结果只加一次。
        self.native_ai_mode.movement_bonus =
            (f64::from(self.mode_move_speed(mode)) * f64::from(0.001_f32)) as f32;
        if matches!(mode,9|10) {self.alert_rates(true);}
    }

    /// 5009D0 分别调用旧模式离开和新模式进入，再强制重选方向；14/15 使用原状态请求。
    pub(super) fn change_native_ai_mode(&mut self,mode:i32,now:i32)->Result<()> {
        // 临时受令模式结束后继续走该怪物原先的派生更新路径。
        if !matches!(mode,9..=11) && !matches!(self.native_ai_mode.mode,9..=11) {
            self.native_ai_mode.active=true;
        }
        if self.native_ai_mode.mode==14 {self.switch(State::Waiting,now)?;}
        let previous=self.native_ai_mode.mode;
        if previous==2 {self.native_ai_mode.alignment=None;}
        self.set_mode_clock(mode,now);
        self.frenzy_mode_changed(previous,mode);
        if mode==14 {self.switch(State::Sitting,now)?;}
        if mode==15 {self.switch(State::Waiting,now)?;}
        self.control.heading=None;
        Ok(())
    }

    /// 50B180 只做基础模式转移，具体怪物的 +60C 策略随后继续读取同一实例字段。
    pub(super) fn advance_native_ai_mode_base(&mut self,target:bool,now:i32)->Result<()> {
        self.native_ai_mode.active=true;
        let distance=self.native_active_source().map(|s|crate::global::motion::GetDistanceObject(self.position(),s.position, false));
        if self.rx78.is_none() && source_follow(self.native_ai_mode.mode,self.state_packet().state,target,self.sight.unwrap_or(0),distance) {
            return self.change_native_ai_mode(24,now)
        }
        if let Some(mode)=base(self.native_ai_mode.mode,target,self.native_ai_mode.pattern,
            now.wrapping_sub(self.native_ai_mode.entered)) {self.change_native_ai_mode(mode,now)?;}
        Ok(())
    }

    /// 500D20 按普通/领主标志初始化；其显式局部随机返回被丢弃，不改共享全局序列。
    pub(super) fn initialize_native_ai_mode(&mut self, now: i32) -> Result<()> {
        self.change_native_ai_mode(
            if IsBoss(self.info.monster_type) {
                15
            } else {
                13
            },
            now,
        )
    }

    /// 501A10 只改变横轴，地图最右边界取原图宽；边界内保留调用者的停止输入。
    fn native_boundary_direction(&self,map:&CNRDMap)->Option<i32> {
        let x=self.position()[0];
        if x<80 {Some(1)} else if map.columns() as i32*16-80<x {Some(-1)} else {None}
    }

    /// 501590 写入的 +242C 为 Active 来源，Passive 来源不能作为该跟随指针，注销对象也不再可查。
    fn native_active_source(&self)->Option<crate::action::Candidate> {
        // 834A85 把选中的载具放进跟随指针，不更改 16h 的召唤归属。
        let source=self.native.follow.or_else(|| self.source())?;
        self.vapor.scene.iter().find(|c|c.network==Some(source) && c.alive
            && matches!(c.kind,crate::action::Kind::Character(_)|crate::action::Kind::Apc|crate::action::Kind::Monster(_))).copied()
    }

    /// 5DA180 主动跟随即使已经锁敌也检查半视野。模式 24 继续用公共 5086C0 走向活动来源。
    pub(super) fn mage_summon_mode(&mut self,now:i32)->Result<()> {
        let id=self.info.monster_index;
        if self.summon.is_none() || !summoner::mage_monster(id) {return Ok(())}
        if let Some(owner)=self.summoner_follow(now)
            && self.native_ai_mode.mode!=24 && self.state_packet().state==0
            && self.native_active_source().is_some_and(|c|c.network==Some(owner) && self.outside_source_distance(c.position)) {
            self.change_native_ai_mode(24,now)?;
        }
        // 825060 的火精灵已经有独立狂暴、诱饵分派，不能再跑一次公共基础转移。
        if !self.native_ai_mode_due(now) || self.data.ador.is_some() || id==903 || native_rtti::ai_mode_callback(id)==0x849A20 {return Ok(())}
        let target=self.control.target.is_some();
        self.advance_native_ai_mode_base(target,now)?;
        let pursue=matches!(id,901|902|904);
        // 80B700、83AFD0、7F3420 用 5；普通精灵、7D1DA0 及 860280 用 4。
        match self.native_ai_mode.mode {
            0=>self.initialize_native_ai_mode(now),
            4|5 if !target=>self.change_native_ai_mode(13,now),
            4 if pursue=>self.change_native_ai_mode(5,now),
            13..=15 if target=>self.change_native_ai_mode(if pursue {5}else{4},now),
            _=>Ok(()),
        }
    }

    /// 50B1D3/508F23 以原视野的一半和对象公共平面距离作严格比较。
    fn outside_source_distance(&self,source:[i32;3])->bool {
        f64::from(self.sight.unwrap_or(0))*0.5<f64::from(crate::global::motion::GetDistanceObject(self.position(),source, false))
    }

    /// 50634B 只在寻路目标为敌方时比较好战性，500990 豁免的模式不取随机数。
    pub(super) fn approach_step(&self, mode: i32, step: [i32; 2], mut roll: impl FnMut() -> u32) -> [i32; 2] {
        if Self::target_mode_exempt(mode) { return step; }
        let Some(target) = self.control.target.and_then(|key| self.vapor.scene.iter().find(|c| c.key == key)) else {
            return step;
        };
        let Some(team) = target.team else { return step; };
        let flags = if matches!(target.kind, crate::action::Kind::Character(_) | crate::action::Kind::Apc) { 0x111 } else { 0 };
        if crate::combat::relation::EnemyRelationContext::dungeon(
            self.team().into(), team, self.confused(), false, flags)
            && (roll() % 100) as i32 >= self.warlike.wrapping_add(self.condition_warlike).wrapping_add(self.behavior_bonus().0) {
            step.map(|axis| -axis)
        } else { step }
    }

    /// 5086C0 的 4/5/13/14/15 消费者复用公共寻路、方向时钟、逐轴概率和实际通行。
    pub(super) fn native_mode_walk(&mut self,map:&CNRDMap,target:Option<[i32;3]>,now:i32,
        mut roll:impl FnMut()->u32)->Result<Walk> {
        // 80A070 的 +300C 切断 +6B8 → 501C80 的新方向命令，不清除原有物理轴。
        if self.soldier_legs_broken() || self.zepplin_blocks_walk() || now.wrapping_sub(self.created)<=0 {return Ok(Walk::Direction([0;2]))}
        // 50DF12…50DFB8 即使 +2440 还未到期，已到达的轴也必须停下。
        // 5016A0 和 5091BA 使用两轴相等，不检查距离阈值。
        if self.native_ai_mode.mode == 27 && self.native_ai_mode.pattern == 1 {
            let [x,y,_] = self.position();
            let goal = self.native_ai_mode.defence;
            if [x,y] == goal {
                self.change_native_ai_mode(15, now)?;
                return Ok(Walk::Direction([0;2]));
            }
            if let Some(Walk::Direction(mut step)) = self.pending_walk(now) {
                if x == goal[0] {step[0] = 0;}
                if y == goal[1] {step[1] = 0;}
                self.redirect_walk(step);
                return Ok(Walk::Direction(step));
            }
        }
        if let Some(walk)=self.pending_walk(now) {return Ok(walk)}
        let mode=self.native_ai_mode.mode;
        let eye=native_rtti::evil_eye(self.info.monster_index);
        let spider=native_rtti::spider_jump(self.info.monster_index);
        let mut approached = false;
        let step=match mode {
            // 7F154A 只有 4、5、9、13、24 五个入口。9 与 5 共用 505E20。
            9 if spider => target.map_or([0;2],|p| {approached=true; self.approach_direction(map,p)}),
            13 if spider => axes(13,0,self.native_boundary_direction(map),||[0;2],&mut roll),
            _ if spider && !matches!(mode,4|5|24) => [0;2],
            1=> match self.native_boundary_direction(map) {
                Some(x)=>[x,0],
                None if roll()%100<30=>target.map_or([0;2],|p| {approached = true; self.approach_direction(map,p)}),
                None=>[0;2],
            },
            2|10 if target.is_some()=>self.alignment_step(target.unwrap()),
            3 if target.is_some() => self.ranged_retreat(target.unwrap()[0],map.columns() as i32*16),
            6=>self.retreat_axes(now)?,
            8 if self.dragon.is_some()=>target.map_or([0;2],|p|self.approach_direction(map,p)),
            9 if eye => target.map_or([0;2],|p| {approached = true; self.approach_direction(map,p)}),
            9=>target.map_or([0;2],|p| self.approach_direction(map,p)),
            11=>target.map_or([0;2],|p| [if self.position()[0]<p[0] {1} else {-1},0]),
            23 if self.rx78.is_some()=>[if self.right {1} else {-1},0],
            // 7CBE37 反转的是 +E8 当前运动方向，原地受阻时仍为 4。
            21 if self.rx78.is_some() => {
                let [x, _] = crate::character::ground_motion::ground_velocity_directions(
                    self.walking_velocity,
                );
                let dx = match GetOppositeDirection(x) {
                    MovementDirection::Right => {
                        self.right = true;
                        1
                    }
                    MovementDirection::Left => {
                        self.right = false;
                        -1
                    }
                    _ => 0,
                };
                [dx,if roll()%2==0 {1} else {-1}]
            },

            25=>{
                let here=self.position();
                let axes=self.native_ai_mode.destination_step([here[0],here[1]]);
                if axes==[0;2] {self.initialize_native_ai_mode(now)?;}
                axes
            },
            24=>{
                if let Some(source)=self.native_active_source().filter(|c|self.outside_source_distance(c.position)) {
                    self.data.attack_kinds.first().map_or([0;2],|k|source_axes(self.position(),source.position,k.ranges))
                } else {self.change_native_ai_mode(13,now)?;[0;2]}
            },
            // 86D710 的模式 13 只把心脏交给 5065B0，不改攻击目标或召唤归属。
            13 if self.cold.as_ref().is_some_and(|s|s.goal.is_some())=>{
                let point=self.cold.as_ref().unwrap().goal.unwrap();
                self.data.attack_kinds.first().map_or([0;2],|k|source_axes(self.position(),point,k.ranges))
            },
            // 5091E2…509226 以脚本坐标比较运动方向，50DF25、50DF4D 逐轴停步。
            27 => {
                let here = self.position();
                let goal = self.native_ai_mode.defence;
                std::array::from_fn(|i| goal[i].wrapping_sub(here[i]).signum())
            },
            _=>axes(mode,self.native_ai_mode.pattern,self.native_boundary_direction(map),
                ||target.map_or([0;2],|goal| {approached = true; self.approach_direction(map,goal)}),&mut roll),
        };
        let step = if approached { self.approach_step(mode, step, &mut roll) } else { step };
        let clock=match self.native_ai_mode.mode {4=>walking::Mode::Approach,5|7=>walking::Mode::Pursue,
            mode=>walking::Mode::Native(mode)};
        Ok(self.choose_walk(clock,step,now,roll))
    }

    /// 原策略切换使公共 tracking_walk 选择实际 AI 模式，未使用该模式链的怪物沿原路径运行。
    pub(super) fn has_native_ai_mode(&self)->bool {
        self.native_ai_mode.active || self.uses_pursuit() || self.info.monster_index==1086 || self.piper.is_some() || island_goblin::ranged(self.info.monster_index) || native_rtti::evil_eye(self.info.monster_index) || matches!(self.native_ai_mode.mode,9..=11) || self.underfoot_mode()
            || self.data.ador.is_some()
            || ghoul_goliath::Class::load(self.info.monster_index).is_some()
    }
}
