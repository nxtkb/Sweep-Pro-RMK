use rmk_types::protocol::rynk::{RynkHeader, Cmd, encode_frame,RynkError};
fn main() {
    for seq in [0,1,9,255u8] {
        for [op,n] in [[0u8,0u8],[1,0],[1,1],[1,5],[3,1],[3,0]] {
            let header=RynkHeader{cmd:Cmd::from_raw(0x5843),seq};
            let mut b=[0;64];
            let len=encode_frame(&mut b,header,&[op,n]).unwrap();
            print!("{seq} {op} {n} ");
            for v in &b[..len]{print!("{v:02x}")}
            let resp:[u8;16]=[66,76,69,50,3,2,1,1,2,2,0,12,0,0,0,0];
            let len=encode_frame(&mut b,header,&Ok::<_,RynkError>(resp)).unwrap();
            print!(" ");
            for v in &b[..len]{print!("{v:02x}")}
            println!();
        }
    }
}
