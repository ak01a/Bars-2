use super::*;
use std::{cell::Cell, ptr, sync::mpsc::Sender};

const WIDTH: i32 = 400;
const HEIGHT: i32 = 194;
const COMPACT: (i32, i32) = (246, 42);
const CHROMA_KEY: u32 = 0x00ff00ff;
const SURFACE: u32 = 0x00161413;
const INK: u32 = 0x00f8f5f3;
const MUTED: u32 = 0x00b7aba6;
const ACCENT: u32 = 0x00ff937f;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {x: i32, y: i32}

#[repr(C)]
struct WindowClass {
    style:u32,
    procedure:unsafe extern "system" fn(Handle,u32,usize,isize)->isize,
    class_extra:i32,
    window_extra:i32,
    module:Handle,
    icon:Handle,
    cursor:Handle,
    background:Handle,
    menu:*const u16,
    name:*const u16,
}

#[link(name="user32")]
unsafe extern "system" {
    fn RegisterClassW(class:*const WindowClass)->u16;
    fn DefWindowProcW(hwnd:Handle,msg:u32,wparam:usize,lparam:isize)->isize;
    fn LoadCursorW(instance:Handle,name:*const u16)->Handle;
    fn GetCursorPos(point:*mut Point)->i32;
    fn UpdateLayeredWindow(hwnd:Handle,screen:Handle,point:*const Point,size:*const Point,
        buffer:Handle,source:*const Point,key:u32,blend:*const u8,flags:u32)->i32;
    fn SystemParametersInfoW(action:u32,param:u32,out:*mut Rect,flags:u32)->i32;
}
#[link(name="kernel32")]
unsafe extern "system" {fn GetModuleHandleW(name:*const u16)->Handle;}
#[link(name="gdi32")]
unsafe extern "system" {
    fn CreateRoundRectRgn(left:i32,top:i32,right:i32,bottom:i32,width:i32,height:i32)->Handle;
    fn FillRgn(dc:Handle,region:Handle,brush:Handle)->i32;
    fn SelectClipRgn(dc:Handle,region:Handle)->i32;
    fn SetBkMode(dc:Handle,mode:i32)->i32;
}

thread_local! {
    static CLICK: Cell<Option<Point>> = const {Cell::new(None)};
    static WHEEL: Cell<i32> = const {Cell::new(0)};
}

unsafe extern "system" fn procedure(hwnd:Handle,msg:u32,wparam:usize,lparam:isize)->isize {
    match msg {
        0x21 => 3, // Keep the active player focused.
        0x20a => {
            let delta=(wparam>>16) as i16 as i32;
            WHEEL.set(WHEEL.get().saturating_add(delta));
            0
        }
        0x202 => {
            CLICK.set(Some(Point{x:lparam as i16 as i32,y:(lparam>>16) as i16 as i32}));
            0
        }
        _ => unsafe{DefWindowProcW(hwnd,msg,wparam,lparam)}
    }
}

#[derive(Clone,Copy,Default,PartialEq,Eq)]
pub enum Mode {#[default] Hover, Click, Fixed}

impl Mode {
    pub fn index(self)->usize{match self{Self::Hover=>0,Self::Click=>1,Self::Fixed=>2}}
    pub fn from_index(index:usize)->Self{match index{1=>Self::Click,2=>Self::Fixed,_=>Self::Hover}}
}

#[derive(Clone,Copy,PartialEq,Eq)]
pub struct Options {
    pub enabled: bool,
    pub mode: Mode,
    pub auto_hide: bool,
    pub clock: bool,
    pub idle_seconds: u64,
    pub calendar: bool,
    pub hardware: bool,
    pub timer: bool,
    pub tasks: bool,
    pub water: bool,
}

impl Options {
    pub fn import(value:&serde_json::Value)->Self {
        let mode=match value["islandMode"].as_str(){Some("click")=>Mode::Click,Some("fixed")=>Mode::Fixed,_=>Mode::Hover};
        Self{
            enabled:value["islandEnabled"].as_bool().unwrap_or(false),
            mode,
            auto_hide:value["islandAutoHide"].as_bool().unwrap_or(false),
            clock:value["islandShowClock"].as_bool().unwrap_or(true),
            calendar:value["islandCalendar"].as_bool().unwrap_or(false),
            hardware:value["islandStats"].as_bool().unwrap_or(false),
            timer:value["islandTimer"].as_bool().unwrap_or(false),
            tasks:value["islandTasks"].as_bool().unwrap_or(false),
            water:value["islandWater"].as_bool().unwrap_or(false),
            idle_seconds:value["islandTimeout"].as_u64().unwrap_or(5).clamp(2,30),
        }
    }

