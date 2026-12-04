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

/// Add `kind` to the space being edited, on `layer`, ByLayer, with `tags` as its xdata.
pub fn add_on(s: &mut Session, layer: &str, kind: EntityKind, tags: Vec<RawTag>) -> Result<Handle> {
    let space = s.space();
    let common = Common { layer: layer.into(), color: Color::ByLayer, xdata: tags, ..Common::default() };
    Ok(s.doc_mut()?.add(&space, common, kind)?)
}
