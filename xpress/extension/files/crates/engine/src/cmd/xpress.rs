//! CAD Studio's own survey and GIS tools (Xpress Survey).
//!
//! This module is not CADCraft's: the fork's recipe (`xpress/extension/` on the `xpress` branch of
//! github.com/gameticharles/cadcraft) copies it into each CADCraft release and joins it to the command list with
//! one line in `cmd.rs`. Everything here goes through CADCraft's own `Session`, so its commands undo, script, run
//! from the command line, the menus (Survey) and the control channel like CADCraft's.
//!
//! Objects the tools make carry xdata under the application `XPRESS` (as Xpress Survey's jobs do): a `1000` string
//! saying what the object is (`contour:major`), then values (`1040` reals) where they help.

mod angle;
mod background;
mod attrs;
mod codelib;
mod cogo;
mod contours;
mod crs;
mod f2f;
mod gis;
mod gisfmt;
mod lots;
mod mapbook;
mod out;
mod profile;
mod sample;
mod spots;
mod tables;
mod thematic;
mod surface;
mod traverse;
mod volume;

pub use cogo::take_pick;
pub use gis::{is_gis_name, open_gis};

use super::CommandSpec;

/// The application name of the tools' xdata (`1001 XPRESS`).
pub const XDATA_APP: &str = "XPRESS";

/// The tools' commands, in the Survey menu.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("contours", "Contours from Points...", contours::run)
            .menu(&["Survey", "Terrain", "Contours from Points..."])
            .alias(&["xcontours", "xcon"])
            .params(contours::PARAMS),
        CommandSpec::new("surface.info", "Surface Information", contours::run_info)
            .menu(&["Survey", "Terrain", "Surface Information"])
            .params(surface::INFO_PARAMS)
            .noundo(),
        CommandSpec::new("spotheights", "Spot Heights...", spots::run_spots)
            .menu(&["Survey", "Terrain", "Spot Heights..."])
            .alias(&["xspot"])
            .params(spots::SPOT_PARAMS),
        CommandSpec::new("gridheights", "Grid of Heights...", spots::run_grid)
            .menu(&["Survey", "Terrain", "Grid of Heights..."])
            .alias(&["xgrid"])
            .params(spots::GRID_PARAMS),
        CommandSpec::new("volumes", "Earthwork Volumes...", volume::run)
            .menu(&["Survey", "Terrain", "Earthwork Volumes..."])
            .alias(&["xvol", "cutfill"])
            .params(volume::PARAMS),
        CommandSpec::new("profile", "Profile...", profile::run_profile)
            .menu(&["Survey", "Terrain", "Profile..."])
            .alias(&["xprof"])
            .params(profile::PROFILE_PARAMS),
        CommandSpec::new("xsections", "Cross Sections...", profile::run_sections)
            .menu(&["Survey", "Terrain", "Cross Sections..."])
            .alias(&["xsec", "crosssections"])
            .params(profile::SECTIONS_PARAMS),
        CommandSpec::new("inverse", "Inverse", cogo::run_inverse)
            .menu(&["Survey", "COGO", "Inverse"])
            .alias(&["xinv", "inv"])
            .params(cogo::INVERSE_PARAMS)
            .interactive(|_| Ok(Box::new(cogo::InverseM::default()))),
        CommandSpec::new("sideshot", "Point by Bearing and Distance", cogo::run_sideshot)
            .menu(&["Survey", "COGO", "Point by Bearing and Distance"])
            .alias(&["xpt", "bd"])
            .params(cogo::SIDESHOT_PARAMS)
            .interactive(|_| Ok(Box::new(cogo::SideshotM::default()))),
        CommandSpec::new("cogointersect", "Intersection...", cogo::run_intersect)
            .menu(&["Survey", "COGO", "Intersection..."])
            .alias(&["xint"])
            .params(cogo::INTERSECT_PARAMS),
        CommandSpec::new("traverse", "Traverse Adjustment...", traverse::run)
            .menu(&["Survey", "COGO", "Traverse Adjustment..."])
            .alias(&["xtrav", "trav"])
            .params(traverse::PARAMS),
        CommandSpec::new("xpress.pickpoint", "Pick a Point for the Panel", cogo::run_pickpoint)
            .params("{at: [e, n, z?]} (the panel's Pick buttons run it on the canvas)")
            .noundo()
            .interactive(|_| Ok(Box::new(cogo::PickM))),
        CommandSpec::new("lotsplit", "Split a Parcel into Lots...", lots::run)
            .menu(&["Survey", "Parcels", "Split a Parcel into Lots..."])
            .alias(&["lotdivide", "xlots"])
            .params(lots::PARAMS),
        CommandSpec::new("surveytable", "Survey Table...", tables::run)
            .menu(&["Survey", "Parcels", "Survey Table..."])
            .alias(&["xtable", "pointtable", "linetable"])
            .params(tables::PARAMS),
        CommandSpec::new("thematic", "Thematic Map...", thematic::run)
            .menu(&["Survey", "Data", "Thematic Map..."])
            .alias(&["xtheme", "thematicmap"])
            .params(thematic::PARAMS),
        CommandSpec::new("mapbook", "Map Book...", mapbook::run)
            .menu(&["Survey", "Data", "Map Book..."])
            .alias(&["xmapbook", "sheets"])
            .params(mapbook::PARAMS),
        CommandSpec::new("backgroundmap", "Background Map...", background::run)
            .menu(&["Survey", "Data", "Background Map..."])
            .alias(&["xbasemap", "basemap"])
            .params(background::PARAMS),
        CommandSpec::new("fieldtofinish", "Field to Finish...", f2f::run)
            .menu(&["Survey", "Points", "Field to Finish..."])
            .alias(&["f2f", "xf2f"])
            .params(f2f::PARAMS),
        CommandSpec::new("codelibrary", "Field Code Library...", codelib::run)
            .menu(&["Survey", "Points", "Field Code Library..."])
            .alias(&["f2flibrary", "xcodes"])
            .params(codelib::PARAMS),
        CommandSpec::new("crs", "Coordinate System...", crs::run_crs)
            .menu(&["Survey", "GIS", "Coordinate System..."])
            .alias(&["xcrs"])
            .params(crs::CRS_PARAMS),
        CommandSpec::new("crs.convert", "Convert Coordinates...", crs::run_convert)
            .menu(&["Survey", "GIS", "Convert Coordinates..."])
            .alias(&["xconvert"])
            .params(crs::CONVERT_PARAMS)
            .noundo(),
        CommandSpec::new("crs.reproject", "Move Drawing to Another System...", crs::run_reproject)
            .menu(&["Survey", "GIS", "Move Drawing to Another System..."])
            .alias(&["xreproject"])
            .params(crs::REPROJECT_PARAMS),
        CommandSpec::new("gisimport", "Import GIS File...", gis::run_import)
            .menu(&["Survey", "GIS", "Import GIS File..."])
            .alias(&["ximport", "shpin", "kmlin"])
            .params(gis::IMPORT_PARAMS),
        CommandSpec::new("gisexport", "Export GIS File...", gis::run_export)
            .menu(&["Survey", "GIS", "Export GIS File..."])
            .alias(&["xexport", "shpout", "kmlout", "googleearth"])
            .params(gis::EXPORT_PARAMS)
            .noundo(),
        CommandSpec::new("attributes", "Attributes...", attrs::run)
            .menu(&["Survey", "Data", "Attributes..."])
            .alias(&["xattr"])
            .params(attrs::PARAMS),
        CommandSpec::new("attributes.select", "Select by Attribute...", attrs::run_select)
            .menu(&["Survey", "Data", "Select by Attribute..."])
            .alias(&["xquery"])
            .params(attrs::SELECT_PARAMS)
            .noundo(),
        CommandSpec::new("attributes.label", "Label by Attribute...", attrs::run_label)
            .menu(&["Survey", "Data", "Label by Attribute..."])
            .alias(&["xlabel"])
            .params(attrs::LABEL_PARAMS),
    ]
}

