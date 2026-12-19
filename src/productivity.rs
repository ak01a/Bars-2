use super::*;
use std::path::PathBuf;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowTextW(window: Handle, text: *mut u16, length: i32) -> i32;
    fn GetWindowTextLengthW(window: Handle) -> i32;
    fn SetFocus(window: Handle) -> Handle;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn MessageBeep(kind: u32) -> i32;
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Task {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Data {
    note: String,
    tasks: Vec<Task>,
    minutes: u64,
    water: water::Water,
}

impl Data {
    fn decode(value: &serde_json::Value) -> Self {
        let items = value["tasks"].as_array().into_iter().flatten();
        let tasks = items
            .take(1000)
            .filter_map(|item| {
                let text: String = item["text"].as_str()?.trim().chars().take(200).collect();
                (!text.is_empty()).then(|| Task {
                    text,
                    done: item["done"].as_bool().unwrap_or(false),
                })
            })
            .collect();
        Self {
            note: value["note"].as_str().unwrap_or_default().chars().take(6000).collect(),
            tasks,
            water: water::Water::decode(&value["water"]),
            minutes: value["minutes"].as_u64().unwrap_or(25).clamp(1, 1440),
        }
    }

    fn encode(&self) -> serde_json::Value {
        let tasks: Vec<_> = self.tasks.iter().map(|task| {
            serde_json::json!({"text": task.text, "done": task.done})
        }).collect();
        serde_json::json!({"note": self.note, "tasks": tasks, "minutes": self.minutes, "water": self.water.encode()})
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit { Note, Task, Minutes, WaterGoal }

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum WaterChange { Log, Undo, Reminder }

pub struct Productivity {
    path: Option<PathBuf>,
    data: Data,
    deadline: Option<Instant>,
    seconds: u64,
    finished: bool,
    water_due: Option<Instant>,
    water_notice_until: Option<Instant>,
    editor: Option<Editor>,
    pub revision: u64,
    pub status: String,
}

impl Productivity {
    pub fn load(path: Option<PathBuf>) -> Self {
        let raw = path.as_ref().and_then(|p| std::fs::read(p).ok())
            .and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
        Self {
            path, data: Data::decode(&raw), deadline: None, seconds: 0,
            finished: false, water_due: None, water_notice_until: None, editor: None, revision: 0, status: String::new(),
        }
    }

    pub fn note(&self) -> &str { &self.data.note }
    pub fn tasks(&self) -> &[Task] { &self.data.tasks }
    pub fn minutes(&self) -> u64 { self.data.minutes }

    pub fn water(&self) -> &water::Water { &self.data.water }

    pub fn water_notice(&self) -> bool { self.water_notice_until.is_some() }

    pub fn change_water(&mut self, action: WaterChange) {
        let (day,hour)=water::date_and_hour();
        let mut next=self.data.clone();
        next.water.switch_day(day);
        let result=match action {
            WaterChange::Log=>next.water.log_glass(hour),
            WaterChange::Undo=>{next.water.undo();Ok(())}
            WaterChange::Reminder=>{next.water.next_reminder();Ok(())}
        }.and_then(|_|self.save(next));
        match result {
            Ok(())=>{
                if action==WaterChange::Reminder{self.water_due=None;}
                self.water_notice_until=None;
                self.changed();
            }
            Err(error)=>{
                self.status=error.into();
                self.changed();
            }
        }
    }

    fn check_water(&mut self, now: Instant, enabled: bool, day: u32) -> bool {
        if self.data.water.switch_day(day){self.changed();}
        if self.water_notice_until.is_some_and(|end|now>=end){
            self.water_notice_until=None;
            self.changed();
        }
        let minutes=self.data.water.reminder_minutes();
        if !enabled || minutes==0 || self.data.water.total()>=self.data.water.goal {
            self.water_due=None;
            if self.water_notice_until.take().is_some(){self.changed();}
            return false;
        }
        let interval=Duration::from_secs(u64::from(minutes)*60);
        let due=self.water_due.get_or_insert(now+interval);
        if now<*due{return false;}
        *due=now+interval;
        self.water_notice_until=Some(now+Duration::from_secs(8));
        self.changed();
        true
    }

    pub fn countdown(&self) -> Option<String> {
        if self.deadline.is_some() {
            Some(format!("{}:{:02}", self.seconds / 60, self.seconds % 60))
        } else {
            self.finished.then(|| "Time's up".into())
        }
    }

    fn changed(&mut self) { self.revision = self.revision.wrapping_add(1); }

    pub fn start(&mut self, now: Instant) {
        self.seconds = self.data.minutes * 60;
        self.deadline = Some(now + Duration::from_secs(self.seconds));
        self.finished = false;
        self.changed();
    }

    pub fn reset(&mut self) {
        self.deadline = None;
        self.seconds = 0;
        self.finished = false;
        self.changed();
    }

    fn advance(&mut self, now: Instant) -> bool {
        let Some(deadline) = self.deadline else { return false; };
        let left = deadline.saturating_duration_since(now);
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() != 0);
        if seconds != self.seconds {
            self.seconds = seconds;
            self.changed();
        }
        if left.is_zero() {
            self.deadline = None;
            self.finished = true;
            return true;
        }
        false
    }

    fn save(&mut self, next: Data) -> Result<(), &'static str> {
        if self.data == next { return Ok(()); }
        if let Some(path) = &self.path {
            let pending = path.with_extension(format!("{}.tmp", std::process::id()));
            let write = || {
                if let Some(directory) = path.parent() { std::fs::create_dir_all(directory)?; }
                std::fs::write(&pending, next.encode().to_string())?;
                std::fs::rename(&pending, path)
            };
            if write().is_err() { return Err("Could not save changes. Try again."); }
        }
        self.data = next;
        self.status.clear();
        self.changed();
        Ok(())
    }

    fn submit(&mut self, edit: Edit, value: String) -> Result<(), &'static str> {
        let mut next = self.data.clone();
        match edit {
            Edit::Note => next.note = value.chars().take(6000).collect(),
            Edit::Task => {
                let text: String = value.trim().chars().take(200).collect();
                if text.is_empty() { return Err("Enter a task first."); }
                if next.tasks.len() >= 1000 { return Err("Remove a task before adding another."); }
                next.tasks.push(Task {text, done: false});
            }
            Edit::WaterGoal => {
                let goal=value.trim().parse::<u32>().map_err(|_|"Enter a goal from 250 to 10000 ml.")?;
                if !(250..=10_000).contains(&goal){return Err("Enter a goal from 250 to 10000 ml.");}
                next.water.goal=goal;
            }
            Edit::Minutes => {
                let minutes = value.trim().parse::<u64>().map_err(|_| "Enter 1 to 1440 minutes.")?;
                if !(1..=1440).contains(&minutes) { return Err("Enter 1 to 1440 minutes."); }
                next.minutes = minutes;
            }
        }
        self.save(next)
    }

    pub fn change_task(&mut self, index: usize, remove: bool) {
        let mut next = self.data.clone();
        let Some(task) = next.tasks.get_mut(index) else { return; };
        if remove { next.tasks.remove(index); } else { task.done = !task.done; }
        if let Err(error) = self.save(next) {
            self.status = error.into();
            self.changed();
        }
    }

    pub fn edit(&mut self, edit: Edit) {
        if let Some(editor) = self.editor.as_ref().filter(|editor| unsafe { IsWindow(editor.window) != 0 }) {
            unsafe { SetForegroundWindow(editor.window); }
            return;
        }
        self.editor = None;
        let initial = match edit {
            Edit::Note => self.data.note.clone(),
            Edit::Task => String::new(),
            Edit::Minutes => self.data.minutes.to_string(),
            Edit::WaterGoal => self.data.water.goal.to_string(),
        };
        self.editor = Editor::open(edit, &initial);
        if self.editor.is_none() {
            self.status = "Could not open editor.".into();
            self.changed();
        }
    }

    pub fn tick(&mut self, now: Instant, smoke: bool, water_enabled: bool) {
        let timer_finished=self.advance(now);
        let water_due=self.check_water(now,water_enabled,water::date_and_hour().0);
        if (timer_finished||water_due) && !smoke { unsafe { MessageBeep(0x40); } }
        let Some(editor) = self.editor.take() else { return; };
        if unsafe { IsWindow(editor.window) == 0 } || editor.pressed(editor.cancel) { return; }
        if editor.pressed(editor.save) {
            if let Err(error) = self.submit(editor.kind, editor.value()) {
                unsafe { SetWindowTextW(editor.status, wide(error).as_ptr()); }
            } else { return; }
        }
        self.editor = Some(editor);
    }

    pub fn editing(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| unsafe { IsWindow(editor.window) != 0 })
    }

    pub fn smoke_save(&self,text:&str) {
        if let Some(editor)=&self.editor {
            unsafe{
                SetWindowTextW(editor.input,wide(text).as_ptr());
                SendMessageW(editor.save,0xf1,1,0);
            }
        }
    }

    pub fn close_editor(&mut self) { self.editor = None; }
}

