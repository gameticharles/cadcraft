//! Where the tools put what they make: their layers (made with a colour when missing, never recoloured when the
//! surveyor has them) and objects carrying the tools' xdata.

use cadcraft_color::Color;
use cadcraft_doc::{Common, EntityKind, Handle, RawTag};

use super::XDATA_APP;
use crate::{Result, Session};

/// A layer the tools draw on, with the colour (ACI) it is made with.
#[derive(Clone, Debug)]
pub struct OutLayer {
    pub name: String,
    pub color: i16,
}

impl OutLayer {
    pub fn new(name: impl Into<String>, color: i16) -> Self {
        Self { name: name.into(), color }
    }
}

/// Make `layer` if the drawing has none of that name, in its colour; a layer already there keeps its own.
pub fn ensure_layer(s: &mut Session, layer: &OutLayer) -> Result<()> {
    let d = s.doc_mut()?;
    if d.ensure_layer(&layer.name)
        && let Some(l) = d.layer_mut(&layer.name)
    {
        l.color = Color::from_aci(layer.color);
    }
    Ok(())
}

/// The tools' xdata: `1001 XPRESS`, `1000 what`, then each value as a `1040` real.
pub fn xdata(what: &str, values: &[f64]) -> Vec<RawTag> {
    let mut tags = vec![RawTag { code: 1001, value: XDATA_APP.into() }, RawTag { code: 1000, value: what.into() }];
    tags.extend(values.iter().filter(|v| v.is_finite()).map(|v| RawTag { code: 1040, value: format!("{v}") }));
    tags
}

/// Whether xdata says the tools made the object as `what…` (`1001 XPRESS`, then `1000 what…`).
pub fn made_as(tags: &[RawTag], what: &str) -> bool {
    tags.iter()
        .position(|t| t.code == 1001 && t.value == XDATA_APP)
        .and_then(|i| tags.get(i + 1))
        .is_some_and(|t| t.code == 1000 && t.value.starts_with(what))
}

/// What the tools' drawings are called in their xdata: none of it is ground to read a surface from. (Xpress
/// Survey's own shots carry `pt:<id>`, and are.)
pub const DRAWN: &[&str] =
    &["contour", "spot", "grid", "volume", "profile", "section", "traverse:", "cogo:", "f2f:", "lot@", "table:", "theme:", "book:", "bg:"];

/// Whether the tools drew the object (any of [`DRAWN`]).
pub fn drawn_by_tools(tags: &[RawTag]) -> bool {
    DRAWN.iter().any(|w| made_as(tags, w))
}

/// Erase the objects of the space being edited that the tools made as `what…`; how many went.
pub fn erase_made(s: &mut Session, what: &str) -> Result<usize> {
    let space = s.space();
    let d = s.doc_mut()?;
    let old: Vec<Handle> =
        d.space(&space).map(|st| st.iter().filter(|e| made_as(&e.common.xdata, what)).map(|e| e.handle).collect()).unwrap_or_default();
    let mut n = 0;
    if let Some(store) = d.space_mut(&space) {
        for h in old {
            n += usize::from(store.remove(h).is_some());
        }
    }
    Ok(n)
}

/// A text at `at` (its middle-centre, or left-middle when `left`), `rotation` radians, as the tools write them.
pub fn text(at: (f64, f64), z: f64, height: f64, value: String, rotation: f64, left: bool) -> EntityKind {
    let p = cadcraft_geom::Vec3::new(at.0, at.1, z);
    EntityKind::Text(cadcraft_doc::Text {
        insert: p,
        align_pt: Some(p),
        height,
        value,
        rotation,
        width_factor: 1.0,
        oblique: 0.0,
        style: "Standard".into(),
        halign: if left { cadcraft_doc::HAlign::Left } else { cadcraft_doc::HAlign::Center },
        valign: cadcraft_doc::VAlign::Middle,
    })
}

/// A 2D polyline through `pts` at elevation `z`.
pub fn pline(pts: &[(f64, f64)], closed: bool, z: f64) -> EntityKind {
    EntityKind::LwPolyline(cadcraft_doc::LwPolyline {
        vertices: pts.iter().map(|&(x, y)| cadcraft_geom::PolyVertex::new(cadcraft_geom::Vec2::new(x, y))).collect(),
        closed,
        const_width: 0.0,
        elevation: z,
        plinegen: false,
    })
}

/// A multiline text, top-left at `at`, lines joined as MTEXT paragraphs.
pub fn mtext(at: (f64, f64), height: f64, lines: &[String]) -> EntityKind {
    let escaped: Vec<String> = lines.iter().map(|l| l.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}")).collect();
    EntityKind::MText(cadcraft_doc::MText {
        insert: cadcraft_geom::Vec3::new(at.0, at.1, 0.0),
        height,
        width: 0.0,
        attach: 1,
        rotation: 0.0,
        style: "Standard".into(),
        contents: escaped.join("\\P"),
        line_spacing: 1.0,
        line_spacing_exact: false,
        columns: None,
    })
}

/// Add `kind` to the space being edited, on `layer`, ByLayer, with `tags` as its xdata.
pub fn add_on(s: &mut Session, layer: &str, kind: EntityKind, tags: Vec<RawTag>) -> Result<Handle> {
    let space = s.space();
    let common = Common { layer: layer.into(), color: Color::ByLayer, xdata: tags, ..Common::default() };
    Ok(s.doc_mut()?.add(&space, common, kind)?)
}
