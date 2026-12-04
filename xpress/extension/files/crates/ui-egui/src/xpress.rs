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

mod fetch;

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
    ("cogointersect", Tool::Intersect),
    ("xint", Tool::Intersect),
    ("traverse", Tool::Traverse),
    ("xtrav", Tool::Traverse),
    ("trav", Tool::Traverse),
    ("crs", Tool::Crs),
    ("xcrs", Tool::Crs),
    ("crs.convert", Tool::Crs),
    ("xconvert", Tool::Crs),
    ("crs.reproject", Tool::Crs),
    ("xreproject", Tool::Crs),
    ("gisimport", Tool::Import),
    ("ximport", Tool::Import),
    ("shpin", Tool::Import),
    ("kmlin", Tool::Import),
    ("gisexport", Tool::Export),
    ("xexport", Tool::Export),
    ("shpout", Tool::Export),
    ("kmlout", Tool::Export),
    ("googleearth", Tool::Export),
    ("attributes", Tool::Attributes),
    ("xattr", Tool::Attributes),
    ("attributes.select", Tool::Attributes),
    ("xquery", Tool::Attributes),
    ("attributes.label", Tool::Attributes),
    ("xlabel", Tool::Attributes),
    ("fieldtofinish", Tool::F2f),
    ("f2f", Tool::F2f),
    ("xf2f", Tool::F2f),
    ("codelibrary", Tool::F2f),
    ("f2flibrary", Tool::F2f),
    ("xcodes", Tool::F2f),
    ("lotsplit", Tool::Lots),
    ("lotdivide", Tool::Lots),
    ("xlots", Tool::Lots),
    ("surveytable", Tool::Tables),
    ("xtable", Tool::Tables),
    ("pointtable", Tool::Tables),
    ("linetable", Tool::Tables),
    ("thematic", Tool::Thematic),
    ("xtheme", Tool::Thematic),
    ("thematicmap", Tool::Thematic),
    ("mapbook", Tool::MapBook),
    ("xmapbook", Tool::MapBook),
    ("sheets", Tool::MapBook),
    ("backgroundmap", Tool::Background),
    ("xbasemap", Tool::Background),
    ("basemap", Tool::Background),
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
    Inverse,
    Sideshot,
    Intersect,
    Traverse,
    Crs,
    Import,
    Export,
    Attributes,
    F2f,
    Lots,
    Tables,
    Thematic,
    MapBook,
    Background,
}

impl Tool {
    const TERRAIN: [Tool; 6] = [Tool::Contours, Tool::Spots, Tool::Grid, Tool::Volumes, Tool::Profile, Tool::Sections];
    const COGO: [Tool; 4] = [Tool::Inverse, Tool::Sideshot, Tool::Intersect, Tool::Traverse];
    const POINTS: [Tool; 1] = [Tool::F2f];
    const PARCELS: [Tool; 2] = [Tool::Lots, Tool::Tables];
    const MAPS: [Tool; 3] = [Tool::Thematic, Tool::MapBook, Tool::Background];
    const GIS: [Tool; 4] = [Tool::Crs, Tool::Import, Tool::Export, Tool::Attributes];
    fn label(self) -> &'static str {
        match self {
            Tool::Contours => crate::tl!("Contours from Points"),
            Tool::Spots => crate::tl!("Spot Heights"),
            Tool::Grid => crate::tl!("Grid of Heights"),
            Tool::Volumes => crate::tl!("Earthwork Volumes"),
            Tool::Profile => crate::tl!("Profile"),
            Tool::Sections => crate::tl!("Cross Sections"),
            Tool::Inverse => crate::tl!("Inverse"),
            Tool::Sideshot => crate::tl!("Bearing and Distance"),
            Tool::Intersect => crate::tl!("Intersection"),
            Tool::Traverse => crate::tl!("Traverse"),
            Tool::Crs => crate::tl!("Coordinate System"),
            Tool::Import => crate::tl!("Import"),
            Tool::Export => crate::tl!("Export"),
            Tool::Attributes => crate::tl!("Attributes"),
            Tool::F2f => crate::tl!("Field to Finish"),
            Tool::Lots => crate::tl!("Lot Split"),
            Tool::Tables => crate::tl!("Tables"),
            Tool::Thematic => crate::tl!("Thematic Map"),
            Tool::MapBook => crate::tl!("Map Book"),
            Tool::Background => crate::tl!("Background Map"),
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
    cogo: Cogo,
    gis: Gis,
    f2f: F2f,
    plans: Plans,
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
            cogo: Cogo::default(),
            gis: Gis::default(),
            f2f: F2f::default(),
            plans: Plans::default(),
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
    take_pick(app, &mut st.cogo);
    poll_background(app, &mut st);
    let t = Tokens::get();
    ui.add_space(6.0);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
        for (group, tools) in [
            (crate::tl!("Terrain"), &Tool::TERRAIN[..]),
            (crate::tl!("COGO"), &Tool::COGO[..]),
            (crate::tl!("Points"), &Tool::POINTS[..]),
            (crate::tl!("Parcels"), &Tool::PARCELS[..]),
            (crate::tl!("GIS"), &Tool::GIS[..]),
            (crate::tl!("Maps"), &Tool::MAPS[..]),
        ] {
            ui.label(RichText::new(group).strong());
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                for &tool in tools {
                    if ui.selectable_label(st.tool == tool, tool.label()).clicked() && st.tool != tool {
                        st.tool = tool;
                        st.said = None;
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.separator();
        match st.tool {
            Tool::Contours => contours(app, ui, &mut st, &t),
            Tool::Spots => spots(app, ui, &mut st, &t),
            Tool::Grid => grid(app, ui, &mut st, &t),
            Tool::Volumes => volumes(app, ui, &mut st, &t),
            Tool::Profile => profile(app, ui, &mut st, &t),
            Tool::Sections => sections(app, ui, &mut st, &t),
            Tool::Inverse => inverse(app, ui, &mut st, &t),
            Tool::Sideshot => sideshot(app, ui, &mut st, &t),
            Tool::Intersect => intersect(app, ui, &mut st, &t),
            Tool::Traverse => traverse(app, ui, &mut st, &t),
            Tool::Crs => crs_tool(app, ui, &mut st, &t),
            Tool::Import => import_tool(app, ui, &mut st, &t),
            Tool::Export => export_tool(app, ui, &mut st, &t),
            Tool::Attributes => attributes_tool(app, ui, &mut st, &t),
            Tool::F2f => f2f_tool(app, ui, &mut st, &t),
            Tool::Lots => lots_tool(app, ui, &mut st, &t),
            Tool::Tables => tables_tool(app, ui, &mut st, &t),
            Tool::Thematic => thematic_tool(app, ui, &mut st, &t),
            Tool::MapBook => mapbook_tool(app, ui, &mut st, &t),
            Tool::Background => background_tool(app, ui, &mut st, &t),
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

// ---------------------------------------------------------------------------------------------------- COGO

/// A field the canvas pick fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    InverseA,
    InverseB,
    ShotFrom,
    IntersectA,
    IntersectB,
    TraverseStart,
    TraverseBacksight,
    TraverseEnd,
    Convert,
}

/// A point typed or picked: easting, northing and an optional height, as typed.
#[derive(Clone, Debug, Default)]
struct PointText {
    e: String,
    n: String,
    z: String,
}

impl PointText {
    fn set(&mut self, p: [f64; 3]) {
        self.e = format!("{:.3}", p[0]);
        self.n = format!("{:.3}", p[1]);
        self.z = if p[2].is_finite() && p[2] != 0.0 { format!("{:.3}", p[2]) } else { String::new() };
    }
    fn value(&self) -> Option<Value> {
        let e: f64 = self.e.trim().parse().ok()?;
        let n: f64 = self.n.trim().parse().ok()?;
        Some(match self.z.trim().parse::<f64>() {
            Ok(z) => json!([e, n, z]),
            Err(_) => json!([e, n]),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum By {
    #[default]
    Bearing,
    Distance,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Ends {
    #[default]
    Loop,
    OnPoint,
    Open,
}

#[derive(Clone, Debug)]
struct LegText {
    to: String,
    angle: String,
    distance: String,
}

#[derive(Clone, Debug)]
struct Cogo {
    picking: Option<Slot>,
    inv_a: PointText,
    inv_b: PointText,
    inv_label: bool,
    inverse: Option<Value>,
    from: PointText,
    bearing: String,
    distance: String,
    dz: String,
    name: String,
    line: bool,
    occupy: bool,
    int_a: PointText,
    int_b: PointText,
    by_a: By,
    by_b: By,
    value_a: String,
    value_b: String,
    found: Vec<[f64; 2]>,
    start: PointText,
    start_name: String,
    angles: bool,
    backsight_point: bool,
    backsight: String,
    ro: PointText,
    legs: Vec<LegText>,
    pasted: String,
    ends: Ends,
    end: PointText,
    closing_angle: String,
    closing_bearing: String,
    method: usize,
    scale: f64,
    dotted: bool,
    solved: Option<Value>,
    /// The point being converted (Coordinate System tool).
    convert: PointText,
}

impl Default for Cogo {
    fn default() -> Self {
        Self {
            picking: None,
            inv_a: PointText::default(),
            inv_b: PointText::default(),
            inv_label: false,
            inverse: None,
            from: PointText::default(),
            bearing: String::new(),
            distance: String::new(),
            dz: String::new(),
            name: String::new(),
            line: true,
            occupy: false,
            int_a: PointText::default(),
            int_b: PointText::default(),
            by_a: By::Bearing,
            by_b: By::Bearing,
            value_a: String::new(),
            value_b: String::new(),
            found: Vec::new(),
            start: PointText::default(),
            start_name: "A".into(),
            angles: true,
            backsight_point: false,
            backsight: String::new(),
            ro: PointText::default(),
            legs: (1..=3).map(|i| LegText { to: format!("T{i}"), angle: String::new(), distance: String::new() }).collect(),
            pasted: String::new(),
            ends: Ends::Loop,
            end: PointText::default(),
            closing_angle: String::new(),
            closing_bearing: String::new(),
            method: 0,
            scale: 1.0,
            dotted: false,
            solved: None,
            convert: PointText::default(),
        }
    }
}

/// A point picked on the canvas goes to the field that asked for it; a pick given up clears the request.
fn take_pick(app: &CadApp, c: &mut Cogo) {
    let Some(slot) = c.picking else { return };
    if let Some(p) = cadcraft_engine::cmd::xpress::take_pick() {
        c.picking = None;
        match slot {
            Slot::InverseA => c.inv_a.set(p),
            Slot::InverseB => c.inv_b.set(p),
            Slot::ShotFrom => c.from.set(p),
            Slot::IntersectA => c.int_a.set(p),
            Slot::IntersectB => c.int_b.set(p),
            Slot::TraverseStart => c.start.set(p),
            Slot::TraverseBacksight => c.ro.set(p),
            Slot::TraverseEnd => c.end.set(p),
            Slot::Convert => c.convert.set(p),
        }
    } else if app.session.running.is_none() {
        c.picking = None;
    }
}

/// E, N (and Z) fields with a button that picks the point on the canvas.
fn point_fields(app: &mut CadApp, ui: &mut egui::Ui, label: &str, slot: Slot, c: &mut Cogo, with_z: bool, t: &Tokens) {
    let picking = c.picking == Some(slot);
    let text = match slot {
        Slot::InverseA => &mut c.inv_a,
        Slot::InverseB => &mut c.inv_b,
        Slot::ShotFrom => &mut c.from,
        Slot::IntersectA => &mut c.int_a,
        Slot::IntersectB => &mut c.int_b,
        Slot::TraverseStart => &mut c.start,
        Slot::TraverseBacksight => &mut c.ro,
        Slot::TraverseEnd => &mut c.end,
        Slot::Convert => &mut c.convert,
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(t.text_dim));
        let pick = egui::Button::new(if picking { crate::tl!("Picking…") } else { crate::tl!("Pick") }).small();
        if ui.add_enabled(has_doc(app) && !picking, pick).on_hover_text(crate::tl!("Pick the point in the drawing (snaps apply)")).clicked() {
            c.picking = Some(slot);
            app.start("xpress.pickpoint");
        }
    });
    ui.horizontal(|ui| {
        ui.label("E");
        ui.add_sized([88.0, 20.0], egui::TextEdit::singleline(&mut text.e));
        ui.label("N");
        ui.add_sized([88.0, 20.0], egui::TextEdit::singleline(&mut text.n));
        if with_z {
            ui.label("Z");
            ui.add_sized([52.0, 20.0], egui::TextEdit::singleline(&mut text.z));
        }
    });
}

fn note(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).small().color(t.text_faint));
}

fn inverse(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut c = std::mem::take(&mut st.cogo);
    point_fields(app, ui, crate::tl!("From"), Slot::InverseA, &mut c, true, t);
    point_fields(app, ui, crate::tl!("To"), Slot::InverseB, &mut c, true, t);
    ui.checkbox(&mut c.inv_label, crate::tl!("Write the bearing and distance on the leg"));
    ui.add_space(6.0);
    let points = c.inv_a.value().zip(c.inv_b.value());
    if ui.add_enabled(has_doc(app) && points.is_some(), egui::Button::new(RichText::new(crate::tl!("Inverse")).strong())).clicked()
        && let Some((a, b)) = points
    {
        let p = json!({ "points": [a, b], "label": c.inv_label });
        c.inverse = run(app, st, "inverse", p, |v| crate::tf!("Length {length}", length = format!("{:.3}", v["length"].as_f64().unwrap_or(0.0))));
    }
    if let Some(leg) = c.inverse.as_ref().and_then(|v| v["legs"].get(0)) {
        egui::Grid::new("xpress-inverse-result").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
            let f = |k: &str, sign: bool| leg[k].as_f64().map_or_else(|| "–".to_string(), |v| if sign { format!("{v:+.3}") } else { format!("{v:.3}") });
            grid_row(ui, crate::tl!("Bearing"), |ui| {
                ui.label(RichText::new(leg["bearingText"].as_str().unwrap_or("")).monospace().strong());
            });
            for (label, key, sign) in [
                (crate::tl!("Distance"), "distance", false),
                ("ΔE", "dE", true),
                ("ΔN", "dN", true),
                ("ΔZ", "dZ", true),
                (crate::tl!("Slope distance"), "slope", false),
            ] {
                grid_row(ui, label, |ui| {
                    ui.label(RichText::new(f(key, sign)).monospace());
                });
            }
            grid_row(ui, crate::tl!("Grade %"), |ui| {
                ui.label(RichText::new(leg["grade"].as_f64().map_or_else(|| "–".into(), |g| format!("{g:+.2}"))).monospace());
            });
        });
    }
    note(ui, t, crate::tl!("Type INVERSE to pick a chain of points on the canvas, with the area of a closed figure."));
    st.cogo = c;
}

fn sideshot(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut c = std::mem::take(&mut st.cogo);
    point_fields(app, ui, crate::tl!("Occupied point"), Slot::ShotFrom, &mut c, true, t);
    egui::Grid::new("xpress-sideshot").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Bearing"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut c.bearing).hint_text("070-12-30").desired_width(120.0));
        });
        grid_row(ui, crate::tl!("Distance"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut c.distance).desired_width(120.0));
        });
        grid_row(ui, crate::tl!("Rise (ΔZ)"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut c.dz).hint_text(crate::tl!("none")).desired_width(120.0));
        });
        grid_row(ui, crate::tl!("Name"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(120.0));
        });
    });
    ui.checkbox(&mut c.line, crate::tl!("Draw the line from the occupied point"));
    ui.checkbox(&mut c.occupy, crate::tl!("Then occupy the new point (traverse)"));
    ui.add_space(6.0);
    let from = c.from.value();
    let ready = from.is_some() && !c.bearing.trim().is_empty() && c.distance.trim().parse::<f64>().is_ok();
    if ui.add_enabled(has_doc(app) && ready, egui::Button::new(RichText::new(crate::tl!("Set the point")).strong())).clicked()
        && let Some(from) = from
    {
        let mut p = json!({ "from": from, "bearing": c.bearing.trim(), "distance": c.distance.trim().parse::<f64>().unwrap_or(0.0), "line": c.line });
        if let Ok(dz) = c.dz.trim().parse::<f64>() {
            p["dz"] = json!(dz);
        }
        if !c.name.trim().is_empty() {
            p["name"] = json!(c.name.trim());
        }
        if let Some(v) = run(app, st, "sideshot", p, |v| format!("E {:.3}  N {:.3}", v["e"].as_f64().unwrap_or(0.0), v["n"].as_f64().unwrap_or(0.0))) {
            if c.occupy {
                c.from.set([v["e"].as_f64().unwrap_or(0.0), v["n"].as_f64().unwrap_or(0.0), v["z"].as_f64().unwrap_or(f64::NAN)]);
                c.bearing.clear();
                c.distance.clear();
            }
            c.name = next_name(&c.name);
        }
    }
    note(ui, t, crate::tl!("Bearings: 070-12-30, 070°12'30\", 70 12 30, N45-30E or decimal degrees. Type SIDESHOT to set points from the command line."));
    st.cogo = c;
}

