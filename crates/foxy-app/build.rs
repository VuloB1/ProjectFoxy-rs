fn main() {
    println!("cargo:rerun-if-env-changed=FOXY_VERSION");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../assets/icons/icon.ico");
    let version = std::env::var("FOXY_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
    let mut parts: Vec<u16> = version.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let numbers = parts.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = std::fs::read_to_string("app.rc").unwrap().replace("FOXY_VER_NUM", &numbers).replace("FOXY_VER_STR", &version);
    std::fs::write(out.join("app.rc"), rc).unwrap();
    std::fs::copy("../../assets/icons/icon.ico", out.join("icon.ico")).unwrap();
    embed_resource::compile(out.join("app.rc"), embed_resource::NONE).manifest_optional().unwrap();
}
