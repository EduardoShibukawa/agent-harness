#[test]
fn probe_bin() {
    let p = env!("CARGO_BIN_EXE_hkit");
    println!("BIN={}", p);
}
