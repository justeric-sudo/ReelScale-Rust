use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
pub const MODES: &[&str] = &["Fast", "AI Movie", "AI Anime", "AI BSRGAN", "AI RealBasicVSR"];
pub const AI_BACKENDS:&[&str]=&["Auto","CPU","DirectML","CUDA","TensorRT"];
pub const RESOLUTIONS: &[&str] = &["Same as source", "1280x720", "1920x1080", "2560x1440", "3840x2160"];
pub const CODECS: &[&str] = &["H264", "H265"];
pub const ENCODERS: &[&str] = &["Auto", "CPU", "NVIDIA", "AMD", "Intel"];
pub const QUALITIES: &[&str] = &["16", "18", "20", "23", "26", "30"];
pub const RATES: &[&str] = &["Original", "24", "25", "30", "50", "60", "RIFE 2x"];
pub const CONTAINERS: &[&str] = &["mp4", "mkv"];
pub const AUDIO: &[&str] = &["Same as source", "AAC 192 kbps"];
pub const PRIORITIES:&[&str]=&["Low","Normal","High"];
pub const CPU_THREADS:&[&str]=&["Auto","1","2","4","8","16"];
pub const GPU_DEVICES:&[&str]=&["Auto","0","1","2","3"];
pub const GPU_JOBS:&[&str]=&["1","2","4"];
pub const TILES: &[&str] = &["0", "64", "128", "256", "512"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: String, pub resolution: String, pub codec: String, pub encoder: String,
    pub quality: String, pub fps: String, pub container: String, pub audio: String,
    pub tile: String, pub ai_backend:String, pub priority:String, pub cpu_threads:String, pub gpu_device:String, pub gpu_jobs:String, pub denoise: bool, pub sharpen: bool, pub output: PathBuf,
}
impl Default for Settings {
    fn default() -> Self { Self { mode:"Fast".into(), resolution:"1920x1080".into(),
        codec:"H265".into(), encoder:"Auto".into(), quality:"20".into(), fps:"Original".into(),
        container:"mp4".into(), audio:"Same as source".into(), tile:"0".into(), ai_backend:"Auto".into(), priority:"Normal".into(), cpu_threads:"Auto".into(), gpu_device:"Auto".into(), gpu_jobs:"2".into(),
        denoise:false, sharpen:false, output:PathBuf::new() } }
}
impl Settings {
    pub fn validate(&self)->Result<()> {
        for (name, value, choices) in [
            ("mode",self.mode.as_str(),MODES),("resolution",&self.resolution,RESOLUTIONS),
            ("codec",&self.codec,CODECS),("encoder",&self.encoder,ENCODERS),
            ("quality",&self.quality,QUALITIES),("fps",&self.fps,RATES),
            ("container",&self.container,CONTAINERS),("audio",&self.audio,AUDIO),("tile",&self.tile,TILES),("AI backend",&self.ai_backend,AI_BACKENDS),("priority",&self.priority,PRIORITIES),("CPU threads",&self.cpu_threads,CPU_THREADS),("NCNN GPU",&self.gpu_device,GPU_DEVICES),("NCNN jobs",&self.gpu_jobs,GPU_JOBS),
        ] { if !choices.contains(&value) { return Err(format!("Invalid {name}: {value}")); } }
        if self.mode=="AI RealBasicVSR" && !["Auto","CPU","CUDA"].contains(&self.ai_backend.as_str()){return Err("RealBasicVSR supports PyTorch Auto, CPU or CUDA. DirectML/TensorRT are for BSRGAN.".into())}
        if self.output.as_os_str().is_empty() { return Err("Choose an output folder.".into()); }
        Ok(())
    }
    fn is_ai(&self)->bool { self.mode.starts_with("AI") }
    fn copy_audio(&self)->bool { self.audio == "Same as source" }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub files:Vec<PathBuf>, pub settings:Settings,
    // Legacy JSON jobs with sample:true still request a 10-second preview.
    #[serde(default)] pub sample:bool,
    #[serde(default,skip_serializing_if="Option::is_none")] pub sample_seconds:Option<u32>,
    // Consent is never read from a job file or saved in one.
    #[serde(skip)] pub allow_advanced_install:bool,
}
impl Job{
    pub fn preview_seconds(&self)->Result<Option<u32>>{
        let seconds=self.sample_seconds.or(if self.sample{Some(10)}else{None});
        match seconds{None|Some(1..=60)=>Ok(seconds),Some(_)=>Err("sample_seconds must be between 1 and 60".into())}
    }
}
#[derive(Clone,Copy,Debug)]
struct SampleWindow{start:f64,length:f64,requested:u32}
fn middle_sample(total:f64,requested:u32,unit:f64)->Result<SampleWindow>{
    if !total.is_finite()||total<=0.0{return Err("A known video duration is required for a random middle test.".into())}
    if !(1..=60).contains(&requested)||!unit.is_finite(){return Err("Invalid test length or random position".into())}
    // Choose the center within the middle half of the video. Keep the
    // entire test outside the first and last 10% wherever possible.
    // Short sources use a shorter centered clip, never the opening/end.
    let length=(requested as f64).min(total*0.8);
    if length<0.1{return Err("Video is too short for a middle-section test.".into())}
    let low=(total*0.1).max(total*0.25-length*0.5);
    let high=(total*0.9-length).min(total*0.75-length*0.5).max(low);
    let start=low+(high-low)*unit.clamp(0.0,1.0);
    Ok(SampleWindow{start,length,requested})
}
fn random_position()->f64{
    // A freshly seeded std hasher gives a non-deterministic preview position
    // without adding a dependency. This is not used for security.
    use std::hash::{BuildHasher,Hasher};
    let mut h=std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(stamp());
    (h.finish()>>11) as f64/((1u64<<53) as f64)
}
fn timecode(seconds:f64)->String{
    let ms=(seconds.max(0.0)*1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}.{:03}",ms/3_600_000,(ms/60_000)%60,(ms/1000)%60,ms%1000)
}
fn seek_input(c:&mut Command,sample:Option<SampleWindow>,path:&Path){
    if let Some(w)=sample{c.args(["-ss",&format!("{:.6}",w.start)]);}
    c.arg("-i");push_path(c,path);
}
fn trim_output(c:&mut Command,sample:Option<SampleWindow>){
    if let Some(w)=sample{
        // Input seek is fast; an output seek of zero also drops copied
        // preroll audio/subtitle packets prior to the requested start.
        c.args(["-ss","0","-t",&format!("{:.6}",w.length)]);
    }
}
#[derive(Debug, Clone)]
pub struct Tools { pub root:PathBuf,pub ffmpeg:PathBuf,pub ffprobe:PathBuf,pub ai:PathBuf }
impl Tools {
    pub fn discover(root:&Path)->Self {
        let ext=if cfg!(windows){".exe"}else{""};
        let get=|key:&str,nested:String,flat:String| -> PathBuf {
            if let Some(p)=std::env::var_os(key){return p.into()}
            let n=root.join(&nested); if n.is_file(){return n}
            let f=root.join(&flat);if f.is_file(){return f}
            if !cfg!(windows) {
                let p=PathBuf::from("/usr/bin").join(Path::new(&flat).file_name().unwrap_or(OsStr::new("")));
                if p.is_file(){return p}
            }
            n
        };
        Self { root:root.to_path_buf(),ffmpeg:get("REELSCALE_FFMPEG",format!("tools/ffmpeg/ffmpeg{ext}"),format!("tools/ffmpeg{ext}")),
            ffprobe:get("REELSCALE_FFPROBE",format!("tools/ffmpeg/ffprobe{ext}"),format!("tools/ffprobe{ext}")),
            ai:get("REELSCALE_AI",format!("tools/realesrgan/realesrgan-ncnn-vulkan{ext}"),format!("tools/realesrgan-ncnn-vulkan{ext}")) }
    }
    pub fn ready(&self)->bool {self.ffmpeg.is_file() && self.ffprobe.is_file()}
}
#[derive(Clone,Debug,Serialize,PartialEq,Eq)]
pub struct EncoderInfo{
    pub family:String,pub implementation:String,pub codec:String,
}
impl EncoderInfo{
    fn new(settings:&Settings,encoder:&str)->Self{
        Self{family:match encoder{"NVIDIA"=>"NVIDIA NVENC","Intel"=>"Intel QSV","AMD"=>"AMD AMF",_=>"CPU"}.into(),
             implementation:encoder_implementation(&settings.codec,encoder).into(),codec:settings.codec.clone()}
    }
    pub fn caption(&self)->String{format!("{} ({})",self.family,self.implementation)}
}
#[derive(Clone,Debug,Serialize,Default)]
pub struct Progress {
    pub phase:String,pub message:String,pub file:String,pub current:usize,pub total:usize,
    pub saved:usize,pub failed:usize,pub file_fraction:Option<f64>,pub queue_fraction:f64,
    pub frames:u64,pub estimated_frames:Option<u64>,pub elapsed:f64,pub eta:Option<f64>,
    pub processing_fps:Option<f64>,pub video_seconds:f64,pub duration:Option<f64>,
    pub encoder_selected:String,pub encoder:Option<EncoderInfo>,
    pub encoder_running:bool,pub encoder_started:bool,
    pub ai_provider:Option<String>,pub ai_running:bool,pub paused:bool,
}
// Use the engine's structured state, never log-message parsing or an idle
// hardware guess. A completed job is explicitly shown as last used/attempted.
pub fn encoder_labels(settings:&Settings,p:&Progress,busy:bool)->(String,String){
    let selected=format!("Selected encoder: {} ({})",settings.encoder,settings.codec);
    let state=if busy{
        match &p.encoder{
            Some(e) if p.encoder_running=>format!("Active encoder: {}",e.caption()),
            Some(e)=>format!("Resolved encoder: {}",e.caption()),
            None if settings.encoder=="Auto"=>"Active encoder: Detecting / preparing".into(),
            None=>"Active encoder: Preparing".into(),
        }
    }else{
        match &p.encoder{
            Some(e) if p.saved>0=>format!("Last used: {}",e.caption()),
            Some(e) if p.encoder_started=>format!("Last attempted: {}",e.caption()),
            _=>"Active encoder: Not running".into(),
        }
    };
    (selected,state)
}
#[derive(Clone,Debug,Serialize)]
#[serde(tag="event",content="data")]
pub enum Event { Progress(Progress), Log(String), Finished(Summary) }
#[derive(Clone,Debug,Serialize,Default)]
pub struct Summary {pub saved:usize,pub failed:usize,pub cancelled:bool,pub fatal:Option<String>,pub outputs:Vec<OutputInfo>,pub elapsed_seconds:f64}
#[derive(Clone,Debug,Serialize)]
pub struct OutputInfo{
    pub source:PathBuf,pub path:PathBuf,pub bytes:u64,pub width:u64,pub height:u64,
    pub duration_seconds:Option<f64>,pub elapsed_seconds:f64,pub sample_start:Option<f64>,pub sample_length:Option<f64>,
    pub encoder:String,pub mode:String,
}
impl OutputInfo{
    pub fn caption(&self)->String{format!("{}x{} | {:.1} MiB | video {} | elapsed {} | {}",
        self.width,self.height,self.bytes as f64/1048576.0,self.duration_seconds.map(timecode).unwrap_or_else(||"Unknown".into()),timecode(self.elapsed_seconds),self.encoder)}
}
pub fn ai_label(s:&Settings,p:&Progress,busy:bool)->String{
    let configured=if !s.is_ai()&&s.fps!="RIFE 2x"{"None"}else if matches!(s.mode.as_str(),"AI Movie"|"AI Anime")&&s.fps!="RIFE 2x"{"NCNN Vulkan"}else{&s.ai_backend};
    let actual=match &p.ai_provider{
        Some(provider) if busy&&p.ai_running=>format!("Active: {provider}"),
        Some(provider) if busy=>format!("Prepared: {provider}"),
        Some(provider)=>format!("Last reported: {provider}"),
        None if busy&&configured!="None"=>"Preparing".into(),
        _=>"Not running".into()
    };format!("AI backend: {configured}  |  {actual}")
}
fn check(cancel:&AtomicBool)->Result<()> {
    if cancel.load(Ordering::Relaxed){Err("Cancelled".into())}else{Ok(())}
}
thread_local! { static PRIORITY:std::cell::Cell<u32>=const{std::cell::Cell::new(0)}; }
fn process_priority(priority:&str)->u32 {match priority{"Low"=>0x00004000,"High"=>0x00008000,_=>0}}
fn apply_priority(c:&mut Command){
    #[cfg(windows)] {use std::os::windows::process::CommandExt; c.creation_flags(0x08000000|PRIORITY.with(|p|p.get()));}
    #[cfg(not(windows))] let _=c;
}
fn thread_limits(c:&mut Command,s:&Settings,filters:bool){
    if s.cpu_threads!="Auto"{
        c.args(["-threads",&s.cpu_threads]);
        if filters{c.args(["-filter_threads",&s.cpu_threads]);}
    }
}
fn ncnn_args(c:&mut Command,s:&Settings,allow_cpu:bool){
    c.args(["-j",&format!("1:{}:1",s.gpu_jobs)]);
    if allow_cpu && s.ai_backend=="CPU"{c.args(["-g","-1"]);}
    else if s.gpu_device!="Auto"{c.args(["-g",&s.gpu_device]);}
}
fn command(path:&Path)->Command {
    #[allow(unused_mut)]
    let mut c=Command::new(path);
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x08000000); }
    c
}
fn push_path(c:&mut Command,p:&Path) { c.arg(p.as_os_str()); }
fn stamp()->u128{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()}

