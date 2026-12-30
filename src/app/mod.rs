mod choices;
mod controller;
mod events;
mod options;
mod preview;
mod rows;
mod window;

use std::{cell::RefCell, env, path::PathBuf, rc::Rc};

use slint::ComponentHandle;

use crate::ui::MainWindow;
use controller::Controller;

pub fn run() -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()?;
    let window = MainWindow::new()?;
    let controller = Rc::new(RefCell::new(Controller::new(&window)));
    events::connect(&window, &controller);
    controller.borrow_mut().restore();
    window::connect(&window, &controller);
    controller
        .borrow_mut()
        .import(env::args_os().skip(1).map(PathBuf::from).collect());
    window.run()?;
    controller.borrow_mut().shut_down();
    Ok(())
}
