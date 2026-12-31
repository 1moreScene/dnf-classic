//! 动作和表现采用同一切帧逻辑，只有动作端收集事件。
use super::*;

/// 固定延迟允许在一次更新内跨帧，同时避开 ANI 外部依赖。
fn clock(looping: bool) -> Result<CNRDAnimation> {
    let frames = [11, 13, 21].map(|delay_ms| AnimationFrame {
        image_rate_x: None,
        flip_override: None,
        delay_ms,
        loop_target: None,
        loop_repetitions: -1,
        flag: None,
        shadow: None,
        sound: None,
        damage_type: None,
        attack_boxes: Vec::new(),
        damage_boxes: Vec::new(),
    });
    CNRDAnimation::new(
        Arc::new(AnimationClip {
            frames: frames.into(),
            looping,
        }),
        0,
    )
}

/// 核对帧延迟、越帧事件、结束与循环。纯显示推进也不能接受时钟倒退。
#[test]
fn visual_and_action_clock_agree() -> Result<()> {
    for looping in [false, true] {
        let mut action = clock(looping)?;
        assert_eq!(action.isLoop(), looping);
        action.set_speed(150.)?;
        assert_eq!(action.getDelayBySpeedRate(11), 7);
        let mut visual = action.clone();
        for now in [0, 6, 7, 16, 29, 100] {
            let entered = action.advance(now)?;
            visual.advance_visual(now)?;
            if now == 0 {
                assert_eq!(entered, [0]);
            }
            if now == 7 {
                assert_eq!(entered, [1]);
            }
            assert_eq!(action.frame, visual.frame);
            assert_eq!(action.frame_end_ms, visual.frame_end_ms);
            assert_eq!(action.finished, visual.finished);
        }
        assert_eq!(action.finished, !looping);
        assert!(visual.advance_visual(99).is_err());
        assert!(action.advance(99).is_err());
    }
    Ok(())
}

/// 停顿只移动时钟基准。恢复时重新选择帧，重启后拒绝传入上一段停顿的旧时刻。
#[test]
fn pause_and_restart_keep_the_clock_monotonic() -> Result<()> {
    let mut instance = clock(false)?;
    instance.advance(0)?;
    instance.SetPause(true, 4)?;
    instance.advance_visual(40)?;
    assert_eq!(instance.elapsed_time(), 4);
    instance.SetPause(false, 44)?;
    assert_eq!(instance.elapsed_time(), 4);
    instance.advance(51)?;
    assert_eq!(instance.frame, Some(1));
    instance.restart(65)?;
    assert!(instance.advance_frozen(51, 65).is_err());
    assert_eq!(instance.advance(65)?, [0]);
    Ok(())
}

/// 缓存读取只在首次选帧时推进，直接换帧与按时刻定位保持不同的时间基准。
#[test]
fn cached_frame_and_seek() -> Result<()> {
    let mut a = clock(false)?;
    assert_eq!(a.GetCurrentFrameIndex(), None);
    assert_eq!(a.GetFrameStartTime(-1), 0);
    assert_eq!(a.GetFrameStartTime(2), 24);
    assert_eq!(a.GetFrameStartTime(99), 45);
    assert_eq!(a.GetCurrentFrame(11)?.unwrap().delay_ms, 13);
    assert_eq!(a.GetCurrentFrameIndex(), Some(1));
    assert_eq!(a.GetCurrentFrame(44)?.unwrap().delay_ms, 13);
    assert_eq!(a.elapsed_time(), 11);
    assert!(a.setCurrentFrame(3).is_err());
    assert_eq!(a.GetCurrentFrameIndex(), Some(1));
    a.setCurrentFrame(2)?;
    assert_eq!(a.GetCurrentFrameIndex(), Some(2));
    assert_eq!(a.elapsed_time(), 11);
    a.restart(50)?;
    assert!(a.GetCurrentFrame(49).is_err());
    a.setSpeedRate(150., 50)?;
    assert_eq!(a.GetFrameStartTime(1), 7);
    assert_eq!(a.GetFrameStartTime(2), 16);
    assert_eq!(a.GetFrameStartTime(3), 30);
    a.SetPause(true, 51)?;
    assert!(a.IsPause());
    a.SetPause(false, 80)?;
    assert!(!a.IsPause());
    a.advance(120)?;
    assert!(a.IsEnd());
    assert_eq!(a.GetCurrentFrameIndex(), Some(2));
    a.restart(121)?;
    assert!(!a.IsEnd());
    Ok(())
}

/// 纯图像倍率不改框。等比重设从原始框取值，恢复时仍能复用原片段。
#[test]
fn image_rate_and_absolute_size_are_distinct() -> Result<()> {
    let mut instance = clock(false)?;
    let source = Arc::make_mut(&mut instance.clip);
    source.frames[0].attack_boxes.push([1, -2, 3, 4, 5, 6]);
    source.frames[0].damage_boxes.push([2, 1, 0, 3, 1, 9]);
    let other = instance.clone();
    instance.setImageRate([-1., 2.]);
    assert!(Arc::ptr_eq(&other.clip, &instance.clip));
    assert_eq!(instance.clip.frames[0].attack_boxes[0][0], 1);
    assert_eq!(other.image_rate, None);
    instance.set_action_size(Some(3.));
    assert_eq!(instance.clip.frames[0].damage_boxes[0][5], 27);
    instance.set_action_size(Some(2.));
    assert_eq!(instance.clip.frames[0].attack_boxes[0], [2, -4, 6, 8, 10, 12]);
    instance.set_action_size(None);
    assert!(Arc::ptr_eq(&other.clip, &instance.clip));
    assert_eq!(instance.image_rate, None);
    Ok(())
}

/// 越界改帧返回错误且不分离片段。有效写入只作用当前动画，下个换帧点按新延迟计算。
#[test]
fn instance_frame_delay_is_local() -> Result<()> {
    let mut instance = clock(false)?;
    let other = instance.clone();
    assert!(instance.setFrameDelay(3, 20).is_err());
    assert!(Arc::ptr_eq(&other.clip, &instance.clip));
    instance.setFrameDelay(0, 20)?;
    assert_eq!(other.GetFrameStartTime(1), 11);
    assert_eq!(instance.GetFrameStartTime(1), 20);
    assert_eq!(instance.advance(19)?, [0]);
    assert_eq!(instance.advance(20)?, [1]);
    assert_eq!(instance.getRangeLoopCount(), -1);
    Ok(())
}
