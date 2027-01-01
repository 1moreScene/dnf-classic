impl CommonSkills {
    /// 78AF1A、4770B0 直接附加一个限时能力变化，不经过施法准备和头顶图标。
    pub(crate) fn timed_change(&mut self, skill: i32, now: i32, duration: i32, change: ChangeStatus) {
        self.timed_changes(skill, now, duration, vec![change]);
    }
}

/// 对照 578EA0 的互斥分支。普通附加和复活保护的图标都必须先释放位置才能开始渐隐。
#[test]
fn buff_icon_release_window() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [300., 230., 0.], 0, 0, 60, 0)?;
    let height = p.runtime.height;
    let skill = skill_id::JUMP_POWER_UP;
    for (duration, ticks, fade) in [
        (600, &[0, 1, 599][..], None),
        (1200, &[0, 999, 1000, 1199], None),
        (2200, &[0, 999, 1000, 1001, 2199], None),
        (2201, &[0, 1000, 1001, 2200], Some(1001)),
        (10000, &[0, 999, 8800, 9999], None),
        (10000, &[0, 1000, 8799, 8800, 8801, 9999], Some(8800)),
    ] {
        p.runtime.common_skills.clear();
        p.protect_mp(duration)?;
        let c = &mut p.runtime.common_skills;
        c.timed_changes(skill, 0, duration, vec![]);
        c.show_timed_icon(skill, 4, 0, height)?;
        for &now in ticks {
            c.tick(now, height, false)?;
            let ending = fade.is_some_and(|t| now >= t);
            let expected = if now < 1000 {
                Some("buffstarticon.ani")
            } else if ending {
                Some("buffendicon.ani")
            } else {
                None
            };
            for (frame, level) in [(0x25, 1), (4, 2)] {
                let icons = c
                    .visuals()
                    .filter(|v| v.icon == Some(frame))
                    .map(|v| {
                        assert_eq!(v.offset[2], height + level * ICON_SPACING);
                        v.path.rsplit('/').next().unwrap()
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    icons,
                    expected.as_slice(),
                    "图标 {frame}，期限 {duration}，已过 {now}"
                );
            }
            assert_eq!(
                c.visuals()
                    .filter(|v| v.path.ends_with("buffendiconglow.ani"))
                    .count(),
                2 * usize::from(ending)
            );
            assert!(c.active(skill));
        }
        c.tick(duration, height, false)?;
        assert!(!c.active(skill));
        assert_eq!(c.visuals().count(), 0);
    }
    Ok(())
}

/// 同时临期的两个图标中只有一项续加。旧的另一项继续渐隐，新图标重用最低空位。
#[test]
fn buff_icon_replace_one() -> Result<()> {
    let pvf = crate::test_archive()?;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [300., 230., 0.], 0, 0, 60, 0)?;
    let height = p.runtime.height;
    let c = &mut p.runtime.common_skills;
    let jump = skill_id::JUMP_POWER_UP;
    for (skill, frame) in [(jump, 4), (skill_id::SUPER_ARMOR_ON_CAST, 21)] {
        c.timed_changes(skill, 0, 10000, vec![]);
        c.show_timed_icon(skill, frame, 0, height)?;
    }
    for now in [1000, 8800, 9200] {
        c.tick(now, height, false)?;
    }
    c.timed_changes(jump, 9200, 10000, vec![]);
    c.show_timed_icon(jump, 4, 9200, height)?;
    let layers = c
        .visuals()
        .map(|v| {
            (
                v.path.rsplit('/').next().unwrap(),
                v.icon,
                v.offset[2] - height,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        layers,
        [
            ("buffendicon.ani", Some(21), 60),
            ("buffendiconglow.ani", None, 60),
            ("buffstarticon.ani", Some(4), 30),
            ("buffstarticonglow.ani", None, 30),
            ("selfbuff_end.ani", None, 30),
        ]
    );
    c.tick(10000, height, false)?;
    assert_eq!(c.visuals().filter_map(|v| v.icon).collect::<Vec<_>>(), [4]);
    assert_eq!(c.effect_clock(jump, 10000), Some((800, 10000)));
    Ok(())
}
