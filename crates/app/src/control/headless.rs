//! The whole app without a window: for AI working in the background, and for
//! tests.

use std::sync::mpsc;

use egui::{TexturesDelta, ViewportCommand, ViewportId, vec2};
use egui_inspection::InspectionPlugin;
use egui_inspection::protocol::Request;

use super::{AFTER, Answer, Ask, acts, picture::Camera, without_repeats};
use crate::app::{Ai, App};
use crate::command;
use crate::settings::Home;

pub struct Headless {
    pub ctx: egui::Context,
    pub app: App,
    size: egui::Vec2,
    pixels_per_point: f32,
    frames: u64,
    /// What a person does in the next frame.
    person: Vec<egui::Event>,
    /// Images the camera hasn't seen yet.
    textures: TexturesDelta,
    /// What egui wrote over the window because something is wrong with how it
    /// is drawn, such as two controls that can't be told apart.
    pub warnings: Vec<String>,
    camera: Option<Camera>,
}

/// How long to wait for what the window shows.
const SOON: std::time::Duration = std::time::Duration::from_secs(2);

/// No answer takes the screen more frames than this.
const PATIENCE: usize = 600;

impl Drop for Headless {
    fn drop(&mut self) {
        // egui insists that nobody forgets about these by accident.
        self.textures.clear();
    }
}

impl Headless {
    pub fn new(home: Home) -> Self {
        let ctx = egui::Context::default();
        let app = App::new(&ctx, home);
        // After the app's own plugin, which puts names to the controls.
        ctx.add_plugin(InspectionPlugin::new(Some("Mimamsa".into())));
        let mut me = Self { ctx, app, size: vec2(1280.0, 800.0), pixels_per_point: 1.0, frames: 0, person: Vec::new(), textures: TexturesDelta::default(), warnings: Vec::new(), camera: None };
        me.app.set_ai(Ai { connected: 1, pressing: false });
        me.after();
        me
    }

    /// Without AI connected, as a person's own window is.
    pub fn for_person(home: Home) -> Self {
        let mut me = Self::new(home);
        me.app.set_ai(Ai::default());
        me
    }

    pub fn resize(&mut self, size: egui::Vec2, pixels_per_point: f32) {
        (self.size, self.pixels_per_point) = (size, pixels_per_point);
        self.settle();
    }

    pub fn ask(&mut self, ask: Ask) -> Answer {
        self.app.tick();
        match ask {
            Ask::Command { name, arguments } => {
                let result = command::run(&mut self.app, &name, arguments);
                self.after();
                result.map_or_else(Answer::Failed, Answer::Done)
            }
            Ask::Screen(request) => self.screen(request),
        }
    }

    fn screen(&mut self, request: Request) -> Answer {
        let acts = acts(&request);
        self.app.ai.pressing = matches!(request, Request::ApplyEvents { .. });
        let answer = self.answer(request);
        self.app.ai.pressing = false;
        if acts {
            self.after();
        }
        answer
    }

    fn after(&mut self) {
        for _ in 0..AFTER {
            if let Err(problem) = self.frame() {
                log::warn!("{problem}");
            }
        }
        // What the window shows is worked out in jobs. Short ones are waited for.
        let start = std::time::Instant::now();
        while self.app.is_busy() && start.elapsed() < SOON {
            std::thread::sleep(std::time::Duration::from_millis(5));
            if let Err(problem) = self.frame() {
                log::warn!("{problem}");
            }
        }
    }

    fn answer(&mut self, request: Request) -> Answer {
        let (reply, answer) = mpsc::channel();
        self.ctx.with_plugin::<InspectionPlugin, _>(|p| {
            p.submit(request, move |r| {
                let _ = reply.send(r);
            });
        });
        for _ in 0..PATIENCE {
            if let Err(problem) = self.frame() {
                return Answer::Failed(problem);
            }
            if let Ok(response) = answer.try_recv() {
                return Answer::Screen(without_repeats(response));
            }
        }
        Answer::Failed("The app gave no answer.".into())
    }

    /// Presses and types as a person would.
    pub fn person(&mut self, events: Vec<egui::Event>) {
        for event in events {
            self.person.push(event);
            self.settle();
        }
    }

    /// Lets everything that moves come to rest.
    pub fn settle(&mut self) {
        let _: Answer = self.answer(Request::Settle { max_steps: 40 });
    }

    /// Draws one frame, and any picture asked for.
    fn frame(&mut self) -> Result<(), String> {
        self.frames += 1;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.frames as f64 / 60.0),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            events: std::mem::take(&mut self.person),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.pixels_per_point);
        self.app.tick();
        let mut output = self.ctx.run_ui(input, |ui| self.app.ui(ui));
        self.textures.append(std::mem::take(&mut output.textures_delta));
        if cfg!(debug_assertions) {
            self.warnings.extend(output.shapes.iter().flat_map(|s| warnings(&s.shape)));
        }
        let mut pictures = Vec::new();
        for command in output.viewport_output.remove(&ViewportId::ROOT).map(|v| v.commands).unwrap_or_default() {
            match command {
                ViewportCommand::InnerSize(size) => self.size = size.clamp(vec2(200.0, 150.0), vec2(8192.0, 8192.0)),
                ViewportCommand::Screenshot(callback) => pictures.push(callback),
                _ => {}
            }
        }
        if !pictures.is_empty() {
            let shapes = self.ctx.tessellate(output.shapes, output.pixels_per_point);
            let size = (self.size * output.pixels_per_point).round();
            let camera = match &mut self.camera {
                Some(camera) => camera,
                none => none.insert(Camera::new()?),
            };
            camera.textures(std::mem::take(&mut self.textures));
            let image = camera.take(&shapes, [size.x as u32, size.y as u32], output.pixels_per_point)?;
            for callback in pictures {
                callback.complete(image.clone());
            }
        }
        Ok(())
    }
}

fn warnings(shape: &egui::Shape) -> Vec<String> {
    match shape {
        egui::Shape::Vec(some) => some.iter().flat_map(warnings).collect(),
        egui::Shape::Text(text) if [" use of widget ID ", "PERF WARNING", "changed id between passes"].iter().any(|w| text.galley.text().contains(w)) => vec![text.galley.text().to_owned()],
        _ => Vec::new(),
    }
}
