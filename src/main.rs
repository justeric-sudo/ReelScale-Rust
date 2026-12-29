#![cfg_attr(all(windows, not(feature = "console-subsystem")), windows_subsystem = "windows")]
#[cfg(all(windows, not(feature = "console-subsystem")))]
mod gui;
#[cfg(any(windows, test))]
mod toolmgr;
mod advanced;
mod completion;
mod interface;
mod engine;
mod developer;
use engine::{Settings, Job, Tools, Event as WorkerEvent, Progress, Summary};
use crossterm::{
    cursor::{Hide,MoveTo,Show}, event::{self,Event,KeyCode,KeyEvent,KeyEventKind,KeyModifiers},
    execute, queue, style::{Color,Print,ResetColor,SetBackgroundColor,SetForegroundColor},
    terminal::{self,Clear,ClearType,EnterAlternateScreen,LeaveAlternateScreen},
};
use serde_json::Value;
use std::{env,fs::{self,File},io::{self,Write},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering},mpsc},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
const VERSION:&str=env!("CARGO_PKG_VERSION");
const GREEN:Color=Color::Rgb{r:22,g:198,b:12};
const BLUE:Color=Color::Rgb{r:59,g:120,b:255};
const WHITE:Color=Color::Rgb{r:204,g:204,b:204};
const GREY:Color=Color::Rgb{r:118,g:118,b:118};
const YELLOW:Color=Color::Rgb{r:249,g:241,b:165};
const BLACK:Color=Color::Rgb{r:12,g:12,b:12};

