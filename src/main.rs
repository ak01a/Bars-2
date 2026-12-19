#![windows_subsystem="windows"]
use cpal::traits::{DeviceTrait,HostTrait,StreamTrait};
use std::{sync::{Arc,Mutex},time::{Instant,Duration}};
mod media;
mod artwork;
mod island;
mod productivity;
mod water;
mod catalog;
mod gallery;
mod system_widgets;
mod gpu;
mod world_clock;
mod widgets;
#[link(name="comctl32")]
unsafe extern "system"{fn InitCommonControls();}
fn timestamp(ticks:i64)->String{
 let seconds=ticks/10000000;
 format!("{}:{:02}",seconds/60,seconds%60)
}
#[link(name="kernel32")]
unsafe extern "system"{fn GetLocalTime(time:*mut u16);}
#[link(name="user32")]
unsafe extern "system"{fn GetCapture()->Handle;
fn EnableWindow(w:Handle,enabled:i32)->i32;
fn DrawTextW(dc:Handle,text:*const u16,len:i32,rect:*mut Rect,flags:u32)->i32;
fn ShowWindow(hwnd:isize,mode:i32)->i32;}
#[link(name="gdi32")]
unsafe extern "system"{
 fn TextOutW(dc:isize,x:i32,y:i32,text:*const u16,len:i32)->i32;
 fn SetTextColor(dc:isize,color:u32)->u32;
 fn SetBkColor(dc:isize,color:u32)->u32;
 fn CreateFontW(height:i32,width:i32,escape:i32,orientation:i32,weight:i32,italic:u32,underline:u32,strike:u32,charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->isize;
}
type Handle=isize;
#[repr(C)]
struct Rect(i32,i32,i32,i32);
#[link(name="user32")]
unsafe extern "system" {
 fn CreateWindowExW(ex:u32,class:*const u16,title:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,parent:Handle,menu:Handle,instance:Handle,param:Handle)->Handle;
 fn GetDC(w:Handle)->Handle;
 fn ReleaseDC(w:Handle,dc:Handle)->i32;
 fn GetSystemMetrics(n:i32)->i32;
 fn SetLayeredWindowAttributes(w:Handle,key:u32,alpha:u8,flags:u32)->i32;
 fn PeekMessageW(msg:*mut usize,w:Handle,min:u32,max:u32,remove:u32)->i32;
 fn TranslateMessage(msg:*const usize)->i32;
 fn DispatchMessageW(msg:*const usize)->isize;
 fn IsWindow(w:Handle)->i32;
 fn FillRect(dc:Handle,r:&Rect,b:Handle)->i32;
 fn SendMessageW(w:Handle,msg:u32,key:usize,data:isize)->isize;
 fn SetWindowTextW(w:Handle,text:*const u16)->i32;
 fn DestroyWindow(w:Handle)->i32;
}
#[link(name="gdi32")]
unsafe extern "system"{
 fn CreateSolidBrush(c:u32)->Handle;
 fn DeleteObject(o:Handle)->i32;
 fn CreateCompatibleDC(dc:Handle)->Handle;
 fn CreateCompatibleBitmap(dc:Handle,w:i32,h:i32)->Handle;
 fn SelectObject(dc:Handle,obj:Handle)->Handle;
 fn BitBlt(dc:Handle,x:i32,y:i32,w:i32,h:i32,src:Handle,sx:i32,sy:i32,op:u32)->i32;
 fn DeleteDC(dc:Handle)->i32;
}
const N:usize=48;
fn bands(samples:&[f32],rate:f32)->[f32;N]{
 std::array::from_fn(|i|{
 let hz=65.0*180f32.powf(i as f32/(N-1) as f32);
 let k=2.0*(std::f32::consts::TAU*hz/rate).cos();
 let (mut a,mut b)=(0.,0.);
 for &x in samples{(a,b)=(x+k*a-b,a);}
 ((a*a+b*b-k*a*b).max(0.).sqrt()*10./samples.len() as f32).sqrt().min(1.)
 })
}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
const MODES:[&str;9]=["Bars","Mirror","Blocks","Ring","Waveform","Scope","Waterfall","Meters","Terrain"];
const THEMES:[&str;6]=["Nebula","Sunset","Mint","Ocean","Rose","Mono"];
const GAINS:[&str;5]=["50%","75%","100%","150%","200%"];
fn parse_settings(text:&str)->[usize;3]{
 let mut result=[0,0,2];
 for (i,(word,max)) in text.split_whitespace().zip([MODES.len(),THEMES.len(),GAINS.len()]).enumerate(){
 if let Ok(n)=word.parse::<usize>(){if n<max{result[i]=n;}}
 }
 result
}
fn palette(theme:usize,index:usize)->u32{
 let (a,b):([u32;3],[u32;3])=match theme{
 1=>([255,183,78],[241,49,104]),2=>([22,194,190],[156,255,137]),
 3=>([56,99,252],[80,222,248]),4=>([255,126,171],[182,77,235]),
 5=>([150,150,150],[255,255,255]),_=>([104,87,255],[255,79,164])};
 let t=index as u32;
 (0..3).map(|j|((a[j]*(47-t)+b[j]*t)/47)<<(j*8)).sum()
}
#[link(name="gdi32")]
unsafe extern "system"{
 fn CreatePen(style:i32,width:i32,color:u32)->Handle;
 fn MoveToEx(dc:Handle,x:i32,y:i32,old:usize)->i32;
 fn LineTo(dc:Handle,x:i32,y:i32)->i32;
 fn GetPixel(dc:Handle,x:i32,y:i32)->u32;
}
fn main(){
 let smoke=std::env::args().any(|a|a=="--smoke");
 let shared=Arc::new(Mutex::new(([0.;N],Instant::now(),0u64,[0f32;1024])));
 let sink=shared.clone();
 let (tx,rx)=std::sync::mpsc::sync_channel::<[f32;1024]>(2);
 let device=cpal::default_host().default_output_device().expect("Windows playback device");
 let config:cpal::StreamConfig=device.default_output_config().unwrap().into();
 let channels=config.channels as usize;
 let rate=config.sample_rate.0 as f32;
 let mut pcm=[0f32;1024];
 let mut used=0;
 let stream=device.build_input_stream(&config,move|samples:&[f32],_|{
    for frame in samples.chunks_exact(channels){
        pcm[used]=frame.iter().sum::<f32>()/channels as f32;
        used+=1;
        if used==pcm.len(){
            let _=tx.try_send(pcm);
            used=0;
        }
    }
 },|_|{},None).unwrap();
 stream.play().unwrap();
 std::thread::spawn(move||{
    while let Ok(block)=rx.recv(){
        let data=bands(&block,rate);
        let mut lock=sink.lock().unwrap();
        *lock=(data,Instant::now(),lock.2+1,block);
    }
 });
 let start=Instant::now();
 unsafe{
 let panel=CreateWindowExW(0,wide("STATIC").as_ptr(),wide("Bars 2  |  Widgets").as_ptr(),0x10ca0000,100,100,970,620,0,0,0,0);
 assert_ne!(panel,0);
 let control=|kind:&str,label:&str,x,y,width,style:u32|CreateWindowExW(0,wide(kind).as_ptr(),wide(label).as_ptr(),0x50000000|style,x,y,width,30,panel,0,0,0);
 let status=control("STATIC","Starting audio...",18,16,345,0);
 let path=std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("BarsNative").join("visualizer.txt");
 let mut saved=parse_settings(&std::fs::read_to_string(&path).unwrap_or_default());
 let mut menus=[0;3];
 for (i,(label,items)) in [("Visualizer",&MODES[..]),("Palette",&THEMES[..]),("Sensitivity",&GAINS[..])].iter().enumerate(){
 let y=52+i as i32*46;
 control("STATIC",label,18,y+3,130,0);
 let menu=CreateWindowExW(0,wide("COMBOBOX").as_ptr(),wide("").as_ptr(),0x50210003,155,y,215,280,panel,0,0,0);
 for item in *items {SendMessageW(menu,0x143,0,wide(item).as_ptr() as isize);}
 SendMessageW(menu,0x14e,saved[i],0);
 menus[i]=menu;
 }
 let pause=control("BUTTON","Pause",18,194,95,3);
 let clock_toggle=control("BUTTON","Desktop clock",155,194,210,3);
 let clock_path=path.with_file_name("clock.txt");
 let clock_enabled=smoke||std::fs::read_to_string(&clock_path).unwrap_or_default()=="on";
 SendMessageW(clock_toggle,0xf1,clock_enabled as usize,0);
 let clock=CreateWindowExW(0x800a0,wide("STATIC").as_ptr(),wide("").as_ptr(),0x80000001, (GetSystemMetrics(0)-360)/2,80,360,92,0,0,0,0);
 SetLayeredWindowAttributes(clock,0,255,1);
 let font=CreateFontW(-72,0,0,0,300,0,0,0,1,0,0,3,0,wide("Segoe UI Light").as_ptr());
 let mut visible=false;
 let mut last_second=99;
 let track=CreateWindowExW(0,wide("STATIC").as_ptr(),wide("Waiting for media").as_ptr(),0x50004080,18,242,352,48,panel,0,0,0);
 let transport=["Previous","Play / Pause","Next"].map(|name|name);
 let buttons:[Handle;3]=std::array::from_fn(|i|control("BUTTON",transport[i],18+i as i32*120,298,111,0x1003));
 let (commands,updates,times,artwork_updates)=media::start();
 InitCommonControls();
 let slider=CreateWindowExW(0,wide("msctls_trackbar32").as_ptr(),wide("").as_ptr(),0x50010010,12,338,360,28,panel,0,0,0);
 assert_ne!(slider,0);
 SendMessageW(slider,0x406,1,1000<<16);
 EnableWindow(slider,0);
 let label=control("STATIC","Timeline unavailable",18,370,345,0);
 let player=CreateWindowExW(0x80,wide("STATIC").as_ptr(),wide("Now playing").as_ptr(),0x80c00000,20,220,394,213,0,0,0,0);
 assert_ne!(player,0);
 let media_control=|class:&str,text:&str,x,y,w,h,style|CreateWindowExW(0,wide(class).as_ptr(),wide(text).as_ptr(),0x50000000|style,x,y,w,h,player,0,0,0);
 let cover=media_control("STATIC","",14,12,56,56,0x0eu32);
 let missing_cover=media_control("STATIC","Music",14,28,56,24,1);
 let mut cover_bitmap=0;
 if smoke{assert_eq!(SendMessageW(cover,0x173,0,0),0);}
 ShowWindow(cover,0);
 let player_track=media_control("STATIC","Waiting for media",82,17,280,22,0x4000u32);
 let player_artist=media_control("STATIC","",82,43,280,20,0x4000);
 let title_font=CreateFontW(-18,0,0,0,600,0,0,0,1,0,0,3,0,wide("Segoe UI").as_ptr());
 let artist_font=CreateFontW(-15,0,0,0,400,0,0,0,1,0,0,3,0,wide("Segoe UI").as_ptr());
 SendMessageW(player_track,0x30,title_font as usize,1);
 SendMessageW(player_artist,0x30,artist_font as usize,1);
 let player_buttons:[Handle;3]=std::array::from_fn(|i|media_control("BUTTON",transport[i],14+i as i32*116,78,110,27,0x1003));
 let player_slider=media_control("msctls_trackbar32","",7,113,355,25,0x10010);
 let player_label=media_control("STATIC","Timeline unavailable",14,142,350,25,0);
 assert_ne!(player_slider,0);
 SendMessageW(player_slider,0x406,1,1000<<16);
 EnableWindow(player_slider,0);
 for button in buttons.into_iter().chain(player_buttons){EnableWindow(button,0);}
 let sliders=[slider,player_slider];
 let timeline_labels=[label,player_label];
 let mut last_step=0;
 let mut seeking=false;
 let mut duration=0;
 let mut pending=Instant::now();
 control("STATIC","Settings save automatically",18,400,340,0);
 let island_path=path.with_file_name("island.json");
 let mut island_options=island::Options::import(&std::fs::read(&island_path).ok()
     .and_then(|bytes|serde_json::from_slice(&bytes).ok()).unwrap_or_default());
 if smoke {
     island_options.enabled=true;
     island_options.mode=island::Mode::Click;
     island_options.auto_hide=false;
     island_options.calendar=true;
     island_options.hardware=true;
     island_options.timer=true;
     island_options.tasks=true;
     island_options.water=true;
 }
 let island_toggle=control("BUTTON","Dynamic Island",18,437,156,3);
 let island_clock=control("BUTTON","Show clock",175,437,120,3);
 let island_auto=control("BUTTON","Auto-hide",292,437,108,3);
 let island_mode=CreateWindowExW(0,wide("COMBOBOX").as_ptr(),wide("").as_ptr(),0x50210003,
     18,475,198,160,panel,0,0,0);
 for name in ["Hover or click","Click only","Stay expanded"]{
     SendMessageW(island_mode,0x143,0,wide(name).as_ptr() as isize);
 }
 let island_calendar=control("BUTTON","Calendar page",18,509,157,3);
 let island_hardware=control("BUTTON","Hardware page",175,509,154,3);
 let island_timer=control("BUTTON","Timer and notes",18,535,152,3);
 let island_tasks=control("BUTTON","To-do page",175,535,127,3);
 let island_water=control("BUTTON","Water page",310,535,92,3);
 let update_island_controls=|options:island::Options|{
     for (handle,on) in [(island_toggle,options.enabled),(island_clock,options.clock),(island_auto,options.auto_hide),(island_calendar,options.calendar),(island_hardware,options.hardware),(island_timer,options.timer),(island_tasks,options.tasks),(island_water,options.water)]{
         SendMessageW(handle,0xf1,on as usize,0);
     }
     SendMessageW(island_mode,0x14e,options.mode.index(),0);
 };
 update_island_controls(island_options);
 let mut island=None;
 let mut island_tools=productivity::Productivity::load((!smoke).then(||path.with_file_name("productivity.json")));
 let mut island_media=island::Media::default();
 let mut island_failed=false;
 let mut island_smoke_stage=0;
 let layout_path=path.with_file_name("layout.json");
 let mut layout:[bool;8]=std::fs::read(&layout_path).ok().and_then(|b|serde_json::from_slice::<Vec<bool>>(&b).ok()).map(|v|std::array::from_fn(|i|v.get(i).copied().unwrap_or(i==0))).unwrap_or([true,false,false,false,false,false,false,false]);
 if smoke{layout=[true,true,true,true,true,true,true,true];}
 let switches=["Visualizer","Now playing text","Day progress","Calendar","System monitor","Disk space","World clock","Now playing"];
 let toggles:[Handle;8]=std::array::from_fn(|i|{
 let b=control("BUTTON",switches[i],405+175*(i/3) as i32,48+34*(i%3) as i32,172,3);
 SendMessageW(b,0xf1,layout[i] as usize,0);b});
 let zone_path=path.with_file_name("world-zone.txt");
 let mut zone=world_clock::index(std::fs::read_to_string(&zone_path).unwrap_or_default().trim());
 let zone_picker=CreateWindowExW(0,wide("COMBOBOX").as_ptr(),wide("").as_ptr(),0x50210003,579,151,175,220,panel,0,0,0);
 for (_,name,_) in world_clock::ZONES {SendMessageW(zone_picker,0x143,0,wide(name).as_ptr() as isize);}
 SendMessageW(zone_picker,0x14e,zone,0);
 let mut world_clock=None;
 control("STATIC","Your desktop",405,16,350,0);
 let import_button=control("BUTTON","Import 1.6.4 preferences",405,184,355,0x1003);
 let result=control("STATIC","Imports supported preferences only",405,217,385,0);
 control("STATIC","Find a widget",405,252,110,0);
 let search=control("EDIT","",520,248,410,0x00810080);
 let previous=control("BUTTON","Previous",405,283,95,0x1003);
 let next=control("BUTTON","Next",835,283,95,0x1003);
 let counter=control("STATIC","",560,287,250,0);
 let cards=std::array::from_fn(|i|{
 CreateWindowExW(0,wide("BUTTON").as_ptr(),wide("").as_ptr(),0x50012003,405+(i%3) as i32*177,321+(i/3) as i32*75,170,69,panel,0,0,0)
 });
 let mut gallery=gallery::Gallery::new(search,previous,next,counter,cards);
 if smoke{assert_eq!(gallery::matching("").len(),37);}
 let text_windows=[190,245,300,535,604,129].map(|y|{
 let h=CreateWindowExW(0x800a0,wide("STATIC").as_ptr(),wide("").as_ptr(),0x80000001,(GetSystemMetrics(0)-620)/2,y,620,match y{300=>225,535=>64,604=>155,_=>44},0,0,0,0);
 SetLayeredWindowAttributes(h,0,255,1);h});
 let small_font=CreateFontW(-26,0,0,0,500,0,0,0,1,0,0,3,0,wide("Consolas").as_ptr());
 let mut track_name=String::from("Waiting for music");
 let mut monitor=system_widgets::Monitor::new();
 let mut redraw=Instant::now();
 let mut visited=0u32;
 let mut history=[[0f32;N];24];
 let mut last_frame=0;
 let mut peaks=[0f32;N];
 let checked=|button|SendMessageW(button,0xf0,0,0)==1;
 let mut last_status="";
 let w=CreateWindowExW(0x80080,wide("STATIC").as_ptr(),wide("Bars 2 Preview").as_ptr(),0x90000000,(GetSystemMetrics(0)-720)/2,GetSystemMetrics(1)-250,720,150,0,0,0,0);
 assert_ne!(w,0);
 SetLayeredWindowAttributes(w,0,255,1);
 ShowWindow(player,if layout[7]{4}else{0});
 ShowWindow(w,if layout[0]{4}else{0});
 for i in 0..6{ShowWindow(text_windows[i],if layout[i+1]{4}else{0});}
 let dc=GetDC(w);
 let back=CreateCompatibleDC(dc);
 let bmp=CreateCompatibleBitmap(dc,720,150);
 let old=SelectObject(back,bmp);
 let black=CreateSolidBrush(0);
 let mut brushes:[Handle;N]=std::array::from_fn(|i|CreateSolidBrush(palette(saved[1],i)));
 let mut msg=[0usize;8];
 let mut levels=[0f32;N];
 while IsWindow(w)!=0{
 while PeekMessageW(msg.as_mut_ptr(),0,0,0,1)!=0{TranslateMessage(msg.as_ptr());DispatchMessageW(msg.as_ptr());}
 if IsWindow(panel)==0 || (smoke&&start.elapsed().as_secs()>=8){break}
 let (data,at,count,wave)=*shared.lock().unwrap();
 for (i,button) in buttons.iter().chain(player_buttons.iter()).enumerate(){
 if checked(*button){
 SendMessageW(*button,0xf1,0,0);
 let _=commands.send(media::Command::Transport(i%3));
 }
 }
 let captured=sliders.contains(&GetCapture());
 let changed=sliders.iter().map(|handle|SendMessageW(*handle,0x400,0,0) as i64).find(|step|*step!=last_step);
 if let Some(step)=changed{
 seeking=true;
 last_step=step;
 let target=media::position(0,duration,step);
 let text=wide(&format!("{} / {}",timestamp(target),timestamp(duration)));
 for handle in sliders{SendMessageW(handle,0x405,1,step as isize);}
 for handle in timeline_labels{SetWindowTextW(handle,text.as_ptr());}
 }
 if seeking&&!captured{
 if !smoke{let _=commands.send(media::Command::Seek(last_step));}
 seeking=false;
 pending=Instant::now()+Duration::from_millis(750);
 }
 for t in times.try_iter(){
 island_media.timeline=t;
 island_media.revision=island_media.revision.wrapping_add(1);
 for controls in [buttons,player_buttons]{
 for (button,enabled) in controls.into_iter().zip(t.controls){EnableWindow(button,enabled as i32);}
 SetWindowTextW(controls[1],wide(if t.playing{"Pause"}else{"Play"}).as_ptr());
 }
 if seeking||captured||Instant::now()<pending{continue;}
 duration=t.duration;
 last_step=if duration>0{(t.position as i128*1000/duration as i128) as i64}else{0};
 for handle in sliders{
 EnableWindow(handle,t.seekable as i32);
 SendMessageW(handle,0x405,1,last_step as isize);
 }
 let text=if duration>0{format!("{} / {}",timestamp(t.position),timestamp(duration))}else{"Timeline unavailable".into()};
 for handle in timeline_labels{SetWindowTextW(handle,wide(&text).as_ptr());}
 if smoke{
 SendMessageW(slider,0x405,1,600);
 assert_eq!(SendMessageW(slider,0x400,0,0),600);
 SendMessageW(player_slider,0x405,1,600);
 assert_eq!(SendMessageW(player_slider,0x400,0,0),600);
 SendMessageW(player_slider,0x405,1,last_step as isize);
 SendMessageW(slider,0x405,1,last_step as isize);
 std::fs::write("slider-check.txt",format!("duration available: {}, seekable: {}",duration>0,t.seekable)).unwrap();
 }
 }
 for image in artwork_updates.try_iter(){
 let next=image.as_deref().map(artwork::bitmap).unwrap_or(0);
 let previous=SendMessageW(cover,0x172,0,next);
 if previous!=0 && previous!=cover_bitmap{DeleteObject(previous);}
 if cover_bitmap!=0{DeleteObject(cover_bitmap);}
 cover_bitmap=next;
 island_media.bitmap=next;
 island_media.revision=island_media.revision.wrapping_add(1);
 ShowWindow(cover,if next!=0{4}else{0});
 ShowWindow(missing_cover,if next==0{4}else{0});
 if smoke{std::fs::write("artwork-check.txt",if next!=0{"decoded"}else{"fallback"}).unwrap();}
 }
 for (title,artist) in updates.try_iter(){
 island_media.title=title.clone();
 island_media.artist=artist.clone();
 island_media.revision=island_media.revision.wrapping_add(1);
 let name=if artist.is_empty(){title.clone()}else{format!("{title}   /   {artist}")};
 if smoke{std::fs::write("media-check.txt",if name.contains("unavailable"){"unavailable"}else if name.starts_with("No active"){"idle"}else{"active"}).unwrap();}
 track_name=name.clone();
 SetWindowTextW(track,wide(&name).as_ptr());
 SetWindowTextW(player_track,wide(&title).as_ptr());
 SetWindowTextW(player_artist,wide(&artist).as_ptr());
 }
 if checked(import_button){
 SendMessageW(import_button,0xf1,0,0);
 let original=std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("BarsDesktop/settings.json");
 if let Some(v)=std::fs::read(original).ok().and_then(|b|serde_json::from_slice(&b).ok()).filter(serde_json::Value::is_object){
 let (options,flags)=widgets::import(&v);
 for (menu,choice) in menus.iter().zip(options){SendMessageW(*menu,0x14e,choice,0);}
 for (button,value) in toggles.iter().zip([flags[0],flags[6],flags[7],flags[8],flags[9],flags[10],flags[11],flags[12]]){SendMessageW(*button,0xf1,value as usize,0);}
 SendMessageW(zone_picker,0x14e,world_clock::index(v["worldtimeMode"].as_str().unwrap_or("UTC")),0);
 SendMessageW(clock_toggle,0xf1,flags[5] as usize,0);
 island_options.idle_seconds=island::Options::import(&v).idle_seconds;
 update_island_controls(island::Options::import(&v));
 if !smoke {let _=island::Options::import(&v).save(&island_path);}
 SetWindowTextW(result,wide("Imported style, palette, sensitivity and visibility").as_ptr());
 }else{SetWindowTextW(result,wide("Could not read BarsDesktop settings").as_ptr());}
 }
 let new_island_options=island::Options{
     enabled:checked(island_toggle),
     clock:checked(island_clock),
     auto_hide:checked(island_auto),
     mode:island::Mode::from_index(SendMessageW(island_mode,0x147,0,0).max(0) as usize),
     idle_seconds:island_options.idle_seconds,
     calendar:checked(island_calendar),
     hardware:checked(island_hardware),
     timer:checked(island_timer),
     tasks:checked(island_tasks),
     water:checked(island_water),
 };
 if new_island_options!=island_options{
     island_options=new_island_options;
     island_failed=false;
     if !smoke && island_options.save(&island_path).is_err(){
         SetWindowTextW(result,wide("Could not save island preferences").as_ptr());
     }
 }
 island_tools.tick(Instant::now(),smoke,island_options.enabled&&island_options.water);
 if island_options.enabled {
     if !island_failed {
         let window=island.get_or_insert_with(island::Island::open);
         if let Some(window)=window {
             let elapsed=start.elapsed().as_millis();
             if smoke && island_smoke_stage==0 && elapsed>450 {
                 window.smoke_click();
                 island_smoke_stage=1;
             }
             let mut display_options=island_options;
             if smoke && island_smoke_stage>=19 {
                 display_options.auto_hide=true;
             }
             let drawn=window.tick(display_options,&island_media,&commands,&mut island_tools,smoke);
             if smoke{
                 match island_smoke_stage {
                     1 if elapsed>1100=>{
                         assert!(window.smoke_page(0));
                         window.smoke_wheel(-120);
                         island_smoke_stage=2;
                     }
                     2 if elapsed>1350=>{
                         assert!(window.smoke_page(1));
                         window.smoke_dot(2,6);
                         island_smoke_stage=3;
                     }
                     3 if elapsed>1650=>{
                         assert!(window.smoke_page(2));
                         window.smoke_wheel(-120);
                         island_smoke_stage=4;
                     }
                     4 if elapsed>1875=>{
                         assert!(window.smoke_page(3));
                         window.smoke_press(241,52);
                         island_smoke_stage=5;
                     }
                     5 if elapsed>2100=>{
                         assert!(island_tools.countdown().is_some());
                         window.smoke_press(318,101);
                         island_smoke_stage=6;
                     }
                     6 if elapsed>2375=>{
                         assert!(island_tools.editing());
                         island_tools.smoke_save("Finish the mix");
                         window.smoke_dot(4,6);
                         island_smoke_stage=7;
                     }
                     7 if elapsed>2650=>{
                         assert_eq!(island_tools.note(),"Finish the mix");
                         assert!(window.smoke_page(4));
                         window.smoke_press(319,28);
                         island_smoke_stage=8;
                     }
                     8 if elapsed>2900=>{
                         assert!(island_tools.editing());
                         island_tools.smoke_save("Check vocals");
                         island_smoke_stage=9;
                     }
                     9 if elapsed>3150=>{
                         assert_eq!(island_tools.tasks()[0].text,"Check vocals");
                         window.smoke_press(90,61);
                         island_smoke_stage=10;
                     }
                     10 if elapsed>3400=>{
                         assert!(island_tools.tasks()[0].done);
                         window.smoke_press(320,61);
                         island_smoke_stage=11;
                     }
                     11 if elapsed>3650=>{
                         assert!(island_tools.tasks().is_empty());
                         window.smoke_wheel(-120);
                         island_smoke_stage=12;
                     }
                     12 if elapsed>3900=>{
                         assert!(window.smoke_page(5));
                         window.smoke_press(63,100);
                         island_smoke_stage=13;
                     }
                     13 if elapsed>4150=>{
                         assert_eq!(island_tools.water().total(),250);
                         window.smoke_press(255,100);
                         island_smoke_stage=14;
                     }
                     14 if elapsed>4400=>{
                         assert!(island_tools.editing());
                         island_tools.smoke_save("1750");
                         window.smoke_press(97,135);
                         island_smoke_stage=15;
                     }
                     15 if elapsed>4650=>{
                         assert_eq!(island_tools.water().goal,1750);
                         assert_eq!(island_tools.water().reminder_minutes(),30);
                         window.smoke_press(143,100);
                         island_smoke_stage=16;
                     }
                     16 if elapsed>4900=>{
                         assert_eq!(island_tools.water().total(),0);
                         window.smoke_click();
                         island_smoke_stage=17;
                     }
                     17 if elapsed>5350=>{
                         assert!(window.smoke_compact());
                         island_smoke_stage=18;
                     }
                     18=>{
                         window.smoke_expire();
                         island_smoke_stage=19;
                     }
                     19=>{
                         assert!(window.smoke_hidden());
                         island_smoke_stage=20;
                     }
                     _=>{}
                 }
             }
             island_failed=!drawn;
         }else{island_failed=true;}
         if island_failed{
             island=None;
             SetWindowTextW(result,wide("Could not display Dynamic Island").as_ptr());
         }
     }
 }else{
     island=None;
     island_tools.close_editor();
 }
 gallery.update([toggles[0],toggles[1],toggles[2],toggles[3],clock_toggle,toggles[4],toggles[5],toggles[6],toggles[7]]);
 let selected=SendMessageW(zone_picker,0x147,0,0);
 if selected>=0 && selected as usize!=zone{
 zone=selected as usize;
 if !smoke{
 let _=std::fs::create_dir_all(path.parent().unwrap());
 let _=std::fs::write(&zone_path,world_clock::ZONES[zone].0);
 }
 redraw=Instant::now();
 }
 let current=toggles.map(checked);
 if current!=layout{
 layout=current;
 for (h,on) in [w,text_windows[0],text_windows[1],text_windows[2],text_windows[3],text_windows[4],text_windows[5],player].into_iter().zip(layout){ShowWindow(h,if on{4}else{0});}
 if !smoke{
 let _=std::fs::create_dir_all(path.parent().unwrap());
 let _=std::fs::write(&layout_path,serde_json::to_vec(&layout).unwrap());
 }
 redraw=Instant::now();
 }
 if redraw<=Instant::now()&&layout[1..].contains(&true){
 redraw=Instant::now()+Duration::from_secs(1);
 let mut time=[0u16;8];GetLocalTime(time.as_mut_ptr());
 let calendar=widgets::calendar(time[0],time[1],time[3],time[2]);
 let day=widgets::progress(time[4],time[5]);
 let system=if layout[4]{monitor.read()}else{String::new()};
 let disk=if layout[5]{
 let lines=system_widgets::disk_space();
 // Rotate sets of five so the widget fits on a smaller desktop.
 let page=(start.elapsed().as_secs() as usize/5)%lines.len().div_ceil(5);
 lines[page*5..(page*5+5).min(lines.len())].join("\n")
 }else{String::new()};
 let world=if layout[6]{world_clock.get_or_insert_with(world_clock::WorldClock::new).read(zone)}else{String::new()};
 for (i,text) in [track_name.as_str(),day.as_str(),calendar.as_str(),system.as_str(),disk.as_str(),world.as_str()].into_iter().enumerate(){
 if !layout[i+1]{continue;}
 let h=text_windows[i];let target=GetDC(h);
 let old_font=SelectObject(target,small_font);
 SetBkColor(target,0);SetTextColor(target,0xffffff);
 let height=match i{2=>225,3=>64,4=>155,_=>44};
 FillRect(target,&Rect(0,0,620,height),black);
 let value=wide(text);
 DrawTextW(target,value.as_ptr(),-1,&mut Rect(0,0,620,height),if i>=2{0x805}else{0x8825});
 
 SelectObject(target,old_font);ReleaseDC(h,target);
 }
 }
 let enabled=checked(clock_toggle);
 if enabled!=visible{
 visible=enabled;
 ShowWindow(clock,if visible{4}else{0});
 last_second=99;
 if !smoke{
 let _=std::fs::create_dir_all(path.parent().unwrap());
 let _=std::fs::write(&clock_path,if visible{"on"}else{"off"});
 }
 }
 if visible{
 let mut time=[0u16;8];
 GetLocalTime(time.as_mut_ptr());
 if time[6]!=last_second{
 last_second=time[6];
 let label=wide(&format!("{:02}:{:02}:{:02}",time[4],time[5],time[6]));
 let clock_dc=GetDC(clock);
 let previous=SelectObject(clock_dc,font);
 SetBkColor(clock_dc,0);
 SetTextColor(clock_dc,0xffffff);
 FillRect(clock_dc,&Rect(0,0,360,92),black);
 TextOutW(clock_dc,36,0,label.as_ptr(),8);
 if smoke{let painted=(0..360).any(|x|GetPixel(clock_dc,x,42)!=0);std::fs::write("clock-check.txt",painted.to_string()).unwrap();} SelectObject(clock_dc,previous);
 ReleaseDC(clock,clock_dc);
 }
 }
 let paused=checked(pause);
 let text=if paused{"Paused"}else if count==0{"Waiting for Windows audio"}else if at.elapsed().as_millis()>250||data.iter().all(|v|*v<0.01){"Listening for music"}else{"System audio active"};
 if last_status!=text{SetWindowTextW(status,wide(text).as_ptr());last_status=text;}

 if smoke{
 let step=(start.elapsed().as_millis()/400) as usize;
 for (menu,value) in menus.iter().zip([step%9,step%6,step%5]){SendMessageW(*menu,0x14e,value,0);}
 }
 let choices=menus.map(|menu|SendMessageW(menu,0x147,0,0).max(0) as usize);
 let [mode,theme,gain]=choices;
 if choices!=saved{
 if theme!=saved[1]{
 for (i,brush) in brushes.iter_mut().enumerate(){DeleteObject(*brush);*brush=CreateSolidBrush(palette(theme,i));}
 }
 if !smoke{
 let _=std::fs::create_dir_all(path.parent().unwrap());
 let _=std::fs::write(&path,format!("{mode} {theme} {gain}"));
 }
 saved=choices;
 }
 if paused||!layout[0]{std::thread::sleep(Duration::from_millis(60));continue;}
 let sensitivity=[0.5,0.75,1.,1.5,2.][gain];
 let active=at.elapsed().as_millis()<150;
 FillRect(back,&Rect(0,0,720,150),black);
 for i in 0..N{
 let target=if active{(data[i]*sensitivity).min(1.)}else{0.};
 levels[i]=target.max(levels[i]*0.9);
 peaks[i]=levels[i].max(peaks[i]-0.009);
 }
 if count!=last_frame{
 history.rotate_right(1);history[0]=levels;last_frame=count;
 }
 if mode<=2||mode==7{
 for i in 0..N{
 let x=i as i32*15;
 let height=(levels[i]*70.) as i32;
 let (top,bottom)=if mode==1{(73-height,77+height)}else{(145-height*2,149)};
 if mode==2||mode==7{
 for y in (top..bottom).step_by(8){FillRect(back,&Rect(x,y,x+10,(y+5).min(bottom)),brushes[i]);}
 if mode==7{let y=143-(peaks[i]*140.) as i32;FillRect(back,&Rect(x,y,x+10,y+3),brushes[47]);}
 }else{FillRect(back,&Rect(x,top,x+10,bottom),brushes[i]);}
 }
 }else if mode==3{
 for i in 0..N{
 let angle=std::f32::consts::TAU*i as f32/N as f32;
 for r in 30..=32+(levels[i]*39.) as i32{
 let x=360+(angle.cos()*r as f32) as i32;
 let y=75+(angle.sin()*r as f32) as i32;
 FillRect(back,&Rect(x-1,y-1,x+2,y+2),brushes[i]);}
 }
 }else{
 let rows=if mode==6||mode==8{24}else{1};
 for row in (0..rows).rev(){
 let pen=CreatePen(0,if rows==1{2}else{1},palette(theme,47-row*2));
 let prev=SelectObject(back,pen);
 let points=if rows==1{720}else{N};
 for j in 0..points{
 let amp=if active{65.*sensitivity}else{0.};
 let (x,y)=match mode{
 4=>(j as i32,75-(wave[j]*amp) as i32),
 5=>(360+(wave[j]*amp*3.) as i32,75-(wave[j+24]*amp) as i32),
 6=>(j as i32*15,148-row as i32*5-(history[row][j]*33.) as i32),
 _=>{let spread=1.-row as f32/36.;let edge=(j as f32/23.5-1.).abs();
 (360+((j as f32-23.5)*15.*spread) as i32,148-row as i32*4-(history[row][j]*edge*50.) as i32)}
 };
 if j==0{MoveToEx(back,x,y,0);}else{LineTo(back,x,y);}
 }
 SelectObject(back,prev);DeleteObject(pen);
 }
 }
 if smoke&&visited&(1<<mode)==0{
 for y in 0..150{
 if (0..720).step_by(3).any(|x|GetPixel(back,x,y)!=0){visited|=1<<mode;break;}
 }
 }
 BitBlt(dc,0,0,720,150,back,0,0,0x00cc0020);
 std::thread::sleep(Duration::from_millis(16));
 }
 SelectObject(back,old);
 DeleteObject(bmp);DeleteDC(back);ReleaseDC(w,dc);
 for b in brushes{DeleteObject(b);}
 if smoke{std::fs::write("modes.txt",visited.to_string()).unwrap();}
 if smoke{assert_eq!(island_smoke_stage,20);}
 drop(island);
 let previous=SendMessageW(cover,0x172,0,0);
 if previous!=0&&previous!=cover_bitmap{DeleteObject(previous);}
 if cover_bitmap!=0{DeleteObject(cover_bitmap);}
 DestroyWindow(player);
 DeleteObject(title_font);
 DeleteObject(artist_font);
 for h in text_windows{DestroyWindow(h);}DeleteObject(small_font);
 DestroyWindow(clock);DeleteObject(font);
 DeleteObject(black);DestroyWindow(w);
 }
 drop(stream);
 if smoke{std::fs::write("frames.txt",shared.lock().unwrap().2.to_string()).unwrap();}
}
#[cfg(test)]
mod tests{
 #[test]fn preferences(){assert_eq!(super::parse_settings("8 4 3"),[8,4,3]);assert_eq!(super::parse_settings("9 x 999"),[0,0,2]);}
 #[test]fn colors(){for t in 0..6{assert_ne!(super::palette(t,0),super::palette(t,47));}}
 use super::*;
 #[test]fn silence(){assert_eq!(bands(&[0.;1024],48000.),[0.;N]);}
 #[test]fn tone(){let pcm:[f32;1024]=std::array::from_fn(|i|(std::f32::consts::TAU*1000.*i as f32/48000.).sin()*0.1);
 let b=bands(&pcm,48000.);assert!(b[25]>b[0]&&b[25]>b[47]);}
}





