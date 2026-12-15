use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-env-changed=SANS_AI_FONT_DIR");
    let dir = env::var_os("SANS_AI_FONT_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("fonts"));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for name in ["cipher-template.ttf", "cipher-template-sans.ttf", "cipher-template-italic.ttf"] {
        let src = dir.join(name);
        println!("cargo:rerun-if-changed={}", src.display());
        fs::copy(&src, out.join(name)).unwrap_or_else(|e| panic!("Cannot read {}: {e}. Extract original fonts into fonts/ or set SANS_AI_FONT_DIR.", src.display()));
    }
}