    pub fn save(self,path:&std::path::Path)->std::io::Result<()> {
        let value=serde_json::json!({
            "islandEnabled":self.enabled,"islandMode":(["hover","click","fixed"][self.mode.index()]),
            "islandCalendar":self.calendar,"islandStats":self.hardware,
            "islandTimer":self.timer,"islandTasks":self.tasks,"islandWater":self.water,
            "islandAutoHide":self.auto_hide,"islandShowClock":self.clock,"islandTimeout":self.idle_seconds
        });
        if let Some(directory)=path.parent(){std::fs::create_dir_all(directory)?;}
        std::fs::write(path,value.to_string())
    }
}

#[derive(Default)]
pub struct Media {
    pub title:String,
    pub artist:String,
    pub timeline:media::Timeline,
    pub bitmap:Handle,
    pub revision:u64,
}

#[derive(Debug,PartialEq,Eq)]
enum Action { Toggle, Transport(usize), Seek(i64), Ignore, StartTimer, ResetTimer, Edit(productivity::Edit), Task(usize,bool), TaskPage(i32), Water(productivity::WaterChange) }

fn click_at(expanded:bool,point:Point,timeline:media::Timeline)->Action {
    if !expanded {return Action::Toggle;}
    if (24..=376).contains(&point.x) && (91..128).contains(&point.y) {
        return if timeline.seekable {Action::Seek(i64::from(point.x-24)*1000/352)}else{Action::Ignore};
    }
    if (136..181).contains(&point.y) && (113..287).contains(&point.x) {
        let index=((point.x-113)/58) as usize;
        return if timeline.controls[index]{Action::Transport(index)}else{Action::Ignore};
    }
    Action::Toggle
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Page {#[default] Music, Calendar, Hardware, Tools, Tasks, Water}

fn pages(options:Options)->impl Iterator<Item=Page>{
    [Some(Page::Music),options.calendar.then_some(Page::Calendar),options.hardware.then_some(Page::Hardware),
      options.timer.then_some(Page::Tools),options.tasks.then_some(Page::Tasks),options.water.then_some(Page::Water)].into_iter().flatten()
}

struct HardwareView {
    monitor: system_widgets::Monitor,
    readings: Option<system_widgets::Hardware>,
    next_sample: Instant,
    revision:u64,
}

#[derive(PartialEq, Eq)]
struct Frame {
    position:[i32;2],
    size:[i32;2],
    media_revision:u64,
    date:[u16;6],
    options:Options,
    page:Page,
    hardware_revision:u64,
    productivity_revision:u64,
    water_hour:Option<usize>,
    task_page:usize,
}

pub struct Island {
    hwnd: Handle,
    buffer:Handle,
    bitmap:Handle,
    original_bitmap:Handle,
    title_font:Handle,
    body_font:Handle,
    small_font:Handle,
    expanded:bool,
    pinned:bool,
    progress:f64,
    shown:bool,
    last_active:Instant,
    frame_time:Instant,
    last_frame:Option<Frame>,
    page:Page,
    wheel_remainder:i32,
    hardware:Option<HardwareView>,
    task_page:usize,
}

impl Island {
    pub fn open()->Option<Self>{
        let now=Instant::now();
        unsafe {
            let module=GetModuleHandleW(ptr::null());
            let name=wide("BarsNativeIsland");
            let class=WindowClass{style:0,procedure,class_extra:0,window_extra:0,module,
                icon:0,cursor:LoadCursorW(0,32649 as *const u16),background:0,menu:ptr::null(),name:name.as_ptr()};
            RegisterClassW(&class);
            let hwnd=CreateWindowExW(0x08080088,name.as_ptr(),wide("Bars Dynamic Island").as_ptr(),
                0x80000000,0,0,WIDTH,HEIGHT,0,0,module,0);
            if hwnd==0{return None;}
            let screen=GetDC(0);
            let buffer=CreateCompatibleDC(screen);
            let bitmap=CreateCompatibleBitmap(screen,WIDTH,HEIGHT);
            ReleaseDC(0,screen);
            if buffer==0||bitmap==0{
                if buffer!=0 {DeleteDC(buffer);}
                if bitmap!=0 {DeleteObject(bitmap);}
                DestroyWindow(hwnd);
                return None;
            }
            let original_bitmap=SelectObject(buffer,bitmap);
            let font=|size:i32,weight:i32|CreateFontW(-size,0,0,0,weight,0,0,0,1,0,0,3,0,wide("Segoe UI").as_ptr());
            CLICK.set(None);
            WHEEL.set(0);
            Some(Self{hwnd,buffer,bitmap,original_bitmap,title_font:font(18,600),
                body_font:font(15,500),small_font:font(12,400),expanded:false,pinned:false,progress:0.,
                shown:false,last_active:now,frame_time:now,last_frame:None,page:Page::Music,wheel_remainder:0,hardware:None,task_page:0})
        }
    }

    pub fn tick(&mut self,options:Options,media:&Media,commands:&Sender<media::Command>,tools:&mut productivity::Productivity,smoke:bool)->bool {
        let now=Instant::now();
        let pressed=CLICK.take();
        let wheel=WHEEL.take();
        let active_pages=pages(options).count();
        let task_pages=tools.tasks().len().div_ceil(TASKS_PER_PAGE).max(1);
        self.task_page=self.task_page.min(task_pages-1);
        if !pages(options).any(|page|page==self.page){self.page=Page::Music;}
        let interactive=self.expanded&&self.progress>=0.95;
        if interactive&&active_pages>1&&wheel!=0{
            self.wheel_remainder=self.wheel_remainder.saturating_add(wheel);
            let steps=self.wheel_remainder/120;
            self.wheel_remainder%=120;
            let current=pages(options).position(|page|page==self.page).unwrap_or(0) as i32;
            self.page=pages(options).nth((current-steps).rem_euclid(active_pages as i32) as usize).unwrap_or_default();
            self.last_active=now;
        }else if !interactive{self.wheel_remainder=0;}
        if let Some(point)=pressed {
            let dot=(interactive&&active_pages>1&&(378..400).contains(&point.x))
                .then(||page_dot(point.y,active_pages)).flatten()
                .and_then(|index|pages(options).nth(index));
            if let Some(page)=dot {
                self.page=page;
            }else if options.mode!=Mode::Fixed||self.expanded {
                let action=if !interactive {Action::Toggle} else {
                    match self.page {
                        Page::Music=>click_at(true,point,media.timeline),
                        Page::Tools=>tool_click(point),
                        Page::Tasks=>task_click(point,self.task_page,tools.tasks().len()),
                        Page::Water=>water_click(point),
                        _=>Action::Toggle,
                    }
                };
                match action {
                    Action::Toggle => {
                        self.expanded=!self.expanded;
                        self.pinned=self.expanded;
                    }
                    Action::Transport(index) if !smoke => {let _=commands.send(media::Command::Transport(index));}
                    Action::Seek(step) if !smoke => {let _=commands.send(media::Command::Seek(step));}
                    Action::StartTimer=>tools.start(now),
                    Action::ResetTimer=>tools.reset(),
                    Action::Edit(kind)=>tools.edit(kind),
                    Action::Task(index,remove)=>tools.change_task(index,remove),
                    Action::Water(action)=>tools.change_water(action),
                    Action::TaskPage(delta)=>{
                        self.task_page=(self.task_page as i32+delta).clamp(0,task_pages as i32-1) as usize;
                    }
                    _=>{}
                }
            }
            self.last_active=now;
        }
        let mut area=Rect(0,0,unsafe{GetSystemMetrics(0)},0);
        unsafe {SystemParametersInfoW(0x30,0,&mut area,0);}
        let mut pointer=Point::default();
        let have_cursor=!smoke&&unsafe{GetCursorPos(&mut pointer)}!=0;
        let center=area.0+(area.2-area.0)/2;
        let top=area.1+6;
        let hover_width=if self.expanded||self.progress>0. {WIDTH}else{COMPACT.0};
        let hovered=have_cursor&&(center-hover_width/2..center+hover_width/2).contains(&pointer.x)
            &&(top..top+if self.expanded||self.progress>0.{HEIGHT}else{COMPACT.1}).contains(&pointer.y);
        let reveal=have_cursor&&(center-COMPACT.0/2..center+COMPACT.0/2).contains(&pointer.x)
            && (area.1..top+2).contains(&pointer.y);
        if (hovered&&self.shown)||reveal||tools.editing() {self.last_active=now;}
        if options.mode==Mode::Fixed{self.expanded=true;}
        if options.mode==Mode::Hover&&!self.pinned&&self.shown&&pressed.is_none() {self.expanded=hovered||tools.editing();}
        let visible=!options.auto_hide||now.duration_since(self.last_active).as_secs()<options.idle_seconds
            ||(options.water&&tools.water_notice());
        let elapsed=now.duration_since(self.frame_time).as_secs_f64();
        self.frame_time=now;
        if !visible {
            if self.shown{unsafe{ShowWindow(self.hwnd,0);}}
            self.shown=false;
            self.last_frame=None;
            self.progress=0.;
            self.pinned=false;
            self.expanded=false;
            self.hardware=None;
            return true;
        }
        let delta=elapsed/0.20;
        self.progress=(self.progress+if self.expanded{delta}else{-delta}).clamp(0.,1.);
        let eased=self.progress*self.progress*(3.-2.*self.progress);
        let width=COMPACT.0+((WIDTH-COMPACT.0) as f64*eased).round() as i32;
        let height=COMPACT.1+((HEIGHT-COMPACT.1) as f64*eased).round() as i32;
        let at=Point{x:center-width/2,y:top};
        if self.expanded&&self.page==Page::Hardware {
            let view=self.hardware.get_or_insert_with(||HardwareView{
                monitor:system_widgets::Monitor::new(),readings:None,next_sample:now,revision:0
            });
            if now>=view.next_sample{
                view.readings=Some(view.monitor.sample());
                view.next_sample=now+Duration::from_secs(1);
                view.revision=view.revision.wrapping_add(1);
            }
        }else if height<160||self.page!=Page::Hardware {
            self.hardware=None;
        }
        let mut clock=[0u16;8];
        if options.clock||self.page==Page::Calendar{unsafe{GetLocalTime(clock.as_mut_ptr());}}
        let water_hour=(self.page==Page::Water&&have_cursor&&height>=160)
            .then(||history_hour(Point{x:pointer.x-at.x,y:pointer.y-at.y})).flatten();
        let frame=Frame{
            position:[at.x,at.y],size:[width,height],media_revision:media.revision,
            date:[clock[0],clock[1],clock[2],clock[3],clock[4],clock[5]],options,page:self.page,
            hardware_revision:self.hardware.as_ref().map_or(0,|view|view.revision),
            productivity_revision:tools.revision,task_page:self.task_page,water_hour,
        };
        if self.last_frame.as_ref()==Some(&frame){return true;}
        if !self.paint(at,width,height,media,clock,options,tools,water_hour) {
            return false;
        }
        self.last_frame=Some(frame);
        if !self.shown {
            unsafe{ShowWindow(self.hwnd,4);}
            self.shown=true;
        }
        true
    }

    pub fn smoke_expire(&mut self){
        self.last_active=Instant::now()-Duration::from_secs(31);
    }

    pub fn smoke_hidden(&self)->bool{
        !self.shown&&self.last_frame.is_none()
    }

    pub fn smoke_click(&self){
        unsafe{SendMessageW(self.hwnd,0x202,0,20|(16<<16));}
    }

    pub fn smoke_wheel(&self,delta:i16){
        unsafe{SendMessageW(self.hwnd,0x20a,(delta as u16 as usize)<<16,0);}
    }

    pub fn smoke_press(&self,x:i32,y:i32){
        unsafe{SendMessageW(self.hwnd,0x202,0,x as isize|((y as isize)<<16));}
    }

    pub fn smoke_dot(&self,index:usize,count:usize){
        unsafe{SendMessageW(self.hwnd,0x202,0,389|((dot_y(index,count) as isize)<<16));}
    }

    pub fn smoke_page(&self,expected:usize)->bool{
        self.smoke_expanded() && match expected{
            1=>self.page==Page::Calendar,
            3=>self.page==Page::Tools,
            4=>self.page==Page::Tasks,
            5=>self.page==Page::Water,
            2=>self.page==Page::Hardware&&self.hardware.as_ref().is_some_and(|view|view.readings.is_some()),
            _=>self.page==Page::Music,
        }
    }

    pub fn smoke_expanded(&self)->bool{
        self.shown&&self.expanded&&self.progress==1.
    }

    pub fn smoke_compact(&self)->bool{
        self.shown&&!self.expanded&&self.progress==0.
    }

    fn paint(&self,at:Point,width:i32,height:i32,media:&Media,clock:[u16;8],options:Options,tools:&productivity::Productivity,water_hour:Option<usize>)->bool {
        unsafe{
            let buffer=self.buffer;
            let background=CreateSolidBrush(CHROMA_KEY);
            SelectClipRgn(buffer,0);
            FillRect(buffer,&Rect(0,0,width,height),background);
            DeleteObject(background);
            let radius=height.min(68);
            let region=CreateRoundRectRgn(0,0,width,height,radius,radius);
            let surface=CreateSolidBrush(SURFACE);
            FillRgn(buffer,region,surface);
            SelectClipRgn(buffer,region);
            DeleteObject(surface);
            DeleteObject(region);
            SetBkMode(buffer,1);
            if height>=160 && self.page==Page::Calendar{
                self.calendar(clock);
            }else if height>=160 && self.page==Page::Hardware{
                self.hardware_cards();
            }else if height>=160 && self.page==Page::Tools{
                self.tools_page(tools);
            }else if height>=160 && self.page==Page::Tasks{
                self.tasks_page(tools);
            }else if height>=160 && self.page==Page::Water{
                self.water_page(tools,water_hour);
            }else if height>=160 {
                let title=if media.title.is_empty(){"Nothing playing"}else{&media.title};
                self.cover(24,21,if media.bitmap!=0{media.bitmap}else{0},56);
                self.text(title,Rect(96,23,width-26,47),self.title_font,INK,false);
                self.text(&media.artist,Rect(96,49,width-26,72),self.body_font,MUTED,false);
                self.bar(Rect(24,104,width-24,108),0x0047413d);
                let timeline=media.timeline;
                if timeline.duration>0 {
                    let fill=((width-48) as f64*timeline.position as f64/timeline.duration as f64).round() as i32;
                    self.bar(Rect(24,104,24+fill.clamp(0,width-48),108),ACCENT);
                    self.text(&timestamp(timeline.position),Rect(24,112,86,130),self.small_font,MUTED,false);
                    self.text(&format!("-{}",timestamp(timeline.duration-timeline.position)),Rect(width-78,112,width-24,130),self.small_font,MUTED,true);
                }
                for (i,label) in ["◀◀",if timeline.playing{"Ⅱ"}else{"▶"},"▶▶"].iter().enumerate(){
                    let x=113+i as i32*58;
                    self.text(label,Rect(x,136,x+58,177),self.title_font,if timeline.controls[i]{INK}else{0x00605855},true);
                }
            }else if options.water && tools.water_notice(){
                self.text("Water break",Rect(16,0,width-16,42),self.body_font,ACCENT,true);
            }else{
                let countdown=options.timer.then(||tools.countdown()).flatten();
                let time_width=if countdown.is_some(){88}else{60};
                let clock=countdown.or_else(||options.clock.then(||format!("{:02}:{:02}",clock[4],clock[5])));
                let has_track=!media.title.is_empty()&&!media.title.starts_with("No active");
                let time_left=if clock.is_some(){width-time_width-8}else{width-14};
                if has_track{
                    self.cover(13,8,media.bitmap,25);
                    self.text(&media.title,Rect(49,0,time_left,42),self.body_font,INK,false);
                    if let Some(clock)=clock{self.text(&clock,Rect(width-time_width,0,width-12,42),self.body_font,INK,true);}
                }else{
                    self.text(clock.as_deref().unwrap_or("Bars"),Rect(16,0,width-16,42),self.body_font,INK,true);
                }
            }
            if height>=188 && pages(options).count()>1 {
                let count=pages(options).count();
                for (index,page) in pages(options).enumerate(){
                    let y=dot_y(index,count);
                    self.rounded(Rect(386,y-2,391,y+3),5,if page==self.page{INK}else{0x00625d59});
                }
            }
            SelectClipRgn(buffer,0);
            UpdateLayeredWindow(self.hwnd,0,&at,&Point{x:width,y:height},buffer,&Point::default(),CHROMA_KEY,ptr::null(),1)!=0
        }
    }

    unsafe fn tools_page(&self,tools:&productivity::Productivity){
        let elapsed=tools.countdown().unwrap_or_else(||format!("{} min",tools.minutes()));
        unsafe{
            self.text("Focus timer",Rect(23,15,155,35),self.small_font,MUTED,false);
            self.text(&elapsed,Rect(23,40,128,70),self.title_font,INK,false);
            self.button("Minutes",Rect(131,41,209,69));
            self.button("Start",Rect(214,41,284,69));
            self.button("Reset",Rect(290,41,365,69));
            self.rounded(Rect(23,83,365,171),12,0x00262422);
            self.text("Quick note",Rect(34,87,257,109),self.body_font,INK,false);
            self.button("Edit note",Rect(278,89,354,114));
            let note=if tools.note().trim().is_empty(){"Add a note"}else{tools.note()};
            let mut note_area=Rect(34,117,351,160);
            let font=SelectObject(self.buffer,self.small_font);
            SetTextColor(self.buffer,MUTED);
            DrawTextW(self.buffer,wide(note).as_ptr(),-1,&mut note_area,0x0810);
            SelectObject(self.buffer,font);
            self.text(&tools.status,Rect(24,171,362,188),self.small_font,ACCENT,false);
        }
    }

    unsafe fn tasks_page(&self,tools:&productivity::Productivity){
        let tasks=tools.tasks();
        let pages=tasks.len().div_ceil(TASKS_PER_PAGE).max(1);
        let first=self.task_page*TASKS_PER_PAGE;
        unsafe{
            self.text("To-do",Rect(23,14,251,41),self.title_font,INK,false);
            self.button("Add task",Rect(275,15,365,42));
            if tasks.is_empty(){
                self.text("No tasks yet",Rect(24,55,366,127),self.body_font,MUTED,true);
            }
            for (row,task) in tasks.iter().skip(first).take(TASKS_PER_PAGE).enumerate(){
                let y=49+row as i32*31;
                self.rounded(Rect(23,y,365,y+28),8,0x00262422);
                self.text(if task.done{"[x]"}else{"[ ]"},Rect(31,y,55,y+28),self.body_font,ACCENT,true);
                self.text(&task.text,Rect(60,y,270,y+28),self.body_font,if task.done{MUTED}else{INK},false);
                self.button("Remove",Rect(287,y+2,362,y+26));
            }
            if pages>1 {
                self.button("Previous",Rect(23,149,105,175));
                self.text(&format!("{} / {pages}",self.task_page+1),Rect(112,149,259,175),self.small_font,MUTED,true);
                self.button("Next",Rect(283,149,365,175));
            }
            self.text(&tools.status,Rect(24,175,362,192),self.small_font,ACCENT,false);
        }
    }

    unsafe fn water_page(&self,tools:&productivity::Productivity,selected_hour:Option<usize>){
        let water=tools.water();
        let total=water.total();
        let goal=water.goal;
        let width=(u64::from(total)*342/u64::from(goal)).min(342) as i32;
        let counts=water.hourly_counts();
        let hovered=selected_hour.map(|hour|format!("{hour:02}:00    {} ml",u32::from(counts[hour])*water::GLASS_ML));
        let footer=if !tools.status.is_empty(){tools.status.as_str()}
            else if tools.water_notice(){"Water break"}
            else if let Some(detail)=&hovered{detail}
            else if total>=goal{"Daily goal reached"}
            else{"Today's intake by hour"};
        unsafe{
            self.text("Water reminder",Rect(23,14,365,34),self.body_font,INK,false);
            self.text(&format!("{total} / {goal} ml today"),Rect(23,35,365,66),self.title_font,INK,false);
            self.rounded(Rect(23,71,365,76),5,0x0047413d);
            if width>0 {self.rounded(Rect(23,71,23+width,76),5,ACCENT);}
            self.button("+ 250 ml",Rect(23,86,104,114));
            self.button("Undo",Rect(110,86,172,114));
            self.button(&format!("Goal {goal} ml"),Rect(181,86,365,114));
            self.button(water.reminder_label(),Rect(23,122,172,148));
            for (hour,count) in counts.iter().enumerate() {
                let x=23+(hour as i32*342)/24;
                let height=(2+i32::from(*count)*4).min(19);
                self.rounded(Rect(x,169-height,x+10,169),4,if selected_hour==Some(hour){INK}else if *count>0{ACCENT}else{0x0047413d});
            }
            self.text(footer,Rect(23,170,365,188),self.small_font,MUTED,false);
        }
    }

    unsafe fn button(&self,label:&str,rect:Rect){
        unsafe{
            self.rounded(Rect(rect.0,rect.1,rect.2,rect.3),9,0x0036312e);
            self.text(label,rect,self.small_font,INK,true);
        }
    }

    unsafe fn calendar(&self,date:[u16;8]){
        let [year,month,weekday,today,..]=date;
        if !(1..=12).contains(&month)||today==0{return;}
        let (first,days)=widgets::month_grid(year,month,today,weekday);
        let weekdays=["Sunday","Monday","Tuesday","Wednesday","Thursday","Friday","Saturday"];
        unsafe{
            self.rounded(Rect(24,18,119,176),14,0x00262422);
            self.text(widgets::MONTHS[(month-1) as usize],Rect(28,24,115,45),self.body_font,ACCENT,true);
            self.text(&year.to_string(),Rect(28,43,115,63),self.small_font,MUTED,true);
            let day_font=CreateFontW(-55,0,0,0,700,0,0,0,1,0,0,3,0,wide("Segoe UI").as_ptr());
            self.text(&today.to_string(),Rect(28,66,115,133),day_font,INK,true);
            DeleteObject(day_font);
            self.text(weekdays[weekday as usize],Rect(28,145,115,164),self.small_font,MUTED,true);
            for (column,label) in ["S","M","T","W","T","F","S"].iter().enumerate(){
                let x=132+column as i32*33;
                self.text(label,Rect(x,20,x+31,41),self.small_font,MUTED,true);
            }
            for day in 1..=days{
                let pos=first+day-1;
                let x=132+(pos%7) as i32*33;
                let y=46+(pos/7) as i32*21;
                if day==today{self.rounded(Rect(x+5,y,x+26,y+21),21,ACCENT);}
                self.text(&day.to_string(),Rect(x,y,x+31,y+21),self.body_font,
                    if day==today{SURFACE}else{INK},true);
            }
        }
    }

    unsafe fn hardware_cards(&self){
        let Some(data)=self.hardware.as_ref().and_then(|view|view.readings.as_ref()) else{return;};
        let entries=[("CPU",&data.cpu),("Memory",&data.memory),("GPU",&data.gpu),
            ("Download",&data.download),("Upload",&data.upload),("Free RAM",&data.free_ram)];
        unsafe{
            for (index,(name,value)) in entries.iter().enumerate(){
                let x=25+(index%2) as i32*177;
                let y=17+(index/2) as i32*54;
                self.rounded(Rect(x,y,x+166,y+47),10,0x00262422);
                self.text(name,Rect(x+10,y+4,x+156,y+21),self.small_font,MUTED,false);
                self.text(value,Rect(x+10,y+20,x+156,y+43),self.title_font,INK,false);
            }
        }
    }

    unsafe fn rounded(&self,rect:Rect,radius:i32,color:u32){
        unsafe{
            let region=CreateRoundRectRgn(rect.0,rect.1,rect.2,rect.3,radius,radius);
            let brush=CreateSolidBrush(color);
            FillRgn(self.buffer,region,brush);
            DeleteObject(brush);
            DeleteObject(region);
        }
    }

    unsafe fn cover(&self,x:i32,y:i32,bitmap:Handle,size:i32) {
        unsafe {
            if bitmap==0 {
                self.bar(Rect(x,y,x+size,y+size),0x0041332f);
                self.text("♫",Rect(x,y,x+size,y+size),self.body_font,ACCENT,true);
                return;
            }
            let source=CreateCompatibleDC(self.buffer);
            if source==0{return;}
            let previous=SelectObject(source,bitmap);
            if previous!=0{
                let size_source=artwork::SIZE as i32;
                StretchBlt(self.buffer,x,y,size,size,source,0,0,size_source,size_source,0x00cc0020);
                SelectObject(source,previous);
            }
            DeleteDC(source);
        }
    }

    unsafe fn bar(&self,rect:Rect,color:u32){
        unsafe{
            let brush=CreateSolidBrush(color);
            FillRect(self.buffer,&rect,brush);
            DeleteObject(brush);
        }
    }

    unsafe fn text(&self,text:&str,mut rect:Rect,font:Handle,color:u32,center:bool){
        unsafe{
            let old=SelectObject(self.buffer,font);
            SetTextColor(self.buffer,color);
            DrawTextW(self.buffer,wide(text).as_ptr(),-1,&mut rect,0x8824|u32::from(center));
            SelectObject(self.buffer,old);
        }
    }
}

#[link(name="gdi32")]
unsafe extern "system" {
    fn StretchBlt(dst:Handle,x:i32,y:i32,w:i32,h:i32,src:Handle,sx:i32,sy:i32,sw:i32,sh:i32,op:u32)->i32;
}

impl Drop for Island {
    fn drop(&mut self){
        unsafe{
            DestroyWindow(self.hwnd);
            SelectObject(self.buffer,self.original_bitmap);
            for object in [self.bitmap,self.title_font,self.body_font,self.small_font]{DeleteObject(object);}
            DeleteDC(self.buffer);
        }
    }
}

const TASKS_PER_PAGE:usize=3;

fn tool_click(point:Point)->Action {
    let Point{x,y}=point;
    match (x,y){
        (131..=209,41..=69)=>Action::Edit(productivity::Edit::Minutes),
        (214..=284,41..=69)=>Action::StartTimer,
        (290..=365,41..=69)=>Action::ResetTimer,
        (278..=354,89..=114)=>Action::Edit(productivity::Edit::Note),
        (23..=365,40..=175)=>Action::Ignore,
        _=>Action::Toggle,
    }
}

fn task_click(point:Point,page:usize,count:usize)->Action {
    let Point{x,y}=point;
    match (x,y) {
        (275..=365,15..=42)=>Action::Edit(productivity::Edit::Task),
        (23..=365,49..=141)=>{
            let index=page*TASKS_PER_PAGE+((y-49)/31) as usize;
            if index<count{Action::Task(index,x>=287)}else{Action::Ignore}
        }
        (23..=105,149..=175)=>Action::TaskPage(-1),
        (283..=365,149..=175)=>Action::TaskPage(1),
        (23..=365,43..=175)=>Action::Ignore,
        _=>Action::Toggle,
    }
}

#[test]
fn routes_productivity_actions() {
    assert_eq!(history_hour(Point{x:26,y:161}),Some(0));
    assert_eq!(history_hour(Point{x:355,y:161}),Some(23));
    assert_eq!(history_hour(Point{x:390,y:161}),None);
    assert_eq!(tool_click(Point{x:240,y:52}),Action::StartTimer);
    assert_eq!(tool_click(Point{x:332,y:52}),Action::ResetTimer);
    assert_eq!(task_click(Point{x:320,y:67},1,6),Action::Task(3,true));
    assert_eq!(task_click(Point{x:60,y:98},0,6),Action::Task(1,false));
}

fn history_hour(point:Point)->Option<usize>{
    let Point{x,y}=point;
    if !(150..170).contains(&y){return None;}
    (0..24).find(|hour|{
        let start=23+(*hour as i32*342)/24;
        (start..start+10).contains(&x)
    })
}

fn water_click(point:Point)->Action {
    let Point{x,y}=point;
    match (x,y) {
        (23..=104,86..=114)=>Action::Water(productivity::WaterChange::Log),
        (110..=172,86..=114)=>Action::Water(productivity::WaterChange::Undo),
        (181..=365,86..=114)=>Action::Edit(productivity::Edit::WaterGoal),
        (23..=172,122..=148)=>Action::Water(productivity::WaterChange::Reminder),
        (23..=365,35..=175)=>Action::Ignore,
        _=>Action::Toggle,
    }
}

fn dot_y(index:usize,count:usize)->i32 {
    HEIGHT/2+(index as i32)*15-(count as i32-1)*15/2
}

fn page_dot(y:i32,count:usize)->Option<usize>{
    (0..count).find(|index|(y-dot_y(*index,count)).abs()<=7)
}

#[test]
fn routes_island_clicks() {
    let active=media::Timeline{seekable:true,controls:[false,true,true],..Default::default()};
    assert_eq!(click_at(false,Point{x:200,y:20},active),Action::Toggle);
    assert_eq!(click_at(true,Point{x:200,y:103},active),Action::Seek(500));
    assert_eq!(click_at(true,Point{x:200,y:156},active),Action::Transport(1));
    assert_eq!(click_at(true,Point{x:130,y:156},active),Action::Ignore);
}

#[test]
fn imports_existing_preferences() {
    let options=Options::import(&serde_json::json!({"islandEnabled":true,"islandMode":"click","islandShowClock":false,"islandTimeout":120}));
    assert!(options.enabled);
    assert!(options.mode==Mode::Click);
    assert!(!options.clock);
    assert_eq!(options.idle_seconds,30);
}

