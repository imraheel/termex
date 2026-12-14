//! Check that an ssh config parses for import, printing only counts:
//! `cargo run -p termex-ssh --example scan_config [path]`.
fn main() {
    let path = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".ssh/config")
        });
    match termex_ssh::scan_config(&path) {
        Ok(scan) => {
            let with_jump = scan.hosts.iter().filter(|h| !h.jump.is_empty()).count();
            let with_notes = scan.hosts.iter().filter(|h| !h.notes.is_empty()).count();
            println!(
                "{} hosts ({} with jump hosts, {} with notes), {} patterns",
                scan.hosts.len(),
                with_jump,
                with_notes,
                scan.patterns.len()
            );
        }
        Err(e) => println!("error: {e}"),
    }
}
