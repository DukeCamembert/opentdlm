//! **The viewer interface** (egui): the choices on the left (track, sky, darkness, car), the
//! scene information and car sheet on the right, the keys at the bottom.
//!
//! Changing a choice sets [`State::requested`]; `scene::rebuild` does the rest in the same frame.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use egui::{Color32, LayerId, RichText, Ui, UiBuilder};

use crate::camera::FreeArea;
use crate::images::{draw_map, Images, Source};
use crate::state::State;

/// The interface colours (dark, so they do not compete with the scene).
const ACCENT: Color32 = Color32::from_rgb(232, 190, 72);
const DIM: Color32 = Color32::from_rgb(150, 150, 150);

/// The menus hidden (`H`, or the top bar button): only the 3D scene shows, over the whole window.
/// In the «Images» tab the menus always show.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct HiddenMenus(pub bool);

/// `H` hides or shows the menus (only when egui does not want the keyboard).
pub fn toggle_menus(keys: Res<ButtonInput<KeyCode>>, mut hidden: ResMut<HiddenMenus>) {
    if keys.just_pressed(KeyCode::KeyH) {
        hidden.0 = !hidden.0;
    }
}

/// The style (once, on the first frame).
pub fn style(mut contexts: EguiContexts, mut done: Local<bool>) -> Result {
    if *done {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let mut s = (*ctx.global_style()).clone();
    s.visuals = egui::Visuals::dark();
    s.visuals.selection.bg_fill = Color32::from_rgb(120, 90, 20);
    s.visuals.hyperlink_color = ACCENT;
    s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    s.spacing.button_padding = egui::vec2(8.0, 4.0);
    for (_, f) in s.text_styles.iter_mut() {
        f.size *= 1.08;
    }
    ctx.set_global_style(s);
    *done = true;
    Ok(())
}

/// Draws the panels and measures the free area for the 3D camera.
pub fn panels(
    mut contexts: EguiContexts,
    mut state: ResMut<State>,
    mut area: ResMut<FreeArea>,
    mut reset: ResMut<crate::camera::ResetView>,
    mut images: ResMut<Images>,
    mut hidden: ResMut<HiddenMenus>,
    mut orbit: ResMut<crate::camera::Orbit>,
    camera: Query<&Transform, lm24_render_bevy::MainCamera>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    // The camera position, as `x,y,z` (to place objects on the track).
    let position = camera
        .single()
        .ok()
        .map(|t| t.translation)
        .map(|p| format!("{:.2},{:.2},{:.2}", p.x, p.y, p.z));
    if hidden.0 && !images.open {
        *area = FreeArea::default();
        return Ok(());
    }
    let mut root = Ui::new(
        ctx.clone(),
        "root".into(),
        UiBuilder::new()
            .layer_id(LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    let top = egui::Panel::top("top")
        .show(&mut root, |ui| top_bar(ui, &state, &mut images, &mut hidden))
        .response
        .rect
        .height();
    let bottom = egui::Panel::bottom("bottom")
        .show(&mut root, |ui| {
            ui.horizontal_wrapped(|ui| {
                if images.open {
                    ui.label(RichText::new("Images:").color(ACCENT));
                    ui.label("pick on the left · set the scale on the right (0 = fit)");
                } else {
                    ui.label(RichText::new("Camera:").color(ACCENT));
                    ui.label(
                        "right button + drag = turn · wheel = zoom · W A S D = move · \
                         Space / Ctrl = up / down · Shift = faster · R = reset the view · \
                         H = hide / show the menus",
                    );
                    if let Some(p) = &position {
                        ui.label(RichText::new("Position:").color(ACCENT));
                        // Selectable, to copy it.
                        ui.add(egui::Label::new(p.as_str()).selectable(true));
                    }
                }
            });
        })
        .response
        .rect
        .height();
    let left = egui::Panel::left("choices")
        .resizable(true)
        .default_size(280.0)
        .show(&mut root, |ui| {
            if images.open {
                image_choices(ui, &mut state, &mut images)
            } else {
                choices(ui, &mut state, &mut reset, &mut orbit)
            }
        })
        .response
        .rect
        .width();
    let right = egui::Panel::right("information")
        .resizable(true)
        .default_size(340.0)
        .show(&mut root, |ui| {
            if images.open {
                image_information(ui, &mut images)
            } else {
                information(ui, &state)
            }
        })
        .response
        .rect
        .width();
    if images.open {
        images.update_list(&state);
        images.decode(&state, ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_gray(24)))
            .show(&mut root, |ui| image_area(ui, &images));
    }

    *area = FreeArea {
        left,
        right,
        top,
        bottom,
    };
    Ok(())
}

fn top_bar(ui: &mut Ui, state: &State, images: &mut Images, hidden: &mut HiddenMenus) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("lm24 · viewer").strong().color(ACCENT));
        ui.separator();
        ui.selectable_value(&mut images.open, false, "3D scene");
        ui.selectable_value(&mut images.open, true, "Images");
        if !images.open && ui.button("Hide menus (H)").clicked() {
            hidden.0 = true;
        }
        ui.separator();
        match state.current_track() {
            Some(p) => ui.label(RichText::new(&p.dir_name).strong()),
            None => ui.label("no track"),
        };
        if let Some(k) = state.car.and_then(|i| state.cars.get(i)) {
            ui.label("·");
            ui.label(RichText::new(&k.section).strong());
            if !k.readable.is_empty() {
                ui.label(RichText::new(&k.readable).color(DIM));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("installation: {}", state.root.display())).color(DIM));
        });
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).strong().color(ACCENT));
}

