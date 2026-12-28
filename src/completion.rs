// A session-only post-queue action. Never deserialize or persist an armed state.
use crate::engine::Summary;
use std::time::{Duration,Instant};

pub const COUNTDOWN_SECONDS:u64=60;
#[derive(Debug,Default)]
pub enum Shutdown {
    #[default] Idle,
    Armed{expected:usize},
    Countdown{deadline:Instant},
}
impl Shutdown {
    pub fn arm(&mut self, selected:bool, sample:bool, expected:usize) {
        *self=if selected&&!sample&&expected>0{Self::Armed{expected}}else{Self::Idle};
    }
    pub fn finish(&mut self, summary:Option<&Summary>, cancelled:bool, now:Instant)->bool {
        let eligible=match (&*self, summary) {
            (Self::Armed{expected},Some(s))=> !cancelled&&!s.cancelled&&s.fatal.is_none()&&s.failed==0&&s.saved==*expected,
            _=>false,
        };
        *self=if eligible{Self::Countdown{deadline:now+Duration::from_secs(COUNTDOWN_SECONDS)}}else{Self::Idle};
        eligible
    }
    pub fn cancel(&mut self)->bool{let had=!matches!(self,Self::Idle);*self=Self::Idle;had}
    pub fn armed(&self)->bool{matches!(self,Self::Armed{..})}
    pub fn pending(&self)->bool{matches!(self,Self::Countdown{..})}
    pub fn remaining(&self,now:Instant)->Option<u64>{
        match self{Self::Countdown{deadline}=>Some((deadline.saturating_duration_since(now).as_millis().div_ceil(1000)) as u64),_=>None}
    }
    pub fn take_due(&mut self,now:Instant)->bool{
        if self.remaining(now)==Some(0){*self=Self::Idle;true}else{false}
    }
}
#[cfg(windows)]
pub fn request_shutdown()->Result<(),String>{
    use std::{ffi::OsString,os::windows::{ffi::OsStringExt,process::CommandExt},path::PathBuf,process::Command};
    // Use the OS's actual system directory, not PATH, a shell or an
    // environment variable. /t 0 deliberately avoids implied /f.
    let mut path=vec![0u16;32768];
    let len=unsafe{windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(path.as_mut_ptr(),path.len() as u32)};
    if len==0 || len as usize>=path.len(){return Err("Unable to locate Windows shutdown.exe".into())}
    let exe=PathBuf::from(OsString::from_wide(&path[..len as usize])).join("shutdown.exe");
    let result=Command::new(exe).args(["/s","/t","0"]).creation_flags(0x08000000).output().map_err(|e|e.to_string())?;
    if result.status.success(){Ok(())}else{Err(format!("Windows rejected shutdown ({}). No elevation or forced shutdown will be attempted.",result.status))}
}
#[cfg(not(windows))]
pub fn request_shutdown()->Result<(),String>{Err("Shutdown is available only in the Windows edition.".into())}

#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn successful_full_queue_has_cancellable_countdown(){
   let now=Instant::now();let mut state=Shutdown::default();state.arm(true,false,2);
   let summary=Summary{saved:2,..Default::default()};
   assert!(state.finish(Some(&summary),false,now));assert_eq!(state.remaining(now),Some(60));
   assert!(!state.take_due(now+Duration::from_secs(59)));assert!(state.cancel());
   assert!(!state.take_due(now+Duration::from_secs(61)));
   state.arm(true,false,2);assert!(state.finish(Some(&summary),false,now));
   assert!(state.take_due(now+Duration::from_secs(60)));assert!(!state.take_due(now+Duration::from_secs(61)));
 }
 #[test] fn no_shutdown_for_test_disabled_failed_cancelled_or_partial(){
   let now=Instant::now();let mut state=Shutdown::default();
   let good=Summary{saved:1,..Default::default()};
   for (selected,sample,expected,summary,cancelled) in [
       (false,false,1,Some(good.clone()),false),(true,true,1,Some(good.clone()),false),
       (true,false,2,Some(good.clone()),false),(true,false,1,Some(good.clone()),true),
       (true,false,1,Some(Summary{saved:1,failed:1,..Default::default()}),false),
       (true,false,1,Some(Summary{saved:1,cancelled:true,..Default::default()}),false),
       (true,false,1,Some(Summary{saved:1,fatal:Some("verify failed".into()),..Default::default()}),false),
       (true,false,1,None,false),(true,false,0,Some(Summary::default()),false),
   ]{
     state.arm(selected,sample,expected);assert!(!state.finish(summary.as_ref(),cancelled,now));assert!(!state.pending());
   }
 }
}
