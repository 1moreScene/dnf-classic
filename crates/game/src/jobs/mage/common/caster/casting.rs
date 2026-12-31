//! 7407DD 法师扩展普通施法。连续准备、移动出手、蓄力和空中参数只在此职业生效。
use crate::character::casting::args::{CAST, CASTING, FIXED, NORMAL, PREPARING};
use crate::{
    character::{
        casting::Casting, runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    global::object::GetState,
    jobs::constants::mage::{BLACK_HOLE, ELEMENTAL_SHOWER, ICE_FIELD, MEGA_DRILL, THUNDER_STRIKE},
};
use anyhow::{Context, Result, ensure};

/// 73539B、735529、74FEFD 确认连续施法的旧技能和阶段，再核对将要安装的主体动作。
pub(super) fn resolve(r: &CharacterRuntime, args: &[i32]) -> Result<Casting> {
    let motion = if args.first() == Some(&PREPARING) {
        *args.get(5).context("missing mage casting motion")?
    } else {
        r.casting.context("mage cast without preparation")?.motion as i32
    };
    ensure!((0..=3).contains(&motion), "invalid mage casting motion");
    let prior = |id| r.casting.is_some_and(|v| v.skill == id && v.phase == CastingPhase::Casting);
    let cast = match args {
        // 连续落雷由输入或超时触发，不重复计算施放速度。
        &[PREPARING, NORMAL, THUNDER_STRIKE, -1, release, 3, FIXED, CAST] if release >= 0 && prior(THUNDER_STRIKE) => {
            Casting::preparing(THUNDER_STRIKE, 3, [-1, release], [FIXED, CAST], [1000; 2], None)
        }
        &[PREPARING, NORMAL, ICE_FIELD, prepare, release, 1, FIXED, FIXED, 1000, 1000, -1, 0, 0, speed]
            if prepare >= 0 && release >= 0 && (1..=i32::MAX / 10).contains(&speed) && prior(ICE_FIELD) =>
        {
            Casting::preparing(ICE_FIELD, 1, [prepare, release], [FIXED; 2], [speed * 10, 1000], None)
        }
        &[CASTING, 0, speed] if GetState(&r.action) == CharacterState::Casting && (1..=i32::MAX / 10).contains(&speed) => {
            r.casting.filter(|v| v.skill == ICE_FIELD).context("invalid ice field release")?
                .release_fixed(speed * 10)?
        }
        // 740F21…740F47 钻孔车等待落地，最后一项为控制席已抽取的实验档位。
        &[PREPARING, NORMAL, MEGA_DRILL, prepare, -1, 1, CAST, FIXED, 1000, 1000, -1, 0, 0, 0..=2] if prepare >= 0 => {
            Casting::preparing(MEGA_DRILL, 1, [prepare, -1], [CAST, FIXED], [1000; 2], None)
        }
        // 陨星幻灭由落点队列控制出手时间。
        &[PREPARING, NORMAL, ELEMENTAL_SHOWER, prepare, -1, 2, CAST, FIXED] if prepare >= 0 => {
            Casting::preparing(ELEMENTAL_SHOWER, 2, [prepare, -1], [CAST, FIXED], [1000; 2], None)
        }
        [PREPARING, NORMAL, skill, prepare, release, index, CAST, rate, a, b, radius, charge, extra @ ..]
            if extra.len() <= 2 && *prepare >= 0 && *release >= 0
                && *rate == if matches!(*skill, BLACK_HOLE | ICE_FIELD) { FIXED } else { CAST }
                && *a > 0 && *b > 0 && *radius >= -1 && *charge >= 0
                && extra.first().is_none_or(|v| matches!(v, 0 | 1)) =>
        {
            Casting::preparing(
                *skill, *index as usize, [*prepare, *release], [CAST, *rate], [*a, *b],
                (*radius >= 0).then_some(*radius),
            )
        }
        [CASTING] | [CASTING, _] if GetState(&r.action) == CharacterState::Casting || args.len() == 2
            && matches!(GetState(&r.action), CharacterState::Standing | CharacterState::Running) =>
        {
            let cast = r.casting.context("casting without preparation")?;
            // 740D27 落雷只查间隔，准星首次出现时出手动作可能尚未播完。
            cast.release(cast.getThrowIndex() == THUNDER_STRIKE && args == [CASTING])?
        }
        _ => Casting::resolve(r, args, CAST, motion, false)?,
    };
    cast.check_motion(r)
}
