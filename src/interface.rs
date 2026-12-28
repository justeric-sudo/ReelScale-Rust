// Local interface preferences are independent of media jobs and tool consent.
use serde::{Deserialize,Serialize};
use std::{fs,io,path::Path};

pub const TEST_DURATIONS:&[u32]=&[5,10,15,20,25,30,35,40,45,50,55,60];
pub const STYLE_NAMES:&[&str]=&["Classic retro","Platinum-inspired"];
pub const PALETTE_NAMES:&[&str]=&["Theme default","Ocean blue","Sage green","Warm sand","Dusty plum","Slate"];
pub const DEFAULT_TEST_SECONDS:u32=10;
pub const PRESET_NAMES:&[&str]=&["Fast conversion","General movie","Old VHS / VCD","Classic DVD","Anime restoration","Temporal restoration","Smooth motion"];
/// Presets are editable starting points and never modify output locations,
/// encoder, resource limits or shutdown preferences.
pub fn apply_preset(s:&mut crate::engine::Settings,index:usize)->bool{
    let (mode,resolution,rate,denoise)=match index{
        0=>("Fast","Same as source","Original",false),
        1=>("AI Movie","1920x1080","Original",false),
        2=>("AI BSRGAN","1280x720","Original",false),
        3=>("AI BSRGAN","1920x1080","Original",false),
        4=>("AI Anime","1920x1080","Original",false),
        5=>("AI RealBasicVSR","1920x1080","Original",false),
        6=>("Fast","Same as source","RIFE 2x",false),
        _=>return false
    };
    s.mode=mode.into();s.resolution=resolution.into();s.fps=rate.into();s.ai_backend="Auto".into();s.tile="0".into();s.denoise=denoise;s.sharpen=false;true
}


/// Windows menu mnemonic; escaped ampersands are literal.
pub fn menu_mnemonic(label:&str)->Option<char>{
    let mut chars=label.chars();
    while let Some(ch)=chars.next(){
        if ch=='&'{let next=chars.next()?;if next!='&'{return Some(next.to_ascii_lowercase())}}
    }
    None
}