fn app_root()->PathBuf{env::current_exe().ok().and_then(|p|p.parent().map(Path::to_path_buf)).unwrap_or_else(||env::current_dir().unwrap_or_default())}
fn absolute(p:PathBuf)->PathBuf {if p.is_absolute(){p}else{env::current_dir().unwrap_or_default().join(p)}}
fn settings_path(root:&Path)->PathBuf{root.join("Data").join("settings-rust.json")}
fn load_settings(root:&Path)->Settings{
    let saved=fs::read_to_string(settings_path(root)).ok().and_then(|s|serde_json::from_str::<Settings>(&s).ok());
    let mut s=saved.unwrap_or_else(||{
        let mut d=Settings::default();
        // Import the previous portable PowerShell edition's user settings once.
        if let Ok(raw)=fs::read_to_string(root.join("Data/settings.json")){
            if let Ok(v)=serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')){
                let strval=|k:&str|v[k].as_str().map(str::to_owned).or_else(||v[k].as_i64().map(|x|x.to_string()));
                for (k,dst,choices) in [
                    ("mode",&mut d.mode,engine::MODES),("resolution",&mut d.resolution,engine::RESOLUTIONS),
                    ("codec",&mut d.codec,engine::CODECS),("encoder",&mut d.encoder,engine::ENCODERS),
                    ("quality",&mut d.quality,engine::QUALITIES),("fps",&mut d.fps,engine::RATES),
                    ("container",&mut d.container,engine::CONTAINERS),("tile",&mut d.tile,engine::TILES),
                ] {if let Some(x)=strval(k){if choices.contains(&x.as_str()){*dst=x}}}
                if let Some(x)=strval("audio"){d.audio=if x=="AAC"||x=="AAC 192 kbps"{"AAC 192 kbps".into()}else{"Same as source".into()}}
                d.denoise=v["denoise"].as_bool().unwrap_or(false);d.sharpen=v["sharpen"].as_bool().unwrap_or(false);
                if let Some(x)=strval("output"){d.output=x.into();}
            }
        }
        d
    });
    if s.output.as_os_str().is_empty(){s.output=root.join("Output")}else{s.output=absolute(s.output)}
    if s.validate().is_err(){s=Settings::default();s.output=root.join("Output");}
    s
}
fn save_settings(root:&Path,s:&Settings)->io::Result<()> {
    let path=settings_path(root);fs::create_dir_all(path.parent().unwrap())?;
    let mut copy=s.clone();if copy.output==root.join("Output"){copy.output=PathBuf::new();}
    fs::write(path,serde_json::to_vec_pretty(&copy).map_err(io::Error::other)?)
}
struct TerminalGuard;
impl TerminalGuard{fn enter()->io::Result<Self>{terminal::enable_raw_mode()?;execute!(io::stdout(),EnterAlternateScreen,Hide)?;Ok(Self)}}
impl Drop for TerminalGuard{fn drop(&mut self){let _=execute!(io::stdout(),ResetColor,Show,LeaveAlternateScreen);let _=terminal::disable_raw_mode();}}
fn width(c:char)->usize{let n=c as u32;if c.is_control(){0}else if (0x1100..=0x115f).contains(&n)||(0x2e80..=0xa4cf).contains(&n)||(0xac00..=0xd7a3).contains(&n)||(0xf900..=0xfaff).contains(&n)||(0xff01..=0xff60).contains(&n)||(0x1f300..=0x1faff).contains(&n){2}else{1}}
fn fit(s:&str,max:usize)->String{
    let mut out=String::new();let mut n=0;
    for c in s.chars(){if c.is_control(){continue}let cw=width(c);if n+cw>max{break}out.push(c);n+=cw;}
    out
}
// Compose a complete logical frame in memory. Paint only changed rows:
// no Clear(All) or Clear(CurrentLine) on the idle/processing timer.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row { text:String, fg:Color, bg:Color }
impl Default for Row { fn default()->Self{Self{text:String::new(),fg:WHITE,bg:BLACK}} }
#[derive(Debug)]
struct Frame { width:u16, height:u16, rows:Vec<Row> }
impl Frame {
    fn new(width:u16,height:u16)->Self{
        Self{width,height,rows:vec![Row::default();height as usize]}
    }
    fn set(&mut self,y:u16,text:&str,fg:Color,bg:Color){
        if let Some(row)=self.rows.get_mut(y as usize){
            *row=Row{text:fit(text,self.width.saturating_sub(1) as usize),fg,bg};
        }
    }
}
#[derive(Default)]
struct Screen { previous:Option<Frame> }
impl Screen {
    fn invalidate(&mut self){self.previous=None}
    fn paint(&mut self,frame:Frame)->io::Result<()>{
        let full=self.previous.as_ref().map_or(true,|p|p.width!=frame.width||p.height!=frame.height);
        let changed=|i:usize,row:&Row|->bool{
            if full {return !row.text.is_empty()||row.bg!=BLACK}
            self.previous.as_ref().and_then(|p|p.rows.get(i))!=Some(row)
        };
        // An unchanged frame produces absolutely no terminal output. This
        // matters for legacy Windows consoles, where queue! may still perform
        // immediate Win32 operations rather than buffered ANSI sequences.
        if !full && !frame.rows.iter().enumerate().any(|(i,r)|changed(i,r)){
            return Ok(())
        }
        let mut out=io::stdout().lock();
        if full {queue!(out,SetBackgroundColor(BLACK),Clear(ClearType::All))?;}
        let max=frame.width.saturating_sub(1) as usize;
        for (i,row) in frame.rows.iter().enumerate(){
            if !changed(i,row){continue}
            // Overwrite the row including its old tail in a single write.
            // Never erase it before printing; that would introduce flicker.
            let cells=row.text.chars().map(width).sum::<usize>();
            let mut text=row.text.clone();
            text.push_str(&" ".repeat(max.saturating_sub(cells)));
            queue!(out,MoveTo(0,i as u16),SetForegroundColor(row.fg),SetBackgroundColor(row.bg),Print(text))?;
        }
        queue!(out,ResetColor)?;
        out.flush()?;
        self.previous=Some(frame);Ok(())
    }
}
fn line(out:&mut Frame,y:u16,_w:u16,text:&str,color:Color)->io::Result<()>{
    out.set(y,text,color,BLACK);Ok(())
}
fn selected(out:&mut Frame,y:u16,_w:u16,text:&str)->io::Result<()>{
    out.set(y,text,BLACK,GREEN);Ok(())
}
fn fmt_time(seconds:f64)->String{let n=seconds.max(0.0) as u64;format!("{:02}:{:02}:{:02}",n/3600,n/60%60,n%60)}
fn bar(f:Option<f64>,w:usize)->String{
    let size=w.clamp(8,60);
    match f {Some(x)=>{let x=x.clamp(0.0,1.0);let n=(x*size as f64).floor() as usize;format!("[{}{}] {:5.1}%","#".repeat(n),"-".repeat(size-n),x*100.0)},None=>format!("[{}]  --.-%","-".repeat(size))}
}
fn open_dir(p:&Path)->io::Result<()>{
    fs::create_dir_all(p)?;
    #[cfg(windows)]{std::process::Command::new("explorer.exe").arg(p).spawn()?;}
    #[cfg(not(windows))]{std::process::Command::new("xdg-open").arg(p).spawn()?;}
    Ok(())
}
#[cfg(windows)]
fn pick_videos()->Vec<PathBuf>{rfd::FileDialog::new().set_title("Add videos").add_filter("Video", &["mp4","mkv","avi","mov","webm","m4v","ts","mts","mpeg","mpg","wmv"]).pick_files().unwrap_or_default()}
#[cfg(windows)]
fn pick_folder(current:&Path)->Option<PathBuf>{rfd::FileDialog::new().set_title("Choose output folder").set_directory(current).pick_folder()}
#[cfg(not(windows))]
fn input_line(prompt:&str)->Option<String>{
    let _=terminal::disable_raw_mode();let _=execute!(io::stdout(),Show,LeaveAlternateScreen);
    print!("{prompt}");let _=io::stdout().flush();let mut s=String::new();let ok=io::stdin().read_line(&mut s).is_ok();
    let _=execute!(io::stdout(),EnterAlternateScreen,Hide);let _=terminal::enable_raw_mode();
    if ok{Some(s.trim().trim_matches('"').into())}else{None}
}
#[cfg(not(windows))]
fn pick_videos()->Vec<PathBuf>{input_line("Video path: ").filter(|s|!s.is_empty()).map(|s|vec![PathBuf::from(s)]).unwrap_or_default()}
#[cfg(not(windows))]
fn pick_folder(_current:&Path)->Option<PathBuf>{input_line("Output folder: ").filter(|s|!s.is_empty()).map(PathBuf::from)}

