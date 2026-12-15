use windows::{Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager,Win32::System::WinRT::{RoInitialize,RO_INIT_MULTITHREADED,RoUninitialize}};
use std::sync::mpsc::{channel,Sender,Receiver,RecvTimeoutError};
use std::time::Duration;


use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session,GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
#[derive(Default,Clone,Copy)]
pub struct Timeline{pub position:i64,pub duration:i64,pub seekable:bool,pub playing:bool,pub controls:[bool;3]}
pub enum Command{Transport(usize),Seek(i64)}
pub fn position(start:i64,end:i64,step:i64)->i64{
 start+((end-start) as i128*step.clamp(0,1000) as i128/1000) as i64
}
fn timeline(s:Session)->windows::core::Result<Timeline>{
 let t=s.GetTimelineProperties()?;
 let info=s.GetPlaybackInfo()?;
 let start=t.StartTime()?.Duration;
 let duration=t.EndTime()?.Duration.saturating_sub(start).max(0);
 let mut position=t.Position()?.Duration.saturating_sub(start);
 let playing=info.PlaybackStatus()?==Status::Playing;
 if playing{
 let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64*10000+116444736000000000;
 let elapsed=now.saturating_sub(t.LastUpdatedTime()?.UniversalTime);
 if (0..duration).contains(&elapsed){position=position.saturating_add(elapsed);}
 }
 let capabilities=info.Controls()?;
 Ok(Timeline{playing,controls:[capabilities.IsPreviousEnabled()?,if playing{capabilities.IsPauseEnabled()?}else{capabilities.IsPlayEnabled()?} || capabilities.IsPlayPauseToggleEnabled()?,capabilities.IsNextEnabled()?],position:position.clamp(0,duration),duration,seekable:duration>0&&capabilities.IsPlaybackPositionEnabled()?})
}
#[test]fn seek_range(){assert_eq!(position(200,1200,600),800);assert_eq!(position(0,10,1100),10);assert_eq!(position(0,10,-1),0);}
pub fn start()->(Sender<Command>,Receiver<(String,String)>,Receiver<Timeline>,Receiver<Option<Vec<u8>>>){
 let (covers,artwork)=channel();
 let (progress,times)=channel();
 let (commands,input)=channel();
 let (output,updates)=channel();
 std::thread::spawn(move||{
 if unsafe{RoInitialize(RO_INIT_MULTITHREADED)}.is_err(){return;}
 let result=Manager::RequestAsync().and_then(|request|request.get());
 if let Ok(manager)=result{
 let mut previous=String::new();
 loop{
 let _=progress.send(manager.GetCurrentSession().and_then(timeline).unwrap_or_default());
 let session=manager.GetCurrentSession().ok();
 let properties=session.as_ref().and_then(|s|s.TryGetMediaPropertiesAsync().ok()?.get().ok());
 let details=properties.as_ref().and_then(|m|Some((m.Title().ok()?,m.Artist().ok()?,m.AlbumTitle().ok()?)));
 let text=details.as_ref().map(|(title,artist,_)|(title.to_string(),artist.to_string()))
     .unwrap_or_else(||("No active Windows media session".into(),String::new()));
 let identity=format!("{:?}:{:?}",session.and_then(|s|s.SourceAppUserModelId().ok()),details);
 if previous!=identity{
 previous=identity;
 if output.send(text).is_err(){break;}
 if covers.send(properties.as_ref().and_then(super::artwork::decode)).is_err(){break;}
 }
 match input.recv_timeout(Duration::from_secs(1)){
 Err(RecvTimeoutError::Disconnected)=>break,
 Err(RecvTimeoutError::Timeout)=>continue,
 Ok(action)=>{
 if let Ok(s)=manager.GetCurrentSession(){
 let request=match action{
 Command::Transport(0)=>s.TrySkipPreviousAsync(),
 Command::Transport(1)=>s.TryTogglePlayPauseAsync(),
 Command::Transport(_)=>s.TrySkipNextAsync(),
 Command::Seek(step)=>s.GetTimelineProperties().and_then(|t|{
 let start=t.StartTime()?.Duration;
 let end=t.EndTime()?.Duration;
 s.TryChangePlaybackPositionAsync(position(start,end,step))
 })
 };
 if !request.and_then(|r|r.get()).unwrap_or(false){
 let _=output.send(("Player declined command".into(),String::new()));
 previous.clear();
 std::thread::sleep(Duration::from_millis(900));
 }
 }
 }
 }
 }
 }else{let _=output.send(("Windows media unavailable".into(),String::new()));}
 unsafe{RoUninitialize();}
 });
 (commands,updates,times,artwork)
}
