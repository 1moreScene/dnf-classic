/// 以同版 x86 指令实测的左右炮口核对单精度中间结果和世界坐标截断。
#[test]
fn mechanic_viper_muzzle() {
    for (angle, left, right, z) in [
        (0, 355, 465, 66),
        (45, 383, 436, 99),
        (58, 395, 424, 104),
        (80, 417, 402, 106),
    ] {
        for (face, x) in [(false, left), (true, right)] {
            assert_eq!(viper_muzzle([410, 288, 0], face, angle), [x, 288, z]);
        }
    }
}
