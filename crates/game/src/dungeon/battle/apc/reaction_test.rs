use super::*;

/// 距离、抽取边界、缩短次序和无落点时的方向继承。
#[test]
fn ai_far_reaction() {
    let mut reaction = Reaction::default();
    let p = [200, 200, 0];
    let mut seed = 1;
    let mut expected = seed;
    let roll = crate::random::next_15_bits(&mut expected) % 10000;
    reaction.hit(p, [349, 200, 0], 10000, &mut seed, 1);
    assert_eq!(seed, 1);
    reaction.hit(p, [350, 200, 0], roll, &mut seed, 2);
    assert_eq!(seed, expected);
    assert_eq!(reaction.started, None);
    seed = 1;
    reaction.hit(p, [350, 200, 0], roll + 1, &mut seed, 3);
    assert_eq!(reaction.started, Some(3));
    assert!(reaction.active(1002));
    assert!(!reaction.active(1003));
    for (y, lo, hi, old, dir) in [
        (199, 100, 300, 2, 3),
        (200, 100, 300, 3, 2),
        (199, 120, 290, 2, 3),
        (199, 110, 290, 3, 2),
        (198, 199, 201, 2, 2),
        (200, 200, 200, 3, 3),
    ] {
        assert_eq!(
            Reaction::choose(old, p, y, |[_, v, z]| z == 0 && (lo..=hi).contains(&v)),
            dir
        );
    }
}
