//! CLI 二进制入口：与 Go `func main() { os.Exit(run(os.Args[1:])) }` 同形态。
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(music_dl_sidecar_rs::cli::main_entry(&args));
}