fn choices(
    ui: &mut Ui,
    state: &mut State,
    reset: &mut crate::camera::ResetView,
    orbit: &mut crate::camera::Orbit,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        // --- The track -----------------------------------------------------------------------
        heading(ui, "Track");
        if state.tracks.is_empty() {
            ui.colored_label(
                Color32::LIGHT_RED,
                "No track installed. Set LM24_GAME_DIR to the game folder.",
            );
        }
        let mut new_track = None;
        egui::Grid::new("tracks").num_columns(4).spacing([4.0, 4.0]).show(ui, |ui| {
            for (i, p) in state.tracks.iter().enumerate() {
                let text = format!("{:02}", p.number);
                if ui
                    .selectable_label(i == state.track, RichText::new(text).monospace())
                    .on_hover_text(&p.dir_name)
                    .clicked()
                    && i != state.track
                {
                    new_track = Some(i);
                }
                if i % 4 == 3 {
                    ui.end_row();
                }
            }
        });
        if let Some(i) = new_track {
            state.track = i;
            state.requested = true;
        }

        // --- Sky and darkness ----------------------------------------------------------------
        heading(ui, "Sky");
        let current = match state.sky.and_then(|i| state.skies.get(i)) {
            Some(c) => format!("{} · {}", c.index, c.name),
            None => "the condition's (june.ws)".to_string(),
        };
        let mut new_sky = state.sky;
        egui::ComboBox::from_id_salt("sky")
            .selected_text(current)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut new_sky, None, "the condition's (june.ws)");
                for (i, c) in state.skies.iter().enumerate() {
                    ui.selectable_value(&mut new_sky, Some(i), format!("{} · {}", c.index, c.name));
                }
            });
        if new_sky != state.sky {
            state.sky = new_sky;
            state.requested = true;
        }
        let mut darkness = state.darkness;
        let r = ui
            .add(egui::Slider::new(&mut darkness, 0..=255).text("darkness"))
            .on_hover_text("0 = day. Above 0 the lit night version is drawn (the 2nd pass).");
        if darkness != state.darkness {
            state.darkness = darkness;
        }
        // Rebuild only on release (each build takes a moment).
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            state.requested = true;
        }

        // --- The car -------------------------------------------------------------------------
        heading(ui, "Car");
        let mut with_car = state.car.is_some();
        if ui.checkbox(&mut with_car, "put a car on the grid").changed() {
            state.car = if with_car { Some(0) } else { None };
            state.requested = true;
        }
        if with_car {
            ui.add(
                egui::TextEdit::singleline(&mut state.filter)
                    .hint_text("search (number, team, model)")
                    .desired_width(f32::INFINITY),
            );
            let filter = state.filter.to_lowercase();
            let mut new = None;
            // The previous / next car of the visible list (with the filter), wrapping at the ends.
            let visible: Vec<usize> = state
                .cars
                .iter()
                .enumerate()
                .filter(|(_, k)| {
                    filter.is_empty()
                        || k.section.to_lowercase().contains(&filter)
                        || k.readable.to_lowercase().contains(&filter)
                })
                .map(|(i, _)| i)
                .collect();
            ui.horizontal(|ui| {
                let step = if ui.button("◀ Previous").clicked() {
                    Some(-1)
                } else if ui.button("Next ▶").clicked() {
                    Some(1)
                } else {
                    None
                };
                if let (Some(step), false) = (step, visible.is_empty()) {
                    let n = visible.len() as i64;
                    let j = match visible.iter().position(|&i| Some(i) == state.car) {
                        Some(p) => (p as i64 + step).rem_euclid(n),
                        None if step > 0 => 0,
                        None => n - 1,
                    };
                    new = Some(visible[j as usize]);
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("cars")
                .max_height(360.0)
                .show(ui, |ui| {
                    for (i, k) in state.cars.iter().enumerate() {
                        if !filter.is_empty()
                            && !k.section.to_lowercase().contains(&filter)
                            && !k.readable.to_lowercase().contains(&filter)
                        {
                            continue;
                        }
                        let text = if k.readable.is_empty() {
                            RichText::new(&k.section)
                        } else {
                            RichText::new(format!("{}  {}", k.section, k.readable))
                        };
                        if ui.selectable_label(state.car == Some(i), text).clicked()
                            && state.car != Some(i)
                        {
                            new = Some(i);
                        }
                    }
                });
            if let Some(i) = new.filter(|&i| state.car != Some(i)) {
                state.car = Some(i);
                state.requested = true;
            }

            // The LOD strip: rebuilds the scene.
            let lod_name = |l: Option<u32>| match l {
                None => "the game's (close, the finest)".to_string(),
                Some(0) => "0 · the finest".to_string(),
                Some(3) => "3 · the coarsest".to_string(),
                Some(n) => n.to_string(),
            };
            let mut lod = state.car_lod;
            egui::ComboBox::from_label("car LOD")
                .selected_text(lod_name(lod))
                .show_ui(ui, |ui| {
                    for l in [None, Some(0), Some(1), Some(2), Some(3)] {
                        ui.selectable_value(&mut lod, l, lod_name(l));
                    }
                })
                .response
                .on_hover_text(
                    "Each car has 4 models, from the finest (0) to the coarsest (3). The game \
                     switches model by the distance to the camera; here the chosen one stays. \
                     LM24_CAR_LOD, if set, wins over this choice.",
                );
            if lod != state.car_lod {
                state.car_lod = lod;
                state.requested = true;
            }

            // --- Car effects (no scene rebuild) ------------------------------------------------
            heading(ui, "Car effects");
            ui.checkbox(&mut state.headlights, "headlights on");
            ui.add(egui::Slider::new(&mut state.brakes, 0..=0x1000).text("brake temperature"))
                .on_hover_text(
                    "The disc colour: 0 = cold (black); from 1024 up it is at its maximum. \
                     Daylight hides most of it; at night it shows in full.",
                );
            ui.add(
                egui::Slider::new(&mut state.damage, 0..=crate::effects::MAX_DAMAGE)
                    .text("damage (12 zones)"),
            )
            .on_hover_text(
                "The same value in the 12 body zones: the bodywork dents and broken lights \
                 go out, as in the game.",
            );
        }

        // --- Drawing (no scene rebuild) ----------------------------------------------------------
        heading(ui, "Drawing");
        ui.checkbox(&mut state.wireframe, "triangle edges (wireframe)")
            .on_hover_text("The edges of every triangle drawn over the scene.");
        ui.checkbox(&mut state.bilinear, "bilinear filtering").on_hover_text(
            "On: textures are smoothed between pixels. Off: each texture pixel shows as a \
             square (the nearest pixel).",
        );

        ui.add_space(8.0);
        ui.separator();
        let text = if orbit.on { "Stop the orbit" } else { "Orbit around the car" };
        if ui.button(text).clicked() {
            orbit.on = !orbit.on;
        }
        ui.add(
            egui::Slider::new(&mut orbit.degrees_per_second, -120.0..=120.0)
                .text("speed (°/s)")
                .fixed_decimals(0),
        )
        .on_hover_text("Degrees per second; negative turns the other way.");
        if ui.button("Reset the view (R)").clicked() {
            reset.0 = true;
        }
    });
}

