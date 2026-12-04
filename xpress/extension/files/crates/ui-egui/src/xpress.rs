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
use crate::theme::Tokens;

/// Typed names that open the panel at a tool, rather than running it with its defaults.
const TYPED: &[(&str, Tool)] = &[
    ("contours", Tool::Contours),
    ("xcontours", Tool::Contours),
    ("xcon", Tool::Contours),
    ("spotheights", Tool::Spots),
    ("xspot", Tool::Spots),
    ("gridheights", Tool::Grid),
    ("xgrid", Tool::Grid),
    ("volumes", Tool::Volumes),
    ("xvol", Tool::Volumes),
    ("cutfill", Tool::Volumes),
    ("profile", Tool::Profile),
    ("xprof", Tool::Profile),
    ("xsections", Tool::Sections),
    ("xsec", Tool::Sections),
    ("crosssections", Tool::Sections),
];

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

thread_local! {
    /// A tool asked for (typed) before the panel is next drawn.
    static ASKED: std::cell::Cell<Option<Tool>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Contours,
    Spots,
    Grid,
    Volumes,
    Profile,
    Sections,
}

impl Tool {
    const TERRAIN: [Tool; 6] = [Tool::Contours, Tool::Spots, Tool::Grid, Tool::Volumes, Tool::Profile, Tool::Sections];
    fn label(self) -> &'static str {
        match self {
            Tool::Contours => crate::tl!("Contours from Points"),
            Tool::Spots => crate::tl!("Spot Heights"),
            Tool::Grid => crate::tl!("Grid of Heights"),
            Tool::Volumes => crate::tl!("Earthwork Volumes"),
            Tool::Profile => crate::tl!("Profile"),
            Tool::Sections => crate::tl!("Cross Sections"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum From {
    /// The selection, or the whole drawing when nothing is selected.
    #[default]
    Selection,
    Layers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Design {
    #[default]
    Level,
    Surface,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Units {
    #[default]
    Drawing,
    Metres,
    /// Ghana National Grid: Gold Coast feet on the grid, heights in metres.
    GhanaFeet,
}

#[derive(Clone, Debug)]
struct State {
    tool: Tool,
    from: From,
    layers: Vec<String>,
    design_layers: Vec<String>,
    boundary: Option<String>,
    alignment: Option<String>,
    // Contours
    minor: f64,
    major: f64,
    smooth: u32,
    labels: bool,
    auto_height: bool,
    height: f64,
    replace: bool,
    info: Option<Value>,
    // Spot heights and the grid
    density: usize,
    decimals: u32,
    marker: bool,
    auto_spacing: bool,
    spacing: f64,
    // Volumes
    design: Design,
    datum: f64,
    grade: f64,
    fall: f64,
    compaction: f64,
    units: Units,
    figures: Option<Value>,
    // Profile and sections
    vexag: f64,
    every: f64,
    left: f64,
    right: f64,
    section_vexag: f64,
    columns: u32,
    with_design: bool,
    /// What the last run said.
    said: Option<(bool, String)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tool: Tool::Contours,
            from: From::Selection,
            layers: Vec::new(),
            design_layers: Vec::new(),
            boundary: None,
            alignment: None,
            minor: 1.0,
            major: 5.0,
            smooth: 2,
            labels: true,
            auto_height: true,
            height: 1.0,
            replace: true,
            info: None,
            density: 0,
            decimals: 2,
            marker: false,
            auto_spacing: true,
            spacing: 10.0,
            design: Design::Level,
            datum: 0.0,
            grade: 0.0,
            fall: 180.0,
            compaction: 1.0,
            units: Units::Drawing,
            figures: None,
            vexag: 10.0,
            every: 20.0,
            left: 15.0,
            right: 15.0,
            section_vexag: 1.0,
            columns: 3,
            with_design: false,
            said: None,
        }
    }
}

fn state_id() -> egui::Id {
    egui::Id::unique("xpress-survey-panel")
}

/// The panel's body.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let mut st: State = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    if let Some(tool) = ASKED.with(std::cell::Cell::take) {
        st.tool = tool;
    }
    let t = Tokens::get();
    ui.add_space(6.0);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
        ui.label(RichText::new(crate::tl!("Terrain")).strong());
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            for tool in Tool::TERRAIN {
                if ui.selectable_label(st.tool == tool, tool.label()).clicked() && st.tool != tool {
                    st.tool = tool;
                    st.said = None;
                }
            }
        });
        ui.separator();
        match st.tool {
            Tool::Contours => contours(app, ui, &mut st, &t),
            Tool::Spots => spots(app, ui, &mut st, &t),
            Tool::Grid => grid(app, ui, &mut st, &t),
            Tool::Volumes => volumes(app, ui, &mut st, &t),
            Tool::Profile => profile(app, ui, &mut st, &t),
            Tool::Sections => sections(app, ui, &mut st, &t),
        }
        if let Some((ok, said)) = &st.said {
            ui.add_space(4.0);
            ui.label(RichText::new(said).color(if *ok { t.text_dim } else { t.warn }));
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

/// The ground for a tool that works with a picked line (selected to pick it): the whole drawing, or layers.
fn ground_source(st: &State) -> Value {
    match st.from {
        From::Selection => json!({ "handles": [] }),
        From::Layers => json!({ "layers": st.layers }),
    }
}

fn layer_names(app: &CadApp) -> Vec<String> {
    app.session.doc().map(|d| d.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default()
}

fn has_doc(app: &CadApp) -> bool {
    app.session.doc().is_ok()
}

/// Ticks for the drawing's layers, into `chosen`.
fn layer_ticks(app: &CadApp, ui: &mut egui::Ui, salt: &str, chosen: &mut Vec<String>) {
    egui::ScrollArea::vertical().id_salt(salt).max_height(120.0).show(ui, |ui| {
        for name in layer_names(app) {
            let mut on = chosen.iter().any(|l| l.eq_ignore_ascii_case(&name));
            if ui.checkbox(&mut on, &name).changed() {
                chosen.retain(|l| !l.eq_ignore_ascii_case(&name));
                if on {
                    chosen.push(name);
                }
            }
        }
    });
}

fn points_from(app: &CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens, what: &str) {
    ui.label(RichText::new(what).color(t.text_dim));
    // The ground tools pick a line by selecting it, so their "selection" is the whole drawing.
    let whole = what != crate::tl!("Points from");
    ui.horizontal(|ui| {
        ui.radio_value(&mut st.from, From::Selection, if whole { crate::tl!("Whole drawing") } else { crate::tl!("Selection or all") });
        ui.radio_value(&mut st.from, From::Layers, crate::tl!("Layers"));
    });
    if st.from == From::Layers {
        layer_ticks(app, ui, "xpress-ground-layers", &mut st.layers);
    }
}

/// A line object picked by selecting it and pressing "Use selected": its handle, shown, with a way to clear it.
fn picked_line(app: &CadApp, ui: &mut egui::Ui, label: &str, slot: &mut Option<String>, t: &Tokens) {
    ui.horizontal(|ui| {
        ui.label(label);
        match slot.as_deref() {
            Some(h) => {
                ui.label(RichText::new(h).monospace());
                if ui.small_button("×").on_hover_text(crate::tl!("Clear")).clicked() {
                    *slot = None;
                }
            }
            None => {
                ui.label(RichText::new(crate::tl!("none")).color(t.text_faint));
            }
        }
        let first = app.session.selection().first().map(|h| h.hex());
        if ui.add_enabled(first.is_some(), egui::Button::new(crate::tl!("Use selected")).small()).clicked() {
            *slot = first;
        }
    });
}

fn run(app: &mut CadApp, st: &mut State, id: &str, p: Value, done: impl FnOnce(&Value) -> String) -> Option<Value> {
    match app.run(id, p) {
        Ok(v) => {
            st.said = Some((true, done(&v)));
            Some(v)
        }
        Err(e) => {
            st.said = Some((false, e));
            None
        }
    }
}

fn grid_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(label);
    add(ui);
    ui.end_row();
}

fn contours(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    points_from(app, ui, st, t, crate::tl!("Points from"));
    ui.label(
        RichText::new(crate::tl!("Points, block references, 3D polyline vertices and polylines with an elevation. 3D polylines are kept as breaklines."))
            .small()
            .color(t.text_faint),
    );
    ui.add_space(4.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Read the surface"))).clicked() {
        match app.run("surface.info", source(st)) {
            Ok(v) => {
                if let (Some(minor), Some(major)) = (v["interval"]["minor"].as_f64(), v["interval"]["major"].as_f64()) {
                    st.minor = minor;
                    st.major = major;
                }
                if let (Some(lo), Some(hi)) = (v["minZ"].as_f64(), v["maxZ"].as_f64()) {
                    st.datum = ((lo + hi) / 2.0 * 100.0).round() / 100.0;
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
        grid_row(ui, crate::tl!("Interval"), |ui| {
            ui.add(egui::DragValue::new(&mut st.minor).speed(0.05).range(0.001..=1000.0).max_decimals(3));
        });
        grid_row(ui, crate::tl!("Major every"), |ui| {
            ui.add(egui::DragValue::new(&mut st.major).speed(0.25).range(0.001..=5000.0).max_decimals(3));
        });
        grid_row(ui, crate::tl!("Smoothing"), |ui| {
            ui.add(egui::Slider::new(&mut st.smooth, 0..=4));
        });
        grid_row(ui, crate::tl!("Label major contours"), |ui| {
            ui.checkbox(&mut st.labels, "");
        });
        if st.labels {
            grid_row(ui, crate::tl!("Label height"), |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut st.auto_height, crate::tl!("Auto"));
                    ui.add_enabled(!st.auto_height, egui::DragValue::new(&mut st.height).speed(0.05).range(0.01..=1000.0));
                });
            });
        }
        grid_row(ui, crate::tl!("Replace earlier contours"), |ui| {
            ui.checkbox(&mut st.replace, "");
        });
    });
    st.major = st.major.max(st.minor);
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Draw contours")).strong())).clicked() {
        let mut p = source(st);
        p["interval"] = json!(st.minor);
        p["major"] = json!(st.major);
        p["smooth"] = json!(st.smooth);
        p["labels"] = json!(st.labels);
        p["replace"] = json!(st.replace);
        if st.labels && !st.auto_height {
            p["labelHeight"] = json!(st.height);
        }
        run(app, st, "contours", p, |v| {
            crate::tf!(
                "{n} contours at {levels} levels, {labels} labels",
                n = v["contours"].to_string(),
                levels = v["levels"].to_string(),
                labels = v["labels"].to_string()
            )
        });
    }
}