/// The name after `name`: P7 → P8, 12 → 13 (empty stays empty).
fn next_name(name: &str) -> String {
    let digits = name.chars().rev().take_while(char::is_ascii_digit).count();
    let (head, tail) = name.split_at(name.len() - digits);
    match tail.parse::<u64>() {
        Ok(n) => format!("{head}{}", n + 1),
        Err(_) => name.to_string(),
    }
}

fn intersect(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut c = std::mem::take(&mut st.cogo);
    for (slot, label) in [(Slot::IntersectA, crate::tl!("From A")), (Slot::IntersectB, crate::tl!("From B"))] {
        point_fields(app, ui, label, slot, &mut c, false, t);
        let (by, value) = if slot == Slot::IntersectA { (&mut c.by_a, &mut c.value_a) } else { (&mut c.by_b, &mut c.value_b) };
        ui.horizontal(|ui| {
            ui.radio_value(by, By::Bearing, crate::tl!("Bearing"));
            ui.radio_value(by, By::Distance, crate::tl!("Distance"));
            ui.add(egui::TextEdit::singleline(value).desired_width(100.0).hint_text(if *by == By::Bearing { "070-12-30" } else { "25.000" }));
        });
        ui.add_space(4.0);
    }
    let ready = c.int_a.value().is_some() && c.int_b.value().is_some() && !c.value_a.trim().is_empty() && !c.value_b.trim().is_empty();
    if ui.add_enabled(has_doc(app) && ready, egui::Button::new(RichText::new(crate::tl!("Compute the intersection")).strong())).clicked() {
        let mut p = json!({ "a": c.int_a.value(), "b": c.int_b.value() });
        for (by, value, b, d) in [(c.by_a, &c.value_a, "bearingA", "distanceA"), (c.by_b, &c.value_b, "bearingB", "distanceB")] {
            match by {
                By::Bearing => p[b] = json!(value.trim()),
                By::Distance => p[d] = json!(value.trim().parse::<f64>().unwrap_or(f64::NAN)),
            }
        }
        if let Some(v) = run(app, st, "cogointersect", p, |v| crate::tf!("{n} points", n = v["points"].as_array().map_or(0, Vec::len).to_string())) {
            c.found = serde_json::from_value(v["points"].clone()).unwrap_or_default();
        }
    }
    for q in &c.found {
        ui.label(RichText::new(format!("E {:.3}  N {:.3}", q[0], q[1])).monospace());
    }
    note(ui, t, crate::tl!("A bearing and a distance, or two distances, can meet twice: both points are drawn."));
    st.cogo = c;
}

fn traverse_params(c: &Cogo) -> Result<Value, String> {
    let start = c.start.value().ok_or_else(|| crate::tl!("Give the start station's E and N").to_string())?;
    let key = if c.angles { "angle" } else { "bearing" };
    let legs: Vec<Value> = c
        .legs
        .iter()
        .filter(|l| !(l.angle.trim().is_empty() && l.distance.trim().is_empty()))
        .map(|l| {
            let mut leg = json!({ "name": l.to.trim(), "distance": l.distance.trim() });
            leg[key] = json!(l.angle.trim());
            leg
        })
        .collect();
    let method = ["bowditch", "transit", "none"][c.method.min(2)];
    let mut p = json!({
        "start": start,
        "startName": c.start_name.trim(),
        "legs": legs,
        "observed": if c.angles { "angles" } else { "bearings" },
        "method": method,
        "scale": c.scale,
        "dotted": c.dotted,
    });
    if c.angles {
        p["backsight"] = if c.backsight_point { c.ro.value().ok_or_else(|| crate::tl!("Give the reference object's E and N").to_string())? } else { json!(c.backsight.trim()) };
        if !c.closing_angle.trim().is_empty() {
            p["closingAngle"] = json!(c.closing_angle.trim());
        }
        if !c.closing_bearing.trim().is_empty() {
            p["closingBearing"] = json!(c.closing_bearing.trim());
        }
    }
    p["close"] = match c.ends {
        Ends::Loop => json!("loop"),
        Ends::Open => json!("open"),
        Ends::OnPoint => c.end.value().ok_or_else(|| crate::tl!("Give the end station's E and N").to_string())?,
    };
    Ok(p)
}