fn information(ui: &mut Ui, state: &State) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        if let Some(e) = &state.error {
            heading(ui, "Error");
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        let Some(info) = &state.info else {
            ui.label("Building the scene…");
            return;
        };
        if let Some(f) = &info.sheet {
            heading(ui, &format!("{} sheet", f.name));
            table(ui, "sheet", &f.rows());
            if let Some(p) = &info.start {
                ui.label(RichText::new(format!("Place: {p}")).color(DIM));
            }
            ui.separator();
        }
        heading(ui, "Drawing");
        table(
            ui,
            "drawing",
            &info
                .drawing
                .iter()
                .map(|(k, v)| (*k, v.clone()))
                .collect::<Vec<_>>(),
        );
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Engine scene (draw order)")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(RichText::new(&info.scene).monospace().small());
            });
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "The track and the car are drawn by the same code as the game (lm24-render-bevy). \
                 Left out: the race, the lighting recomputed every frame and the culling of \
                 cells by the car's position; the viewer shows the whole track.",
            )
            .small()
            .color(DIM),
        );
    });
}

fn table(ui: &mut Ui, id: &str, rows: &[(&'static str, String)]) {
    egui::Grid::new(id)
        .num_columns(2)
        .striped(true)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            for (k, v) in rows {
                ui.label(RichText::new(*k).color(DIM));
                ui.add(egui::Label::new(v.as_str()).wrap());
                ui.end_row();
            }
        });
}

