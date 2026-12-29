// Local developer diagnostics. No network, auto-download, privilege or settings writes.
use crate::{engine::{Settings,Tools,Result},interface,VERSION};
use std::{fs,io::{self,Write},path::Path,sync::atomic::{AtomicBool,Ordering},time::{SystemTime,UNIX_EPOCH}};

fn config<T:serde::de::DeserializeOwned>(path:&Path,validate:impl FnOnce(T)->bool)->&'static str {
    match fs::read(path){
        Ok(bytes)=>match serde_json::from_slice::<T>(&bytes){Ok(value)=>if validate(value){"PASS"}else{"FAIL (invalid settings)"},_=>"FAIL (invalid settings)"},
        Err(e) if e.kind()==io::ErrorKind::NotFound=>"SKIP (not created)",
        Err(_)=>"FAIL (unreadable)",
    }
}

fn storage(root:&Path)->io::Result<()> {
    let data=root.join("Data");fs::create_dir_all(&data)?;
    let id=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir=data.join(format!(".developer-check-{}-{id}",std::process::id()));
    fs::create_dir(&dir)?;
    let path=dir.join("probe.txt");
    let result=(||{
        let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        f.write_all(b"ReelScale diagnostics")?;f.sync_all()?;drop(f);
        if fs::read(&path)?!=b"ReelScale diagnostics"{return Err(io::Error::other("read-back mismatch"))}
        Ok(())
    })();
    // Only remove the newly-created diagnostic file and its own directory.
    let clean=match fs::remove_file(&path){Ok(())=>Ok(()),Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),Err(e)=>Err(e)}.and_then(|_|fs::remove_dir(&dir));
    result.and(clean)
}

pub fn local(root:&Path,s:&Settings,cancel:&AtomicBool)->Result<String> {
    if cancel.load(Ordering::Relaxed){return Err("Cancelled".into())}
    let t=Tools::discover(root);
    let state=|passed|if passed{"PASS"}else{"FAIL"};
    let present=|found|if found{"Present"}else{"SKIP (missing)"};
    let checked=storage(root).is_ok();
    if cancel.load(Ordering::Relaxed){return Err("Cancelled".into())}
    Ok(format!("ReelScale {VERSION} | {} {}\nPortable Data write / read / delete: {}\nProcessing settings file: {}\nCurrent processing options: {}\nInterface settings file: {}\nFFmpeg: {}\nFFprobe: {}\nReal-ESRGAN: {}\nNo network requests or user-video tests performed.\nUse synthetic media / encoder tests for executable checks.",
        std::env::consts::OS,std::env::consts::ARCH,state(checked),
        config::<Settings>(&root.join("Data/settings-rust.json"),|mut s|{if s.output.as_os_str().is_empty(){s.output=root.join("Output");}s.validate().is_ok()}),state(s.validate().is_ok()),
        config::<interface::Preferences>(&root.join("Data/interface.json"),|v|interface::TEST_DURATIONS.contains(&v.test_seconds)),
        present(t.ffmpeg.is_file()),present(t.ffprobe.is_file()),present(t.ai.is_file())))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn local_checks_preserve_config_and_cleanup(){
        let root=std::env::temp_dir().join(format!("reelscale-dev-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(root.join("Data")).unwrap();
        let path=root.join("Data/settings-rust.json");
        fs::write(&path,b"not json").unwrap();
        let report=local(&root,&Settings::default(),&AtomicBool::new(false)).unwrap();
        assert!(report.contains("write / read / delete: PASS"));
        assert!(report.contains("Processing settings file: FAIL"));
        assert_eq!(fs::read(&path).unwrap(),b"not json");
        assert_eq!(fs::read_dir(root.join("Data")).unwrap().count(),1);
        assert!(local(&root,&Settings::default(),&AtomicBool::new(true)).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
