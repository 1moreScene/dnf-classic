/// 头部收回期间主体还能移动，500 毫秒边界必须跟随新位置。
#[test]
fn fighter_nen_camera_return() {
    let camera = Return::new([600, 220, 130], 120, 500);
    assert_eq!(camera.position([300, 200, 0], 120), [600, 220, 130]);
    assert_eq!(camera.position([330, 160, 0], 370), [465, 190, 65]);
    assert_eq!(camera.position([380, 170, 0], 620), [380, 170, 0]);
}