/// Concise, two-line guidance for the processing mode selected in AI Filters.
pub fn mode_description(mode:&str)->&'static str{
    match mode{
        "Fast"=>"FFmpeg Lanczos resizing without AI upscaling.\r\nChoose for speed; optional denoise and sharpen. RIFE 2x is separate.",
        "AI Movie"=>"Real-ESRGAN x4 enhancement for general video and live-action movies.\r\nProcesses frames individually; slower than Fast and may introduce flicker.",
        "AI Anime"=>"Real-ESRGAN anime model for animation, cartoons and line art.\r\nProcesses frames individually; designed for drawn footage rather than live action.",
        "AI BSRGAN"=>"AI restoration for older, blurry or compression-damaged footage (x2/x4).\r\nProcesses frames individually; optional model and runtime required.",
        "AI RealBasicVSR"=>"Multi-frame AI restoration uses neighboring frames for temporal consistency.\r\nMore demanding; optional PyTorch runtime with CPU or NVIDIA CUDA.",
        _=>"Unknown processing mode. Select a supported mode.",
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize,Default)]
#[serde(rename_all="snake_case")]
pub enum Style{#[default] Classic,Platinum}
impl Style{
    pub const ALL:[Self;2]=[Self::Classic,Self::Platinum];
    pub fn index(self)->usize{match self{Self::Classic=>0,Self::Platinum=>1}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize,Default)]
#[serde(rename_all="snake_case")]
pub enum Palette{#[default] Default,Ocean,Sage,Sand,Plum,Slate}
impl Palette{
    pub const ALL:[Self;6]=[Self::Default,Self::Ocean,Self::Sage,Self::Sand,Self::Plum,Self::Slate];
    pub fn index(self)->usize{match self{Self::Default=>0,Self::Ocean=>1,Self::Sage=>2,Self::Sand=>3,Self::Plum=>4,Self::Slate=>5}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(default)]
pub struct Preferences{pub style:Style,pub palette:Palette,pub test_seconds:u32}
impl Default for Preferences{
    fn default()->Self{Self{style:Style::Classic,palette:Palette::Default,test_seconds:DEFAULT_TEST_SECONDS}}
}
impl Preferences{
    pub fn load(root:&Path)->Self{
        let path=root.join("Data/interface.json");
        let mut s:Self=fs::read(path).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
        if !TEST_DURATIONS.contains(&s.test_seconds){s.test_seconds=DEFAULT_TEST_SECONDS}
        s
    }
    pub fn save(&self,root:&Path)->io::Result<()>{
        let path=root.join("Data/interface.json");
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path,serde_json::to_vec_pretty(self).map_err(io::Error::other)?)
    }
    pub fn duration_index(&self)->usize{
        TEST_DURATIONS.iter().position(|&x| x==self.test_seconds).unwrap_or(1)
    }
    pub fn theme_index(&self)->usize{self.style.index()*Palette::ALL.len()+self.palette.index()}
}

// RGB values are converted to Windows COLORREF (BGR byte order) at the
// paint boundary. All palettes keep high-contrast readable text.
#[derive(Debug,Clone,Copy)]
pub struct Colors{
    pub panel:u32,pub field:u32,pub accent:u32,pub text:u32,pub disabled:u32,
    pub shadow:u32,pub edge:u32,pub highlight:u32,pub button:u32,
}
pub const fn colorref(rgb:u32)->u32{((rgb&0xff)<<16)|(rgb&0xff00)|((rgb>>16)&0xff)}
pub fn colors(style:Style,palette:Palette)->Colors{
    let (panel,field,accent,shadow,edge,highlight,button)=match palette{
        Palette::Default if style==Style::Classic=>(0xc0c0c0,0xffffff,0x000080,0x777777,0x404040,0xffffff,0xc0c0c0),
        Palette::Default=>(0xd5d6da,0xfafafa,0x435770,0x94969e,0x555968,0xf6f7fa,0xe4e5ea),
        Palette::Ocean=>(0xc7d6e2,0xf3f8fc,0x194c73,0x859cae,0x435c72,0xf4f9fc,0xdce8f2),
        Palette::Sage=>(0xcbd9cd,0xf5faf4,0x2e5c46,0x8ca58d,0x49604b,0xf6fbf4,0xe0eadd),
        Palette::Sand=>(0xe1d5c2,0xfffbf3,0x785027,0xb3a188,0x77634d,0xfff9ec,0xf1e7d5),
        Palette::Plum=>(0xdacfdc,0xfdf8fd,0x684568,0xaa91ae,0x6c526e,0xfcf6fc,0xece0ee),
        Palette::Slate=>(0xbac4cb,0xf0f4f6,0x364d5c,0x818e97,0x43505a,0xf5f8fa,0xd3dce2),
    };
    Colors{panel,field,accent,text:0x181818,disabled:0x535353,shadow,edge,highlight,button}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn luminance(c:u32)->f64{
        let channel=|v:u32|{let v=v as f64/255.0;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}};
        0.2126*channel((c>>16)&255)+0.7152*channel((c>>8)&255)+0.0722*channel(c&255)
    }
    fn contrast(a:u32,b:u32)->f64{let (a,b)=(luminance(a),luminance(b));(a.max(b)+0.05)/(a.min(b)+0.05)}
    #[test] fn presets_are_valid_and_keep_encoder_output(){
        for i in 0..PRESET_NAMES.len(){
            let mut s=crate::engine::Settings::default();s.encoder="Intel".into();s.output="my-output".into();s.ai_backend="TensorRT".into();
            assert!(apply_preset(&mut s,i));assert!(s.validate().is_ok());assert_eq!(s.encoder,"Intel");assert_eq!(s.output,Path::new("my-output"));
        }
    }
    #[test] fn menu_mnemonics_handle_escaped_ampersands_and_shortcuts(){
        for (text,key) in [("&File",Some('f')),("&Tools",Some('t')),("&View",Some('v')),("&Help",Some('h')),("Tool &information...",Some('i')),("A && B &Choice",Some('c')),("Classic retro",None),("A && B",None),("Quit &",None)]{
            assert_eq!(menu_mnemonic(text),key);
        }
        assert_eq!(menu_mnemonic("&Quit\tAlt+F4"),Some('q'));
    }
    #[test] fn processing_mode_descriptions_are_complete_and_compact(){
        let mut seen=std::collections::HashSet::new();
        for &mode in crate::engine::MODES{
            let d=mode_description(mode);
            assert_ne!(d,mode_description("unknown"),"missing description for {mode}");
            assert!(seen.insert(d),"duplicate description for {mode}");
            let lines:Vec<_>=d.split("\r\n").collect();
            assert_eq!(lines.len(),2,"description must fit two lines: {mode}");
            assert!(lines.iter().all(|line|!line.is_empty()&&line.chars().count()<=90));
        }
    }
    #[test] fn all_combinations_have_readable_contrast(){
        for style in Style::ALL{for palette in Palette::ALL{
            let c=colors(style,palette);
            assert!(contrast(c.panel,c.text)>=4.5);
            assert!(contrast(c.field,c.text)>=4.5);
            assert!(contrast(c.button,c.text)>=4.5);
            assert!(contrast(c.panel,c.disabled)>=3.0);
            assert!(contrast(c.accent,0xffffff)>=4.5);
        }}
        assert_eq!(colorref(0x123456),0x563412);
    }
    #[test] fn saved_preferences_and_invalid_duration(){
        let root=std::env::temp_dir().join(format!("reelscale-ui-pref-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        assert_eq!(Preferences::load(&root),Preferences::default());
        let expected=Preferences{style:Style::Platinum,palette:Palette::Sage,test_seconds:60};
        expected.save(&root).unwrap();
        assert_eq!(Preferences::load(&root),expected);
        let invalid=Preferences{test_seconds:61,..expected};
        invalid.save(&root).unwrap();
        assert_eq!(Preferences::load(&root),Preferences{test_seconds:10,..expected});
        fs::remove_dir_all(root).unwrap();
    }
    #[test] fn defaults_and_roundtrip(){
        let p:Preferences=serde_json::from_str("{}").unwrap();
        assert_eq!(p,Preferences::default());assert_eq!(p.duration_index(),1);
        for style in Style::ALL{for palette in Palette::ALL{
            let p=Preferences{style,palette,test_seconds:60};
            assert_eq!(serde_json::from_slice::<Preferences>(&serde_json::to_vec(&p).unwrap()).unwrap(),p);
            assert!(p.theme_index()<Style::ALL.len()*Palette::ALL.len());
        }}
        assert_eq!(TEST_DURATIONS.last(),Some(&60));
    }
}
