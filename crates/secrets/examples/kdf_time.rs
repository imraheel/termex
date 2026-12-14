//! How long unlocking takes: `cargo run -p termex-secrets --example kdf_time [--release]`.
fn main() {
    let dir = std::env::temp_dir().join(format!("termex-kdf-{}", std::process::id()));
    let v = termex_secrets::Vault::new(dir.join("vault.bin"));
    let t = std::time::Instant::now();
    v.create("benchmark password").unwrap();
    println!("create: {:?}", t.elapsed());
    v.lock();
    let t = std::time::Instant::now();
    v.unlock("benchmark password").unwrap();
    println!("unlock: {:?}", t.elapsed());
    let _ = std::fs::remove_dir_all(dir);
}
