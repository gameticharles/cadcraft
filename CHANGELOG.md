# Changelog

## Unreleased

- Phase 5, field to finish (Survey ▸ Points ▸ Field to Finish…, and the panel's Points tools):
  - FIELDTOFINISH (F2F, XF2F): surveyed shots with field codes, from a points file (P,E,N,Z,code, or with a
    header) or pasted, become points on their layers, symbols, labels and linework, as Xpress Survey draws them.
    It uses Xpress Survey's code library (src/survey/f2f.ts): the same layers, colours and symbols, and the same
    line commands as its line builder (src/survey/topo.ts). Those are a line number after the code (KR1, KR2),
    B/E/C, RECT (the fourth corner squared from three), JOG (right-angle steps), JPN (join to a shot) and
    PC … PT or 3PT arcs through the shots. Several codes on one shot are separated by `/`.
  - A code goes to the key with the longest matching prefix. So TRK1 is a track, not a tree for `TR*`: Xpress
    Survey sorts whole patterns by length, and its TRK shots go to the trees. Each code on a multi-coded shot
    runs its own line commands.
  - The shots are POINTs with their name and code as attributes. Lines on breakline layers are 3D polylines
    that CONTOURS and VOLUMES keep as edges. Inverts, roofs, eaves and cables stay out of surfaces. Symbols are
    references to the `XS-SYM-<symbol>` blocks Xpress Survey's drawings use, sized for the plan scale (1:500).
    Labels give the name, the height and optionally the code. A rerun replaces what the last run drew.
  - Codes that no key matches get a layer of their own: points, or a line when the code has a line command.
    Code library files (Carlson .fld, Trimble .fxl and the like) are not read yet. Custom keys can be given to
    the command.

## v0.21.0-xs.3 (2026-12-04)

- Phase 4, GIS (Survey ▸ GIS and Survey ▸ Data, and the panel's GIS tools):
  - CRS (XCRS): the drawing's coordinate system. It is kept in the description of an off, unplotted layer
    `XPRESS-CRS`, so it goes with the drawing through DXF and DWG, AutoCAD included. Built in are Xpress Survey's
    systems, with the same proj4 definitions as its `src/survey/crs.ts` (Ghana National Grid in Gold Coast feet,
    Accra TM 1 NW, Accra and WGS 84 latitude and longitude), every WGS 84 UTM zone, and Web Mercator. Any other
    system is given as a proj4 definition. Transformations use `proj4rs`, and heights are never changed.
  - CRS.CONVERT (XCONVERT): points from one system to another, with latitude and longitude also in D°M'S".
  - CRS.REPROJECT (XREPROJECT): the drawing, or the objects given, moved to another system point by point.
    Polyline arc segments stay arcs through their moved ends. Circles, text and blocks are scaled by the
    systems' scale at their centre or insertion point. Other objects (plain arcs, ellipses, hatches) are left
    where they are and counted in the result.
  - GISIMPORT (XIMPORT, SHPIN, KMLIN): GeoJSON, KML, KMZ, shapefiles (a .shp with its .dbf and .prj, or zipped)
    and CSV points. Each file is moved from its own system (its .prj, or WGS 84 for GeoJSON and KML) to the
    drawing's. An empty drawing with no system takes the data's UTM zone. The objects go on a layer named after
    the file, or one layer per value of a field, and the file's fields become their attributes. Opening, or
    dropping, one of these files imports it into the drawing shown, on the desktop and on the web.
  - GISEXPORT (XEXPORT, SHPOUT, KMLOUT, GOOGLEEARTH): the layers that are on, the selection, or chosen layers, out
    to the same formats with their attributes, layers and colours. KML and KMZ are in WGS 84 for Google Earth,
    optionally clamped to the ground, and so is GeoJSON unless another system is asked for. Shapefiles are one
    per kind (points, lines, polygons) with a .prj, or zipped.
  - ATTRIBUTES (XATTR), ATTRIBUTES.SELECT (XQUERY) and ATTRIBUTES.LABEL (XLABEL): named fields on any object,
    kept as `XPRESSGIS` xdata so they survive DXF and DWG and copying. You can read, set and remove them,
    select objects by a field (numbers compare as numbers), and label each object from a template such as
    `{NAME} {AREA}`, where AREA, LENGTH, LAYER and HANDLE are worked out.
  - Checked against GDAL and proj4js: points converted to UTM 30N and to the Ghana grid agree to the millimetre.
    Files GDAL wrote land where GDAL puts them, and GDAL reads back what CAD Studio writes, every vertex
    unchanged.
  - The panel's coordinate-system pickers and attribute rows fit the panel's width.

## v0.21.0-xs.2 (2026-12-04)

- The survey tools extension (`xpress/extension/`, `extension.toml`): CAD Studio's own survey and GIS tools,
  copied into each CADCraft release with a few anchored hooks. `transform.py` copies the files and applies
  `[[text]]` and `[[append]]` (catalog lines) hooks; the source step adds the tools' crates to `Cargo.lock`.
- First tools: CONTOURS (Survey ▸ Terrain ▸ Contours from Points…) and SURFACE.INFO. They work from points,
  block references, 3D polylines (also kept as breaklines) and polylines with an elevation, using a constrained
  Delaunay TIN (`spade`) with the site edge's long slivers peeled off. CONTOURS draws minor and major contours
  as polylines at their elevation on C-TOPO-MINR and C-TOPO-MAJR, smoothed and labelled along the line on
  C-TOPO-TEXT, with `XPRESS` xdata. The interval is recommended from the relief, and the maths matches Xpress
  Survey's own (src/survey/topo-engine.ts). A rerun replaces the contours drawn before.
- The Xpress Survey panel: a dock panel beside Layers and Properties (Survey ▸ Xpress Survey Panel, the toolbar's
  grid icon). Typing CONTOURS opens it at Contours from Points; scripts and the control channel run the command
  directly with JSON.
- A Survey menu between Modify and Window. Its labels are in the Chinese catalog.
- Phase 2, terrain (Survey ▸ Terrain, and tools in the panel):
  - VOLUMES (CUTFILL): cut and fill between the ground and either a level or sloped pad, or a second surface
    on other layers. It works inside a closed-polyline boundary or over the whole surface, with a fill factor.
    Units are drawing units, metres, or Gold Coast feet on the grid with heights in metres. The depth surface
    is flat on every triangle (a second surface is overlaid edge for edge), so every prism is exact, including
    triangles split on the zero line. It also finds the balancing pad level, draws the daylight line on
    C-TOPO-DAYL, and puts a report left of the site on C-TOPO-VOLS. On the sample topo job, plan area, net
    volume and balanced level match Xpress Survey's topo-3d.ts. Cut and fill each come out 296.6 m³ lower,
    because Xpress Survey splits mixed triangles by proportion.
  - SPOTHEIGHTS: elevation labels on C-TOPO-SPOT, thinned to 70/50/20% the way Xpress Survey thins them,
    with optional crosses.
  - GRIDHEIGHTS: a cross and elevation at each node of a round-spaced grid read from the surface, inside a
    boundary if given, on C-TOPO-GRID.
  - PROFILE: a long section along a polyline or line, read where it crosses each triangle, so the drawn ground
    line is exact. It has a gridded frame at a vertical exaggeration, chainage, ground-level and design-level
    bands, and an optional design surface. It is drawn right of the site on C-PROF-*, and a rerun replaces the
    same line's profile.
  - XSECTIONS: cross sections square to the line at a regular chainage, drawn as a sheet below the site on
    C-SECT-*, with the section lines and chainages on the plan.
- The panel opens as a tab beside Properties, so it has the column's height. Tools that take a picked line
  read the whole drawing (or layers), since picking selects the line.
- Phase 3, COGO (Survey ▸ COGO, and the panel's COGO tools). Bearings are whole-circle grid bearings from grid
  north, printed as Ghanaian plans print them (`070°12'30"`). They can be typed as `070-12-30`, `070°12'30"`,
  `70 12 30`, `N45-30E`, decimal degrees, or DDD.MMSS when asked.
  - INVERSE (INV): the bearing, distance, ΔE, ΔN, ΔZ, slope distance and grade between points. On the command
    line it picks a chain of points with snaps, showing the bearing and distance live at the cursor. Close gives
    the perimeter and area, and Label writes the bearing above each leg and the distance below.
  - SIDESHOT (BD): a point at a bearing and distance from an occupied point, with the line to it, on C-COGO-*.
    It has an optional rise and name. On the command line it keeps setting points from the same station, and
    Move occupies the last one (a traverse).
  - COGOINTERSECT (XINT): bearing–bearing, bearing–distance and distance–distance intersections from two known
    points, with both answers when there are two, or the one nearest a given point.
  - TRAVERSE (XTRAV): a traverse from a known station, from observed angles (clockwise from the backsight,
    whose bearing is given or read from a reference object's coordinates) or from bearings, closing on its start,
    on a known station, or open.
    - When a closing angle onto a known bearing is given, the angular misclosure is shared equally among the
      angles.
    - Departures and latitudes give the linear misclosure and its precision (1 in N).
    - The misclosure is adjusted by Bowditch's rule or the transit rule, or not at all, and an optional scale
      factor takes ground distances to the grid.
    - It draws the adjusted traverse (C-TRAV-*) with stations named and legs labelled as plans do, gives the
      area of a loop, and writes the computation sheet as a report.
    - On a five-station loop with 20" and 4 cm put in, the adjusted coordinates agree with an independent
      computation to 0.012 mm.
  - In the panel, each point has E, N (and Z) fields and a Pick button that takes the point from the canvas,
    with snaps (XPRESS.PICKPOINT). The traverse form has a table of legs, and legs can also be pasted one to a
    line.
  - COGO lines, labels and reports, and points with no height, are never read into a surface. A point set with a
    height is (xdata `pt:cogo`, as Xpress Survey's shots).

## v0.21.0-xs.1 (2026-12-04)

- The recipe follows CADCraft 0.21.0, whose shared code moved to the Craft libraries: the app's name now comes
  from `os_window.rs`, portable and profile folders are left alone, the update check stays off, and About shows
  the drawn name. SAVEJOB and `xpress.state` are on CADCraft's touches-no-files list.
- Linux builds install `libdbus-1-dev`.

## xs.5 (2026-11-14)

- `devices.toml`: the web build asks the graphics device for no larger textures than it has. eframe asked for
  8192 pixels a side, and a device reporting 4096 for WebGL2 (some phones' browsers) refused it, so CAD Studio
  didn't start there ("Limit 'max_texture_dimension_2d' value 8192 is better than allowed 4096").
- `embed.toml` (not used by Xpress Survey yet): `?embed` in the web build's URL, for CAD Studio inside a job's
  page: no menu bar, Tool Bar, file tabs or Start page, and its panel layout isn't saved. Typed SAVE and QSAVE
  (Ctrl+S) run SAVEJOB; NEW, OPEN, CLOSE, SAVEAS, EXPORT, PLOT, PUBLISH, WBLOCK and the like say they aren't in
  the job's drawing. The page's own calls (`window.cadcraft.execute`) are unchanged.
- `embed.toml`: the `entities` and `drawing.inspect` queries give each entity's xdata (`xdata`: DXF groups), so
  Xpress Survey's page finds the ids it wrote (`1001 XPRESS`).

## xs.4 (2026-11-14)

- `jobs.toml` (applied by `transform.py` after `fonts.toml`): `SAVEJOB`, typed in CAD Studio, asks Xpress
  Survey's page to save the drawing's boundary to the job it was opened from; `xpress.state` tells the page how
  many SAVEJOBs there have been and gives a mark of the active drawing that changes with each edit, undo and
  redo, for the page's running summary of what would change. Both names in the Chinese catalog.

## xs.3 (2026-11-14)

- `fonts.toml`: the web build redraws with newly arrived fonts only when a drawing is open. Xpress
  Survey sends its fonts as CAD Studio starts, and the command line said "command `regenall` is not
  available right now: no drawing open".

## xs.2 (2026-11-14)

- `fonts.toml`: the web build takes TrueType and OpenType font files (from its own Open too, and as
  Xpress Survey's page sends its stand-ins for Windows fonts) and registers them under their file
  names; the desktop build reads the folders named in `CADCRAFT_BUNDLED_FONTS`, after every
  installed font.
- The web zip carries `XPRESS-MODIFICATIONS.txt` too (`v0.20.1-xs.1` has it only in the desktop archives).

## xs.1 (2026-11-13)

- The recipe: `xpress/transform.py` with `brand.toml` (Xpress Survey's colours, set in CADCraft's
  theme source) and `rename.toml` (CADCraft → CAD Studio in what the app shows; font, plotter and
  settings-folder names kept; About credits CADCraft; no update check against CADCraft's releases).
- `build.yml` builds the web zip and desktop programs for Linux, Windows (x64, arm64) and macOS
  (universal) and publishes `v<CADCraft version>-xs.<n>`; `sync.yml` builds each new CADCraft
  release weekly.
- First build: CADCraft v0.20.1.
