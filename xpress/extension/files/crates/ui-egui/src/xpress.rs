//! The Xpress Survey panel: CAD Studio's survey and GIS tools, docked beside the drawing like Layers and
//! Properties (Survey ▸ Xpress Survey Panel, the toolbar's grid icon, or a tool typed on the command line).
//!
//! Not CADCraft's: the fork's recipe copies it in (xpress/extension/ on gameticharles/cadcraft's `xpress` branch).
//! A thin view over the engine's commands (crates/engine/src/cmd/xpress.rs): what a tool does goes through
//! `CadApp::run`, so it undoes, echoes on the command line and runs the same from a script or the control channel.

use egui::RichText;
use serde_json::{Value, json};

use crate::CadApp;
use crate::docking::Panel;

/// Typed names that open the panel at a tool, rather than running it with its defaults.
const TYPED: &[(&str, Tool)] = &[("contours", Tool::Contours), ("xcontours", Tool::Contours), ("xcon", Tool::Contours)];

/// Survey ▸ Xpress Survey Panel, the toolbar icon, and the tools typed on the command line open the panel.
pub fn route(app: &mut CadApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id == "ui.panel.survey" {
        return Some(open(app, None));
    }
    if !params.is_null() {
        return None;
    }
    let typed = id.to_ascii_lowercase();
    TYPED.iter().find(|(name, _)| *name == typed).map(|(_, tool)| open(app, Some(*tool)))
}

fn open(app: &mut CadApp, tool: Option<Tool>) -> Result<Value, String> {
    if let Some(tool) = tool {
        ASKED.with(|a| a.set(Some(tool)));
    }
    crate::docking::command(app, false, &json!({ "operation": "open", "panel": Panel::Survey.id() }))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Contours,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum From {
    /// The selection, or the whole drawing when nothing is selected.
    #[default]
    Selection,
    Layers,
}

#[derive(Clone, Debug)]
struct State {
    tool: Tool,
    from: From,
    layers: Vec<String>,
    minor: f64,
    major: f64,
    smooth: u32,
    labels: bool,
    auto_height: bool,
    height: f64,
    replace: bool,
    /// The last SURFACE.INFO.
    info: Option<Value>,
    /// What the last run said.
    said: Option<(bool, String)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tool: Tool::Contours,
            from: From::Selection,
            layers: Vec::new(),
            minor: 1.0,
            major: 5.0,
            smooth: 2,
            labels: true,
            auto_height: true,
            height: 1.0,
            replace: true,
            info: None,
            said: None,
        }
    }
}

fn state_id() -> egui::Id {
    egui::Id::unique("xpress-survey-panel")
}

thread_local! {
    /// A tool asked for (typed) before the panel is next drawn.
    static ASKED: std::cell::Cell<Option<Tool>> = const { std::cell::Cell::new(None) };
}

/// The panel's body.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let mut st: State = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    if let Some(tool) = ASKED.with(std::cell::Cell::take) {
        st.tool = tool;
    }
    let t = crate::theme::Tokens::get();
    ui.add_space(6.0);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
        ui.label(RichText::new(crate::tl!("Terrain")).strong());
        ui.add_space(2.0);
        if ui.selectable_label(st.tool == Tool::Contours, crate::tl!("Contours from Points")).clicked() {
            st.tool = Tool::Contours;
        }
        ui.separator();
        match st.tool {
            Tool::Contours => contours(app, ui, &mut st, &t),
        }
    });
    ui.data_mut(|d| d.insert_temp(state_id(), st));
}

/// The objects the tools read, as parameters.
fn source(st: &State) -> Value {
    match st.from {
        From::Selection => json!({}),
        From::Layers => json!({ "layers": st.layers }),
    }
}