struct Editor {
    kind: Edit,
    window: Handle,
    input: Handle,
    save: Handle,
    cancel: Handle,
    status: Handle,
}

impl Editor {
    fn open(kind: Edit, initial: &str) -> Option<Self> {
        let (label, limit) = match kind {
            Edit::Note => ("Quick note", 6000),
            Edit::Task => ("Add task", 200),
            Edit::Minutes => ("Focus duration in minutes", 4),
            Edit::WaterGoal => ("Water goal in milliliters", 5),
        };
        let multiline = kind == Edit::Note;
        let field_height = if multiline { 100 } else { 28 };
        let bottom = 51 + field_height;
        unsafe {
            let window = CreateWindowExW(0x80, wide("STATIC").as_ptr(), wide(label).as_ptr(),
                0x80c80000, (GetSystemMetrics(0) - 388) / 2, 235, 388, bottom + 88, 0, 0, 0, 0);
            if window == 0 { return None; }
            let child = |class: &str, text: &str, x, y, w, h, style:u32, extended| {
                CreateWindowExW(extended, wide(class).as_ptr(), wide(text).as_ptr(),
                    0x50000000 | style, x, y, w, h, window, 0, 0, 0)
            };
            child("STATIC", label, 14, 10, 332, 20, 0, 0);
            let input = child("EDIT", initial, 14, 35, 342, field_height,
                if multiline { 0x210044 } else { 0x10080 }, 0x200);
            let save = child("BUTTON", if kind == Edit::Task { "Add" } else { "Save" },
                14, bottom, 80, 27, 0x11003, 0);
            let cancel = child("BUTTON", "Cancel", 100, bottom, 80, 27, 0x11003, 0);
            let status = child("STATIC", "", 14, bottom + 32, 342, 22, 0, 0);
            let editor = Self {kind, window, input, save, cancel, status};
            if [input, save, cancel, status].contains(&0) { return None; }
            SendMessageW(input, 0xc5, limit, 0);
            ShowWindow(window, 5);
            SetForegroundWindow(window);
            SetFocus(input);
            Some(editor)
        }
    }

