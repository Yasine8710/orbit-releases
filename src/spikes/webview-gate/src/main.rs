//! Phase 0 gate for ADR-004: a WebView2 window that behaves like Orbit's ring window
//! (transparent, frameless, topmost, non-activating, click-through) and renders Orbit's own menu.html.
use std::time::Duration;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::WindowBuilder;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use wry::WebViewBuilder;

const MENU: &str = include_str!("../../../ui/radial-menu/menu.html");
// Stands in for Orbit's preload bridge: same `window.orbit.onState` shape.
const BRIDGE: &str = "window.orbit = { onState: (cb) => { window.__push = cb; } };";
const ACTIONS: &str = r#"[
 {id:'translate',label:'Translate'},{id:'explain',label:'Explain'},{id:'examples',label:'Examples'},
 {id:'synonyms',label:'Synonyms'},{id:'rewrite',label:'Rewrite'},{id:'summarize',label:'Summarize'},
 {id:'fix',label:'Fix'},{id:'simplify',label:'Simplify'},{id:'screenshot',label:'Screenshot'},{id:'ocr',label:'Screen text'}]"#;

fn main() {
    let ev = EventLoopBuilder::<()>::with_user_event().build();
    let proxy = ev.create_proxy();
    let window = WindowBuilder::new()
        .with_title("orbit-gate")
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_skip_taskbar(true)
        .with_focused(false)
        .with_undecorated_shadow(false)
        .with_visible(false)
        .with_inner_size(LogicalSize::new(320.0, 364.0))
        .with_position(LogicalPosition::new(200.0, 200.0))
        .build(&ev)
        .expect("window");
    let hwnd = HWND(window.hwnd() as _);
    // SAFETY: hwnd belongs to this process's live window.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize,
        );
    }
    window.set_ignore_cursor_events(true).ok();
    let view = WebViewBuilder::new()
        .with_transparent(true)
        .with_initialization_script(BRIDGE)
        .with_html(MENU)
        .build(&window)
        .expect("webview");

    // SAFETY: Win32 calls on a valid hwnd; foreground handle only compared, never dereferenced.
    let p2 = proxy.clone();
    let before = unsafe { GetForegroundWindow() };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let _ = proxy.send_event(());
    });
    let mut step = 0;
    ev.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(()) => {
                step += 1;
                if step == 1 {
                    // SAFETY: see above.
                    unsafe {
                        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                        SetWindowLongPtrW(
                            hwnd,
                            GWL_EXSTYLE,
                            ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize,
                        );
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                    let js = format!("window.__push({{actions:{ACTIONS},index:2,reveal:true}})");
                    view.evaluate_script(&js).expect("push");
                    let p = p2.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(1200));
                        let _ = p.send_event(());
                    });
                } else if step == 2 {
                    // SAFETY: see above.
                    let after = unsafe { GetForegroundWindow() };
                    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
                    println!("focus kept: {}", before == after);
                    println!(
                        "noactivate: {}, toolwindow: {}",
                        ex & WS_EX_NOACTIVATE.0 != 0,
                        ex & WS_EX_TOOLWINDOW.0 != 0
                    );
                    println!("shown at (200,200) 320x364; capture it now");
                    let p = p2.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(8));
                        let _ = p.send_event(());
                    });
                } else {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