/// Legs pasted one to a line: `name, angle, distance` or `angle, distance` (commas, tabs or semicolons).
fn paste_legs(text: &str) -> Vec<LegText> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split([',', '\t', ';']).map(str::trim).filter(|p| !p.is_empty()).collect();
            match parts.as_slice() {
                [angle, distance] => Some(LegText { to: String::new(), angle: (*angle).into(), distance: (*distance).into() }),
                [to, angle, distance, ..] => Some(LegText { to: (*to).into(), angle: (*angle).into(), distance: (*distance).into() }),
                _ => None,
            }
        })
        .filter(|l| l.distance.parse::<f64>().is_ok())
        .enumerate()
        .map(|(i, mut l)| {
            if l.to.is_empty() {
                l.to = format!("T{}", i + 1);
            }
            l
        })
        .collect()
}

fn traverse(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut c = std::mem::take(&mut st.cogo);
    point_fields(app, ui, crate::tl!("Start station"), Slot::TraverseStart, &mut c, false, t);
    ui.horizontal(|ui| {
        ui.label(crate::tl!("Name"));
        ui.add(egui::TextEdit::singleline(&mut c.start_name).desired_width(60.0));
    });
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut c.angles, true, crate::tl!("Observed angles"));
        ui.radio_value(&mut c.angles, false, crate::tl!("Bearings"));
    });
    if c.angles {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::tl!("Backsight")).color(t.text_dim));
            ui.radio_value(&mut c.backsight_point, false, crate::tl!("Bearing"));
            ui.radio_value(&mut c.backsight_point, true, crate::tl!("Reference object"));
        });
        if c.backsight_point {
            point_fields(app, ui, crate::tl!("Reference object"), Slot::TraverseBacksight, &mut c, false, t);
        } else {
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::TextEdit::singleline(&mut c.backsight).hint_text("000-00-00"));
                ui.label(RichText::new(crate::tl!("start → RO")).small().color(t.text_faint));
            });
        }
        note(ui, t, crate::tl!("Angles are clockwise from the backsight to the next station, at the station each leg leaves."));
    }
    ui.add_space(4.0);
    let mut remove = None;
    egui::Grid::new("xpress-traverse-legs").num_columns(4).spacing([6.0, 3.0]).striped(true).show(ui, |ui| {
        ui.label(RichText::new(crate::tl!("To")).small().color(t.text_dim));
        ui.label(RichText::new(if c.angles { crate::tl!("Angle") } else { crate::tl!("Bearing") }).small().color(t.text_dim));
        ui.label(RichText::new(crate::tl!("Distance")).small().color(t.text_dim));
        ui.label("");
        ui.end_row();
        for (i, l) in c.legs.iter_mut().enumerate() {
            ui.add_sized([44.0, 20.0], egui::TextEdit::singleline(&mut l.to));
            ui.add_sized([100.0, 20.0], egui::TextEdit::singleline(&mut l.angle).hint_text("090-00-00"));
            ui.add_sized([76.0, 20.0], egui::TextEdit::singleline(&mut l.distance));
            if ui.small_button("×").on_hover_text(crate::tl!("Remove the leg")).clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        c.legs.remove(i);
    }
    ui.horizontal(|ui| {
        if ui.small_button(crate::tl!("Add a leg")).clicked() {
            let n = c.legs.len() + 1;
            c.legs.push(LegText { to: format!("T{n}"), angle: String::new(), distance: String::new() });
        }
        if ui.small_button(crate::tl!("Clear")).clicked() {
            c.legs.clear();
            c.solved = None;
        }
    });
    egui::CollapsingHeader::new(crate::tl!("Paste legs")).id_salt("xpress-traverse-paste").show(ui, |ui| {
        ui.add(egui::TextEdit::multiline(&mut c.pasted).hint_text("T1, 090-00-00, 100.000").desired_rows(4).desired_width(f32::INFINITY));
        if ui.small_button(crate::tl!("Use these legs")).clicked() {
            let legs = paste_legs(&c.pasted);
            if !legs.is_empty() {
                c.legs = legs;
            }
        }
    });
    ui.add_space(4.0);
    ui.label(RichText::new(crate::tl!("Closes")).color(t.text_dim));
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut c.ends, Ends::Loop, crate::tl!("On the start"));
        ui.radio_value(&mut c.ends, Ends::OnPoint, crate::tl!("On a known station"));
        ui.radio_value(&mut c.ends, Ends::Open, crate::tl!("Open traverse"));
    });
    if c.ends == Ends::OnPoint {
        point_fields(app, ui, crate::tl!("End station"), Slot::TraverseEnd, &mut c, false, t);
    }
    egui::Grid::new("xpress-traverse-options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        if c.angles && c.ends != Ends::Open {
            grid_row(ui, crate::tl!("Closing angle"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.closing_angle).hint_text(crate::tl!("optional")).desired_width(110.0));
            });
            if c.ends == Ends::OnPoint {
                grid_row(ui, crate::tl!("Closing bearing"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut c.closing_bearing).hint_text(crate::tl!("known")).desired_width(110.0));
                });
            }
        }
        grid_row(ui, crate::tl!("Adjustment"), |ui| {
            let names = [crate::tl!("Bowditch"), crate::tl!("Transit"), crate::tl!("None")];
            egui::ComboBox::from_id_salt("xpress-traverse-method").selected_text(names[c.method.min(2)]).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut c.method, i, *n);
                }
            });
        });
        grid_row(ui, crate::tl!("Scale factor"), |ui| {
            ui.add(egui::DragValue::new(&mut c.scale).speed(0.00001).range(0.5..=2.0).max_decimals(8));
        });
        grid_row(ui, crate::tl!("DDD.MMSS"), |ui| {
            ui.checkbox(&mut c.dotted, "").on_hover_text(crate::tl!("Read 70.1230 as 70°12'30\" (as total stations export)"));
        });
    });
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Compute and draw")).strong())).clicked() {
        match traverse_params(&c) {
            Ok(p) => {
                c.solved = run(app, st, "traverse", p, |v| match v["linear"]["precision"].as_f64() {
                    Some(r) => crate::tf!("Precision 1 in {r}", r = format!("{r:.0}")),
                    None => crate::tl!("Computed").to_string(),
                });
            }
            Err(e) => st.said = Some((false, e)),
        }
    }
    if let Some(v) = &c.solved {
        ui.add_space(4.0);
        if let Some(a) = v["angularMisclosure"].as_f64() {
            ui.label(RichText::new(crate::tf!("Angular misclosure {a}\"", a = format!("{:+.1}", a * 3600.0))).monospace());
        }
        if let Some(l) = v["linear"].as_object() {
            let f = |k: &str| l.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            ui.label(RichText::new(format!("ΔE {:+.3}  ΔN {:+.3}  {:.3}", f("dE"), f("dN"), f("total"))).monospace());
        }
        if let Some(a) = v["area"].as_f64() {
            ui.label(RichText::new(crate::tf!("Area {a}", a = format!("{a:.3}"))).monospace());
        }
        egui::Grid::new("xpress-traverse-stations").num_columns(3).spacing([10.0, 2.0]).striped(true).show(ui, |ui| {
            for s in v["stations"].as_array().into_iter().flatten() {
                ui.label(s["name"].as_str().unwrap_or(""));
                ui.label(RichText::new(format!("{:.3}", s["e"].as_f64().unwrap_or(0.0))).monospace());
                ui.label(RichText::new(format!("{:.3}", s["n"].as_f64().unwrap_or(0.0))).monospace());
                ui.end_row();
            }
        });
    }
    st.cogo = c;
}

// ---------------------------------------------------------------------------------------------------- GIS

/// GIS files: dropped on the window, opened with File ▸ Open (or the browser's picker), they are imported into
/// the drawing (GISIMPORT) rather than opened as drawings.
pub fn is_gis_file(name: &str) -> bool {
    cadcraft_engine::cmd::xpress::is_gis_name(name)
}

/// The desktop Save dialog's filter for a GIS file name, when it is one.
pub fn gis_save_filter(name: &str) -> Option<(&'static str, &'static str)> {
    let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    Some(match ext.as_str() {
        "kmz" => ("Google Earth (KMZ)", "kmz"),
        "kml" => ("KML", "kml"),
        "geojson" => ("GeoJSON", "geojson"),
        "zip" => ("Zipped shapefile (ZIP)", "zip"),
        "shp" => ("Shapefile (SHP)", "shp"),
        "csv" => ("CSV points", "csv"),
        _ => return None,
    })
}

/// Import a GIS file into the drawing shown (a new one when none is open), and zoom to it.
fn import_now(app: &mut CadApp, p: Value) -> Result<Value, String> {
    if app.session.doc().is_err() {
        app.run("new", json!({}))?;
        app.ui.start_tab = false;
    }
    let r = app.run("gisimport", p);
    match &r {
        Ok(v) => {
            app.canvas.zoom_pending = true;
            app.set_status(crate::tf!("Imported {n} objects", n = v["objects"].to_string()));
        }
        Err(e) => app.open_failed(e.clone()),
    }
    r
}

/// File ▸ Open and window drops on the desktop (CADCraft's `open_path`): true when it was a GIS file.
pub fn open_gis_path(app: &mut CadApp, path: &std::path::Path) -> bool {
    let Some(text) = path.to_str().filter(|t| is_gis_file(t)) else { return false };
    let _ = import_now(app, json!({ "path": text }));
    true
}