fn spots(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    points_from(app, ui, st, t, crate::tl!("Points from"));
    ui.add_space(4.0);
    const DENSITY: [&str; 4] = ["all", "medium", "low", "sparse"];
    let names = [crate::tl!("All"), crate::tl!("70%"), crate::tl!("50%"), crate::tl!("20%")];
    egui::Grid::new("xpress-spot-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Label"), |ui| {
            egui::ComboBox::from_id_salt("xpress-spot-density").selected_text(names[st.density.min(3)]).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut st.density, i, *n);
                }
            });
        });
        grid_row(ui, crate::tl!("Decimals"), |ui| {
            ui.add(egui::DragValue::new(&mut st.decimals).range(0..=4));
        });
        grid_row(ui, crate::tl!("Cross at each point"), |ui| {
            ui.checkbox(&mut st.marker, "");
        });
    });
    ui.label(RichText::new(crate::tl!("A share keeps the highest and lowest points first, spread out, as Xpress Survey's plans do.")).small().color(t.text_faint));
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Label spot heights")).strong())).clicked() {
        let mut p = source(st);
        p["density"] = json!(DENSITY[st.density.min(3)]);
        p["decimals"] = json!(st.decimals);
        p["marker"] = json!(st.marker);
        run(app, st, "spotheights", p, |v| crate::tf!("{n} of {of} points labelled", n = v["labels"].to_string(), of = v["of"].to_string()));
    }
}

