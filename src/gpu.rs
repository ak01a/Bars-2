use windows::{core::PCWSTR,Win32::System::Performance::*};
pub struct Gpu {
    query:isize,
    counter:isize,
}

impl Gpu {
    pub fn open()->Option<Self> {
        let mut query=0;
        if unsafe{PdhOpenQueryW(PCWSTR::null(),0,&mut query)}!=0 {return None;}
        let mut gpu=Self{query,counter:0};
        let path=super::wide(r"\GPU Engine(*)\Utilization Percentage");
        if unsafe{PdhAddEnglishCounterW(query,PCWSTR(path.as_ptr()),0,&mut gpu.counter)}!=0 {return None;}
        Some(gpu)
    }

    pub fn read(&self)->Option<u64> {
        const DOUBLE:PDH_FMT=PDH_FMT(0x200);
        const MORE_DATA:u32=0x800007d2;
        let (mut bytes,mut count)=(0,0);
        unsafe {
            if PdhCollectQueryData(self.query)!=0 {return None;}
            if PdhGetFormattedCounterArrayW(self.counter,DOUBLE,&mut bytes,&mut count,None)!=MORE_DATA {return None;}
            let mut buffer=vec![0u64;(bytes as usize).div_ceil(8)];
            let items=buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter,DOUBLE,&mut bytes,&mut count,Some(items))!=0 {return None;}
            if count as usize>buffer.len()*8/std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() {return None;}
            let mut engines=std::collections::HashMap::<String,f64>::new();
            for item in std::slice::from_raw_parts(items,count as usize) {
                let value=item.FmtValue.Anonymous.doubleValue;
                if item.FmtValue.CStatus>1 || !value.is_finite() || item.szName.is_null() {continue;}
                let mut end=item.szName.0;
                while *end!=0 {end=end.add(1);}
                let name=String::from_utf16_lossy(std::slice::from_raw_parts(item.szName.0,end.offset_from(item.szName.0) as usize));
                let engine=name.split_once("_luid_").map(|(_,suffix)|suffix).unwrap_or(&name);
                *engines.entry(engine.to_owned()).or_default()+=value;
            }
            engines.values().copied().reduce(f64::max).map(|value|value.round().clamp(0.,100.) as u64)
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {unsafe{PdhCloseQuery(self.query);}}
}


