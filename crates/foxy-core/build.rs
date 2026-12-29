use std::env;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn main() {
    println!("cargo:rerun-if-changed=native/exiv2_c.cpp");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dll = out.join("foxy_meta.dll");
    let vcpkg = env::var("VCPKG_ROOT").unwrap_or_else(|_| r"C:\vcpkg".into());
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(r"..\..\vcpkg_installed\x64-windows");
    let installed = if local.join("include").join("exiv2").exists() { local } else { PathBuf::from(&vcpkg).join("installed").join("x64-windows") };
    let (include, lib) = (installed.join("include"), installed.join("lib"));
    if !include.join("exiv2").join("exiv2.hpp").exists() {
        return;
    }
    let src = std::path::absolute("native/exiv2_c.cpp").unwrap();
    let cl = format!(
        "cl /nologo /LD /MD /EHsc /std:c++17 /O2 /I\"{}\" \"{}\" /Fe:\"{}\" /link /LIBPATH:\"{}\" exiv2.lib",
        include.display(),
        src.display(),
        dll.display(),
        lib.display()
    );
    let has_cl = Command::new("cl").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok();
    let vcvars = Path::new(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat");
    let line = if has_cl {
        cl
    } else if vcvars.exists() {
        format!("call \"{}\" && {cl}", vcvars.display())
    } else {
        return;
    };
    // cmd.exe does not understand the escaping that `arg` applies to quotes.
    let built = Command::new("cmd").current_dir(&out).raw_arg(format!("/S /C \"{line}\"")).output();
    match built {
        Ok(o) if o.status.success() && dll.exists() => println!("cargo:rustc-env=FOXY_META_DLL={}", dll.display()),
        Ok(o) => println!("cargo:warning=foxy_meta.dll: {}", String::from_utf8_lossy(&o.stdout).replace('\n', " ")),
        Err(e) => println!("cargo:warning=foxy_meta.dll: {e}"),
    }
}
