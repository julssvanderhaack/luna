//! Demostración del terminal integrado: `cargo run -p luna-term --example demo [shell]`.

use luna_term::{TermEvent, Terminal};

struct Demo {
    term: Option<Terminal>,
    status: String,
    dark: bool,
}

impl eframe::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        egui::Panel::top("barra").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Tema").clicked() {
                    self.dark = !self.dark;
                }
                if ui.button("Seguir a C:\\Windows").clicked() {
                    if let Some(t) = &mut self.term {
                        t.follow(std::path::Path::new("C:\\Windows"));
                        t.focus();
                    }
                }
                ui.label(&self.status);
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(t) = &mut self.term {
                for ev in t.show(ui) {
                    match ev {
                        TermEvent::Exited => self.status = "terminado".into(),
                        TermEvent::Failed(why) => self.status = why,
                        TermEvent::Cwd(p) => self.status = format!("carpeta: {}", p.display()),
                        // La demostración no tiene menú: el clic derecho no hace nada aquí.
                        TermEvent::ContextMenu(_) => {}
                    }
                }
                if self.status == "terminado" {
                    self.term = None;
                }
            } else {
                ui.label("El shell terminó.");
            }
        });
    }
}

fn main() -> eframe::Result {
    let shell = std::env::args().nth(1).unwrap_or_default();
    let cwd = std::env::current_dir().unwrap();
    let mut term = Terminal::new(&cwd, &shell).expect("terminal");
    term.focus();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 560.0]).with_title("luna-term demo"),
        ..Default::default()
    };
    eframe::run_native(
        "luna-term-demo",
        options,
        Box::new(|_| Ok(Box::new(Demo { term: Some(term), status: String::new(), dark: true }))),
    )
}
