use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use rastershift_core::settings::Theme;
use slint::{
    ComponentHandle, Timer,
    winit_030::{EventResult, WinitWindowAccessor, winit},
};
use winit::{
    dpi::PhysicalSize,
    event::WindowEvent,
    platform::windows::{IconExtWindows, WindowExtWindows},
    window::Icon,
};

use super::controller::Controller;
use crate::ui::{MainWindow, QueueState};

const ICON_RESOURCE: u16 = 1;
const SMALL_ICON_SIZE: f64 = 16.0;
const LARGE_ICON_SIZE: f64 = 32.0;

pub fn connect(window: &MainWindow, controller: &Rc<RefCell<Controller>>) {
    let weak_window = window.as_weak();
    let weak_controller = Rc::downgrade(controller);
    let dropped = Rc::new(RefCell::new(Vec::<PathBuf>::new()));

    window.window().on_winit_window_event(move |_, event| {
        let Some(window) = weak_window.upgrade() else {
            return EventResult::Propagate;
        };
        let state = window.global::<QueueState>();
        match event {
            WindowEvent::HoveredFile(_) => state.set_dragging(true),
            WindowEvent::HoveredFileCancelled => state.set_dragging(false),
            WindowEvent::DroppedFile(path) => {
                state.set_dragging(false);
                dropped.borrow_mut().push(path.clone());
                if dropped.borrow().len() == 1 {
                    let dropped = Rc::clone(&dropped);
                    let controller = weak_controller.clone();
                    Timer::single_shot(Duration::ZERO, move || {
                        let paths = dropped.take();
                        if let Some(controller) = controller.upgrade() {
                            controller.borrow_mut().import(paths);
                        }
                    });
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                window
                    .window()
                    .with_winit_window(|window| set_window_icons(window, *scale_factor));
            }
            _ => {}
        }
        EventResult::Propagate
    });

    let weak_controller = Rc::downgrade(controller);
    let weak_window = window.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(window) = weak_window.upgrade() else {
            return;
        };
        let Ok(native_window) = window.window().winit_window().await else {
            return;
        };
        set_window_icons(&native_window, native_window.scale_factor());
        if let Some(controller) = weak_controller.upgrade() {
            controller.borrow().apply_title_bar_theme();
        }
    });
}

pub fn set_title_bar_theme(window: &MainWindow, theme: Theme) {
    window.window().with_winit_window(|window| {
        window.set_theme(match theme {
            Theme::System => None,
            Theme::Light => Some(winit::window::Theme::Light),
            Theme::Dark => Some(winit::window::Theme::Dark),
        });
    });
}

fn set_window_icons(window: &winit::window::Window, scale_factor: f64) {
    let load = |size: f64| {
        let pixels = (size * scale_factor).round() as u32;
        Icon::from_resource(ICON_RESOURCE, Some(PhysicalSize::new(pixels, pixels))).ok()
    };
    window.set_window_icon(load(SMALL_ICON_SIZE));
    window.set_taskbar_icon(load(LARGE_ICON_SIZE));
}