/// The browser's picker and drops (CADCraft's `open_bytes`): true when it was a GIS file.
pub fn open_gis_bytes(app: &mut CadApp, name: &str, bytes: &[u8]) -> bool {
    if !is_gis_file(name) {
        return false;
    }
    let _ = import_now(app, json!({ "name": name, "data": cadcraft_engine::cmd::file::base64_encode(bytes) }));
    true
}

#[derive(Clone, Debug)]
struct Gis {
    /// The drawing's system as last read, and the built-in ones.
    current: Option<Value>,
    systems: Vec<(String, String)>,
    loaded: bool,
    chosen: String,
    proj4: String,
    convert_from: String,
    convert_to: String,
    converted: Option<String>,
    reproject_to: String,
    // Import
    import_from: String,
    import_layer: String,
    layer_field: String,
    swap_xy: bool,
    // Export
    format: usize,
    scope: usize,
    export_layers: Vec<String>,
    export_to: String,
    clamp: bool,
    // Attributes
    fields: Vec<(String, String)>,
    removed: Vec<String>,
    shown_for: Vec<String>,
    many: usize,
    query_field: String,
    query_op: usize,
    query_value: String,
    label_text: String,
}

impl Default for Gis {
    fn default() -> Self {
        Self {
            current: None,
            systems: Vec::new(),
            loaded: false,
            chosen: "EPSG:2136".into(),
            proj4: String::new(),
            convert_from: String::new(),
            convert_to: "EPSG:4326".into(),
            converted: None,
            reproject_to: "EPSG:32630".into(),
            import_from: String::new(),
            import_layer: String::new(),
            layer_field: String::new(),
            swap_xy: false,
            format: 0,
            scope: 0,
            export_layers: Vec::new(),
            export_to: String::new(),
            clamp: true,
            fields: Vec::new(),
            removed: Vec::new(),
            shown_for: Vec::new(),
            many: 0,
            query_field: String::new(),
            query_op: 0,
            query_value: String::new(),
            label_text: "{NAME}".into(),
        }
    }
}

/// The drawing's system and the built-in ones, read once per visit (and after a change).
fn refresh_crs(app: &mut CadApp, g: &mut Gis) {
    if g.loaded || !has_doc(app) {
        return;
    }
    if let Ok(v) = app.session.execute("crs", &json!({ "list": true })) {
        g.current = v.get("crs").cloned().filter(|c| !c.is_null());
        g.systems = v["systems"].as_array().into_iter().flatten().map(|c| (c["id"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or("").to_string())).collect();
    }
    g.loaded = true;
}

/// A system picker: the built-in ones, "the drawing's" (empty) when `drawing` names it, or any code typed.
fn system_combo(ui: &mut egui::Ui, salt: &str, value: &mut String, systems: &[(String, String)], drawing: Option<&str>) {
    let shown = if value.is_empty() {
        drawing.map_or_else(|| crate::tl!("(none)").to_string(), str::to_string)
    } else {
        systems.iter().find(|(id, _)| id == value).map_or_else(|| value.clone(), |(id, name)| format!("{id}  {name}"))
    };
    // As wide as the panel lets it be, the name cut short rather than run past the edge.
    let width = (ui.available_width() - 24.0).clamp(120.0, 260.0);
    egui::ComboBox::from_id_salt(salt).width(width).truncate().selected_text(shown).show_ui(ui, |ui| {
        if let Some(d) = drawing {
            ui.selectable_value(value, String::new(), d);
        }
        for (id, name) in systems {
            ui.selectable_value(value, id.clone(), format!("{id}  {name}"));
        }
    });
}

/// Degrees typed as a decimal or as D M S with an optional hemisphere (5 19 57.12 N, 1°36'W).
fn degrees(text: &str) -> Option<f64> {
    let t = text.trim().to_ascii_uppercase();
    let neg = t.ends_with('S') || t.ends_with('W') || t.starts_with('-');
    let body: String = t.chars().map(|c| if c.is_ascii_digit() || c == '.' { c } else { ' ' }).collect();
    let nums: Vec<f64> = body.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let v = match nums.as_slice() {
        [d] => *d,
        [d, m] => d + m / 60.0,
        [d, m, s, ..] => d + m / 60.0 + s / 3600.0,
        [] => return None,
    };
    Some(if neg { -v } else { v })
}

fn crs_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut g = std::mem::take(&mut st.gis);
    let mut c = std::mem::take(&mut st.cogo);
    refresh_crs(app, &mut g);
    let current_id = g.current.as_ref().and_then(|c| c["id"].as_str()).map(str::to_string);
    let current_name = g.current.as_ref().map(|c| format!("{}  {}", c["id"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or("")));
    ui.label(RichText::new(crate::tl!("The drawing's system")).color(t.text_dim));
    ui.label(RichText::new(current_name.clone().unwrap_or_else(|| crate::tl!("None set").to_string())).strong());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        system_combo(ui, "xpress-crs-set", &mut g.chosen, &g.systems, None);
    });
    ui.horizontal(|ui| {
        ui.label(crate::tl!("or proj4"));
        ui.add(egui::TextEdit::singleline(&mut g.proj4).hint_text("+proj=tmerc …").desired_width((ui.available_width() - 4.0).clamp(100.0, 220.0)));
    });
    if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Set the drawing's system"))).on_hover_text(crate::tl!("Says what system the drawing's coordinates are in. It does not move anything.")).clicked() {
        let set = if g.proj4.trim().is_empty() { g.chosen.clone() } else { g.proj4.trim().to_string() };
        run(app, st, "crs", json!({ "set": set }), |v| crate::tf!("Set to {id}", id = v["crs"]["id"].as_str().unwrap_or("").to_string()));
        g.loaded = false;
    }
    ui.separator();
    ui.label(RichText::new(crate::tl!("Convert a point")).strong());
    let geographic_from = g.convert_from.is_empty() && g.current.as_ref().is_some_and(|c| c["geographic"].as_bool() == Some(true))
        || ["EPSG:4326", "EPSG:4168"].contains(&g.convert_from.as_str());
    egui::Grid::new("xpress-convert").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("From"), |ui| system_combo(ui, "xpress-convert-from", &mut g.convert_from, &g.systems, current_name.as_deref()));
        grid_row(ui, crate::tl!("To"), |ui| system_combo(ui, "xpress-convert-to", &mut g.convert_to, &g.systems, current_name.as_deref()));
    });
    if geographic_from {
        note(ui, t, crate::tl!("Longitude in E, latitude in N: decimal degrees or D M S with W or S (1 36 00 W)."));
    }
    point_fields(app, ui, crate::tl!("Point"), Slot::Convert, &mut c, false, t);
    if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Convert"))).clicked() {
        let read = |s: &str| if geographic_from { degrees(s) } else { s.trim().parse().ok() };
        match (read(&c.convert.e), read(&c.convert.n)) {
            (Some(e), Some(n)) => {
                let mut p = json!({ "points": [[e, n]] });
                if !g.convert_from.is_empty() {
                    p["from"] = json!(g.convert_from);
                }
                if !g.convert_to.is_empty() {
                    p["to"] = json!(g.convert_to);
                }
                if let Some(v) = run(app, st, "crs.convert", p, |_| String::new()) {
                    let q = &v["points"][0];
                    g.converted = Some(match v["dms"].get(0) {
                        Some(d) => format!("{}  {}\n{:.8}  {:.8}", d[0].as_str().unwrap_or(""), d[1].as_str().unwrap_or(""), q[1].as_f64().unwrap_or(0.0), q[0].as_f64().unwrap_or(0.0)),
                        None => format!("E {:.3}  N {:.3}", q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0)),
                    });
                    st.said = None;
                }
            }
            _ => st.said = Some((false, crate::tl!("Give both coordinates").to_string())),
        }
    }
    if let Some(r) = &g.converted {
        ui.label(RichText::new(r).monospace().strong());
    }
    ui.separator();
    ui.label(RichText::new(crate::tl!("Move the drawing to another system")).strong());
    ui.horizontal(|ui| system_combo(ui, "xpress-reproject", &mut g.reproject_to, &g.systems, None));
    note(ui, t, crate::tl!("Every point, line, text and block is moved, and sizes scaled (feet to metres). Arcs, ellipses, splines and hatches are left: redraw them."));
    if ui.add_enabled(has_doc(app) && current_id.is_some(), egui::Button::new(crate::tl!("Move the drawing"))).clicked() {
        run(app, st, "crs.reproject", json!({ "to": g.reproject_to }), |v| {
            crate::tf!("Moved {n} objects to {to}", n = v["moved"].to_string(), to = v["to"].as_str().unwrap_or("").to_string())
        });
        g.loaded = false;
    }
    st.gis = g;
    st.cogo = c;
}

fn import_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut g = std::mem::take(&mut st.gis);
    refresh_crs(app, &mut g);
    note(ui, t, crate::tl!("Shapefiles (.shp with its .dbf and .prj, or zipped), GeoJSON, KML, KMZ and CSV points. Fields become the objects' attributes."));
    egui::Grid::new("xpress-import").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("The file's system"), |ui| system_combo(ui, "xpress-import-from", &mut g.import_from, &g.systems, Some(crate::tl!("As the file says"))));
        grid_row(ui, crate::tl!("Layer"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut g.import_layer).hint_text(crate::tl!("from the file")).desired_width(140.0));
        });
        grid_row(ui, crate::tl!("Layer from field"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut g.layer_field).hint_text(crate::tl!("optional")).desired_width(140.0));
        });
        grid_row(ui, crate::tl!("CSV is N, E"), |ui| {
            ui.checkbox(&mut g.swap_xy, "");
        });
    });
    let mut p = json!({});
    if !g.import_from.is_empty() {
        p["from"] = json!(g.import_from);
    }
    if !g.import_layer.trim().is_empty() {
        p["layer"] = json!(g.import_layer.trim());
    }
    if !g.layer_field.trim().is_empty() {
        p["layerField"] = json!(g.layer_field.trim());
    }
    p["swapXY"] = json!(g.swap_xy);
    if g.current.is_none() {
        note(ui, t, crate::tl!("The drawing has no coordinate system. A file on a grid gives it the file's; an empty drawing given latitude and longitude takes the UTM zone they lie in. Otherwise set one first (Coordinate System)."));
    }
    ui.add_space(6.0);
    if ui.button(RichText::new(crate::tl!("Choose a file…")).strong()).clicked() {
        let opts = p.clone();
        let asked = app.pick_then_open(crate::Pick::Open, move |app, path| {
            let mut q = opts;
            q["path"] = json!(path);
            import_now(app, q)
        });
        match asked {
            Some(Ok(v)) if !v.is_null() => st.said = Some((true, crate::tf!("Imported {n} objects", n = v["objects"].to_string()))),
            Some(Err(e)) => st.said = Some((false, e)),
            Some(Ok(_)) => {}
            None => st.said = Some((true, crate::tl!("Drop the file on the drawing, or open it with File ▸ Open.").to_string())),
        }
        g.loaded = false;
    }
    note(ui, t, crate::tl!("Or drop the file on the drawing."));
    st.gis = g;
}