    fn pressed(&self, button: Handle) -> bool {
        unsafe {
            if SendMessageW(button, 0xf0, 0, 0) != 1 { return false; }
            SendMessageW(button, 0xf1, 0, 0);
            true
        }
    }

    fn value(&self) -> String {
        unsafe {
            let n = GetWindowTextLengthW(self.input).clamp(0, 6000);
            let mut text = vec![0u16; n as usize + 1];
            let filled = GetWindowTextW(self.input, text.as_mut_ptr(), n + 1).max(0);
            String::from_utf16_lossy(&text[..filled as usize])
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        unsafe { if IsWindow(self.window) != 0 { DestroyWindow(self.window); } }
    }
}

#[test]
fn notes_tasks_and_minutes_round_trip() {
    let mut tools = Productivity::load(None);
    tools.submit(Edit::Note, "First line\nSecond line".into()).unwrap();
    assert!(tools.submit(Edit::Task, "  ".into()).is_err());
    tools.submit(Edit::Task, " Pack headphones ".into()).unwrap();
    tools.change_task(0, false);
    assert_eq!(tools.tasks()[0].text, "Pack headphones");
    assert!(tools.tasks()[0].done);
    assert!(tools.submit(Edit::Minutes, "0".into()).is_err());
    tools.submit(Edit::Minutes, "50".into()).unwrap();
    assert!(tools.data == Data::decode(&tools.data.encode()));
    tools.change_task(0, true);
    assert!(tools.tasks().is_empty());
}

#[test]
fn timer_finishes_once_and_can_reset() {
    let now = Instant::now();
    let mut tools = Productivity::load(None);
    tools.submit(Edit::Minutes, "1".into()).unwrap();
    tools.start(now);
    assert_eq!(tools.countdown().as_deref(), Some("1:00"));
    assert!(!tools.advance(now + Duration::from_millis(59_999)));
    assert_eq!(tools.countdown().as_deref(), Some("0:01"));
    assert!(tools.advance(now + Duration::from_secs(60)));
    assert!(!tools.advance(now + Duration::from_secs(61)));
    assert_eq!(tools.countdown().as_deref(), Some("Time's up"));
    tools.reset();
    assert_eq!(tools.countdown(), None);
}

#[test]
fn saved_productivity_data_loads_from_disk() {
    let path = std::env::temp_dir().join(format!("bars-productivity-test-{}.json", std::process::id()));
    let mut original = Productivity::load(Some(path.clone()));
    original.submit(Edit::Note, "Saved note".into()).unwrap();
    original.submit(Edit::Task, "Review the mix".into()).unwrap();
    original.change_task(0, false);
    original.submit(Edit::Minutes, "45".into()).unwrap();
    let reopened = Productivity::load(Some(path.clone()));
    std::fs::remove_file(path).unwrap();
    assert_eq!(reopened.note(), "Saved note");
    assert_eq!(reopened.tasks().len(), 1);
    assert!(reopened.tasks()[0].done);
    assert_eq!(reopened.minutes(), 45);
}

#[test]
fn water_reminder_waits_and_stops_at_goal() {
    let mut tools=Productivity::load(None);
    let now=Instant::now();
    let day=20261217;
    tools.data.water.next_reminder();
    assert!(!tools.check_water(now,true,day));
    assert!(!tools.check_water(now+Duration::from_secs(1799),true,day));
    assert!(tools.check_water(now+Duration::from_secs(1800),true,day));
    assert!(tools.water_notice());
    tools.data.water.goal=250;
    tools.data.water.log_glass(16).unwrap();
    assert!(!tools.check_water(now+Duration::from_secs(1801),true,day));
    assert!(!tools.water_notice());
}
