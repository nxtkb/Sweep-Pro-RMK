extern crate self as rmk;
pub mod split {
    pub mod pad_trace {
        pub static BUFFER: std::sync::Mutex<Vec<[u8;16]>>=std::sync::Mutex::new(Vec::new());
        pub fn send(f:[u8;16]) { BUFFER.lock().unwrap().push(f); }
    }
}
#[path="../src/touch_trace.rs"]
mod touch_trace;
#[test]
fn tap_trace() {
    use nxtkb_gestures::{Frame,Point,Gestures};
    let c=[245,0,50,50,50,50,2,0,40,250,0,12,60,0,50,1];
    let mut g=Gestures::default();
    let mut trace=touch_trace::Trace::default();
    trace.session=7;
    for t in [1000,1010,1040,1060,1080] {
        let mut f=Frame::default();
        if t<1080 {f.slots[0]=Some(Point(1024,1536));f.strength=100;f.area=4} else {f.tap=true}
        let tap=g.tap_report(t,&f,&c);
        let reason=touch_trace::rejection(None,tap.map(|v|v.reason),g.suppressed());
        trace.observe(t,f,g.tuned(t,f,&c),reason,&c);
    }
    let b:Vec<_>=split::pad_trace::BUFFER.lock().unwrap().iter().copied().filter(|f|f[0]==7).collect();
    println!("{b:?}");
    assert_eq!(b.len(),3);
    assert_eq!(b[0][2],33);
    assert_eq!(b[2][2],64);
    assert_eq!(b[2][3],5);
}
#[test]
fn horizontal_evidence_survives_frame_coalescing() {
    use nxtkb_gestures::{Frame,Point,Gestures};
    let c=[245,0,50,50,50,50,2,0,40,250,0,12,60,0,50,1];
    let mut g=Gestures::default();
    let mut trace=touch_trace::Trace::default();
    trace.session=33;
    for i in 0..=5 {
        let mut f=Frame::default();
        if i<5 {
            f.slots[0]=Some(Point(900+20*i,1300));
            f.slots[1]=Some(Point(1100+20*i,1540));
            f.scroll=i>0;
            f.relative=Point(2,0);
        }
        let t=i as u64*20;
        let out=g.tuned(t,f,&c);
        trace.scroll_source(g.horizontal_from_positions(),false,false);
        trace.observe(t,f,out,22,&c);
    }
    let b=split::pad_trace::BUFFER.lock().unwrap();
    let end=b.iter().find(|f| f[0]==33 && f[2]==64).unwrap();
    assert_eq!(end[3],2);
    assert_eq!(&end[6..], &[0xa3,33,3,5,8,0,0,0,1,0]);
}