const FORMATS: [(&str, &str); 5] = [("kmz", "Google Earth (KMZ)"), ("kml", "KML"), ("shp", "Shapefile"), ("geojson", "GeoJSON"), ("csv", "CSV points")];

fn export_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut g = std::mem::take(&mut st.gis);
    refresh_crs(app, &mut g);
    let current_name = g.current.as_ref().map(|c| format!("{}  {}", c["id"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or("")));
    egui::Grid::new("xpress-export").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Format"), |ui| {
            egui::ComboBox::from_id_salt("xpress-export-format").selected_text(FORMATS[g.format.min(4)].1).show_ui(ui, |ui| {
                for (i, (_, name)) in FORMATS.iter().enumerate() {
                    ui.selectable_value(&mut g.format, i, *name);
                }
            });
        });
        let fixed = g.format <= 1;
        grid_row(ui, crate::tl!("System"), |ui| {
            if fixed {
                ui.label(crate::tl!("WGS 84 (Google Earth)"));
            } else {
                system_combo(ui, "xpress-export-to", &mut g.export_to, &g.systems, current_name.as_deref().or(Some(crate::tl!("as drawn"))));
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut g.scope, 0, crate::tl!("Layers that are on"));
        ui.radio_value(&mut g.scope, 1, crate::tl!("Selection"));
        ui.radio_value(&mut g.scope, 2, crate::tl!("Layers"));
    });
    if g.scope == 2 {
        layer_ticks(app, ui, "xpress-export-layers", &mut g.export_layers);
    }
    if g.format <= 1 {
        ui.checkbox(&mut g.clamp, crate::tl!("On the ground in Google Earth"));
    }
    if g.format <= 1 && g.current.is_none() {
        note(ui, t, crate::tl!("Set the drawing's coordinate system first: Google Earth needs latitude and longitude."));
    }
    ui.add_space(6.0);
    let (fmt, _) = FORMATS[g.format.min(4)];
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Export…")).strong())).clicked() {
        let mut p = json!({ "format": fmt, "clamp": g.clamp });
        match g.scope {
            1 => p["handles"] = json!(app.session.selection().iter().map(|h| h.hex()).collect::<Vec<_>>()),
            2 => p["layers"] = json!(g.export_layers),
            _ => p["handles"] = json!([]),
        }
        if g.format > 1 && !g.export_to.is_empty() {
            p["to"] = json!(g.export_to);
        }
        let title = app.session.state().map(|s| s.title.clone()).unwrap_or_default();
        let stem = std::path::Path::new(&title).file_stem().map_or_else(|| "drawing".to_string(), |s| s.to_string_lossy().to_string());
        let ext = if fmt == "shp" { "zip" } else { fmt };
        let name = format!("{stem}.{ext}");
        let opts = p.clone();
        let asked = app.pick_then(crate::Pick::Save(name.clone()), move |app, path| {
            let mut q = opts;
            q["path"] = json!(path);
            app.run("gisexport", q)
        });
        let done = |v: &Value| crate::tf!("{n} features to {files}", n = v["features"].to_string(), files = v["files"].as_array().map(|f| f.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default());
        match asked {
            Some(Ok(v)) if !v.is_null() => st.said = Some((true, done(&v))),
            Some(Err(e)) => st.said = Some((false, e)),
            Some(Ok(_)) => {}
            // No file dialog (the web): the file is downloaded.
            None => {
                p["name"] = json!(name);
                run(app, st, "gisexport", p, done);
            }
        }
    }
    note(ui, t, crate::tl!("Attributes, layers and colours go with the objects. A shapefile is one file per kind (points, lines, polygons), with a .prj."));
    st.gis = g;
}

const OPS: [&str; 9] = ["=", "!=", "<", "<=", ">", ">=", "contains", "starts", "exists"];

fn attributes_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut g = std::mem::take(&mut st.gis);
    let sel: Vec<String> = app.session.selection().iter().map(|h| h.hex()).collect();
    if sel != g.shown_for {
        g.shown_for = sel.clone();
        g.removed.clear();
        g.fields.clear();
        g.many = sel.len();
        if let Some(first) = sel.first()
            && let Ok(v) = app.session.execute("attributes", &json!({ "handles": [first] }))
            && let Some(m) = v["objects"][0]["attributes"].as_object()
        {
            g.fields = m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
        }
    }
    ui.label(RichText::new(crate::tl!("Of the selection")).strong());
    if sel.is_empty() {
        note(ui, t, crate::tl!("Select objects to see and edit their attributes."));
    } else {
        if g.many > 1 {
            note(ui, t, &crate::tf!("{n} objects: shown are the first's; what you apply is set on all.", n = g.many.to_string()));
        }
        let mut drop = None;
        // Name and value share what the panel leaves after the remove button.
        let key_w = 90.0;
        let value_w = (ui.available_width() - key_w - 40.0).max(80.0);
        egui::Grid::new("xpress-attrs").num_columns(3).spacing([6.0, 3.0]).striped(true).show(ui, |ui| {
            for (i, (k, v)) in g.fields.iter_mut().enumerate() {
                ui.add_sized([key_w, 20.0], egui::TextEdit::singleline(k));
                ui.add_sized([value_w, 20.0], egui::TextEdit::singleline(v));
                if ui.small_button("×").on_hover_text(crate::tl!("Remove the field")).clicked() {
                    drop = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = drop {
            let (k, _) = g.fields.remove(i);
            g.removed.push(k);
        }
        ui.horizontal(|ui| {
            if ui.small_button(crate::tl!("Add a field")).clicked() {
                g.fields.push((format!("FIELD{}", g.fields.len() + 1), String::new()));
            }
            if ui.button(RichText::new(crate::tl!("Apply")).strong()).clicked() {
                let mut set = serde_json::Map::new();
                for k in &g.removed {
                    set.insert(k.clone(), Value::Null);
                }
                for (k, v) in &g.fields {
                    if !k.trim().is_empty() {
                        set.insert(k.trim().to_string(), json!(v));
                    }
                }
                run(app, st, "attributes", json!({ "handles": sel, "set": set }), |v| crate::tf!("Set on {n} objects", n = v["objects"].as_array().map_or(0, Vec::len).to_string()));
                g.shown_for.clear();
            }
        });
    }
    ui.separator();
    ui.label(RichText::new(crate::tl!("Select by attribute")).strong());
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut g.query_field).hint_text(crate::tl!("field")).desired_width(80.0));
        egui::ComboBox::from_id_salt("xpress-query-op").width(70.0).selected_text(OPS[g.query_op.min(8)]).show_ui(ui, |ui| {
            for (i, op) in OPS.iter().enumerate() {
                ui.selectable_value(&mut g.query_op, i, *op);
            }
        });
        ui.add(egui::TextEdit::singleline(&mut g.query_value).hint_text(crate::tl!("value")).desired_width(90.0));
    });
    if ui.add_enabled(has_doc(app) && !g.query_field.trim().is_empty(), egui::Button::new(crate::tl!("Select"))).clicked() {
        let p = json!({ "field": g.query_field.trim(), "op": OPS[g.query_op.min(8)], "value": g.query_value });
        run(app, st, "attributes.select", p, |v| crate::tf!("{n} selected", n = v["selected"].to_string()));
    }
    ui.separator();
    ui.label(RichText::new(crate::tl!("Label by attribute")).strong());
    ui.add(egui::TextEdit::singleline(&mut g.label_text).hint_text("{NAME} {AREA}").desired_width(f32::INFINITY));
    note(ui, t, crate::tl!("Fields in braces; also {AREA}, {LENGTH}, {LAYER}, {HANDLE}. Labels the selection, or every object with attributes."));
    if ui.add_enabled(has_doc(app) && !g.label_text.trim().is_empty(), egui::Button::new(crate::tl!("Label"))).clicked() {
        let p = json!({ "text": g.label_text, "handles": sel });
        run(app, st, "attributes.label", p, |v| crate::tf!("{n} labels", n = v["labels"].to_string()));
    }
    st.gis = g;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gis_files_and_degrees() {
        assert!(is_gis_file("roads.SHP") && is_gis_file("job.kmz") && is_gis_file("pts.csv"));
        assert!(!is_gis_file("plan.dxf"));
        assert_eq!(degrees("1 36 00 W"), Some(-1.6));
        assert!((degrees("5°19'57.12\"N").unwrap() - (5.0 + 19.0 / 60.0 + 57.12 / 3600.0)).abs() < 1e-12);
        assert_eq!(degrees("-1.6"), Some(-1.6));
    }

    #[test]
    fn pasted_legs_and_next_names() {
        let legs = paste_legs("T1, 090-00-00, 100.000\n270 00 00\t50\nheader, x, y\n");
        assert_eq!(legs.len(), 2);
        assert_eq!((legs[0].to.as_str(), legs[0].angle.as_str()), ("T1", "090-00-00"));
        assert_eq!((legs[1].to.as_str(), legs[1].distance.as_str()), ("T2", "50"));
        assert_eq!(next_name("P7"), "P8");
        assert_eq!(next_name("SGA 12"), "SGA 13");
        assert_eq!(next_name(""), "");
    }
}

// ---------------------------------------------------------------------------------------------------- field to finish

#[derive(Clone, Debug)]
struct F2f {
    scale: f64,
    name: bool,
    height: bool,
    code: bool,
    swap_xy: bool,
    pasted: String,
    /// A code library loaded (CODELIBRARY's answer: name, format, keys, controls); none: the built-in one.
    library: Option<Value>,
}

impl Default for F2f {
    fn default() -> Self {
        Self { scale: 500.0, name: true, height: true, code: false, swap_xy: false, pasted: String::new(), library: None }
    }
}

