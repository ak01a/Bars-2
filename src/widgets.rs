use super::*;
pub const KEYS:[&str;13]=["visualizer","waterfall","scope","terrain","meters","clock","nowtext","daymeter","calendar","monitor","disk","worldtime","player"];
pub fn import(v:&serde_json::Value)->([usize;3],[bool;13]){
 let style=v["style"].as_str().unwrap_or("bars");
 let mode=match style{"ring"=>3,"wave"|"waveform"=>4,"blocks"=>2,"mirror"=>1,_=>0};
 let theme=THEMES.iter().position(|t|t.eq_ignore_ascii_case(v["theme"].as_str().unwrap_or(""))).unwrap_or(0);
 let gain=v["sensitivity"].as_f64().unwrap_or(1.);
 let index=[0.5,0.75,1.,1.5,2.].into_iter().enumerate().min_by(|a,b|(a.1-gain).abs().total_cmp(&(b.1-gain).abs())).unwrap().0;
 let enabled=KEYS.map(|key|v[format!("{key}Enabled")].as_bool().unwrap_or(key=="visualizer"));
 ([mode,theme,index],enabled)
}
pub fn progress(hour:u16,minute:u16)->String{
 format!("Day progress    {:.1}%",(hour*60+minute) as f32/14.4)
}
#[test]fn old_settings(){
 let (options,enabled)=import(&serde_json::json!({"style":"wave","sensitivity":1.5,"clockEnabled":true,"theme":"Mint"}));
 assert_eq!(options,[4,2,3]);assert!(enabled[5]);assert_eq!(progress(12,0),"Day progress    50.0%");
}
#[test]fn catalog_unique(){
 let ids=crate::catalog::WIDGETS.map(|r|r.0).into_iter().collect::<std::collections::HashSet<_>>();
 assert_eq!(ids.len(),37);assert!(KEYS.iter().all(|key|ids.contains(key)));
}

pub const MONTHS:[&str;12]=["January","February","March","April","May","June","July","August","September","October","November","December"];

pub fn month_grid(year:u16,month:u16,today:u16,weekday:u16)->(u16,u16){
    let leap=year%4==0&&(year%100!=0||year%400==0);
    let days=[31,if leap{29}else{28},31,30,31,30,31,31,30,31,30,31][month as usize-1];
    let first=(weekday+7-(today-1)%7)%7;
    (first,days)
}

pub fn calendar(year:u16,month:u16,today:u16,weekday:u16)->String {
    let (first,days)=month_grid(year,month,today,weekday);
    let mut text=format!("{} {}\n Su  Mo  Tu  We  Th  Fr  Sa\n",MONTHS[month as usize-1],year);
    for i in 0..first+days {
        if i<first {text.push_str("    ");}
        else {
            let day=i-first+1;
            text.push_str(&if day==today{format!("[{day:2}]")}else{format!(" {day:2} ")});
        }
        if i%7==6{text.push('\n');}
    }
    text
}

#[test]
fn leap_calendar(){
    assert_eq!(month_grid(2026,10,31,6).1,31);
    let february=calendar(2024,2,29,4);
    assert!(february.contains("[29]"));
    assert!(!calendar(2025,2,28,5).contains("29"));
}
