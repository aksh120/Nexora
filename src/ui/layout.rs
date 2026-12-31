pub const TAB_BAR_HEIGHT: i32 = 40;
pub const TOOLBAR_HEIGHT: i32 = 40;
pub const TOP_CHROME_HEIGHT: i32 = TAB_BAR_HEIGHT + TOOLBAR_HEIGHT; // 80px
pub const TAB_MIN_WIDTH: i32 = 96;
pub const TAB_MAX_WIDTH: i32 = 200;
pub const PINNED_TAB_WIDTH: i32 = 40;
pub const BUTTON_WIDTH: i32 = 30;
pub const BUTTON_HEIGHT: i32 = 30;
pub const BUTTON_GAP: i32 = 2;
pub const OMNIBOX_HEIGHT: i32 = 30;

use crate::tabs::Tab;

/// Tab strip orientation: traditional top horizontal or modern left vertical sidebar
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabOrientation {
    Horizontal,
    Vertical { collapsed: bool },
}

impl Default for TabOrientation {
    fn default() -> Self {
        Self::Horizontal
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserLayout {
    pub vertical_offset:usize,
    pub appearance: crate::ui::theme::Appearance,
    pub window_width: i32,
    pub window_height: i32,
    pub orientation: TabOrientation,
}

impl BrowserLayout {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            vertical_offset:0,
            appearance:Default::default(),
            window_width: width.max(400),
            window_height: height.max(200),
            orientation: TabOrientation::Horizontal,
        }
    }

