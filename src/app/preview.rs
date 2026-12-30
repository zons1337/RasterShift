use std::{path::PathBuf, time::Duration};

use rastershift_core::{
    conversion::{Bitmap, Preview, PreviewFocus, PreviewScale},
    errors::{ConvertError, Result},
    format::NumberStyle,
    models::{ConversionOptions, Format, QueueItem},
    processing::{PreviewLoader, PreviewRequest},
};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use super::{
    choices::describe_failure,
    events::{BackgroundEvent, EventSender},
    rows,
};
use crate::ui::{MainWindow, Preview as PreviewState, Strings};

const SETTLE_DELAY: Duration = Duration::from_millis(200);

struct Rendered {
    preview: Preview,
    format: Format,
}

struct Session {
    path: PathBuf,
    requested_format: Format,
    rendered: Option<Rendered>,
    focus: PreviewFocus,
}

pub struct PreviewPane {
    loader: Option<PreviewLoader>,
    revision: u64,
    viewport: (u32, u32),
    session: Option<Session>,
}

impl PreviewPane {
    pub fn new(events: &EventSender) -> Self {
        let sender = events.clone();
        let loader = PreviewLoader::start(move |revision, result| {
            sender.send(BackgroundEvent::Preview(revision, result.map(Box::new)));
        })
        .ok();
        Self {
            loader,
            revision: 0,
            viewport: (0, 0),
            session: None,
        }
    }

    pub fn open(&mut self, window: &MainWindow, item: &QueueItem, options: &ConversionOptions) {
        let state = window.global::<PreviewState>();
        clear(&state);
        state.set_name(rows::file_name(item).into());
        state.set_actual_size(false);
        state.set_open(true);
        self.session = Some(Session {
            path: item.path.clone(),
            requested_format: options.format,
            rendered: None,
            focus: PreviewFocus::default(),
        });
        self.request(window, options, Duration::ZERO);
    }

    pub fn close(&mut self, window: &MainWindow) {
        if let Some(loader) = &self.loader {
            loader.clear();
        }
        self.session = None;
        let state = window.global::<PreviewState>();
        state.set_open(false);
        clear(&state);
    }

    pub fn shut_down(&mut self) {
        self.loader = None;
    }

    pub fn options_changed(&mut self, window: &MainWindow, options: &ConversionOptions) {
        if self.session.is_some() {
            self.request(window, options, SETTLE_DELAY);
        }
    }

    pub fn finish(
        &mut self,
        window: &MainWindow,
        revision: u64,
        result: Result<Box<Preview>>,
        numbers: NumberStyle,
    ) {
        let Some(session) = &mut self.session else {
            return;
        };
        if revision != self.revision {
            return;
        }
        window.global::<PreviewState>().set_rendering(false);
        match result {
            Ok(preview) => {
                let rendered = session.rendered.insert(Rendered {
                    preview: *preview,
                    format: session.requested_format,
                });
                describe(window, rendered, numbers);
                self.draw(window);
            }
            Err(error) => fail(window, &error),
        }
    }

    pub fn resize(&mut self, window: &MainWindow, width: i32, height: i32) {
        let pixels = |side: i32| u32::try_from(side).unwrap_or_default();
        self.viewport = (pixels(width), pixels(height));
        self.draw(window);
    }

    pub fn change_scale(&mut self, window: &MainWindow) {
        if let Some(session) = &mut self.session {
            session.focus = PreviewFocus::default();
        }
        self.draw(window);
    }

    pub fn pan(&mut self, window: &MainWindow, x: i32, y: i32) {
        if let Some(session) = &mut self.session
            && let Some(rendered) = &session.rendered
        {
            let distance = (f64::from(x), f64::from(y));
            session.focus = rendered.preview.pan(session.focus, self.viewport, distance);
            self.draw(window);
        }
    }

    fn request(&mut self, window: &MainWindow, options: &ConversionOptions, settle: Duration) {
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(loader) = &self.loader else {
            fail(window, &ConvertError::Internal);
            return;
        };
        self.revision += 1;
        session.requested_format = options.format;
        loader.request(PreviewRequest {
            revision: self.revision,
            path: session.path.clone(),
            options: options.clone(),
            settle,
        });
        let state = window.global::<PreviewState>();
        state.set_failure("".into());
        state.set_rendering(true);
    }

    fn draw(&self, window: &MainWindow) {
        let Some(session) = &self.session else {
            return;
        };
        let Some(Rendered { preview, .. }) = &session.rendered else {
            return;
        };
        if self.viewport.0 == 0 || self.viewport.1 == 0 {
            return;
        }
        let state = window.global::<PreviewState>();
        let scale = if state.get_actual_size() {
            PreviewScale::Actual
        } else {
            PreviewScale::Fit
        };
        match preview.view(scale, self.viewport, session.focus) {
            Ok((before, after)) => {
                state.set_before(to_image(&before));
                state.set_after(to_image(&after));
                state.set_pannable(scale == PreviewScale::Actual && preview.exceeds(self.viewport));
            }
            Err(error) => fail(window, &error),
        }
    }
}

pub fn to_image(bitmap: &Bitmap) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &bitmap.rgba,
        bitmap.width,
        bitmap.height,
    ))
}

fn describe(window: &MainWindow, rendered: &Rendered, numbers: NumberStyle) {
    let Rendered { preview, format } = rendered;
    let state = window.global::<PreviewState>();
    let strings = window.global::<Strings>();
    let (original, output) = (preview.original_size, preview.output_size);
    state.set_original_size(numbers.file_size(original).into());
    state.set_result_size(numbers.file_size(output).into());
    state.set_change(rows::size_change(original, output, numbers).into());
    state.set_smaller(output <= original);

    state.set_dimensions(format!("{} × {}", preview.width, preview.height).into());
    let mut summary = vec![format.name().to_owned()];
    summary.extend(rows::quality_used(preview.reduced_quality, &strings));
    state.set_summary(summary.join(rows::DETAIL_SEPARATOR).into());
    let notes: Vec<_> = rows::describe_notes(&preview.notes, &strings).collect();
    state.set_notes(notes.join(rows::DETAIL_SEPARATOR).into());
}

fn fail(window: &MainWindow, error: &ConvertError) {
    let (kind, value) = describe_failure(error);
    let message = window
        .global::<Strings>()
        .invoke_failure(kind, value.into());
    let state = window.global::<PreviewState>();
    clear(&state);
    state.set_failure(message);
}

fn clear(state: &PreviewState) {
    state.set_rendering(false);
    state.set_failure("".into());
    state.set_before(Image::default());
    state.set_after(Image::default());
    state.set_original_size("".into());
    state.set_result_size("".into());
    state.set_change("".into());
    state.set_summary("".into());
    state.set_dimensions("".into());
    state.set_notes("".into());
    state.set_pannable(false);
}
