//! 4FBCE0 → 4A15D0 → 4A0F60 的普通角色命中画面。坐标只取自接收后的接触框。
use crate::{
    attack::AttackInfo, character::movement::MovementDirection, collision::CollisionBox,
    numeric::truncate_i32,
};

/// 54BDA0 的三项图片事件。按受击实例保存，计分、HP 和随机序列均不依赖显示。
#[derive(Default, Debug)]
pub struct HitLabels {
    counter: Option<i32>,
    back: Option<i32>,
    overkill: Option<i32>,
}

impl HitLabels {
    /// 4FA325..4FA394 的两个判断相互独立。只在非 STUCK 分支、受击反应前调用。
    pub fn hit(&mut self, now: i32, back: bool, counter: bool) {
        if back {
            self.back = Some(now);
        }
        if counter {
            self.counter = Some(now);
        }
    }

    /// 4BE149 复用控制端钳制前的过量击杀判定，保留同一击产生的其他图片。
    pub fn overkill(&mut self, now: i32) {
        self.overkill = Some(now);
    }

    /// 远端只在 14 确认致死时恢复钳制前的请求，排除主击致死后的纯显示追加段。
    pub fn received_damage(
        &mut self,
        now: i32,
        p: &dnf_protocol::peer::HpDamagePacket,
        maximum: i32,
    ) {
        if p.hp == 0
            && p.applied > 0
            && p.damage > p.applied
            && crate::character::hp::fatal_overkill(p.applied, p.applied - p.damage, maximum)
        {
            self.overkill(now);
        }
    }

    /// 54B540 按破招、背击、过量击杀的顺序消费三个独立计时器。
    pub fn ages(&self, now: i32) -> [Option<i32>; 3] {
        [self.counter, self.back, self.overkill].map(|start| {
            start
                .map(|t| now.wrapping_sub(t))
                .filter(|age| (0..900).contains(age))
        })
    }
}

/// 4FBF64 与 4A0FCE 逐位判断。每行内部及行间顺序都是附加动画的安装顺序。
const ELEMENT_LAYERS: [(u16, &[&str]); 5] = [
    (
        0x20,
        &[
            "common/hiteffect/animation/elementalhiteffect/fire_bg.ani",
            "common/hiteffect/animation/elementalhiteffect/fire_normal.ani",
        ],
    ),
    (
        0x40,
        &[
            "common/hiteffect/animation/elementalhiteffect/water_bg.ani",
            "common/hiteffect/animation/elementalhiteffect/water_glow.ani",
            "common/hiteffect/animation/elementalhiteffect/water_normal.ani",
        ],
    ),
    (
        0x80,
        &[
            "common/hiteffect/animation/elementalhiteffect/dark_bg.ani",
            "common/hiteffect/animation/elementalhiteffect/dark_glow.ani",
            "common/hiteffect/animation/elementalhiteffect/dark_normal.ani",
        ],
    ),
    (
        0x100,
        &[
            "common/hiteffect/animation/elementalhiteffect/light_bg.ani",
            "common/hiteffect/animation/elementalhiteffect/light_normal.ani",
        ],
    ),
    (
        0x200,
        &["common/hiteffect/animation/elementalhiteffect/none_normal.ani"],
    ),
];

#[derive(Debug, Clone)]
pub struct HitEffect {
    pub position: [i32; 3],
    pub mirrored: bool,
    pub element_mask: u16,
    pub paths: [Option<&'static str>; 2],
}
impl HitEffect {
    const STUCK: &str = "common/hiteffect/animation/stuck.ani";
    const SPARK: &str = "character/swordman/effect/animation/guard/spark.ani";

    /// 4FE923、4FBFA4 共用接触框的 X/Z 中心与目标脚下的 Y。
    fn center(contact: CollisionBox, y: i32) -> [i32; 3] {
        let center = |axis: usize| {
            truncate_i32(f64::from(contact.origin[axis]) + f64::from(contact.size[axis] * 0.5))
        };
        [center(0), y, center(2)]
    }

