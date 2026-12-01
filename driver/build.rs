use std::process::Command;

fn main() {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let output = Command::new(rustc)
        .arg("--print=sysroot")
        .output()
        .expect("Failed to get sysroot");
    let sysroot = String::from_utf8(output.stdout).unwrap();
    let sysroot = sysroot.trim();

    println!("cargo:rustc-link-arg=-Wl,-rpath,{sysroot}/lib");
}
