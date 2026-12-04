//! CAD Studio's own survey and GIS tools (Xpress Survey).
//!
//! This module is not CADCraft's: the fork's recipe (`xpress/extension/` on the `xpress` branch of
//! github.com/gameticharles/cadcraft) copies it into each CADCraft release and joins it to the command list with
//! one line in `cmd.rs`. Everything here goes through CADCraft's own `Session`, so its commands undo, script, run
//! from the command line, the menus (Survey) and the control channel like CADCraft's.
//!
//! Objects the tools make carry xdata under the application `XPRESS` (as Xpress Survey's jobs do): a `1000` string
//! saying what the object is (`contour:major`), then values (`1040` reals) where they help.

mod contours;
mod out;
mod surface;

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
    ]
}

/// Ids of the tools' commands that touch no files (CADCraft's file-access lists).
pub const NO_FILES: &[&str] = &["contours", "surface.info"];