    /// 4FE900 在 STUCK 回调中依次创建火花和文字，不附带元素、血花或普通打击。
    pub fn stuck(contact: CollisionBox, y: i32, direction: MovementDirection) -> Self {
        Self {
            position: Self::center(contact, y),
            mirrored: direction == MovementDirection::Right,
            element_mask: 0,
            paths: [Some(Self::SPARK), Some(Self::STUCK)],
        }
    }

    /// 4FEAC9 文字在火花上方 30 像素，只有火花继承打击方向。
    pub fn placement(&self, path: &str) -> ([i32; 3], bool) {
        let [x, y, z] = self.position;
        if path == Self::STUCK {
            ([x, y, z.wrapping_add(30)], false)
        } else {
            (self.position, self.mirrored)
        }
    }

    /// 客户端按需挂载两层 ANI 对应的 IMG。
    pub fn is_stuck(&self) -> bool {
        self.paths[1] == Some(Self::STUCK)
    }

    /// 预载与实际击中共用一份原版路径表，空属性魔法也包含在内。
    pub fn elemental_animations() -> impl Iterator<Item = &'static str> {
        ELEMENT_LAYERS
            .iter()
            .flat_map(|(_, paths)| paths.iter().copied())
    }

    /// 4A0FCE..4A1433 先铺元素再画普通打击及血花，批量命中不逐层分配字符串。
    pub fn layers(&self) -> impl Iterator<Item = &'static str> + '_ {
        ELEMENT_LAYERS
            .iter()
            .filter(|(bit, _)| self.element_mask & bit != 0)
            .flat_map(|(_, paths)| paths.iter().copied())
            .chain(self.paths.into_iter().flatten())
    }

    /// 4FBF3A 的空树分支只对非自定义的魔法攻击安装无属性动画。
    fn elements(attack: &AttackInfo) -> u16 {
        if attack.elemental_properties.is_empty()
            && attack.attack_type == 1
            && attack.hit_attack_type != 3
        {
            return 0x200;
        }
        attack
            .elemental_properties
            .iter()
            .filter(|&&id| (0..4).contains(&id))
            .fold(0, |mask, &id| mask | ELEMENT_LAYERS[id as usize].0)
    }

    /// 4FBFA4 的 X/Z 中心与目标地面 Y 在命中时固定，后续浮空不再拖动特效。
    pub fn normal(
        attack: &AttackInfo,
        contact: CollisionBox,
        y: i32,
        direction: MovementDirection,
        custom: Option<&'static str>,
        large: bool,
    ) -> Self {
        let position = Self::center(contact, y);
        let primary = match (attack.hit_attack_type, large, attack.attack_direction) {
            (0, true, _) => Some("common/hiteffect/animation/knocklarge.ani"),
            (0, false, _) => Some("common/hiteffect/animation/knocksmall.ani"),
            (1, true, 0) => Some("common/hiteffect/animation/slashlarge3.ani"),
            (1, true, 1) => Some("common/hiteffect/animation/slashlarge2.ani"),
            (1, true, _) => Some("common/hiteffect/animation/slashlarge1.ani"),
            (1, false, 0) => Some("common/hiteffect/animation/slashsmall3.ani"),
            (1, false, 1) => Some("common/hiteffect/animation/slashsmall2.ani"),
            (1, false, _) => Some("common/hiteffect/animation/slashsmall1.ani"),
            (3, _, _) => custom,
            _ => None,
        };
        // 4A1394..4A1433 大小和打击图共用同一次选择。
        let blood = attack
            .blood
            .then_some(match (large, attack.attack_direction) {
                (true, _) => "common/hiteffect/animation/splashbloodlarge.ani",
                (false, 0) => "common/hiteffect/animation/splashbloodsmall1.ani",
                (false, 1) => "common/hiteffect/animation/splashbloodsmall2.ani",
                (false, _) => "common/hiteffect/animation/splashbloodsmall3.ani",
            });
        Self {
            position,
            mirrored: direction == MovementDirection::Right,
            element_mask: Self::elements(attack),
            paths: [primary, blood],
        }
    }
}
