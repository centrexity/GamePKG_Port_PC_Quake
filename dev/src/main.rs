fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("quake-dev: headless Quake verification harness");
        println!("Usage: quake-dev [--pak0 PATH] [--pak1 PATH] [--frames N]");
        return;
    }
    println!("quake-dev harness ready");
}
