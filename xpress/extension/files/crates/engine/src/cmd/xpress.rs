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
mod profile;
mod sample;
mod spots;
mod surface;
mod volume;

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
    ]
}

/// Ids of the tools' commands that touch no files (CADCraft's file-access lists).
pub const NO_FILES: &[&str] = &["contours", "surface.info", "spotheights", "gridheights", "volumes", "profile", "xsections"];

#[cfg(test)]
mod tests {
    /// Each tool is on CADCraft's touches-no-files list (xpress/extension.toml adds them there).
    #[test]
    fn every_tool_is_listed_as_touching_no_files() {
        for spec in super::specs() {
            assert!(super::NO_FILES.contains(&spec.id), "{} is not in NO_FILES", spec.id);
            assert!(crate::file_access::commands::NO_FILES.contains(&spec.id), "{} is not in file_access NO_FILES", spec.id);
        }
    }
}
