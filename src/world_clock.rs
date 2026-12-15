pub const ZONES:[(&str,&str,&str);6]=[
    ("UTC","UTC","UTC"),
    ("Asia/Kolkata","India","India Standard Time"),
    ("America/New_York","New York","Eastern Standard Time"),
    ("Europe/London","London","GMT Standard Time"),
    ("Asia/Tokyo","Tokyo","Tokyo Standard Time"),
    ("Australia/Sydney","Sydney","AUS Eastern Standard Time"),
];

#[repr(C)]
struct Zone {
    bias:i32,
    standard_name:[u16;32],
    standard_date:[u16;8],
    standard_bias:i32,
    daylight_name:[u16;32],
    daylight_date:[u16;8],
    daylight_bias:i32,
    key:[u16;128],
    daylight_disabled:u8,
}

#[link(name="kernel32")]
unsafe extern "system" {
    fn EnumDynamicTimeZoneInformation(index:u32,zone:*mut Zone)->u32;
    fn GetSystemTime(time:*mut u16);
    fn SystemTimeToTzSpecificLocalTimeEx(zone:*const Zone,utc:*const u16,local:*mut u16)->i32;
}

pub fn index(key:&str)->usize{
    ZONES.iter().position(|zone|zone.0==key).unwrap_or(0)
}

pub struct WorldClock {
    windows_zones:[Option<Zone>;6],
}

impl WorldClock {
    pub fn new()->Self{
        let mut windows_zones=std::array::from_fn(|_|None);
        for i in 0.. {
            let mut zone:Zone=unsafe{std::mem::zeroed()};
            if unsafe{EnumDynamicTimeZoneInformation(i,&mut zone)}!=0 {break;}
            let end=zone.key.iter().position(|value|*value==0).unwrap_or(zone.key.len());
            let name=String::from_utf16_lossy(&zone.key[..end]);
            if let Some(slot)=ZONES.iter().position(|entry|entry.2==name){windows_zones[slot]=Some(zone);}
        }
        Self{windows_zones}
    }

    pub fn read(&self,choice:usize)->String{
        let mut utc=[0u16;8];
        unsafe{GetSystemTime(utc.as_mut_ptr());}
        self.format(choice,utc)
    }

    fn format(&self,choice:usize,utc:[u16;8])->String{
        let local=if choice==0 {utc}else{
            let Some(zone)=&self.windows_zones[choice] else{return format!("{}   Unavailable",ZONES[choice].1);};
            let mut local=[0u16;8];
            if unsafe{SystemTimeToTzSpecificLocalTimeEx(zone,utc.as_ptr(),local.as_mut_ptr())}==0 {
                return format!("{}   Unavailable",ZONES[choice].1);
            }
            local
        };
        format!("{}    {:02}:{:02}:{:02}",ZONES[choice].1,local[4],local[5],local[6])
    }
}

#[test]
fn daylight_and_half_hour_offsets(){
    let clock=WorldClock::new();
    assert_eq!(clock.format(index("America/New_York"),[2026,7,0,20,12,0,0,0]),"New York    08:00:00");
    assert_eq!(clock.format(index("America/New_York"),[2026,1,0,20,12,0,0,0]),"New York    07:00:00");
    assert_eq!(clock.format(index("Asia/Kolkata"),[2026,7,0,20,12,0,0,0]),"India    17:30:00");
}
