use super::*;
use media::annotation::Field;

pub(super) struct Editor {
    field: Field,
    file: PathBuf,
    path: PathBuf,
    original: String,
    draft: String,
    pending: Option<mpsc::Receiver<bool>>,
    failed: bool,
    focus: bool,
}
impl Editor {
    pub(super) fn button(slot: &mut Option<Self>, ui: &mut Ui, clip: &Clip, field: Field) {
        let (label, data) = match field {
            Field::Name => ("Rename", &clip.name),
        };
        if ui
            .add_enabled(data.is_some(), Button::new(label).small())
            .on_disabled_hover_text("Local information unavailable. Refresh the library.")
            .clicked()
            && let Some((path, text)) = data
        {
            *slot = Some(Self {
                field,
                file: clip.file.clone(),
                path: path.clone(),
                original: text.clone(),
                draft: text.clone(),
                pending: None,
                failed: false,
                focus: true,
            });
        }
    }
}
impl App {
    pub(super) fn edit_recording(&mut self, ctx: &Context) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        if let Some(rx) = &editor.pending {
            match rx.try_recv() {
                Ok(true) => {
                    self.editor = None;
                    self.refresh();
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80))
                }
                _ => {
                    editor.failed = true;
                    editor.pending = None;
                }
            }
        }
        let mut close = false;
        let dialog = Modal::new(Id::new("recording-text")).show(ctx, |ui| {
            ui.set_width(390.);
            ui.add_enabled_ui(editor.pending.is_none(), |ui| {
                let field = editor.field;
                let input = match field {
                    Field::Name => {
                        ui.heading("Recording name");
                        ui.label(
                            "Only the library name changes. Clear it to restore the original.",
                        );
                        TextEdit::singleline(&mut editor.draft).hint_text("Name this play")
                    }
                };
                let response = ui.add(input.desired_width(f32::INFINITY).char_limit(field.limit()));
                if editor.focus {
                    response.request_focus();
                    editor.focus = false;
                }
                ui.weak(format!(
                    "{} / {}",
                    editor.draft.chars().count(),
                    field.limit()
                ));
                if editor.failed {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Could not save. Check storage or refresh the library.",
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(editor.draft.trim() != editor.original, Button::new("Save"))
                        .clicked()
                    {
                        let (file, path, original, value) = (
                            editor.file.clone(),
                            editor.path.clone(),
                            editor.original.clone(),
                            editor.draft.clone(),
                        );
                        let (tx, rx) = mpsc::channel();
                        editor.pending = Some(rx);
                        editor.failed = false;
                        if std::thread::Builder::new()
                            .spawn(move || {
                                let _ =
                                    tx.send(field.save(&file, &path, &original, &value).is_ok());
                            })
                            .is_err()
                        {
                            editor.pending = None;
                            editor.failed = true;
                        }
                        ctx.request_repaint();
                    }
                    close = ui.button("Cancel").clicked();
                });
            });
        });
        if editor.pending.is_none() && (close || dialog.should_close()) {
            self.editor = None;
        }
    }
}
