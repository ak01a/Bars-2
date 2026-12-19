use serde_json::Value;

pub const GLASS_ML: u32 = 250;
const REMINDER_MINUTES: [u32; 4] = [0, 30, 60, 120];
const MAX_ENTRIES: usize = 1000;

#[derive(Clone, PartialEq, Eq)]
pub struct Water {
    pub goal: u32,
    day: u32,
    reminder: usize,
    entries: Vec<u8>,
}

impl Water {
    pub fn decode(value: &Value) -> Self {
        Self {
            day: value["day"].as_u64().and_then(|day| day.try_into().ok()).unwrap_or(0),
            goal: value["goal"].as_u64().unwrap_or(2000).clamp(250, 10_000) as u32,
            reminder: REMINDER_MINUTES.iter().position(|&period| {
                value["reminder"].as_u64() == Some(u64::from(period))
            }).unwrap_or(0),
            entries: value["entries"].as_array().into_iter().flatten()
                .filter_map(|hour| hour.as_u64().filter(|&hour| hour < 24))
                .take(MAX_ENTRIES).map(|hour| hour as u8).collect(),
        }
    }

    pub fn encode(&self) -> Value {
        serde_json::json!({
            "day": self.day,
            "goal": self.goal,
            "reminder": self.reminder_minutes(),
            "entries": self.entries,
        })
    }

    pub fn switch_day(&mut self, day: u32) -> bool {
        if self.day == day {return false;}
        self.day = day;
        self.entries.clear();
        true
    }

    pub fn total(&self) -> u32 { self.entries.len() as u32 * GLASS_ML }

    pub fn log_glass(&mut self, hour: u8) -> Result<(), &'static str> {
        if self.entries.len() >= MAX_ENTRIES {return Err("The daily log is full.");}
        self.entries.push(hour.min(23));
        Ok(())
    }

    pub fn undo(&mut self) { self.entries.pop(); }

    pub fn hourly_counts(&self) -> [u16; 24] {
        let mut counts = [0; 24];
        for &hour in &self.entries {
            counts[hour as usize] += 1;
        }
        counts
    }

    pub fn next_reminder(&mut self) {
        self.reminder = (self.reminder + 1) % REMINDER_MINUTES.len();
    }

    pub fn reminder_minutes(&self) -> u32 { REMINDER_MINUTES[self.reminder] }

    pub fn reminder_label(&self) -> &'static str {
        ["Reminders off", "Every 30 min", "Hourly", "Every 2 hours"][self.reminder]
    }
}

pub fn date_and_hour() -> (u32, u8) {
    let mut time = [0u16; 8];
    unsafe { super::GetLocalTime(time.as_mut_ptr()); }
    (u32::from(time[0]) * 10000 + u32::from(time[1]) * 100 + u32::from(time[3]), time[4] as u8)
}

#[test]
fn restores_goal_reminder_and_daily_intake() {
    let mut water = Water::decode(&Value::Null);
    water.switch_day(20261217);
    water.goal = 2500;
    water.next_reminder();
    water.log_glass(6).unwrap();
    water.log_glass(9).unwrap();
    assert_eq!(water.total(), 500);
    assert_eq!(water.hourly_counts()[9], 1);
    let mut reopened = Water::decode(&water.encode());
    assert!(!reopened.switch_day(20261217));
    reopened.undo();
    assert_eq!(reopened.total(), 250);
    assert!(reopened.switch_day(20261218));
    assert_eq!(reopened.total(), 0);
    assert_eq!(reopened.goal, 2500);
    assert_eq!(reopened.reminder_minutes(), 30);
}
