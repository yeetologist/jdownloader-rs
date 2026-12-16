use jd_form::{incremental::replay, limits::Limits, redirect::Method};
use std::{hint::black_box, io::Read, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut wire = Vec::new();
    std::io::stdin().read_to_end(&mut wire)?;
    let limits = Limits {
        head: 1024,
        encoded: 4096,
        decoded: 4096,
        ratio: 100,
    };
    for _ in 0..6 {
        let start = Instant::now();
        let mut sum = 0;
        for _ in 0..2000 {
            let mut body = Vec::new();
            let response = replay(
                &mut black_box(wire.as_slice()),
                &mut body,
                Method::Get,
                limits,
            )?;
            sum += response.written;
        }
        println!("{sum} {}", start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}