fn layer_names(app: &CadApp) -> Vec<String> {
    app.session.doc().map(|d| d.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default()
}

fn contours(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &crate::theme::Tokens) {
    let has_doc = app.session.doc().is_ok();
    ui.label(RichText::new(crate::tl!("Points from")).color(t.text_dim));
    ui.horizontal(|ui| {
        ui.radio_value(&mut st.from, From::Selection, crate::tl!("Selection or all"));
        ui.radio_value(&mut st.from, From::Layers, crate::tl!("Layers"));
    });
    if st.from == From::Layers {
        egui::ScrollArea::vertical().id_salt("xpress-contour-layers").max_height(120.0).show(ui, |ui| {
            for name in layer_names(app) {
                let mut on = st.layers.iter().any(|l| l.eq_ignore_ascii_case(&name));
                if ui.checkbox(&mut on, &name).changed() {
                    st.layers.retain(|l| !l.eq_ignore_ascii_case(&name));
                    if on {
                        st.layers.push(name);
                    }
                }
            }
        });
    }
    ui.label(
        RichText::new(crate::tl!("Points, block references, 3D polyline vertices and polylines with an elevation. 3D polylines are kept as breaklines."))
            .small()
            .color(t.text_faint),
    );
    ui.add_space(4.0);
    if ui.add_enabled(has_doc, egui::Button::new(crate::tl!("Read the surface"))).clicked() {
        match app.run("surface.info", source(st)) {
            Ok(v) => {
                if let (Some(minor), Some(major)) = (v["interval"]["minor"].as_f64(), v["interval"]["major"].as_f64()) {
                    st.minor = minor;
                    st.major = major;
                }
                st.info = Some(v);
                st.said = None;
            }
            Err(e) => st.said = Some((false, e)),
        }
    }
    if let Some(v) = &st.info {
        egui::Grid::new("xpress-surface-info").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
            let row = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).color(t.text_dim));
                ui.label(v);
                ui.end_row();
            };
            row(ui, crate::tl!("Points"), v["points"].to_string());
            row(ui, crate::tl!("Triangles"), v["triangles"].to_string());
            row(ui, crate::tl!("Breaklines"), v["breaklines"].to_string());
            let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
            row(ui, crate::tl!("Elevations"), format!("{:.3} – {:.3}", f("minZ"), f("maxZ")));
            row(ui, crate::tl!("Plan area"), format!("{:.2}", f("area2d")));
            row(ui, crate::tl!("Surface area"), format!("{:.2}", f("area3d")));
        });
    }
    ui.add_space(6.0);
    egui::Grid::new("xpress-contour-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.label(crate::tl!("Interval"));
        ui.add(egui::DragValue::new(&mut st.minor).speed(0.05).range(0.001..=1000.0).max_decimals(3));
        ui.end_row();
        ui.label(crate::tl!("Major every"));
        ui.add(egui::DragValue::new(&mut st.major).speed(0.25).range(0.001..=5000.0).max_decimals(3));
        ui.end_row();
        ui.label(crate::tl!("Smoothing"));
        ui.add(egui::Slider::new(&mut st.smooth, 0..=4));
        ui.end_row();
        ui.label(crate::tl!("Label major contours"));
        ui.checkbox(&mut st.labels, "");
        ui.end_row();
        if st.labels {
            ui.label(crate::tl!("Label height"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.auto_height, crate::tl!("Auto"));
                ui.add_enabled(!st.auto_height, egui::DragValue::new(&mut st.height).speed(0.05).range(0.01..=1000.0));
            });
            ui.end_row();
        }
        ui.label(crate::tl!("Replace earlier contours"));
        ui.checkbox(&mut st.replace, "");
        ui.end_row();
    });
    st.major = st.major.max(st.minor);
    ui.add_space(6.0);
    if ui.add_enabled(has_doc, egui::Button::new(RichText::new(crate::tl!("Draw contours")).strong())).clicked() {
        let mut p = source(st);
        p["interval"] = json!(st.minor);
        p["major"] = json!(st.major);
        p["smooth"] = json!(st.smooth);
        p["labels"] = json!(st.labels);
        p["replace"] = json!(st.replace);
        if st.labels && !st.auto_height {
            p["labelHeight"] = json!(st.height);
        }
        st.said = Some(match app.run("contours", p) {
            Ok(v) => (
                true,
                crate::tf!(
                    "{n} contours at {levels} levels, {labels} labels",
                    n = v["contours"].to_string(),
                    levels = v["levels"].to_string(),
                    labels = v["labels"].to_string()
                ),
            ),
            Err(e) => (false, e),
        });
    }
    if let Some((ok, said)) = &st.said {
        ui.add_space(4.0);
        ui.label(RichText::new(said).color(if *ok { t.text_dim } else { t.warn }));
    }
}