fn grid(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    points_from(app, ui, st, t, crate::tl!("Ground from"));
    picked_line(app, ui, crate::tl!("Boundary"), &mut st.boundary, t);
    egui::Grid::new("xpress-grid-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Spacing"), |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.auto_spacing, crate::tl!("Auto"));
                ui.add_enabled(!st.auto_spacing, egui::DragValue::new(&mut st.spacing).speed(0.5).range(0.01..=100_000.0));
            });
        });
        grid_row(ui, crate::tl!("Decimals"), |ui| {
            ui.add(egui::DragValue::new(&mut st.decimals).range(0..=4));
        });
    });
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Draw the grid of heights")).strong())).clicked() {
        let mut p = ground_source(st);
        p["decimals"] = json!(st.decimals);
        if !st.auto_spacing {
            p["spacing"] = json!(st.spacing);
        }
        if let Some(b) = &st.boundary {
            p["boundary"] = json!(b);
        }
        if let Some(v) = run(app, st, "gridheights", p, |v| crate::tf!("{n} nodes every {spacing}", n = v["nodes"].to_string(), spacing = v["spacing"].to_string()))
            && let Some(sp) = v["spacing"].as_f64()
        {
            st.spacing = sp;
        }
    }
}

fn units(st: &State) -> Option<Value> {
    match st.units {
        Units::Drawing => None,
        Units::Metres => Some(json!({ "h": 1.0, "v": 1.0 })),
        Units::GhanaFeet => Some(json!({ "h": 0.304_799_710_181_508_8, "v": 1.0 })),
    }
}

