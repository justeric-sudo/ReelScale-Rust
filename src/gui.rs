// Native Win32 desktop front end.  No webview or console redraws.
// The processing engine and portable settings are shared with the terminal UI.
use super::*;
use crate::toolmgr::{self, Action as ToolAction, Event as ToolEvent};
use crate::interface::{self,Style,Palette,Colors,colorref};
use std::{cell::{Cell,RefCell}, mem::{size_of, zeroed}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Console::*, LibraryLoader::GetModuleHandleW, SystemServices::{SS_LEFT, SS_NOPREFIX, SS_OWNERDRAW}},
    UI::{Controls::*, Input::KeyboardAndMouse::{EnableWindow, SetFocus, GetFocus, GetKeyState, IsWindowEnabled, VK_CONTROL, VK_SHIFT, VK_F12, VK_F10, VK_LEFT, VK_RIGHT, VK_DOWN},
        Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, ShellExecuteW, SetWindowSubclass, DefSubclassProc, RemoveWindowSubclass}, WindowsAndMessaging::*},
};
use std::os::windows::ffi::{OsStringExt,OsStrExt};

const W: i32 = 880;
const H: i32 = 842;
const AI_ROW:i32=22;
const SOURCE_INFO:u16=151;const COMPARE:u16=152;const PAUSE:u16=153;const COMPAT:u16=154;const PRESET_FIRST:u16=330;
const MENU_HEIGHT:i32=26;
const MENU_FIRST:u16=140;
const MENU_NAMES:[&str;5]=["&File","&Tools","&View","&Help","&Developer"];
const DEVELOPER_MENU:usize=4;
const DEVELOPER_TOGGLE:u16=170;const DEVELOPER_LOCAL:u16=171;const DEVELOPER_MEDIA:u16=172;const DEVELOPER_COMPAT:u16=173;
const WHITE_RGB:u32=0xffffff;
const HEADER_ID: u16 = 117;
const OUTPUT_ID: u16 = 118;
const LOG_ID: u16 = 119;
const ICON_ID: usize = 101;
const MENU_ID: usize = 102;
const MISSING_TOOLS_DIALOG: usize = 103;
const DIALOG_DOWNLOAD: i32 = 124;
const DIALOG_MESSAGE: i32 = 125;
const WM_STARTUP_TOOLS: u32 = WM_APP+1;
const ADD: u16 = 101;
const REMOVE: u16 = 102;
const CLEAR: u16 = 103;
const QUEUE: u16 = 104;
const BROWSE: u16 = 105;
const OPEN: u16 = 106;
const START: u16 = 107;
const TEST: u16 = 108;
const TEST_DURATION:u16=130;
const TAB_FIRST:u16=131;
const STYLE_FIRST:u16=300;
const PALETTE_FIRST:u16=310;
const CANCEL: u16 = 109;
const RESET: u16 = 110;
const DENOISE: u16 = 111;
const SHARPEN: u16 = 112;
const TOOLS_CHECK: u16 = 113;
const TOOLS_UPDATE: u16 = 114;
const TOOLS_PROMPT: u16 = 115;
const TOOLS_REMIND: u16 = 116;
const PREFS: u16 = 126;
const TOOL_INFO: u16 = 127;
const PRIVACY: u16 = 128;
const SHUTDOWN: u16 = 129;
const PREFS_DIALOG:usize=104;
const QUIT: u16 = 120;
const ABOUT: u16 = 121;
const NOTICES: u16 = 122;
const COMBO_FIRST: u16 = 200;
const COMBOS: [(&str, &[&str]); 10] = [
    ("Processing mode", engine::MODES), ("Resolution", engine::RESOLUTIONS),
    ("Video codec", engine::CODECS), ("Encoder", engine::ENCODERS),
    ("Quality (CRF / CQ)", engine::QUALITIES), ("Frame rate", engine::RATES),
    ("Audio", engine::AUDIO), ("Container", engine::CONTAINERS),
    ("AI tile size", engine::TILES), ("AI backend", engine::AI_BACKENDS),
];
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().map(|c| if c == 0 {32} else {c}).chain(Some(0)).collect()
}
unsafe fn set_text(h: HWND, s: &str) { SetWindowTextW(h, wide(s).as_ptr()); }
unsafe fn msg(h: HWND, m: u32, w: usize, l: isize) -> isize { SendMessageW(h, m, w, l) }
unsafe fn enable(h: HWND, yes: bool) {
    if !h.is_null() && (IsWindowEnabled(h)!=0)!=yes { EnableWindow(h,yes as i32); }
}
unsafe fn alert(h: HWND, s: &str) {
    MessageBoxW(h, wide(s).as_ptr(), wide("ReelScale").as_ptr(), MB_OK | MB_ICONINFORMATION);
}
pub fn attach_console(allocate: bool) {
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 && allocate {
            AllocConsole();
        }
    }
}
struct ToolTask {
    action: ToolAction,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<ToolEvent>,
    thread: thread::JoinHandle<()>,
}
struct AuxTask{label:String,cancel:Arc<AtomicBool>,thread:thread::JoinHandle<engine::Result<String>>}
struct Gui {
    app: App,
    h: HWND,
    inst: HINSTANCE,
    scale: f64,
    layout_offset: i32,
    menu: HMENU,
    menu_buttons:[HWND;5],
    developer_visible:bool,
    font: HFONT,
    title_font: HFONT,
    bold_font:HFONT,
    header: HWND,
    queue: HWND,
    queue_count: HWND,
    combos: [HWND; 10],
    tabs:[HWND;3],
    tab_controls:[Vec<HWND>;3],
    active_tab:usize,
    mode_label:HWND,
    mode_description:HWND,
    encoder_selected:HWND,
    encoder_active:HWND,
    ai_status:HWND,
    info_button:HWND,
    aux:Option<AuxTask>,
    test_duration:HWND,
    denoise: HWND,
    sharpen: HWND,
    output: HWND,
    log: HWND,
    status: HWND,
    timing: HWND,
    file_label: HWND,
    total_label: HWND,
    file_bar: HWND,
    total_bar: HWND,
    note: HWND,
    tools_label: HWND,
    tools_detail: HWND,
    quit_button: HWND,
    shutdown_checkbox:HWND,
    last_menu_enabled: Option<bool>,
    tools_prompt: HWND,
    tools_remind: HWND,
    tool_prefs: toolmgr::Preferences,
    tool_task: Option<ToolTask>,
    tool_progress: toolmgr::Progress,
    cancel_button: HWND,
    busy_controls: Vec<HWND>,
    last_busy: Option<bool>,
    last_log: String,
    labels: Vec<(HWND, String)>,
    last_bars: [i32;2],
    close_pending: bool,
}
impl Gui {
    unsafe fn new(root: PathBuf, inst: HINSTANCE, scale:f64, menu:HMENU) -> Self {
        let font = CreateFontW(-(14.0*scale).round() as i32,0,0,0,400,0,0,0,1,0,0,0,0,wide("Tahoma").as_ptr());
        let bold_font=CreateFontW(-(14.0*scale).round() as i32,0,0,0,700,0,0,0,1,0,0,0,0,wide("Tahoma").as_ptr());
        let title_font = CreateFontW(-(17.0*scale).round() as i32,0,0,0,700,0,0,0,1,0,0,0,0,wide("Tahoma").as_ptr());
        let tool_prefs=toolmgr::Preferences::load(&root);
        Self { app: App::new(root), h:null_mut(), inst, scale,layout_offset:0,menu,menu_buttons:[null_mut();5],developer_visible:false,
            font,title_font,bold_font,header:null_mut(),queue:null_mut(),queue_count:null_mut(),combos:[null_mut();10],tabs:[null_mut();3],tab_controls:std::array::from_fn(|_|Vec::new()),active_tab:0,mode_label:null_mut(),mode_description:null_mut(),encoder_selected:null_mut(),encoder_active:null_mut(),ai_status:null_mut(),info_button:null_mut(),aux:None,test_duration:null_mut(),
            denoise:null_mut(),sharpen:null_mut(),output:null_mut(),log:null_mut(),status:null_mut(),timing:null_mut(),
            file_label:null_mut(),total_label:null_mut(),file_bar:null_mut(),total_bar:null_mut(),note:null_mut(),tools_label:null_mut(),tools_detail:null_mut(),
            quit_button:null_mut(),shutdown_checkbox:null_mut(),last_menu_enabled:None,tools_prompt:null_mut(),tools_remind:null_mut(),
            tool_prefs,tool_task:None,tool_progress:toolmgr::Progress::default(),
            cancel_button:null_mut(),busy_controls:Vec::new(),last_busy:None,last_log:String::new(),labels:Vec::new(),last_bars:[-1;2],close_pending:false }
    }
    fn px(&self, n:i32)->i32{(n as f64*self.scale).round() as i32}
    unsafe fn child(&self, class:&str, text:&str, id:u16, style:u32, ex:u32, x:i32,y:i32,w:i32,h:i32) -> HWND {
        let hwnd=CreateWindowExW(ex,wide(class).as_ptr(),wide(text).as_ptr(),WS_CHILD|WS_VISIBLE|style,
            self.px(x),self.px(y+self.layout_offset),self.px(w),self.px(h),self.h,id as usize as HMENU,self.inst,null());
        if !hwnd.is_null() {
            // Disable themed painting per control, not globally or system-wide.
            SetWindowTheme(hwnd,wide("").as_ptr(),wide("").as_ptr());
            msg(hwnd,WM_SETFONT,self.font as usize,1);
            if class=="BUTTON" {
                // Keep native button behavior/accessibility; replace paint only.
                SetWindowSubclass(hwnd,Some(button_proc),1,0);
            }
        }
        hwnd
    }
    unsafe fn label(&self,text:&str,x:i32,y:i32,w:i32,h:i32)->HWND{
        self.child("STATIC",text,0,SS_LEFT as u32|SS_NOPREFIX as u32,0,x,y,w,h)
    }
    unsafe fn heading(&self,text:&str,x:i32,y:i32,w:i32,h:i32)->HWND{
        let ctl=self.label(text,x,y,w,h);
        msg(ctl,WM_SETFONT,self.bold_font as usize,1);ctl
    }
    unsafe fn button(&self,id:u16,text:&str,x:i32,y:i32,w:i32)->HWND{
        self.child("BUTTON",text,id,WS_TABSTOP|BS_PUSHBUTTON as u32,0,x,y,w,27)
    }
    unsafe fn progress(&self,x:i32,y:i32,w:i32)->HWND{
        let h=self.child("msctls_progress32","",0,0,WS_EX_CLIENTEDGE,x,y,w,19);
        if !h.is_null(){SetWindowSubclass(h,Some(progress_proc),2,0);}
        let c=interface::colors(self.app.ui.style,self.app.ui.palette);
        msg(h,PBM_SETRANGE32,0,1000); msg(h,PBM_SETBARCOLOR,0,colorref(c.accent) as isize);
        msg(h,PBM_SETBKCOLOR,0,colorref(c.field) as isize);h
    }
    unsafe fn switch_tab(&mut self,index:usize){
        if index>=self.tabs.len(){return}
        self.active_tab=index;
        // All controls stay alive; changing tabs never alters preferences.
        // Hidden controls are skipped by the native keyboard traversal.
        for i in 0..self.tabs.len(){
            msg(self.tabs[i],BM_SETCHECK,usize::from(i==index),0);
            InvalidateRect(self.tabs[i],null(),0);
            if i!=index{for &ctl in &self.tab_controls[i]{ShowWindow(ctl,SW_HIDE);}}
        }
        for &ctl in &self.tab_controls[index]{ShowWindow(ctl,SW_SHOWNA);}
        let r=RECT{left:self.px(24),top:self.px(214+MENU_HEIGHT),right:self.px(856),bottom:self.px(352+MENU_HEIGHT)};
        InvalidateRect(self.h,&r,1);
    }
    unsafe fn build(&mut self) -> bool {
        // Draw the menu strip inside the client area. Windows no longer paints
        // a separate white non-client menu bar over the active palette.
        let mut x=8;
        for (i,(title,width)) in MENU_NAMES.iter().zip([54,63,58,58,96]).enumerate(){
            self.menu_buttons[i]=self.child("BUTTON",title,MENU_FIRST+i as u16,WS_TABSTOP|BS_PUSHBUTTON as u32,0,x,1,width,23);
            x+=width;
        }
        ShowWindow(self.menu_buttons[DEVELOPER_MENU],SW_HIDE);
        self.layout_offset=MENU_HEIGHT;
        // ReelFetch's compact, tabbed workspace structure, implemented using
        // native Win32 controls. Original ReelScale text and icon stay intact.
        self.header=self.child("STATIC",&format!("ReelScale-gui  {}  |  Video restoration", VERSION),HEADER_ID,
            SS_OWNERDRAW as u32,0,12,8,856,31);
        msg(self.header,WM_SETFONT,self.title_font as usize,1);

        self.heading("Video queue",24,57,134,22);
        self.queue_count=self.label("",167,59,330,22);
        self.info_button=self.button(SOURCE_INFO,"&Info...",510,53,70);
        let a=self.button(ADD,"&Add videos...",586,53,124);
        let r=self.button(REMOVE,"&Remove",716,53,70);
        let c=self.button(CLEAR,"C&lear",792,53,64);
        self.queue=self.child("LISTBOX","",QUEUE,
            WS_TABSTOP|WS_VSCROLL|WS_HSCROLL|LBS_NOTIFY as u32|LBS_NOINTEGRALHEIGHT as u32|LBS_OWNERDRAWFIXED as u32|LBS_HASSTRINGS as u32,WS_EX_CLIENTEDGE,24,88,832,83);
        DragAcceptFiles(self.h,1);
        self.busy_controls.extend([a,r,c,self.queue]);

        for (i,(text,x,w)) in [("&Video",24,116),("A&udio",146,116),("AI &filters",268,136)].iter().enumerate(){
            self.tabs[i]=self.child("BUTTON",text,TAB_FIRST+i as u16,WS_TABSTOP|BS_RADIOBUTTON as u32,0,*x,182,*w,31);
            msg(self.tabs[i],WM_SETFONT,self.bold_font as usize,1);
        }
        self.mode_label=self.label("",420,189,300,19);
        let reset=self.button(RESET,"Reset options",735,183,121);
        self.busy_controls.push(reset);

        // Settings are split by function, retaining the original index order
        // internally so existing settings, validation and CLI JSON still work.
        // (tab, column, row), corresponding to COMBOS above.
        let placements=[(2,0,0),(0,0,0),(0,1,0),(0,2,0),(0,0,1),
                        (0,1,1),(1,0,0),(0,2,1),(2,1,0),(2,2,0)];
        for (i,(label,choices)) in COMBOS.iter().enumerate() {
            let (tab,col,row)=placements[i];
            let x=36+col as i32*270;let y=228+row as i32*55;
            let width=if tab==1{390}else{252};
            let label=self.heading(label,x,y,width,19);
            let h=self.child("COMBOBOX","",COMBO_FIRST+i as u16,WS_TABSTOP|WS_VSCROLL|CBS_DROPDOWNLIST as u32|CBS_OWNERDRAWFIXED as u32|CBS_HASSTRINGS as u32,0,x,y+20,width,190);
            msg(h,CB_SETITEMHEIGHT,usize::MAX,self.px(23) as isize);
            msg(h,CB_SETITEMHEIGHT,0,self.px(22) as isize);
            for item in *choices {
                let display=if i==8 && *item=="0" {"Auto"} else {item};
                msg(h,CB_ADDSTRING,0,wide(display).as_ptr() as isize);
            }
            self.combos[i]=h;self.busy_controls.push(h);self.tab_controls[tab].extend([label,h]);
        }
        let audio_note=self.label("Same as source copies the original audio when compatible with the output container.",36,286,796,40);
        self.tab_controls[1].push(audio_note);
        self.denoise=self.child("BUTTON","Denoise (Fast)",DENOISE,WS_TABSTOP|BS_AUTOCHECKBOX as u32,0,36,287,232,22);
        self.sharpen=self.child("BUTTON","Light sharpen",SHARPEN,WS_TABSTOP|BS_AUTOCHECKBOX as u32,0,306,287,232,22);
        self.busy_controls.extend([self.denoise,self.sharpen]);
        self.tab_controls[2].extend([self.denoise,self.sharpen]);
        // Contextual guidance occupies the unused space below the AI controls.
        self.mode_description=self.label("",36,313,808,35);
        self.tab_controls[2].push(self.mode_description);

        self.encoder_selected=self.heading("",24,360,360,22);
        self.encoder_active=self.heading("",396,360,460,22);
        self.ai_status=self.label("",24,383,832,20);
        self.layout_offset+=AI_ROW;

        self.heading("Save in",24,394,66,23);
        self.output=self.child("EDIT","",OUTPUT_ID,ES_AUTOHSCROLL as u32|ES_READONLY as u32,WS_EX_CLIENTEDGE,92,389,539,27);
        let browse=self.button(BROWSE,"&Change...",638,389,102);
        self.button(OPEN,"Open folder",746,389,110);
        self.busy_controls.push(browse);

        self.heading("External tools",24,431,125,19);
        self.tools_label=self.label("",160,431,696,19);
        self.tools_prompt=self.child("BUTTON","Ask to download missing tools",TOOLS_PROMPT,WS_TABSTOP|BS_AUTOCHECKBOX as u32,0,24,453,266,20);
        self.tools_remind=self.child("BUTTON","Weekly tool update reminders",TOOLS_REMIND,WS_TABSTOP|BS_AUTOCHECKBOX as u32,0,302,453,266,20);
        msg(self.tools_prompt,BM_SETCHECK,self.tool_prefs.prompt_missing_tools as usize,0);
        msg(self.tools_remind,BM_SETCHECK,self.tool_prefs.reminders as usize,0);
        self.tools_detail=self.label("",24,477,832,19);

        self.status=self.heading("",24,507,832,20);
        self.file_label=self.label("Video: --",24,532,410,19);
        self.total_label=self.label("Queue: --",448,532,408,19);
        self.file_bar=self.progress(24,552,410);
        self.total_bar=self.progress(448,552,408);
        self.timing=self.label("",24,579,832,20);

        let test=self.button(TEST,"&Test sample",24,611,110);
        self.test_duration=self.child("COMBOBOX","",TEST_DURATION,WS_TABSTOP|WS_VSCROLL|CBS_DROPDOWNLIST as u32|CBS_OWNERDRAWFIXED as u32|CBS_HASSTRINGS as u32,0,140,613,100,270);
        msg(self.test_duration,CB_SETITEMHEIGHT,usize::MAX,self.px(20) as isize);
        msg(self.test_duration,CB_SETITEMHEIGHT,0,self.px(20) as isize);
        for seconds in interface::TEST_DURATIONS{
            msg(self.test_duration,CB_ADDSTRING,0,wide(&format!("{seconds} sec")).as_ptr() as isize);
        }
        msg(self.test_duration,CB_SETCURSEL,self.app.ui.duration_index(),0);
        self.shutdown_checkbox=self.child("BUTTON","Shutdown after queue",SHUTDOWN,WS_TABSTOP|BS_AUTOCHECKBOX as u32,0,254,614,232,22);
        self.quit_button=self.button(QUIT,"&Quit",519,611,82);
        self.cancel_button=self.button(CANCEL,"Cancel",609,611,111);
        let start=self.button(START,"&Start queue",728,611,128);
        self.busy_controls.extend([test,self.test_duration,start,self.shutdown_checkbox]);
        self.label("Tests sample a random middle section.",24,641,832,19);
        self.heading("Activity",24,662,832,19);
        self.log=self.child("EDIT","",LOG_ID,WS_TABSTOP|WS_VSCROLL|WS_HSCROLL|ES_MULTILINE as u32|ES_READONLY as u32|ES_AUTOHSCROLL as u32|ES_AUTOVSCROLL as u32,WS_EX_CLIENTEDGE,24,683,832,95);
        msg(self.log,EM_LIMITTEXT,0,0);
        // Status/info footer: reuse the existing note and leave the log above it.
        self.note=self.label("",24,786,832,20);
        self.sync_settings();self.switch_tab(0);self.refresh_queue();self.refresh();
        SetFocus(a);
        !self.header.is_null() && !self.queue.is_null() && !self.log.is_null()
            && self.combos.iter().all(|h|!h.is_null()) && self.tabs.iter().all(|h|!h.is_null())
            && !self.ai_status.is_null() && !self.info_button.is_null() && !self.mode_description.is_null() && !self.encoder_selected.is_null() && !self.encoder_active.is_null()
            && !self.note.is_null() && !self.file_bar.is_null() && !self.total_bar.is_null()
            && !self.quit_button.is_null() && !self.test_duration.is_null() && !self.shutdown_checkbox.is_null() && !self.menu.is_null() && self.menu_buttons.iter().all(|h|!h.is_null())
    }
    unsafe fn sync_settings(&self) {
        let s=&self.app.settings;
        let vals=[&s.mode,&s.resolution,&s.codec,&s.encoder,&s.quality,&s.fps,&s.audio,&s.container,&s.tile,&s.ai_backend];
        for (i,val) in vals.iter().enumerate(){
            let j=COMBOS[i].1.iter().position(|x|*x==val.as_str()).unwrap_or(0);
            msg(self.combos[i],CB_SETCURSEL,j,0);
        }
        msg(self.denoise,BM_SETCHECK,s.denoise as usize,0);
        msg(self.sharpen,BM_SETCHECK,s.sharpen as usize,0);
        set_text(self.output,&s.output.to_string_lossy());
    }
    unsafe fn pull_settings(&mut self) {
        for i in 0..self.combos.len() {
            let j=msg(self.combos[i],CB_GETCURSEL,0,0);
            if j<0 { continue }
            let Some(v)=COMBOS[i].1.get(j as usize) else {continue};
            let s=&mut self.app.settings;
            let dest=match i {0=>&mut s.mode,1=>&mut s.resolution,2=>&mut s.codec,3=>&mut s.encoder,
                4=>&mut s.quality,5=>&mut s.fps,6=>&mut s.audio,7=>&mut s.container,8=>&mut s.tile,_=>&mut s.ai_backend};
            *dest=(*v).to_owned();
        }
        self.app.settings.denoise=msg(self.denoise,BM_GETCHECK,0,0)==BST_CHECKED as isize;
        self.app.settings.sharpen=msg(self.sharpen,BM_GETCHECK,0,0)==BST_CHECKED as isize;
    }
    unsafe fn refresh_queue(&mut self) {
        msg(self.queue,WM_SETREDRAW,0,0);
        msg(self.queue,LB_RESETCONTENT,0,0);
        let mut max=834;
        for (i,p) in self.app.files.iter().enumerate() {
            let s=format!("{:>3}.  {}",i+1,p.display());max=max.max(s.encode_utf16().count()*9);
            msg(self.queue,LB_ADDSTRING,0,wide(&s).as_ptr() as isize);
        }
        msg(self.queue,LB_SETHORIZONTALEXTENT,self.px(max.min(30000) as i32) as usize,0);
        if !self.app.files.is_empty() {
            self.app.qsel=self.app.qsel.min(self.app.files.len()-1);
            msg(self.queue,LB_SETCURSEL,self.app.qsel,0);
        } else {self.app.qsel=0;}
        msg(self.queue,WM_SETREDRAW,1,0);
        InvalidateRect(self.queue,null(),1);
        set_text(self.queue_count,&format!("{} video(s) in queue  |  Drop files here to add",self.app.files.len()));
    }
    unsafe fn changed(&mut self,h:HWND,s:String) {
        if let Some((_,old))=self.labels.iter_mut().find(|(k,_)|*k==h) {
            if *old==s {return} *old=s.clone();
        } else {self.labels.push((h,s.clone()));}
        set_text(h,&s);
    }
    fn start_aux(&mut self,label:&str,action:impl FnOnce(&Arc<AtomicBool>)->engine::Result<String>+Send+'static){
        if self.aux.is_some()||self.app.busy||self.tool_task.is_some()||self.close_pending||self.app.shutdown.pending(){return}
        let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();
        let thread=thread::spawn(move||action(&c));self.aux=Some(AuxTask{label:label.into(),cancel,thread});
        self.app.note=format!("{label} — running locally. Cancel to stop.");
    }
    unsafe fn poll_aux(&mut self){
        if !self.aux.as_ref().is_some_and(|t|t.thread.is_finished()){return}
        let task=self.aux.take().unwrap();
        let result=task.thread.join().unwrap_or_else(|_|Err("Local diagnostic worker stopped unexpectedly".into()));
        let message=match result{Ok(s)=>s,Err(e)=>format!("{}: {e}",task.label)};
        for line in message.lines(){self.app.log(line.to_owned());}
        self.app.note=format!("{} finished. See Activity.",task.label);
        self.refresh();
        if !self.close_pending&&!task.cancel.load(Ordering::Relaxed){alert(self.h,&message);}
    }
    fn tool_installing(&self)->bool{self.tool_task.as_ref().is_some_and(|t|t.action.installs())}
    fn start_tools(&mut self,action:ToolAction){
        if self.close_pending||self.aux.is_some()||self.app.shutdown.pending()||self.tool_task.is_some() || (action.installs()&&self.app.busy){return}
        let root=self.app.root.clone();
        let cancel=Arc::new(AtomicBool::new(false));let c=cancel.clone();
        let (tx,rx)=mpsc::channel();
        let thread=thread::spawn(move||{toolmgr::run(&root,action,&c,|e|{let _=tx.send(e);});});
        self.tool_task=Some(ToolTask{action,cancel,rx,thread});
        self.tool_progress=toolmgr::Progress{message:"Checking portable tools...".into(),..Default::default()};
    }
    unsafe fn startup_tools(&mut self){
        let missing=toolmgr::missing_managed(&self.app.root);
        match self.tool_prefs.startup_action(!missing.is_empty(),toolmgr::all_core_tools_present(&self.app.root)){
            toolmgr::StartupAction::Ask=>{
                let text=wide(&format!("Missing tools: {}.\n\nDownload the missing tools now? Both packages together are about 165 MB (size may vary). Downloads are verified and stored locally, without administrator access.\n\nTo install manually, put ffmpeg.exe and ffprobe.exe in tools\\ffmpeg; put realesrgan-ncnn-vulkan.exe and its models folder in tools\\realesrgan. Restart ReelScale, or use Tools > Install / update tools later.\n\nChoosing manual / later turns off this startup prompt. You can enable it again in the main window.",missing.join(", ")));
                let result=DialogBoxParamW(self.inst,MISSING_TOOLS_DIALOG as *const u16,self.h,Some(missing_tools_proc),text.as_ptr() as isize);
                // If loading the dialog fails, still require explicit approval;
                // the No choice is default, never a silent install.
                let approved=if result == -1{
                    MessageBoxW(self.h,wide("Missing external tools. Download the missing packages now?\n\nYes: download now. No: install manually / later. You can use Tools > Install / update tools at any time.").as_ptr(),wide("ReelScale — Missing tools").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES
                }else{result==DIALOG_DOWNLOAD as isize};
                let action=self.tool_prefs.record_missing_choice(approved);
                msg(self.tools_prompt,BM_SETCHECK,self.tool_prefs.prompt_missing_tools as usize,0);
                if let Err(e)=self.tool_prefs.save(&self.app.root){self.app.log(format!("Tool preference save failed: {e}"));}
                if let Some(action)=action{self.start_tools(action);}
                else{self.app.log("Tool download postponed. Install manually or use Tools > Install / update tools.".into());}
            },
            toolmgr::StartupAction::CheckOnly=>self.start_tools(ToolAction::Check),
            toolmgr::StartupAction::Idle=>{}
        }
    }
    fn poll_tools(&mut self){
        let mut stopped=false;
        let events:Vec<_>=if let Some(t)=&self.tool_task{
            let mut events=Vec::new();
            loop{match t.rx.try_recv(){Ok(e)=>events.push(e),Err(mpsc::TryRecvError::Empty)=>break,Err(mpsc::TryRecvError::Disconnected)=>{stopped=true;break}}}
            events
        }else{Vec::new()};
        let mut done=false;
        for e in events{
            match e{
                ToolEvent::Progress(p)=>{
                    if p.message!=self.tool_progress.message&&!p.message.starts_with("Downloading")&&!self.app.busy{
                        self.app.log(format!("Tools: {}",p.message));
                    }
                    self.tool_progress=p;
                },
                ToolEvent::Finished(report)=>{
                    self.app.log(format!("Tools: {}",report.notice));
                    if report.ff_update||report.ai_update{self.app.log(format!("Tools: {}",report.update_notice()));}
                    self.tool_prefs.report=report;
                    self.tool_prefs.last_check=toolmgr::now();
                    if let Err(e)=self.tool_prefs.save(&self.app.root){self.app.log(format!("Tools settings save failed: {e}"));}
                    self.app.tools=Tools::discover(&self.app.root);
                    done=true;
                }
            }
        }
        if done{
            if let Some(t)=self.tool_task.take(){let _=t.thread.join();}
            self.tool_progress=toolmgr::Progress::default();
        }else if stopped {
            {
                if let Some(t)=self.tool_task.take(){let _=t.thread.join();}
                self.tool_prefs.report.notice="Tool worker stopped unexpectedly. Try Tools > Check for tool updates again.".into();
                self.tool_prefs.last_check=toolmgr::now();let _=self.tool_prefs.save(&self.app.root);
                self.app.log(self.tool_prefs.report.notice.clone());
                self.tool_progress=toolmgr::Progress::default();
            }
        }
        if !self.close_pending && self.aux.is_none() && !self.app.busy && !self.app.shutdown.pending() && self.tool_task.is_none() && toolmgr::all_core_tools_present(&self.app.root) && self.tool_prefs.due(){ self.start_tools(ToolAction::Check); }
    }
    unsafe fn refresh(&mut self) {
        let tool_installing=self.tool_installing();
        let pending=self.app.shutdown.pending();
        let busy=self.app.busy||tool_installing||pending||self.aux.is_some();
        let cancelling=self.app.cancel.load(Ordering::Relaxed) && self.app.busy;
        let tool_cancelling=self.tool_task.as_ref().is_some_and(|t|t.cancel.load(Ordering::Relaxed));
        if self.last_busy != Some(busy) {
            for h in &self.busy_controls {enable(*h,!busy);}
            self.last_busy=Some(busy);
        }
        enable(self.cancel_button,self.aux.as_ref().is_some_and(|t|!t.cancel.load(Ordering::Relaxed))||pending||(self.app.busy&&!cancelling)||(!self.app.busy&&self.tool_task.is_some()&&!tool_cancelling));
        self.changed(self.cancel_button,if pending{"Keep PC on".into()}else{"Cancel".into()});
        let checked=msg(self.shutdown_checkbox,BM_GETCHECK,0,0)==BST_CHECKED as isize;
        let show_checked=self.app.shutdown_selected||self.app.shutdown.armed()||pending;
        if checked!=show_checked{msg(self.shutdown_checkbox,BM_SETCHECK,show_checked as usize,0);}
        // Disarming a running job is safe and does not interrupt encoding;
        // re-arming during processing is not allowed.
        enable(self.shutdown_checkbox,(!busy&&!self.close_pending)||(self.app.busy&&self.app.shutdown.armed()&&!self.close_pending));
        // Do not redraw the menu or re-enable conflicting commands on every
        // progress tick. Both menu items are available only while idle.
        let menu_enabled=!self.close_pending&&!self.app.busy&&!pending&&self.tool_task.is_none()&&self.aux.is_none();
        if self.last_menu_enabled!=Some(menu_enabled) {
            let tools_menu=GetSubMenu(self.menu,1);
            if !tools_menu.is_null(){
                let flags=MF_BYCOMMAND|if menu_enabled{MF_ENABLED}else{MF_GRAYED};
                EnableMenuItem(tools_menu,TOOLS_CHECK as u32,flags);
                EnableMenuItem(tools_menu,TOOLS_UPDATE as u32,flags);
                let file=GetSubMenu(self.menu,0);
                EnableMenuItem(file,PREFS as u32,flags);
                EnableMenuItem(tools_menu,COMPAT as u32,flags);
                let presets=GetSubMenu(file,4);
                for i in 0..interface::PRESET_NAMES.len(){EnableMenuItem(presets,PRESET_FIRST as u32+i as u32,flags);}
                EnableMenuItem(file,4,MF_BYPOSITION|if menu_enabled{MF_ENABLED}else{MF_GRAYED});
                for (menu,id) in [(tools_menu,TOOL_INFO),(GetSubMenu(self.menu,3),ABOUT),(GetSubMenu(self.menu,3),NOTICES),(GetSubMenu(self.menu,3),PRIVACY)]{
                    EnableMenuItem(menu,id as u32,flags);
                }
                let view=GetSubMenu(self.menu,2);
                for (section,base,count) in [(0,STYLE_FIRST,Style::ALL.len()),(1,PALETTE_FIRST,Palette::ALL.len())]{
                    let sub=GetSubMenu(view,section);
                    for i in 0..count{EnableMenuItem(sub,(base as usize+i) as u32,flags);}
                }
                let developer=GetSubMenu(self.menu,DEVELOPER_MENU as i32);
                for id in [DEVELOPER_LOCAL,DEVELOPER_MEDIA,DEVELOPER_COMPAT]{
                    EnableMenuItem(developer,id as u32,flags);
                }
                // Native popups read their current enabled state when opened.
            }
            self.last_menu_enabled=Some(menu_enabled);
        }
        let file_menu=GetSubMenu(self.menu,0);
        let can_info=menu_enabled&&!self.app.files.is_empty();
        enable(self.info_button,can_info);
        EnableMenuItem(file_menu,SOURCE_INFO as u32,MF_BYCOMMAND|if can_info{MF_ENABLED}else{MF_GRAYED});
        EnableMenuItem(file_menu,COMPARE as u32,MF_BYCOMMAND|if menu_enabled&&self.app.last_test.is_some(){MF_ENABLED}else{MF_GRAYED});
        let can_pause=self.app.busy&&self.app.progress.total>1&&(self.app.progress.current<self.app.progress.total||self.app.progress.paused)&&!cancelling;
        EnableMenuItem(file_menu,PAUSE as u32,MF_BYCOMMAND|if can_pause{MF_ENABLED}else{MF_GRAYED});
        CheckMenuItem(file_menu,PAUSE as u32,MF_BYCOMMAND|if self.app.pause.load(Ordering::Relaxed){MF_CHECKED}else{MF_UNCHECKED});
        enable(self.quit_button,!self.close_pending);
        enable(self.tools_prompt,!busy&&self.tool_task.is_none());
        enable(self.tools_remind,!busy&&self.tool_task.is_none());
        let (ff,ai)=toolmgr::present(&self.app.root);
        let report=&self.tool_prefs.report;
        let version=|ready:bool,v:&str|->String{if !ready{"Missing".into()}else if v.is_empty()||v=="Missing"{"Ready".into()}else{v.to_owned()}};
        let status_text=format!("FFmpeg / FFprobe: {}    |    Real-ESRGAN: {}",version(ff,&report.ff_installed),version(ai,&report.ai_installed));
        let detail=if self.tool_task.is_some(){if tool_cancelling{"Cancelling tool operation...".into()}else{self.tool_progress.message.clone()}}
            else if report.ff_update||report.ai_update{report.update_notice()}
            else if !ff||!ai{"Missing tools — install manually or use Tools > Install / update tools.".into()}
            else if report.notice.is_empty(){"Tools ready — use Tools > Check for tool updates for current versions.".into()}else{report.notice.clone()};
        self.changed(self.tools_label,status_text);self.changed(self.tools_detail,detail);
        self.changed(self.mode_label,format!("Mode: {}",self.app.settings.mode));
        self.changed(self.mode_description,interface::mode_description(&self.app.settings.mode).into());
        let (selected,active)=engine::encoder_labels(&self.app.settings,&self.app.progress,self.app.busy);
        self.changed(self.encoder_selected,selected);
        self.changed(self.encoder_active,active);
        self.changed(self.ai_status,engine::ai_label(&self.app.settings,&self.app.progress,self.app.busy));
        let p=&self.app.progress;
        let file_pct=p.file_fraction.map(|v|v.clamp(0.0,1.0));
        let queue_pct=p.queue_fraction.clamp(0.0,1.0);
        let mut status=if p.phase.is_empty() {"Idle — add videos to begin.".to_owned()} else {format!("{}  |  {}",p.phase.to_uppercase(),p.message)};
        if !p.file.is_empty() && self.app.busy { status.push_str(&format!("  |  {}",p.file)); }
        if cancelling { status="Cancelling safely — please wait...".to_owned(); }
        if let Some(s)=&self.app.summary {
            if !self.app.busy {status=if s.cancelled {format!("Cancelled. {} saved, {} failed.",s.saved,s.failed)} else if let Some(e)=&s.fatal {format!("Error: {e}")} else {format!("Finished. {} saved, {} failed.",s.saved,s.failed)};}
        }
        let mut file_label=format!("Video {}/{}  —  {}",p.current,p.total,file_pct.map(|f|format!("{:.1}%",f*100.0)).unwrap_or_else(||"--.-%".into()));
        let mut total_label=format!("Queue: {:.1}%  |  {} saved / {} failed",queue_pct*100.0,p.saved,p.failed);
        let mut timing=format!("Elapsed: {}    ETA: {}    Processing: {} fps    Frames: {}",fmt_time(p.elapsed),
            p.eta.map(fmt_time).unwrap_or_else(||"--:--:--".into()),p.processing_fps.map(|x|format!("{x:.2}")).unwrap_or_else(||"--".into()),
            p.estimated_frames.map(|x|format!("{}/~{}",p.frames,x)).unwrap_or_else(||p.frames.to_string()));
        let mut bars=[(file_pct.unwrap_or(0.0)*1000.0).round() as i32,(queue_pct*1000.0).round() as i32];
        if tool_installing {
            status=if tool_cancelling{"Cancelling tool installation safely...".into()}else{self.tool_progress.message.clone()};
            let pct=|v:Option<f64>|v.map(|v|format!("{:.1}%",v*100.0)).unwrap_or_else(||"--.-%".into());
            file_label=format!("Tool download: {}",pct(self.tool_progress.fraction));
            total_label=format!("Install progress: {}",pct(self.tool_progress.overall));
            timing="Verifying archives before replacing tools. Previous versions are backed up.".into();
            bars=[(self.tool_progress.fraction.unwrap_or(0.0)*1000.0).round() as i32,(self.tool_progress.overall.unwrap_or(0.0)*1000.0).round() as i32];
        }
        if let Some(task)=&self.aux{
            status=if task.cancel.load(Ordering::Relaxed){"Cancelling local operation...".into()}else{format!("{} — running locally",task.label)};
            timing="No downloads, network access or changes to original videos.".into();
        }
        if self.app.busy&&self.app.pause.load(Ordering::Relaxed)&&!self.app.progress.paused{status=format!("Pause requested | {status}");}
        if let Some(seconds)=self.app.shutdown.remaining(Instant::now()){
            status=format!("All queued videos saved. Windows shutdown in {seconds} seconds.");
            timing="Click Keep PC on or close ReelScale to cancel shutdown. No forced close of other applications.".into();
        }
        self.changed(self.status,status);self.changed(self.file_label,file_label);self.changed(self.total_label,total_label);
        self.changed(self.timing,timing);
        let note=if self.app.shutdown.armed(){"Shutdown after successful queue is armed. Uncheck to disarm without cancelling work.".into()}else{self.app.note.clone()};
        self.changed(self.note,note);
        for (i,h) in [self.file_bar,self.total_bar].iter().enumerate(){
            if self.last_bars[i]!=bars[i] {msg(*h,PBM_SETPOS,bars[i] as usize,0);self.last_bars[i]=bars[i];}
        }
        let log=self.app.logs.join("\r\n");
        if log!=self.last_log {
            msg(self.log,WM_SETREDRAW,0,0);set_text(self.log,&log);
            msg(self.log,EM_SETSEL,usize::MAX,-1);msg(self.log,EM_SCROLLCARET,0,0);
            msg(self.log,WM_SETREDRAW,1,0);InvalidateRect(self.log,null(),1);
            self.last_log=log;
        }
    }
    unsafe fn about(&self) {
        let title=wide("About ReelScale");
        let content=wide(&format!(
            "ReelScale {}\nPortable AI video restoration and upscaling\nNative Rust | Windows 10/11 x64 | MIT license for original code\n\nClassic retro and Platinum-inspired themes with original ReelScale branding.\nIndependent software; not affiliated with or endorsed by Microsoft.\n\nTool management checks and installs FFmpeg/FFprobe and Real-ESRGAN only. Tool downloads require a confirmation. ReelScale itself is updated manually. Additional AI models and runtimes require explicit approval. No analytics, background services or forced shutdown.\n\nFFmpeg, Real-ESRGAN, RIFE, BSRGAN, RealBasicVSR and other components retain their respective licenses. See Help > Third-party notices for details.",VERSION));
        let info=MSGBOXPARAMSW{
            cbSize:size_of::<MSGBOXPARAMSW>() as u32, hwndOwner:self.h,hInstance:self.inst,
            lpszText:content.as_ptr(),lpszCaption:title.as_ptr(),dwStyle:MB_OK|MB_USERICON,
            lpszIcon:ICON_ID as *const u16,dwContextHelpId:0,lpfnMsgBoxCallback:None,dwLanguageId:0,
        };
        if MessageBoxIndirectW(&info)==0{MessageBoxW(self.h,content.as_ptr(),title.as_ptr(),MB_OK|MB_ICONINFORMATION);}
    }
    unsafe fn notices(&self) {
        let path=self.app.root.join("THIRD-PARTY-NOTICES.txt");
        if !path.is_file(){
            alert(self.h,"Third-party notices are included in the current portable or source package. Extract THIRD-PARTY-NOTICES.txt and the licenses folder beside ReelScale-gui.exe.");
            return;
        }
        let name:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
        let result=ShellExecuteW(self.h,wide("open").as_ptr(),name.as_ptr(),null(),null(),SW_SHOWNORMAL);
        if result as usize<=32 {alert(self.h,"Unable to open the notices file. Open THIRD-PARTY-NOTICES.txt from the ReelScale folder.");}
    }
    unsafe fn preferences(&mut self){
        self.pull_settings();
        let mut copy=self.app.settings.clone();
        let result=DialogBoxParamW(self.inst,PREFS_DIALOG as *const u16,self.h,Some(preferences_proc),(&mut copy as *mut Settings) as isize);
        if result==IDOK as isize{
            self.app.settings=copy;
            if let Err(e)=save_settings(&self.app.root,&self.app.settings){alert(self.h,&e.to_string());}
            self.app.note="Resource preferences saved locally.".into();
        }
    }
    unsafe fn privacy(&self){
        alert(self.h,"ReelScale is portable and does not send analytics, create startup entries, install services, change PATH or require administrator access. Settings and processing logs are saved in Data next to the program; logs include local video paths.

Processing uses local tools. Only explicitly approved downloads, manual checks, or enabled weekly checks contact upstream servers. Those providers receive ordinary network connection information. Weekly metadata checks never install updates.

Shutdown is optional, off by default, one queue only, and never forced. There are no completion sounds or system notifications. Windows and third-party tools may have their own OS-level caches or logs.");
    }
    unsafe fn tool_info(&self){
        let t=Tools::discover(&self.app.root);
        let (ff,ai)=toolmgr::present(&self.app.root);
        let report=&self.tool_prefs.report;
        alert(self.h,&format!("External tools only

FFmpeg: {} ({})
FFprobe: {}
Real-ESRGAN: {} ({})

{}

Tool downloads require approval. Backups are stored alongside replaced tool folders. ReelScale itself is updated manually.",t.ffmpeg.display(),if ff{report.ff_installed.as_str()}else{"Missing"},t.ffprobe.display(),t.ai.display(),if ai{report.ai_installed.as_str()}else{"Missing"},report.update_notice()));
    }
    fn save_appearance(&mut self){
        self.app.note=match self.app.ui.save(&self.app.root){
            Ok(())=>format!("{}  |  {}",interface::STYLE_NAMES[self.app.ui.style.index()],interface::PALETTE_NAMES[self.app.ui.palette.index()]),
            Err(e)=>format!("Appearance changed but could not save preference: {e}"),
        };
    }
    unsafe fn command(&mut self,id:u16,notify:u16){
        if id==DEVELOPER_TOGGLE{
            self.developer_visible=!self.developer_visible;
            let button=self.menu_buttons[DEVELOPER_MENU];
            if !self.developer_visible&&GetFocus()==button{SetFocus(self.menu_buttons[0]);}
            ShowWindow(button,if self.developer_visible{SW_SHOWNA}else{SW_HIDE});
            InvalidateRect(self.h,null(),1);
            return
        }
        if [DEVELOPER_LOCAL,DEVELOPER_MEDIA,DEVELOPER_COMPAT].contains(&id)&&!self.developer_visible{return}
        // Menu commands and the Quit button work even while a job is active.
        if id==QUIT {self.close();return}
        if self.app.shutdown.pending(){
            if id==CANCEL{self.app.cancel_shutdown();self.refresh();}
            return
        }
        if (TAB_FIRST..TAB_FIRST+3).contains(&id){
            self.switch_tab((id-TAB_FIRST) as usize);self.refresh();return
        }
        if id==SHUTDOWN&&self.app.busy{
            if self.app.shutdown.armed()&&msg(self.shutdown_checkbox,BM_GETCHECK,0,0)!=BST_CHECKED as isize{self.app.cancel_shutdown();self.refresh();}
            return
        }
        if id==ABOUT {self.about();return}
        if id==NOTICES {self.notices();return}
        if self.close_pending {return}
        if id==PAUSE&&self.app.busy{self.app.toggle_pause();self.refresh();return}
        if id==CANCEL&&self.aux.is_some(){self.aux.as_ref().unwrap().cancel.store(true,Ordering::Relaxed);self.refresh();return}
        if id==CANCEL && self.app.busy {
            self.app.shutdown.cancel();self.app.cancel.store(true,Ordering::Relaxed);self.refresh();return;
        }
        if id==CANCEL {
            if let Some(t)=&self.tool_task{t.cancel.store(true,Ordering::Relaxed);self.refresh();}
            return
        }
        if id==OPEN {
            if let Err(e)=open_dir(&self.app.settings.output){alert(self.h,&e.to_string());}
            return
        }
        if self.app.busy||self.tool_installing()||self.aux.is_some(){return}
        match id {
            SOURCE_INFO if self.tool_task.is_none()=>{
                if let Some(path)=self.app.files.get(self.app.qsel).cloned(){let t=Tools::discover(&self.app.root);self.start_aux("Source information",move|cancel|engine::inspect_source(&t,&path,cancel));}
            },
            DEVELOPER_LOCAL if self.tool_task.is_none()=>{
                let root=self.app.root.clone();let s=self.app.settings.clone();
                let theme=format!("Theme: {} | {}",interface::STYLE_NAMES[self.app.ui.style.index()],interface::PALETTE_NAMES[self.app.ui.palette.index()]);
                self.start_aux("Developer diagnostics",move|cancel|crate::developer::local(&root,&s,cancel).map(|report|format!("GUI initialized | {theme}\n{report}\nVisual rendering: manual confirmation required.")));
            },
            DEVELOPER_MEDIA if self.tool_task.is_none()=>{
                let t=Tools::discover(&self.app.root);self.start_aux("Synthetic video test",move|cancel|engine::developer_media_test(&t,cancel));
            },
            COMPAT|DEVELOPER_COMPAT if self.tool_task.is_none()=>{
                self.pull_settings();let t=Tools::discover(&self.app.root);let s=self.app.settings.clone();self.start_aux("Compatibility test",move|cancel|engine::compatibility(&t,&s,cancel));
            },
            COMPARE if self.tool_task.is_none()=>{
                if let Some(sample)=self.app.last_test.clone(){let t=Tools::discover(&self.app.root);self.start_aux("Before / after comparison",move|cancel|engine::compare_sample(&t,&sample,cancel).map(|p|format!("Comparison saved: {}\nLeft: original | Right: enhanced. Silent display proxy. Open the Output folder to view.",p.display())));}
            },
            id if (PRESET_FIRST..PRESET_FIRST+interface::PRESET_NAMES.len() as u16).contains(&id)&&self.tool_task.is_none()=>{
                let index=(id-PRESET_FIRST) as usize;self.pull_settings();if interface::apply_preset(&mut self.app.settings,index){self.sync_settings();self.app.note=format!("Preset: {} — settings are editable.",interface::PRESET_NAMES[index]);}
            },
            PREFS if self.tool_task.is_none()=>self.preferences(),
            TOOL_INFO if self.tool_task.is_none()=>self.tool_info(),
            PRIVACY if self.tool_task.is_none()=>self.privacy(),
            SHUTDOWN=>{self.app.shutdown_selected=msg(self.shutdown_checkbox,BM_GETCHECK,0,0)==BST_CHECKED as isize;
                self.app.note=if self.app.shutdown_selected{"Shutdown armed for the next full queue only (60-second countdown).".into()}else{"Shutdown selection cleared.".into()};},
            TOOLS_CHECK=>self.start_tools(ToolAction::Check),
            TOOLS_UPDATE=>{
                if self.tool_task.is_none(){
                    let answer=MessageBoxW(self.h,wide("Install missing FFmpeg/FFprobe and Real-ESRGAN tools, or install verified tool updates?\n\nThis affects external tools only, not ReelScale itself. Existing tool folders will be backed up.").as_ptr(),wide("ReelScale tools").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2);
                    if answer==IDYES{self.start_tools(ToolAction::Update);}
                }
            },
            TOOLS_PROMPT|TOOLS_REMIND=>{
                self.tool_prefs.prompt_missing_tools=msg(self.tools_prompt,BM_GETCHECK,0,0)==BST_CHECKED as isize;
                self.tool_prefs.reminders=msg(self.tools_remind,BM_GETCHECK,0,0)==BST_CHECKED as isize;
                if let Err(e)=self.tool_prefs.save(&self.app.root){alert(self.h,&e);}
                // This checkbox controls a future prompt, not an installation.
                // Weekly checks are metadata-only and wait until core tools exist.
                if id==TOOLS_REMIND&&toolmgr::all_core_tools_present(&self.app.root)&&self.tool_prefs.due(){self.start_tools(ToolAction::Check);}
            },
            QUEUE if notify==LBN_SELCHANGE as u16 => {
                let i=msg(self.queue,LB_GETCURSEL,0,0);if i>=0{self.app.qsel=i as usize;}
            },
            ADD=>{self.app.add(pick_videos());self.refresh_queue();},
            REMOVE=>{
                let i=msg(self.queue,LB_GETCURSEL,0,0);
                if i>=0&&(i as usize)<self.app.files.len(){self.app.files.remove(i as usize);self.app.note="Video removed.".into();self.refresh_queue();}
            },
            CLEAR=>{self.app.files.clear();self.app.note="Queue cleared.".into();self.refresh_queue();},
            BROWSE=>if let Some(p)=pick_folder(&self.app.settings.output){self.app.settings.output=absolute(p);self.sync_settings();self.app.note="Output folder updated.".into();},
            TEST_DURATION if notify==CBN_SELCHANGE as u16=>{
                let idx=msg(self.test_duration,CB_GETCURSEL,0,0);
                if idx>=0{if let Some(&seconds)=interface::TEST_DURATIONS.get(idx as usize){
                    self.app.ui.test_seconds=seconds;
                    if let Err(e)=self.app.ui.save(&self.app.root){self.app.note=format!("Could not save test duration: {e}");}
                }}
            },
            id if (STYLE_FIRST..STYLE_FIRST+Style::ALL.len() as u16).contains(&id)=>{
                self.app.ui.style=Style::ALL[(id-STYLE_FIRST) as usize];
                self.save_appearance();
            },
            id if (PALETTE_FIRST..PALETTE_FIRST+Palette::ALL.len() as u16).contains(&id)=>{
                self.app.ui.palette=Palette::ALL[(id-PALETTE_FIRST) as usize];
                self.save_appearance();
            },
            START|TEST=>{
                self.app.tools=Tools::discover(&self.app.root);
                self.pull_settings(); self.app.note.clear();
                if id==START&&self.app.shutdown_selected&&self.tool_task.is_some(){alert(self.h,"Wait for the current tool check to finish, or cancel it, before starting a shutdown-enabled queue.");return}
                let mut allow_advanced_install=false;
                if crate::advanced::needed(&self.app.settings)&&!crate::advanced::present(&self.app.root,&self.app.settings)&&!self.app.files.is_empty(){
                    let message=wide("This AI option needs optional model/runtime downloads. RIFE is about 432 MB, BSRGAN models 124 MB, and RealBasicVSR weights 149 MB. Python packages may require several GB, especially CUDA. GPU provider/driver components may have separate non-open-source terms; CPU avoids optional proprietary inference providers. Install locally and continue?");
                    if MessageBoxW(self.h,message.as_ptr(),wide("ReelScale advanced AI setup").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)!=IDYES{return}
                    allow_advanced_install=true;
                }
                self.app.start_with_consent(if id==TEST{Some(self.app.ui.test_seconds)}else{None},allow_advanced_install);
                if !self.app.busy && !self.app.note.is_empty(){alert(self.h,&self.app.note);}
            },
            RESET=>{self.app.shutdown_selected=false;self.app.settings=Settings::default();self.app.settings.output=self.app.root.join("Output");self.sync_settings();self.app.note="Default settings restored.".into();},
            DENOISE|SHARPEN=>self.pull_settings(),
            _ if id>=COMBO_FIRST && id<COMBO_FIRST+10 && notify==CBN_SELCHANGE as u16 =>self.pull_settings(),
            _=>{}
        }
        self.refresh();
    }
    unsafe fn close(&mut self){
        if self.close_pending{return}
        self.app.cancel_shutdown();
        if self.app.busy||self.tool_task.is_some()||self.aux.is_some() {
            let yes=MessageBoxW(self.h,wide("Cancel the current operation and quit ReelScale?").as_ptr(),wide("ReelScale").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2);
            if yes==IDYES{self.close_pending=true;self.app.shutdown.cancel();self.app.cancel.store(true,Ordering::Relaxed);if let Some(t)=&self.tool_task{t.cancel.store(true,Ordering::Relaxed);}if let Some(t)=&self.aux{t.cancel.store(true,Ordering::Relaxed);}self.refresh();}
        }else{self.pull_settings();save_window_position(self.h,&self.app.root);DestroyWindow(self.h);}
    }
}
impl Drop for Gui{
    fn drop(&mut self){unsafe{
        for obj in [self.font,self.title_font,self.bold_font] {if !obj.is_null(){DeleteObject(obj);}}
    }}
}
// All palette brushes are owned by the window for its entire lifetime.
 // Switching one active index cannot invalidate a brush during re-entrant paint
 // or leave a stale menu brush. No application-wide OS theme changes.
struct MenuEntry{text:String}
struct MenuResources {root:HMENU,entries:Vec<MenuEntry>}
impl Drop for MenuResources{fn drop(&mut self){unsafe{if !self.root.is_null(){DestroyMenu(self.root);}}}}
impl MenuResources{
    unsafe fn new(root:HMENU)->Option<Self>{
        if root.is_null(){return None}
        let mut result=Self{root,entries:Vec::new()};
        let n=GetMenuItemCount(root);
        if n!=MENU_NAMES.len() as i32{return None}
        for i in 0..n{
            let sub=GetSubMenu(root,i);
            if !result.prepare(sub){return None}
        }
        Some(result)
    }
    unsafe fn prepare(&mut self,menu:HMENU)->bool{
        let n=GetMenuItemCount(menu);
        if n<0{return false}
        for i in 0..n as u32{
            let mut buf=[0u16;256];
            let mut item:MENUITEMINFOW=zeroed();
            item.cbSize=size_of::<MENUITEMINFOW>() as u32;
            item.fMask=MIIM_FTYPE|MIIM_STRING|MIIM_SUBMENU;
            item.dwTypeData=buf.as_mut_ptr();item.cch=buf.len() as u32;
            if GetMenuItemInfoW(menu,i,1,&mut item)==0{return false}
            if !item.hSubMenu.is_null()&&!self.prepare(item.hSubMenu){return false}
            if item.fType&MFT_SEPARATOR!=0{continue}
            let text=String::from_utf16_lossy(&buf[..(item.cch as usize).min(buf.len())]);
            if text.is_empty(){return false}
            self.entries.push(MenuEntry{text});
            item.fMask=MIIM_FTYPE|MIIM_DATA;
            item.fType|=MFT_OWNERDRAW;
            item.dwItemData=self.entries.len();
            if SetMenuItemInfoW(menu,i,1,&item)==0{return false}
        }
        true
    }
    fn entry(&self,data:usize)->Option<&MenuEntry>{data.checked_sub(1).and_then(|i|self.entries.get(i))}
    unsafe fn recolor(&self,theme:&Theme){
        let mut mi:MENUINFO=zeroed();mi.cbSize=size_of::<MENUINFO>() as u32;
        mi.fMask=MIM_BACKGROUND|MIM_STYLE|MIM_APPLYTOSUBMENUS;
        mi.hbrBack=theme.panel;mi.dwStyle=MNS_NOCHECK;
        SetMenuInfo(self.root,&mi);
    }
    unsafe fn mnemonic(&self,menu:HMENU,key:char)->LRESULT{
        let n=GetMenuItemCount(menu);
        let mut found=None;
        for i in 0..n.max(0) as u32{
            let mut item:MENUITEMINFOW=zeroed();item.cbSize=size_of::<MENUITEMINFOW>() as u32;
            item.fMask=MIIM_DATA|MIIM_STATE|MIIM_SUBMENU;
            if GetMenuItemInfoW(menu,i,1,&mut item)==0||item.fState&(MFS_GRAYED|MFS_DISABLED)!=0{continue}
            if self.entry(item.dwItemData).is_some_and(|entry|interface::menu_mnemonic(&entry.text)==Some(key.to_ascii_lowercase())){
                if found.is_some(){return ((MNC_SELECT<<16)|i) as LRESULT}
                found=Some(i);
            }
        }
        found.map(|i|((MNC_EXECUTE<<16)|i) as LRESULT).unwrap_or(0)
    }
}
struct WindowState {themes:Vec<Theme>,active:Cell<usize>,gui:RefCell<Gui>,menus:MenuResources,open_menu:Cell<Option<usize>>}
impl WindowState{
    fn theme(&self)->&Theme{&self.themes[self.active.get()]}
    unsafe fn apply_appearance(&self,g:&Gui){
        self.active.set(g.app.ui.theme_index());
        let theme=self.theme();
        self.menus.recolor(theme);
        let view=GetSubMenu(g.menu,2);
        let style=GetSubMenu(view,0);let palette=GetSubMenu(view,1);
        // Retain the owner-draw type and change only the check state.
        for (menu,first,count,selected) in [(style,STYLE_FIRST,Style::ALL.len(),g.app.ui.style.index()),(palette,PALETTE_FIRST,Palette::ALL.len(),g.app.ui.palette.index())]{
            for i in 0..count{CheckMenuItem(menu,first as u32+i as u32,MF_BYCOMMAND|if i==selected{MF_CHECKED}else{MF_UNCHECKED});}
        }
        for bar in [g.file_bar,g.total_bar]{
            msg(bar,PBM_SETBARCOLOR,0,theme.c.accent as isize);
            msg(bar,PBM_SETBKCOLOR,0,theme.c.field as isize);
        }

        // Redraw once, only after an explicit theme change. Progress ticks
        // retain their existing change-only drawing path.
        RedrawWindow(g.h,null(),null_mut(),RDW_INVALIDATE|RDW_ERASE|RDW_ALLCHILDREN);
    }
    unsafe fn show_menu(&self,h:HWND,index:usize){
        if self.open_menu.get().is_some()||index>=MENU_NAMES.len(){return}
        // Release the Gui borrow before TrackPopupMenu starts a nested Windows
        // message loop; progress, cancellation and owner-draw can keep working.
        let (button,menu)={
            let Ok(g)=self.gui.try_borrow() else{return};
            if g.close_pending||(index==DEVELOPER_MENU&&!g.developer_visible){return}
            (g.menu_buttons[index],GetSubMenu(g.menu,index as i32))
        };
        if button.is_null()||menu.is_null(){return}
        let mut anchor:RECT=zeroed();
        if GetWindowRect(button,&mut anchor)==0{return}
        self.open_menu.set(Some(index));
        InvalidateRect(button,null(),0);UpdateWindow(button);
        let cmd=TrackPopupMenu(menu,TPM_LEFTALIGN|TPM_TOPALIGN|TPM_RETURNCMD|TPM_RIGHTBUTTON,anchor.left,anchor.bottom,0,h,null());
        self.open_menu.set(None);
        if IsWindow(h)!=0{
            InvalidateRect(button,null(),0);
            if cmd>0{msg(h,WM_COMMAND,cmd as usize,0);}
        }
    }
}
struct Theme {
    panel:HBRUSH, accent:HBRUSH, field:HBRUSH, highlight:HBRUSH,
    shadow:HBRUSH, edge:HBRUSH, button:HBRUSH,
    c:Colors, style:Style, font:HFONT,bold_font:HFONT, scale:f64,
}
impl Theme {
    unsafe fn new(font:HFONT,bold_font:HFONT,scale:f64,style:Style,palette:Palette)->Self {
        let rgb=interface::colors(style,palette);
        let c=Colors{panel:colorref(rgb.panel),field:colorref(rgb.field),accent:colorref(rgb.accent),
            text:colorref(rgb.text),disabled:colorref(rgb.disabled),shadow:colorref(rgb.shadow),
            edge:colorref(rgb.edge),highlight:colorref(rgb.highlight),button:colorref(rgb.button)};
        Self{panel:CreateSolidBrush(c.panel),accent:CreateSolidBrush(c.accent),
            field:CreateSolidBrush(c.field),highlight:CreateSolidBrush(c.highlight),
            shadow:CreateSolidBrush(c.shadow),edge:CreateSolidBrush(c.edge),button:CreateSolidBrush(c.button),c,style,font,bold_font,scale}
    }
    fn px(&self,n:i32)->i32{(n as f64*self.scale).round() as i32}
    unsafe fn control_color(&self,message:u32,dc:HDC,ctl:HWND)->LRESULT {
        let id=GetDlgCtrlID(ctl) as u16;
        let enabled=IsWindowEnabled(ctl)!=0;
        let (bg,fg,brush)=if id==HEADER_ID {(self.c.accent,WHITE_RGB,self.accent)}
            else if id==LOG_ID||id==OUTPUT_ID||message==WM_CTLCOLOREDIT||message==WM_CTLCOLORLISTBOX {
                (self.c.field,if enabled{self.c.text}else{self.c.disabled},self.field)
            }else{(self.c.panel,if enabled{self.c.text}else{self.c.disabled},self.panel)};
        SetBkMode(dc,OPAQUE as i32);SetBkColor(dc,bg);SetTextColor(dc,fg);
        brush as isize
    }
    unsafe fn paint_groups(&self,h:HWND) {
        let mut ps:PAINTSTRUCT=zeroed();let dc=BeginPaint(h,&mut ps);
        if dc.is_null(){return}
        FillRect(dc,&ps.rcPaint,self.panel);
        let menu_edge=RECT{left:0,top:self.px(MENU_HEIGHT-2),right:self.px(W),bottom:self.px(MENU_HEIGHT-2)+1};
        FillRect(dc,&menu_edge,self.shadow);
        FillRect(dc,&RECT{top:menu_edge.top+1,bottom:menu_edge.bottom+1,..menu_edge},self.highlight);
        // One inset work area, the tab panel and subtle separators.
        // No fake desktop, browser, or redundant decoration is needed.
        for (left,top,right,bottom) in [(12,44,868,808),(24,214,856,352)]{
            let r=RECT{left:self.px(left),top:self.px(top+MENU_HEIGHT),right:self.px(right),bottom:self.px(bottom+MENU_HEIGHT+if bottom==808{AI_ROW}else{0})};
            FrameRect(dc,&r,self.edge);
            let inner=RECT{left:r.left+1,top:r.top+1,right:r.right-1,bottom:r.bottom-1};
            FrameRect(dc,&inner,self.highlight);
        }
        for y in [420,500,602,782]{
            let line=RECT{left:self.px(24),top:self.px(y+MENU_HEIGHT+AI_ROW),right:self.px(856),bottom:self.px(y+MENU_HEIGHT+AI_ROW)+1};
            FillRect(dc,&line,self.shadow);
            FillRect(dc,&RECT{top:line.top+1,bottom:line.bottom+1,..line},self.highlight);
        }
        EndPaint(h,&ps);
    }
    unsafe fn draw_header(&self,item:&DRAWITEMSTRUCT){
        let dc=item.hDC;let mut r=item.rcItem;
        let mut text=[0u16;256];let n=GetWindowTextW(item.hwndItem,text.as_mut_ptr(),text.len() as i32);
        let font=msg(item.hwndItem,WM_GETFONT,0,0) as HFONT;
        let old=SelectObject(dc,if font.is_null(){self.bold_font}else{font});
        SetBkMode(dc,TRANSPARENT as i32);
        if self.style==Style::Classic{
            FillRect(dc,&r,self.accent);
            SetTextColor(dc,WHITE_RGB);
            r.left+=self.px(10);
            DrawTextW(dc,text.as_ptr(),n,&mut r,DT_LEFT|DT_SINGLELINE|DT_VCENTER|DT_NOPREFIX);
        }else{
            FillRect(dc,&r,self.panel);
            FrameRect(dc,&r,self.shadow);
            let mut size:SIZE=zeroed();
            GetTextExtentPoint32W(dc,text.as_ptr(),n,&mut size);
            let mid=(r.left+r.right)/2;
            let gap=size.cx/2+self.px(14);
            // Three original silver accent bands at each side of the title,
            // inspired by the matching ReelFetch workspace.
            SetTextColor(dc,self.c.text);
            for (left,right) in [(r.left+self.px(12),mid-gap),(mid+gap,r.right-self.px(12))]{
                if right>left{
                    let cy=(r.top+r.bottom)/2;
                    for i in [-5,0,5]{
                        let top=cy+self.px(i);
                        FillRect(dc,&RECT{left,top,right,bottom:top+1},self.shadow);
                        FillRect(dc,&RECT{left,top:top+1,right,bottom:top+2},self.highlight);
                    }
                }
            }
            DrawTextW(dc,text.as_ptr(),n,&mut r,DT_CENTER|DT_SINGLELINE|DT_VCENTER|DT_NOPREFIX);
        }
        SelectObject(dc,old);
    }
    unsafe fn draw_progress(&self,h:HWND,dc:HDC){
        let mut r:RECT=zeroed();GetClientRect(h,&mut r);
        FillRect(dc,&r,self.field);
        let value=msg(h,PBM_GETPOS,0,0).clamp(0,1000) as i32;
        let filled=RECT{right:r.left+(r.right-r.left)*value/1000,..r};
        if filled.right<=filled.left{return}
        FillRect(dc,&filled,self.accent);
        if self.style==Style::Platinum{
            let blend=|a:u32,b:u32|{
                let ch=|shift:u32|((((a>>shift)&255)*68+((b>>shift)&255)*32)/100)<<shift;
                ch(0)|ch(8)|ch(16)
            };
            let saved=SaveDC(dc);
            if saved!=0{
                IntersectClipRect(dc,filled.left,filled.top,filled.right,filled.bottom);
                let pen=CreatePen(PS_SOLID,self.px(3).max(1),blend(self.c.accent,self.c.highlight));
                let old=SelectObject(dc,pen);let height=filled.bottom-filled.top;
                let step=self.px(9).max(4);let mut x=filled.left-height;
                while x<filled.right{
                    MoveToEx(dc,x,filled.bottom,null_mut());LineTo(dc,x+height,filled.top);x+=step;
                }
                SelectObject(dc,old);DeleteObject(pen);RestoreDC(dc,saved);
            }
        }
    }
    unsafe fn bevel(&self,dc:HDC,r:&RECT,sunken:bool) {
        let (tl,br)=if sunken {(self.shadow,self.highlight)} else {(self.highlight,self.edge)};
        let RECT{left,top,right,bottom}=*r;
        FillRect(dc,&RECT{left,top,right,bottom:top+1},tl);
        FillRect(dc,&RECT{left,top,right:left+1,bottom},tl);
        FillRect(dc,&RECT{left,top:bottom-1,right,bottom},br);
        FillRect(dc,&RECT{left:right-1,top,right,bottom},br);
        if right-left>3&&bottom-top>3{
            let tl2=if sunken{self.edge}else{self.button};
            let br2=if sunken{self.panel}else{self.shadow};
            FillRect(dc,&RECT{left:left+1,top:top+1,right:right-1,bottom:top+2},tl2);
            FillRect(dc,&RECT{left:left+1,top:top+1,right:left+2,bottom:bottom-1},tl2);
            FillRect(dc,&RECT{left:left+1,top:bottom-2,right:right-1,bottom:bottom-1},br2);
            FillRect(dc,&RECT{left:right-2,top:top+1,right:right-1,bottom:bottom-1},br2);
        }
    }
    unsafe fn soft_face(&self,dc:HDC,r:&RECT,sunken:bool,enabled:bool,field:bool){
        // A custom rounded silver face with contrasting edge and inset
        // highlight. Classic style retains square raised bevels.
        let pen=CreatePen(PS_SOLID,1,if enabled{self.c.edge}else{self.c.shadow});
        let oldpen=SelectObject(dc,pen);
        let oldbrush=SelectObject(dc,if field&&enabled{self.field}else if sunken||!enabled{self.panel}else{self.button});
        let d=self.px(if field{4}else{8}).max(3);
        RoundRect(dc,r.left,r.top,r.right,r.bottom,d,d);
        SelectObject(dc,oldbrush);SelectObject(dc,oldpen);DeleteObject(pen);
        let inset=(d/2+1).min((r.right-r.left)/3);
        if inset>=1&&r.bottom-r.top>=7{
            let top=RECT{left:r.left+inset,top:r.top+2,right:r.right-inset,bottom:r.top+3};
            let bottom=RECT{left:r.left+inset,top:r.bottom-3,right:r.right-inset,bottom:r.bottom-2};
            FillRect(dc,&top,if sunken{self.shadow}else{self.highlight});
            FillRect(dc,&bottom,if sunken{self.highlight}else{self.shadow});
        }
    }
    unsafe fn draw_menu_button(&self,h:HWND,dc:HDC,active:bool){
        let mut r:RECT=zeroed();GetClientRect(h,&mut r);
        let pressed=active||msg(h,BM_GETSTATE,0,0) as u32&BST_PUSHED!=0;
        FillRect(dc,&r,if pressed{self.accent}else{self.panel});
        let old=SelectObject(dc,self.font);SetBkMode(dc,TRANSPARENT as i32);
        SetTextColor(dc,if pressed{WHITE_RGB}else{self.c.text});
        let mut text=[0u16;32];let n=GetWindowTextW(h,text.as_mut_ptr(),text.len() as i32);
        DrawTextW(dc,text.as_ptr(),n,&mut r,DT_CENTER|DT_SINGLELINE|DT_VCENTER);
        if !pressed&&GetFocus()==h{DrawFocusRect(dc,&RECT{left:r.left+2,top:r.top+2,right:r.right-2,bottom:r.bottom-2});}
        SelectObject(dc,old);
    }
    unsafe fn menu_measure(&self,h:HWND,item:&mut MEASUREITEMSTRUCT,entry:&MenuEntry){
        let dc=GetDC(h);
        let mut width=0;
        if !dc.is_null(){
            let font=SelectObject(dc,self.font);
            for part in entry.text.split('\t'){
                let w=wide(part);let mut r:RECT=zeroed();
                DrawTextW(dc,w.as_ptr(),w.len() as i32-1,&mut r,DT_SINGLELINE|DT_CALCRECT);
                width+=r.right-r.left;
            }
            SelectObject(dc,font);ReleaseDC(h,dc);
        }else{width=self.px(entry.text.chars().count() as i32*8);}
        // Our item owns its check lane and text padding; reserve extra room
        // for accelerators and the shell's native submenu arrow.
        item.itemWidth=(width+self.px(if entry.text.contains('\t'){76}else{50})).max(self.px(165)) as u32;
        item.itemHeight=self.px(24).max(12) as u32;
    }
    unsafe fn draw_menu_entry(&self,item:&DRAWITEMSTRUCT,entry:&MenuEntry){
        let dc=item.hDC;let r=item.rcItem;
        let saved=SaveDC(dc);
        if saved==0{return}
        let disabled=item.itemState&(ODS_DISABLED|ODS_GRAYED)!=0;
        let selected=item.itemState&ODS_SELECTED!=0&&!disabled;
        let fg=if disabled{self.c.disabled}else if selected{WHITE_RGB}else{self.c.text};
        FillRect(dc,&r,if selected{self.accent}else{self.panel});
        SelectObject(dc,self.font);SetBkMode(dc,TRANSPARENT as i32);SetTextColor(dc,fg);
        if item.itemState&ODS_CHECKED!=0{
            let b=self.px(6).max(3);
            let x=r.left+self.px(11);let y=(r.top+r.bottom)/2;
            let brush=CreateSolidBrush(fg);let pen=CreatePen(PS_SOLID,1,fg);
            let prev_b=SelectObject(dc,brush);let prev_p=SelectObject(dc,pen);
            Ellipse(dc,x-b/2,y-b/2,x+(b+1)/2,y+(b+1)/2);
            SelectObject(dc,prev_b);SelectObject(dc,prev_p);DeleteObject(brush);DeleteObject(pen);
        }
        let (name,shortcut)=entry.text.split_once('\t').unwrap_or((&entry.text,""));
        let mut text=RECT{left:r.left+self.px(25),right:r.right-self.px(15),..r};
        let flags=DT_SINGLELINE|DT_VCENTER|if item.itemState&ODS_NOACCEL!=0{DT_HIDEPREFIX}else{0};
        let n=wide(name);DrawTextW(dc,n.as_ptr(),n.len() as i32-1,&mut text,flags|DT_LEFT);
        if !shortcut.is_empty(){let t=wide(shortcut);DrawTextW(dc,t.as_ptr(),t.len() as i32-1,&mut text,flags|DT_RIGHT);}
        RestoreDC(dc,saved);
    }
    unsafe fn draw_button(&self,h:HWND,dc:HDC) {
        let mut r:RECT=zeroed();GetClientRect(h,&mut r);
        FillRect(dc,&r,self.panel);
        let enabled=IsWindowEnabled(h)!=0;
        let pushed=msg(h,BM_GETSTATE,0,0) as u32&BST_PUSHED!=0;
        let check=(GetWindowLongPtrW(h,GWL_STYLE) as i32&BS_TYPEMASK)==BS_AUTOCHECKBOX;
        let id=GetDlgCtrlID(h) as u16;
        let tab=(TAB_FIRST..TAB_FIRST+3).contains(&id);
        let selected_tab=tab&&msg(h,BM_GETCHECK,0,0)==BST_CHECKED as isize;
        let accent=enabled&&(selected_tab||id==START);
        let old=SelectObject(dc,if !check&&(tab||id==START||self.style==Style::Platinum){self.bold_font}else{self.font});
        SetBkMode(dc,TRANSPARENT as i32);
        SetTextColor(dc,if !enabled{self.c.disabled}else if accent{WHITE_RGB}else{self.c.text});
        let mut buf=[0u16;512];let n=GetWindowTextW(h,buf.as_mut_ptr(),buf.len() as i32);
        let mut text=r;
        if check {
            let size=self.px(14).max(8).min(r.bottom-r.top-2);
            let top=(r.top+r.bottom-size)/2;
            let boxr=RECT{left:1,top,right:1+size,bottom:top+size};
            if self.style==Style::Platinum{self.soft_face(dc,&boxr,true,enabled,true);}
            else{FillRect(dc,&boxr,if enabled{self.field}else{self.panel});self.bevel(dc,&boxr,true);}
            if msg(h,BM_GETCHECK,0,0)==BST_CHECKED as isize {
                let b=self.px(3).max(2);
                let pen=CreatePen(PS_SOLID,self.px(2).max(1),if !enabled{self.c.disabled}else if self.style==Style::Platinum{self.c.accent}else{self.c.text});
                let prev=SelectObject(dc,pen);
                MoveToEx(dc,boxr.left+b,boxr.top+size/2,null_mut());
                LineTo(dc,boxr.left+size/2-1,boxr.bottom-b);
                LineTo(dc,boxr.right-b,boxr.top+b);
                SelectObject(dc,prev);DeleteObject(pen);
            }
            text.left=boxr.right+self.px(5);
        } else {
            if accent{
                if self.style==Style::Platinum{
                    let pen=CreatePen(PS_SOLID,1,self.c.edge);
                    let oldpen=SelectObject(dc,pen);let oldbrush=SelectObject(dc,self.accent);
                    let corner=self.px(8).max(3);
                    RoundRect(dc,r.left,r.top,r.right,r.bottom,corner,corner);
                    SelectObject(dc,oldbrush);SelectObject(dc,oldpen);DeleteObject(pen);
                }else{
                    FillRect(dc,&r,self.accent);FrameRect(dc,&r,self.edge);
                }
            }else if self.style==Style::Platinum{self.soft_face(dc,&r,pushed&&enabled,enabled,false);}
            else{if enabled{FillRect(dc,&r,self.button);}self.bevel(dc,&r,pushed&&enabled);}
            if pushed&&enabled {text.left+=1;text.top+=1;text.right+=1;text.bottom+=1;}
            text.left+=2;text.right-=2;
        }
        DrawTextW(dc,buf.as_ptr(),n,&mut text,DT_SINGLELINE|DT_VCENTER|if check{DT_LEFT}else{DT_CENTER});
        if enabled&&GetFocus()==h {
            let mut focus=if check{text}else{RECT{left:r.left+4,top:r.top+4,right:r.right-4,bottom:r.bottom-4}};
            if check{focus.top+=2;focus.bottom-=2;}
            DrawFocusRect(dc,&focus);
        }
        SelectObject(dc,old);
    }
    unsafe fn draw_item(&self,item:&DRAWITEMSTRUCT) {
        let dc=item.hDC;let mut r=item.rcItem;
        let disabled=item.itemState&ODS_DISABLED!=0||IsWindowEnabled(item.hwndItem)==0;
        let selected=!disabled&&item.itemState&ODS_SELECTED!=0;
        let list=item.CtlType==ODT_LISTBOX;
        let (brush,fg)=if disabled{(if list{self.field}else{self.panel},self.c.disabled)}else if selected{(self.accent,WHITE_RGB)}else{(self.field,self.c.text)};
        FillRect(dc,&r,brush);
        if item.itemID!=u32::MAX{
            let len=msg(item.hwndItem,if list{LB_GETTEXTLEN}else{CB_GETLBTEXTLEN},item.itemID as usize,0);
            if (0..=32768).contains(&len){
                let mut buf=vec![0u16;len as usize+1];
                let n=msg(item.hwndItem,if list{LB_GETTEXT}else{CB_GETLBTEXT},item.itemID as usize,buf.as_mut_ptr() as isize);
                if n>=0{
                    let old=SelectObject(dc,self.font);SetBkMode(dc,TRANSPARENT as i32);SetTextColor(dc,fg);
                    r.left+=self.px(3);
                    DrawTextW(dc,buf.as_ptr(),n as i32,&mut r,DT_LEFT|DT_SINGLELINE|DT_VCENTER|DT_NOPREFIX);
                    SelectObject(dc,old);
                }
            }
        }
        if !disabled&&item.itemState&ODS_FOCUS!=0{DrawFocusRect(dc,&item.rcItem);}
    }
}
impl Drop for Theme{fn drop(&mut self){unsafe{for b in [self.panel,self.accent,self.field,self.highlight,self.shadow,self.edge,self.button]{if !b.is_null(){DeleteObject(b);}}}}}
unsafe extern "system" fn progress_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM,id:usize,_:usize)->LRESULT{
    let state=GetWindowLongPtrW(GetParent(h),GWLP_USERDATA) as *const WindowState;
    if !state.is_null(){
        match m{
            WM_ERASEBKGND=>return 1,
            WM_PAINT=>{
                let mut ps:PAINTSTRUCT=zeroed();let dc=BeginPaint(h,&mut ps);
                if !dc.is_null(){(*state).theme().draw_progress(h,dc);EndPaint(h,&ps);}
                return 0
            },
            WM_PRINTCLIENT=>{(*state).theme().draw_progress(h,w as HDC);return 0},
            _=>{}
        }
    }
    if m==WM_NCDESTROY{RemoveWindowSubclass(h,Some(progress_proc),id);}
    let result=DefSubclassProc(h,m,w,l);
    if matches!(m,PBM_SETPOS|PBM_SETBARCOLOR|PBM_SETBKCOLOR|WM_SIZE){InvalidateRect(h,null(),0);}
    result
}
unsafe extern "system" fn button_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM,id:usize,_:usize)->LRESULT{
    let parent=GetParent(h);
    let state=GetWindowLongPtrW(parent,GWLP_USERDATA) as *const WindowState;
    if !state.is_null(){
        let state=&*state;
        let ctl=GetDlgCtrlID(h) as u16;
        let menu_index=ctl.checked_sub(MENU_FIRST).filter(|i|(*i as usize)<MENU_NAMES.len()).map(|i|i as usize);
        let draw=|dc|if let Some(i)=menu_index{state.theme().draw_menu_button(h,dc,state.open_menu.get()==Some(i))}else{state.theme().draw_button(h,dc)};
        match m{
            WM_ERASEBKGND=>return 1,
            WM_PAINT=>{
                let mut ps:PAINTSTRUCT=zeroed();let dc=BeginPaint(h,&mut ps);
                if !dc.is_null(){draw(dc);EndPaint(h,&ps);}
                return 0;
            },
            WM_PRINTCLIENT=>{draw(w as HDC);return 0;},
            WM_KEYDOWN if menu_index.is_some()=>{
                let i=menu_index.unwrap();
                if w==VK_DOWN as usize{msg(parent,WM_COMMAND,ctl as usize,0);return 0}
                if w==VK_LEFT as usize||w==VK_RIGHT as usize{
                    let count=if IsWindowVisible(GetDlgItem(parent,(MENU_FIRST+DEVELOPER_MENU as u16) as i32))!=0{MENU_NAMES.len()}else{DEVELOPER_MENU};
                    let next=(i+if w==VK_LEFT as usize{count-1}else{1})%count;
                    let button=GetDlgItem(parent,(MENU_FIRST+next as u16) as i32);
                    if !button.is_null(){SetFocus(button);}
                    return 0;
                }
            },
            _=>{}
        }
    }
    if m==WM_NCDESTROY {RemoveWindowSubclass(h,Some(button_proc),id);}
    let result=DefSubclassProc(h,m,w,l);
    if matches!(m,WM_ENABLE|BM_SETSTATE|BM_SETCHECK|WM_SETFOCUS|WM_KILLFOCUS|WM_SETTEXT|WM_UPDATEUISTATE|WM_LBUTTONDOWN|WM_LBUTTONUP|WM_KEYDOWN|WM_KEYUP){
        InvalidateRect(h,null(),0);
    }
    result
}
// Native resource dialog with an explicit, default-safe manual choice.
unsafe extern "system" fn missing_tools_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->isize{
    match m{
        WM_INITDIALOG=>{
            SetDlgItemTextW(h,DIALOG_MESSAGE,l as *const u16);
            SetFocus(GetDlgItem(h,IDCANCEL));0
        },
        WM_COMMAND=>match (w&0xffff) as i32{
            DIALOG_DOWNLOAD=>{EndDialog(h,DIALOG_DOWNLOAD as isize);1},
            IDCANCEL=>{EndDialog(h,IDCANCEL as isize);1},
            _=>0
        },
        WM_CLOSE=>{EndDialog(h,IDCANCEL as isize);1},
        _=>0
    }
}
// Preferences dialog edits a temporary Settings copy; Cancel makes no changes.
unsafe extern "system" fn preferences_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->isize{
    let lists=[(140,engine::PRIORITIES),(141,engine::CPU_THREADS),(142,engine::GPU_DEVICES),(143,engine::GPU_JOBS)];
    match m{
        WM_INITDIALOG=>{
            SetWindowLongPtrW(h,GWLP_USERDATA,l);
            let s=&*(l as *const Settings);
            let values=[&s.priority,&s.cpu_threads,&s.gpu_device,&s.gpu_jobs];
            for ((id,items),value) in lists.iter().zip(values){
                let ctl=GetDlgItem(h,*id);
                for item in *items{msg(ctl,CB_ADDSTRING,0,wide(item).as_ptr() as isize);}
                msg(ctl,CB_SETCURSEL,items.iter().position(|v|*v==value.as_str()).unwrap_or(0),0);
            }1
        },
        WM_COMMAND=>match (w&0xffff) as i32{
            IDOK=>{
                let p=GetWindowLongPtrW(h,GWLP_USERDATA) as *mut Settings;
                if !p.is_null(){
                    let s=&mut *p;
                    for ((id,items),dest) in lists.iter().zip([&mut s.priority,&mut s.cpu_threads,&mut s.gpu_device,&mut s.gpu_jobs]){
                        let n=msg(GetDlgItem(h,*id),CB_GETCURSEL,0,0);
                        if n>=0{if let Some(v)=items.get(n as usize){*dest=(*v).to_owned();}}
                    }
                }
                EndDialog(h,IDOK as isize);1
            },
            IDCANCEL=>{EndDialog(h,IDCANCEL as isize);1},
            _=>0
        },
        WM_CLOSE=>{EndDialog(h,IDCANCEL as isize);1},
        _=>0,
    }
}
// Modal dialogs can pump messages; RefCell avoids overlapping mutable borrows.
unsafe extern "system" fn window_proc(h:HWND,message:u32,w:WPARAM,l:LPARAM)->LRESULT{
    if message==WM_NCCREATE{
        let cs=&*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(h,GWLP_USERDATA,cs.lpCreateParams as isize);
        return DefWindowProcW(h,message,w,l);
    }
    if message==WM_DESTROY{
        let ptr=GetWindowLongPtrW(h,GWLP_USERDATA) as *const WindowState;
        if !ptr.is_null(){if let Ok(g)=(*ptr).gui.try_borrow(){save_window_position(h,&g.app.root);}}
        KillTimer(h,1);PostQuitMessage(0);return 0;
    }
    let ptr=GetWindowLongPtrW(h,GWLP_USERDATA) as *const WindowState;
    if ptr.is_null(){return DefWindowProcW(h,message,w,l);}
    let state=&*ptr;
    // Paint notifications can be re-entrant during CreateWindow, SetWindowText
    // and EnableWindow. They must never depend on borrowing the mutable UI.
    match message {
        WM_CTLCOLORSTATIC|WM_CTLCOLOREDIT|WM_CTLCOLORLISTBOX|WM_CTLCOLORBTN|WM_CTLCOLORDLG => {
            return state.theme().control_color(message,w as HDC,l as HWND);
        },
        WM_ERASEBKGND => {
            let mut r:RECT=zeroed();GetClientRect(h,&mut r);
            FillRect(w as HDC,&r,state.theme().panel);return 1;
        },
        WM_PAINT => {state.theme().paint_groups(h);return 0;},
        WM_MEASUREITEM => {
            let item=&mut *(l as *mut MEASUREITEMSTRUCT);
            if item.CtlType==ODT_MENU{if let Some(entry)=state.menus.entry(item.itemData){state.theme().menu_measure(h,item,entry);return 1;}}
            if matches!(item.CtlType,ODT_COMBOBOX|ODT_LISTBOX) {item.itemHeight=state.theme().px(20) as u32;return 1;}
        },
        WM_DRAWITEM => {
            let item=&*(l as *const DRAWITEMSTRUCT);
            if item.CtlType==ODT_MENU{if let Some(entry)=state.menus.entry(item.itemData){state.theme().draw_menu_entry(item,entry);return 1;}}
            if item.CtlType==ODT_STATIC&&item.CtlID==HEADER_ID as u32{state.theme().draw_header(item);return 1;}
            if matches!(item.CtlType,ODT_COMBOBOX|ODT_LISTBOX) {state.theme().draw_item(item);return 1;}
        },
        WM_MENUCHAR if state.open_menu.get().is_some()=>{
            return char::from_u32((w&0xffff) as u32).map(|c|state.menus.mnemonic(l as HMENU,c)).unwrap_or(0);
        },
        WM_COMMAND if (MENU_FIRST..MENU_FIRST+MENU_NAMES.len() as u16).contains(&((w&0xffff) as u16))=>{
            state.show_menu(h,((w&0xffff) as u16-MENU_FIRST) as usize);return 0;
        },
        _=>{}
    }
    let Ok(mut g)=state.gui.try_borrow_mut() else {return DefWindowProcW(h,message,w,l);};
    match message {
        WM_CREATE => {g.h=h;if !g.build(){return -1}state.apply_appearance(&g);g.refresh();0},
        WM_STARTUP_TOOLS => {g.startup_tools();g.refresh();SetTimer(h,1,180,None);0},
        WM_COMMAND => {
            let old=g.app.ui.theme_index();
            g.command((w&0xffff) as u16,((w>>16)&0xffff) as u16);
            if old!=g.app.ui.theme_index()&&!g.h.is_null(){state.apply_appearance(&g);}
            0
        },
        WM_TIMER => {g.app.poll_worker();g.poll_tools();g.poll_aux();if !g.close_pending&&g.tool_task.is_none(){if g.app.shutdown.remaining(Instant::now())==Some(0){save_window_position(h,&g.app.root);}g.app.tick_shutdown();}g.refresh();if g.close_pending&&!g.app.busy&&g.tool_task.is_none()&&g.aux.is_none(){save_window_position(h,&g.app.root);DestroyWindow(h);}0},
        WM_CLOSE => {g.close();0},
        WM_DROPFILES => {
            let drop=w as *mut core::ffi::c_void;
            if !g.app.busy&&!g.tool_installing()&&g.aux.is_none()&&!g.app.shutdown.pending() {
                let count=DragQueryFileW(drop,u32::MAX,null_mut(),0);
                let mut paths=Vec::new();
                for i in 0..count{
                    let len=DragQueryFileW(drop,i,null_mut(),0);
                    let mut buf=vec![0u16;len as usize+1];
                    if DragQueryFileW(drop,i,buf.as_mut_ptr(),len+1)>0{
                        paths.push(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])));
                    }
                }
                g.app.add(paths);g.refresh_queue();g.refresh();
            }
            DragFinish(drop);0
        },
        _=>DefWindowProcW(h,message,w,l)
    }
}
unsafe fn save_window_position(h:HWND,root:&Path){
    let mut placement:WINDOWPLACEMENT=zeroed();placement.length=size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(h,&mut placement)==0{return}
    // GetWindowRect uses screen coordinates; never store minimized coordinates.
    if IsIconic(h)!=0{return}
    let mut r:RECT=zeroed();if GetWindowRect(h,&mut r)==0{return}
    let path=root.join("Data/window-position.json");
    if fs::create_dir_all(path.parent().unwrap()).is_ok(){let _=fs::write(path,serde_json::json!({"x":r.left,"y":r.top}).to_string());}
}
pub fn run(root:PathBuf)->i32{
    unsafe{
        let inst=GetModuleHandleW(null());
        let cc=INITCOMMONCONTROLSEX{dwSize:size_of::<INITCOMMONCONTROLSEX>() as u32,dwICC:ICC_PROGRESS_CLASS};
        InitCommonControlsEx(&cc);
        let mut work:RECT=zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA,0,&mut work as *mut _ as *mut _,0)==0{
            work.right=GetSystemMetrics(SM_CXSCREEN);work.bottom=GetSystemMetrics(SM_CYSCREEN);
        }
        let style=WS_OVERLAPPED|WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX|WS_CLIPCHILDREN;
        // Account for the real caption, borders and menu-bar height so the
        // full client-area controls still fit within the work area.
        let mut frame:RECT=zeroed();
        AdjustWindowRectEx(&mut frame,style,0,0);
        let scale=(f64::from(work.right-work.left-(frame.right-frame.left)-20)/W as f64)
            .min(f64::from(work.bottom-work.top-(frame.bottom-frame.top)-20)/(H+MENU_HEIGHT) as f64).clamp(0.55,1.0);
        let saved_position=fs::read_to_string(root.join("Data/window-position.json")).ok().and_then(|s|serde_json::from_str::<Value>(&s).ok());
        let Some(menus)=MenuResources::new(LoadMenuW(inst,MENU_ID as *const u16)) else{alert(null_mut(),"Unable to load ReelScale menus.");return 1};
        let gui=Gui::new(root,inst,scale,menus.root);
        let mut themes=Vec::new();
        for style in Style::ALL{for palette in Palette::ALL{
            themes.push(Theme::new(gui.font,gui.bold_font,scale,style,palette));
        }}
        let active=Cell::new(gui.app.ui.theme_index());
        let state=Box::new(WindowState{themes,active,gui:RefCell::new(gui),menus,open_menu:Cell::new(None)});
        let class=wide("ReelScaleRetroWindow");
        let wc=WNDCLASSW {style:CS_DBLCLKS,lpfnWndProc:Some(window_proc),cbClsExtra:0,cbWndExtra:0,
            hInstance:inst,hIcon:{
                let h=LoadIconW(inst,ICON_ID as *const u16);
                if h.is_null(){LoadIconW(null_mut(),IDI_APPLICATION)}else{h}
            },hCursor:LoadCursorW(null_mut(),IDC_ARROW),
            hbrBackground:null_mut(),lpszMenuName:null(),lpszClassName:class.as_ptr()};
        if RegisterClassW(&wc)==0{alert(null_mut(),"Unable to register ReelScale window.");return 1;}
        state.menus.recolor(state.theme());
        let mut rect=RECT{left:0,top:0,right:(W as f64*scale).round() as i32,bottom:((H+MENU_HEIGHT) as f64*scale).round() as i32};
        AdjustWindowRectEx(&mut rect,style,0,0);
        let (width,height)=(rect.right-rect.left,rect.bottom-rect.top);
        let center=(work.left+(work.right-work.left-width)/2,work.top+(work.bottom-work.top-height)/2);
        let (x,y)=saved_position.as_ref().and_then(|v|Some((i32::try_from(v["x"].as_i64()?).ok()?,i32::try_from(v["y"].as_i64()?).ok()?)))
            .filter(|&(x,y)|x>=work.left&&y>=work.top&&x.checked_add(width).is_some_and(|r|r<=work.right)&&y.checked_add(height).is_some_and(|b|b<=work.bottom)).unwrap_or(center);
        let hwnd=CreateWindowExW(0,class.as_ptr(),wide(&format!("ReelScale {} — Portable Video Upscaler",VERSION)).as_ptr(),
            style,x,y,width,height,
            null_mut(),null_mut(),inst,(&*state as *const WindowState).cast());
        if hwnd.is_null(){UnregisterClassW(class.as_ptr(),inst);alert(null_mut(),"Unable to create ReelScale window.");return 1;}
        let small=LoadImageW(inst,ICON_ID as *const u16,IMAGE_ICON,GetSystemMetrics(SM_CXSMICON),GetSystemMetrics(SM_CYSMICON),LR_SHARED);
        if !small.is_null(){msg(hwnd,WM_SETICON,ICON_SMALL as usize,small as isize);}
        if !wc.hIcon.is_null(){msg(hwnd,WM_SETICON,ICON_BIG as usize,wc.hIcon as isize);}
        ShowWindow(hwnd,SW_SHOW);UpdateWindow(hwnd);
        // Show the owned modal dialog after the main window is visible and
        // before enabling any background update timer.
        msg(hwnd,WM_STARTUP_TOOLS,0,0);
        let mut m:MSG=zeroed();
        loop{
            let result=GetMessageW(&mut m,null_mut(),0,0);
            if result<=0{break}
            // Session-only developer menu. Match initial keydown, not autorepeat.
            // The main message loop sees child-control input as well.
            if m.message==WM_KEYDOWN&&m.wParam==VK_F12 as usize&&(m.lParam&(1<<30))==0
                &&GetKeyState(VK_CONTROL as i32)<0&&GetKeyState(VK_SHIFT as i32)<0{
                msg(hwnd,WM_COMMAND,DEVELOPER_TOGGLE as usize,0);continue
            }
            // Keep standard menu accelerators although the menu bar is now
            // client-drawn. Native popup tracking handles its own key loop.
            let menu_key=if m.message==WM_SYSCHAR{
                char::from_u32(m.wParam as u32).and_then(|c|MENU_NAMES.iter().position(|name|interface::menu_mnemonic(name)==Some(c.to_ascii_lowercase())))
            }else if matches!(m.message,WM_KEYDOWN|WM_SYSKEYDOWN)&&m.wParam==VK_F10 as usize{Some(0)}
            else if m.message==WM_SYSKEYDOWN && (m.lParam & (1<<29))!=0{
                char::from_u32(m.wParam as u32).and_then(|c|MENU_NAMES.iter().position(|name|interface::menu_mnemonic(name)==Some(c.to_ascii_lowercase())))
            }else{None};
            if let Some(index)=menu_key.filter(|&i|i!=DEVELOPER_MENU||IsWindowVisible(GetDlgItem(hwnd,(MENU_FIRST+DEVELOPER_MENU as u16) as i32))!=0){
                msg(hwnd,WM_COMMAND,(MENU_FIRST+index as u16) as usize,0);
            }else if IsDialogMessageW(hwnd,&m)==0{TranslateMessage(&m);DispatchMessageW(&m);}
        }
        let g=state.gui.borrow();let _=save_settings(&g.app.root,&g.app.settings);
        UnregisterClassW(class.as_ptr(),inst);
        0
    }
}
