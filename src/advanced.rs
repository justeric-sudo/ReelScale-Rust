// Optional advanced engines installed beside the portable application.
// Model and binary assets are verified before extraction. No global Python,
// system registration, PATH changes, or administrator privileges.
use crate::engine::{Settings,Tools};
use std::{path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}},process::Command,fs};
type Result<T>=std::result::Result<T,String>;
#[derive(Clone,Debug,Default)]
pub struct Prepared{
    pub rife:Option<PathBuf>,pub python:Option<PathBuf>,pub packages:Option<PathBuf>,
    pub script:Option<PathBuf>,pub models:Option<PathBuf>,pub cache:Option<PathBuf>,
}
pub fn needed(s:&Settings)->bool {s.fps=="RIFE 2x"||matches!(s.mode.as_str(),"AI BSRGAN"|"AI RealBasicVSR")}
pub fn advanced_model(s:&Settings)->bool {matches!(s.mode.as_str(),"AI BSRGAN"|"AI RealBasicVSR")}
fn check(c:&AtomicBool)->Result<()>{if c.load(Ordering::Relaxed){Err("Cancelled".into())}else{Ok(())}}
pub fn command(prep:&Prepared,s:&Settings,scale:u32)->Result<Command>{
    let py=prep.python.as_ref().ok_or("Advanced Python is missing")?;
    let script=prep.script.as_ref().ok_or("Advanced worker missing")?;
    let model_dir=prep.models.as_ref().ok_or("Advanced models missing")?;
    let mut cmd=Command::new(py);
    #[cfg(windows)]{use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
    // Package target is separate from the managed interpreter, so it remains
    // movable and no globally installed Python packages are required.
    if let Some(packages)=&prep.packages{cmd.env("PYTHONPATH",packages);}
    if s.cpu_threads!="Auto"{cmd.env("OMP_NUM_THREADS",&s.cpu_threads).env("MKL_NUM_THREADS",&s.cpu_threads).env("OPENBLAS_NUM_THREADS",&s.cpu_threads);}
    cmd.env("HF_HUB_DISABLE_TELEMETRY","1").env("DO_NOT_TRACK","1");
    cmd.env("PYTHONNOUSERSITE","1").env("PYTHONUNBUFFERED","1").env("PYTHONDONTWRITEBYTECODE","1");
    let (mode,model)=if s.mode=="AI BSRGAN"{("bsrgan",model_dir.join(format!("model_x{scale}.onnx")))}
        else{("realbasicvsr",model_dir.join("realbasicvsr.pth"))};
    cmd.arg("-u").arg(script).args(["--mode",mode,"--model"]).arg(model)
        .args(["--backend",&s.ai_backend,"--tile",&s.tile,"--cache"]).arg(prep.cache.as_ref().ok_or("Advanced cache missing")?);
    Ok(cmd)
}
pub fn present(root:&Path,s:&Settings)->bool{
    let a=root.join("tools/advanced");
    let rife=std::env::var_os("REELSCALE_RIFE").map(PathBuf::from).unwrap_or_else(||a.join("rife").join(if cfg!(windows){"rife-ncnn-vulkan.exe"}else{"rife-ncnn-vulkan"}));
    let models=std::env::var_os("REELSCALE_ADVANCED_MODELS").map(PathBuf::from).unwrap_or_else(||a.join("models"));
    if s.fps=="RIFE 2x"&&(!rife.is_file()||!rife.parent().is_some_and(|p|p.join("rife-v4.6/flownet.param").is_file()&&p.join("rife-v4.6/flownet.bin").is_file())){return false}
    if advanced_model(s){
        let model=if s.mode=="AI BSRGAN"{models.join("model_x4.onnx").is_file()&&models.join("model_x2.onnx").is_file()}else{models.join("realbasicvsr.pth").is_file()};
        if !model{return false}
        if let Some(p)=std::env::var_os("REELSCALE_ADVANCED_PYTHON"){return PathBuf::from(p).is_file()}
        return a.join("packages").join(profile(s)).join(".reelscale-ready").is_file() && find_python(&a.join("python")).is_some()
    }
    true
}
fn profile(s:&Settings)->&'static str{
    if s.mode=="AI RealBasicVSR" {if s.ai_backend=="CUDA"{"torch-cu128"}else{"torch-cpu"}}
    else if matches!(s.ai_backend.as_str(),"TensorRT"|"CUDA"){"ort-gpu"}
    else if s.ai_backend=="CPU"{"ort-cpu"}else{"ort-dml"}
}
fn find_python(dir:&Path)->Option<PathBuf>{
    let candidates=fs::read_dir(dir).ok()?;
    for x in candidates.flatten(){if x.file_type().ok()?.is_dir(){
        for suffix in ["python.exe","install/python.exe","bin/python3","install/bin/python3"] {
            let f=x.path().join(suffix);if f.is_file(){return Some(f)}
        }
    }}None
}
const WORKER:&[u8]=include_bytes!("../advanced/worker.py");
const BASIC:&[u8]=include_bytes!("../advanced/realbasicvsr.py");
const LICENSE:&[u8]=include_bytes!("../advanced/MMAGIC-LICENSE.txt");
fn scripts(dir:&Path)->Result<PathBuf>{
    fs::create_dir_all(dir).map_err(|e|e.to_string())?;
    for (name,bytes) in [("worker.py",WORKER),("realbasicvsr.py",BASIC),("MMAGIC-LICENSE.txt",LICENSE)]{
        let p=dir.join(name);
        if fs::read(&p).ok().as_deref()!=Some(bytes){fs::write(&p,bytes).map_err(|e|e.to_string())?}
    }Ok(dir.join("worker.py"))
}
#[cfg(windows)]
mod setup{
    use super::*;
    use std::{io::{self,Read,Write,BufRead,BufReader},process::Stdio,time::{Duration,Instant},thread,sync::Mutex};
    use crate::toolmgr;
    const UV_URL:&str="https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip";
    const UV_SHA:&str="4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f";
    const RIFE_URL:&str="https://github.com/nihui/rife-ncnn-vulkan/releases/download/20221029/rife-ncnn-vulkan-20221029-windows.zip";
    const RIFE_SHA:&str="d8e4d772d26cd8006ef0ad0bc82eb191b53c68677d1ae2f42506d74cbbbea606";
    const BSR_URL:&str="https://github.com/darktable-org/darktable-ai/releases/download/release-5.8.0/upscale-bsrgan.dtmodel";
    const BSR_SHA:&str="c109302b5e6a445f9fb36039db33e6d5a8d792c24f9cae5249ba7982642d3dbf";
    const BASIC_URL:&str="https://download.openmmlab.com/mmediting/restorers/real_basicvsr/realbasicvsr_c64b20_1x30x8_lr5e-5_150k_reds_20211104-52f77c2c.pth";
    const BASIC_SHA:&str="52f77c2c835aaa3fe675b3959b2f85010a6c6f63f77f7e279394646e55a4e376";
    fn er(e:impl std::fmt::Display)->String{e.to_string()}
    struct Cleanup(PathBuf);
    impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn stage(a:&Path)->Result<Cleanup>{
        let d=a.join(format!(".setup-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
        fs::create_dir_all(&d).map_err(er)?;Ok(Cleanup(d))
    }
    fn download(url:&str,sha:&str,dst:&Path,c:&AtomicBool,name:&str,status:&mut dyn FnMut(String,Option<f64>))->Result<()>{
        let mut last=Instant::now()-Duration::from_secs(1);
        status(format!("Downloading {name}..."),None);
        toolmgr::verified_download(url,sha,dst,c,|n,total|{
            if last.elapsed()>=Duration::from_millis(200)||total==Some(n){
                last=Instant::now();status(format!("Downloading {name}: {:.1} MiB{}",n as f64/1048576.0,total.map(|t|format!(" / {:.1} MiB",t as f64/1048576.0)).unwrap_or_default()),total.filter(|v|*v>0).map(|v|(n as f64/v as f64).clamp(0.0,1.0)));
            }
        })?;
        status(format!("Verified {name} SHA-256"),Some(1.0));Ok(())
    }
    fn extract(archive:&Path,dest:&Path,kind:&str,c:&AtomicBool)->Result<()>{
        let mut z=zip::ZipArchive::new(fs::File::open(archive).map_err(er)?).map_err(er)?;
        if z.len()>8192{return Err("Too many ZIP files".into())}
        let mut total=0u64;
        for i in 0..z.len(){
            check(c)?;let mut e=z.by_index(i).map_err(er)?;
            let p=toolmgr::safe_components(e.name()).ok_or("Unsafe ZIP path")?;
            if e.is_dir(){continue}
            let leaf=*p.last().ok_or("Empty ZIP path")?;
            let target=match kind {
                "uv" if leaf=="uv.exe"=>Some(PathBuf::from(leaf)),
                "rife" if matches!(leaf,"rife-ncnn-vulkan.exe"|"vcomp140.dll"|"LICENSE"|"README.md")=>Some(PathBuf::from(leaf)),
                "rife" if p.len()>=2&&p[p.len()-2]=="rife-v4.6"&&matches!(leaf,"flownet.param"|"flownet.bin")=>Some(PathBuf::from("rife-v4.6").join(leaf)),
                "bsr" if matches!(leaf,"model_x2.onnx"|"model_x4.onnx"|"config.json")=>Some(PathBuf::from(leaf)),
                _=>None
            };
            let Some(target)=target else{continue};
            if e.unix_mode().is_some_and(|m|m&0o170000==0o120000){return Err("ZIP symlink rejected".into())}
            total=total.checked_add(e.size()).ok_or("ZIP size overflow")?;
            if total>1024*1024*1024{return Err("Expanded size limit exceeded".into())}
            let path=dest.join(target);fs::create_dir_all(path.parent().unwrap()).map_err(er)?;
            let mut out=fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(er)?;
            let mut b=[0u8;65536];let mut n=0u64;
            loop{check(c)?;let k=e.read(&mut b).map_err(er)?;if k==0{break}n+=k as u64;if n>e.size(){return Err("Malformed ZIP length".into())}out.write_all(&b[..k]).map_err(er)?}
            if n!=e.size(){return Err("Truncated ZIP entry".into())}
        }
        Ok(())
    }
    fn promote(src:&Path,dst:&Path)->Result<()>{
        fs::create_dir_all(dst.parent().unwrap()).map_err(er)?;
        if dst.exists(){let b=dst.with_extension(format!("backup-{}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
            fs::rename(dst,&b).map_err(er)?;
            if let Err(e)=fs::rename(src,dst){let _=fs::rename(&b,dst);return Err(er(e))}
        }else{fs::rename(src,dst).map_err(er)?}Ok(())
    }
    fn local_cmd(uv:&Path,a:&Path)->Result<Command>{
        use std::os::windows::process::CommandExt;
        let mut c=Command::new(uv);
        c.creation_flags(0x08000000).current_dir(a)
            .env("UV_CACHE_DIR",a.join("cache/uv")).env("UV_PYTHON_INSTALL_DIR",a.join("python"))
            .env("UV_PYTHON_BIN_DIR",a.join("bin")).env("UV_TOOL_DIR",a.join("uv-tools"))
            .env("UV_NO_CONFIG","1").env("UV_PYTHON_INSTALL_REGISTRY","0").env("UV_PYTHON_INSTALL_BIN","0")
            .env("UV_NO_PROGRESS","1");
        for k in ["UV_INDEX","UV_DEFAULT_INDEX","UV_INDEX_URL","UV_EXTRA_INDEX_URL","UV_FIND_LINKS","PIP_INDEX_URL","PIP_EXTRA_INDEX_URL","UV_PYTHON_INSTALL_MIRROR","UV_INSECURE_HOST","UV_OFFLINE"]{c.env_remove(k);}
        Ok(c)
    }
    fn run(mut cmd:Command,c:&AtomicBool,name:&str,status:&mut dyn FnMut(String,Option<f64>))->Result<()>{
        check(c)?;let mut child=cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(er)?;
        let tail=Arc::new(Mutex::new(Vec::<String>::new()));let t=tail.clone();
        let stderr=child.stderr.take().unwrap();
        let reader=thread::spawn(move||{for line in BufReader::new(stderr).lines().map_while(std::result::Result::ok){
            let mut g=t.lock().unwrap();if g.len()>=16{g.remove(0);}g.push(line.chars().take(400).collect());
        }});
        let result=loop{
            if check(c).is_err(){let _=child.kill();let _=child.wait();break Err("Cancelled".into())}
            match child.try_wait(){Ok(Some(s))=>{break if s.success(){Ok(())}else{Err(format!("{name} failed ({s})"))}},Ok(None)=>{},Err(e)=>{let _=child.kill();let _=child.wait();break Err(er(e));}}
            let line=tail.lock().unwrap().last().cloned().unwrap_or_default();
            status(format!("{name}: {line}"),None);thread::sleep(Duration::from_millis(500));
        };let _=reader.join();
        result.map_err(|e|format!("{e}: {}",tail.lock().unwrap().join(" | ")))
    }
    pub fn install(t:&Tools,s:&Settings,c:&AtomicBool,status:&mut dyn FnMut(String,Option<f64>))->Result<Prepared>{
        let a=t.root.join("tools/advanced");fs::create_dir_all(&a).map_err(er)?;
        // Prevent concurrent optional/base tool installations.
        let _lock=toolmgr::install_lock(&t.root)?;
        let mut p=Prepared{cache:Some(a.join("cache/trt")),..Default::default()};
        if s.fps=="RIFE 2x"{
            let dir=a.join("rife");let rife=std::env::var_os("REELSCALE_RIFE").map(PathBuf::from).unwrap_or_else(||dir.join("rife-ncnn-vulkan.exe"));
            if !rife.is_file()||!rife.parent().is_some_and(|d|d.join("rife-v4.6/flownet.bin").is_file()&&d.join("rife-v4.6/flownet.param").is_file()){
                if std::env::var_os("REELSCALE_RIFE").is_some(){return Err("REELSCALE_RIFE points to an incomplete tool".into())}
                let tmp=stage(&a)?;let zip=tmp.0.join("rife.zip");let payload=tmp.0.join("payload");
                download(RIFE_URL,RIFE_SHA,&zip,c,"RIFE 4.6 (~432 MB)",status)?;
                extract(&zip,&payload,"rife",c)?;toolmgr::pe64(&payload.join("rife-ncnn-vulkan.exe"))?;
                if !payload.join("rife-v4.6/flownet.bin").is_file()||!payload.join("rife-v4.6/flownet.param").is_file(){return Err("RIFE model missing".into())}
                check(c)?;promote(&payload,&dir)?;
            }p.rife=Some(rife);
        }
        if !advanced_model(s){return Ok(p)}
        let models=std::env::var_os("REELSCALE_ADVANCED_MODELS").map(PathBuf::from).unwrap_or_else(||a.join("models"));
        fs::create_dir_all(&models).map_err(er)?;
        if s.mode=="AI BSRGAN"&&(!models.join("model_x2.onnx").is_file()||!models.join("model_x4.onnx").is_file()){
            let tmp=stage(&a)?;let zip=tmp.0.join("bsr.zip");let payload=tmp.0.join("payload");
            download(BSR_URL,BSR_SHA,&zip,c,"BSRGAN ONNX models (~124 MB)",status)?;
            extract(&zip,&payload,"bsr",c)?;
            for n in ["model_x2.onnx","model_x4.onnx","config.json"]{let src=payload.join(n);if !src.is_file(){return Err(format!("BSRGAN archive missing {n}"))}promote(&src,&models.join(n))?;}
        }else if s.mode=="AI RealBasicVSR"&&!models.join("realbasicvsr.pth").is_file(){
            let tmp=stage(&a)?;let f=tmp.0.join("realbasicvsr.pth");
            download(BASIC_URL,BASIC_SHA,&f,c,"RealBasicVSR weights (~149 MB)",status)?;check(c)?;promote(&f,&models.join("realbasicvsr.pth"))?;
        }
        p.models=Some(models);p.script=Some(scripts(&a.join("scripts"))?);
        if let Some(py)=std::env::var_os("REELSCALE_ADVANCED_PYTHON"){let py=PathBuf::from(py);if !py.is_file(){return Err("Invalid REELSCALE_ADVANCED_PYTHON".into())}p.python=Some(py);return Ok(p)}
        let uv=a.join("uv/uv.exe");
        if !uv.is_file(){
            let tmp=stage(&a)?;let zip=tmp.0.join("uv.zip");let payload=tmp.0.join("payload");
            download(UV_URL,UV_SHA,&zip,c,"uv portable installer",status)?;extract(&zip,&payload,"uv",c)?;toolmgr::pe64(&payload.join("uv.exe"))?;promote(&payload,&a.join("uv"))?;
        }
        if find_python(&a.join("python")).is_none(){
            let mut cmd=local_cmd(&uv,&a)?;cmd.args(["python","install","3.11","--no-bin","--no-registry","--no-config"]);
            run(cmd,c,"Installing portable Python 3.11",status)?;
        }
        let py=find_python(&a.join("python")).ok_or("Portable Python install did not expose python.exe")?;
        let target=a.join("packages").join(profile(s));
        if !target.join(".reelscale-ready").is_file(){
            let tmp=stage(&a)?;let payload=tmp.0.join("packages");fs::create_dir_all(&payload).map_err(er)?;
            let mut cmd=local_cmd(&uv,&a)?;
            cmd.args(["pip","install","--python"]).arg(&py).arg("--target").arg(&payload)
                .args(["--only-binary",":all:","--no-config","--default-index","https://pypi.org/simple","numpy==1.26.4","Pillow==11.3.0"]);
            match profile(s){
                "torch-cpu"=>{cmd.args(["--index","https://download.pytorch.org/whl/cpu","torch==2.8.0+cpu"]);},
                "torch-cu128"=>{cmd.args(["--index","https://download.pytorch.org/whl/cu128","torch==2.8.0+cu128"]);},
                "ort-gpu"=>{cmd.arg("onnxruntime-gpu==1.22.0");},
                "ort-cpu"=>{cmd.arg("onnxruntime==1.22.0");},
                _=>{cmd.arg("onnxruntime-directml==1.22.0");}
            }
            run(cmd,c,"Installing optional AI runtime (may take several minutes)",status)?;
            check(c)?;fs::write(payload.join(".reelscale-ready"),concat!("ReelScale ",env!("CARGO_PKG_VERSION"))).map_err(er)?;promote(&payload,&target)?;
        }
        p.python=Some(py);p.packages=Some(target);Ok(p)
    }
}
pub fn prepare(t:&Tools,s:&Settings,c:&Arc<AtomicBool>,allow_install:bool,mut status:impl FnMut(String,Option<f64>))->Result<Prepared>{
    if !needed(s){return Ok(Prepared::default())}
    #[cfg(windows)]{
        // Processing with already installed runtimes must not touch the
        // network, even if the uv installer itself was removed.
        if present(&t.root,s){
            let a=t.root.join("tools/advanced");let mut p=Prepared{cache:Some(a.join("cache/trt")),..Default::default()};
            if s.fps=="RIFE 2x"{p.rife=Some(std::env::var_os("REELSCALE_RIFE").map(PathBuf::from).unwrap_or_else(||a.join("rife/rife-ncnn-vulkan.exe")));}
            if advanced_model(s){
                p.models=Some(std::env::var_os("REELSCALE_ADVANCED_MODELS").map(PathBuf::from).unwrap_or_else(||a.join("models")));
                p.script=Some(scripts(&a.join("scripts"))?);
                if let Some(py)=std::env::var_os("REELSCALE_ADVANCED_PYTHON"){p.python=Some(PathBuf::from(py));}
                else{p.python=Some(find_python(&a.join("python")).ok_or("Portable Python missing")?);p.packages=Some(a.join("packages").join(profile(s)));}
                if !p.python.as_ref().is_some_and(|p|p.is_file()){return Err("Invalid advanced Python path".into())}
            }
            return Ok(p)
        }
        if !allow_install{return Err("Optional AI tools missing. Approve setup in the desktop UI or explicitly use --job <json> --allow-advanced-downloads.".into())}
        setup::install(t,s,c,&mut status)
    }
    #[cfg(not(windows))]{
        let _=(&mut status,c,allow_install);let a=t.root.join("tools/advanced");
        let mut p=Prepared{cache:Some(a.join("cache/trt")),..Default::default()};
        if s.fps=="RIFE 2x"{let ripe=std::env::var_os("REELSCALE_RIFE").map(PathBuf::from).unwrap_or_else(||a.join("rife/rife-ncnn-vulkan"));
            if !ripe.is_file(){return Err("Set REELSCALE_RIFE to a Linux RIFE executable".into())}p.rife=Some(ripe);}
        if advanced_model(s){p.python=Some(std::env::var_os("REELSCALE_ADVANCED_PYTHON").map(PathBuf::from).ok_or("Set REELSCALE_ADVANCED_PYTHON to Python with torch or onnxruntime installed")?);
            p.models=Some(std::env::var_os("REELSCALE_ADVANCED_MODELS").map(PathBuf::from).unwrap_or_else(||a.join("models")));
            p.script=Some(scripts(&a.join("scripts"))?);}
        Ok(p)
    }
}