/// Pasted shots, one a line: name, E, N, Z, code (commas, tabs or spaces; the code is the rest of the line).
fn pasted_points(text: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).enumerate() {
        let parts: Vec<&str> = if line.contains(',') {
            line.splitn(5, ',').map(str::trim).collect()
        } else if line.contains('\t') {
            line.splitn(5, '\t').map(str::trim).collect()
        } else {
            let mut words = line.split_whitespace();
            let head: Vec<&str> = words.by_ref().take(4).collect();
            let rest = line.splitn(5, char::is_whitespace).nth(4).map(str::trim).unwrap_or("");
            head.into_iter().chain(std::iter::once(rest)).collect()
        };
        let num = |j: usize| parts.get(j).and_then(|v| v.trim().parse::<f64>().ok());
        let (Some(e), Some(n)) = (num(1), num(2)) else {
            if i == 0 {
                continue; // a header
            }
            return Err(crate::tf!("Line {n}: give name, E, N, Z, code", n = (i + 1).to_string()));
        };
        out.push(json!([parts[0], e, n, num(3), parts.get(4).copied().unwrap_or("")]));
    }
    Ok(out)
}

thread_local! {
    /// A code library the file dialog has loaded, for the panel to take when next drawn.
    static LOADED_LIBRARY: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// The code library row: which library codes the shots, and loading or saving one.
fn library_row(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, f: &mut F2f, t: &Tokens) {
    if let Some(lib) = LOADED_LIBRARY.with(|l| l.borrow_mut().take()) {
        st.said = Some((true, crate::tf!("{n} codes from {name}", n = lib["count"].to_string(), name = lib["name"].as_str().unwrap_or("").to_string())));
        f.library = Some(lib);
    }
    ui.label(RichText::new(crate::tl!("Code library")).strong());
    let shown = match &f.library {
        Some(l) => format!("{}  ({} {})", l["name"].as_str().unwrap_or(""), l["count"], crate::tl!("codes")),
        None => crate::tl!("Built-in (Xpress Survey)").to_string(),
    };
    ui.label(RichText::new(shown).color(t.text_dim));
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Load a library…"))).on_hover_text(crate::tl!("Trimble .fxl, Carlson .fld, Xpress Survey .xscodes or its .csv")).clicked() {
            let asked = app.pick_then(crate::Pick::Open, |app, path| {
                let r = app.run("codelibrary", json!({ "path": path }));
                if let Ok(v) = &r {
                    LOADED_LIBRARY.with(|l| *l.borrow_mut() = Some(v.clone()));
                }
                r.map(|_| Value::Null)
            });
            match asked {
                Some(Err(e)) => st.said = Some((false, e)),
                None => st.said = Some((false, crate::tl!("Libraries are loaded in the desktop app, or by Xpress Survey.").to_string())),
                Some(Ok(_)) => {}
            }
        }
        if f.library.is_some() && ui.button(crate::tl!("Use the built-in")).clicked() {
            f.library = None;
        }
        if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Save as .xscodes…"))).on_hover_text(crate::tl!("Xpress Survey's own code library file, which Xpress Survey reads too")).clicked() {
            let mut q = match &f.library {
                Some(l) => json!({ "keys": l["keys"], "controls": l["controls"], "name": l["name"] }),
                None => json!({}),
            };
            let name = format!("{}.xscodes", f.library.as_ref().and_then(|l| l["name"].as_str()).filter(|n| !n.is_empty()).unwrap_or("Xpress Survey codes"));
            let opts = q.clone();
            let asked = app.pick_then(crate::Pick::Save(name.clone()), move |app, path| {
                let mut q = opts;
                q["save"] = json!(path);
                app.run("codelibrary", q)
            });
            let done = |v: &Value| crate::tf!("{n} codes saved to {path}", n = v["count"].to_string(), path = v["saved"].as_str().unwrap_or("").to_string());
            match asked {
                Some(Ok(v)) if !v.is_null() => st.said = Some((true, done(&v))),
                Some(Err(e)) => st.said = Some((false, e)),
                Some(Ok(_)) => {}
                // No file dialog (the web): downloaded.
                None => {
                    q["save"] = json!(name);
                    run(app, st, "codelibrary", q, done);
                }
            }
        }
    });
}

/// The library part of FIELDTOFINISH's parameters.
fn library_params(f: &F2f, q: &mut Value) {
    if let Some(l) = &f.library {
        q["keys"] = l["keys"].clone();
        q["controls"] = l["controls"].clone();
        q["builtIn"] = json!(false);
    }
}

fn f2f_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut f = std::mem::take(&mut st.f2f);
    library_row(app, ui, st, &mut f, t);
    ui.add_space(4.0);
    note(
        ui,
        t,
        crate::tl!("Shots with field codes become points on their layers, with symbols, labels and lines, as Xpress Survey draws them. A number after a code is its line (KR1, KR2). After the code: B begins a line, E ends it, C closes it, RECT squares a building from three corners, JOG a b steps at right angles (negative turns left), JPN p joins to shot p, and PC … PT is an arc. Separate two codes on one shot with /."),
    );
    egui::Grid::new("xpress-f2f").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Plan scale"), |ui| {
            ui.horizontal(|ui| {
                ui.label("1 :");
                ui.add(egui::DragValue::new(&mut f.scale).range(10.0..=100_000.0).speed(10.0));
            });
        });
        grid_row(ui, crate::tl!("Labels"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut f.name, crate::tl!("Name"));
                ui.checkbox(&mut f.height, crate::tl!("Height"));
                ui.checkbox(&mut f.code, crate::tl!("Code"));
            });
        });
        grid_row(ui, crate::tl!("File is P, N, E"), |ui| {
            ui.checkbox(&mut f.swap_xy, "");
        });
    });
    let mut opts = json!({
        "scale": f.scale,
        "labels": { "name": f.name, "height": f.height, "code": f.code },
        "swapXY": f.swap_xy,
    });
    library_params(&f, &mut opts);
    let said = |v: &Value| crate::tf!("{p} points, {l} lines, {s} symbols", p = v["points"].to_string(), l = v["lines"].to_string(), s = v["symbols"].to_string());
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Choose a points file…")).strong())).clicked() {
        let o = opts.clone();
        let asked = app.pick_then_open(crate::Pick::Open, move |app, path| {
            let mut q = o;
            q["path"] = json!(path);
            let r = app.run("fieldtofinish", q);
            if r.is_ok() {
                app.canvas.zoom_pending = true;
            }
            r
        });
        match asked {
            Some(Ok(v)) if !v.is_null() => st.said = Some((true, said(&v))),
            Some(Err(e)) => st.said = Some((false, e)),
            Some(Ok(_)) => {}
            None => st.said = Some((true, crate::tl!("Paste the points below instead.").to_string())),
        }
    }
    ui.add_space(6.0);
    ui.label(RichText::new(crate::tl!("Or paste them")).strong());
    ui.add(egui::TextEdit::multiline(&mut f.pasted).hint_text("101, 1000.000, 2000.000, 100.25, KR1 B").desired_rows(5).desired_width(f32::INFINITY));
    if ui.add_enabled(has_doc(app) && !f.pasted.trim().is_empty(), egui::Button::new(crate::tl!("Draw the pasted points"))).clicked() {
        match pasted_points(&f.pasted) {
            Ok(rows) => {
                let mut q = opts;
                q["points"] = json!(rows);
                if run(app, st, "fieldtofinish", q, said).is_some() {
                    app.canvas.zoom_pending = true;
                }
            }
            Err(e) => st.said = Some((false, e)),
        }
    }
    note(ui, t, crate::tl!("A rerun replaces what the last one drew. Breakline layers' lines are 3D polylines, which Contours and Volumes keep as edges."));
    st.f2f = f;
}

// ---------------------------------------------------------------------------------------------------- parcels and maps

#[derive(Clone, Debug)]
struct Plans {
    // Lot split
    parcel: Option<String>,
    by_areas: bool,
    parts: u32,
    areas: String,
    hinge: bool,
    bearing: String,
    hinge_e: String,
    hinge_n: String,
    from_end: bool,
    prefix: String,
    first: String,
    // Tables
    table: usize,
    decimals: u32,
    name_corners: bool,
    corner_prefix: String,
    // Thematic maps
    field: String,
    method: usize,
    classes: u32,
    fill: bool,
    transparency: f64,
    legend: bool,
    shown: Option<Value>,
    // Map books
    book_area: Option<String>,
    scale: f64,
    paper: usize,
    landscape: bool,
    overlap: f64,
    sheet_prefix: String,
    // Background maps
    source: usize,
    own_url: String,
    own_credit: String,
    detail: usize,
}

impl Default for Plans {
    fn default() -> Self {
        Self {
            parcel: None,
            by_areas: false,
            parts: 2,
            areas: String::new(),
            hinge: false,
            bearing: String::new(),
            hinge_e: String::new(),
            hinge_n: String::new(),
            from_end: false,
            prefix: "Lot ".into(),
            first: "1".into(),
            table: 0,
            decimals: 3,
            name_corners: true,
            corner_prefix: "P".into(),
            field: String::new(),
            method: 0,
            classes: 5,
            fill: true,
            transparency: 50.0,
            legend: true,
            shown: None,
            book_area: None,
            scale: 500.0,
            paper: 3,
            landscape: true,
            overlap: 5.0,
            sheet_prefix: "Sheet ".into(),
            source: 0,
            own_url: String::new(),
            own_credit: String::new(),
            detail: 1,
        }
    }
}

fn units_combo(ui: &mut egui::Ui, salt: &str, units: &mut Units) {
    let names = [crate::tl!("Drawing units"), crate::tl!("Metres"), crate::tl!("Gold Coast feet, heights in metres")];
    let at = match units {
        Units::Drawing => 0,
        Units::Metres => 1,
        Units::GhanaFeet => 2,
    };
    egui::ComboBox::from_id_salt(salt).selected_text(names[at]).truncate().width((ui.available_width() - 8.0).clamp(120.0, 240.0)).show_ui(ui, |ui| {
        ui.selectable_value(units, Units::Drawing, names[0]);
        ui.selectable_value(units, Units::Metres, names[1]);
        ui.selectable_value(units, Units::GhanaFeet, names[2]);
    });
}

