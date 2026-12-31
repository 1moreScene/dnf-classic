//! DDD05C 的 CNChangeWeaponColor。颜色作用于当前武器附加层，不修改角色原 ANI。
use crate::global::motion::GetUniformVelocity;
use crate::animation::triangle_phase;

#[derive(Clone,Copy,Debug)]
pub struct WeaponColorPhase {
    pub effect:i16,
    pub blend:bool,
    pub colors:[u32;2],
    pub duration:i32,
    pub triangle:bool,
}
impl WeaponColorPhase {
    /// 5B6790 按 ARGB 的每个字节分别插值，浮点结果通过 C5C294 向零截断。
    fn sample(self, elapsed: i32) -> [u8; 4] {
        let time = if self.triangle && self.duration > 0 {
            triangle_phase(elapsed.max(0) as u64, self.duration as u64).unwrap_or(0) as i32
        } else {
            elapsed
        };
        let bytes = std::array::from_fn::<_, 4, _>(|i| {
            let low = ((self.colors[0] >> (i * 8)) & 255) as f32;
            let high = ((self.colors[1] >> (i * 8)) & 255) as f32;
            if self.duration == 0 {
                low as u8
            } else {
                GetUniformVelocity(low, high, time, self.duration) as u8
            }
        });
        [bytes[2],bytes[1],bytes[0],bytes[3]]
    }
}

#[derive(Clone,Debug)]
pub struct CNChangeWeaponColor {
    pub skill:i32,
    pub start:i32,
    pub duration:i32,
    pub weapon_types:Vec<i32>,
    /// DE4A84 的 +98 只用 AD79D0 写入透明度，DDD05C 另绘覆盖层。
    pub alpha_only:bool,
    pub first:WeaponColorPhase,
    pub second:WeaponColorPhase,
    pub change_at:i32,
}
impl CNChangeWeaponColor {
    /// 761464 传入纯白两端与同一段时长，5B6790 仍按四个通道采样。
    pub fn fade_in(skill:i32,start:i32,duration:i32)->Self {
        let phase=WeaponColorPhase {
            effect:0,blend:true,colors:[0x00ffffff,u32::MAX],duration,triangle:true,
        };
        Self {skill,start,duration,weapon_types:Vec::new(),alpha_only:true,
            first:phase,second:phase,change_at:-1}
    }

    /// 578EA0 先处理持续期限，再按 5B6790 复查当前武器子类型。
    pub fn active(&self,now:i32)->bool {let elapsed=now.wrapping_sub(self.start);elapsed>=0 && (self.duration==0 || elapsed<self.duration)}
    /// 5B6640 每次按当前主体和当前第九槽重建武器层集合；这里只返回该层集合的颜色。
    pub fn color(&self,now:i32,weapon:i32)->Option<(i16,[u8;4])> {
        self.render(now,weapon).map(|(effect,color,_)|(effect,color))
    }
    /// 5B65F0 将原 +74/+90 单色开关交给 AD5DA0；关闭时保留纹理明暗并调制 ARGB。
    pub fn render(&self,now:i32,weapon:i32)->Option<(i16,[u8;4],bool)> {
        if self.alpha_only {return None;}
        self.sample(now,weapon)
    }
    /// 77BF70 的掩码为 FF000000，保留武器每层的原色与图形效果。
    pub fn alpha(&self,now:i32,weapon:i32)->Option<u8> {
        if !self.alpha_only {return None;}
        self.sample(now,weapon).map(|(_,color,_)|color[3])
    }
    /// 5B680B 共用的阶段选择与按武器类型筛选。
    fn sample(&self,now:i32,weapon:i32)->Option<(i16,[u8;4],bool)> {
        if !self.active(now) || !self.weapon_types.is_empty() && !self.weapon_types.contains(&weapon) {return None;}
        let elapsed=now.wrapping_sub(self.start);
        let (phase,time)=if self.change_at==-1 || elapsed<self.change_at {(self.first,elapsed)}else{(self.second,elapsed.wrapping_sub(self.change_at))};
        Some((phase.effect,phase.sample(time),phase.blend))
    }
}