    pub fn with_orientation(mut self, orientation: TabOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    pub fn vertical_sidebar_width(&self) -> i32 {
        match self.orientation {
            TabOrientation::Horizontal => 0,
            TabOrientation::Vertical { collapsed } => if collapsed {48} else {let preferred=self.appearance.rail_width; (if preferred==0{240}else{preferred}).clamp(152,380).min((self.window_width-420).max(96))},
        }
    }

    pub fn toolbar_y(&self) -> i32 {
        match self.orientation {
            TabOrientation::Horizontal => TAB_BAR_HEIGHT,
            TabOrientation::Vertical { .. } => 0,
        }
    }

    pub fn caption_height(&self) -> i32 {
        match self.orientation {
            TabOrientation::Horizontal => TAB_BAR_HEIGHT,
            TabOrientation::Vertical { .. } => TOOLBAR_HEIGHT,
        }
    }

    pub fn vertical_sidebar_rect(&self) -> Option<(i32, i32, i32, i32)> {
        match self.orientation {
            TabOrientation::Horizontal => None,
            TabOrientation::Vertical { collapsed } => {
                let w = if collapsed {48} else {let preferred=self.appearance.rail_width; (if preferred==0{240}else{preferred}).clamp(152,380).min((self.window_width-420).max(96))};
                let y = TOOLBAR_HEIGHT;
                let h = (self.window_height - TOOLBAR_HEIGHT).max(0);
                Some((0, y, w, h))
            }
        }
    }

    pub fn vertical_new_tab_button_rect(&self, tab_count: usize) -> Option<(i32, i32, i32, i32)> {
        let sidebar = self.vertical_sidebar_rect()?;
        let y_unclamped = sidebar.1 + 8 + (tab_count as i32) * (36 + 4);
        let max_y = (sidebar.1 + sidebar.3 - 44).max(sidebar.1 + 8);
        Some((8, y_unclamped.min(max_y), sidebar.2 - 16, 36))
    }

    pub fn sidebar_toggle_rect(&self) -> Option<(i32, i32, i32, i32)> {
        match self.orientation {
            TabOrientation::Horizontal => None,
            TabOrientation::Vertical { .. } => {
                let x = self.vertical_sidebar_width() + 8;
                let y = (TOOLBAR_HEIGHT - BUTTON_HEIGHT) / 2;
                Some((x, y, BUTTON_WIDTH, BUTTON_HEIGHT))
            }
        }
    }

    pub fn tab_bar_rect(&self) -> (i32, i32, i32, i32) {
        match self.orientation {
            TabOrientation::Horizontal => (0, 0, self.window_width, TAB_BAR_HEIGHT),
            TabOrientation::Vertical { collapsed } => {
                let w = if collapsed {48} else {let preferred=self.appearance.rail_width; (if preferred==0{240}else{preferred}).clamp(152,380).min((self.window_width-420).max(96))};
                (0, 0, w, TOOLBAR_HEIGHT)
            }
        }
    }

    pub fn toolbar_rect(&self) -> (i32, i32, i32, i32) {
        match self.orientation {
            TabOrientation::Horizontal => (0, TAB_BAR_HEIGHT, self.window_width, TOOLBAR_HEIGHT),
            TabOrientation::Vertical { collapsed } => {
                let sidebar_w = if collapsed {48} else {let preferred=self.appearance.rail_width; (if preferred==0{240}else{preferred}).clamp(152,380).min((self.window_width-420).max(96))};
                (sidebar_w, 0, self.window_width - sidebar_w, TOOLBAR_HEIGHT)
            }
        }
    }

    pub fn webview_rect(&self) -> (i32, i32, i32, i32) {
        match self.orientation {
            TabOrientation::Horizontal => {
                let h = (self.window_height - TOP_CHROME_HEIGHT).max(0);
                (0, TOP_CHROME_HEIGHT, self.window_width, h)
            }
            TabOrientation::Vertical { collapsed } => {
                let sidebar_w = if collapsed {48} else {let preferred=self.appearance.rail_width; (if preferred==0{240}else{preferred}).clamp(152,380).min((self.window_width-420).max(96))};
                let x = sidebar_w;
                let y = TOOLBAR_HEIGHT;
                let w = (self.window_width - sidebar_w).max(0);
                let h = (self.window_height - TOOLBAR_HEIGHT).max(0);
                (x, y, w, h)
            }
        }
    }

    pub fn visible_vertical(&self,tabs:&[Tab])->Vec<(i32,i32,i32,i32)>{
        let rects=self.calculate_vertical_tab_rects(tabs.len());
        let mut visible=rects.into_iter();
        let mut i=0;
        let offset=self.vertical_offset.min(tabs.iter().filter(|t|!t.hidden_in_strip()).count().saturating_sub(1));
        tabs.iter().map(|t|{
            if t.hidden_in_strip(){return (0,0,0,0)}
            i+=1;
            if i<=offset{return (0,0,0,0)}
            let (x,y,w,h)=visible.next().unwrap_or_default();
            
            if y+h>self.window_height-45{(0,0,0,0)}else{(x,y,w,h)}
        }).collect()
    }

    pub fn calculate_vertical_tab_rects(&self, tab_count: usize) -> Vec<(i32, i32, i32, i32)> {
        let sidebar = match self.vertical_sidebar_rect() {
            Some(s) => s,
            None => return Vec::new(),
        };

        let mut rects = Vec::with_capacity(tab_count);
        let tab_h = 36;
        let mut curr_y = sidebar.1 + 8;
        let tab_w = sidebar.2 - 16;

        for _ in 0..tab_count {
            rects.push((8, curr_y, tab_w, tab_h));
            curr_y += tab_h + 4;
        }

        rects
    }

    pub fn webview_rect_for(&self, is_fullscreen: bool) -> (i32, i32, i32, i32) {
        if is_fullscreen {
            (0, 0, self.window_width, self.window_height)
        } else {
            self.webview_rect()
        }
    }

    pub fn brand_logo_rect(&self) -> (i32, i32, i32, i32) {
        match self.orientation {
            TabOrientation::Horizontal => (-60,-60,0,0),
            TabOrientation::Vertical { collapsed: true } => ((48 - 22) / 2, (TOOLBAR_HEIGHT - 22) / 2, 22, 22),
            TabOrientation::Vertical { collapsed: false } => (12, (TOOLBAR_HEIGHT - 22) / 2, 22, 22),
        }
    }

    pub fn calculate_tab_rects(&self, tab_count: usize) -> Vec<(i32, i32, i32, i32)> {
        if tab_count == 0 {
            return Vec::new();
        }

        // Available space for tabs leaving room for brand logo (38px), "+" button and caption buttons (138px)
        let available_width = (self.window_width - 150 - 50 - 38).max(100);
        let ideal_width = available_width / (tab_count as i32);
        let tab_width = ideal_width.clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH);

        let mut rects = Vec::with_capacity(tab_count);
        let y = 7;
        let h = 30;

        for i in 0..tab_count {
            let x = 8 + (i as i32) * (tab_width + 4);
            rects.push((x, y, tab_width, h));
        }

        rects
    }