/// Numbers in a list typed with commas, semicolons or spaces.
fn number_list(text: &str) -> Result<Vec<f64>, String> {
    text.split([',', ';', ' ', '\t', '\n']).map(str::trim).filter(|v| !v.is_empty()).map(|v| v.parse::<f64>().map_err(|_| crate::tf!("{v} is not a number", v = v.to_string()))).collect()
}

fn lots_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut l = std::mem::take(&mut st.plans);
    note(
        ui,
        t,
        crate::tl!("Cuts a closed parcel into lots: equal lots, or lots of the areas given with the rest of the parcel the last. The cuts run on one bearing, square to the longest side unless one is given, or swing from a corner."),
    );
    picked_line(app, ui, crate::tl!("Parcel"), &mut l.parcel, t);
    egui::Grid::new("xpress-lots").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Lots"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut l.by_areas, false, crate::tl!("Equal"));
                ui.radio_value(&mut l.by_areas, true, crate::tl!("By area"));
            });
        });
        if l.by_areas {
            grid_row(ui, crate::tl!("Areas"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut l.areas).hint_text("450, 450, 600").desired_width((ui.available_width() - 4.0).clamp(100.0, 220.0)));
            });
        } else {
            grid_row(ui, crate::tl!("How many"), |ui| {
                ui.add(egui::DragValue::new(&mut l.parts).range(2..=200));
            });
        }
        grid_row(ui, crate::tl!("Cuts"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut l.hinge, false, crate::tl!("On a bearing"));
                ui.radio_value(&mut l.hinge, true, crate::tl!("From a corner"));
            });
        });
        if l.hinge {
            grid_row(ui, crate::tl!("Corner E, N"), |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut l.hinge_e).hint_text("E").desired_width(90.0));
                    ui.add(egui::TextEdit::singleline(&mut l.hinge_n).hint_text("N").desired_width(90.0));
                });
            });
        } else {
            grid_row(ui, crate::tl!("Bearing"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut l.bearing).hint_text(crate::tl!("square to the longest side")).desired_width((ui.available_width() - 4.0).clamp(100.0, 220.0)));
            });
        }
        grid_row(ui, crate::tl!("Start"), |ui| {
            ui.checkbox(&mut l.from_end, crate::tl!("From the other end"));
        });
        grid_row(ui, crate::tl!("Names"), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut l.prefix).desired_width(60.0));
                ui.add(egui::TextEdit::singleline(&mut l.first).desired_width(40.0));
            });
        });
        grid_row(ui, crate::tl!("Units"), |ui| units_combo(ui, "xpress-lots-units", &mut st.units));
    });
    if l.by_areas && st.units != Units::Drawing {
        note(ui, t, crate::tl!("Areas in square metres; the lots are labelled in m², hectares and acres."));
    }
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app) && l.parcel.is_some(), egui::Button::new(RichText::new(crate::tl!("Split the parcel")).strong())).clicked() {
        let mut q = json!({ "parcel": l.parcel, "fromEnd": l.from_end, "prefix": l.prefix, "names": l.first });
        let mut ok = true;
        if l.by_areas {
            match number_list(&l.areas) {
                Ok(a) if !a.is_empty() => q["areas"] = json!(a),
                Ok(_) => {
                    st.said = Some((false, crate::tl!("Give the lots' areas").to_string()));
                    ok = false;
                }
                Err(e) => {
                    st.said = Some((false, e));
                    ok = false;
                }
            }
        } else {
            q["parts"] = json!(l.parts);
        }
        if l.hinge {
            match (l.hinge_e.trim().parse::<f64>(), l.hinge_n.trim().parse::<f64>()) {
                (Ok(e), Ok(n)) => q["hinge"] = json!([e, n]),
                _ => {
                    st.said = Some((false, crate::tl!("Give the corner's E and N").to_string()));
                    ok = false;
                }
            }
        } else if !l.bearing.trim().is_empty() {
            q["bearing"] = json!(l.bearing.trim());
        }
        if let Some(u) = units(st) {
            q["units"] = u;
        }
        if ok {
            run(app, st, "lotsplit", q, |v| {
                crate::tf!("{n} lots; the parcel is {a}", n = v["lots"].as_array().map_or(0, Vec::len).to_string(), a = format!("{:.2}", v["parcelArea"].as_f64().unwrap_or(0.0)))
            });
        }
    }
    note(ui, t, crate::tl!("A rerun on the same parcel replaces its lots."));
    st.plans = l;
}

fn tables_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut l = std::mem::take(&mut st.plans);
    note(ui, t, crate::tl!("Select the parcels, lines or points to list, then make the table. It is a drawing table, edited like any other, and placed right of what it lists."));
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut l.table, 0, crate::tl!("Coordinates"));
        ui.radio_value(&mut l.table, 1, crate::tl!("Bearings and distances"));
        ui.radio_value(&mut l.table, 2, crate::tl!("Attributes"));
    });
    egui::Grid::new("xpress-tables").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        if l.table < 2 {
            grid_row(ui, crate::tl!("Decimals"), |ui| {
                ui.add(egui::DragValue::new(&mut l.decimals).range(0..=6));
            });
        }
        if l.table == 0 {
            grid_row(ui, crate::tl!("Corners"), |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut l.name_corners, crate::tl!("Name them on the plan"));
                    ui.add(egui::TextEdit::singleline(&mut l.corner_prefix).desired_width(40.0));
                });
            });
        }
    });
    if l.table == 0 {
        note(ui, t, crate::tl!("A point with a NAME attribute names the corner it stands on; the rest are numbered."));
    }
    let picked = app.session.selection().len();
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app) && picked > 0, egui::Button::new(RichText::new(crate::tl!("Make the table")).strong())).clicked() {
        let kind = ["coordinates", "lines", "attributes"][l.table];
        let q = json!({ "kind": kind, "decimals": l.decimals, "prefix": l.corner_prefix, "label": l.name_corners });
        run(app, st, "surveytable", q, |v| crate::tf!("A table of {n} rows", n = v["rows"].to_string()));
    }
    if picked == 0 {
        note(ui, t, crate::tl!("Nothing is selected."));
    }
    note(ui, t, crate::tl!("A rerun of the same kind replaces the table it made before."));
    st.plans = l;
}

/// The attribute names objects in the drawing carry (XPRESSGIS xdata), and the measures worked out.
fn attribute_fields(app: &CadApp) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(d) = app.session.doc() {
        for e in d.model.iter().take(50_000) {
            let x = &e.common.xdata;
            let Some(i) = x.iter().position(|t| t.code == 1001 && t.value == "XPRESSGIS") else { continue };
            for (k, tag) in x[i + 1..].iter().take_while(|t| t.code != 1001).filter(|t| t.code == 1000).enumerate() {
                if k % 2 == 0 && !out.iter().any(|f| f.eq_ignore_ascii_case(&tag.value)) {
                    out.push(tag.value.clone());
                }
            }
        }
    }
    out.sort_by_key(|f| f.to_lowercase());
    for m in ["AREA", "LENGTH"] {
        if !out.iter().any(|f| f.eq_ignore_ascii_case(m)) {
            out.push(m.into());
        }
    }
    out
}

/// Let the control channel see a control (`ui.elements`), so scripts and tests can find it.
fn seen<'a>(ui: &egui::Ui, r: &'a egui::Response, label: &str, role: &'static str) -> &'a egui::Response {
    crate::control::record_widget(ui, r, label, role, None);
    r
}

fn hex_colour(h: &str) -> Option<egui::Color32> {
    let h = h.strip_prefix('#')?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(egui::Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn thematic_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut l = std::mem::take(&mut st.plans);
    note(ui, t, crate::tl!("Colours the objects by one of their attributes, fills closed figures in the same colour, and draws a legend. Text values are categories; numbers are put in classes."));
    let methods = [crate::tl!("Automatic"), crate::tl!("Categories"), crate::tl!("Equal intervals"), crate::tl!("Quantiles")];
    egui::Grid::new("xpress-thematic").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Attribute"), |ui| {
            let shown = if l.field.is_empty() { crate::tl!("Choose…").to_string() } else { l.field.clone() };
            egui::ComboBox::from_id_salt("xpress-thematic-field").selected_text(shown).truncate().width((ui.available_width() - 8.0).clamp(120.0, 240.0)).show_ui(ui, |ui| {
                for f in attribute_fields(app) {
                    let label = f.clone();
                    ui.selectable_value(&mut l.field, f, label);
                }
            });
        });
        grid_row(ui, crate::tl!("Method"), |ui| {
            egui::ComboBox::from_id_salt("xpress-thematic-method").selected_text(methods[l.method]).show_ui(ui, |ui| {
                for (i, m) in methods.iter().enumerate() {
                    ui.selectable_value(&mut l.method, i, *m);
                }
            });
        });
        if l.method != 1 {
            grid_row(ui, crate::tl!("Classes"), |ui| {
                ui.add(egui::DragValue::new(&mut l.classes).range(2..=12));
            });
        }
        grid_row(ui, crate::tl!("Fill"), |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut l.fill, "");
                ui.add_enabled(l.fill, egui::Slider::new(&mut l.transparency, 0.0..=90.0).suffix(crate::tl!("% clear")));
            });
        });
        grid_row(ui, crate::tl!("Legend"), |ui| {
            ui.checkbox(&mut l.legend, "");
        });
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(has_doc(app) && !l.field.is_empty(), egui::Button::new(RichText::new(crate::tl!("Colour the map")).strong())).clicked() {
            let mut q = json!({ "field": l.field, "fill": l.fill, "transparency": l.transparency, "legend": l.legend, "classes": l.classes });
            if l.method > 0 {
                q["method"] = json!(["", "categories", "equal", "quantile"][l.method]);
            }
            if let Some(v) = run(app, st, "thematic", q, |v| crate::tf!("{n} objects in {c} classes", n = v["mapped"].to_string(), c = v["classes"].as_array().map_or(0, Vec::len).to_string())) {
                l.shown = Some(v["classes"].clone());
            }
        }
        if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Take the map away"))).clicked() {
            run(app, st, "thematic", json!({ "clear": true }), |v| crate::tf!("{n} objects have their own colours back", n = v["restored"].to_string()));
            l.shown = None;
        }
    });
    if let Some(classes) = l.shown.as_ref().and_then(Value::as_array) {
        ui.add_space(4.0);
        for c in classes {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                // The class's own colour, as drawn: data, not the panel's.
                ui.painter().rect_filled(r, 2.0, hex_colour(c["color"].as_str().unwrap_or("")).unwrap_or(t.text_faint));
                ui.label(format!("{}  ({})", c["label"].as_str().unwrap_or(""), c["count"]));
            });
        }
    }
    note(ui, t, crate::tl!("Only selected objects are mapped when some are selected. The objects' own colours are kept and given back by a rerun or by Take the map away."));
    st.plans = l;
}

