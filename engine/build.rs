//! Puts the icon into the exe. The linker takes a compiled resource file as it
//! is; `tools/icon/make_icon.py` writes it.

fn main() {
    let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/icon/deskcomp.res");
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rustc-link-arg-bins={icon}");
}