struct Process {
    child:Arc<Mutex<Child>>,
    input:Option<ChildStdin>, output:Option<ChildStdout>,
    tail:Arc<Mutex<Vec<String>>>, watcher:Option<thread::JoinHandle<()>>, stderr:Option<thread::JoinHandle<()>>,
    stop:Arc<AtomicBool>,cancel:Arc<AtomicBool>,
}
impl Process {
    fn spawn(c:&mut Command,cancel:&Arc<AtomicBool>,stdin:bool)->Result<Self> {
        check(cancel)?;
        apply_priority(c);
        c.stdin(if stdin {Stdio::piped()}else{Stdio::null()}).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child=c.spawn().map_err(|e|format!("Cannot start {:?}: {e}",c.get_program()))?;
        let input=child.stdin.take();let output=child.stdout.take();let stderr=child.stderr.take().unwrap();
        let tail=Arc::new(Mutex::new(Vec::new()));let t=tail.clone();
        let stderr=thread::spawn(move||{
            let mut r=BufReader::new(stderr);let mut line=Vec::new();
            loop {line.clear();match r.read_until(b'\n',&mut line){
                Ok(0)|Err(_)=>break,
                Ok(_)=>{let s=String::from_utf8_lossy(&line).trim().to_owned();if !s.is_empty(){
                    let mut q=t.lock().unwrap();if q.len()>=16{q.remove(0);}
                    q.push(s.chars().take(1500).collect());
                }}
            }}
        });
        let child=Arc::new(Mutex::new(child));let ch=child.clone();let can=cancel.clone();
        let stop=Arc::new(AtomicBool::new(false));let st=stop.clone();
        let watcher=thread::spawn(move||{
            while !st.load(Ordering::Relaxed){
                if can.load(Ordering::Relaxed){if let Ok(mut c)=ch.lock(){let _=c.kill();}break}
                thread::sleep(Duration::from_millis(60));
            }
        });
        Ok(Self{child,input,output,tail,watcher:Some(watcher),stderr:Some(stderr),stop,cancel:cancel.clone()})
    }
    fn take_output(&mut self)->Result<ChildStdout>{self.output.take().ok_or_else(||"Missing child stdout".into())}
    fn take_input(&mut self)->Result<ChildStdin>{self.input.take().ok_or_else(||"Missing child stdin".into())}
    fn poll(&self)->Result<Option<ExitStatus>>{self.child.lock().unwrap().try_wait().map_err(err)}
    fn finish(&mut self, tag:&str)->Result<()> {
        let status=loop {if let Some(s)=self.poll()?{break s}check(&self.cancel)?;thread::sleep(Duration::from_millis(50));};
        self.stop.store(true,Ordering::Relaxed);
        if let Some(h)=self.stderr.take(){let _=h.join();}
        check(&self.cancel)?;
        if !status.success(){return Err(format!("{tag} failed ({status}): {}",self.tail.lock().unwrap().join(" | ")))}
        Ok(())
    }
}
impl Drop for Process {
    fn drop(&mut self){
        self.input.take();self.output.take();
        self.stop.store(true,Ordering::Relaxed);
        if let Ok(mut c)=self.child.lock(){if c.try_wait().ok().flatten().is_none(){let _=c.kill();}let _=c.wait();}
        if let Some(h)=self.watcher.take(){let _=h.join();}
        if let Some(h)=self.stderr.take(){let _=h.join();}
    }
}
fn capture(c:&mut Command,cancel:&Arc<AtomicBool>,tag:&str)->Result<Vec<u8>>{
    let mut p=Process::spawn(c,cancel,false)?;
    let mut data=Vec::new();
    p.take_output()?.read_to_end(&mut data).map_err(err)?;
    p.finish(tag)?;Ok(data)
}
fn probe(tools:&Tools,path:&Path,cancel:&Arc<AtomicBool>)->Result<Value> {
    let mut c=command(&tools.ffprobe);c.args(["-v","error","-show_streams","-show_format","-of","json"]);push_path(&mut c,path);
    serde_json::from_slice(&capture(&mut c,cancel,"FFprobe")?).map_err(err)
}
fn streams(info:&Value)->&[Value]{info["streams"].as_array().map(Vec::as_slice).unwrap_or(&[])}
fn vstream(info:&Value)->Result<&Value>{streams(info).iter().find(|v|v["codec_type"]=="video" && v["disposition"]["attached_pic"].as_u64()!=Some(1)).ok_or_else(||"No video stream found".into())}
fn audio_streams(info:&Value)->Vec<&Value>{streams(info).iter().filter(|v|v["codec_type"]=="audio").collect()}
fn n(v:&Value)->Option<f64>{v.as_f64().or_else(||v.as_str()?.parse().ok()).filter(|x|x.is_finite()&&*x>0.0)}
fn u(v:&Value)->u64{v.as_u64().or_else(||v.as_str()?.parse().ok()).unwrap_or(0)}
fn ratio(s:&str,sep:char)->Option<(u64,u64)>{let (a,b)=s.split_once(sep)?;let a:u64=a.parse().ok()?;let b:u64=b.parse().ok()?;if a==0||b==0{None}else{Some((a,b))}}
#[derive(Clone,Copy,Debug)]
struct Geometry {w:u64,h:u64,sn:u64,sd:u64}
fn source_geometry(v:&Value)->Result<Geometry>{
    let (mut w,mut h)=(u(&v["width"]),u(&v["height"]));if w==0||h==0{return Err("Invalid source size".into())}
    let (mut sn,mut sd)=v["sample_aspect_ratio"].as_str().and_then(|s|ratio(s,':')).unwrap_or((1,1));
    let rot=v["side_data_list"].as_array().and_then(|a|a.iter().find_map(|s|s["rotation"].as_i64())).or_else(||v["tags"]["rotate"].as_str()?.parse().ok()).unwrap_or(0);
    if rot.rem_euclid(180)==90{std::mem::swap(&mut w,&mut h);std::mem::swap(&mut sn,&mut sd);}
    Ok(Geometry{w,h,sn,sd})
}
fn geometry(v:&Value,preset:&str)->Result<Geometry>{
    let src=source_geometry(v)?;
    if preset=="Same as source"{
        if src.w%2!=0||src.h%2!=0{return Err(format!("Odd source dimensions {}x{} cannot be preserved in 4:2:0. Select a resolution preset.",src.w,src.h))}
        return Ok(src)
    }
    let (mut mw,mut mh)=ratio(preset,'x').ok_or_else(||"Invalid resolution".to_string())?;
    let dw=src.w as f64*src.sn as f64/src.sd as f64;let dh=src.h as f64;
    if dh>dw{std::mem::swap(&mut mw,&mut mh)}
    let r=(mw as f64/dw).min(mh as f64/dh);
    Ok(Geometry{w:((dw*r/2.0).floor() as u64*2).max(2),h:((dh*r/2.0).floor() as u64*2).max(2),sn:1,sd:1})
}
fn source_fps(v:&Value)->Result<String>{
    for key in ["avg_frame_rate","r_frame_rate"] { if let Some(s)=v[key].as_str(){if ratio(s,'/').is_some(){return Ok(s.into())}} }
    Err("Source frame rate unavailable".into())
}
pub fn encoder_implementation(codec:&str,encoder:&str)->&'static str{
    match (codec=="H265",encoder){
        (true,"NVIDIA")=>"hevc_nvenc",(false,"NVIDIA")=>"h264_nvenc",
        (true,"AMD")=>"hevc_amf",(false,"AMD")=>"h264_amf",
        (true,"Intel")=>"hevc_qsv",(false,"Intel")=>"h264_qsv",
        (true,_)=>"libx265",(false,_)=>"libx264",
    }
}
fn encoder_args(s:&Settings,encoder:&str)->Vec<String>{
    let implementation=encoder_implementation(&s.codec,encoder);let q=&s.quality;
    let mut a:Vec<String>=Vec::new();
    let mut add=|vals:&[&str]|a.extend(vals.iter().map(|v|v.to_string()));
    match encoder {
        "NVIDIA"=>add(&["-c:v",implementation,"-preset","p5","-rc","vbr","-cq",q,"-b:v","0"]),
        "AMD"=>add(&["-c:v",implementation,"-quality","balanced","-rc","cqp","-qp_i",q,"-qp_p",q]),
        "Intel"=>add(&["-c:v",implementation,"-preset","medium","-global_quality",q]),
        _=>add(&["-c:v",implementation,"-preset","medium","-crf",q])
    }
    if s.cpu_threads!="Auto"{
        a.extend(["-threads:v".into(),s.cpu_threads.clone()]);
        if encoder=="CPU"&&s.codec=="H265"{a.extend(["-x265-params".into(),format!("pools={}:frame-threads={}",s.cpu_threads,s.cpu_threads)]);}
    }
    a
}
fn encoder_probe(s:&Settings,t:&Tools,cancel:&Arc<AtomicBool>,e:&str)->Result<()>{
    let mut c=command(&t.ffmpeg);
    c.args(["-hide_banner","-loglevel","error","-f","lavfi","-i","color=black:s=256x256:r=24","-frames:v","2","-pix_fmt","yuv420p"])
        .args(encoder_args(s,e)).args(["-f","null","-"]);
    capture(&mut c,cancel,"encoder probe").map(|_|())
}
fn pick_encoder(s:&Settings,t:&Tools,cancel:&Arc<AtomicBool>,report:&mut Reporter)->Result<String>{
    if s.encoder!="Auto"{report.log(format!("Encoder: {}",s.encoder));return Ok(s.encoder.clone())}
    for e in ["NVIDIA","Intel","AMD","CPU"] {
        report.update(format!("Checking {e} encoder"),None,0,None,0.0,"preparing");
        match encoder_probe(s,t,cancel,e){
            Ok(_)=>{report.log(format!("Auto selected {e}"));return Ok(e.into())},
            Err(_)=>{check(cancel)?;report.log(format!("{e} encoder unavailable"))}
        }
    }
    Err("No usable encoder".into())
}
fn mux_args(c:&mut Command,s:&Settings,info:&Value,idx:u32,sample:bool,report:&mut Reporter){
    c.args(["-map",&format!("{idx}:a?")]);
    if s.copy_audio(){c.args(["-c:a","copy"]);}else{c.args(["-c:a","aac","-b:a","192k"]);}
    if s.container=="mkv"{c.args(["-map",&format!("{idx}:s?"),"-c:s","copy","-map",&format!("{idx}:t?"),"-c:t","copy"]);}
    else {
        for v in streams(info).iter().filter(|v|v["codec_type"]=="subtitle"){
            let name=v["codec_name"].as_str().unwrap_or("");
            if ["subrip","ass","ssa","mov_text","webvtt","text"].contains(&name){c.args(["-map",&format!("{idx}:{}",u(&v["index"]))]);}
            else{report.log(format!("MP4 skips subtitle codec {name}; use MKV for preservation."));}
        }
        c.args(["-c:s","mov_text","-movflags","+faststart"]);
    }
    c.args(["-map_metadata",&idx.to_string(),"-map_chapters",&if sample{"-1".into()}else{idx.to_string()}]);
}
fn filter(s:&Settings,g:Geometry,ai:bool)->String{
    let mut f=format!("scale={}:{}:flags=lanczos,setsar=sar={}/{}:max=1000000",g.w,g.h,g.sn,g.sd);
    if s.denoise&&!ai{f=format!("hqdn3d=1.5:1.5:3:3,{f}")}
    if s.sharpen{f.push_str(",unsharp=5:5:0.35:5:5:0");}f
}
struct Reporter<'a> {
    send:&'a mut dyn FnMut(Event), p:Progress, started:Instant, duration:Option<f64>,
    rolling:RollingRate, disk:Option<PathBuf>, disk_checked:Instant,
}
#[derive(Default)]
struct RollingRate{last_t:f64,last_f:f64,rate:Option<f64>,last_motion:f64}
impl RollingRate{
    fn estimate(&mut self,t:f64,f:f64)->Option<f64>{
        if t-self.last_t>=1.0 && f>self.last_f{
            let speed=(f-self.last_f)/(t-self.last_t);
            self.rate=Some(self.rate.map(|previous|previous*0.65+speed*0.35).unwrap_or(speed));
            self.last_t=t;self.last_f=f;self.last_motion=t;
        }
        if t<2.0||f<0.005||f>=0.99||t-self.last_motion>15.0{return None}
        self.rate.map(|v|(1.0-f)/v).filter(|v|v.is_finite()&&*v>=0.0&&*v<31_536_000.0)
    }
}
impl<'a> Reporter<'a>{
    fn new(total:usize,send:&'a mut dyn FnMut(Event))->Self{Self{send,p:Progress{total,phase:"preparing".into(),..Default::default()},started:Instant::now(),duration:None,rolling:RollingRate::default(),disk:None,disk_checked:Instant::now()}}
    fn log(&mut self,s:String){(self.send)(Event::Log(s))}
    fn encoder_ready(&mut self,settings:&Settings,encoder:&str){
        self.p.encoder=Some(EncoderInfo::new(settings,encoder));
        let label=self.p.encoder.as_ref().unwrap().caption();
        self.log(format!("Video encoder resolved: {label}"));
        (self.send)(Event::Progress(self.p.clone()));
    }
    fn encoder_begin(&mut self){
        // Called only after spawning the actual encode process, not a probe.
        self.p.encoder_running=true;self.p.encoder_started=true;
        (self.send)(Event::Progress(self.p.clone()));
    }
    fn ai_provider(&mut self,provider:String,running:bool){
        if self.p.ai_provider.as_ref()!=Some(&provider)||self.p.ai_running!=running{
            self.p.ai_provider=Some(provider);self.p.ai_running=running;
            (self.send)(Event::Progress(self.p.clone()));
        }
    }
    fn check_disk(&mut self)->Result<()>{
        if self.disk_checked.elapsed()>=Duration::from_secs(2){
            self.disk_checked=Instant::now();
            if let Some(free)=self.disk.as_ref().and_then(|p|free_space(p)){
                if free<DISK_RESERVE{return Err("Output drive is running out of space (less than 128 MiB free); incomplete output removed.".into())}
            }
        }Ok(())
    }
    fn encoder_end(&mut self){
        self.p.encoder_running=false;self.p.ai_running=false;
        (self.send)(Event::Progress(self.p.clone()));
    }
    fn start(&mut self,i:usize,f:&Path){
        self.started=Instant::now();self.duration=None;self.p.encoder_running=false;self.p.ai_provider=None;self.p.ai_running=false;self.p.paused=false;self.rolling=RollingRate::default();self.disk=None;
        self.p.current=i;self.p.file=f.file_name().unwrap_or(f.as_os_str()).to_string_lossy().into();
        self.p.file_fraction=None;self.p.frames=0;self.p.estimated_frames=None;self.p.video_seconds=0.0;self.p.duration=None;self.p.elapsed=0.0;self.p.eta=None;self.p.processing_fps=None;
        self.update("Reading source".into(),None,0,None,0.0,"preparing");
    }
    fn update(&mut self,msg:String,fraction:Option<f64>,frames:u64,estimate:Option<u64>,seconds:f64,phase:&str){
        self.p.message=msg;self.p.phase=phase.into();
        if let Some(f)=fraction.filter(|x|x.is_finite()){
            self.p.file_fraction=Some(self.p.file_fraction.unwrap_or(0.0).max(f.clamp(0.0,0.99)));
        }
        self.p.frames=self.p.frames.max(frames);if estimate.is_some(){self.p.estimated_frames=estimate}
        self.p.video_seconds=self.p.video_seconds.max(seconds);self.p.duration=self.duration;
        self.p.elapsed=self.started.elapsed().as_secs_f64();
        self.p.processing_fps=if self.p.elapsed>=1.0&&self.p.frames>0{Some(self.p.frames as f64/self.p.elapsed)}else{None};
        self.p.eta=if phase=="processing"{self.p.file_fraction.and_then(|f|self.rolling.estimate(self.p.elapsed,f))}else{None};
        self.p.queue_fraction=((self.p.saved+self.p.failed) as f64+self.p.file_fraction.unwrap_or(0.0))/self.p.total.max(1) as f64;
        self.p.queue_fraction=self.p.queue_fraction.clamp(0.0,1.0);
        (self.send)(Event::Progress(self.p.clone()));
    }
    fn resolved(&mut self,ok:bool){
        if ok {self.p.saved+=1;self.p.file_fraction=Some(1.0);self.p.phase="saved".into();self.p.message="Output saved".into();}
        else {self.p.failed+=1;self.p.phase="failed".into();self.p.message="File failed".into();}
        self.p.queue_fraction=(self.p.saved+self.p.failed) as f64/self.p.total.max(1) as f64;
        self.p.eta=None;(self.send)(Event::Progress(self.p.clone()));
    }
}
fn progress_lines(c:&mut Command,cancel:&Arc<AtomicBool>,report:&mut Reporter,duration:Option<f64>)->Result<()>{
    let mut p=Process::spawn(c,cancel,false)?;report.encoder_begin();let stdout=p.take_output()?;
    let (tx,rx)=mpsc::channel();
    let reader=thread::spawn(move||{for line in BufReader::new(stdout).lines().map_while(std::result::Result::ok){if tx.send(line).is_err(){break}}});
    let mut frame=0u64;let mut seconds=0.0f64;
    let res=(||->Result<()>{
        loop {check(cancel)?;report.check_disk()?;
            match rx.recv_timeout(Duration::from_millis(200)){
                Ok(line)=>{
                    if let Some((key,val))=line.split_once('='){
                        match key {
                            "frame"=>{if let Ok(v)=val.trim().parse::<u64>(){frame=frame.max(v)}},
                            "out_time_us"=>{if let Ok(v)=val.parse::<i64>(){seconds=seconds.max(v as f64/1_000_000.0)}},
                            "progress"=>{report.update("Encoding video".into(),duration.map(|d|seconds/d),frame,None,seconds,"processing")},
                            _=>{}
                        }
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout)=>{report.update("Encoding video".into(),duration.map(|d|seconds/d),frame,None,seconds,"processing")},
                Err(mpsc::RecvTimeoutError::Disconnected)=>break,
            }
        }
        p.finish("FFmpeg encode")
    })();
    drop(p);drop(rx);let _=reader.join();res
}
fn read_png(r:&mut impl Read,path:&Path)->Result<bool>{
    let mut sig=[0u8;8];let got=r.read(&mut sig[..1]).map_err(err)?;if got==0{return Ok(false)}
    r.read_exact(&mut sig[1..]).map_err(err)?;
    if sig!=[137,80,78,71,13,10,26,10]{return Err("Invalid PNG frame signature".into())}
    let mut f=File::create(path).map_err(err)?;f.write_all(&sig).map_err(err)?;
    loop {
        let mut h=[0u8;8];r.read_exact(&mut h).map_err(err)?;f.write_all(&h).map_err(err)?;
        let len=u32::from_be_bytes(h[..4].try_into().unwrap()) as u64;
        if len>1_073_741_824{return Err("Invalid PNG chunk length".into())}
        let copied=io::copy(&mut r.take(len+4),&mut f).map_err(err)?;
        if copied!=len+4{return Err("Truncated PNG frame".into())}
        if &h[4..]==b"IEND"{break}
    }
    Ok(true)
}
fn run_model(c:&mut Command,tag:&str,cancel:&Arc<AtomicBool>,report:&mut Reporter,processed:u64,expected:Option<u64>,rate:f64,count:usize)->Result<()>{
    let mut p=Process::spawn(c,cancel,false)?;let mut out=p.take_output()?;
    let drain=thread::spawn(move||{let _=io::copy(&mut out,&mut io::sink());});
    let res=(||->Result<()>{
        loop{check(cancel)?;report.check_disk()?;if p.poll()?.is_some(){break}
            report.update(format!("{tag}: processing batch of {count} frames"),expected.map(|e|processed as f64/e as f64),processed,expected,processed as f64/rate,"processing");
            thread::sleep(Duration::from_millis(250));
        }
        p.finish(tag)
    })();
    drop(p);let _=drain.join();res
}
// A persistent worker holds model weights for the entire video. The receiver
// timer keeps progress responsive during expensive inference, while Process
// cancellation terminates the worker and closes its pipe.
struct ModelWorker{
    process:Process,input:Option<ChildStdin>,rx:mpsc::Receiver<String>,reader:Option<thread::JoinHandle<()>>,provider:String,
}
impl ModelWorker{
    fn new(prep:&crate::advanced::Prepared,s:&Settings,scale:u32,cancel:&Arc<AtomicBool>,report:&mut Reporter)->Result<Self>{
        let mut cmd=crate::advanced::command(prep,s,scale)?;
        let mut process=Process::spawn(&mut cmd,cancel,true)?;
        let stdout=process.take_output()?;let input=process.take_input()?;
        let (tx,rx)=mpsc::channel();
        let reader=thread::spawn(move||{for line in BufReader::new(stdout).lines().map_while(std::result::Result::ok){if tx.send(line).is_err(){break}}});
        let mut worker=Self{process,input:Some(input),rx,reader:Some(reader),provider:String::new()};
        let msg=worker.recv(cancel,report,"Loading advanced AI model",0,None,1.0)?;
        if msg["ready"].as_bool()!=Some(true){return Err(format!("Advanced model startup: {}",msg["error"].as_str().unwrap_or("unknown failure")))}
        let provider=msg["provider"].as_str().unwrap_or("unknown").to_owned();
        report.log(format!("AI inference providers initialized: {provider} (not per-operation GPU usage)"));
        worker.provider=provider.clone();report.ai_provider(provider,true);
        Ok(worker)
    }
    fn recv(&mut self,cancel:&Arc<AtomicBool>,report:&mut Reporter,label:&str,processed:u64,expected:Option<u64>,rate:f64)->Result<Value>{
        loop{check(cancel)?;report.check_disk()?;
            match self.rx.recv_timeout(Duration::from_millis(250)){
                Ok(line)=>{if let Ok(v)=serde_json::from_str::<Value>(&line){return Ok(v)}else{report.log(format!("AI worker: {}",line.chars().take(300).collect::<String>()));}},
                Err(mpsc::RecvTimeoutError::Timeout)=>{report.update(label.into(),expected.map(|e|processed as f64/e as f64),processed,expected,processed as f64/rate,"processing");},
                Err(mpsc::RecvTimeoutError::Disconnected)=>{let e=self.process.finish("Advanced AI worker").err().unwrap_or_else(||"Worker exited without response".into());return Err(e)}
            }
        }
    }
    fn batch(&mut self,inputs:&[PathBuf],outputs:&[PathBuf],cancel:&Arc<AtomicBool>,report:&mut Reporter,processed:u64,expected:Option<u64>,rate:f64)->Result<()>{
        report.ai_provider(self.provider.clone(),true);
        let w=self.input.as_mut().ok_or("Worker stdin closed")?;
        serde_json::to_writer(&mut *w,&serde_json::json!({"inputs":inputs,"outputs":outputs})).map_err(err)?;
        w.write_all(b"\n").map_err(err)?;w.flush().map_err(err)?;
        let response=self.recv(cancel,report,"Advanced AI: processing frames",processed,expected,rate)?;
        if response["ok"].as_bool()!=Some(true){return Err(format!("Advanced AI: {}",response["error"].as_str().unwrap_or("unknown failure")))}
        if response["count"].as_u64()!=Some(outputs.len() as u64){return Err("Advanced AI returned wrong frame count".into())}Ok(())
    }
    fn finish(&mut self)->Result<()>{
        if let Some(mut w)=self.input.take(){let _=w.write_all(b"{\"quit\":true}\n");let _=w.flush();}
        self.process.finish("Advanced AI worker")
    }
}
impl Drop for ModelWorker{
    fn drop(&mut self){
        self.input.take();
        if let Ok(mut p)=self.process.child.lock(){if p.try_wait().ok().flatten().is_none(){let _=p.kill();}}
        if let Some(h)=self.reader.take(){let _=h.join();}
    }
}
fn clear_frames(p:&Path)->Result<()>{if p.exists(){fs::remove_dir_all(p).map_err(err)?}fs::create_dir_all(p).map_err(err)}
fn double_rate(fps:&str)->Result<String>{let (n,d)=ratio(fps,'/').ok_or("Invalid source FPS")?;Ok(format!("{}/{}",n.checked_mul(2).ok_or("Frame rate overflow")?,d))}
fn ai_encode(t:&Tools,s:&Settings,prepared:&crate::advanced::Prepared,info:&Value,v:&Value,g:Geometry,input:&Path,partial:&Path,work:&Path,fps:&str,duration:Option<f64>,sample:Option<SampleWindow>,encoder:&str,cancel:&Arc<AtomicBool>,report:&mut Reporter)->Result<()>{
    let do_rife=s.fps=="RIFE 2x";
    let output_fps=if do_rife{double_rate(fps)?}else{fps.to_owned()};
    let (num,den)=ratio(&output_fps,'/').ok_or("Invalid AI frame rate")?;
    let rate=num as f64/den as f64;let expected=duration.map(|d|(d*rate).round().max(1.0) as u64);
    let indir=work.join("frames-in");let outdir=work.join("frames-out");
    let ri=work.join("rife-in");let ro=work.join("rife-out");
    let carry=work.join("rife-carry.png");let temporal=work.join("temporal-context.png");
    let model=if s.mode=="AI Anime"{"realesr-animevideov3"}else{"realesrgan-x4plus"};
    let src=source_geometry(v)?;
    let factor=(g.w as f64/src.w as f64).max(g.h as f64/src.h as f64);
    let scale=if s.mode=="AI Anime"{factor.ceil().clamp(2.0,4.0) as u32}else if s.mode=="AI BSRGAN"&&factor<=2.0{2}else{4};
    let temporal_mode=s.mode=="AI RealBasicVSR";let advanced=crate::advanced::advanced_model(s);
    let mut worker=if advanced{Some(ModelWorker::new(prepared,s,scale,cancel,report)?)}else{None};
    let mut dc=command(&t.ffmpeg);dc.args(["-hide_banner","-loglevel","error","-nostdin"]);thread_limits(&mut dc,s,true);seek_input(&mut dc,sample,input);
    dc.args(["-map",&format!("0:{}",u(&v["index"])),"-an","-sn","-dn","-vf",&format!("fps={fps}:start_time=0"),"-pix_fmt","rgb24"]);
    trim_output(&mut dc,sample);
    dc.args(["-c:v","png","-threads",if s.cpu_threads=="Auto"{"2"}else{&s.cpu_threads},"-f","image2pipe","pipe:1"]);
    let mut ec=command(&t.ffmpeg);ec.args(["-hide_banner","-loglevel","error","-y"]);thread_limits(&mut ec,s,true);ec.args(["-f","image2pipe","-framerate",&output_fps,"-c:v","png","-i","pipe:0"]);
    // The source audio/subtitle input uses exactly the decoder's seek point.
    seek_input(&mut ec,sample,input);ec.args(["-map","0:v:0","-vf",&filter(s,g,s.is_ai()),"-pix_fmt","yuv420p"]).args(encoder_args(s,encoder));
    mux_args(&mut ec,s,info,1,sample.is_some(),report);trim_output(&mut ec,sample);push_path(&mut ec,partial);
    let mut decoder=Process::spawn(&mut dc,cancel,false)?;let mut encoder_p=Process::spawn(&mut ec,cancel,true)?;report.encoder_begin();
    let mut r=BufReader::new(decoder.take_output()?);let mut w=encoder_p.take_input()?;
    let mut enc_out=encoder_p.take_output()?;let drain=thread::spawn(move||{let _=io::copy(&mut enc_out,&mut io::sink());});
    let res=(||->Result<()>{
        let mut eof=false;let mut processed=0u64;
        report.update("Preparing bounded AI frame pipeline".into(),expected.map(|_|0.0),0,expected,0.0,"preparing");
        while !eof{
            check(cancel)?;report.check_disk()?;clear_frames(&indir)?;clear_frames(&outdir)?;
            let prefix=usize::from(temporal_mode&&temporal.is_file());
            if prefix==1{fs::copy(&temporal,indir.join("00000000.png")).map_err(err)?;}
            let mut count=prefix;
            if do_rife {
                clear_frames(&ri)?;clear_frames(&ro)?;
                let mut n=0usize;
                if carry.is_file(){fs::rename(&carry,ri.join("00000000.png")).map_err(err)?;n=1;}
                let limit=if temporal_mode{3}else{5};
                while n<limit{
                    check(cancel)?;if !read_png(&mut r,&ri.join(format!("{n:08}.png")))?{eof=true;break}n+=1;
                }
                if n==0{break}
                if !eof{fs::copy(ri.join(format!("{:08}.png",n-1)),&carry).map_err(err)?;}
                let take=if eof{n*2}else{(n-1)*2};
                if n==1{
                    for i in 0..take{fs::copy(ri.join("00000000.png"),indir.join(format!("{:08}.png",count+i))).map_err(err)?;}
                }else{
                    let rife=prepared.rife.as_ref().ok_or("RIFE executable missing")?;let mut cmd=command(rife);
                    let dir=rife.parent().ok_or("RIFE tool folder missing")?;cmd.current_dir(dir);
                    cmd.arg("-i").arg(&ri).arg("-o").arg(&ro).arg("-m").arg(dir.join("rife-v4.6"))
                        .args(["-f","%08d.png"]);
                    ncnn_args(&mut cmd,s,true);
                    let device=if s.ai_backend=="CPU"{"CPU".into()}else{format!("Vulkan device {}",s.gpu_device)};
                    report.ai_provider(format!("RIFE NCNN ({device}, configured)"),true);
                    run_model(&mut cmd,"RIFE 4.6",cancel,report,processed,expected,rate,n)?;
                    // RIFE directory mode produces 2*N frames, includes the
                    // last frame twice. Keep the overlap for the next batch.
                    for i in 0..take{
                        let source=ro.join(format!("{:08}.png",i+1));
                        fs::rename(&source,indir.join(format!("{:08}.png",count+i))).map_err(|e|format!("RIFE frame {} missing: {e}",source.display()))?;
                    }
                }count+=take;
            }else{
                let limit=prefix+if temporal_mode{4}else{8};
                while count<limit{
                    check(cancel)?;if !read_png(&mut r,&indir.join(format!("{count:08}.png")))?{eof=true;break}count+=1;
                }
            }
            if count==prefix{break}
            if temporal_mode{fs::copy(indir.join(format!("{:08}.png",count-1)),&temporal).map_err(err)?;}
            let input_paths:Vec<_>=(0..count).map(|i|indir.join(format!("{i:08}.png"))).collect();
            let output_paths:Vec<_>=(0..count).map(|i|outdir.join(format!("{i:08}.png"))).collect();
            let chosen=if let Some(worker)=&mut worker{
                worker.batch(&input_paths,&output_paths,cancel,report,processed,expected,rate)?;&output_paths
            }else if s.is_ai(){
                let mut mc=command(&t.ai);if let Some(p)=t.ai.parent(){mc.current_dir(p);}
                mc.arg("-i").arg(&indir).arg("-o").arg(&outdir).arg("-m").arg(t.ai.parent().unwrap_or(Path::new(".")).join("models"))
                    .args(["-n",model,"-s",&scale.to_string(),"-t",&s.tile,"-f","png"]);
                ncnn_args(&mut mc,s,false);
                report.ai_provider(format!("Real-ESRGAN NCNN Vulkan (device {} configured)",s.gpu_device),true);
                run_model(&mut mc,"Real-ESRGAN",cancel,report,processed,expected,rate,count)?;&output_paths
            }else{&input_paths};
            for frame in chosen.iter().skip(prefix){
                check(cancel)?;let mut f=File::open(frame).map_err(|e|format!("AI frame {} missing: {e}",frame.display()))?;
                io::copy(&mut f,&mut w).map_err(err)?;processed+=1;
                report.update(format!("AI pipeline: {processed} output frames"),expected.map(|e|processed as f64/e as f64),processed,expected,processed as f64/rate,"processing");
            }
        }
        if processed==0{return Err("No video frames decoded".into())}
        if let Some(worker)=&mut worker{worker.finish()?;}
        decoder.finish("AI decoder")?;drop(w);
        while encoder_p.poll()?.is_none(){check(cancel)?;report.update("Finalizing video".into(),Some(0.99),processed,expected,processed as f64/rate,"finalizing");thread::sleep(Duration::from_millis(200))}
        encoder_p.finish("AI encoder")
    })();drop(decoder);drop(encoder_p);let _=drain.join();res
}
fn normal_encode(t:&Tools,s:&Settings,info:&Value,v:&Value,g:Geometry,input:&Path,partial:&Path,fps:&str,duration:Option<f64>,sample:Option<SampleWindow>,encoder:&str,cancel:&Arc<AtomicBool>,report:&mut Reporter)->Result<()>{
    let mut c=command(&t.ffmpeg);
    c.args(["-hide_banner","-loglevel","error","-nostdin","-y","-stats_period","0.5","-progress","pipe:1"]);thread_limits(&mut c,s,true);seek_input(&mut c,sample,input);
    let mut f=filter(s,g,false);if s.fps!="Original"{f.push_str(&format!(",fps={fps}"));}
    c.args(["-map",&format!("0:{}",u(&v["index"])),"-vf",&f,"-pix_fmt","yuv420p"]).args(encoder_args(s,encoder));
    mux_args(&mut c,s,info,0,sample.is_some(),report);
    trim_output(&mut c,sample);if s.fps=="Original"{c.args(["-fps_mode","passthrough"]);}
    push_path(&mut c,partial);
    progress_lines(&mut c,cancel,report,duration)
}
#[cfg(windows)]
fn move_no_replace(src:&Path,dst:&Path)->io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")] extern "system" {fn MoveFileW(existing:*const u16,new:*const u16)->i32;}
    // Canonicalize the source and destination parent so long Unicode paths
    // use the wide, verbatim Windows path form as appropriate.
    let src=fs::canonicalize(src)?;
    let dst=fs::canonicalize(dst.parent().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"No output parent"))?)?.join(dst.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"No output name"))?);
    let a:Vec<u16>=src.as_os_str().encode_wide().chain(Some(0)).collect();
    let b:Vec<u16>=dst.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe{MoveFileW(a.as_ptr(),b.as_ptr())}==0{Err(io::Error::last_os_error())}else{Ok(())}
}
#[cfg(not(windows))]
fn move_no_replace(src:&Path,dst:&Path)->io::Result<()> {fs::hard_link(src,dst)?;let _=fs::remove_file(src);Ok(())}
#[cfg(windows)]
fn free_space(path:&Path)->Option<u64>{
    use std::os::windows::ffi::OsStrExt;
    let path=fs::canonicalize(path).ok()?;
    let wide:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available=0u64;
    let ok=unsafe{windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(),&mut available,std::ptr::null_mut(),std::ptr::null_mut())};
    (ok!=0).then_some(available)
}
#[cfg(not(windows))]
fn free_space(_path:&Path)->Option<u64>{None}
fn save_unique(partial:&Path,output:&Path,stem:&OsStr,ext:&str)->Result<PathBuf>{
    for n in 0..10000{
        let mut name=OsString::from(stem);if n>0{name.push(format!("_{n}"));}name.push(format!(".{ext}"));
        let dst=output.join(name);
        if dst.exists(){continue}
        match move_no_replace(partial,&dst){Ok(())=>return Ok(dst),Err(e)=>{if dst.exists(){continue}else{return Err(format!("Cannot finalize output: {e}"))}}}
    }
    Err("No unused output filename found".into())
}
struct Work(PathBuf);
impl Drop for Work{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
const DISK_RESERVE:u64=128*1024*1024;
fn scratch_estimate(src:Geometry,s:&Settings,g:Geometry)->f64{
    if !s.is_ai()&&s.fps!="RIFE 2x"{return 0.0}
    // Models may temporarily generate 4x frames even when the requested
    // output is smaller. Include bounded PNG batches and RIFE overlap.
    let internal=if s.is_ai(){(src.w as f64*src.h as f64*16.0).max(g.w as f64*g.h as f64)}else{src.w as f64*src.h as f64};
    (src.w as f64*src.h as f64*3.0*24.0+internal*3.0*8.0)*1.25
}
fn one(job:&Job,t:&Tools,prepared:&crate::advanced::Prepared,input:&Path,work:&Path,encoder:&str,cancel:&Arc<AtomicBool>,report:&mut Reporter)->Result<OutputInfo>{
    let s=&job.settings;check(cancel)?;
    let info=probe(t,input,cancel)?;let v=vstream(&info)?;
    if matches!(v["color_transfer"].as_str(),Some("smpte2084"|"arib-std-b67")){return Err("HDR source detected. This release supports SDR 8-bit only.".into())}
    let g=geometry(v,&s.resolution)?;
    let fps=if matches!(s.fps.as_str(),"Original"|"RIFE 2x"){source_fps(v)?}else{format!("{}/1",s.fps)};
    let mut duration=if s.is_ai()||s.fps=="RIFE 2x"{n(&v["duration"]).or_else(||n(&info["format"]["duration"]))}else{n(&info["format"]["duration"])};
    let sample=if let Some(requested)=job.preview_seconds()?{
        let source_duration=n(&v["duration"]).or_else(||n(&info["format"]["duration"]))
            .ok_or("Cannot determine source video duration for a random middle test.")?;
        let w=middle_sample(source_duration,requested,random_position())?;
        duration=Some(w.length);
        report.log(format!("Test {} sec: middle sample {} to {} (actual {:.3} sec)",w.requested,timecode(w.start),timecode(w.start+w.length),w.length));
        if w.length+0.001<requested as f64{report.log("Short video: shortened test to avoid opening and ending.".into());}
        Some(w)
    }else{None};
    report.duration=duration;
    let src=source_geometry(v)?;
    let fraction=sample.map(|w|w.length/n(&info["format"]["duration"]).unwrap_or(w.length)).unwrap_or(1.0).clamp(0.0,1.0);
    let source_bytes=fs::metadata(input).map_err(err)?.len() as f64*fraction;
    let ratio=(g.w as f64*g.h as f64/(src.w as f64*src.h as f64)).clamp(0.2,16.0);
    let approx=(source_bytes*ratio.sqrt()).max(1.0);
    let scratch=scratch_estimate(src,s,g);report.disk=Some(work.to_path_buf());report.disk_checked=Instant::now();
    report.log(format!("Storage estimate (rough, not a guarantee): output {:.0}–{:.0} MiB + AI scratch up to ~{:.0} MiB",approx*0.5/1048576.0,approx*3.0/1048576.0,scratch/1048576.0));
    if let Some(free)=free_space(work){
        report.log(format!("Free output drive space: {:.0} MiB",free as f64/1048576.0));
        if (free as f64)<scratch+DISK_RESERVE as f64{return Err("Estimated AI scratch plus the 128 MiB safety reserve exceed free output space. Choose another drive or a smaller source.".into())}
        if (free as f64)<approx*3.0+scratch+DISK_RESERVE as f64{report.log("WARNING: Estimated output may exceed free space. ReelScale will monitor free space and stop before its reserve is exhausted.".into());}
    }
    report.log(format!("Target {}x{} SAR {}/{} | {encoder} {} | {}",g.w,g.h,g.sn,g.sd,s.codec,s.mode));
    report.log(format!("Audio: {} ({} tracks)",s.audio,audio_streams(&info).len()));
    let partial=work.join(format!("output.{}",s.container));
    let result=if s.is_ai()||s.fps=="RIFE 2x"{ai_encode(t,s,prepared,&info,v,g,input,&partial,work,&fps,duration,sample,encoder,cancel,report)}
        else{normal_encode(t,s,&info,v,g,input,&partial,&fps,duration,sample,encoder,cancel,report)};
    report.encoder_end();result?;check(cancel)?;
    report.update("Verifying output".into(),Some(0.99),report.p.frames,report.p.estimated_frames,report.p.video_seconds,"finalizing");
    let verified=probe(t,&partial,cancel)?;let ov=vstream(&verified)?;let og=source_geometry(ov)?;
    if u(&ov["width"])!=g.w || u(&ov["height"])!=g.h || og.sn*g.sd!=og.sd*g.sn{return Err("Output dimension/aspect verification failed".into())}
    if s.copy_audio(){
        let a=audio_streams(&info);let b=audio_streams(&verified);
        if a.len()!=b.len(){return Err("Audio track count changed".into())}
        for (x,y) in a.iter().zip(b.iter()){
            if x["codec_name"]!=y["codec_name"]||x["sample_rate"]!=y["sample_rate"]||x["channels"]!=y["channels"]{return Err("Source audio properties changed".into())}
        }
    }
    if fs::metadata(&partial).map_err(err)?.len()==0{return Err("Empty output".into())}
    check(cancel)?;
    let mut stem=input.file_stem().unwrap_or(OsStr::new("video")).to_os_string();
    stem.push(format!("_{}x{}_{}_{}{}",g.w,g.h,s.codec,format!("{}{}",s.mode.replace(' ',"-"),if s.fps=="RIFE 2x"{"-RIFE2x"}else{""}),if let Some(w)=sample{format!("_test{}s_at_{}",w.requested,timecode(w.start).replace(':',"-").replace('.',"-"))}else{String::new()}));
    let path=save_unique(&partial,&s.output,&stem,&s.container)?;
    Ok(OutputInfo{source:input.to_path_buf(),bytes:fs::metadata(&path).map(|m|m.len()).unwrap_or(0),path,width:g.w,height:g.h,
        duration_seconds:n(&ov["duration"]).or_else(||n(&verified["format"]["duration"])),elapsed_seconds:report.started.elapsed().as_secs_f64(),
        sample_start:sample.map(|w|w.start),sample_length:sample.map(|w|w.length),encoder:encoder_implementation(&s.codec,encoder).into(),mode:s.mode.clone()})
}
pub fn execute(job:Job,t:Tools,cancel:Arc<AtomicBool>,emit:impl FnMut(Event))->Summary{
    execute_controlled(job,t,cancel,Arc::new(AtomicBool::new(false)),emit)
}
pub fn execute_controlled(job:Job,t:Tools,cancel:Arc<AtomicBool>,pause:Arc<AtomicBool>,mut emit:impl FnMut(Event))->Summary{
    let queue_started=Instant::now();
    PRIORITY.with(|p|p.set(process_priority(&job.settings.priority)));
    let mut report=Reporter::new(job.files.len(),&mut emit);report.p.encoder_selected=job.settings.encoder.clone();let mut summary=Summary::default();
    let result=(||->Result<()>{
        job.settings.validate()?;job.preview_seconds()?;
        report.log(format!("Resources: {} priority; CPU threads {}; NCNN device {}; NCNN jobs {}",job.settings.priority,job.settings.cpu_threads,job.settings.gpu_device,job.settings.gpu_jobs));
        if job.files.is_empty(){return Err("Add at least one video.".into())}
        if !t.ready(){return Err("FFmpeg/FFprobe missing. Use Tools > Install / update tools, or install the upstream tools manually.".into())}
        if matches!(job.settings.mode.as_str(),"AI Movie"|"AI Anime")&&!t.ai.is_file(){return Err("Real-ESRGAN missing. Install the external Real-ESRGAN tool through the Tools menu or manually.".into())}
        let prepared=crate::advanced::prepare(&t,&job.settings,&cancel,job.allow_advanced_install,|message,_fraction|{report.update(message,None,0,None,0.0,"setup");})?;
        fs::create_dir_all(&job.settings.output).map_err(err)?;
        let encoder=pick_encoder(&job.settings,&t,&cancel,&mut report)?;report.encoder_ready(&job.settings,&encoder);
        for (i,f) in job.files.iter().enumerate(){
            check(&cancel)?;
            if i>0&&job.preview_seconds()?.is_none()&&pause.load(Ordering::Relaxed){
                report.p.paused=true;report.p.phase="paused".into();report.p.message="Queue paused between videos".into();report.p.eta=None;
                report.log("Queue paused between videos. Resume or cancel.".into());
                (report.send)(Event::Progress(report.p.clone()));
                while pause.load(Ordering::Relaxed){check(&cancel)?;thread::sleep(Duration::from_millis(100));}
                report.log("Queue resumed.".into());
            }
            report.start(i+1,f);report.log(format!("Input: {}",f.display()));
            let work=job.settings.output.join(format!(".ReelScale-{}-{}-{i}",std::process::id(),stamp()));
            fs::create_dir(&work).map_err(err)?;
            let guard=Work(work.clone());
            let outcome=one(&job,&t,&prepared,f,&work,&encoder,&cancel,&mut report);drop(guard);
            match outcome {
                Ok(output)=>{summary.saved+=1;report.log(format!("Saved: {} | {}",output.path.display(),output.caption()));summary.outputs.push(output);report.resolved(true)},
                Err(e)=>{if cancel.load(Ordering::Relaxed){return Err("Cancelled".into())}
                    summary.failed+=1;report.log(format!("ERROR: {e}"));
                    if job.settings.copy_audio()&&job.settings.container=="mp4"{report.log("If audio/container incompatible, select MKV or AAC. No silent audio conversion.".into());}
                    report.resolved(false)
                }
            }
        }Ok(())
    })();
    if let Err(e)=result{if cancel.load(Ordering::Relaxed){summary.cancelled=true;report.log("Cancelled. Finished outputs retained.".into());}else{report.log(format!("FATAL: {e}"));summary.fatal=Some(e);}}
    report.p.phase=if summary.cancelled{"cancelled"}else if summary.fatal.is_some(){"fatal"}else{"finished"}.into();
    report.p.message=if summary.cancelled{"Cancelled".into()}else if let Some(ref f)=summary.fatal{f.clone()}else{format!("Finished: {} saved / {} failed",summary.saved,summary.failed)};
    report.p.eta=None;report.p.encoder_running=false;report.p.ai_running=false;report.p.paused=false;summary.elapsed_seconds=queue_started.elapsed().as_secs_f64();
    (report.send)(Event::Progress(report.p.clone()));
    (report.send)(Event::Finished(summary.clone()));summary
}

/// Inspect a selected local video; does not decode the full movie or use the network.
pub fn inspect_source(t:&Tools,path:&Path,cancel:&Arc<AtomicBool>)->Result<String>{
    if !t.ffprobe.is_file(){return Err("FFprobe missing. Install tools first.".into())}
    let info=probe(t,path,cancel)?;let v=vstream(&info)?;let g=source_geometry(v)?;
    let fps=source_fps(v).ok().and_then(|s|ratio(&s,'/')).map(|(a,b)|format!("{:.3}",a as f64/b as f64)).unwrap_or("Unknown".into());
    let duration=n(&v["duration"]).or_else(||n(&info["format"]["duration"])).map(timecode).unwrap_or("Unknown".into());
    let bitrate=n(&v["bit_rate"]).map(|b|format!("{:.0} kbps (video)",b/1000.0)).or_else(||n(&info["format"]["bit_rate"]).map(|b|format!("{:.0} kbps (container)",b/1000.0))).unwrap_or("Unknown".into());
    let audio=audio_streams(&info).iter().map(|a|format!("{} / {} ch / {} Hz",a["codec_name"].as_str().unwrap_or("?"),u(&a["channels"]),u(&a["sample_rate"]))).collect::<Vec<_>>().join("; ");
    Ok(format!("Source: {}\n{}x{} | {} | {} fps | {}\nDuration: {} | {:.1} MiB\nAudio: {}\nPixel aspect: {}/{} | Format: {}",path.display(),g.w,g.h,v["codec_name"].as_str().unwrap_or("Unknown"),fps,bitrate,duration,fs::metadata(path).map_err(err)?.len() as f64/1048576.0,if audio.is_empty(){"None"}else{&audio},g.sn,g.sd,info["format"]["format_name"].as_str().unwrap_or("Unknown")))
}
pub fn compatibility(t:&Tools,s:&Settings,cancel:&Arc<AtomicBool>)->Result<String>{
    if !t.ready(){return Err("FFmpeg/FFprobe missing. Install tools first.".into())}
    s.validate()?;
    let mut lines=vec![format!("Compatibility: {} (tiny local encode tests)",s.codec)];let mut usable=None;
    for e in ["NVIDIA","Intel","AMD","CPU"]{
        check(cancel)?;
        match encoder_probe(s,t,cancel,e){
            Ok(())=>{lines.push(format!("{}: passed",EncoderInfo::new(s,e).caption()));if usable.is_none(){usable=Some(e);}},
            Err(_)=>{check(cancel)?;lines.push(format!("{}: unavailable with current settings",EncoderInfo::new(s,e).caption()));}
        }
    }
    if !s.is_ai()&&s.fps!="RIFE 2x"{lines.push("AI: not enabled (choose an AI mode or RIFE to test its runtime).".into());}
    else if let Some(encoder)=usable{
        if crate::advanced::needed(s)&&!crate::advanced::present(&t.root,s) || matches!(s.mode.as_str(),"AI Movie"|"AI Anime")&&!t.ai.is_file(){
            lines.push("Selected AI: required local runtime/model missing; no download attempted.".into());
        }else{
            let dir=t.root.join("Data").join(format!(".compat-{}-{}",std::process::id(),stamp()));
            fs::create_dir_all(&dir).map_err(err)?;let _work=Work(dir.clone());let input=dir.join("probe.mkv");
            let mut c=command(&t.ffmpeg);c.args(["-v","error","-nostdin","-f","lavfi","-i","testsrc2=size=64x64:rate=4","-frames:v","4","-c:v","ffv1","-y"]);push_path(&mut c,&input);capture(&mut c,cancel,"Synthetic test source")?;
            let mut settings=s.clone();settings.encoder=encoder.into();settings.resolution="Same as source".into();settings.fps=if s.fps=="RIFE 2x"{"RIFE 2x"}else{"Original"}.into();settings.container="mkv".into();settings.output=dir.join("output");
            let mut provider=None;let mut failure=None;
            let result=execute(Job{files:vec![input],settings,sample:false,sample_seconds:None,allow_advanced_install:false},t.clone(),cancel.clone(),|event|match event{Event::Progress(p)=>{if p.ai_provider.is_some(){provider=p.ai_provider}},Event::Log(l) if l.starts_with("ERROR: ")||l.starts_with("FATAL: ")=>failure=Some(l),_=>{}});
            check(cancel)?;
            lines.push(if result.saved==1{format!("Selected AI: passed tiny inference test ({})",provider.unwrap_or("provider not reported".into()))}else{format!("Selected AI: failed ({})",failure.unwrap_or("see model/runtime configuration".into()))});
        }
    }else{lines.push("AI test not run: no usable video encoder.".into());}
    lines.push("A tiny successful test does not guarantee full-movie stability or VRAM capacity.".into());Ok(lines.join("\n"))
}
/// Diagnostic source is generated locally; never uses the user's queue or output path.
/// A newly-created unique work directory is removed on success, failure and cancellation.
pub fn developer_media_test(t:&Tools,cancel:&Arc<AtomicBool>)->Result<String>{
    check(cancel)?;
    if !t.ready(){return Ok("Synthetic media test: SKIP (FFmpeg/FFprobe missing; no download attempted)".into())}
    let dir=t.root.join("Data").join(format!(".developer-media-{}-{}",std::process::id(),stamp()));
    fs::create_dir_all(dir.parent().unwrap()).map_err(err)?;
    fs::create_dir(&dir).map_err(err)?;let _cleanup=Work(dir.clone());
    let source=dir.join("source.mkv");
    let mut c=command(&t.ffmpeg);c.args(["-hide_banner","-v","error","-nostdin","-f","lavfi","-i","testsrc2=size=160x90:rate=12","-frames:v","24","-c:v","ffv1"]);push_path(&mut c,&source);
    capture(&mut c,cancel,"Generate synthetic test clip")?;
    let input=probe(t,&source,cancel)?;let v=vstream(&input)?;
    if u(&v["width"])!=160||u(&v["height"])!=90{return Err("Synthetic input geometry mismatch".into())}
    let mut settings=Settings::default();settings.mode="Fast".into();settings.resolution="Same as source".into();settings.codec="H264".into();settings.encoder="CPU".into();settings.container="mkv".into();settings.fps="Original".into();settings.output=dir.join("output");
    let result=execute(Job{files:vec![source],settings,sample:false,sample_seconds:None,allow_advanced_install:false},t.clone(),cancel.clone(),|_|{});
    check(cancel)?;
    if result.saved!=1||result.failed!=0||result.fatal.is_some(){return Err("Synthetic CPU H264 encoding failed (check installed FFmpeg and free space).".into())}
    let output=result.outputs.first().ok_or("No verified diagnostic output")?;
    let info=probe(t,&output.path,cancel)?;let v=vstream(&info)?;
    let duration=n(&info["format"]["duration"]).unwrap_or(0.0);
    if u(&v["width"])!=160||u(&v["height"])!=90||v["codec_name"].as_str()!=Some("h264")||(duration-2.0).abs()>0.25{return Err("Synthetic output verification failed".into())}
    drop(_cleanup);
    if dir.exists(){return Err("Media checks passed, but temporary directory cleanup failed.".into())}
    Ok("Synthetic source: PASS (160x90, 12 fps, 2 sec)\nCPU H264 conversion: PASS\nFFprobe output validation: PASS\nTemporary files cleaned; real queue and output unchanged.".into())
}
pub fn compare_sample(t:&Tools,sample:&OutputInfo,cancel:&Arc<AtomicBool>)->Result<PathBuf>{
    let start=sample.sample_start.ok_or("No completed test sample.")?;let duration=sample.sample_length.ok_or("Missing test duration.")?;
    if !start.is_finite()||start<0.0||!duration.is_finite()||duration<=0.0||duration>60.0{return Err("Invalid sample range".into())}
    let output=sample.path.parent().ok_or("Missing sample directory")?;
    let source=probe(t,&sample.source,cancel)?;let source_index=u(&vstream(&source)?["index"]);
    let improved=probe(t,&sample.path,cancel)?;let improved_index=u(&vstream(&improved)?["index"]);
    if free_space(output).is_some_and(|n|n<DISK_RESERVE){return Err("Output drive has less than 128 MiB free.".into())}
    let dir=output.join(format!(".ReelScale-compare-{}-{}",std::process::id(),stamp()));fs::create_dir(&dir).map_err(err)?;let _work=Work(dir.clone());
    let path=dir.join("comparison.mp4");
    // Fit both videos into 640x360 square-pixel cells, preserving display
    // aspect. Silent, synchronized display proxy; original enhanced test remains untouched.
    let vf="fps=30,scale=w='if(gt(dar,16/9),640,max(2,trunc(360*dar/2)*2))':h='if(gt(dar,16/9),max(2,trunc(640/dar/2)*2),360)',setsar=1,pad=640:360:(ow-iw)/2:(oh-ih)/2:black,format=yuv420p,setpts=PTS-STARTPTS";
    let filter=format!("[0:{source_index}]{vf}[before];[1:{improved_index}]{vf}[after];[before][after]hstack=inputs=2:shortest=1[v]");
    let mut c=command(&t.ffmpeg);c.args(["-hide_banner","-loglevel","error","-nostdin","-y","-ss",&format!("{start:.6}"),"-i"]);push_path(&mut c,&sample.source);c.arg("-i");push_path(&mut c,&sample.path);
    c.args(["-filter_complex_threads","1","-filter_complex",&filter,"-map","[v]","-an","-t",&format!("{duration:.6}"),"-c:v","libx264","-preset","fast","-crf","18","-pix_fmt","yuv420p","-movflags","+faststart"]);push_path(&mut c,&path);
    capture(&mut c,cancel,"Before/after comparison")?;check(cancel)?;
    let info=probe(t,&path,cancel)?;let v=vstream(&info)?;if u(&v["width"])!=1280||u(&v["height"])!=360{return Err("Comparison geometry verification failed".into())}
    let mut stem=sample.path.file_stem().unwrap_or(OsStr::new("test")).to_os_string();stem.push("_before-left_after-right");
    save_unique(&path,output,&stem,"mp4")
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn local_media_integration(){
    if std::env::var_os("REELSCALE_RUN_INTEGRATION").is_none(){return}
    let dir=std::env::temp_dir().join(format!("reelscale-integration-{}-{}",std::process::id(),stamp()));
    fs::create_dir_all(&dir).unwrap();let _cleanup=Work(dir.clone());let tools=Tools::discover(&dir);
    let cancel=Arc::new(AtomicBool::new(false));let source=dir.join("source.mp4");
    let mut c=command(&tools.ffmpeg);c.args(["-v","error","-nostdin","-f","lavfi","-i","testsrc2=size=160x90:rate=12","-t","12","-c:v","libx264","-pix_fmt","yuv420p","-y"]);push_path(&mut c,&source);
    capture(&mut c,&cancel,"synthetic source").unwrap();
    assert!(developer_media_test(&tools,&cancel).unwrap().contains("FFprobe output validation: PASS"));
    let info=inspect_source(&tools,&source,&cancel).unwrap();assert!(info.contains("160x90")&&info.contains("12.000 fps"));println!("{info}");
    let mut settings=Settings::default();settings.mode="Fast".into();settings.resolution="Same as source".into();settings.codec="H264".into();settings.encoder="CPU".into();settings.output=dir.join("out");
    let preview=execute(Job{files:vec![source.clone()],settings:settings.clone(),sample:true,sample_seconds:Some(5),allow_advanced_install:false},tools.clone(),cancel.clone(),|_|{});
    assert_eq!(preview.saved,1,"{preview:?}");assert!(preview.outputs[0].sample_start.unwrap()>0.0);
    let compare=compare_sample(&tools,&preview.outputs[0],&cancel).unwrap();assert!(compare.exists());println!("Comparison: {}",compare.display());
    let compare_info=probe(&tools,&compare,&cancel).unwrap();assert!(audio_streams(&compare_info).is_empty());
    let duration=n(&compare_info["format"]["duration"]).unwrap();assert!((duration-5.0).abs()<0.3,"{duration}");
    let compatibility=compatibility(&tools,&settings,&cancel).unwrap();assert!(compatibility.contains("CPU (libx264): passed"));println!("{compatibility}");
    let pause=Arc::new(AtomicBool::new(false));let flag=pause.clone();let flag2=pause.clone();let mut paused=false;
    let result=execute_controlled(Job{files:vec![source.clone(),source],settings,sample:false,sample_seconds:None,allow_advanced_install:false},tools,cancel,pause,|event|{
        if let Event::Progress(p)=event{
            if p.phase=="saved"&&p.saved==1&&!paused{flag.store(true,Ordering::Relaxed);}
            if p.paused{paused=true;flag2.store(false,Ordering::Relaxed);}
        }
    });
    assert!(paused);assert_eq!(result.saved,2);assert_eq!(result.outputs.len(),2);assert_ne!(result.outputs[0].path,result.outputs[1].path);
    println!("Pause/resume and collision-safe output verified.");
 }
 #[test] fn rolling_eta_updates_and_handles_stalls(){
    let mut rate=RollingRate::default();
    assert!(rate.estimate(1.0,0.05).is_none());let first=rate.estimate(3.0,0.15).unwrap();
    let second=rate.estimate(5.0,0.4).unwrap();assert!(second<first);
    assert!(rate.estimate(22.0,0.4).is_none());
 }
 #[test] fn disk_estimate_includes_internal_ai_resolution(){
    let src=Geometry{w:1920,h:1080,sn:1,sd:1};let mut s=Settings::default();
    assert_eq!(scratch_estimate(src,&s,src),0.0);s.mode="AI Movie".into();
    assert!(scratch_estimate(src,&s,src)>src.w as f64*src.h as f64*16.0*3.0*8.0);
 }
 #[test] fn encoder_status_matches_ffmpeg_arguments(){
    let mut s=Settings::default();
    for codec in ["H264","H265"]{s.codec=codec.into();for encoder in ["CPU","NVIDIA","Intel","AMD"]{
        let info=EncoderInfo::new(&s,encoder);
        let args=encoder_args(&s,encoder);
        let i=args.iter().position(|x|x=="-c:v").unwrap();
        assert_eq!(args[i+1],info.implementation);
    }}
    s.encoder="Auto".into();s.codec="H265".into();
    let mut p=Progress::default();
    assert!(encoder_labels(&s,&p,false).1.contains("Not running"));
    assert!(encoder_labels(&s,&p,true).1.contains("Detecting"));
    p.encoder=Some(EncoderInfo::new(&s,"Intel"));
    assert_eq!(encoder_labels(&s,&p,true).1,"Resolved encoder: Intel QSV (hevc_qsv)");
    p.encoder_running=true;p.encoder_started=true;
    assert_eq!(encoder_labels(&s,&p,true).1,"Active encoder: Intel QSV (hevc_qsv)");
    p.encoder_running=false;
    assert!(encoder_labels(&s,&p,false).1.starts_with("Last attempted"));
    p.saved=1;s.encoder="CPU".into();
    let (selected,last)=encoder_labels(&s,&p,false);
    assert!(selected.contains("CPU"));assert_eq!(last,"Last used: Intel QSV (hevc_qsv)");
 }

 #[test] fn old_settings_default_to_normal_resources(){
   let s:Settings=serde_json::from_str("{}").unwrap();
   assert_eq!(s.priority,"Normal");assert_eq!(s.cpu_threads,"Auto");assert_eq!(s.gpu_device,"Auto");assert_eq!(s.gpu_jobs,"2");
 }
 #[test] fn consent_cannot_be_loaded_from_json(){
   let j:Job=serde_json::from_str(r#"{"files":[],"settings":{},"allow_advanced_install":true}"#).unwrap();
   assert!(!j.allow_advanced_install);
 }
 #[test] fn thread_and_gpu_arguments(){
   let mut s=Settings::default();s.cpu_threads="4".into();s.gpu_device="1".into();s.gpu_jobs="1".into();
   let args=encoder_args(&s,"CPU");assert!(args.contains(&"pools=4:frame-threads=4".into()));
   let mut c=Command::new("ncnn");ncnn_args(&mut c,&s,false);
   assert_eq!(c.get_args().collect::<Vec<_>>(),vec!["-j","1:1:1","-g","1"]);
   assert_eq!(process_priority("Low"),0x4000);assert_eq!(process_priority("High"),0x8000);
 }
 #[test] fn same_source_sar_and_rotation(){let v=serde_json::json!({"width":320,"height":180,"sample_aspect_ratio":"4:3","side_data_list":[{"rotation":90}]});let g=geometry(&v,"Same as source").unwrap();assert_eq!((g.w,g.h,g.sn,g.sd),(180,320,3,4));}
 #[test] fn aspect_fit(){let v=serde_json::json!({"width":320,"height":180,"sample_aspect_ratio":"4:3"});let g=geometry(&v,"1280x720").unwrap();assert_eq!((g.w,g.h,g.sn,g.sd),(1280,540,1,1));}
 #[test] fn odd_rejected(){let v=serde_json::json!({"width":321,"height":180});assert!(geometry(&v,"Same as source").is_err());}
 #[test] fn middle_tests_keep_away_from_edges(){
    for seconds in 1..=60 {
        for total in [0.5,5.0,12.0,20.0,23.0,30.0,60.0,7200.0]{
            for unit in [0.0,0.1,0.5,0.9,1.0]{
                let w=middle_sample(total,seconds,unit).unwrap();
                assert!(w.start+1e-8>=total*0.1);
                assert!(w.start+w.length<=total*0.9+1e-8);
                let center=w.start+w.length/2.0;
                assert!(center>=total*0.25-1e-8&&center<=total*0.75+1e-8);
                assert!((w.length-(seconds as f64).min(total*0.8)).abs()<1e-8);
            }
        }
    }
 }
 #[test] fn middle_random_position_changes(){
    let a=middle_sample(3600.0,20,0.1).unwrap();
    let b=middle_sample(3600.0,20,0.9).unwrap();
    assert!(b.start>a.start+100.0);
    assert!(middle_sample(0.0,10,0.5).is_err());
    assert!(middle_sample(f64::NAN,10,0.5).is_err());
    assert!(middle_sample(60.0,15,0.5).is_ok());
    assert!(middle_sample(60.0,0,0.5).is_err());
    assert!(middle_sample(60.0,61,0.5).is_err());
 }
 #[test] fn legacy_and_new_job_preview_seconds(){
    let read=|json:Value|serde_json::from_value::<Job>(json).unwrap();
    let mut job=read(serde_json::json!({"files":[],"settings":{}}));
    assert_eq!(job.preview_seconds().unwrap(),None);
    job.sample=true;assert_eq!(job.preview_seconds().unwrap(),Some(10));
    job.sample=false;job.sample_seconds=Some(20);assert_eq!(job.preview_seconds().unwrap(),Some(20));
    for seconds in 1..=60{job.sample_seconds=Some(seconds);assert_eq!(job.preview_seconds().unwrap(),Some(seconds));}
    job.sample_seconds=Some(0);assert!(job.preview_seconds().is_err());
    job.sample_seconds=Some(61);assert!(job.preview_seconds().is_err());
 }

}