fn volume_params(st: &State) -> Value {
    let mut p = ground_source(st);
    match st.design {
        Design::Level => {
            p["datum"] = json!(st.datum);
            p["grade"] = json!(st.grade);
            p["fallAzimuth"] = json!(st.fall);
        }
        Design::Surface => p["designLayers"] = json!(st.design_layers),
    }
    if let Some(b) = &st.boundary {
        p["boundary"] = json!(b);
    }
    p["compaction"] = json!(st.compaction);
    if let Some(u) = units(st) {
        p["units"] = u;
    }
    p
}

fn volumes(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    points_from(app, ui, st, t, crate::tl!("Ground from"));
    ui.label(RichText::new(crate::tl!("Design")).color(t.text_dim));
    ui.horizontal(|ui| {
        ui.radio_value(&mut st.design, Design::Level, crate::tl!("A pad"));
        ui.radio_value(&mut st.design, Design::Surface, crate::tl!("A surface on other layers"));
    });
    match st.design {
        Design::Level => {
            egui::Grid::new("xpress-pad").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                grid_row(ui, crate::tl!("Pad level"), |ui| {
                    ui.add(egui::DragValue::new(&mut st.datum).speed(0.05).max_decimals(3));
                });
                grid_row(ui, crate::tl!("Grade %"), |ui| {
                    ui.add(egui::DragValue::new(&mut st.grade).speed(0.1).range(-100.0..=100.0).max_decimals(2));
                });
                if st.grade.abs() > 1e-9 {
                    grid_row(ui, crate::tl!("Falling toward (°)"), |ui| {
                        ui.add(egui::DragValue::new(&mut st.fall).speed(1.0).range(0.0..=360.0));
                    });
                }
            });
        }
        Design::Surface => layer_ticks(app, ui, "xpress-design-layers", &mut st.design_layers),
    }
    picked_line(app, ui, crate::tl!("Boundary"), &mut st.boundary, t);
    egui::Grid::new("xpress-volume-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Fill factor"), |ui| {
            ui.add(egui::DragValue::new(&mut st.compaction).speed(0.01).range(0.5..=3.0).max_decimals(3));
        });
        grid_row(ui, crate::tl!("Units"), |ui| {
            let names = [crate::tl!("Drawing units"), crate::tl!("Metres"), crate::tl!("Gold Coast feet, heights in metres")];
            let at = match st.units {
                Units::Drawing => 0,
                Units::Metres => 1,
                Units::GhanaFeet => 2,
            };
            egui::ComboBox::from_id_salt("xpress-volume-units").selected_text(names[at]).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.units, Units::Drawing, names[0]);
                ui.selectable_value(&mut st.units, Units::Metres, names[1]);
                ui.selectable_value(&mut st.units, Units::GhanaFeet, names[2]);
            });
        });
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Compute volumes")).strong())).clicked() {
            let p = volume_params(st);
            st.figures = run(app, st, "volumes", p, |v| {
                crate::tf!("Cut {cut}, fill {fill}", cut = format!("{:.3}", v["cut"].as_f64().unwrap_or(0.0)), fill = format!("{:.3}", v["fill"].as_f64().unwrap_or(0.0)))
            });
        }
        if st.design == Design::Level
            && ui
                .add_enabled(has_doc(app), egui::Button::new(crate::tl!("Balance the pad")))
                .on_hover_text(crate::tl!("Find the pad level where cut equals fill × the fill factor"))
                .clicked()
        {
            let mut p = volume_params(st);
            p["balance"] = json!(true);
            p["report"] = json!(false);
            p["daylight"] = json!(false);
            p["replace"] = json!(false);
            if let Some(v) = run(app, st, "volumes", p, |v| crate::tf!("Balanced at {z}", z = format!("{:.3}", v["balancedDatum"].as_f64().unwrap_or(0.0))))
                && let Some(z) = v["balancedDatum"].as_f64()
            {
                st.datum = (z * 1000.0).round() / 1000.0;
            }
        }
    });
    if let Some(v) = &st.figures {
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
        let unit = if v["units"] == "m" { "m³" } else { "" };
        egui::Grid::new("xpress-volume-figures").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
            let row = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).color(t.text_dim));
                ui.label(v);
                ui.end_row();
            };
            row(ui, crate::tl!("Cut"), format!("{:.3} {unit}", f("cut")));
            row(ui, crate::tl!("Fill"), format!("{:.3} {unit}", f("fill")));
            row(ui, crate::tl!("Net"), format!("{:.3} {unit}", f("net")));
            row(ui, crate::tl!("Plan area"), format!("{:.2}", f("planArea")));
        });
    }
}