    pub fn calculate_tab_rects_for_tabs(&self, tabs: &[Tab]) -> Vec<(i32, i32, i32, i32)> {
        if tabs.is_empty() {
            return Vec::new();
        }
        let hidden=|tab:&Tab|tab.hidden_in_strip();
        let pinned_count = tabs.iter().filter(|t| t.is_pinned).count();
        let normal_count = tabs.iter().filter(|t|!t.is_pinned&&!hidden(t)).count();

        let pinned_total_width = (pinned_count as i32) * (PINNED_TAB_WIDTH + 4);
        let available_width = (self.window_width - 152 - 48 - 40 - pinned_total_width).max(112);

        let normal_tab_width = if normal_count > 0 {
            (available_width / (normal_count as i32)).clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH)
        } else {
            TAB_MAX_WIDTH
        };

        let mut rects = Vec::with_capacity(tabs.len());
        let y = 7;
        let h = 30;
        let mut current_x = 8;

        for tab in tabs {
            if hidden(tab){rects.push((-500,-500,0,0));continue;}
            let width = if tab.is_pinned {
                PINNED_TAB_WIDTH
            } else {
                normal_tab_width
            };
            rects.push((current_x, y, width, h));
            current_x += width + 4;
        }

        rects
    }

    pub fn new_tab_button_rect_for_tabs(&self, tabs: &[Tab]) -> (i32, i32, i32, i32) {
        let rects = self.calculate_tab_rects_for_tabs(tabs);
        let x = if let Some(last) = rects.iter().rev().find(|r|r.2>0) {
            last.0 + last.2 + 4
        } else {
            40
        };
        (x, 4, 28, TAB_BAR_HEIGHT - 8)
    }

    pub fn caption_minimize_rect(&self) -> (i32, i32, i32, i32) {
        (self.window_width - 138, 0, 46, self.caption_height())
    }

    pub fn caption_maximize_rect(&self) -> (i32, i32, i32, i32) {
        (self.window_width - 92, 0, 46, self.caption_height())
    }

    pub fn caption_close_rect(&self) -> (i32, i32, i32, i32) {
        (self.window_width - 46, 0, 46, self.caption_height())
    }

    pub fn new_tab_button_rect(&self, tab_count: usize) -> (i32, i32, i32, i32) {
        let tabs = self.calculate_tab_rects(tab_count);
        let x = if let Some(last) = tabs.last() {
            last.0 + last.2 + 4
        } else {
            40
        };
        (x, 4, 28, TAB_BAR_HEIGHT - 8)
    }

    // Navigation buttons in toolbar
    pub fn back_button_rect(&self) -> (i32, i32, i32, i32) {
        let y = self.toolbar_y() + (TOOLBAR_HEIGHT - BUTTON_HEIGHT) / 2;
        let x = match self.orientation {
            TabOrientation::Horizontal => 8,
            TabOrientation::Vertical { .. } => self.vertical_sidebar_width() + 8 + BUTTON_WIDTH + BUTTON_GAP,
        };
        (x, y, BUTTON_WIDTH, BUTTON_HEIGHT)
    }

    pub fn forward_button_rect(&self) -> (i32, i32, i32, i32) {
        let back = self.back_button_rect();
        (back.0 + back.2 + BUTTON_GAP, back.1, BUTTON_WIDTH, BUTTON_HEIGHT)
    }

    pub fn reload_button_rect(&self) -> (i32, i32, i32, i32) {
        let fwd = self.forward_button_rect();
        (fwd.0 + fwd.2 + BUTTON_GAP, fwd.1, BUTTON_WIDTH, BUTTON_HEIGHT)
    }

    pub fn home_button_rect(&self) -> (i32, i32, i32, i32) {
        let (x,y,w,h)=self.reload_button_rect();
        (x+w+BUTTON_GAP,y,w,h)
    }

    pub fn utility(&self, slot:i32)->(i32,i32,i32,i32){
        let (x,y,w,h)=self.menu_button_rect();
        if x-self.reload_button_rect().0<420 {return (-60,-60,0,0)}
        let a=self.appearance;
        if a.hidden & (1<<slot)!=0 {return (-60,-60,0,0)}
        let rank=(1..=3).filter(|&i| a.hidden & (1u8<<i)==0 && (if a.reverse{i>=slot}else{i<=slot})).count() as i32;
        (x-(if a.compact{31}else if a.comfortable{42}else{36})*rank,y,w,h)
    }

    pub fn menu_button_rect(&self) -> (i32, i32, i32, i32) {
        let y = self.toolbar_y() + (TOOLBAR_HEIGHT - BUTTON_HEIGHT) / 2;
        let x = match self.orientation {
            TabOrientation::Horizontal => self.window_width - BUTTON_WIDTH - 8,
            TabOrientation::Vertical { .. } => self.window_width - 138 - BUTTON_WIDTH - 8,
        };
        (x, y, BUTTON_WIDTH, BUTTON_HEIGHT)
    }

    pub fn bookmark_button_rect(&self) -> (i32, i32, i32, i32) {
        let (x,y,w,h)=self.omnibox_rect();
        (x+w-30,y,28,h)
    }

    pub fn omnibox_rect(&self) -> (i32,i32,i32,i32) {
        let (x,y,w,h)=self.home_button_rect();
        let left=x+w+8;
        let end=(1..=3).map(|i|self.utility(i)).filter(|r|r.2>0).map(|r|r.0).min().unwrap_or(self.menu_button_rect().0);
        let width=(end-6-left).max(48);
        if self.appearance.centered&&width>820{
            let x=((self.window_width-820)/2).clamp(left,end-826);
            (x,y,820,h)
        }else{(left,y,width,h)}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_browser_layout_rects() {
        let layout = BrowserLayout::new(1280, 800);
        let (x, y, w, h) = layout.webview_rect();
        assert_eq!(x, 0);
        assert_eq!(y, TOP_CHROME_HEIGHT);
        assert_eq!(w, 1280);
        assert_eq!(h, 800 - TOP_CHROME_HEIGHT);

        let tabs = layout.calculate_tab_rects(3);
        assert_eq!(tabs.len(), 3);
        assert!(tabs[0].2 >= TAB_MIN_WIDTH);
        assert!(tabs[0].2 <= TAB_MAX_WIDTH);

        let omnibox = layout.omnibox_rect();
        assert!(omnibox.2 > 200, "Omnibox width should be wide enough");
        assert_eq!(omnibox.3, OMNIBOX_HEIGHT);

        let fs_rect = layout.webview_rect_for(true);
        assert_eq!(fs_rect, (0, 0, 1280, 800));
        let normal_rect = layout.webview_rect_for(false);
        assert_eq!(normal_rect, (0, TOP_CHROME_HEIGHT, 1280, 800 - TOP_CHROME_HEIGHT));
    }

    #[test]
    fn test_vertical_tabs_layout_rects() {
        let layout = BrowserLayout::new(1280, 800)
            .with_orientation(TabOrientation::Vertical { collapsed: false });
        let sidebar = layout.vertical_sidebar_rect().unwrap();
        assert_eq!(sidebar, (0, TOOLBAR_HEIGHT, 240, 800 - TOOLBAR_HEIGHT));

        let (x, y, w, h) = layout.webview_rect();
        assert_eq!(x, 240);
        assert_eq!(y, TOOLBAR_HEIGHT);
        assert_eq!(w, 1280 - 240);
        assert_eq!(h, 800 - TOOLBAR_HEIGHT);

        let vtabs = layout.calculate_vertical_tab_rects(4);
        assert_eq!(vtabs.len(), 4);
        assert_eq!(vtabs[0].1, TOOLBAR_HEIGHT + 8);
        assert_eq!(layout.toolbar_rect(), (240, 0, 1280 - 240, TOOLBAR_HEIGHT));
        assert!(layout.sidebar_toggle_rect().is_some());
        let omni_v = layout.omnibox_rect();
        let cap_min = layout.caption_minimize_rect();
        assert!(omni_v.0 + omni_v.2 < cap_min.0, "Vertical omnibox must not overlap caption buttons");
        assert_eq!(omni_v.1, (TOOLBAR_HEIGHT - OMNIBOX_HEIGHT) / 2);

        let collapsed = BrowserLayout::new(1280, 800)
            .with_orientation(TabOrientation::Vertical { collapsed: true });
        assert_eq!(collapsed.vertical_sidebar_rect(), Some((0, TOOLBAR_HEIGHT, 48, 800 - TOOLBAR_HEIGHT)));
        assert_eq!(collapsed.webview_rect(), (48, TOOLBAR_HEIGHT, 1280 - 48, 800 - TOOLBAR_HEIGHT));
    }
}


#[test]
fn toolbar_geometry_keeps_the_edit_and_actions_separate(){
    for width in [400,640,850,1280,1920] {
        let bar=BrowserLayout::new(width,700);
        let (x,_,w,_)=bar.omnibox_rect();
        let bm=bar.bookmark_button_rect();
        assert_eq!(x,142);
        assert_eq!(bar.home_button_rect().0,bar.reload_button_rect().0+32);
        assert!(x+w<=bar.menu_button_rect().0);
        assert!(bm.0>x+32 && bm.0+bm.2<=x+w);
        for slot in 1..=3 {
            let r=bar.utility(slot);
            assert!(r.2==0||r.0>=x+w);
        }
    }
}
