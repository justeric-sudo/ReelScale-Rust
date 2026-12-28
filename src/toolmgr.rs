// Portable, verified engine installer. No shell, installer, administrator access,
// or changes to PATH. Windows networking uses the OS's WinHTTP TLS stack.
use crate::engine::Tools;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, String>;
fn error(e: impl std::fmt::Display) -> String { e.to_string() }
const FF_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const AI_BASE: &str = "https://github.com/xinntao/Real-ESRGAN/releases/download/";
const AI_API: &str = "https://api.github.com/repos/xinntao/Real-ESRGAN/releases?per_page=30";
const AI_PIN_TAG: &str = "v0.2.5.0";
const AI_PIN_DATE: &str = "20220424";
const AI_PIN_SHA: &str = "abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d";
const AI_PIN_SIZE: u64 = 45_474_481;
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;
const MAX_EXTRACT: u64 = 2 * 1024 * 1024 * 1024;
const MODELS: &[&str] = &["realesrgan-x4plus","realesr-animevideov3-x2","realesr-animevideov3-x3","realesr-animevideov3-x4"];
const CHECK_INTERVAL: u64 = 7*24*60*60;
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
fn unique() -> String { format!("{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()) }
fn cancelled(c: &AtomicBool) -> Result<()> { if c.load(Ordering::Relaxed) {Err("Cancelled".into())}else{Ok(())} }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub prompt_missing_tools: bool,
    pub reminders: bool,
    pub last_check: u64,
    pub report: Report,
}
impl Default for Preferences {
    fn default() -> Self { Self{prompt_missing_tools:true,reminders:false,last_check:0,report:Report::default()} }
}
impl Preferences {
    pub fn load(root:&Path)->Self { fs::read(root.join("Data/tool-manager.json")).ok().and_then(|v|serde_json::from_slice(&v).ok()).unwrap_or_default() }
    pub fn save(&self, root:&Path)->Result<()>{
        fs::create_dir_all(root.join("Data")).map_err(error)?;
        fs::write(root.join("Data/tool-manager.json"),serde_json::to_vec_pretty(self).map_err(error)?).map_err(error)
    }
    pub fn due(&self)->bool { self.due_at(now()) }
    fn due_at(&self,timestamp:u64)->bool { self.reminders && (self.last_check>timestamp || timestamp.saturating_sub(self.last_check)>=CHECK_INTERVAL) }
    pub fn startup_action(&self,missing_managed:bool,all_ready:bool)->StartupAction{
        self.startup_action_at(missing_managed,all_ready,now())
    }
    fn startup_action_at(&self,missing_managed:bool,all_ready:bool,timestamp:u64)->StartupAction{
        // Startup may display a prompt or perform a metadata-only check;
        // no startup branch can install tools without affirmative consent.
        if missing_managed&&self.prompt_missing_tools{StartupAction::Ask}
        else if all_ready&&!missing_managed&&self.due_at(timestamp){StartupAction::CheckOnly}
        else{StartupAction::Idle}
    }
    pub fn record_missing_choice(&mut self,download_now:bool)->Option<Action>{
        // Manual / later is remembered. If an approved installation fails,
        // the user can be asked again when they next launch ReelScale.
        self.prompt_missing_tools=download_now;
        if download_now{Some(Action::Missing)}else{None}
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum StartupAction{Ask,CheckOnly,Idle}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub ff_installed: String, pub ai_installed: String,
    pub ff_latest: String, pub ai_latest: String,
    pub ff_update: bool, pub ai_update: bool,
    pub notice: String,
}
impl Report {
    pub fn update_notice(&self)->String {
        match (self.ff_update,self.ai_update) {
            (true,true)=>format!("Tool updates available: FFmpeg {} and Real-ESRGAN {}",self.ff_latest,self.ai_latest),
            (true,false)=>format!("FFmpeg {} update available",self.ff_latest),
            (false,true)=>format!("Real-ESRGAN {} update available",self.ai_latest),
            _=>self.notice.clone()
        }
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action { Check, Missing, Update }
impl Action { pub fn installs(self)->bool { self!=Self::Check } }
#[derive(Clone,Debug,Default)]
pub struct Progress { pub message: String, pub fraction: Option<f64>, pub overall: Option<f64> }
#[derive(Clone,Debug)]
pub enum Event { Progress(Progress), Finished(Report) }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Kind { Ff, Ai }
impl Kind {
    fn dir(self)->&'static str{match self{Self::Ff=>"ffmpeg",Self::Ai=>"realesrgan"}}
    fn label(self)->&'static str{match self{Self::Ff=>"FFmpeg / FFprobe",Self::Ai=>"Real-ESRGAN"}}
}
#[derive(Clone,Debug)]
struct Release { version:String, url:String, sha:Option<String>, size:Option<u64> }
#[derive(Serialize,Deserialize)]
struct Installed {version:String,archive_sha256:String}
fn pin()->Release{
    Release {version:AI_PIN_DATE.into(),url:format!("{AI_BASE}{AI_PIN_TAG}/realesrgan-ncnn-vulkan-{AI_PIN_DATE}-windows.zip"),sha:Some(AI_PIN_SHA.into()),size:Some(AI_PIN_SIZE)}
}
fn hash_string(s:&str)->Option<String>{
    let h=s.trim().split_whitespace().next()?.strip_prefix("sha256:").unwrap_or(s.trim().split_whitespace().next()?);
    if h.len()==64 && h.bytes().all(|c|c.is_ascii_hexdigit()){Some(h.to_ascii_lowercase())}else{None}
}
fn ff_version(s:&str)->Option<String>{
    let v=s.trim().strip_prefix("n").unwrap_or(s.trim());
    let v=v.split(|c:char|!c.is_ascii_digit()&&c!='.').next()?;
    let parts:Vec<_>=v.split('.').collect();
    if !(2..=4).contains(&parts.len()) || parts.iter().any(|p|p.is_empty()||p.parse::<u32>().is_err()){return None}
    Some(v.to_owned())
}
fn newer(kind:Kind,available:&str,installed:&str)->bool{
    if kind==Kind::Ai { return available.len()==8 && installed.len()==8 && available>installed; }
    let parts=|v:&str|->Option<Vec<u32>>{
        let mut x=ff_version(v)?.split('.').map(str::parse::<u32>).collect::<std::result::Result<Vec<_>,_>>().ok()?;
        x.resize(4,0);Some(x)
    };
    matches!((parts(available),parts(installed)),(Some(a),Some(b)) if a>b)
}
fn model_ready(dir:&Path)->bool {
    MODELS.iter().all(|n| ["param","bin"].iter().all(|e| dir.join("models").join(format!("{n}.{e}")).is_file()))
}
pub fn present(root:&Path)->(bool,bool){
    let t=Tools::discover(root);
    (t.ready(),t.ai.is_file()&&t.ai.parent().is_some_and(model_ready))
}
fn overridden(kind:Kind)->bool{
    match kind{Kind::Ff=>std::env::var_os("REELSCALE_FFMPEG").is_some()||std::env::var_os("REELSCALE_FFPROBE").is_some(),
        Kind::Ai=>std::env::var_os("REELSCALE_AI").is_some()}
}
pub fn missing_managed(root:&Path)->Vec<&'static str>{
    let (ff,ai)=present(root);let mut names=Vec::new();
    if !ff&&!overridden(Kind::Ff){names.push("FFmpeg / FFprobe");}
    if !ai&&!overridden(Kind::Ai){names.push("Real-ESRGAN / AI models");}
    names
}
pub fn all_core_tools_present(root:&Path)->bool{
    let (ff,ai)=present(root);ff&&ai
}
fn manifest_version(parent:&Path)->Option<String>{
    serde_json::from_slice::<Installed>(&fs::read(parent.join(".reelscale-release.json")).ok()?).ok().map(|x|x.version)
}
pub(crate) fn digest_file(path:&Path,c:&AtomicBool)->Result<String>{
    let mut f=File::open(path).map_err(error)?;let mut h=Sha256::new();let mut b=[0u8;65536];
    loop{cancelled(c)?;let n=f.read(&mut b).map_err(error)?;if n==0{break}h.update(&b[..n]);}
    Ok(format!("{:x}",h.finalize()))
}
fn local_ff(t:&Tools,c:&AtomicBool)->String{
    if !t.ready(){return "Missing".into()}
    if let Some(v)=t.ffmpeg.parent().and_then(manifest_version){return v}
    // No guessing from filenames. Inspect an existing local FFmpeg in a
    // worker thread. Do not start the new downloaded binary to check it.
    let mut command=std::process::Command::new(&t.ffmpeg);
    #[cfg(windows)]{use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    // Bound a hung manually supplied executable and allow cancellation.
    command.arg("-version").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let Ok(mut child)=command.spawn() else{return "Unknown".into()};
    let Some(stdout)=child.stdout.take() else{let _=child.kill();let _=child.wait();return "Unknown".into()};
    let reader=std::thread::spawn(move||{let mut data=Vec::new();let _=stdout.take(16384).read_to_end(&mut data);data});
    let start=std::time::Instant::now();
    let ok=loop{
        match child.try_wait(){Ok(Some(status))=>break status.success(),Ok(None)=>{},Err(_)=>break false}
        if cancelled(c).is_err()||start.elapsed()>std::time::Duration::from_secs(5){break false}
        std::thread::sleep(std::time::Duration::from_millis(40));
    };
    if !ok{let _=child.kill();let _=child.wait();return "Unknown".into()}
    reader.join().ok().and_then(|o|String::from_utf8_lossy(&o).lines().next()?.split_whitespace().nth(2).and_then(ff_version)).unwrap_or_else(||"Unknown".into())
}
fn local_ai(t:&Tools,c:&AtomicBool)->String{
    let Some(dir)=t.ai.parent() else{return "Missing".into()};
    if !t.ai.is_file()||!model_ready(dir){return "Missing".into()}
    if let Some(v)=manifest_version(dir){return v}
    // The old portable engine can be recognized by the executable hash
    // from our verified upstream archive. Unknown manual builds aren't
    // called outdated until the user explicitly chooses to replace them.
    if digest_file(&t.ai,c).ok().as_deref()==Some(AI_PIN_EXE_SHA){AI_PIN_DATE.into()}else{"Unknown".into()}
}
const AI_PIN_EXE_SHA:&str="07e49f7cbb4ede01ae4dd4c399d3a7e5846e3d2085c3128eff881e55cb7b1a0c";

fn ai_from_releases(bytes:&[u8])->Result<Release>{
    let value:serde_json::Value=serde_json::from_slice(bytes).map_err(error)?;
    let entries=value.as_array().ok_or("Unexpected GitHub releases response")?;
    let mut latest=pin();
    for release in entries {
        if release["draft"].as_bool().unwrap_or(true)||release["prerelease"].as_bool().unwrap_or(true){continue}
        let Some(tag)=release["tag_name"].as_str() else{continue};
        if tag.is_empty()||tag.len()>64||!tag.bytes().all(|c|c.is_ascii_alphanumeric()||b"._-".contains(&c)){continue}
        let Some(assets)=release["assets"].as_array() else{continue};
        for a in assets{
            let Some(name)=a["name"].as_str() else{continue};
            let Some(date)=name.strip_prefix("realesrgan-ncnn-vulkan-").and_then(|n|n.strip_suffix("-windows.zip")) else{continue};
            if date.len()!=8||!date.bytes().all(|c|c.is_ascii_digit())||date<=latest.version.as_str(){continue}
            let size=a["size"].as_u64().filter(|s|*s>0&&*s<=MAX_ARCHIVE);
            let sha=a["digest"].as_str().and_then(hash_string);
            // Construct the URL from a strict asset-name pattern in our
            // fixed publisher repository rather than trusting arbitrary URLs.
            latest=Release{version:date.into(),url:format!("{AI_BASE}{tag}/{name}"),sha,size};
        }
    }
    Ok(latest)
}
#[cfg(windows)]
mod net {
    use super::*;
    use std::ptr::{null,null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;
    struct Handle(*mut core::ffi::c_void);
    impl Handle{
        fn new(h:*mut core::ffi::c_void)->Result<Self>{if h.is_null(){Err(error(io::Error::last_os_error()))}else{Ok(Self(h))}}
    }
    impl Drop for Handle{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
    fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
    fn ok(n:i32)->Result<()> {if n==0{Err(error(io::Error::last_os_error()))}else{Ok(())}}
    pub fn get(url:&str,limit:u64,c:&AtomicBool,out:&mut impl Write,mut progress:impl FnMut(u64,Option<u64>))->Result<u64>{
        cancelled(c)?;
        let (host,path)=url.strip_prefix("https://").and_then(|s|s.split_once('/')).ok_or("HTTPS URL required")?;
        if !["www.gyan.dev","github.com","api.github.com","download.openmmlab.com"].contains(&host){return Err("Unexpected download host".into())}
        unsafe{
            let session=Handle::new(WinHttpOpen(wide(concat!("ReelScale/",env!("CARGO_PKG_VERSION"))).as_ptr(),WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,null(),null(),0))?;
            ok(WinHttpSetTimeouts(session.0,10000,15000,15000,20000))?;
            let connection=Handle::new(WinHttpConnect(session.0,wide(host).as_ptr(),443,0))?;
            let request=Handle::new(WinHttpOpenRequest(connection.0,wide("GET").as_ptr(),wide(&format!("/{path}")).as_ptr(),null(),null(),null(),WINHTTP_FLAG_SECURE))?;
            let policy=WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            ok(WinHttpSetOption(request.0,WINHTTP_OPTION_REDIRECT_POLICY,(&policy as *const u32).cast(),4))?;
            let max=8u32;ok(WinHttpSetOption(request.0,WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS,(&max as *const u32).cast(),4))?;
            let headers=wide("Accept: */*\r\n");
            ok(WinHttpSendRequest(request.0,headers.as_ptr(),(headers.len()-1) as u32,null(),0,0,0))?;
            ok(WinHttpReceiveResponse(request.0,null_mut()))?;
            let mut status=0u32;let mut len=4u32;
            ok(WinHttpQueryHeaders(request.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,null(),(&mut status as *mut u32).cast(),&mut len,null_mut()))?;
            if status!=200{return Err(format!("HTTP {status} from {host}"));}
            let mut length=0u32;let mut len=4u32;
            let expected=if WinHttpQueryHeaders(request.0,WINHTTP_QUERY_CONTENT_LENGTH|WINHTTP_QUERY_FLAG_NUMBER,null(),(&mut length as *mut u32).cast(),&mut len,null_mut())!=0{Some(length as u64)}else{None};
            if expected.is_some_and(|n|n>limit){return Err("Download exceeds size limit".into())}
            let mut bytes=0u64;let mut buf=[0u8;65536];progress(0,expected);
            loop{
                cancelled(c)?;let mut read=0u32;
                ok(WinHttpReadData(request.0,buf.as_mut_ptr().cast(),buf.len() as u32,&mut read))?;
                if read==0{break}
                bytes+=u64::from(read);if bytes>limit{return Err("Download exceeds size limit".into())}
                out.write_all(&buf[..read as usize]).map_err(error)?;
                progress(bytes,expected);
            }
            if expected.is_some_and(|n|n!=bytes){return Err("Incomplete download".into())}
            cancelled(c)?;Ok(bytes)
        }
    }
}

#[cfg(windows)]
pub(crate) fn verified_download(url:&str,sha:&str,dst:&Path,c:&AtomicBool,mut progress:impl FnMut(u64,Option<u64>))->Result<()>{
    let mut f=OpenOptions::new().write(true).create_new(true).open(dst).map_err(error)?;
    net::get(url,MAX_ARCHIVE,c,&mut f,|n,total|progress(n,total))?;
    f.sync_all().map_err(error)?;drop(f);
    if digest_file(dst,c)?!=sha{return Err("SHA-256 check failed; downloaded file not installed".into())}
    Ok(())
}

#[cfg(windows)]
fn get_bytes(url:&str,limit:u64,c:&AtomicBool)->Result<Vec<u8>>{
    let mut data=Vec::new();net::get(url,limit,c,&mut data,|_,_|{})?;Ok(data)
}
#[cfg(windows)]
fn fetch_ff(c:&AtomicBool)->Result<Release>{
    let version=String::from_utf8(get_bytes(&format!("{FF_URL}.ver"),4096,c)?).map_err(error)?;
    let version=ff_version(&version).ok_or("Unexpected FFmpeg version response")?;
    let sha=String::from_utf8(get_bytes(&format!("{FF_URL}.sha256"),4096,c)?).map_err(error)?;
    let sha=hash_string(&sha).ok_or("Invalid published FFmpeg SHA-256")?;
    let url=format!("https://github.com/GyanD/codexffmpeg/releases/download/{version}/ffmpeg-{version}-essentials_build.zip");
    Ok(Release{version,url,sha:Some(sha),size:None})
}
#[cfg(windows)]
fn fetch_ai(c:&AtomicBool)->Result<Release>{ai_from_releases(&get_bytes(AI_API,8*1024*1024,c)?)}

pub(crate) fn safe_components(name:&str)->Option<Vec<&str>>{
    if name.is_empty()||name.starts_with('/')||name.starts_with('\\')||name.contains('\\')||name.contains(':')||name.contains('\0'){return None}
    let parts:Vec<_>=name.trim_end_matches('/').split('/').collect();
    if parts.iter().any(|p|p.is_empty()||*p=="."||*p==".."||p.ends_with('.')||p.ends_with(' ')){return None}
    Some(parts)
}
// Fixed allowlist; no sample videos, scripts, or arbitrary archive paths.
fn target_name(kind:Kind,name:&str)->Result<Option<PathBuf>>{
    let p=safe_components(name).ok_or_else(||format!("Unsafe ZIP path: {name}"))?;
    let leaf=*p.last().ok_or("Empty path")?;
    let docs=["LICENSE","LICENSE.txt","COPYING","README.txt","README_windows.md","README.md"];
    match kind{
        Kind::Ff=>{
            if p.len()>=2 && p[p.len()-2]=="bin" && ["ffmpeg.exe","ffprobe.exe"].contains(&leaf){return Ok(Some(PathBuf::from(leaf)))}
            if docs.contains(&leaf)&&p.len()<=2{return Ok(Some(PathBuf::from(leaf)))}
        },
        Kind::Ai=>{
            if p.len()>=2&&p[p.len()-2]=="models" && leaf.rsplit_once('.').is_some_and(|(model,ext)| (MODELS.contains(&model)||model=="realesrgan-x4plus-anime")&&["param","bin"].contains(&ext)){
                return Ok(Some(PathBuf::from("models").join(leaf)))
            }
            if ["realesrgan-ncnn-vulkan.exe","vcomp140.dll","vcomp140d.dll"].contains(&leaf)&&p.len()<=2{return Ok(Some(PathBuf::from(leaf)))}
            if docs.contains(&leaf)&&p.len()<=2{return Ok(Some(PathBuf::from(leaf)))}
        }
    }
    Ok(None)
}
pub(crate) fn pe64(path:&Path)->Result<()>{
    let mut f=File::open(path).map_err(error)?;let mut b=[0u8;64];
    f.read_exact(&mut b).map_err(error)?;
    if &b[..2]!=b"MZ"{return Err("Expected a Windows PE executable".into())}
    let offset=u32::from_le_bytes(b[60..64].try_into().unwrap()) as u64;
    if offset>16*1024*1024{return Err("Invalid PE header".into())}
    f.seek(SeekFrom::Start(offset)).map_err(error)?;
    let mut p=[0u8;6];f.read_exact(&mut p).map_err(error)?;
    if &p[..4]!=b"PE\0\0"||p[4..6]!=[0x64,0x86]{return Err("Expected Windows x64 binary".into())}
    Ok(())
}
fn extract_archive(kind:Kind,archive:&Path,out:&Path,c:&AtomicBool)->Result<()>{
    let mut zip=zip::ZipArchive::new(File::open(archive).map_err(error)?).map_err(error)?;
    if zip.len()>4096{return Err("Too many ZIP entries".into())}
    fs::create_dir_all(out).map_err(error)?;
    let mut expanded=0u64;
    for i in 0..zip.len(){
        cancelled(c)?;
        let mut entry=zip.by_index(i).map_err(error)?;
        let target=target_name(kind,entry.name())?;
        if entry.is_dir(){continue}
        let Some(target)=target else{continue};
        if entry.unix_mode().is_some_and(|mode| mode&0o170000==0o120000){return Err("ZIP contains a symlink".into())}
        expanded=expanded.checked_add(entry.size()).ok_or("ZIP size overflow")?;
        if expanded>MAX_EXTRACT{return Err("Expanded ZIP exceeds size limit".into())}
        let dst=out.join(target);fs::create_dir_all(dst.parent().unwrap()).map_err(error)?;
        // Refuse duplicate paths, including Windows case-insensitive aliases.
        let mut w=OpenOptions::new().write(true).create_new(true).open(&dst).map_err(error)?;
        let mut n=0u64;let mut buf=[0u8;65536];
        loop{cancelled(c)?;let read=entry.read(&mut buf).map_err(error)?;if read==0{break}
            n+=read as u64;if n>entry.size(){return Err("Expanded entry larger than declared size".into())}
            w.write_all(&buf[..read]).map_err(error)?;
        }
        if n!=entry.size(){return Err("ZIP entry size mismatch".into())}
    }
    match kind{
        Kind::Ff=>{pe64(&out.join("ffmpeg.exe"))?;pe64(&out.join("ffprobe.exe"))?;},
        Kind::Ai=>{pe64(&out.join("realesrgan-ncnn-vulkan.exe"))?;if !model_ready(out){return Err("AI archive lacks required models".into())}}
    }
    Ok(())
}
struct Stage(PathBuf);
impl Drop for Stage{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn commit(tools:&Path,kind:Kind,payload:&Path)->Result<Option<PathBuf>>{
    let dst=tools.join(kind.dir());
    let backup=if dst.exists(){
        let backups=tools.join("backups");fs::create_dir_all(&backups).map_err(error)?;
        let b=backups.join(format!("{}-{}",kind.dir(),unique()));
        fs::rename(&dst,&b).map_err(|e|format!("Could not back up existing {}: {e}. Close other ReelScale processes and try again.",kind.label()))?;
        Some(b)
    }else{None};
    if let Err(e)=fs::rename(payload,&dst){
        if let Some(b)=&backup{if let Err(restore)=fs::rename(b,&dst){return Err(format!("Install failed: {e}. Restore {} to {} manually: {restore}",b.display(),dst.display()))}}
        return Err(format!("Install failed; previous tools retained: {e}"));
    }
    Ok(backup)
}
#[cfg(windows)]
fn install(root:&Path,kind:Kind,release:&Release,c:&AtomicBool,emit:&mut impl FnMut(Event),step:usize,steps:usize)->Result<()>{
    let sha=release.sha.as_deref().ok_or("Publisher has not supplied a verifiable SHA-256; install this newer version manually.")?;
    cancelled(c)?;
    let tools=root.join("tools");fs::create_dir_all(&tools).map_err(error)?;
    let stage=Stage(tools.join(format!(".reelscale-stage-{}",unique())));
    fs::create_dir(&stage.0).map_err(error)?;
    let archive=stage.0.join("package.zip");let payload=stage.0.join("payload");
    {
        let mut file=OpenOptions::new().write(true).create_new(true).open(&archive).map_err(error)?;
        let mut download=|url:&str,file:&mut File|{
        let mut last=std::time::Instant::now()-std::time::Duration::from_secs(1);
        net::get(url,MAX_ARCHIVE,c,file,|n,total|{
            if last.elapsed()<std::time::Duration::from_millis(180)&&total!=Some(n){return}
            last=std::time::Instant::now();
            let total=total.or(release.size);
            let fraction=total.filter(|t|*t>0).map(|t|(n as f64/t as f64).clamp(0.0,1.0));
            emit(Event::Progress(Progress{
                message:format!("Downloading {} {} — {:.1} MiB{}",kind.label(),release.version,n as f64/1048576.0,total.map(|t|format!(" / {:.1} MiB",t as f64/1048576.0)).unwrap_or_default()),
                fraction,overall:Some((step as f64+fraction.unwrap_or(0.0)*0.85)/steps as f64)
            }));
        })
        };
        let bytes=match download(&release.url,&mut file){
            Ok(n)=>n,
            Err(e) if kind==Kind::Ff && cancelled(c).is_ok()=>{
                // The version-specific official GitHub mirror uses the same
                // publisher hash as Gyan's stable release URL.
                file.set_len(0).map_err(error)?;file.seek(SeekFrom::Start(0)).map_err(error)?;
                download(FF_URL,&mut file).map_err(|fallback|format!("Mirror: {e}; Gyan source: {fallback}"))?
            },
            Err(e)=>return Err(e)
        };
        if release.size.is_some_and(|n|n!=bytes){return Err("Release asset size differs from publisher metadata".into())}
        file.sync_all().map_err(error)?;
    }
    emit(Event::Progress(Progress{message:format!("Verifying SHA-256: {}",kind.label()),fraction:None,overall:Some((step as f64+0.85)/steps as f64)}));
    if digest_file(&archive,c)?!=sha{return Err("SHA-256 check failed; no tools changed. Try again later.".into())}
    emit(Event::Progress(Progress{message:format!("Extracting {} {}",kind.label(),release.version),fraction:None,overall:Some((step as f64+0.9)/steps as f64)}));
    extract_archive(kind,&archive,&payload,c)?;
    fs::write(payload.join(".reelscale-release.json"),serde_json::to_vec_pretty(&Installed{version:release.version.clone(),archive_sha256:sha.to_owned()}).map_err(error)?).map_err(error)?;
    cancelled(c)?;
    let backup=commit(&tools,kind,&payload)?;
    emit(Event::Progress(Progress{message:format!("Installed {} {}{}",kind.label(),release.version,if backup.is_some(){" (previous version backed up)"}else{""}),fraction:Some(1.0),overall:Some((step+1) as f64/steps as f64)}));
    Ok(())
}
#[cfg(windows)]
pub(crate) fn install_lock(root:&Path)->Result<File>{
    use std::os::windows::fs::OpenOptionsExt;
    fs::create_dir_all(root.join("tools")).map_err(error)?;
    OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(root.join("tools/.reelscale-install.lock"))
        .map_err(|e|format!("Another tool installation may be active: {e}"))
}
#[cfg(windows)]
pub fn run(root:&Path,action:Action,c:&AtomicBool,mut emit:impl FnMut(Event)){
    let mut notes=Vec::new();
    emit(Event::Progress(Progress{message:"Checking installed tools and release metadata...".into(),..Default::default()}));
    let tools=Tools::discover(root);
    let mut report=Report{ff_installed:local_ff(&tools,c),ai_installed:local_ai(&tools,c),..Default::default()};
    let ff=if cancelled(c).is_ok(){match fetch_ff(c){Ok(r)=>Some(r),Err(e)=>{notes.push(format!("FFmpeg check: {e}"));None}}}else{None};
    let ai=if cancelled(c).is_ok(){match fetch_ai(c){Ok(r)=>r,Err(e)=>{notes.push(format!("AI update check: {e}; using verified baseline"));pin()}}}else{pin()};
    report.ff_latest=ff.as_ref().map(|r|r.version.clone()).unwrap_or_default();
    report.ai_latest=ai.version.clone();
    if action.installs()&&cancelled(c).is_ok(){
        let mut plan:Vec<(Kind,Release)>=Vec::new();
        for (kind,installed,release) in [(Kind::Ff,&report.ff_installed,ff.as_ref()),(Kind::Ai,&report.ai_installed,Some(&ai))]{
            let needs=installed=="Missing" || (action==Action::Update&&(installed=="Unknown" || release.is_some_and(|r|newer(kind,&r.version,installed))));
            if !needs{continue}
            if overridden(kind){notes.push(format!("{} uses environment override; manage it manually",kind.label()));continue}
            let Some(release)=release else {notes.push(format!("{} unavailable; retry Tools > Check for tool updates or Install / update tools",kind.label()));continue};
            if release.sha.is_none(){
                if kind==Kind::Ai&&installed=="Missing"{notes.push("New AI build has no checksum; installing verified baseline".into());plan.push((kind,pin()));}
                else{notes.push(format!("{} newer build has no verified checksum; install manually",kind.label()));}
            }else{plan.push((kind,release.clone()));}
        }
        let steps=plan.len();
        if steps>0{
            match install_lock(root){
                Ok(_lock)=>{
                    for (step,(kind,release)) in plan.into_iter().enumerate(){
                        if cancelled(c).is_err(){break}
                        match install(root,kind,&release,c,&mut emit,step,steps){
                            Ok(())=>notes.push(format!("{} {} installed",kind.label(),release.version)),
                            Err(e)=>notes.push(format!("{}: {e}",kind.label()))
                        }
                    }
                },Err(e)=>notes.push(e)
            }
        }
    }
    let tools=Tools::discover(root);
    report.ff_installed=local_ff(&tools,c);report.ai_installed=local_ai(&tools,c);
    report.ff_update=!overridden(Kind::Ff)&&newer(Kind::Ff,&report.ff_latest,&report.ff_installed);
    report.ai_update=!overridden(Kind::Ai)&&newer(Kind::Ai,&report.ai_latest,&report.ai_installed);
    if cancelled(c).is_err(){notes.push("Cancelled; completed installs retained".into());}
    if report.ff_installed=="Missing"||report.ai_installed=="Missing"{notes.push("Some tools are missing".into());}
    if report.ff_installed=="Unknown"||report.ai_installed=="Unknown"{notes.push("Manual tool version unknown; Tools > Install / update tools can adopt managed builds".into());}
    report.notice=if notes.is_empty(){"Tools checked — no newer versions found".into()}else{notes.join(" | ")};
    emit(Event::Finished(report));
}
#[cfg(windows)]
pub fn cli(root:&Path,action:Action)->i32{
    use std::sync::Arc;
    let c=Arc::new(AtomicBool::new(false));let cancel=c.clone();
    let _=ctrlc::set_handler(move||{cancel.store(true,Ordering::Relaxed);});
    let mut prefs=Preferences::load(root);let mut result=0;
    run(root,action,&c,|event|match event{
        Event::Progress(p)=>println!("{}",p.message),
        Event::Finished(report)=>{
            println!("FFmpeg: {} (available {})\nReal-ESRGAN: {} (available {})\n{}\n{}",report.ff_installed,report.ff_latest,report.ai_installed,report.ai_latest,report.update_notice(),report.notice);
            result=if c.load(Ordering::Relaxed){130}else if report.ff_installed=="Missing"||report.ai_installed=="Missing"{1}else{0};
            prefs.report=report;prefs.last_check=now();let _=prefs.save(root);
        }
    });result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn startup_requires_consent_for_missing_tools(){
        let mut prefs=Preferences::default();
        let t=2_000_000;
        assert_eq!(prefs.startup_action_at(true,false,t),StartupAction::Ask);
        assert_eq!(prefs.startup_action_at(false,true,t),StartupAction::Idle);
        prefs.reminders=true;
        assert_eq!(prefs.startup_action_at(false,true,t),StartupAction::CheckOnly);
        assert_eq!(prefs.startup_action_at(false,false,t),StartupAction::Idle);
        assert_eq!(prefs.record_missing_choice(false),None);
        assert_eq!(prefs.startup_action_at(true,false,t),StartupAction::Idle);
        let restored:Preferences=serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(!restored.prompt_missing_tools);
        assert_eq!(restored.startup_action_at(true,false,t),StartupAction::Idle);
        prefs.prompt_missing_tools=true;
        assert_eq!(prefs.record_missing_choice(true),Some(Action::Missing));
        assert_eq!(prefs.startup_action_at(true,false,t),StartupAction::Ask);
    }
    #[test] fn old_auto_download_settings_never_grant_consent(){
        for flag in [true,false] {
            let prefs:Preferences=serde_json::from_value(serde_json::json!({"auto_download":flag,"reminders":true,"last_check":0})).unwrap();
            assert_eq!(prefs.startup_action_at(true,false,2_000_000),StartupAction::Ask);
        }
    }
    #[test] fn weekly_reminder_interval(){
        let mut prefs=Preferences{last_check:1_000_000,reminders:true,..Default::default()};
        assert!(!prefs.due_at(1_000_000+24*60*60));
        assert!(!prefs.due_at(1_000_000+7*24*60*60-1));
        assert!(prefs.due_at(1_000_000+7*24*60*60));
        assert!(prefs.due_at(999_999));
        prefs.reminders=false;assert!(!prefs.due_at(2_000_000));
    }
    #[test] fn versions(){assert_eq!(ff_version("9.1-essentials_build-www.gyan.dev").as_deref(),Some("9.1"));assert!(newer(Kind::Ff,"9.10","9.2"));assert!(!newer(Kind::Ff,"9.0","9.0.0"));assert!(!newer(Kind::Ff,"9.1","Unknown"));assert!(newer(Kind::Ai,"20260101","20220424"));}
    #[test] fn zip_allowlist(){assert_eq!(target_name(Kind::Ff,"ffmpeg-9.1/bin/ffprobe.exe").unwrap(),Some(PathBuf::from("ffprobe.exe")));assert_eq!(target_name(Kind::Ai,"models/realesrgan-x4plus.param").unwrap(),Some(PathBuf::from("models/realesrgan-x4plus.param")));assert!(target_name(Kind::Ai,"../evil.exe").is_err());assert!(target_name(Kind::Ai,"C:/evil.exe").is_err());assert!(target_name(Kind::Ai,"a\\..\\evil.exe").is_err());assert!(target_name(Kind::Ai,"onepiece_demo.mp4").unwrap().is_none());}
    #[test] fn api_ignores_untrusted_urls(){let fixture=br#"[{"tag_name":"v9","draft":false,"prerelease":false,"assets":[{"name":"realesrgan-ncnn-vulkan-20260101-windows.zip","size":123,"browser_download_url":"https://evil.invalid/download","digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}]"#;let r=ai_from_releases(fixture).unwrap();assert_eq!(r.version,"20260101");assert_eq!(r.url,format!("{AI_BASE}v9/realesrgan-ncnn-vulkan-20260101-windows.zip"));assert!(r.sha.is_some());}
    #[test] fn verify_ai_archive_if_supplied(){
        let Some(root)=std::env::var_os("REELSCALE_TEST_ARCHIVES").map(PathBuf::from) else{return};
        let c=AtomicBool::new(false);let stage=Stage(root.join(format!("test-ai-{}",unique())));fs::create_dir(&stage.0).unwrap();
        let ai=root.join("ai.zip");assert_eq!(digest_file(&ai,&c).unwrap(),AI_PIN_SHA);
        extract_archive(Kind::Ai,&ai,&stage.0.join("ai"),&c).unwrap();
        assert!(model_ready(&stage.0.join("ai")));assert!(!stage.0.join("ai/onepiece_demo.mp4").exists());
        assert_eq!(digest_file(&stage.0.join("ai/realesrgan-ncnn-vulkan.exe"),&c).unwrap(),AI_PIN_EXE_SHA);
    }
    #[test] fn verify_ff_archive_if_supplied(){
        let Some(root)=std::env::var_os("REELSCALE_TEST_FF_ARCHIVE").map(PathBuf::from) else{return};
        let c=AtomicBool::new(false);let stage=Stage(root.join(format!("test-ff-{}",unique())));fs::create_dir(&stage.0).unwrap();
        let ff=root.join("ff.zip");let expected=fs::read_to_string(root.join("ff.sha256")).unwrap();
        assert_eq!(digest_file(&ff,&c).unwrap(),hash_string(&expected).unwrap());
        extract_archive(Kind::Ff,&ff,&stage.0.join("ff"),&c).unwrap();
        let tools=stage.0.join("tools");fs::create_dir(&tools).unwrap();fs::create_dir(tools.join("ffmpeg")).unwrap();
        fs::write(tools.join("ffmpeg/old.txt"),"old").unwrap();let backup=commit(&tools,Kind::Ff,&stage.0.join("ff")).unwrap().unwrap();
        assert!(backup.join("old.txt").is_file());assert!(tools.join("ffmpeg/ffmpeg.exe").is_file());
    }
    #[test] fn commit_rollback(){
        let stage=Stage(std::env::temp_dir().join(format!("reelscale-rollback-{}",unique())));
        fs::create_dir_all(stage.0.join("ffmpeg")).unwrap();fs::write(stage.0.join("ffmpeg/old.txt"),"old").unwrap();
        assert!(commit(&stage.0,Kind::Ff,&stage.0.join("nonexistent")).is_err());assert_eq!(fs::read_to_string(stage.0.join("ffmpeg/old.txt")).unwrap(),"old");
    }
}
