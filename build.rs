use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/ReelScale.ico");
    println!("cargo:rerun-if-changed=assets/reelscale.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let terminal=env::var_os("CARGO_FEATURE_CONSOLE_SUBSYSTEM").is_some();
    let target=env::var("TARGET").unwrap();
    let out=PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let resource=if target.ends_with("msvc") {
        let path=out.join("reelscale.res");
        let rc=env::var_os("RC").unwrap_or_else(||"rc.exe".into());
        let mut cmd=Command::new(rc);cmd.arg("/nologo");if terminal{cmd.arg("/dREELSCALE_TERMINAL");}
        let result=cmd.arg(format!("/fo{}",path.display())).arg("assets/reelscale.rc").status().expect("Windows resource compiler rc.exe is required");
        assert!(result.success(),"could not compile ReelScale icon resources");
        path
    } else {
        let path=out.join("reelscale-res.o");
        let prefix=if target.starts_with("x86_64"){"x86_64-w64-mingw32-windres"}else{"i686-w64-mingw32-windres"};
        let compiler=env::var_os("WINDRES").unwrap_or_else(||prefix.into());
        let mut cmd=Command::new(compiler);if terminal{cmd.args(["-D","REELSCALE_TERMINAL"]);}
        let result=cmd.args(["-i","assets/reelscale.rc","-O","coff","-o"]).arg(&path).status().expect("MinGW windres is required (set WINDRES if needed)");
        assert!(result.success(),"could not compile ReelScale icon resources");
        path
    };
    println!("cargo:rustc-link-arg={}",resource.display());
}