fn mapbook_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut l = std::mem::take(&mut st.plans);
    note(ui, t, crate::tl!("Cuts the site into sheets at a plan scale: a layout a sheet, its viewport showing its part of the plan, named by row and column, with an index of the sheets on the plan."));
    let papers = ["A0", "A1", "A2", "A3", "A4"];
    egui::Grid::new("xpress-mapbook").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Plan scale"), |ui| {
            ui.horizontal(|ui| {
                ui.label("1 :");
                ui.add(egui::DragValue::new(&mut l.scale).range(10.0..=100_000.0).speed(10.0));
            });
        });
        grid_row(ui, crate::tl!("Paper"), |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("xpress-mapbook-paper").selected_text(papers[l.paper]).width(60.0).show_ui(ui, |ui| {
                    for (i, p) in papers.iter().enumerate() {
                        ui.selectable_value(&mut l.paper, i, *p);
                    }
                });
                ui.checkbox(&mut l.landscape, crate::tl!("Landscape"));
            });
        });
        grid_row(ui, crate::tl!("Overlap"), |ui| {
            ui.add(egui::DragValue::new(&mut l.overlap).range(0.0..=50.0).suffix(" %"));
        });
        grid_row(ui, crate::tl!("Names"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut l.sheet_prefix).desired_width(80.0));
        });
        grid_row(ui, crate::tl!("Units"), |ui| units_combo(ui, "xpress-mapbook-units", &mut st.units));
    });
    picked_line(app, ui, crate::tl!("Area"), &mut l.book_area, t);
    note(ui, t, crate::tl!("No area: the whole drawing. With one, sheets it misses are left out."));
    ui.add_space(6.0);
    if ui.add_enabled(has_doc(app), egui::Button::new(RichText::new(crate::tl!("Make the sheets")).strong())).clicked() {
        let mut q = json!({ "scale": l.scale, "paper": papers[l.paper], "landscape": l.landscape, "overlap": l.overlap, "prefix": l.sheet_prefix });
        if let Some(a) = &l.book_area {
            q["area"] = json!(a);
        }
        if let Some(u) = units(st) {
            q["units"] = u;
        }
        run(app, st, "mapbook", q, |v| {
            crate::tf!("{n} sheets, {r} rows by {c} columns", n = v["sheets"].as_array().map_or(0, Vec::len).to_string(), r = v["rows"].to_string(), c = v["cols"].to_string())
        });
    }
    note(ui, t, crate::tl!("A rerun deletes the sheets made before. One Undo takes the whole book back."));
    st.plans = l;
}

thread_local! {
    /// The background map's tiles being fetched, and the call to finish with them.
    static FETCHING: std::cell::RefCell<Option<(fetch::Shared, Value)>> = const { std::cell::RefCell::new(None) };
}

/// Ask the engine which tiles the map needs, and start fetching them.
fn start_background(app: &mut CadApp, ui: &egui::Ui, st: &mut State, q: Value) {
    let Some(v) = run(app, st, "backgroundmap", q.clone(), |_| String::new()) else { return };
    let want: Vec<fetch::Want> = v["need"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Some(fetch::Want { z: t["z"].as_u64()?, x: t["x"].as_u64()?, y: t["y"].as_u64()?, url: t["url"].as_str()?.to_string() }))
        .collect();
    if want.is_empty() {
        st.said = Some((false, crate::tl!("No tiles cover the area").to_string()));
        return;
    }
    st.said = None;
    let job = fetch::start(want, ui.ctx().clone());
    FETCHING.with(|f| *f.borrow_mut() = Some((job, q)));
}

/// Place the background map once its tiles have come (whichever tool is showing).
fn poll_background(app: &mut CadApp, st: &mut State) {
    let done = FETCHING.with(|f| {
        let ready = f.borrow().as_ref().is_some_and(|(j, _)| fetch::lock(j).finished);
        if ready { f.borrow_mut().take() } else { None }
    });
    let Some((job, mut q)) = done else { return };
    let (tiles, failed, why, cancelled) = {
        let mut j = fetch::lock(&job);
        (std::mem::take(&mut j.tiles), j.failed, j.why.clone(), j.cancelled)
    };
    if cancelled {
        st.said = Some((true, crate::tl!("Stopped").to_string()));
        return;
    }
    if tiles.is_empty() {
        st.said = Some((false, crate::tf!("No tiles came: {why}", why = why.unwrap_or_default())));
        return;
    }
    q["tiles"] = json!(tiles);
    run(app, st, "backgroundmap", q, |v| {
        let mut said = crate::tf!("Background map at zoom {z}", z = v["zoom"].to_string());
        if failed > 0 {
            said = format!("{said}; {}", crate::tf!("{n} tiles did not come", n = failed.to_string()));
        }
        said
    });
}

fn background_tool(app: &mut CadApp, ui: &mut egui::Ui, st: &mut State, t: &Tokens) {
    let mut l = std::mem::take(&mut st.plans);
    let mut g = std::mem::take(&mut st.gis);
    refresh_crs(app, &mut g);
    let has_crs = g.current.is_some();
    st.gis = g;
    note(ui, t, crate::tl!("A web map under the drawing, warped into the drawing's coordinate system. The tiles are fetched from the internet, and the source's credit is written under the map."));
    if !has_crs {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::tl!("The drawing has no coordinate system.")).color(t.warn));
            if ui.small_button(crate::tl!("Set it")).clicked() {
                st.tool = Tool::Crs;
            }
        });
    }
    let sources = [crate::tl!("Street map (OpenStreetMap)"), crate::tl!("Aerial imagery (Esri)"), crate::tl!("Topographic (OpenTopoMap)"), crate::tl!("My own tile address")];
    let details = [crate::tl!("Coarse"), crate::tl!("Normal"), crate::tl!("Fine")];
    egui::Grid::new("xpress-background").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        grid_row(ui, crate::tl!("Map"), |ui| {
            egui::ComboBox::from_id_salt("xpress-background-source").selected_text(sources[l.source]).truncate().width((ui.available_width() - 8.0).clamp(120.0, 240.0)).show_ui(ui, |ui| {
                for (i, s) in sources.iter().enumerate() {
                    ui.selectable_value(&mut l.source, i, *s);
                }
            });
        });
        if l.source == 3 {
            grid_row(ui, crate::tl!("Address"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut l.own_url).hint_text("https://…/{z}/{x}/{y}.png").desired_width((ui.available_width() - 4.0).clamp(100.0, 240.0)));
            });
            grid_row(ui, crate::tl!("Credit"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut l.own_credit).hint_text("© …").desired_width((ui.available_width() - 4.0).clamp(100.0, 240.0)));
            });
        }
        grid_row(ui, crate::tl!("Detail"), |ui| {
            ui.horizontal(|ui| {
                for (i, d) in details.iter().enumerate() {
                    let r = ui.radio_value(&mut l.detail, i, *d);
                    seen(ui, &r, d, "radio");
                }
            });
        });
    });
    let fetching = FETCHING.with(|f| {
        f.borrow().as_ref().map(|(j, _)| {
            // One lock: the job's Mutex isn't re-entrant.
            let (done, total) = {
                let g = fetch::lock(j);
                (g.done, g.total)
            };
            (j.clone(), done, total)
        })
    });
    ui.add_space(6.0);
    if let Some((job, done, total)) = fetching {
        ui.horizontal(|ui| {
            ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).text(crate::tf!("{d} of {n} tiles", d = done.to_string(), n = total.to_string())).desired_width((ui.available_width() - 70.0).max(80.0)));
            if ui.button(crate::tl!("Stop")).clicked() {
                fetch::lock(&job).cancelled = true;
            }
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            let ready = has_doc(app) && has_crs && (l.source != 3 || !l.own_url.trim().is_empty());
            let fetch_button = ui.add_enabled(ready, egui::Button::new(RichText::new(crate::tl!("Fetch the map")).strong()));
            if seen(ui, &fetch_button, "Fetch the map", "button").clicked() {
                let source = match l.source {
                    0 => json!("osm"),
                    1 => json!("imagery"),
                    2 => json!("topo"),
                    _ => json!(l.own_url.trim()),
                };
                let pixels = [1024, 2048, 4096][l.detail];
                let mut q = json!({ "source": source, "pixels": pixels });
                if l.source == 3 && !l.own_credit.trim().is_empty() {
                    q["attribution"] = json!(l.own_credit.trim());
                }
                start_background(app, ui, st, q);
            }
            if ui.add_enabled(has_doc(app) && has_crs, egui::Button::new(crate::tl!("Fetch again"))).on_hover_text(crate::tl!("The same map as before: for a drawing opened again, whose map shows as a frame")).clicked() {
                start_background(app, ui, st, json!({ "refresh": true }));
            }
            if ui.add_enabled(has_doc(app), egui::Button::new(crate::tl!("Take it away"))).clicked() {
                run(app, st, "backgroundmap", json!({ "clear": true }), |_| crate::tl!("Background map taken away").to_string());
            }
        });
    }
    note(ui, t, crate::tl!("It covers the drawing and a little round it. The map's pixels stay with the open drawing only: after opening the drawing again, Fetch again."));
    st.plans = l;
}

#[cfg(test)]
mod f2f_tests {
    #[test]
    fn pasted_points_read_with_commas_tabs_or_spaces() {
        let rows = super::pasted_points("P,E,N,Z,CODE\n101, 1000.5, 2000.25, 100.1, KR1 B\n102\t1001\t2001\t100.2\tKR1\n103 1002 2002 100.3 BLD JOG 4 10 CLO").unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0][4], "KR1 B");
        assert_eq!(rows[1][1], 1001.0);
        assert_eq!(rows[2][4], "BLD JOG 4 10 CLO");
        assert!(super::pasted_points("101, 1000\n102, x, y").is_err());
    }
}
