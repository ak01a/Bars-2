use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowTextW(window: Handle, text: *mut u16, length: i32) -> i32;
}

pub fn matching(query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    catalog::WIDGETS.iter().enumerate().filter_map(|(index, (key, name, group))| {
        [key, name, group].iter().any(|field| field.to_lowercase().contains(&query)).then_some(index)
    }).collect()
}

pub struct Gallery {
    pub search: Handle,
    pub previous: Handle,
    pub next: Handle,
    pub counter: Handle,
    pub cards: [Handle; 9],
    query: String,
    page: usize,
}

impl Gallery {
    pub fn new(search:Handle, previous:Handle, next:Handle, counter:Handle, cards:[Handle;9])->Self {
        Self {search, previous, next, counter, cards, query:String::new(), page:0}
    }

    pub fn update(&mut self, toggles: [Handle; 9]) {
        // These handles belong to controls on the UI thread.
        unsafe {
            let checked = |button| SendMessageW(button,0xf0,0,0)==1;
            let take_click = |button| {
                let hit=checked(button);
                if hit {SendMessageW(button,0xf1,0,0);}
                hit
            };
            let mut text=[0u16;256];
            let length=GetWindowTextW(self.search,text.as_mut_ptr(),text.len() as i32);
            let query=String::from_utf16_lossy(&text[..length.max(0) as usize]);
            if query!=self.query {
                self.query=query;
                self.page=0;
                for card in self.cards {take_click(card);}
            }
            let matches=matching(&self.query);
            let pages=matches.len().div_ceil(9).max(1);
            let previous=take_click(self.previous);
            let next=take_click(self.next);
            if previous {self.page=self.page.saturating_sub(1);}
            if next {self.page=(self.page+1).min(pages-1);}
            let label=format!("{} widgets     {} of {}",matches.len(),self.page+1,pages);
            set_text(self.counter,&label);
            let keys=["visualizer","nowtext","daymeter","calendar","clock","monitor","disk","worldtime","player"];
            for (slot,card) in self.cards.iter().copied().enumerate() {
                let clicked=take_click(card);
                let Some(&index)=matches.get(self.page*9+slot) else {
                    ShowWindow(card,0);
                    continue;
                };
                let (key,name,group)=catalog::WIDGETS[index];
                let toggle=keys.iter().position(|item|*item==key).map(|i|toggles[i]);
                if let Some(toggle)=toggle {
                    if clicked&&!previous&&!next {SendMessageW(toggle,0xf1,(!checked(toggle)) as usize,0);}
                }
                let status=match toggle {
                    Some(toggle) if checked(toggle)=>"On desktop",
                    Some(_)=>"Off",
                    None=>"Pending migration",
                };
                set_text(card,&format!("{name}\r\n{group}\r\n{status}"));
                EnableWindow(card,toggle.is_some() as i32);
                ShowWindow(card,4);
            }
            EnableWindow(self.previous,(self.page>0) as i32);
            EnableWindow(self.next,(self.page+1<pages) as i32);
        }
    }
}

unsafe fn set_text(window:Handle,value:&str) {
    let value=wide(value);
    let mut current=[0u16;256];
    unsafe {
        let length=GetWindowTextW(window,current.as_mut_ptr(),current.len() as i32).max(0) as usize;
        if current[..length]!=value[..value.len()-1] {
            SetWindowTextW(window,value.as_ptr());
        }
    }
}

#[test]
fn original_catalog_filters() {
    assert_eq!(matching("").len(),37);
    assert_eq!(matching("  calendar ").len(),1);
    assert_eq!(matching("music objects").len(),4);
    assert!(matching("unknown widget").is_empty());
}