fn image_choices(ui: &mut Ui, state: &mut State, images: &mut Images) {
    heading(ui, "Source");
    egui::ComboBox::from_id_salt("source")
        .selected_text(images.source.name())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for f in Source::ALL {
                ui.selectable_value(&mut images.source, f, f.name());
            }
        });
    if images.source == Source::Folder {
        let r = ui.add(
            egui::TextEdit::singleline(&mut images.folder)
                .hint_text("C:\\folder\\with\\images")
                .desired_width(f32::INFINITY),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Read the folder").clicked() || enter {
            images.folder_reads += 1;
        }
    }
    if matches!(images.source, Source::TrackTex | Source::Script) {
        let mut new = state.track;
        egui::ComboBox::from_id_salt("image_track")
            .selected_text(state.current_track().map(|p| p.dir_name.clone()).unwrap_or_default())
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (i, p) in state.tracks.iter().enumerate() {
                    ui.selectable_value(&mut new, i, &p.dir_name);
                }
            });
        if new != state.track {
            // The 3D scene follows the same track when you go back to it.
            state.track = new;
            state.requested = true;
        }
    }
    if images.source != Source::Script {
        ui.add(
            egui::TextEdit::singleline(&mut images.filter)
                .hint_text("search by name")
                .desired_width(f32::INFINITY),
        );
    }
    ui.separator();
    let filter = images.filter.to_lowercase();
    let mut new = None;
    egui::ScrollArea::vertical().id_salt("image_list").show(ui, |ui| {
        for (i, e) in images.list.iter().enumerate() {
            if !filter.is_empty() && !e.name.to_lowercase().contains(&filter) {
                continue;
            }
            let mut text = RichText::new(&e.name);
            if images.source == Source::Script {
                text = text.color(crate::images::marker_color(&e.name));
            }
            let r = ui.selectable_label(images.chosen == Some(i), text);
            let r = if e.note.is_empty() { r } else { r.on_hover_text(&e.note) };
            if r.clicked() {
                new = Some(i);
            }
        }
    });
    if let Some(i) = new {
        // On the map, clicking the same type again removes the highlight.
        images.chosen = if images.source == Source::Script && images.chosen == Some(i) {
            None
        } else {
            Some(i)
        };
    }
}

fn image_information(ui: &mut Ui, images: &mut Images) {
    if let Some(e) = &images.error {
        heading(ui, "Error");
        ui.colored_label(Color32::LIGHT_RED, e);
    }
    if images.source == Source::Script {
        heading(ui, "Script map");
        table(ui, "types", &[("Points", images.markers.len().to_string())]);
        ui.label(
            RichText::new(
                "Positions of the .ls commands in the game world. The line joins the \
                 CAMERAFOLLOW points in file order. Pick a type on the left to highlight it.",
            )
            .small()
            .color(DIM),
        );
        return;
    }
    heading(ui, "Image");
    table(ui, "detail", &images.detail);
    ui.add_space(6.0);
    ui.add(egui::Slider::new(&mut images.scale, 0.0..=8.0).step_by(0.5).text("scale"));
    ui.label(RichText::new("0 = fit the area").small().color(DIM));
}

fn image_area(ui: &mut Ui, images: &Images) {
    if images.source == Source::Script {
        let highlight = images
            .chosen
            .and_then(|i| images.list.get(i))
            .map(|e| e.name.as_str());
        draw_map(ui, &images.markers, highlight);
        return;
    }
    let Some(t) = &images.texture else {
        ui.centered_and_justified(|ui| ui.label(RichText::new("no image").color(DIM)));
        return;
    };
    let [w, h] = images.size;
    let free = ui.available_size();
    let scale = if images.scale > 0.0 {
        images.scale
    } else {
        (free.x / w as f32).min(free.y / h as f32).max(0.01)
    };
    let size = egui::vec2(w as f32 * scale, h as f32 * scale);
    egui::ScrollArea::both().show(ui, |ui| {
        ui.centered_and_justified(|ui| {
            ui.add(egui::Image::new((t.id(), size)).fit_to_exact_size(size));
        });
    });
}
