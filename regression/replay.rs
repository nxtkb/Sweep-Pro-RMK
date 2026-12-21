use nxtkb_gestures::{Action, Gestures, Output, iqs::Sensor};
fn main() {
    let mut cnt = 0;
    let mut ok = 0;
    let mut g = Gestures::default();
    let mut sensor = Sensor::detect([0, 40, 0, 15], [4, 0, 3, 0]).unwrap();
    // The live sensor had already detected alternate axes before capture.
    // Prime it before removing contacts that would establish the orientation.
    let mut calibration = [0u8; 45];
    calibration[5] = 1;
    calibration[10] = 3;
    calibration[11] = 64;
    calibration[15] = 1;
    assert!(!sensor.decode(&calibration).invalid);
    sensor.decode(&[0; 45]);
    let mut outputs = vec![];
    let mut c = [247, 3, 36, 50, 50, 100, 2, 0, 16, 250, 0, 12, 44, 1, 80, 1];
    let mode = std::env::args().nth(1).unwrap();
    if mode == "up" {
        c[7] = 2
    }
    for l in include_str!("frames.txt").lines() {
        let mut it = l.split_whitespace().map(|s| s.parse::<u64>().unwrap());
        let id = it.next().unwrap();
        let t = it.next().unwrap();
        let expected = it.next().unwrap();
        let mut data: [u8; 45] = core::array::from_fn(|_| it.next().unwrap() as u8);
        if mode == "pair" && data[5] == 3 {
            let i = (0..5)
                .rev()
                .find(|i| data[14 + 7 * i] != 0 || data[15 + 7 * i] != 0)
                .unwrap();
            data[10 + 7 * i..17 + 7 * i].fill(0);
            data[5] = 2;
        }
        let mut f = sensor.decode(&data);
        assert!(!f.invalid && sensor.alternate_axes());
        if mode == "weak" {
            f.broad = 0;
        }
        let reason = g.diagnostic().2;
        if let Some(out) = g.tuned(t, f, &c) {
            outputs.push(out);
        }
        if data[5] == 0 {
            let good = outputs
                == [Output::Click(if mode == "up" {
                    Action::Up
                } else {
                    Action::Down
                })];
            println!("{id} {reason} {outputs:?}");
            if mode == "baseline" {
                assert_eq!(good, expected == 1, "{id}");
            }
            if mode == "pair" {
                assert!(!outputs.iter().any(|o| matches!(
                    o,
                    Output::Click(
                        Action::Up
                            | Action::Down
                            | Action::SwipeLeft
                            | Action::SwipeRight
                            | Action::ThreeHold
                    )
                )));
            } else if mode == "weak" {
                assert_eq!(good, expected == 1);
            }
            cnt += 1;
            ok += good as usize;
            g = Gestures::default();
            outputs.clear();
        }
    }
    println!("{ok}/{cnt}");
    assert_eq!(cnt, 40);
    assert_eq!(
        ok,
        match mode.as_str() {
            "baseline" | "weak" => 32,
            "pair" => 0,
            _ => 40,
        }
    );
}