/// Ids of the tools' commands that touch no files (CADCraft's file-access lists).
pub const NO_FILES: &[&str] = &[
    "contours",
    "surface.info",
    "spotheights",
    "gridheights",
    "volumes",
    "profile",
    "xsections",
    "inverse",
    "sideshot",
    "cogointersect",
    "traverse",
    "xpress.pickpoint",
    "crs",
    "crs.convert",
    "crs.reproject",
    "attributes",
    "attributes.select",
    "attributes.label",
    "lotsplit",
    "surveytable",
    "thematic",
    "mapbook",
    "backgroundmap",
];

/// Ids of the tools' commands that read or write files, each path held to the automation roots where it is touched.
pub const FILES: &[&str] = &["gisimport", "gisexport", "fieldtofinish", "codelibrary"];

#[cfg(test)]
mod tests {
    /// Each tool is on CADCraft's file-access lists, as touching files or not (xpress/extension.toml adds them there).
    #[test]
    fn every_tool_is_listed_for_file_access() {
        for spec in super::specs() {
            if super::FILES.contains(&spec.id) {
                assert!(crate::file_access::commands::FILES.contains(&spec.id), "{} is not in file_access FILES", spec.id);
            } else {
                assert!(super::NO_FILES.contains(&spec.id), "{} is not in NO_FILES", spec.id);
                assert!(crate::file_access::commands::NO_FILES.contains(&spec.id), "{} is not in file_access NO_FILES", spec.id);
            }
        }
    }
}