const MENU:&[&str]=&["Add videos","Manage queue","Processing mode","Resolution","Video codec","Encoder","Quality","Frame rate","Audio","Container","AI tile size","Denoise (Fast)","Light sharpen","Output folder","Test duration","Test sample","Start queue","Open output folder","Reset options","AI backend","Exit","Priority","CPU threads","NCNN GPU device","NCNN jobs","Shutdown after queue"];
struct App {
    root:PathBuf,tools:Tools,settings:Settings,ui:interface::Preferences,files:Vec<PathBuf>,selected:usize,qsel:usize,queue_view:bool,
    running_view:bool,busy:bool,shutdown_selected:bool,shutdown:completion::Shutdown,progress:Progress,summary:Option<Summary>,note:String,logs:Vec<String>,
    rx:Option<mpsc::Receiver<WorkerEvent>>,cancel:Arc<AtomicBool>,pause:Arc<AtomicBool>,last_test:Option<engine::OutputInfo>,thread:Option<thread::JoinHandle<()>>,log_file:Option<File>,
}
impl App {
    fn new(root:PathBuf)->Self{
        let tools=Tools::discover(&root);let settings=load_settings(&root);let ui=interface::Preferences::load(&root);
        Self{root,tools,settings,ui,files:vec![],selected:0,qsel:0,queue_view:false,running_view:false,busy:false,shutdown_selected:false,shutdown:completion::Shutdown::default(),progress:Progress::default(),summary:None,note:String::new(),logs:vec![],rx:None,cancel:Arc::new(AtomicBool::new(false)),pause:Arc::new(AtomicBool::new(false)),last_test:None,thread:None,log_file:None}
    }
    fn add(&mut self,files:Vec<PathBuf>){let mut added=0;for p in files{
        let p=absolute(p);
        if p.is_file()&&!self.files.contains(&p){self.files.push(p);added+=1;}
        }self.note=format!("{added} video(s) added. {} in queue.",self.files.len());
    }
    fn log(&mut self,s:String){
        if let Some(f)=&mut self.log_file{let _=writeln!(f,"{s}");let _=f.flush();}
        self.logs.push(s);if self.logs.len()>100{self.logs.remove(0);}
    }
    fn start(&mut self,sample_seconds:Option<u32>){self.start_with_consent(sample_seconds,false);}
    fn start_with_consent(&mut self,sample_seconds:Option<u32>,allow_advanced_install:bool){
        if self.busy||self.shutdown.pending(){return}
        self.tools=Tools::discover(&self.root);
        if self.files.is_empty(){self.note="Add at least one video.".into();return}
        if !self.tools.ready(){self.note="FFmpeg/FFprobe missing. Use Tools > Install / update tools, or --install-tools.".into();return}
        if matches!(self.settings.mode.as_str(),"AI Movie"|"AI Anime")&&!self.tools.ai.is_file(){self.note="Real-ESRGAN missing. Use Tools > Install / update tools, or --install-tools.".into();return}
        if let Err(e)=self.settings.validate(){self.note=e;return}
        let files=if sample_seconds.is_some(){vec![self.files[self.qsel.min(self.files.len()-1)].clone()]}else{self.files.clone()};
        #[cfg(windows)]
        if crate::advanced::needed(&self.settings)&&!crate::advanced::present(&self.root,&self.settings)&&!allow_advanced_install{
            self.note="Optional AI tools missing. Approve setup in the desktop UI or use --job <json> --allow-advanced-downloads.".into();return
        }
        let job=Job{files,settings:self.settings.clone(),sample:sample_seconds.is_some(),sample_seconds,allow_advanced_install};
        let armed=cfg!(windows)&&self.shutdown_selected&&sample_seconds.is_none();
        self.shutdown.arm(armed,sample_seconds.is_some(),job.files.len());
        if sample_seconds.is_none(){self.shutdown_selected=false;}
        self.progress=Progress{total:job.files.len(),phase:"preparing".into(),message:"Preparing queue".into(),encoder_selected:job.settings.encoder.clone(),..Default::default()};
        self.logs.clear();self.summary=None;self.busy=true;self.running_view=true;self.queue_view=false;
        self.cancel=Arc::new(AtomicBool::new(false));self.pause=Arc::new(AtomicBool::new(false));let pause=self.pause.clone();let cancel=self.cancel.clone();let tools=self.tools.clone();
        let (tx,rx)=mpsc::channel();self.rx=Some(rx);
        let _=save_settings(&self.root,&self.settings);
        let dir=self.root.join("Data");let _=fs::create_dir_all(&dir);
        let ts=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        self.log_file=File::create(dir.join(format!("run-{ts}.log"))).ok();
        if armed{self.log("Shutdown selected: only after every queued movie is saved and a 60-second cancellation countdown.".into());}
        self.thread=Some(thread::spawn(move||{engine::execute_controlled(job,tools,cancel,pause,|e|{let _=tx.send(e);});}));
    }
    fn collect_worker(&mut self){
        let events:Vec<_>=self.rx.as_ref().map(|r|r.try_iter().collect()).unwrap_or_default();
        for e in events{match e{WorkerEvent::Progress(p)=>self.progress=p,WorkerEvent::Log(s)=>self.log(s),WorkerEvent::Finished(s)=>{
            if let Some(o)=s.outputs.iter().rev().find(|o|o.sample_start.is_some()){self.last_test=Some(o.clone());}
            self.log(format!("Run summary: {} saved / {} failed | {:.1} MiB total | elapsed {}",s.saved,s.failed,s.outputs.iter().map(|o|o.bytes as f64/1048576.0).sum::<f64>(),fmt_time(s.elapsed_seconds)));
            self.summary=Some(s);
        }}}
    }
    fn poll_worker(&mut self){
        self.collect_worker();
        if self.thread.as_ref().is_some_and(|t|t.is_finished()){
            let t=self.thread.take().unwrap();let panic=t.join().is_err();
            // Join before starting countdown. Drain all final messages and
            // require a successful explicit Summary from the worker.
            self.collect_worker();self.rx.take();self.busy=false;
            if panic||self.summary.is_none(){
                self.summary=None;self.note="Worker crashed or did not report completion; check Data logs.".into();self.progress.message=self.note.clone();
            }
            let cancelled=panic||self.cancel.load(Ordering::Relaxed);
            if self.shutdown.finish(self.summary.as_ref(),cancelled,Instant::now()){
                self.log("All queue outputs saved; shutdown countdown started (60 seconds). Cancel to keep Windows running.".into());
            }
            self.log_file.take();
        }
    }
    fn toggle_pause(&mut self){
        if self.busy&&self.progress.total>1&&(self.progress.current<self.progress.total||self.progress.paused)&&!self.cancel.load(Ordering::Relaxed){
            let paused=!self.pause.load(Ordering::Relaxed);self.pause.store(paused,Ordering::Relaxed);
            self.note=if paused{"Pause requested: current video will finish first.".into()}else{"Queue resume requested.".into()};
        }
    }
    fn cancel_shutdown(&mut self){
        if self.shutdown.cancel(){self.note="Shutdown cancelled.".into();self.log("Shutdown cancelled by user.".into());}
        self.shutdown_selected=false;
    }
    fn tick_shutdown(&mut self){
        if self.shutdown.take_due(Instant::now()){
            if let Err(e)=save_settings(&self.root,&self.settings){self.note=format!("Shutdown cancelled: could not save settings ({e}).");}
            else {self.note=match completion::request_shutdown(){Ok(())=>"Windows shutdown requested (not forced).".into(),Err(e)=>format!("Shutdown not performed: {e}")};}
            self.log(self.note.clone());
        }
    }
    fn value(&self,i:usize)->String {let s=&self.settings;match i {
        0=>"Enter / A".into(),1=>format!("{} video(s)",self.files.len()),2=>s.mode.clone(),3=>s.resolution.clone(),4=>s.codec.clone(),
        5=>s.encoder.clone(),6=>s.quality.clone(),7=>s.fps.clone(),8=>s.audio.clone(),9=>s.container.clone(),10=>if s.tile=="0"{"Auto".into()}else{s.tile.clone()},
        11=>if s.denoise{"On".into()}else{"Off".into()},12=>if s.sharpen{"On".into()}else{"Off".into()},13=>s.output.display().to_string(),
        14=>format!("{} seconds",self.ui.test_seconds),15=>"Random middle of selected video".into(),16=>format!("{} video(s)",self.files.len()),19=>s.ai_backend.clone(),21=>s.priority.clone(),22=>s.cpu_threads.clone(),23=>s.gpu_device.clone(),24=>s.gpu_jobs.clone(),
        25=>if !cfg!(windows){"Windows only".into()}else if self.shutdown_selected{"On (next full queue)".into()}else{"Off".into()},_=>String::new()
    }}
    fn cycle(&mut self,i:usize,delta:isize)->bool {
        if i==14{
            let choices=interface::TEST_DURATIONS;
            let j=(self.ui.duration_index() as isize+delta).rem_euclid(choices.len() as isize) as usize;
            self.ui.test_seconds=choices[j];
            if let Err(e)=self.ui.save(&self.root){self.note=format!("Could not save test duration: {e}");}
            return true
        }
        let s=&mut self.settings;
        let target=match i{
            2=>Some((&mut s.mode,engine::MODES)),3=>Some((&mut s.resolution,engine::RESOLUTIONS)),4=>Some((&mut s.codec,engine::CODECS)),5=>Some((&mut s.encoder,engine::ENCODERS)),
            6=>Some((&mut s.quality,engine::QUALITIES)),7=>Some((&mut s.fps,engine::RATES)),8=>Some((&mut s.audio,engine::AUDIO)),9=>Some((&mut s.container,engine::CONTAINERS)),10=>Some((&mut s.tile,engine::TILES)),19=>Some((&mut s.ai_backend,engine::AI_BACKENDS)),21=>Some((&mut s.priority,engine::PRIORITIES)),22=>Some((&mut s.cpu_threads,engine::CPU_THREADS)),23=>Some((&mut s.gpu_device,engine::GPU_DEVICES)),24=>Some((&mut s.gpu_jobs,engine::GPU_JOBS)),_=>None
        };
        if let Some((v,choices))=target{let j=choices.iter().position(|x|*x==v).unwrap_or(0);let j=(j as isize+delta).rem_euclid(choices.len() as isize) as usize;*v=choices[j].to_owned();return true}
        if i==25{if cfg!(windows){self.shutdown_selected=!self.shutdown_selected;}return true}if i==11{s.denoise=!s.denoise;true}else if i==12{s.sharpen=!s.sharpen;true}else{false}
    }
    fn activate(&mut self)->bool{
        if self.cycle(self.selected,1){return false}
        match self.selected{
            0=>self.add(pick_videos()),1=>self.queue_view=true,
            13=>if let Some(p)=pick_folder(&self.settings.output){self.settings.output=absolute(p);self.note="Output folder updated.".into()},
            15=>self.start(Some(self.ui.test_seconds)),16=>self.start(None),17=>if let Err(e)=open_dir(&self.settings.output){self.note=e.to_string()},
            18=>{self.shutdown_selected=false;self.settings=Settings::default();self.settings.output=self.root.join("Output");self.note="Options reset.".into()},
            20=>return true,_=>{}
        }false
    }
    fn key(&mut self,k:KeyEvent)->bool{
        if k.kind==KeyEventKind::Release{return false}
        let ctrl_c=k.modifiers.contains(KeyModifiers::CONTROL)&&k.code==KeyCode::Char('c');
        if self.running_view {
            if self.shutdown.pending(){
                if ctrl_c||matches!(k.code,KeyCode::Esc|KeyCode::Enter|KeyCode::Char('c')|KeyCode::Char('C')){self.cancel_shutdown();}
                return false
            }
            if self.busy && self.shutdown.armed()&&matches!(k.code,KeyCode::Char('d')|KeyCode::Char('D')){self.cancel_shutdown();return false}
            if self.busy && (ctrl_c||matches!(k.code,KeyCode::Esc|KeyCode::Char('C')|KeyCode::Char('c'))){
                self.shutdown.cancel();self.cancel.store(true,Ordering::Relaxed);self.note="Cancelling safely...".into();
            }else if self.busy&&matches!(k.code,KeyCode::Char('p')|KeyCode::Char('P')){self.toggle_pause();}
            else if !self.busy&&matches!(k.code,KeyCode::Enter|KeyCode::Esc){self.running_view=false;self.note.clear();}
            return false
        }
        if ctrl_c{return true}
        if self.queue_view {
            match k.code{
                KeyCode::Esc|KeyCode::Enter=>self.queue_view=false,
                KeyCode::Up=>self.qsel=self.qsel.saturating_sub(1),
                KeyCode::Down=>if !self.files.is_empty(){self.qsel=(self.qsel+1).min(self.files.len()-1)},
                KeyCode::Delete|KeyCode::Char('d')|KeyCode::Char('D')=>if self.qsel<self.files.len(){self.files.remove(self.qsel);self.qsel=self.qsel.min(self.files.len().saturating_sub(1));},
                KeyCode::Char('c')|KeyCode::Char('C')=>{self.files.clear();self.qsel=0;},
                KeyCode::Char('a')|KeyCode::Char('A')=>self.add(pick_videos()),_=>{}
            }
            return false
        }
        match k.code{
            KeyCode::Up=>self.selected=(self.selected+MENU.len()-1)%MENU.len(),KeyCode::Down=>self.selected=(self.selected+1)%MENU.len(),
            KeyCode::Left=>{self.cycle(self.selected,-1);},KeyCode::Right=>{self.cycle(self.selected,1);},KeyCode::Enter=>return self.activate(),
            KeyCode::Char('a')|KeyCode::Char('A')=>self.add(pick_videos()),KeyCode::Char('q')|KeyCode::Char('Q')=>self.queue_view=true,
            KeyCode::Char('s')|KeyCode::Char('S')=>self.start(None),KeyCode::Char('t')|KeyCode::Char('T')=>self.start(Some(self.ui.test_seconds)),
            KeyCode::Esc=>return true,_=>{}
        }false
    }
    fn draw(&self,screen:&mut Screen)->io::Result<()>{
        let (w,h)=terminal::size()?;let mut out=Frame::new(w,h);
        if h<10||w<48 {line(&mut out,0,w,"Resize terminal to at least 48 x 10.",YELLOW)?;return screen.paint(out)}
        line(&mut out,0,w,&format!(" REELSCALE  {}  |  PORTABLE RUST",VERSION),GREEN)?;
        line(&mut out,1,w,&format!(" FFmpeg: {}  |  AI: {}",if self.tools.ready(){"Ready"}else{"Missing"},if self.tools.ai.is_file(){"Ready"}else{"Missing"}),if self.tools.ready(){GREY}else{YELLOW})?;
        let (selected_encoder,active)=engine::encoder_labels(&self.settings,&self.progress,self.busy);
        line(&mut out,2,w,&format!(" {selected_encoder}  |  {active}"),BLUE)?;
        if self.running_view{
            let p=&self.progress;
            line(&mut out,3,w,&format!(" {}  |  {}",p.phase.to_uppercase(),p.message),if p.phase=="failed"||p.phase=="fatal"{YELLOW}else{GREEN})?;
            line(&mut out,4,w,&format!(" VIDEO {}/{}  {}",p.current,p.total,p.file),WHITE)?;
            line(&mut out,5,w,&format!(" {}",bar(p.file_fraction,w.saturating_sub(14) as usize)),GREEN)?;
            line(&mut out,6,w,&format!(" Elapsed {}  |  ETA {}",fmt_time(p.elapsed),p.eta.map(fmt_time).unwrap_or_else(||"--".into())),WHITE)?;
            if h>11 {
                let frames=if let Some(e)=p.estimated_frames{format!("{}/~{}",p.frames,e)}else{p.frames.to_string()};
                line(&mut out,7,w,&format!(" Frames {frames}  |  {} fps  |  Video {}",p.processing_fps.map(|v|format!("{v:.2}")).unwrap_or("--".into()),fmt_time(p.video_seconds)),WHITE)?;
                line(&mut out,8,w,&format!(" QUEUE  {} saved / {} failed / {} total",p.saved,p.failed,p.total),BLUE)?;
                line(&mut out,9,w,&format!(" {}",bar(Some(p.queue_fraction),w.saturating_sub(14) as usize)),BLUE)?;
                if h>13{line(&mut out,10,w,&engine::ai_label(&self.settings,p,self.busy),WHITE)?;let n=(h-13) as usize;for (i,s) in self.logs.iter().skip(self.logs.len().saturating_sub(n)).enumerate(){line(&mut out,11+i as u16,w,&format!(" {s}"),GREY)?;}}
            }
            if let Some(seconds)=self.shutdown.remaining(Instant::now()){
                line(&mut out,h-2,w,&format!(" WINDOWS SHUTDOWN IN {seconds}s | Enter / Esc / C Cancel"),YELLOW)?;
            }else{line(&mut out,h-2,w,if self.busy{if self.cancel.load(Ordering::Relaxed){" Cancelling..."}else if self.shutdown.armed(){" P Pause/resume | Esc / C Cancel | D Disarm shutdown"}else if self.pause.load(Ordering::Relaxed){" P Resume | Esc / C Cancel"}else{" P Pause after video | Esc / C Cancel"}}else{" Enter / Esc  Return to options"},YELLOW)?;}
        }else if self.queue_view{
            line(&mut out,3,w,&format!(" VIDEO QUEUE  |  {} items",self.files.len()),BLUE)?;
            let rows=h.saturating_sub(7) as usize;let start=self.qsel.saturating_sub(rows.saturating_sub(1));
            for (j,p) in self.files.iter().enumerate().skip(start).take(rows){
                let text=format!(" {:>3}. {}",j+1,p.display());
                if j==self.qsel{selected(&mut out,4+(j-start) as u16,w,&text)?;}else{line(&mut out,4+(j-start) as u16,w,&text,WHITE)?;}
            }
            line(&mut out,h-2,w," A Add | Up/Down Select | Del Remove | C Clear | Esc Back",YELLOW)?;
        }else{
            line(&mut out,3,w,&format!(" {} videos  |  {}",self.files.len(),if self.files.is_empty(){"Add videos to begin".into()}else{self.files[0].file_name().unwrap_or_default().to_string_lossy().into_owned()}),BLUE)?;
            let rows=h.saturating_sub(7) as usize;let begin=self.selected.saturating_sub(rows.saturating_sub(1)).min(MENU.len().saturating_sub(rows));
            for (i,m) in MENU.iter().enumerate().skip(begin).take(rows){
                let text=format!("  {:<23} {}",m,self.value(i));
                if i==self.selected{selected(&mut out,4+(i-begin) as u16,w,&text)?}else{line(&mut out,4+(i-begin) as u16,w,&text,WHITE)?}
            }
            line(&mut out,h-3,w,&format!(" {}",self.note),YELLOW)?;
            line(&mut out,h-2,w," Up/Down Navigate | Left/Right Change | Enter Select",GREY)?;
            line(&mut out,h-1,w," A Add | Q Queue | S Start | T Test | Esc Exit",GREY)?;
        }
        screen.paint(out)
    }
}
fn tui(root:PathBuf)->io::Result<()> {
    let _guard=TerminalGuard::enter()?;let mut app=App::new(root);
    let mut screen=Screen::default();
    loop {
        app.poll_worker();app.tick_shutdown();app.draw(&mut screen)?;
        if event::poll(Duration::from_millis(200))?{
            match event::read()?{
                Event::Key(k)=>{
                    // A file/folder dialog can temporarily take over the
                    // terminal. Linux's path prompt leaves/re-enters the
                    // alternate screen, so repaint once on return.
                    let dialog=!app.running_view && k.kind!=KeyEventKind::Release && (
                        matches!(k.code,KeyCode::Char('a')|KeyCode::Char('A')) ||
                        (!app.queue_view && k.code==KeyCode::Enter && matches!(app.selected,0|13))
                    );
                    if app.key(k){break}
                    if dialog{screen.invalidate();}
                },
                Event::Paste(s)=>if !app.running_view{let paths=s.lines().map(|x|PathBuf::from(x.trim().trim_matches('"'))).collect();app.add(paths);},
                _=>{}
            }
        }
    }
    save_settings(&app.root,&app.settings).ok();Ok(())
}
fn headless(path:&Path,root:&Path,allow_advanced_install:bool)->i32 {
    let result=fs::read_to_string(path).map_err(|e|e.to_string()).and_then(|s|serde_json::from_str::<Job>(s.trim_start_matches('\u{feff}')).map_err(|e|e.to_string()));
    let mut job=match result{Ok(j)=>j,Err(e)=>{eprintln!("Invalid job: {e}");return 2}};
    job.allow_advanced_install=allow_advanced_install;
    job.files=job.files.into_iter().map(absolute).collect();job.settings.output=if job.settings.output.as_os_str().is_empty(){root.join("Output")}else{absolute(job.settings.output)};
    let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();let _=ctrlc::set_handler(move||{c.store(true,Ordering::Relaxed);});
    let summary=engine::execute(job,Tools::discover(root),cancel,|e|println!("{}",serde_json::to_string(&e).unwrap_or_default()));
    if summary.cancelled{130}else if summary.failed>0||summary.fatal.is_some(){1}else{0}
}
fn main(){
    let root=app_root();let args:Vec<_>=env::args_os().skip(1).collect();
    #[cfg(all(windows, not(feature = "console-subsystem")))]
    if !args.is_empty() { gui::attach_console(args.first().is_some_and(|s|s=="--terminal")); }
    let code=match args.first().and_then(|s|s.to_str()){
        Some("--version")=>{println!("ReelScale {VERSION} (native Rust)");0},
        Some("--help")=>{println!("ReelScale {VERSION}\nLaunch with no arguments for interactive portable UI.\n--terminal    Classic keyboard/terminal interface.\n--job <json>  Run a batch headlessly; emit JSON progress lines.\n--job <json> --allow-advanced-downloads  Explicitly approve optional AI setup (Windows).\n--doctor      Show engine paths and whether files exist.\n--source-info <video>  Inspect local source metadata.\n--test-compatibility  Test local encoders and the selected AI mode (no downloads).\n--check-tools (Windows) Check versions and available updates.\n--install-tools (Windows) Download missing engines.\n--update-tools (Windows) Install verified updates.\n--version     Display version.");0},
        Some("--source-info")|Some("--test-compatibility")=>{
            let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();let _=ctrlc::set_handler(move||c.store(true,Ordering::Relaxed));
            let tools=Tools::discover(&root);
            let r=if args[0]=="--source-info"{args.get(1).ok_or("Missing video path".to_owned()).and_then(|p|engine::inspect_source(&tools,Path::new(p),&cancel))}else{engine::compatibility(&tools,&load_settings(&root),&cancel)};
            match r{Ok(s)=>{println!("{s}");0},Err(e)=>{eprintln!("{e}");if cancel.load(Ordering::Relaxed){130}else{1}}}
        },
        Some("--developer-test")|Some("--developer-media-test")=>{
            let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();let _=ctrlc::set_handler(move||c.store(true,Ordering::Relaxed));
            let report=if args[0]=="--developer-test"{developer::local(&root,&load_settings(&root),&cancel)}else{engine::developer_media_test(&Tools::discover(&root),&cancel)};
            match report{Ok(s)=>{println!("{s}");if s.lines().any(|l|l.contains(": FAIL")){1}else{0}},Err(e)=>{eprintln!("{e}");if cancel.load(Ordering::Relaxed){130}else{1}}}
        },
        Some("--doctor")=>{let t=Tools::discover(&root);println!("FFmpeg: {} [{}]\nFFprobe: {} [{}]\nReal-ESRGAN: {} [{}]",t.ffmpeg.display(),t.ffmpeg.is_file(),t.ffprobe.display(),t.ffprobe.is_file(),t.ai.display(),t.ai.is_file());if t.ready(){0}else{1}},
        #[cfg(windows)]
        Some("--check-tools")=>toolmgr::cli(&root,toolmgr::Action::Check),
        #[cfg(windows)]
        Some("--install-tools")=>toolmgr::cli(&root,toolmgr::Action::Missing),
        #[cfg(windows)]
        Some("--update-tools")=>toolmgr::cli(&root,toolmgr::Action::Update),
        Some("--job")=>if let Some(p)=args.get(1){headless(Path::new(p),&root,args.get(2).is_some_and(|a|a=="--allow-advanced-downloads"))}else{eprintln!("Missing job JSON path");2},
        Some("--terminal")=>match tui(root){Ok(())=>0,Err(e)=>{eprintln!("ReelScale terminal error: {e}");1}},
        Some(_) =>{eprintln!("Unknown option; run --help");2},
        None=>{
            #[cfg(all(windows, not(feature = "console-subsystem")))] { gui::run(root) }
            #[cfg(any(not(windows), feature = "console-subsystem"))] { match tui(root){Ok(())=>0,Err(e)=>{eprintln!("ReelScale UI error: {e}");1}} }
        }
    };
    std::process::exit(code)
}
