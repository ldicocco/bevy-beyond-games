//! Links with esp-hal's linker script, as every esp-generate project does.
fn main() {
    println!("cargo:rustc-link-arg=-Tlinkall.x");
}