fn surface_design(app: &CadApp, ui: &mut egui::Ui, st: &mut State) {
    ui.checkbox(&mut st.with_design, crate::tl!("Also a design surface"));
    if st.with_design {
        layer_ticks(app, ui, "xpress-design-layers-2", &mut st.design_layers);
    }
}

fn line_params(st: &State) -> Value {
    let mut p = ground_source(st);
    p["alignment"] = json!(st.alignment);
    if st.with_design && !st.design_layers.is_empty() {
        p["designLayers"] = json!(st.design_layers);
    }
    p
}

fn profile(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    picked_line(app, ui, crate::tl!("Along"), &mut st.alignment, t);
    ui.label(RichText::new(crate::tl!("Select the polyline or line to follow, then Use selected.")).small().color(t.text_faint));
    points_from(app, ui, st, t, crate::tl!("Ground from"));
    surface_design(app, ui, st);
    egui::Grid::new("xpress-profile-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Vertical exaggeration"), |ui| {
            ui.add(egui::DragValue::new(&mut st.vexag).speed(0.5).range(0.1..=100.0));
        });
    });
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app) && st.alignment.is_some(), egui::Button::new(RichText::new(crate::tl!("Draw the profile")).strong())).clicked() {
        let mut p = line_params(st);
        p["vexag"] = json!(st.vexag);
        run(app, st, "profile", p, |v| {
            crate::tf!("{len} long, drawn beside the surface (MOVE it where you want it)", len = format!("{:.3}", v["length"].as_f64().unwrap_or(0.0)))
        });
    }
}

fn sections(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    picked_line(app, ui, crate::tl!("Along"), &mut st.alignment, t);
    points_from(app, ui, st, t, crate::tl!("Ground from"));
    surface_design(app, ui, st);
    egui::Grid::new("xpress-section-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Every"), |ui| {
            ui.add(egui::DragValue::new(&mut st.every).speed(0.5).range(0.1..=100_000.0));
        });
        grid_row(ui, crate::tl!("Left"), |ui| {
            ui.add(egui::DragValue::new(&mut st.left).speed(0.5).range(0.0..=100_000.0));
        });
        grid_row(ui, crate::tl!("Right"), |ui| {
            ui.add(egui::DragValue::new(&mut st.right).speed(0.5).range(0.0..=100_000.0));
        });
        grid_row(ui, crate::tl!("Vertical exaggeration"), |ui| {
            ui.add(egui::DragValue::new(&mut st.section_vexag).speed(0.1).range(0.1..=100.0));
        });
        grid_row(ui, crate::tl!("Sections across"), |ui| {
            ui.add(egui::DragValue::new(&mut st.columns).range(1..=20));
        });
    });
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app) && st.alignment.is_some(), egui::Button::new(RichText::new(crate::tl!("Draw the cross sections")).strong())).clicked() {
        let mut p = line_params(st);
        p["every"] = json!(st.every);
        p["left"] = json!(st.left);
        p["right"] = json!(st.right);
        p["vexag"] = json!(st.section_vexag);
        p["columns"] = json!(st.columns);
        run(app, st, "xsections", p, |v| crate::tf!("{n} sections", n = v["sections"].to_string()));
    }
}
