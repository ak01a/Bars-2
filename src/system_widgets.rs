use std::{mem::size_of, time::Instant};
use windows::Win32::NetworkManagement::IpHelper::{GetIfTable2, FreeMibTable, MIB_IF_TABLE2};

#[repr(C)]
struct MemoryStatus {
    size: u32,
    load: u32,
    total: u64,
    available: u64,
    remaining: [u64;5],
}

#[link(name="kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(value:*mut MemoryStatus)->i32;
    fn GetSystemTimes(idle:*mut u64,kernel:*mut u64,user:*mut u64)->i32;
    fn GetLogicalDrives()->u32;
    fn GetDriveTypeW(root:*const u16)->u32;
    fn GetDiskFreeSpaceExW(root:*const u16,available:*mut u64,total:*mut u64,free:*mut u64)->i32;
}

pub struct Monitor {
    previous: Option<[u64;3]>,
    network: Option<(Instant,[u64;2])>,
    gpu: Option<Option<super::gpu::Gpu>>,
}

fn cpu_load(before:[u64;3],after:[u64;3])->Option<u64>{
    let idle=after[0].checked_sub(before[0])?;
    let elapsed=after[1].checked_sub(before[1])?+after[2].checked_sub(before[2])?;
    (elapsed>0).then(||elapsed.saturating_sub(idle)*100/elapsed)
}

pub struct Hardware {
    pub cpu: String,
    pub memory: String,
    pub gpu: String,
    pub download: String,
    pub upload: String,
    pub free_ram: String,
}

impl Monitor {
    pub fn new()->Self {Self{previous:None,network:None,gpu:None}}

    pub fn sample(&mut self)->Hardware{
        let mut times=[0;3];
        let mut memory=MemoryStatus{size:size_of::<MemoryStatus>() as u32,load:0,total:0,available:0,remaining:[0;5]};
        let base=times.as_mut_ptr();
        let cpu=if unsafe{GetSystemTimes(base,base.add(1),base.add(2))}!=0 {
            self.previous.replace(times).and_then(|before|cpu_load(before,times)).map(|p|format!("{p}%"))
        }else{None};
        let memory_available=unsafe{GlobalMemoryStatusEx(&mut memory)}!=0;
        let ram=memory_available.then(||format!("{}%",memory.load));
        let free_ram=memory_available.then(||format!("{:.1} GiB",memory.available as f64 / 1073741824.0));
        let network = network_totals().and_then(|totals| {
            let now = Instant::now();
            let (last, before) = self.network.replace((now,totals))?;
            let seconds = now.duration_since(last).as_secs_f64();
            if seconds<=0.0 {return None;}
            let down = totals[0].checked_sub(before[0])? as f64 / seconds / 1024.0;
            let up = totals[1].checked_sub(before[1])? as f64 / seconds / 1024.0;
            Some((format!("{down:.1} KiB/s"),format!("{up:.1} KiB/s")))
        });
        let gpu = self.gpu.get_or_insert_with(super::gpu::Gpu::open).as_ref()
            .and_then(super::gpu::Gpu::read).map(|load|format!("{load}%"));
        let (download,upload)=network.unwrap_or_else(||("Sampling".into(),"Sampling".into()));
        Hardware {
            cpu:cpu.unwrap_or_else(||"Sampling".into()),
            memory:ram.unwrap_or_else(||"Unavailable".into()),
            gpu:gpu.unwrap_or_else(||"Unavailable".into()),
            download,
            upload,
            free_ram:free_ram.unwrap_or_else(||"Unavailable".into()),
        }
    }

    pub fn read(&mut self)->String{
        let readings=self.sample();
        format!("CPU {}    |    Memory {}    |    GPU {}\nDown {}    |    Up {}",
            readings.cpu,readings.memory,readings.gpu,readings.download,readings.upload)
    }
}

fn network_totals()->Option<[u64;2]> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {return None;}
        let rows = std::slice::from_raw_parts(std::ptr::addr_of!((*table).Table).cast::<windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>(), (*table).NumEntries as usize);
        let mut total = [0u64;2];
        for row in rows {
            if row.Type != 24 {
                total[0] = total[0].saturating_add(row.InOctets);
                total[1] = total[1].saturating_add(row.OutOctets);
            }
        }
        FreeMibTable(table.cast());
        Some(total)
    }
}

pub fn disk_space()->Vec<String>{
    let drives=unsafe{GetLogicalDrives()};
    let mut lines=Vec::new();
    for index in 0..26 {
        if drives & (1 << index)==0 {continue;}
        let drive=(b'A'+index) as char;
        let root=super::wide(&format!("{drive}:\\"));
        if unsafe{GetDriveTypeW(root.as_ptr())}!=3 {continue;}
        let (mut available,mut total,mut free)=(0,0,0);
        let line=if unsafe{GetDiskFreeSpaceExW(root.as_ptr(),&mut available,&mut total,&mut free)}!=0 {
            let gib=1073741824.0;
            format!("{drive}:   {:.1} GiB free of {:.1} GiB",available as f64/gib,total as f64/gib)
        }else {
            format!("{drive}:   Space unavailable")
        };
        lines.push(line);
    }
    if lines.is_empty(){lines.push("No fixed drives found".into());}
    lines
}

#[test]
fn uses_interval_cpu_load(){
    assert_eq!(cpu_load([10,20,10],[30,50,20]),Some(50));
    assert_eq!(cpu_load([0;3],[0;3]),None);
}
