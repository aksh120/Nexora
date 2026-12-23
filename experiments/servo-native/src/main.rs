//! Local-only embedding probe. Never load untrusted content in this process.
use dpi::PhysicalSize;
use servo::{EventLoopWaker, LoadStatus, RenderingContext, ServoBuilder, SoftwareRenderingContext, WebViewBuilder};
use std::{rc::Rc, thread, time::{Duration, Instant}};
use url::Url;

#[derive(Clone)]
struct Wake(thread::Thread);

impl EventLoopWaker for Wake {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> { Box::new(self.clone()) }
    fn wake(&self) { self.0.unpark(); }
}

fn main() {
    let surface = Rc::new(SoftwareRenderingContext::new(PhysicalSize::new(800, 600)).unwrap());
    surface.make_current().unwrap();
    let engine = ServoBuilder::default()
        .event_loop_waker(Box::new(Wake(thread::current())))
        .build();
    let mut views = Vec::new();
    for index in 0..5 {
        let url = Url::parse(&format!("data:text/html,<title>Tab{index}</title><p>View {index}</p>")).unwrap();
        let view = WebViewBuilder::new(&engine, surface.clone()).url(url).build();
        view.hide();
        views.push(view);
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    for (i, view) in views.iter().enumerate() {
        view.show();
        view.set_focused(true);
        loop {
            engine.spin_event_loop();
            if matches!(view.load_status(), LoadStatus::Complete) && view.page_title() == Some(format!("Tab{i}")) {
                break;
            }
            assert!(Instant::now() < deadline, "native view {i} failed to load");
            thread::park_timeout(Duration::from_millis(50));
        }
        view.paint();
        println!("pid={} view={i} title={:?}", std::process::id(), view.page_title());
        view.set_focused(false);
        view.hide();
    }
    drop(views);
    engine.spin_event_loop();
}
