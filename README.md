# CAD Studio

CAD Studio is the CAD program in [Xpress Survey](https://xpresssurveygh.com). It is
[CADCraft](https://github.com/storytold/cadcraft) (MIT OR Apache-2.0, by the ArtCraft team and the
CADCraft contributors) with three changes:

- Xpress Survey's colours: deep green surfaces, an emerald accent, amber points and warnings.
- The name "CAD Studio" wherever the app shows a name. The About window credits CADCraft.
- No update check against CADCraft's releases. CAD Studio's updates come with Xpress Survey.

This branch (`xpress`) holds only the recipe. CADCraft's source is not copied or changed here: each
build checks out a CADCraft release tag and changes it as the recipe says, so following CADCraft
never needs a rebase. CADCraft's own branches are kept as forked and are not built.

| Path | What it does |
| --- | --- |
| `xpress/brand.toml` | Theme token fields, painted colour literals and egui widget colours to set |
| `xpress/rename.toml` | The name change: where it applies, the names kept (fonts, plotters), the About text |
| `xpress/fonts.toml` | Fonts supplied by Xpress Survey (web: font files it sends; desktop: `CADCRAFT_BUNDLED_FONTS`) |
| `xpress/jobs.toml` | SAVEJOB and `xpress.state`, for drawings opened from Xpress Survey's jobs |
| `xpress/embed.toml` | `?embed`: CAD Studio inside a job's page (no menus, SAVE to the job), and xdata in queries |
| `xpress/devices.toml` | No larger textures than the device has, so phones that report less still start |
| `xpress/extension/files/` | CAD Studio's own survey and GIS tools: whole files of ours (engine commands, the Xpress Survey panel), copied in |
| `xpress/extension.toml` | The hooks joining them to CADCraft (command list, Survey menu, the panel's dock entry, Chinese labels) |
| `xpress/transform.py` | Applies them all to a CADCraft checkout; fails when any rule finds nothing to change |
| `.github/workflows/build.yml` | Builds the web zip and the desktop programs, and publishes a release |
| `.github/workflows/sync.yml` | Each Monday, builds CADCraft's latest release if it has no CAD Studio build yet |

## Releases

Tags are `v<CADCraft version>-xs.<n>`, as in `v0.20.1-xs.1`; `n` counts CAD Studio builds of that
CADCraft release. Each release has:

- `cadcraft-web-<version>.zip`: the browser build. Xpress Survey pins it in
  `cadcraft/cadcraft.lock.json` and serves it at `/cadcraft/`.
- `cad-studio-<version>-<target>.tar.gz` (`.zip` on Windows): the desktop program for
  `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`,
  `aarch64-pc-windows-msvc` and `universal-apple-darwin`, with the licences and a list of the files
  the transform changed. The programs are not signed.
- `SHA256SUMS.txt`.

The desktop programs are built for speed: fat LTO, one codegen unit, and x86-64-v2 on x86_64.

## Trying the recipe locally

```sh
git clone https://github.com/storytold/cadcraft cadcraft-src
git -C cadcraft-src checkout v0.20.1
python3 xpress/transform.py cadcraft-src --check   # what would change
python3 xpress/transform.py cadcraft-src           # change it
cd cadcraft-src && cargo run --release -p cadcraft
```

Python 3.11 or newer. When a new CADCraft release moves something the recipe changes, the
transform names each rule it could not place and changes nothing; update the rule in
`brand.toml` or `rename.toml` (or the hook in `extension.toml`).

## The survey tools (extension)

CAD Studio's survey and GIS tools are ours, not CADCraft's, and ride on every CADCraft release:

- Our code lives as whole files under `xpress/extension/files/`, at the paths they take in CADCraft's tree
  (`crates/engine/src/cmd/xpress/…` for commands, `crates/ui-egui/src/xpress.rs` for the panel). The transform
  copies them in and refuses to overwrite a file CADCraft has.
- `extension.toml` holds the few one-line hooks into CADCraft's own files, each matched exactly once like every
  other rule. When CADCraft moves one, the build stops and names it.
- The crates the tools use (`spade` for surfaces) are added to CADCraft's `Cargo.lock` by the source step, which
  keeps every version CADCraft locked.
- A change in an API we use fails the compile, so a release never ships with a broken tool.

The tools so far (Survey menu, and the Xpress Survey panel from the toolbar's grid icon):

- Terrain: CONTOURS, SURFACE.INFO, SPOTHEIGHTS, GRIDHEIGHTS, VOLUMES (CUTFILL), PROFILE, XSECTIONS.
- COGO: INVERSE, SIDESHOT, COGOINTERSECT, TRAVERSE (adjustment by Bowditch or transit).
- GIS: CRS, CRS.CONVERT, CRS.REPROJECT, GISIMPORT and GISEXPORT (GeoJSON, KML, KMZ, shapefiles, CSV).
- Data: ATTRIBUTES, ATTRIBUTES.SELECT, ATTRIBUTES.LABEL.
- Points: FIELDTOFINISH (F2F), with Xpress Survey's code library and line commands; CODELIBRARY (Trimble .fxl, Carlson .fld, Xpress Survey .xscodes and .csv).
- Parcels: LOTSPLIT, SURVEYTABLE (coordinate, bearing-and-distance and attribute tables).
- Maps: THEMATIC, MAPBOOK, BACKGROUNDMAP.

When CADCraft ships its planned plug-in API (Rust compiled to WebAssembly), the tools can move to it and the
hooks go.

## Licence

As CADCraft: MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`).
CAD Studio is not affiliated with the ArtCraft team or with Autodesk, Inc.
