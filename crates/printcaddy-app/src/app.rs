use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui::{Color32, Pos2, Rect, Sense};
use printcaddy_core::{
    approximate_layer, bambu_material, bambu_materials, document_from_obj, document_from_step,
    document_to_obj, document_to_step, document_to_stl, export_3mf, export_bambu_3mf,
    extract_loaded_filaments, import_3mf, import_bambu_3mf, import_capture, import_dxf, import_stl,
    import_svg, otsu, trace_outline, TraceOptions,
    ray_plane_y, slice_plate, snap_mm, standard_settings, AlignAxis, AlignTarget, BooleanOp,
    Document, FilamentRef, Object,
    History, InfillPattern, LoadedFilament, ObjectId, PathKind, PresetId, Ray, Shape, SketchDef,
    SketchOp, SliceResult, SliceSettings, DEFAULT_BAMBU_MATERIAL, DEFAULT_MODEL_COLOR,
    DEFAULT_SNAP_MM, PLATE_SIZE_MM,
};

use crate::camera::Camera;
use crate::chrome;
use crate::drive;
use crate::files::{self, Incoming};
use crate::library::{self, SavedProject};
use crate::overlay::{self, Gizmo};
use crate::renderer::ViewportPainter;
use crate::scene::{self, UploadedMesh};
use crate::theme::{self, ThemeId};

const DRAG_SLOP: f32 = 5.0;

enum Gesture {
    None,
    Orbit {
        last: Pos2,
        origin: Pos2,
        engaged: bool,
    },
    Move {
        id: ObjectId,
        plane_y: f32,
        grab_x: f32,
        grab_z: f32,
        start_x: f32,
        start_z: f32,
        group: Vec<(ObjectId, f32, f32)>,
        origin: Pos2,
        engaged: bool,
    },
    Pinch {
        dist: f32,
        mid: Pos2,
    },
    Axis {
        gizmo: Gizmo,
        origin: Pos2,
        pivot: Pos2,
        axis_tip: Pos2,
        starts: Vec<(ObjectId, glam::Vec3)>,
        engaged: bool,
    },
    Turn {
        gizmo: Gizmo,
        pivot_screen: Pos2,
        pivot_world: glam::Vec3,
        origin: Pos2,
        starts: Vec<(ObjectId, glam::Vec3, glam::Vec3)>,
        engaged: bool,
    },
    Cube {
        origin: Pos2,
        engaged: bool,
    },
    Scale {
        id: ObjectId,
        index: usize,
        anchor: glam::Vec3,
        start_size: glam::Vec3,
        start_pos: glam::Vec3,
        origin: Pos2,
        plane_y: f32,
        engaged: bool,
    },
}

pub struct PrintCaddyApp {
    doc: Document,
    camera: Camera,
    painter: ViewportPainter,
    meshes: HashMap<(u64, u64), std::sync::Arc<UploadedMesh>>,
    incoming: Incoming,
    history: History,
    snap: bool,
    add_select: bool,
    sketching: bool,
    draw_path: bool,
    profile: Vec<[f32; 2]>,
    sketch_path: Vec<[f32; 2]>,
    sketch_height: f32,
    sketch_angle: f32,
    fillet_radius: f32,
    editing_sketch: Option<ObjectId>,
    pending_point: Option<[f32; 2]>,
    /// Face centres of the view cube from the last paint, for the next click.
    cube_hits: Vec<(overlay::CubeTarget, Pos2)>,
    show_shapes: bool,
    show_colour: bool,
    inches: bool,
    simple: bool,
    lang: String,
    view_keys: [egui::Key; 6],
    rebind: Option<usize>,
    show_shortcuts: bool,
    icons: crate::icons::IconSet,
    show_rulers: bool,
    show_grid: bool,
    snap_step: f32,
    keep_proportions: bool,
    /// Texture, properties, position, rotation. Open matches the live panel.
    section_open: [bool; 4],
    saved_sizes: Vec<(Shape, f32, f32, f32)>,
    notice: String,
    theme: ThemeId,
    mobile: bool,
    show_settings: bool,
    show_projects: bool,
    show_home: bool,
    home_query: String,
    home_by_name: bool,
    home_list: bool,
    home_welcome: bool,
    home_guide: bool,
    folders: Vec<String>,
    open_folder: Option<String>,
    folder_draft: String,
    naming_folder: bool,
    show_tinkercad: bool,
    show_trace: bool,
    awaiting_tinkercad: bool,
    awaiting_trace: bool,
    trace_auto: bool,
    trace_threshold: u8,
    trace_invert: bool,
    trace_detail: u8,
    trace_specks: u32,
    trace_width: f32,
    install_banner: bool,
    current_saved: Option<u64>,
    show_updates: bool,
    project_name: String,
    projects: Vec<SavedProject>,
    update_text: String,
    update_newer: bool,
    update_slot: Rc<RefCell<Option<String>>>,
    drive_text: String,
    drive_note: drive::DriveNote,
    drive_file: drive::DriveFile,
    project_in: files::TextIncoming,
    show_import: bool,
    show_export: bool,
    material_id: String,
    loaded: Vec<LoadedFilament>,
    /// The next file dialog fills Currently Loaded instead of the model.
    settings_import: bool,
    show_slicer: bool,
    slice_preview: bool,
    slice_settings: SliceSettings,
    slice_result: Option<SliceResult>,
    slice_layer: usize,
    slice_note: String,
    slice_tab: usize,
    layer_view: bool,
    layer_z: f32,
    gesture: Gesture,
    touches: HashMap<u64, Pos2>,
    /// The frame a touch ends, the browser also synthesises a mouse click. Skip that click.
    swallow_mouse: bool,
    clipboard: Vec<Object>,
    show_history: bool,
    show_objects: bool,
    show_align: bool,
    show_hide_menu: bool,
    gravity: bool,
    lay_flat: bool,
    show_mirror: bool,
    show_pattern: bool,
    show_chamfer: bool,
    show_hollow: bool,
    show_split: bool,
    pattern_count: u32,
    pattern_spacing: glam::Vec3,
    chamfer_mm: f32,
    hollow_mm: f32,
    rotation_pivot: Option<glam::Vec3>,
    pivot_pick: bool,
    split_pick: bool,
    delete_face: bool,
    push_face: bool,
    show_holes: bool,
    show_offset: bool,
    show_simplify: bool,
    show_cookie: bool,
    show_face: bool,
    mirror_copy: bool,
    pattern_circle: bool,
    pattern_angle: f32,
    split_at: f32,
    hole_size: f32,
    hole_spacing: f32,
    hole_margin: f32,
    offset_mm: f32,
    face_mm: f32,
    simplify_ratio: f32,
    cookie_wall: f32,
    cookie_height: f32,
    cookie_rim: f32,
    cookie_rim_height: f32,
    cookie_edge: f32,
    cookie_mirror: bool,
}

impl PrintCaddyApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (theme_label, mobile) = library::load_settings();
        let theme = ThemeId::from_label(&theme_label).unwrap_or(ThemeId::Light);
        theme::apply(&cc.egui_ctx, theme, mobile);
        Self {
            doc: Document::new(),
            camera: Camera::default(),
            painter: ViewportPainter::new(),
            meshes: HashMap::new(),
            incoming: files::incoming_slot(),
            history: History::default(),
            snap: true,
            add_select: false,
            sketching: false,
            draw_path: false,
            profile: Vec::new(),
            sketch_path: Vec::new(),
            sketch_height: 10.0,
            sketch_angle: 360.0,
            fillet_radius: 2.0,
            editing_sketch: None,
            pending_point: None,
            cube_hits: Vec::new(),
            show_shapes: false,
            show_colour: false,
            inches: false,
            simple: false,
            lang: "en".into(),
            view_keys: [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
            ],
            rebind: None,
            show_shortcuts: false,
            icons: crate::icons::IconSet::load(&cc.egui_ctx),
            show_rulers: true,
            show_grid: true,
            snap_step: DEFAULT_SNAP_MM,
            keep_proportions: false,
            section_open: [true, true, true, true],
            saved_sizes: Vec::new(),
            notice:
                "Drag empty space to orbit. Right-drag or two fingers pan. Wheel or pinch zooms."
                    .into(),
            theme,
            mobile,
            show_settings: false,
            show_projects: false,
            show_home: false,
            home_query: String::new(),
            home_by_name: false,
            home_list: false,
            home_welcome: false,
            home_guide: true,
            folders: library::load_folders(),
            open_folder: None,
            folder_draft: String::new(),
            naming_folder: false,
            show_tinkercad: false,
            show_trace: false,
            awaiting_tinkercad: false,
            awaiting_trace: false,
            trace_auto: true,
            trace_threshold: 128,
            trace_invert: false,
            trace_detail: 3,
            trace_specks: 8,
            trace_width: 80.0,
            install_banner: !library::install_dismissed()
                && !library::install_snoozed(library::install_snooze_stamp(), library::now_ms()),
            current_saved: None,
            show_updates: false,
            project_name: "Untitled".into(),
            projects: library::load(),
            update_text: "Check whether a newer build is published.".into(),
            update_newer: false,
            update_slot: Rc::new(RefCell::new(None)),
            drive_text: "Sign in with the same Google account flow as the TypeScript app.".into(),
            drive_note: Rc::new(RefCell::new(None)),
            drive_file: Rc::new(RefCell::new(None)),
            project_in: files::text_slot(),
            show_import: false,
            show_export: false,
            material_id: DEFAULT_BAMBU_MATERIAL.into(),
            loaded: library::load_filaments(),
            settings_import: false,
            show_slicer: false,
            slice_preview: false,
            slice_settings: standard_settings(),
            slice_result: None,
            slice_layer: 0,
            slice_note: String::new(),
            slice_tab: 0,
            layer_view: false,
            layer_z: 20.0,
            gesture: Gesture::None,
            touches: HashMap::new(),
            swallow_mouse: false,
            clipboard: Vec::new(),
            show_history: false,
            show_objects: false,
            show_align: false,
            show_hide_menu: false,
            gravity: false,
            lay_flat: false,
            show_mirror: false,
            show_pattern: false,
            show_chamfer: false,
            show_hollow: false,
            show_split: false,
            pattern_count: 4,
            pattern_spacing: glam::Vec3::new(25.0, 0.0, 0.0),
            chamfer_mm: 2.0,
            hollow_mm: 2.0,
            rotation_pivot: None,
            pivot_pick: false,
            split_pick: false,
            delete_face: false,
            push_face: false,
            show_holes: false,
            show_offset: false,
            show_simplify: false,
            show_cookie: false,
            show_face: false,
            mirror_copy: false,
            pattern_circle: false,
            pattern_angle: 360.0,
            split_at: 50.0,
            hole_size: 6.0,
            hole_spacing: 9.0,
            hole_margin: 4.0,
            offset_mm: 1.0,
            face_mm: 5.0,
            simplify_ratio: 0.5,
            cookie_wall: 1.2,
            cookie_height: 15.0,
            cookie_rim: 4.0,
            cookie_rim_height: 2.0,
            cookie_edge: 0.4,
            cookie_mirror: true,
        }
    }

    fn aspect_of(rect: Rect) -> f32 {
        rect.width().max(1.0) / rect.height().max(1.0)
    }

    fn ray_at(&self, rect: Rect, pos: Pos2) -> printcaddy_core::Ray {
        let aspect = Self::aspect_of(rect);
        scene::screen_ray(rect, pos, self.camera.view_proj(aspect))
    }

    fn begin_sketch(&mut self) {
        self.sketching = true;
        self.draw_path = false;
        self.profile.clear();
        self.sketch_path.clear();
        self.editing_sketch = None;
        self.pending_point = None;
        self.notice = "Click the plate to draw the profile.".into();
    }

    fn edit_selected_sketch(&mut self) {
        let Some(id) = self.doc.selection() else {
            self.notice = "Select a sketch to edit.".into();
            return;
        };
        let Some(def) = self.doc.sketch(id).cloned() else {
            self.notice = "The selection is not a sketch.".into();
            return;
        };
        self.profile = def.profile;
        self.sketch_path = def.path;
        self.sketch_height = def.height;
        self.sketch_angle = def.angle_deg;
        self.editing_sketch = Some(id);
        self.sketching = true;
        self.draw_path = false;
        self.pending_point = None;
        self.notice = "Editing the sketch. Cancel leaves it unchanged.".into();
    }

    fn cancel_sketch(&mut self) {
        self.sketching = false;
        self.draw_path = false;
        self.profile.clear();
        self.sketch_path.clear();
        self.editing_sketch = None;
        self.pending_point = None;
        self.notice = "Sketch cancelled.".into();
    }

    fn finish_sketch(&mut self, op: SketchOp) {
        let def = if let Some(id) = self.editing_sketch {
            let Some(mut stored) = self.doc.sketch(id).cloned() else {
                self.notice = "That sketch is no longer in the document.".into();
                return;
            };
            stored.profile = self.profile.clone();
            stored.path = self.sketch_path.clone();
            stored.op = op;
            stored.height = self.sketch_height;
            stored.angle_deg = self.sketch_angle;
            stored
        } else {
            SketchDef::on_plate(
                op,
                self.profile.clone(),
                self.sketch_path.clone(),
                self.sketch_height,
                self.sketch_angle,
            )
        };
        self.history.end();
        self.history.begin(&self.doc);
        let result = if let Some(id) = self.editing_sketch {
            self.doc.replace_sketch(id, def).map(|()| id)
        } else {
            self.doc.add_sketch(def)
        };
        match result {
            Ok(_) => {
                self.history.end();
                let name = match op {
                    SketchOp::Extrude => "Extruded",
                    SketchOp::Revolve => "Revolved",
                    SketchOp::Sweep => "Swept",
                };
                self.notice = format!("{name} the sketch.");
                self.sketching = false;
                self.pending_point = None;
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err.to_string();
            }
        }
    }

    fn sketch_uv(&self, rect: Rect, pos: Pos2) -> Option<[f32; 2]> {
        let ray = self.ray_at(rect, pos);
        let step = if self.snap { self.snap_step } else { 0.0 };
        if let Some(id) = self.editing_sketch {
            let object = self.doc.object(id)?;
            let def = self.doc.sketch(id)?;
            let origin = object.position + glam::Vec3::from(def.origin);
            let axis_u = glam::Vec3::from(def.axis_u);
            let axis_v = glam::Vec3::from(def.axis_v);
            let hit = ray_onto_plane(ray, origin, axis_u.cross(axis_v))?;
            let delta = hit - origin;
            return Some([
                snap_mm(delta.dot(axis_u), step),
                snap_mm(delta.dot(axis_v), step),
            ]);
        }
        let hit = ray_plane_y(ray, 0.0)?;
        Some([snap_mm(hit.x, step), snap_mm(-hit.z, step)])
    }

    fn uv_world(&self, uv: [f32; 2]) -> glam::Vec3 {
        if let Some(id) = self.editing_sketch {
            if let (Some(object), Some(def)) = (self.doc.object(id), self.doc.sketch(id)) {
                return object.position
                    + glam::Vec3::from(def.origin)
                    + glam::Vec3::from(def.axis_u) * uv[0]
                    + glam::Vec3::from(def.axis_v) * uv[1];
            }
        }
        glam::Vec3::new(uv[0], 0.0, -uv[1])
    }

    fn paint_sketch(&self, painter: &egui::Painter, aspect: f32, rect: Rect) {
        if !self.sketching {
            return;
        }
        self.paint_chain(
            painter,
            aspect,
            rect,
            &self.profile,
            Color32::from_rgb(255, 196, 64),
            true,
        );
        self.paint_chain(
            painter,
            aspect,
            rect,
            &self.sketch_path,
            Color32::from_rgb(80, 200, 255),
            false,
        );
    }

    fn paint_chain(
        &self,
        painter: &egui::Painter,
        aspect: f32,
        rect: Rect,
        points: &[[f32; 2]],
        color: Color32,
        close: bool,
    ) {
        let screen: Vec<Pos2> = points
            .iter()
            .filter_map(|uv| overlay::project(&self.camera, aspect, rect, self.uv_world(*uv)))
            .collect();
        let stroke = egui::Stroke::new(2.0_f32, color);
        for pair in screen.windows(2) {
            painter.line_segment([pair[0], pair[1]], stroke);
        }
        if close && screen.len() >= 3 {
            painter.line_segment([screen[screen.len() - 1], screen[0]], stroke);
        }
        for point in screen {
            painter.circle_filled(point, 4.0, color);
        }
    }

    fn status_text(&self) -> String {
        match self.doc.selection().and_then(|id| self.doc.object(id)) {
            Some(object) => {
                let (w, d, h) = object.size();
                format!(
                    "objects={} n={} selected={} x={:.2} y={:.2} z={:.2} rx={:.1} ry={:.1} rz={:.1} w={:.2} d={:.2} h={:.2} hole={} color={}",
                    self.doc.objects().len(),
                    self.doc.selected_ids().len(),
                    object.name,
                    object.position.x,
                    object.position.y,
                    object.position.z,
                    object.rotation.x,
                    object.rotation.y,
                    object.rotation.z,
                    w,
                    d,
                    h,
                    if object.hole { "yes" } else { "no" },
                    object.color.hex_string()
                )
            }
            None => format!("objects={} selected=none", self.doc.objects().len()),
        }
    }

    fn take_import(&mut self) {
        let Some((name, bytes)) = self.incoming.borrow_mut().take() else {
            return;
        };
        if self.settings_import {
            self.settings_import = false;
            match extract_loaded_filaments(&bytes, &name) {
                Ok(list) if list.is_empty() => {
                    self.notice = "No filaments found in that file. Use a Bambu Studio project (.3mf), a .bbscfg / .bbsflmt bundle, or a filament preset .json.".into();
                }
                Ok(list) => {
                    let count = list.len();
                    self.loaded = list;
                    library::store_filaments(&self.loaded);
                    self.notice = format!(
                        "{count} filament{} loaded.",
                        if count == 1 { "" } else { "s" }
                    );
                }
                Err(err) => self.notice = err.to_string(),
            }
            return;
        }
        if self.awaiting_trace {
            self.awaiting_trace = false;
            self.import_traced(&name, &bytes);
            return;
        }
        if name.to_ascii_lowercase().ends_with(".json") {
            self.import_capture_file(&bytes);
            return;
        }
        self.awaiting_tinkercad = false;
        if name.to_lowercase().ends_with(".zip") {
            let (found, folders) = library::unpack_design_backup(&bytes);
            let mut added = 0;
            for project in found {
                if self.projects.iter().any(|saved| saved.name == project.name && saved.folder == project.folder) {
                    continue;
                }
                let id = self.projects.iter().map(|saved| saved.id).max().unwrap_or(0) + 1;
                self.projects.push(crate::library::SavedProject {
                    id,
                    name: project.name,
                    body: project.body,
                    folder: project.folder,
                });
                added += 1;
            }
            for folder in folders {
                if !self.folders.iter().any(|name| name == &folder) {
                    self.folders.push(folder);
                }
            }
            library::store(&self.projects);
            library::store_folders(&self.folders);
            self.notice = format!("Restored {added} design(s).");
            return;
        }
        self.history.end();
        self.history.begin(&self.doc);
        let before = self.doc.objects().len();
        let result = self.import_bytes(&name, &bytes);
        match result {
            Ok(()) => {
                self.history.end();
                let added = self.doc.objects().len().saturating_sub(before);
                self.notice = format!("Imported {name} ({added})");
                if self.show_home {
                    self.show_home = false;
                }
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err;
            }
        }
    }

    fn import_capture_file(&mut self, bytes: &[u8]) {
        self.history.end();
        self.history.begin(&self.doc);
        match import_capture(&mut self.doc, bytes) {
            Ok(count) => {
                self.history.end();
                self.show_tinkercad = false;
                self.show_home = false;
                self.notice = format!("Imported {count} shape(s) from Tinkercad, in #8A98A6.");
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err;
            }
        }
    }

    fn import_traced(&mut self, name: &str, bytes: &[u8]) {
        let image = match image::load_from_memory(bytes) {
            Ok(image) => image.to_luma8(),
            Err(_) => {
                self.notice = format!("Could not read {name}. Use a PNG or JPG.");
                return;
            }
        };
        let (width, height, gray) = fit_trace(image.width() as usize, image.height() as usize, image.as_raw());
        let mut options = TraceOptions {
            threshold: self.trace_threshold,
            invert: self.trace_invert,
            detail: self.trace_detail,
            specks: self.trace_specks,
            width_mm: self.trace_width,
        };
        if self.trace_auto {
            options.threshold = otsu(&gray);
            self.trace_threshold = options.threshold;
        }
        let svg = trace_outline(width, height, &gray, options);
        if !svg.contains("<path") {
            self.notice = "Nothing dark enough to trace. Lower the threshold or turn Invert on.".into();
            return;
        }
        self.history.end();
        self.history.begin(&self.doc);
        match import_svg(&mut self.doc, svg.as_bytes()) {
            Ok(()) => {
                self.history.end();
                self.show_trace = false;
                self.show_home = false;
                self.notice = format!("Traced {name} into an outline, {width_mm:.0} mm wide.", width_mm = self.trace_width);
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err.to_string();
            }
        }
    }

    fn import_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".3mf") {
            let bambu = bytes
                .windows(b"project_settings.config".len())
                .any(|window| window == b"project_settings.config");
            if bambu {
                import_bambu_3mf(&mut self.doc, bytes).map_err(|err| err.to_string())
            } else {
                import_3mf(&mut self.doc, bytes).map_err(|err| err.to_string())
            }
        } else if lower.ends_with(".obj") {
            document_from_obj(&mut self.doc, bytes).map_err(|err| err.to_string())
        } else if lower.ends_with(".svg") {
            import_svg(&mut self.doc, bytes).map_err(|err| err.to_string())
        } else if lower.ends_with(".dxf") {
            import_dxf(&mut self.doc, bytes).map_err(|err| err.to_string())
        } else if lower.ends_with(".step") || lower.ends_with(".stp") {
            document_from_step(&mut self.doc, bytes).map_err(|err| err.to_string())
        } else {
            import_stl(&mut self.doc, name, bytes)
                .map(|_| ())
                .map_err(|_| format!("Could not read {name} as STL"))
        }
    }

    fn combine(&mut self, op: BooleanOp) {
        self.history.end();
        self.history.begin(&self.doc);
        match self.doc.boolean_selected(op) {
            Ok(()) => {
                self.history.end();
                self.notice = match op {
                    BooleanOp::Union => "Joined the selection.".into(),
                    BooleanOp::Subtract => "Cut the other bodies out of the primary.".into(),
                    BooleanOp::Intersect => "Kept only the shared volume.".into(),
                };
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err.to_string();
            }
        }
    }

    fn make_group(&mut self) {
        self.history.end();
        self.history.begin(&self.doc);
        match self.doc.group_selected() {
            Ok(_) => {
                self.history.end();
                self.notice = "Grouped. A hole in the group cuts the solids until ungroup.".into();
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err.to_string();
            }
        }
    }

    fn make_ungroup(&mut self) {
        self.history.end();
        self.history.begin(&self.doc);
        match self.doc.ungroup_selected() {
            Ok(()) => {
                self.history.end();
                self.notice = "Ungrouped. The bodies are separate again.".into();
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err.to_string();
            }
        }
    }

    fn toggle_hole(&mut self) {
        let ids = self.doc.selected_ids().to_vec();
        if ids.is_empty() {
            self.notice = "Select a body to mark as a hole.".into();
            return;
        }
        let make_hole = ids
            .iter()
            .any(|id| self.doc.object(*id).is_some_and(|object| !object.hole));
        self.history.end();
        self.history.begin(&self.doc);
        for id in ids {
            self.doc.set_hole(id, make_hole);
        }
        self.history.end();
        self.notice = if make_hole {
            "Marked as a hole. Group it with a solid to cut.".into()
        } else {
            "Marked as a solid.".into()
        };
    }

    fn apply_fillet(&mut self) {
        let Some(id) = self.doc.selection() else {
            self.notice = "Select a box to fillet.".into();
            return;
        };
        self.history.end();
        self.history.begin(&self.doc);
        match self.doc.fillet(id, self.fillet_radius) {
            Ok(()) => {
                self.history.end();
                self.notice = format!("Filleted the box at {:.2} mm.", self.fillet_radius);
            }
            Err(err) => {
                self.history.cancel();
                self.notice = err.to_string();
            }
        }
    }

    fn export(&mut self) {
        let selected = self.doc.selection().is_some();
        let bytes = document_to_stl(&self.doc, selected);
        files::download_stl(&bytes);
        let which = if selected {
            "the selection"
        } else {
            "the plate"
        };
        self.notice = format!("Exported {which} as STL");
    }

    fn pointer_move(&mut self, rect: Rect, pos: Pos2, shift: bool) {
        match self.gesture {
            Gesture::Move {
                id,
                plane_y,
                grab_x,
                grab_z,
                start_x,
                start_z,
                origin,
                engaged,
                ..
            } => {
                let now = pos.distance(origin) > DRAG_SLOP || engaged;
                if !now {
                    return;
                }
                if !engaged {
                    self.history.end();
                    self.history.begin(&self.doc);
                }
                if let Gesture::Move { engaged, .. } = &mut self.gesture {
                    *engaged = true;
                }
                let ray = self.ray_at(rect, pos);
                if let Some(hit) = ray_plane_y(ray, plane_y) {
                    let step = if self.snap { self.snap_step } else { 0.0 };
                    let x = snap_mm(hit.x - grab_x, step);
                    let z = snap_mm(hit.z - grab_z, step);
                    let dx = x - start_x;
                    let dz = z - start_z;
                    if let Gesture::Move { group, .. } = &self.gesture {
                        let group = group.clone();
                        for (member, sx, sz) in group {
                            self.doc.move_object_to(member, sx + dx, sz + dz);
                        }
                    }
                    let _ = id;
                }
            }
            Gesture::Axis {
                gizmo,
                origin,
                pivot,
                axis_tip,
                engaged,
                ..
            } => {
                let now = pos.distance(origin) > DRAG_SLOP || engaged;
                if !now {
                    return;
                }
                if !engaged {
                    self.history.end();
                    self.history.begin(&self.doc);
                }
                if let Gesture::Axis { engaged, .. } = &mut self.gesture {
                    *engaged = true;
                }
                let travel = overlay::axis_travel(origin, pos, pivot, axis_tip);
                let step = if self.snap { self.snap_step } else { 0.0 };
                let delta = overlay::snapped_axis_delta(travel, step);
                let axis = gizmo.axis() * delta;
                if let Gesture::Axis { starts, .. } = &self.gesture {
                    let starts = starts.clone();
                    for (id, start) in starts {
                        if let Some(object) = self.doc.object_mut(id) {
                            object.position = start + axis;
                        }
                    }
                }
            }
            Gesture::Turn {
                gizmo,
                pivot_screen,
                pivot_world,
                origin,
                engaged,
                ..
            } => {
                let now = pos.distance(origin) > DRAG_SLOP || engaged;
                if !now {
                    return;
                }
                if !engaged {
                    self.history.end();
                    self.history.begin(&self.doc);
                }
                if let Gesture::Turn { engaged, .. } = &mut self.gesture {
                    *engaged = true;
                }
                let facing = (self.camera.eye() - pivot_world).dot(gizmo.axis());
                let raw = overlay::screen_arc_degrees(pivot_screen, origin, pos, facing);
                let degrees = overlay::snap_degrees(raw, if shift { 15.0 } else { 1.0 });
                self.apply_turn(gizmo.axis(), pivot_world, degrees);
                self.notice = format!("{degrees:.0}°");
            }
            Gesture::Cube { origin, engaged } => {
                if pos.distance(origin) > DRAG_SLOP || engaged {
                    self.camera.orbit(pos.x - origin.x, pos.y - origin.y);
                    if let Gesture::Cube {
                        origin, engaged, ..
                    } = &mut self.gesture
                    {
                        *origin = pos;
                        *engaged = true;
                    }
                }
            }
            Gesture::Scale {
                id,
                index,
                anchor,
                start_size,
                start_pos,
                origin,
                plane_y,
                engaged,
            } => {
                let now = pos.distance(origin) > DRAG_SLOP || engaged;
                if !now {
                    return;
                }
                if !engaged {
                    self.history.end();
                    self.history.begin(&self.doc);
                }
                if let Gesture::Scale { engaged, .. } = &mut self.gesture {
                    *engaged = true;
                }
                let ray = self.ray_at(rect, pos);
                let Some(hit) = ray_plane_y(ray, plane_y) else {
                    return;
                };
                let sign_x = if index & 1 == 0 { -1.0 } else { 1.0 };
                let sign_z = if index & 4 == 0 { -1.0 } else { 1.0 };
                let mut width = (hit.x - anchor.x).abs().max(0.4);
                let mut depth = (hit.z - anchor.z).abs().max(0.4);
                let mut height = (start_size.y + (origin.y - pos.y) * 0.25).max(0.4);
                if self.snap {
                    width = snap_mm(width, self.snap_step).max(0.4);
                    depth = snap_mm(depth, self.snap_step).max(0.4);
                    height = snap_mm(height, self.snap_step).max(0.4);
                }
                let nx = anchor.x + sign_x * width * 0.5;
                let nz = anchor.z + sign_z * depth * 0.5;
                let ny = if index & 2 == 0 {
                    (anchor.y - height).max(0.0)
                } else {
                    start_pos.y
                };
                self.doc.set_size(id, width, depth, height);
                self.doc.set_position(id, glam::Vec3::new(nx, ny, nz));
            }
            Gesture::Orbit {
                last,
                origin,
                engaged,
            } => {
                let now = pos.distance(origin) > DRAG_SLOP || engaged;
                if !now {
                    return;
                }
                self.camera.orbit(pos.x - last.x, pos.y - last.y);
                if let Gesture::Orbit { last, engaged, .. } = &mut self.gesture {
                    *last = pos;
                    *engaged = true;
                }
            }
            _ => {}
        }
    }

    fn begin_primary(&mut self, rect: Rect, pos: Pos2, add: bool) {
        if self.sketching && !overlay::view_cube_rect(rect).contains(pos) {
            self.pending_point = self.sketch_uv(rect, pos);
            self.gesture = Gesture::Orbit {
                last: pos,
                origin: pos,
                engaged: false,
            };
            return;
        }
        if overlay::view_cube_rect(rect).contains(pos) {
            self.gesture = Gesture::Cube {
                origin: pos,
                engaged: false,
            };
            return;
        }
        let aspect = Self::aspect_of(rect);
        if let Some((min, max)) = self.doc.selection_bounds() {
            let reach = if self.mobile { 30.0 } else { 18.0 };
            if let Some(index) =
                overlay::hit_corner(&self.camera, aspect, rect, min, max, pos, reach)
            {
                self.start_scale(pos, index, min, max);
                return;
            }
            if let Some(gizmo) =
                overlay::hit_gizmo(&self.camera, aspect, rect, min, max, pos, reach)
            {
                self.start_gizmo(rect, pos, gizmo, min, max);
                return;
            }
        }
        let ray = self.ray_at(rect, pos);
        if let Some(id) = self.doc.hit_test(ray) {
            if add {
                self.doc.toggle_select(id);
            } else if !self.doc.is_selected(id) {
                self.doc.select(Some(id));
            }
            let object = self.doc.object(id).unwrap();
            let plane_y = object.position.y;
            let (grab_x, grab_z) = if let Some(hit) = ray_plane_y(ray, plane_y) {
                (hit.x - object.position.x, hit.z - object.position.z)
            } else {
                (0.0, 0.0)
            };
            if !self.doc.is_selected(id) {
                self.gesture = Gesture::None;
                return;
            }
            let group = self
                .doc
                .motion_ids()
                .iter()
                .filter_map(|member| {
                    self.doc
                        .object(*member)
                        .map(|body| (*member, body.position.x, body.position.z))
                })
                .collect();
            self.gesture = Gesture::Move {
                id,
                plane_y,
                grab_x,
                grab_z,
                start_x: object.position.x,
                start_z: object.position.z,
                group,
                origin: pos,
                engaged: false,
            };
        } else {
            self.gesture = Gesture::Orbit {
                last: pos,
                origin: pos,
                engaged: false,
            };
        }
    }

    fn end_primary(&mut self) {
        if self.sketching {
            if let Gesture::Orbit { engaged: false, .. } = self.gesture {
                if let Some(uv) = self.pending_point.take() {
                    if self.draw_path {
                        self.sketch_path.push(uv);
                    } else {
                        self.profile.push(uv);
                    }
                    self.notice = format!(
                        "Profile {} path {} at {:.0}, {:.0}",
                        self.profile.len(),
                        self.sketch_path.len(),
                        uv[0],
                        uv[1]
                    );
                }
            } else {
                self.pending_point = None;
            }
            self.gesture = Gesture::None;
            self.history.end();
            return;
        }
        let cube_click = matches!(self.gesture, Gesture::Cube { engaged: false, .. });
        let cube_at = match self.gesture {
            Gesture::Cube { origin, .. } => Some(origin),
            _ => None,
        };
        match self.gesture {
            Gesture::Move { engaged: true, .. } | Gesture::Axis { engaged: true, .. } => {
                let ids = self.doc.motion_ids();
                for id in ids {
                    self.doc.apply_plate_lock(id);
                }
            }
            Gesture::Move {
                engaged: false, id, ..
            } => {
                if !self.add_select {
                    self.doc.select(Some(id));
                }
            }
            Gesture::Orbit { engaged: false, .. } => self.doc.select(None),
            Gesture::Turn { engaged: true, .. } => {
                self.doc.bake_rotations();
                self.notice = "Rotation baked to 0, 0, 0".into();
            }
            Gesture::Scale { engaged: true, id, .. } => {
                self.doc.apply_plate_lock(id);
            }
            Gesture::Cube { .. } => {}
            _ => {}
        }
        if cube_click {
            if let Some(origin) = cube_at {
                if let Some(target) = overlay::hit_cube(&self.cube_hits, origin) {
                    let (yaw, pitch) = target.yaw_pitch();
                    self.camera.set_facing(yaw, pitch);
                    self.notice = "View cube".into();
                }
            }
        }
        self.gesture = Gesture::None;
        self.history.end();
    }

    fn rewind_gesture(&mut self) {
        let places: Vec<(ObjectId, glam::Vec3, Option<glam::Vec3>)> = match &self.gesture {
            Gesture::Move {
                id,
                start_x,
                start_z,
                engaged: true,
                ..
            } => vec![(*id, glam::Vec3::new(*start_x, 0.0, *start_z), None)],
            Gesture::Axis {
                starts,
                engaged: true,
                ..
            } => starts.iter().map(|(id, pos)| (*id, *pos, None)).collect(),
            Gesture::Turn {
                starts,
                engaged: true,
                ..
            } => starts
                .iter()
                .map(|(id, pos, rot)| (*id, *pos, Some(*rot)))
                .collect(),
            Gesture::Scale {
                id,
                start_size,
                start_pos,
                engaged: true,
                ..
            } => {
                self.doc.set_size(*id, start_size.x, start_size.z, start_size.y);
                self.doc.set_position(*id, *start_pos);
                self.history.cancel();
                return;
            }
            _ => return,
        };
        for (id, position, rotation) in places {
            if let Some(object) = self.doc.object_mut(id) {
                if rotation.is_some() {
                    object.position = position;
                    object.rotation = rotation.unwrap();
                } else if matches!(self.gesture, Gesture::Move { .. }) {
                    object.position.x = position.x;
                    object.position.z = position.z;
                } else {
                    object.position = position;
                }
            }
        }
        self.history.cancel();
    }

    fn start_scale(&mut self, pos: Pos2, index: usize, min: glam::Vec3, max: glam::Vec3) {
        let Some(id) = self.doc.selection() else {
            return;
        };
        let Some(object) = self.doc.object(id) else {
            return;
        };
        let (width, depth, height) = object.size();
        let corner = overlay::corner_world(min, max, index);
        let anchor = overlay::corner_world(min, max, index ^ 7);
        self.gesture = Gesture::Scale {
            id,
            index,
            anchor,
            start_size: glam::Vec3::new(width, height, depth),
            start_pos: object.position,
            origin: pos,
            plane_y: corner.y,
            engaged: false,
        };
    }

    fn start_gizmo(
        &mut self,
        rect: Rect,
        pos: Pos2,
        gizmo: Gizmo,
        min: glam::Vec3,
        max: glam::Vec3,
    ) {
        let aspect = Self::aspect_of(rect);
        let center = (min + max) * 0.5;
        let pivot = overlay::project(&self.camera, aspect, rect, center).unwrap_or(pos);
        let axis_tip = overlay::project(&self.camera, aspect, rect, center + gizmo.axis())
            .unwrap_or(pivot + egui::vec2(20.0, 0.0));
        if gizmo.is_rotation() {
            let starts = self
                .doc
                .selected_ids()
                .iter()
                .filter_map(|id| {
                    let object = self.doc.object(*id)?;
                    Some((*id, object.position, object.rotation))
                })
                .collect();
            self.gesture = Gesture::Turn {
                gizmo,
                pivot_screen: overlay::project(&self.camera, aspect, rect, center).unwrap_or(pos),
                pivot_world: self.rotation_pivot.unwrap_or(center),
                origin: pos,
                starts,
                engaged: false,
            };
        } else {
            let starts = self
                .doc
                .motion_ids()
                .iter()
                .filter_map(|id| self.doc.object(*id).map(|object| (*id, object.position)))
                .collect();
            self.gesture = Gesture::Axis {
                gizmo,
                origin: pos,
                pivot,
                axis_tip,
                starts,
                engaged: false,
            };
        }
    }

    fn apply_turn(&mut self, axis: glam::Vec3, pivot: glam::Vec3, degrees: f32) {
        let Gesture::Turn { starts, .. } = &self.gesture else {
            return;
        };
        let starts = starts.clone();
        let turn = glam::Quat::from_axis_angle(axis, degrees.to_radians());
        for (id, start_pos, start_rot) in starts {
            let Some(object) = self.doc.object(id) else {
                continue;
            };
            let (_, _, height) = object.size();
            let start_center = start_pos + glam::Vec3::new(0.0, height * 0.5, 0.0);
            let new_center = pivot + turn * (start_center - pivot);
            let start_q = glam::Quat::from_euler(
                glam::EulerRot::XYZ,
                start_rot.x.to_radians(),
                start_rot.y.to_radians(),
                start_rot.z.to_radians(),
            );
            let (rx, ry, rz) = (turn * start_q).to_euler(glam::EulerRot::XYZ);
            if let Some(object) = self.doc.object_mut(id) {
                object.position = new_center - glam::Vec3::new(0.0, height * 0.5, 0.0);
                object.rotation =
                    glam::Vec3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees());
            }
        }
    }

    fn handle_touch(&mut self, ctx: &egui::Context, rect: Rect) -> bool {
        let events = ctx.input(|input| input.events.clone());
        let mut saw = false;
        for event in events {
            let egui::Event::Touch { id, phase, pos, .. } = event else {
                continue;
            };
            if !rect.contains(pos)
                && !matches!(phase, egui::TouchPhase::End | egui::TouchPhase::Cancel)
                && self.touches.is_empty()
            {
                continue;
            }
            saw = true;
            let key = touch_key(id);
            match phase {
                egui::TouchPhase::Start => {
                    self.touches.insert(key, pos);
                    self.on_touch_count_changed(rect);
                }
                egui::TouchPhase::Move => {
                    self.touches.insert(key, pos);
                    self.on_touch_moved(rect, pos);
                }
                egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                    self.touches.remove(&key);
                    self.on_touch_count_changed(rect);
                }
            }
        }
        saw || !self.touches.is_empty()
    }

    fn on_touch_count_changed(&mut self, rect: Rect) {
        match self.touches.len() {
            0 => self.end_primary(),
            1 => {
                self.rewind_gesture();
                let pos = *self.touches.values().next().unwrap();
                if self.touches.len() == 1 && matches!(self.gesture, Gesture::Pinch { .. }) {
                    self.gesture = Gesture::Orbit {
                        last: pos,
                        origin: pos,
                        engaged: true,
                    };
                } else if matches!(self.gesture, Gesture::None) {
                    self.begin_primary(rect, pos, self.add_select);
                }
            }
            _ => {
                self.rewind_gesture();
                let pts: Vec<Pos2> = self.touches.values().copied().take(2).collect();
                if pts.len() == 2 {
                    self.gesture = Gesture::Pinch {
                        dist: pts[0].distance(pts[1]).max(1.0),
                        mid: midpoint(pts[0], pts[1]),
                    };
                }
            }
        }
    }

    fn on_touch_moved(&mut self, rect: Rect, _pos: Pos2) {
        if self.touches.len() >= 2 {
            let pts: Vec<Pos2> = self.touches.values().copied().take(2).collect();
            if pts.len() < 2 {
                return;
            }
            let dist = pts[0].distance(pts[1]).max(1.0);
            let mid = midpoint(pts[0], pts[1]);
            if let Gesture::Pinch {
                dist: prev,
                mid: prev_mid,
            } = self.gesture
            {
                self.camera.zoom_factor(prev / dist);
                self.camera.pan(mid.x - prev_mid.x, mid.y - prev_mid.y);
            }
            self.gesture = Gesture::Pinch { dist, mid };
            return;
        }
        if let Some(pos) = self.touches.values().next().copied() {
            self.pointer_move(rect, pos, false);
        }
    }

    fn handle_mouse(&mut self, ctx: &egui::Context, response: &egui::Response, rect: Rect) {
        if self.swallow_mouse {
            self.swallow_mouse = false;
            return;
        }
        let pointer = ctx.input(|input| input.pointer.clone());
        let over = pointer.hover_pos().is_some_and(|pos| rect.contains(pos));
        if over
            && (pointer.button_down(egui::PointerButton::Secondary)
                || pointer.button_down(egui::PointerButton::Middle))
        {
            let delta = pointer.delta();
            if delta != egui::Vec2::ZERO {
                self.camera.pan(delta.x, delta.y);
            }
            self.gesture = Gesture::None;
            return;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(pos) = pointer.press_origin().or(pointer.interact_pos()) {
                let add = ctx.input(|input| input.modifiers.shift) || self.add_select;
                self.begin_primary(rect, pos, add);
            }
        } else if response.dragged_by(egui::PointerButton::Primary) {
            if let Some(pos) = pointer.interact_pos() {
                let shift = ctx.input(|input| input.modifiers.shift);
                self.pointer_move(rect, pos, shift);
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary)
            || (matches!(self.gesture, Gesture::Move { .. } | Gesture::Orbit { .. })
                && pointer.primary_released())
        {
            self.end_primary();
        } else if response.clicked() {
            if let Some(pos) = pointer.interact_pos() {
                if self.lay_flat {
                    self.finish_lay_flat(rect, pos);
                } else if self.pivot_pick || self.split_pick || self.delete_face || self.push_face {
                    self.finish_face_pick(rect, pos);
                } else {
                    let add = ctx.input(|input| input.modifiers.shift) || self.add_select;
                    self.begin_primary(rect, pos, add);
                    self.end_primary();
                }
            }
        }
        let scroll = ctx.input(|input| input.smooth_scroll_delta.y);
        if response.hovered() && scroll.abs() > 0.0 {
            self.camera.zoom_factor((-scroll * 0.0016).exp());
        }
    }

    fn inspector_body(&mut self, ui: &mut egui::Ui) {
        if self.sketching {
            self.sketch_controls(ui);
            ui.separator();
        }
        let Some(id) = self.doc.selection() else {
            if self.show_colour {
                self.colour_picker(ui);
            }
            return;
        };
        let Some(object) = self.doc.object(id).cloned() else {
            return;
        };
        let orange = Color32::from_rgb(247, 161, 70);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("⌃").color(chrome::MUTED));
            let mut name = object.name.clone();
            let edited = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .desired_width(120.0)
                    .font(egui::TextStyle::Heading),
            );
            if edited.changed() {
                if let Some(body) = self.doc.object_mut(id) {
                    body.name = name;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let hidden = object.hidden;
                if header_icon(ui, "Hide", hidden, HeaderIcon::Eye { off: hidden }).clicked() {
                    if let Some(body) = self.doc.object_mut(id) {
                        body.hidden = !hidden;
                    }
                }
                let locked = object.locked;
                if header_icon(ui, "Lock", locked, HeaderIcon::Lock { closed: locked }).clicked() {
                    if let Some(body) = self.doc.object_mut(id) {
                        body.locked = !locked;
                    }
                }
                header_icon(ui, "", false, HeaderIcon::Help);
            });
        });
        ui.add_space(8.0);
        state_card(ui, |ui| {
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - 28.0) / 2.0).max(72.0);
                if mode_tile(ui, object.color, "Solid", "(S)", !object.hole, false, width).clicked() {
                    self.doc.set_hole(id, false);
                }
                ui.add_space(28.0);
                if mode_tile(ui, object.color, "Hole", "(H)", object.hole, true, width).clicked() {
                    self.doc.set_hole(id, true);
                }
            });
            ui.add_space(4.0);
            let mut transparent = object.transparent;
            if ui.checkbox(&mut transparent, "Transparent (T)").changed() {
                if let Some(body) = self.doc.object_mut(id) {
                    body.transparent = transparent;
                    body.revision = body.revision.saturating_add(1);
                }
            }
        });
        let mut open = self.section_open;
        section_card(ui, "Surface texture", &mut open[0], |ui| {
            ui.add_enabled_ui(false, |ui| {
                ui.label(egui::RichText::new("Texture mask    Not a mask").color(chrome::MUTED));
            });
            ui.small("Surface texture is not in this build yet.");
        });
        let (width0, depth0, height0) = object.size();
        let unit = if self.inches { 25.4 } else { 1.0 };
        let unit_name = if self.inches { "in" } else { "mm" };
        let round = if self.inches { 3 } else { 2 };
        let mut position = object.position / unit;
        let mut rotation = object.rotation;
        let mut width = width0 / unit;
        let mut depth = depth0 / unit;
        let mut height = height0 / unit;
        let mut pose = false;
        let mut sized = false;
        let cylinder = matches!(
            object.kind,
            printcaddy_core::ObjectKind::Cylinder { .. }
        );
        section_card(ui, "Properties", &mut open[1], |ui| {
            ui.checkbox(&mut self.keep_proportions, "Keep proportions");
            if cylinder {
                sized |= dim_row(ui, "Diameter", &mut width, unit_name, round, orange);
                sized |= dim_row(ui, "Height", &mut height, unit_name, round, orange);
                depth = width;
            } else {
                sized |= dim_row(ui, "Length", &mut width, unit_name, round, orange);
                sized |= dim_row(ui, "Width", &mut depth, unit_name, round, orange);
                sized |= dim_row(ui, "Height", &mut height, unit_name, round, orange);
            }
            self.shape_fields(ui, id, &object);
            ui.horizontal(|ui| {
                if ui.button("Save as default").clicked() {
                    let shape = object.shape();
                    let size = (width0, depth0, height0);
                    if let Some(shape) = shape {
                        if let Some(slot) = self.saved_sizes.iter_mut().find(|(kind, ..)| *kind == shape) {
                            *slot = (shape, size.0, size.1, size.2);
                        } else {
                            self.saved_sizes.push((shape, size.0, size.1, size.2));
                        }
                        self.notice = format!("Saved the default size for {}.", shape.label());
                    }
                }
                if ui.button("Reset defaults").clicked() {
                    if let Some(shape) = object.shape() {
                        self.saved_sizes.retain(|(kind, ..)| *kind != shape);
                        let (w, d, h) = shape.default_size();
                        self.history.begin(&self.doc);
                        self.doc.set_size(id, w, d, h);
                        self.history.end();
                        self.notice = "Reset to the library size.".into();
                    }
                }
            });
        });
        section_card(ui, "Position", &mut open[2], |ui| {
            pose |= value_row(ui, "X", &mut position.x, unit_name, 2);
            pose |= value_row(ui, "Y", &mut position.y, unit_name, 2);
            pose |= value_row(ui, "Z", &mut position.z, unit_name, 2);
        });
        section_card(ui, "Rotation", &mut open[3], |ui| {
            pose |= value_row(ui, "X", &mut rotation.x, "°", 1);
            pose |= value_row(ui, "Y", &mut rotation.y, "°", 1);
            pose |= value_row(ui, "Z", &mut rotation.z, "°", 1);
        });
        self.section_open = open;
        if (pose || sized) && !self.history.is_open() {
            self.history.begin(&self.doc);
        }
        if self.keep_proportions && sized {
            let (lw, ld, lh) = (width0 / unit, depth0 / unit, height0 / unit);
            if lw > 0.01 && (width - lw).abs() > 1e-4 {
                let scale = width / lw;
                depth = ld * scale;
                height = lh * scale;
            } else if ld > 0.01 && (depth - ld).abs() > 1e-4 {
                let scale = depth / ld;
                width = lw * scale;
                height = lh * scale;
            } else if lh > 0.01 && (height - lh).abs() > 1e-4 {
                let scale = height / lh;
                width = lw * scale;
                depth = ld * scale;
            }
        }
        if pose {
            self.doc.set_position(id, position * unit);
            self.doc.set_rotation(id, rotation);
        }
        if sized
            && ((width - width0 / unit).abs() > 1e-4
                || (depth - depth0 / unit).abs() > 1e-4
                || (height - height0 / unit).abs() > 1e-4)
        {
            self.doc.set_size(id, width * unit, depth * unit, height * unit);
        }
        if self.show_colour {
            state_card(ui, |ui| {
                ui.label(egui::RichText::new("Colour").strong().color(chrome::INK));
                self.colour_picker(ui);
            });
        } else if ui.button("Colour").clicked() {
            self.show_colour = true;
        }
        if !self.simple {
            ui.horizontal(|ui| {
                if ui.button("Fillet box").clicked() {
                    self.apply_fillet();
                }
                if ui.button("Edit sketch").clicked() {
                    self.edit_selected_sketch();
                }
                if ui.button("Export STL").clicked() {
                    self.export();
                }
            });
        }
    }
}

impl eframe::App for PrintCaddyApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_import();
        self.take_project();
        self.take_drive();
        theme::apply(ctx, self.theme, self.mobile);
        self.open_home_shot();
        if self.show_home {
            self.home_dashboard(ctx);
            return;
        }
        let command = ctx.input(|input| input.modifiers.command);
        let undo_key =
            ctx.input(|input| command && input.key_pressed(egui::Key::Z) && !input.modifiers.shift);
        let redo_key = ctx.input(|input| {
            command
                && (input.key_pressed(egui::Key::Y)
                    || (input.modifiers.shift && input.key_pressed(egui::Key::Z)))
        });
        let delete_key = !ctx.wants_keyboard_input()
            && ctx.input(|input| {
                input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace)
            });
        if undo_key {
            self.history.undo(&mut self.doc);
            self.doc.bake_rotations();
            self.notice = "Undid the last change".into();
        } else if redo_key {
            self.history.redo(&mut self.doc);
            self.doc.bake_rotations();
            self.notice = "Redid the change".into();
        } else if !ctx.wants_keyboard_input()
            && ctx.input(|input| command && input.key_pressed(egui::Key::C))
        {
            self.copy_selection();
        } else if !ctx.wants_keyboard_input()
            && ctx.input(|input| command && input.key_pressed(egui::Key::V))
        {
            self.paste_clipboard();
        } else if delete_key {
            if self.doc.selection().is_some() {
                self.history.end();
                self.history.begin(&self.doc);
                self.doc.delete_selected();
                self.history.end();
                self.notice = "Deleted the selection".into();
            }
        }

        self.handle_camera_keys(ctx);

        let mut header_name = self.project_name.clone();
        let mut header_state = chrome::HeaderState {
            name: &mut header_name,
            sketching: self.sketching,
            lang: &self.lang,
        };
        let mut commands = Vec::new();
        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::NONE.fill(chrome::PAGE).inner_margin(egui::Margin::symmetric(12, 6)))
            .show(ctx, |ui| {
                if let Some(cmd) = chrome::header(ui, &self.icons, &mut header_state) {
                    commands.push(cmd);
                }
            });
        if header_name != self.project_name {
            self.project_name = header_name;
        }
        egui::TopBottomPanel::top("ribbon")
            .frame(egui::Frame::NONE.fill(chrome::PAGE).inner_margin(egui::Margin::symmetric(8, 2)))
            .show(ctx, |ui| {
                let ready = |cmd| self.tool_ready(cmd);
                if let Some(cmd) = chrome::ribbon_all(ui, &self.icons, &ready) {
                    commands.push(cmd);
                }
            });
        egui::TopBottomPanel::bottom("footer")
            .frame(egui::Frame::NONE.fill(chrome::PAGE).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ctx, |ui| {
                if let Some(cmd) = chrome::footer(ui) {
                    commands.push(cmd);
                }
            });
        for cmd in commands {
            self.apply_chrome(cmd);
        }

        let mut view_rect = Rect::NOTHING;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let available = ui.available_size();
                let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
                view_rect = rect;
                let touching = self.handle_touch(ctx, rect);
                if touching {
                    self.swallow_mouse = true;
                } else {
                    self.handle_mouse(ctx, &response, rect);
                }
                let aspect = Self::aspect_of(rect);
                let colors = theme::palette(self.theme);
                let centers: Vec<(f32, f32)> = self
                    .doc
                    .plate_layouts()
                    .iter()
                    .map(|plate| (plate.center_x, plate.center_z))
                    .collect();
                let grid = std::sync::Arc::new(if self.show_grid {
                    scene::GridLines::plates(
                        colors.grid_minor,
                        colors.grid_major,
                        colors.grid_border,
                        &centers,
                    )
                } else {
                    scene::GridLines { vertices: Vec::new() }
                });
                let frame = scene::draw_frame(
                    &self.doc,
                    self.camera.view_proj(aspect),
                    &mut self.meshes,
                    grid,
                    colors.viewport,
                    colors.plate,
                    colors.xray,
                    if self.layer_view { self.layer_z } else { 1.0e6 },
                );
                let callback = self.painter.callback(frame);
                ui.painter().add(egui::PaintCallback { rect, callback });
                let (unit, suffix) = if self.inches {
                    (25.4, "in")
                } else {
                    (1.0, "mm")
                };
                if let Some((min, max)) = self.doc.selection_bounds() {
                    overlay::paint_gizmos(
                        ui.painter(),
                        &self.camera,
                        aspect,
                        rect,
                        min,
                        max,
                        unit,
                        suffix,
                    );
                    let name_at = glam::Vec3::new((min.x + max.x) * 0.5, max.y + 6.0, (min.z + max.z) * 0.5);
                    if let Some(screen) = overlay::project(&self.camera, aspect, rect, name_at) {
                        if let Some(id) = self.doc.selection() {
                            if let Some(object) = self.doc.object(id) {
                                ui.painter().text(
                                    screen,
                                    egui::Align2::CENTER_BOTTOM,
                                    &object.name,
                                    egui::FontId::proportional(14.0),
                                    Color32::from_rgb(28, 36, 48),
                                );
                            }
                        }
                    }
                }
                if let Gesture::Turn {
                    pivot_screen,
                    engaged: true,
                    ..
                } = &self.gesture
                {
                    overlay::paint_protractor(ui.painter(), *pivot_screen);
                }
                self.paint_sketch(ui.painter(), aspect, rect);
                self.paint_plate_numbers(ui.painter(), aspect, rect);
                self.paint_toolpaths(ui.painter(), aspect, rect);
                let cube = overlay::view_cube_rect(rect);
                self.cube_hits = overlay::paint_view_cube(ui.painter(), &self.camera, cube);
                if self.show_rulers {
                    overlay::paint_rulers(
                        ui.painter(),
                        &self.camera,
                        aspect,
                        rect,
                        &centers,
                        &self.project_name,
                        self.inches,
                    );
                }
            });
        {
            let mut rail_cmd = None;
            let mut snap_cmd = None;
            if view_rect.width() > 8.0 {
                egui::Area::new(egui::Id::new("left-rail"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(view_rect.left_top() + egui::vec2(8.0, 140.0))
                    .show(ctx, |ui| {
                        rail_cmd = chrome::rail(ui, &self.icons);
                    });
                egui::Area::new(egui::Id::new("snap-bar"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(view_rect.right_bottom() + egui::vec2(-230.0, -36.0))
                    .show(ctx, |ui| {
                        snap_cmd = chrome::snap_bar(ui, self.snap, self.snap_step, self.inches);
                    });
                if self.doc.selection().is_some() || self.sketching || self.show_colour {
                    let top = view_rect.top() + 8.0;
                    let height = (view_rect.bottom() - top - 10.0).max(160.0);
                    egui::Area::new(egui::Id::new("inspector"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(egui::pos2(view_rect.right() - 316.0, top))
                        .show(ctx, |ui| {
                            egui::Frame::NONE
                                .fill(Color32::from_rgb(250, 247, 242))
                                .corner_radius(14.0)
                                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(226, 214, 196)))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(292.0);
                                    ui.set_max_height(height - 16.0);
                                    egui::ScrollArea::vertical()
                                        .id_salt("inspector-body")
                                        .max_height(height - 16.0)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            self.inspector_body(ui);
                                        });
                                });
                        });
                }
            }
            if let Some(cmd) = rail_cmd {
                self.apply_chrome(cmd);
            }
            if let Some(cmd) = snap_cmd {
                self.apply_chrome(cmd);
            }
        }
        if ctx.input(|input| input.pointer.any_released()) {
            if self.gravity && self.history.is_open() {
                self.doc.drop_selection();
            }
            self.doc.bake_rotations();
            self.history.end();
        }
        self.settings_window(ctx);
        self.shapes_window(ctx);
        self.history_window(ctx);
        self.object_list_window(ctx);
        self.align_window(ctx);
        self.hide_menu(ctx);
        self.mirror_window(ctx);
        self.pattern_window(ctx);
        self.chamfer_window(ctx);
        self.hollow_window(ctx);
        self.split_window(ctx);
        self.hole_window(ctx);
        self.offset_window(ctx);
        self.simplify_window(ctx);
        self.cookie_window(ctx);
        self.face_window(ctx);
        self.shortcuts_window(ctx);
        self.plate_tiles(ctx, view_rect);
        self.projects_window(ctx);
        self.updates_window(ctx);
        self.exchange_windows(ctx);
        self.slicer_window(ctx);
        self.layer_slider(ctx, view_rect);
        files::publish_status(&format!(
            "{} | {} theme={} mobile={}",
            self.status_text(),
            self.notice,
            self.theme.label(),
            if self.mobile { "yes" } else { "no" }
        ));
    }
}

impl PrintCaddyApp {
    fn step(&mut self, label: &str) {
        self.history.end();
        self.history.begin(&self.doc);
        self.history.note(label);
    }

    fn copy_selection(&mut self) {
        let mut ids: Vec<ObjectId> = self
            .doc
            .selected_ids()
            .iter()
            .copied()
            .filter(|id| self.doc.object(*id).is_some_and(|object| object.parent.is_none()))
            .collect();
        loop {
            let extra: Vec<ObjectId> = self
                .doc
                .objects()
                .iter()
                .filter(|object| {
                    object
                        .parent
                        .is_some_and(|parent| ids.contains(&parent) && !ids.contains(&object.id))
                })
                .map(|object| object.id)
                .collect();
            if extra.is_empty() {
                break;
            }
            ids.extend(extra);
        }
        self.clipboard = ids
            .iter()
            .filter_map(|id| self.doc.object(*id).cloned())
            .collect();
        self.notice = if self.clipboard.is_empty() {
            "Nothing to copy.".into()
        } else {
            "Copied the selection.".into()
        };
    }

    fn paste_clipboard(&mut self) {
        if self.clipboard.is_empty() {
            self.notice = "The clipboard is empty.".into();
            return;
        }
        self.step("Paste");
        let copies = self.clipboard.clone();
        let ids = self.doc.paste_copies(&copies);
        self.history.end();
        self.notice = format!("Pasted {}.", ids.len());
    }

    fn set_selected_hidden(&mut self, hidden: bool) {
        let ids = self.doc.selected_ids().to_vec();
        if ids.is_empty() {
            return;
        }
        self.step(if hidden { "Hide" } else { "Show" });
        self.doc.hide_ids(&ids, hidden);
        self.history.end();
        self.notice = if hidden {
            "Hid the selection.".into()
        } else {
            "Showed the selection.".into()
        };
    }

    fn finish_lay_flat(&mut self, rect: Rect, pos: Pos2) {
        let Some(id) = self.doc.selection() else {
            self.lay_flat = false;
            self.notice = "Select a body, then click a face.".into();
            return;
        };
        let aspect = Self::aspect_of(rect);
        let ray = scene::screen_ray(rect, pos, self.camera.view_proj(aspect));
        let Some(normal) = self.doc.face_normal(id, ray) else {
            self.notice = "Click a face of the selected body.".into();
            return;
        };
        self.lay_flat = false;
        self.step("Lay flat");
        self.doc.lay_flat(id, normal);
        self.history.end();
        self.notice = "Laid the face on the plate.".into();
    }

    fn finish_face_pick(&mut self, rect: Rect, pos: Pos2) {
        let picking_pivot = self.pivot_pick;
        let splitting = self.split_pick;
        let deleting = self.delete_face;
        let pushing = self.push_face;
        self.pivot_pick = false;
        self.split_pick = false;
        self.delete_face = false;
        self.push_face = false;
        let Some(id) = self.doc.selection() else {
            self.notice = "Select a body first.".into();
            return;
        };
        let aspect = Self::aspect_of(rect);
        let ray = scene::screen_ray(rect, pos, self.camera.view_proj(aspect));
        let Some((point, normal)) = self.doc.face_hit(id, ray) else {
            self.notice = "Click a face of the selected body.".into();
            self.pivot_pick = picking_pivot;
            self.split_pick = splitting;
            self.delete_face = deleting;
            self.push_face = pushing;
            return;
        };
        if picking_pivot {
            self.rotation_pivot = Some(point);
            self.notice = "Pivot set. Rotations turn about that face.".into();
            return;
        }
        if splitting {
            self.step("Split");
            let n = self.doc.split_on_plane(point, normal);
            self.history.end();
            self.show_split = false;
            self.notice = format!("Split {n} on that face.");
            return;
        }
        if deleting {
            self.step("Delete face");
            self.doc.delete_face(id, point, normal);
            self.history.end();
            self.notice = "Deleted that face.".into();
            return;
        }
        if pushing {
            self.step("Face");
            self.doc.push_face(id, point, normal, self.face_mm);
            self.history.end();
            self.notice = "Moved that face.".into();
        }
    }

    fn history_window(&mut self, ctx: &egui::Context) {
        if !self.show_history {
            return;
        }
        let mut open = true;
        let mut jump = None;
        let (past, future) = self.history.labels();
        egui::Window::new("History")
            .open(&mut open)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(70.0, 120.0))
            .show(ctx, |ui| {
                ui.set_min_width(220.0);
                if past.is_empty() && future.is_empty() {
                    ui.label("No steps yet.");
                }
                for (index, label) in past.iter().enumerate() {
                    if ui.button(label).clicked() {
                        jump = Some(index + 1);
                    }
                }
                ui.label(egui::RichText::new("Now").strong());
                for label in &future {
                    ui.label(egui::RichText::new(label).color(chrome::MUTED));
                }
            });
        self.show_history = open;
        if let Some(index) = jump {
            self.history.jump(&mut self.doc, index);
            self.notice = "Jumped to that step.".into();
        }
    }

    fn object_list_window(&mut self, ctx: &egui::Context) {
        if !self.show_objects {
            return;
        }
        let mut open = true;
        let rows: Vec<(ObjectId, String, bool, bool, bool)> = self
            .doc
            .objects()
            .iter()
            .filter(|object| object.parent.is_none())
            .map(|object| {
                (
                    object.id,
                    object.name.clone(),
                    self.doc.is_selected(object.id),
                    object.locked,
                    object.hidden,
                )
            })
            .collect();
        let mut select = None;
        let mut rename = None;
        let mut lock = None;
        let mut hide = None;
        egui::Window::new("Objects")
            .open(&mut open)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-330.0, 120.0))
            .show(ctx, |ui| {
                ui.set_min_width(260.0);
                if rows.is_empty() {
                    ui.label("No bodies yet.");
                }
                for (id, name, selected, locked, hidden) in rows {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected, "").clicked() {
                            select = Some(id);
                        }
                        let mut edited = name.clone();
                        if ui.text_edit_singleline(&mut edited).changed() {
                            rename = Some((id, edited));
                        }
                        if ui.button(if locked { "Unlock" } else { "Lock" }).clicked() {
                            lock = Some((id, !locked));
                        }
                        if ui.button(if hidden { "Show" } else { "Hide" }).clicked() {
                            hide = Some((id, !hidden));
                        }
                    });
                }
            });
        self.show_objects = open;
        if let Some(id) = select {
            self.doc.select(Some(id));
        }
        if let Some((id, name)) = rename {
            self.doc.set_name(id, name);
        }
        if let Some((id, locked)) = lock {
            self.step(if locked { "Lock" } else { "Unlock" });
            self.doc.set_locked(id, locked);
            self.history.end();
        }
        if let Some((id, hidden)) = hide {
            self.step(if hidden { "Hide" } else { "Show" });
            self.doc.hide_ids(&[id], hidden);
            self.history.end();
        }
    }

    fn align_window(&mut self, ctx: &egui::Context) {
        if !self.show_align {
            return;
        }
        let mut open = true;
        let mut choice = None;
        let rows = [
            (AlignAxis::X, "X", ["Left", "Centre", "Right"]),
            (AlignAxis::Z, "Z", ["Front", "Middle", "Back"]),
            (AlignAxis::Y, "Y", ["Bottom", "Middle", "Top"]),
        ];
        let targets = [AlignTarget::Min, AlignTarget::Center, AlignTarget::Max];
        egui::Window::new("Align")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 80.0))
            .show(ctx, |ui| {
                ui.label("Line the other bodies up with the last one you selected.");
                for (axis, title, words) in rows {
                    ui.horizontal(|ui| {
                        ui.label(title);
                        for (target, word) in targets.into_iter().zip(words) {
                            if ui.button(word).clicked() {
                                choice = Some((axis, target, word));
                            }
                        }
                    });
                }
            });
        self.show_align = open;
        if let Some((axis, target, word)) = choice {
            self.step("Align");
            let moved = self.doc.align_selection(axis, target);
            self.history.end();
            self.notice = format!("Aligned {moved} to {word}.");
        }
    }

    fn hide_menu(&mut self, ctx: &egui::Context) {
        if !self.show_hide_menu {
            return;
        }
        let mut open = true;
        let mut action = None;
        egui::Window::new("Hide")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(-80.0, 70.0))
            .show(ctx, |ui| {
                if ui.button("Hide selected").clicked() {
                    action = Some(chrome::Cmd::HideSelected);
                }
                if ui.button("Show selected").clicked() {
                    action = Some(chrome::Cmd::ShowSelected);
                }
                if ui.button("Show all").clicked() {
                    action = Some(chrome::Cmd::ShowAll);
                }
            });
        self.show_hide_menu = open;
        if let Some(cmd) = action {
            self.show_hide_menu = false;
            self.apply_chrome(cmd);
        }
    }

    fn mirror_window(&mut self, ctx: &egui::Context) {
        if !self.show_mirror {
            return;
        }
        let mut open = true;
        let mut axis = None;
        egui::Window::new("Mirror")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 80.0))
            .show(ctx, |ui| {
                ui.label("Choose an axis through the middle of the selection.");
                ui.checkbox(&mut self.mirror_copy, "Keep the original");
                ui.horizontal(|ui| {
                    if ui.button("Left-right").clicked() {
                        axis = Some(AlignAxis::X);
                    }
                    if ui.button("Front-back").clicked() {
                        axis = Some(AlignAxis::Z);
                    }
                    if ui.button("Top-bottom").clicked() {
                        axis = Some(AlignAxis::Y);
                    }
                });
            });
        self.show_mirror = open;
        if let Some(axis) = axis {
            self.step("Mirror");
            let moved = self.doc.mirror_selection(axis, self.mirror_copy);
            self.history.end();
            self.show_mirror = false;
            self.notice = format!("Mirrored {moved}.");
        }
    }

    fn pattern_window(&mut self, ctx: &egui::Context) {
        if !self.show_pattern {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Pattern")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(40.0, 80.0))
            .show(ctx, |ui| {
                ui.label("Repeat the selection. The count includes the original.");
                ui.checkbox(&mut self.pattern_circle, "Around a circle");
                let mut count = self.pattern_count as f32;
                ui.horizontal(|ui| {
                    ui.label("Count");
                    ui.add(egui::DragValue::new(&mut count).range(2.0..=100.0).speed(1.0));
                });
                self.pattern_count = count.round() as u32;
                ui.horizontal(|ui| {
                    ui.label("Spacing X Y Z");
                    ui.add(egui::DragValue::new(&mut self.pattern_spacing.x).speed(0.5));
                    ui.add(egui::DragValue::new(&mut self.pattern_spacing.y).speed(0.5));
                    ui.add(egui::DragValue::new(&mut self.pattern_spacing.z).speed(0.5));
                });
                ui.small("Row: X right, Y up, Z. Circle uses the pivot, or the origin, and spans the angle.");
                if self.pattern_circle {
                    ui.horizontal(|ui| {
                        ui.label("Angle");
                        ui.add(egui::DragValue::new(&mut self.pattern_angle).range(-360.0..=360.0).speed(1.0));
                    });
                }
                apply = ui.button("Create").clicked();
            });
        self.show_pattern = open;
        if apply {
            self.step("Pattern");
            let n = if self.pattern_circle {
                let center = self.rotation_pivot.unwrap_or(glam::Vec3::ZERO);
                self.doc.pattern_circle(self.pattern_count, self.pattern_angle, center, true)
            } else {
                self.doc.pattern_row(self.pattern_count, self.pattern_spacing)
            };
            self.history.end();
            self.show_pattern = false;
            self.notice = format!("Added {} copies.", n.len());
        }
    }

    fn chamfer_window(&mut self, ctx: &egui::Context) {
        if !self.show_chamfer {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Chamfer")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(-40.0, 80.0))
            .show(ctx, |ui| {
                ui.label("Bevel every sharp edge. A box gets all twelve. A cylinder gets both rims.");
                ui.horizontal(|ui| {
                    ui.label("Distance mm");
                    ui.add(egui::DragValue::new(&mut self.chamfer_mm).range(0.2..=20.0).speed(0.1));
                });
                apply = ui.button("Chamfer").clicked();
            });
        self.show_chamfer = open;
        if apply {
            self.step("Chamfer");
            let n = self.doc.chamfer_selection(self.chamfer_mm);
            self.history.end();
            self.show_chamfer = false;
            self.notice = if n == 0 {
                "That body has no sharp edge long enough to chamfer.".into()
            } else {
                format!("Chamfered {n}.")
            };
        }
    }

    fn hollow_window(&mut self, ctx: &egui::Context) {
        if !self.show_hollow {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Hollow")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 110.0))
            .show(ctx, |ui| {
                ui.label("Walls and a floor, open at the top.");
                ui.horizontal(|ui| {
                    ui.label("Wall mm");
                    ui.add(egui::DragValue::new(&mut self.hollow_mm).range(0.4..=20.0).speed(0.1));
                });
                apply = ui.button("Hollow").clicked();
            });
        self.show_hollow = open;
        if apply {
            self.step("Hollow");
            let n = self.doc.hollow_selection(self.hollow_mm);
            self.history.end();
            self.show_hollow = false;
            self.notice = if n == 0 {
                "Hollow needs a wall thinner than the body.".into()
            } else {
                format!("Hollowed {n}.")
            };
        }
    }

    fn split_window(&mut self, ctx: &egui::Context) {
        if !self.show_split {
            return;
        }
        let mut open = true;
        let mut axis = None;
        egui::Window::new("Split")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(80.0, 80.0))
            .show(ctx, |ui| {
                ui.label("Cut each selected body. 50 is through the centre. Or lay the plane on a face.");
                ui.horizontal(|ui| {
                    ui.label("Position");
                    ui.add(egui::Slider::new(&mut self.split_at, 5.0..=95.0).show_value(true));
                });
                ui.horizontal(|ui| {
                    if ui.button("X").clicked() {
                        axis = Some(AlignAxis::X);
                    }
                    if ui.button("Y").clicked() {
                        axis = Some(AlignAxis::Y);
                    }
                    if ui.button("Z").clicked() {
                        axis = Some(AlignAxis::Z);
                    }
                    if ui.button("On a face").clicked() {
                        self.split_pick = true;
                        self.pivot_pick = false;
                        self.delete_face = false;
                        self.push_face = false;
                        self.notice = "Click the face the plane should lie on.".into();
                    }
                });
            });
        self.show_split = open;
        if let Some(axis) = axis {
            self.step("Split");
            let n = self.doc.split_selection(axis, self.split_at / 100.0);
            self.history.end();
            self.show_split = false;
            self.notice = format!("Split {n}.");
        }
    }

    fn hole_window(&mut self, ctx: &egui::Context) {
        if !self.show_holes {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Hole pattern")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 90.0))
            .show(ctx, |ui| {
                ui.label("Cuts staggered round holes out of the body. 6 mm, 9 mm apart, 4 mm from the edge.");
                ui.horizontal(|ui| {
                    ui.label("Size");
                    ui.add(egui::DragValue::new(&mut self.hole_size).range(0.5..=40.0).speed(0.1));
                    ui.label("Spacing");
                    ui.add(egui::DragValue::new(&mut self.hole_spacing).range(1.0..=80.0).speed(0.1));
                    ui.label("Margin");
                    ui.add(egui::DragValue::new(&mut self.hole_margin).range(0.0..=20.0).speed(0.1));
                });
                apply = ui.button("Create").clicked();
            });
        self.show_holes = open;
        if apply {
            self.step("Hole pattern");
            let n = self.doc.hole_pattern(self.hole_size, self.hole_spacing, self.hole_margin);
            self.history.end();
            self.show_holes = false;
            self.notice = format!("Hole pattern on {n}.");
        }
    }

    fn offset_window(&mut self, ctx: &egui::Context) {
        if !self.show_offset {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Offset")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(20.0, 90.0))
            .show(ctx, |ui| {
                ui.label("Move the surface out. A negative distance shrinks it.");
                ui.horizontal(|ui| {
                    ui.label("Distance mm");
                    ui.add(egui::DragValue::new(&mut self.offset_mm).range(-20.0..=20.0).speed(0.1));
                });
                apply = ui.button("Offset").clicked();
            });
        self.show_offset = open;
        if apply {
            self.step("Offset");
            let n = self.doc.offset_selection(self.offset_mm);
            self.history.end();
            self.show_offset = false;
            self.notice = format!("Offset {n}.");
        }
    }

    fn simplify_window(&mut self, ctx: &egui::Context) {
        if !self.show_simplify {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Simplify")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(-20.0, 90.0))
            .show(ctx, |ui| {
                ui.label("Keep about this share of the triangles.");
                ui.add(egui::Slider::new(&mut self.simplify_ratio, 0.1..=0.9).show_value(true));
                apply = ui.button("Simplify").clicked();
            });
        self.show_simplify = open;
        if apply {
            self.step("Simplify");
            let n = self.doc.simplify_selection(self.simplify_ratio);
            self.history.end();
            self.show_simplify = false;
            self.notice = if n == 0 {
                "That body is already as simple as this pass can make it.".into()
            } else {
                format!("Simplified {n}.")
            };
        }
    }

    fn cookie_window(&mut self, ctx: &egui::Context) {
        if !self.show_cookie {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Cookie cutter")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .show(ctx, |ui| {
                ui.label("A wall and a rim around the outline. The outline is mirrored so a print cuts the right way round.");
                ui.horizontal(|ui| {
                    ui.label("Wall");
                    ui.add(egui::DragValue::new(&mut self.cookie_wall).range(0.4..=10.0).speed(0.1));
                    ui.label("Height");
                    ui.add(egui::DragValue::new(&mut self.cookie_height).range(2.0..=100.0).speed(0.5));
                });
                ui.horizontal(|ui| {
                    ui.label("Rim");
                    ui.add(egui::DragValue::new(&mut self.cookie_rim).range(0.5..=30.0).speed(0.1));
                    ui.label("Rim height");
                    ui.add(egui::DragValue::new(&mut self.cookie_rim_height).range(0.4..=20.0).speed(0.1));
                });
                ui.horizontal(|ui| {
                    ui.label("Edge");
                    ui.add(egui::DragValue::new(&mut self.cookie_edge).range(0.0..=10.0).speed(0.1));
                });
                ui.checkbox(&mut self.cookie_mirror, "Mirror the outline");
                apply = ui.button("Create").clicked();
            });
        self.show_cookie = open;
        if apply {
            self.step("Cookie cutter");
            let n = self.doc.cookie_cutter(
                self.cookie_wall,
                self.cookie_height,
                self.cookie_rim,
                self.cookie_rim_height,
                self.cookie_edge,
                self.cookie_mirror,
            );
            self.history.end();
            self.show_cookie = false;
            self.notice = if n == 0 {
                "Select a shape with an outline on the plate.".into()
            } else {
                format!("Cookie cutter made for {n}.")
            };
        }
    }

    fn face_window(&mut self, ctx: &egui::Context) {
        if !self.show_face {
            return;
        }
        let mut open = true;
        let mut arm = false;
        egui::Window::new("Face")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 100.0))
            .show(ctx, |ui| {
                ui.label("Move a face along its normal, then click the face.");
                ui.horizontal(|ui| {
                    ui.label("Distance mm");
                    ui.add(egui::DragValue::new(&mut self.face_mm).range(-50.0..=50.0).speed(0.2));
                });
                arm = ui.button("Pick face").clicked();
            });
        self.show_face = open;
        if arm {
            self.push_face = true;
            self.delete_face = false;
            self.pivot_pick = false;
            self.show_face = false;
            self.notice = "Click the face to move.".into();
        }
    }

    fn tool_ready(&self, cmd: chrome::Cmd) -> bool {
        let selected = self.doc.selected_ids().len();
        match cmd {
            chrome::Cmd::Undo => self.history.can_undo(),
            chrome::Cmd::Redo => self.history.can_redo(),
            chrome::Cmd::Duplicate
            | chrome::Cmd::Delete
            | chrome::Cmd::Fillet
            | chrome::Cmd::Copy
            | chrome::Cmd::HideSelected
            | chrome::Cmd::ShowSelected
            | chrome::Cmd::Align
            | chrome::Cmd::Center
            | chrome::Cmd::Drop
            | chrome::Cmd::LayFlat
            | chrome::Cmd::Mirror
            | chrome::Cmd::Pattern
            | chrome::Cmd::Chamfer
            | chrome::Cmd::Hollow
            | chrome::Cmd::Split
            | chrome::Cmd::Pivot
            | chrome::Cmd::HolePattern
            | chrome::Cmd::Offset
            | chrome::Cmd::Face
            | chrome::Cmd::DeleteFace
            | chrome::Cmd::Simplify
            | chrome::Cmd::Cookie => selected >= 1,
            chrome::Cmd::Paste => !self.clipboard.is_empty(),
            chrome::Cmd::Group | chrome::Cmd::Intersect | chrome::Cmd::CutOut => selected >= 2,
            chrome::Cmd::Ungroup => selected >= 1,
            chrome::Cmd::NotBuilt => false,
            _ => true,
        }
    }

    fn apply_chrome(&mut self, cmd: chrome::Cmd) {
        match cmd {
            chrome::Cmd::Undo => {
                self.history.undo(&mut self.doc);
                self.doc.bake_rotations();
                self.notice = "Undid the last change".into();
            }
            chrome::Cmd::Redo => {
                self.history.redo(&mut self.doc);
                self.doc.bake_rotations();
                self.notice = "Redid the change".into();
            }
            chrome::Cmd::Duplicate => {
                if let Some(id) = self.doc.selection() {
                    self.history.end();
                    self.history.begin(&self.doc);
                    self.doc.duplicate(id);
                    self.history.end();
                    self.notice = "Duplicated the selection".into();
                }
            }
            chrome::Cmd::Delete => {
                if self.doc.selection().is_some() {
                    self.history.end();
                    self.history.begin(&self.doc);
                    self.doc.delete_selected();
                    self.history.end();
                    self.notice = "Deleted the selection".into();
                }
            }
            chrome::Cmd::Shapes => self.show_shapes = true,
            chrome::Cmd::Group => self.make_group(),
            chrome::Cmd::Ungroup => self.make_ungroup(),
            chrome::Cmd::Intersect => self.combine(BooleanOp::Intersect),
            chrome::Cmd::CutOut => self.combine(BooleanOp::Subtract),
            chrome::Cmd::Fillet => self.apply_fillet(),
            chrome::Cmd::Slice => self.show_slicer = true,
            chrome::Cmd::Layers => {
                self.layer_view = !self.layer_view;
                if self.layer_view {
                    self.layer_z = self.model_top();
                }
            }
            chrome::Cmd::Import => self.show_import = true,
            chrome::Cmd::Export => self.show_export = true,
            chrome::Cmd::AddPlate => {
                self.history.end();
                self.history.begin(&self.doc);
                let slot = self.doc.add_plate();
                self.history.end();
                self.notice = format!("Added plate {slot}.");
            }
            chrome::Cmd::Settings => self.show_settings = true,
            chrome::Cmd::Shortcuts => self.show_shortcuts = true,
            chrome::Cmd::SnapToggle => self.snap = !self.snap,
            chrome::Cmd::SetSnap(on) => self.snap = on,
            chrome::Cmd::SetInches(inches) => self.inches = inches,
            chrome::Cmd::SketchTab => {
                if !self.sketching {
                    self.begin_sketch();
                }
            }
            chrome::Cmd::EditorTab => {
                if self.sketching {
                    self.cancel_sketch();
                }
            }
            chrome::Cmd::HomeCamera => {
                self.camera = Camera::default();
            }
            chrome::Cmd::Fit => {
                self.camera.target = glam::Vec3::ZERO;
                self.camera.distance = 230.0;
            }
            chrome::Cmd::ZoomIn => self.camera.zoom_factor(0.8),
            chrome::Cmd::ZoomOut => self.camera.zoom_factor(1.25),
            chrome::Cmd::ToggleRulers => self.show_rulers = !self.show_rulers,
            chrome::Cmd::ToggleGrid => self.show_grid = !self.show_grid,
            chrome::Cmd::Copy => self.copy_selection(),
            chrome::Cmd::Paste => self.paste_clipboard(),
            chrome::Cmd::History => self.show_history = true,
            chrome::Cmd::ObjectList => self.show_objects = true,
            chrome::Cmd::HideMenu => self.show_hide_menu = true,
            chrome::Cmd::HideSelected => self.set_selected_hidden(true),
            chrome::Cmd::ShowSelected => self.set_selected_hidden(false),
            chrome::Cmd::ShowAll => {
                self.step("Show all");
                self.doc.show_all();
                self.history.end();
                self.notice = "Showed every body.".into();
            }
            chrome::Cmd::Align => self.show_align = true,
            chrome::Cmd::Center => {
                self.step("Centre");
                if self.doc.center_selection() {
                    self.notice = "Centred on the plate.".into();
                }
                self.history.end();
            }
            chrome::Cmd::Drop => {
                self.step("Drop");
                if self.doc.drop_selection() {
                    self.notice = "Dropped onto the plate.".into();
                }
                self.history.end();
            }
            chrome::Cmd::LayFlat => {
                self.lay_flat = true;
                self.notice = "Click a face to lay it on the plate.".into();
            }
            chrome::Cmd::Gravity => {
                self.gravity = !self.gravity;
                if self.gravity {
                    self.step("Gravity");
                    self.doc.drop_selection();
                    self.history.end();
                    self.notice = "Gravity is on.".into();
                } else {
                    self.notice = "Gravity is off.".into();
                }
            }
            chrome::Cmd::Mirror => self.show_mirror = true,
            chrome::Cmd::Pattern => {
                self.pattern_count = 4;
                if let Some(id) = self.doc.selection() {
                    let (w, _, _) = self.doc.object(id).map(|object| object.size()).unwrap_or((20.0, 20.0, 20.0));
                    self.pattern_spacing = glam::Vec3::new(((w + 5.0) * 2.0).round() / 2.0, 0.0, 0.0);
                }
                self.show_pattern = true;
            }
            chrome::Cmd::Chamfer => self.show_chamfer = true,
            chrome::Cmd::Hollow => self.show_hollow = true,
            chrome::Cmd::Split => self.show_split = true,
            chrome::Cmd::Pivot => {
                self.pivot_pick = true;
                self.delete_face = false;
                self.push_face = false;
                self.lay_flat = false;
                self.notice = "Pivot: click a face. Later rotations turn about its centre.".into();
            }
            chrome::Cmd::HolePattern => self.show_holes = true,
            chrome::Cmd::Offset => self.show_offset = true,
            chrome::Cmd::Face => self.show_face = true,
            chrome::Cmd::DeleteFace => {
                self.delete_face = true;
                self.pivot_pick = false;
                self.push_face = false;
                self.notice = "Delete face: click the face to remove.".into();
            }
            chrome::Cmd::Simplify => self.show_simplify = true,
            chrome::Cmd::Cookie => self.show_cookie = true,
            chrome::Cmd::HomeDashboard => {
                self.remember_current();
                self.show_home = true;
            }
            chrome::Cmd::Guide | chrome::Cmd::Bug | chrome::Cmd::NotBuilt => {
                self.notice = "That tool is not in this build yet.".into();
            }
        }
    }

    fn handle_camera_keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let pressed = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.command && !modifiers.alt && !modifiers.ctrl => Some(*key),
                _ => None,
            })
        });
        let Some(key) = pressed else {
            return;
        };
        if let Some(slot) = self.rebind {
            self.view_keys[slot] = key;
            self.rebind = None;
            self.notice = format!("Camera key {} is now {key:?}", slot + 1);
            return;
        }
        let faces = [
            overlay::CubeFace::Front,
            overlay::CubeFace::Back,
            overlay::CubeFace::Left,
            overlay::CubeFace::Right,
            overlay::CubeFace::Top,
            overlay::CubeFace::Bottom,
        ];
        if let Some(slot) = self.view_keys.iter().position(|view| *view == key) {
            let (yaw, pitch) = faces[slot].yaw_pitch();
            self.camera.set_facing(yaw, pitch);
            self.notice = format!("Camera {}", slot + 1);
        }
    }

    fn tr(&self, english: &str) -> String {
        let table = match self.lang.as_str() {
            "de" => &[
                ("3D editor", "3D-Editor"),
                ("Simple", "Einfach"),
                ("Home", "Start"),
                ("Undo", "Rückgängig"),
                ("Redo", "Wiederholen"),
                ("Duplicate", "Duplizieren"),
                ("Delete", "Löschen"),
                ("Shapes", "Formen"),
                ("Join", "Vereinigen"),
                ("Subtract", "Abziehen"),
                ("Intersect", "Schnitt"),
                ("Group", "Gruppe"),
                ("Ungroup", "Auflösen"),
                ("Hole", "Loch"),
                ("Sketch", "Skizze"),
                ("Slice", "Schneiden"),
                ("Layers", "Schichten"),
                ("Layers on", "Schichten an"),
                ("Import STL", "STL importieren"),
                ("Export STL", "STL exportieren"),
                ("Import", "Import"),
                ("Export", "Export"),
                ("Projects", "Projekte"),
                ("Settings", "Einstellungen"),
                ("Shortcuts", "Kürzel"),
                ("Colour", "Farbe"),
                ("Front", "Vorne"),
                ("Back", "Hinten"),
                ("Left", "Links"),
                ("Right", "Rechts"),
                ("Top", "Oben"),
                ("Bottom", "Unten"),
                ("Snap 1 mm", "1-mm-Raster"),
                ("Add to selection", "Zur Auswahl"),
                ("Add plate", "Platte hinzu"),
                ("Plate", "Platte"),
                ("Check for updates", "Nach Updates suchen"),
            ][..],
            "fr" => &[
                ("3D editor", "Éditeur 3D"),
                ("Simple", "Simple"),
                ("Home", "Accueil"),
                ("Undo", "Annuler"),
                ("Redo", "Rétablir"),
                ("Duplicate", "Dupliquer"),
                ("Delete", "Supprimer"),
                ("Shapes", "Formes"),
                ("Join", "Union"),
                ("Subtract", "Soustraire"),
                ("Intersect", "Intersection"),
                ("Group", "Groupe"),
                ("Ungroup", "Dissocier"),
                ("Hole", "Trou"),
                ("Sketch", "Esquisse"),
                ("Slice", "Trancher"),
                ("Layers", "Couches"),
                ("Layers on", "Couches actives"),
                ("Import STL", "Importer STL"),
                ("Export STL", "Exporter STL"),
                ("Import", "Importer"),
                ("Export", "Exporter"),
                ("Projects", "Projets"),
                ("Settings", "Réglages"),
                ("Shortcuts", "Raccourcis"),
                ("Colour", "Couleur"),
                ("Front", "Face"),
                ("Back", "Dos"),
                ("Left", "Gauche"),
                ("Right", "Droite"),
                ("Top", "Dessus"),
                ("Bottom", "Dessous"),
                ("Snap 1 mm", "Pas de 1 mm"),
                ("Add to selection", "Ajouter"),
                ("Add plate", "Ajouter un plateau"),
                ("Plate", "Plateau"),
                ("Check for updates", "Chercher des mises à jour"),
            ][..],
            "es" => &[
                ("3D editor", "Editor 3D"),
                ("Simple", "Simple"),
                ("Home", "Inicio"),
                ("Undo", "Deshacer"),
                ("Redo", "Rehacer"),
                ("Duplicate", "Duplicar"),
                ("Delete", "Eliminar"),
                ("Shapes", "Formas"),
                ("Join", "Unir"),
                ("Subtract", "Restar"),
                ("Intersect", "Intersecar"),
                ("Group", "Grupo"),
                ("Ungroup", "Desagrupar"),
                ("Hole", "Agujero"),
                ("Sketch", "Boceto"),
                ("Slice", "Laminar"),
                ("Layers", "Capas"),
                ("Layers on", "Capas activas"),
                ("Import STL", "Importar STL"),
                ("Export STL", "Exportar STL"),
                ("Import", "Importar"),
                ("Export", "Exportar"),
                ("Projects", "Proyectos"),
                ("Settings", "Ajustes"),
                ("Shortcuts", "Atajos"),
                ("Colour", "Color"),
                ("Front", "Frente"),
                ("Back", "Atrás"),
                ("Left", "Izquierda"),
                ("Right", "Derecha"),
                ("Top", "Arriba"),
                ("Bottom", "Abajo"),
                ("Snap 1 mm", "Rejilla de 1 mm"),
                ("Add to selection", "Añadir"),
                ("Add plate", "Añadir placa"),
                ("Plate", "Placa"),
                ("Check for updates", "Buscar actualizaciones"),
            ][..],
            _ => &[][..],
        };
        table
            .iter()
            .find(|(key, _)| *key == english)
            .map(|(_, value)| (*value).to_string())
            .unwrap_or_else(|| english.to_string())
    }

    fn sketch_controls(&mut self, ui: &mut egui::Ui) {
        ui.label("Sketch");
        ui.horizontal(|ui| {
            if ui.selectable_label(!self.draw_path, "Profile").clicked() {
                self.draw_path = false;
            }
            if ui.selectable_label(self.draw_path, "Path").clicked() {
                self.draw_path = true;
            }
        });
        number(ui, "Height", &mut self.sketch_height);
        number(ui, "Angle", &mut self.sketch_angle);
        ui.horizontal(|ui| {
            if ui.button("Extrude").clicked() {
                self.finish_sketch(SketchOp::Extrude);
            }
            if ui.button("Revolve").clicked() {
                self.finish_sketch(SketchOp::Revolve);
            }
            if ui.button("Sweep").clicked() {
                self.finish_sketch(SketchOp::Sweep);
            }
        });
        if ui.button("Cancel").clicked() {
            self.cancel_sketch();
        }
        ui.small(format!(
            "Profile {} points, path {} points. Click the plate to add one. Drag to orbit.",
            self.profile.len(),
            self.sketch_path.len()
        ));
    }

    fn shape_fields(&mut self, ui: &mut egui::Ui, id: ObjectId, object: &printcaddy_core::Object) {
        use printcaddy_core::{ObjectKind, Shape};
        match &object.kind {
            ObjectKind::Primitive { shape, params, .. } => {
                let mut next = params.clone();
                let mut changed = false;
                match shape {
                    Shape::Polygon => {
                        let mut sides = next.polygon_sides as f32;
                        changed |= number(ui, "Sides", &mut sides);
                        next.polygon_sides = sides.round() as u32;
                    }
                    Shape::Sphere => {
                        let mut sides = next.sphere_sides as f32;
                        changed |= number(ui, "Sides", &mut sides);
                        next.sphere_sides = sides.round() as u32;
                    }
                    Shape::RoundedBox => {
                        changed |= number(ui, "Radius", &mut next.corner_radius);
                    }
                    Shape::Tube => {
                        changed |= number(ui, "Wall", &mut next.wall);
                    }
                    Shape::Star => {
                        let mut points = next.star_points as f32;
                        changed |= number(ui, "Points", &mut points);
                        next.star_points = points.round() as u32;
                    }
                    Shape::Capsule => {
                        changed |= number(ui, "Taper", &mut next.taper);
                    }
                    Shape::Text | Shape::NameTag => {
                        ui.label("Text");
                        changed |= ui.text_edit_singleline(&mut next.text).changed();
                    }
                    _ => {}
                }
                if changed {
                    if !self.history.is_open() {
                        self.history.begin(&self.doc);
                    }
                    self.doc.set_shape_params(id, next);
                }
            }
            ObjectKind::Cylinder { segments, .. } => {
                let mut count = *segments as f32;
                if number(ui, "Sides", &mut count) {
                    if !self.history.is_open() {
                        self.history.begin(&self.doc);
                    }
                    self.doc.set_cylinder_segments(id, count.round() as u32);
                }
            }
            ObjectKind::FilletedBox { radius, .. } => {
                let mut radius = *radius;
                if number(ui, "Radius", &mut radius) {
                    if !self.history.is_open() {
                        self.history.begin(&self.doc);
                    }
                    self.doc.set_fillet_radius(id, radius);
                }
            }
            _ => {}
        }
    }

    fn shapes_window(&mut self, ctx: &egui::Context) {
        if !self.show_shapes {
            return;
        }
        let mut open = true;
        let mut chosen = None;
        let mut start_sketch = false;
        egui::Window::new("Shapes")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 36.0))
            .default_width(680.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Custom shapes")
                        .size(13.0)
                        .strong()
                        .color(chrome::INK),
                );
                ui.small("Select one or more bodies and choose \"Save selection\". They wait here for every design.");
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("BASIC SHAPES")
                        .size(11.0)
                        .strong()
                        .color(chrome::MUTED),
                );
                let items = library_items();
                let cols = 4;
                egui::Grid::new("shape-library")
                    .num_columns(cols)
                    .spacing(egui::vec2(8.0, 6.0))
                    .show(ui, |ui| {
                        for (index, item) in items.iter().enumerate() {
                            let built = item.shape.is_some() || item.sketch;
                            ui.vertical(|ui| {
                                ui.set_min_width(150.0);
                                let tint = if built {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(186, 186, 186)
                                };
                                if let Some(tex) = self.icons.shapes.get(item.icon) {
                                    let image = egui::Image::new(tex)
                                        .fit_to_exact_size(egui::vec2(56.0, 56.0))
                                        .tint(tint);
                                    let response = ui.add(image.sense(if built {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    }));
                                    if response.clicked() && built {
                                        if item.sketch {
                                            start_sketch = true;
                                        } else {
                                            chosen = item.shape;
                                        }
                                    }
                                }
                                let color = if built { chrome::INK } else { chrome::MUTED };
                                let label = ui.add(
                                    egui::Label::new(egui::RichText::new(item.label).size(13.0).color(color))
                                        .sense(if built { Sense::click() } else { Sense::hover() }),
                                );
                                if label.clicked() && built {
                                    if item.sketch {
                                        start_sketch = true;
                                    } else {
                                        chosen = item.shape;
                                    }
                                }
                            });
                            if (index + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
        if start_sketch {
            self.begin_sketch();
            self.show_shapes = false;
        } else if let Some(shape) = chosen {
            self.history.end();
            self.history.begin(&self.doc);
            let id = self.doc.add_shape(shape);
            if let Some(&(_, w, d, h)) = self.saved_sizes.iter().find(|(kind, ..)| *kind == shape) {
                self.doc.set_size(id, w, d, h);
            }
            let name = self
                .doc
                .object(id)
                .map(|object| object.name.clone())
                .unwrap_or_else(|| shape.label().into());
            self.history.end();
            self.notice = format!("Added {name}");
            self.show_shapes = false;
        } else {
            self.show_shapes = open;
        }
    }

    fn shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        let mut open = true;
        let mut rebind = self.rebind;
        let keys = self.view_keys;
        egui::Window::new(self.tr("Shortcuts"))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Ctrl+Z undo, Ctrl+Y or Ctrl+Shift+Z redo, Delete removes the selection.");
                ui.label("Click a camera key, then press the new key.");
                let names = ["Front", "Back", "Left", "Right", "Top", "Bottom"];
                for (slot, name) in names.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let label = if rebind == Some(slot) {
                            format!("{name}: press a key")
                        } else {
                            format!("{name}: {}", key_name(keys[slot]))
                        };
                        if ui.button(label).clicked() {
                            rebind = Some(slot);
                        }
                    });
                }
            });
        self.rebind = rebind;
        self.show_shortcuts = open;
    }

    fn plate_tiles(&mut self, ctx: &egui::Context, rect: Rect) {
        if rect.width() < 8.0 {
            return;
        }
        let aspect = Self::aspect_of(rect);
        let tiles: Vec<_> = self
            .doc
            .plate_layouts()
            .iter()
            .map(|plate| {
                let at = glam::Vec3::new(
                    plate.center_x,
                    0.6,
                    plate.center_z + PLATE_SIZE_MM * 0.5 - 22.0,
                );
                (
                    plate.slot,
                    plate.number,
                    overlay::project(&self.camera, aspect, rect, at),
                )
            })
            .collect();
        let mut lock_slot = None;
        let mut delete_slot = None;
        for (slot, number, screen) in tiles {
            let Some(screen) = screen else {
                continue;
            };
            let locked = self.doc.plate_is_locked(slot);
            egui::Area::new(egui::Id::new(("plate-tile", slot)))
                .order(egui::Order::Foreground)
                .fixed_pos(screen)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(format!("{number:02}"));
                            if ui.button(if locked { "Unlock" } else { "Lock" }).clicked() {
                                lock_slot = Some((slot, !locked));
                            }
                            if slot != 0 && ui.button("Delete").clicked() {
                                delete_slot = Some(slot);
                            }
                        });
                    });
                });
        }
        if let Some((slot, locked)) = lock_slot {
            self.history.end();
            self.history.begin(&self.doc);
            self.doc.lock_plate(slot, locked);
            self.history.end();
            self.notice = if locked {
                "Locked the plate.".into()
            } else {
                "Unlocked the plate.".into()
            };
        }
        if let Some(slot) = delete_slot {
            self.history.end();
            self.history.begin(&self.doc);
            match self.doc.delete_plate(slot) {
                Ok(()) => {
                    self.history.end();
                    self.notice = "Deleted the plate. Its bodies moved beside the grid.".into();
                }
                Err(err) => {
                    self.history.cancel();
                    self.notice = err;
                }
            }
        }
    }

    fn exchange_windows(&mut self, ctx: &egui::Context) {
        if self.show_import {
            let mut open = true;
            let mut pick: Option<(&str, &str)> = None;
            egui::Window::new("Import")
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("Millimetres. 3MF, OBJ, and STEP are Z-up. SVG and DXF become a sketch you can extrude, revolve, or sweep.");
                    ui.horizontal_wrapped(|ui| {
                        for (label, accept) in [
                            ("STL", ".stl"),
                            ("3MF", ".3mf"),
                            ("OBJ", ".obj"),
                            ("SVG", ".svg"),
                            ("DXF", ".dxf"),
                            ("STEP", ".step,.stp"),
                        ] {
                            if ui.button(label).clicked() {
                                pick = Some((label, accept));
                            }
                        }
                    });
                    ui.small("A file over 32 MB is refused. SVG and DXF stop at 2 MB. Exact CAD STEP is refused; triangulated faces are read.");
                });
            if let Some((_, accept)) = pick {
                files::pick_file(self.incoming.clone(), accept);
                self.show_import = false;
            } else {
                self.show_import = open;
            }
        }
        if self.show_export {
            let mut open = true;
            let mut chosen = None;
            egui::Window::new("Export")
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("Millimetres, Z-up, matching the TypeScript app. STL stays in the document's axes.");
                    if ui.button("3MF with colour").clicked() {
                        chosen = Some("3mf");
                    }
                    if ui.button("OBJ with colour").clicked() {
                        chosen = Some("obj");
                    }
                    if ui.button("STEP triangles").clicked() {
                        chosen = Some("step");
                    }
                    if ui.button("Bambu 3MF").clicked() {
                        chosen = Some("bambu");
                    }
                    ui.small("STEP here is triangulated POLY_LOOP faces, not analytic B-rep. Bambu 3MF carries a filament slot per colour.");
                });
            if let Some(kind) = chosen {
                self.export_exchange(kind);
                self.show_export = false;
            } else {
                self.show_export = open;
            }
        }
    }

    fn export_exchange(&mut self, kind: &str) {
        let selected = self.doc.selection().is_some();
        match kind {
            "3mf" => match export_3mf(&self.doc, selected) {
                Ok(bytes) => {
                    files::download_named("printcaddy.3mf", "model/3mf", &bytes);
                    self.notice = "Exported 3MF.".into();
                }
                Err(err) => self.notice = err.to_string(),
            },
            "obj" => {
                let text = document_to_obj(&self.doc, selected);
                files::download_text("printcaddy.obj", &text);
                self.notice = "Exported OBJ.".into();
            }
            "bambu" => match export_bambu_3mf(&self.doc, selected) {
                Ok(bytes) => {
                    files::download_named("printcaddy-bambu.3mf", "model/3mf", &bytes);
                    self.notice = "Exported Bambu 3MF.".into();
                }
                Err(err) => self.notice = err.to_string(),
            },
            "step" => match document_to_step(&self.doc, selected) {
                Ok(text) => {
                    files::download_text("printcaddy.step", &text);
                    self.notice = "Exported triangulated STEP.".into();
                }
                Err(err) => self.notice = err.to_string(),
            },
            _ => {}
        }
    }

    fn colour_picker(&mut self, ui: &mut egui::Ui) {
        if !self.loaded.is_empty() {
            ui.label("Currently Loaded");
            ui.small(format!("{} from Bambu Studio", self.loaded.len()));
            let loaded = self.loaded.clone();
            for filament in loaded {
                let color = colour_from_hex(&filament.color);
                ui.horizontal(|ui| {
                    if swatch(ui, color).clicked() {
                        self.paint_filament(
                            color,
                            FilamentRef {
                                material: filament.material_id.clone().unwrap_or_default(),
                                name: filament.color_name.clone().unwrap_or_default(),
                                code: filament.code.clone().unwrap_or_default(),
                            },
                        );
                    }
                    ui.label(format!(
                        "{} · {}",
                        filament.color_name.as_deref().unwrap_or(&filament.color),
                        filament.name
                    ));
                });
            }
        }
        let materials = bambu_materials();
        let current = bambu_material(&self.material_id);
        let mut chosen = self.material_id.clone();
        egui::ComboBox::from_label("Material")
            .selected_text(format!("Bambu {}", current.name))
            .show_ui(ui, |ui| {
                for material in materials {
                    ui.selectable_value(
                        &mut chosen,
                        material.id.clone(),
                        format!("Bambu {}", material.name),
                    );
                }
            });
        if chosen != self.material_id {
            self.material_id = chosen;
        }
        let current = bambu_material(&self.material_id);
        ui.label(format!("Bambu {} colours", current.name));
        let colors = current.colors.clone();
        let material_id = current.id.clone();
        ui.horizontal_wrapped(|ui| {
            for color in colors {
                let paint = colour_from_hex(&color.hex);
                let response = swatch(ui, paint);
                if response.clicked() {
                    self.paint_filament(
                        paint,
                        FilamentRef {
                            material: material_id.clone(),
                            name: color.name.clone(),
                            code: color.code.clone(),
                        },
                    );
                }
                response.on_hover_text(format!("{} {}", color.name, color.hex));
            }
        });
        ui.label("Plain");
        ui.horizontal_wrapped(|ui| {
            for hex in theme::swatches() {
                let color = printcaddy_core::Color::from_hex(hex);
                if swatch(ui, color).clicked() {
                    self.paint_plain(color);
                }
            }
        });
    }

    fn paint_plate_numbers(&self, painter: &egui::Painter, aspect: f32, rect: Rect) {
        for plate in self.doc.plate_layouts() {
            let at = glam::Vec3::new(
                plate.center_x + PLATE_SIZE_MM * 0.5 - 18.0,
                0.4,
                plate.center_z + PLATE_SIZE_MM * 0.5 - 16.0,
            );
            let Some(screen) = overlay::project(&self.camera, aspect, rect, at) else {
                continue;
            };
            painter.text(
                screen,
                egui::Align2::CENTER_CENTER,
                format!("{:02}", plate.number),
                egui::FontId::proportional(14.0),
                Color32::from_rgb(40, 48, 58),
            );
        }
    }

    fn paint_filament(&mut self, color: printcaddy_core::Color, filament: FilamentRef) {
        let ids = self.doc.selected_ids().to_vec();
        if ids.is_empty() {
            self.notice = "Select a body to recolour.".into();
            return;
        }
        self.history.end();
        self.history.begin(&self.doc);
        for id in ids {
            self.doc.set_color(id, color);
            if !filament.material.is_empty() {
                self.doc.set_filament(id, filament.clone());
            }
        }
        self.history.end();
        self.notice = format!("Painted the selection {}", color.hex_string());
    }

    fn paint_plain(&mut self, color: printcaddy_core::Color) {
        let ids = self.doc.selected_ids().to_vec();
        if ids.is_empty() {
            self.notice = "Select a body to recolour.".into();
            return;
        }
        self.history.end();
        self.history.begin(&self.doc);
        for id in ids {
            self.doc.set_color(id, color);
            if let Some(object) = self.doc.object_mut(id) {
                object.filament = None;
            }
        }
        self.history.end();
        self.notice = format!("Painted the selection {}", color.hex_string());
    }

    fn model_top(&self) -> f32 {
        self.doc
            .objects()
            .iter()
            .filter(|object| self.doc.is_shown(object.id))
            .map(|object| object.position.y + object.size().2)
            .fold(0.2, f32::max)
            .max(0.2)
    }

    fn layer_slider(&mut self, ctx: &egui::Context, rect: Rect) {
        if !self.layer_view || rect.width() < 8.0 {
            return;
        }
        let top = self.model_top();
        self.layer_z = self.layer_z.clamp(0.0, top);
        egui::Area::new(egui::Id::new("layer-view"))
            .fixed_pos(rect.right_top() + egui::vec2(-200.0, 28.0))
            .show(ctx, |ui| {
                ui.set_width(48.0);
                ui.label(format!("{:.2} mm", self.layer_z));
                ui.add(
                    egui::Slider::new(&mut self.layer_z, 0.0..=top)
                        .vertical()
                        .show_value(false),
                );
                ui.label(format!("Layer ≈ {}", approximate_layer(self.layer_z)));
                ui.small(format!("/ {}", approximate_layer(top)));
            });
    }

    fn slicer_window(&mut self, ctx: &egui::Context) {
        if !self.show_slicer {
            return;
        }
        let mut open = true;
        let mut run = false;
        let mut export = false;
        let mut download = false;
        let mut preset = None;
        egui::Window::new("Slicer")
            .open(&mut open)
            .default_width(360.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(!self.slice_preview, "Prepare").clicked() {
                        self.slice_preview = false;
                    }
                    if ui
                        .add_enabled(self.slice_result.is_some(), egui::Button::new("Preview"))
                        .clicked()
                    {
                        self.slice_preview = true;
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Slice plate").clicked() {
                        run = true;
                    }
                    if ui.button("Export 3MF").clicked() {
                        export = true;
                    }
                    if self.slice_result.is_some() && ui.button("Download G-code").clicked() {
                        download = true;
                    }
                });
                if !self.slice_note.is_empty() {
                    ui.small(&self.slice_note);
                }
                if let Some(result) = &self.slice_result {
                    ui.label(format!(
                        "Time {} · filament {:.2} m · {:.1} g · {} layers",
                        format_duration(result.print_time_sec),
                        result.filament_mm / 1000.0,
                        result.filament_g,
                        result.layers.len()
                    ));
                    let max_layer = result.layers.len().saturating_sub(1);
                    self.slice_layer = self.slice_layer.min(max_layer);
                    let z = result.layers[self.slice_layer].z;
                    ui.label(format!(
                        "Layer {} / {} · {:.2} mm",
                        self.slice_layer + 1,
                        result.layers.len(),
                        z
                    ));
                    ui.add(egui::Slider::new(&mut self.slice_layer, 0..=max_layer).text("layers"));
                }
                ui.separator();
                ui.label("Preset");
                ui.horizontal(|ui| {
                    for (id, label) in [
                        (PresetId::Draft, "0.28 mm Extra Draft"),
                        (PresetId::Standard, "0.20 mm Standard"),
                        (PresetId::Fine, "0.12 mm Fine"),
                    ] {
                        if ui.button(label).clicked() {
                            preset = Some(id);
                        }
                    }
                });
                ui.label("Process");
                ui.horizontal_wrapped(|ui| {
                    for (index, label) in ["Quality", "Strength", "Speed", "Support", "Others"]
                        .iter()
                        .enumerate()
                    {
                        if ui.selectable_label(self.slice_tab == index, *label).clicked() {
                            self.slice_tab = index;
                        }
                    }
                });
                let settings = &mut self.slice_settings;
                match self.slice_tab {
                    0 => {
                        ui.add(egui::Slider::new(&mut settings.layer_height, 0.08..=0.28).text("Layer mm"));
                        ui.add(egui::Slider::new(&mut settings.first_layer_height, 0.08..=0.6).text("First mm"));
                    }
                    1 => {
                        ui.add(egui::Slider::new(&mut settings.walls, 1..=8).text("Walls"));
                        ui.add(egui::Slider::new(&mut settings.infill, 0.0..=100.0).text("Infill %"));
                        ui.horizontal(|ui| {
                            if ui.button("Grid").clicked() {
                                settings.infill_pattern = InfillPattern::Grid;
                            }
                            if ui.button("Lines").clicked() {
                                settings.infill_pattern = InfillPattern::Lines;
                            }
                            if ui.button("Concentric").clicked() {
                                settings.infill_pattern = InfillPattern::Concentric;
                            }
                        });
                    }
                    2 => {
                        ui.add(egui::Slider::new(&mut settings.speed_outer, 5.0..=1000.0).text("Outer"));
                        ui.add(egui::Slider::new(&mut settings.speed_inner, 5.0..=1000.0).text("Inner"));
                        ui.add(egui::Slider::new(&mut settings.speed_infill, 5.0..=1000.0).text("Infill"));
                        ui.add(egui::Slider::new(&mut settings.speed_travel, 20.0..=1500.0).text("Travel"));
                    }
                    3 => {
                        ui.checkbox(&mut settings.supports, "Enable support");
                        ui.small("Support towers are not generated. The switch is kept for the 3MF note.");
                    }
                    _ => {
                        ui.horizontal(|ui| {
                            if ui.button("Skirt").clicked() {
                                settings.adhesion = printcaddy_core::Adhesion::Skirt;
                            }
                            if ui.button("Brim").clicked() {
                                settings.adhesion = printcaddy_core::Adhesion::Brim;
                            }
                            if ui.button("None").clicked() {
                                settings.adhesion = printcaddy_core::Adhesion::None;
                            }
                        });
                    }
                }
                ui.small("This page slices perimeters and infill in the browser. It does not run CuraEngine.");
            });
        if let Some(id) = preset {
            self.slice_settings = printcaddy_core::apply_preset(self.slice_settings.clone(), id);
            self.slice_result = None;
        }
        if run {
            let plate = self
                .doc
                .selection()
                .and_then(|id| self.doc.object(id))
                .map(|object| self.doc.plate_at(object.position).number)
                .unwrap_or(1);
            match slice_plate(&self.doc, plate, &self.slice_settings) {
                Ok(result) => {
                    self.slice_layer = result.layers.len().saturating_sub(1);
                    self.slice_note = result.note.clone();
                    self.notice = format!(
                        "Sliced plate {plate}: {} layers, {:.1} g.",
                        result.layers.len(),
                        result.filament_g
                    );
                    self.slice_result = Some(result);
                    self.slice_preview = true;
                }
                Err(err) => {
                    self.slice_result = None;
                    self.slice_note = err.to_string();
                    self.notice = err.to_string();
                }
            }
        }
        if export {
            match export_bambu_3mf(&self.doc, false) {
                Ok(bytes) => {
                    files::download_named("printcaddy-bambu.3mf", "model/3mf", &bytes);
                    self.notice = "Exported Bambu 3MF from the slicer.".into();
                }
                Err(err) => self.notice = err.to_string(),
            }
        }
        if download {
            if let Some(result) = &self.slice_result {
                files::download_text("printcaddy.gcode", &result.gcode);
                self.notice = "Downloaded the G-code.".into();
            }
        }
        self.show_slicer = open;
    }

    fn paint_toolpaths(&self, painter: &egui::Painter, aspect: f32, rect: Rect) {
        let Some(result) = &self.slice_result else {
            return;
        };
        if !self.show_slicer || !self.slice_preview {
            return;
        }
        let last = self.slice_layer.min(result.layers.len().saturating_sub(1));
        for layer in result.layers.iter().take(last + 1) {
            for path in &layer.paths {
                let color = path_color(path.kind);
                let mut previous = None;
                for point in &path.points {
                    let world = glam::Vec3::new(point[0], path.z, point[1]);
                    let Some(screen) = overlay::project(&self.camera, aspect, rect, world) else {
                        previous = None;
                        continue;
                    };
                    if let Some(from) = previous {
                        painter.line_segment([from, screen], egui::Stroke::new(1.4_f32, color));
                    }
                    previous = Some(screen);
                }
            }
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Theme");
                for theme in ThemeId::ALL {
                    if ui
                        .selectable_label(self.theme == theme, theme.label())
                        .clicked()
                    {
                        self.theme = theme;
                        library::store_settings(theme.label(), self.mobile);
                    }
                }
                if ui.checkbox(&mut self.mobile, "Mobile mode").changed() {
                    library::store_settings(self.theme.label(), self.mobile);
                }
                ui.small("Mobile mode enlarges the handles and the buttons.");
                ui.separator();
                ui.label("Loaded filaments");
                ui.small("Import the filaments loaded in Bambu Studio. They appear as Currently Loaded at the top of the colour picker.");
                if ui.button(if self.loaded.is_empty() {
                    "Import from Bambu Studio"
                } else {
                    "Re-import from Bambu Studio"
                }).clicked()
                {
                    self.settings_import = true;
                    files::pick_file(self.incoming.clone(), ".3mf,.json,.bbscfg,.bbsflmt,.zip");
                }
                if !self.loaded.is_empty() && ui.button("Clear loaded filaments").clicked() {
                    self.loaded.clear();
                    library::store_filaments(&self.loaded);
                    self.notice = "Currently Loaded cleared.".into();
                }
                for filament in &self.loaded {
                    ui.horizontal(|ui| {
                        let color = printcaddy_core::Color::from_hex(
                            u32::from_str_radix(filament.color.trim_start_matches('#'), 16)
                                .unwrap_or(0x8A98A6),
                        );
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(color.r, color.g, color.b));
                        ui.label(format!(
                            "{} {} · {}",
                            filament.slot,
                            filament.color_name.as_deref().unwrap_or(&filament.color),
                            filament.name
                        ));
                    });
                }
            });
        self.show_settings = open;
    }

    fn open_home_shot(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            use std::sync::atomic::{AtomicBool, Ordering};
            static DONE: AtomicBool = AtomicBool::new(false);
            if DONE.swap(true, Ordering::Relaxed) {
                return;
            }
            let Some(window) = web_sys::window() else {
                return;
            };
            let Ok(search) = window.location().search() else {
                return;
            };
            if search.contains("shot=j3-tinkercad") {
                self.projects.clear();
                self.folders.clear();
                self.install_banner = true;
                self.show_home = true;
                self.show_tinkercad = true;
            } else if search.contains("shot=j3-svgtrace") {
                self.projects.clear();
                self.folders.clear();
                self.install_banner = true;
                self.show_home = true;
                self.show_trace = true;
            } else if search.contains("shot=home-designs") {
                self.folders = vec!["Parts".into()];
                self.projects = vec![
                    crate::library::SavedProject { id: 1, name: "Bracket".into(), body: "{}".into(), folder: Some("Parts".into()) },
                    crate::library::SavedProject { id: 2, name: "Clip".into(), body: "{}".into(), folder: None },
                ];
                self.open_folder = Some("Parts".into());
                self.projects.push(crate::library::SavedProject { id: 3, name: "Handle".into(), body: "{}".into(), folder: Some("Parts".into()) });
                self.show_home = true;
            } else if search.contains("shot=j3-home") || search.contains("shot=home") {
                self.projects.clear();
                self.folders.clear();
                self.open_folder = None;
                self.install_banner = true;
                self.show_home = true;
            }
        }
    }

    fn remember_current(&mut self) {
        if self.doc.objects().is_empty() {
            return;
        }
        let name = if self.project_name.trim().is_empty() {
            "Untitled".into()
        } else {
            self.project_name.clone()
        };
        self.current_saved = Some(library::save_or_update(
            &mut self.projects,
            self.current_saved,
            &name,
            &self.doc,
        ));
    }

    fn home_dashboard(&mut self, ctx: &egui::Context) {
        let mut create = false;
        let mut back = false;
        let mut import = false;
        let mut tinkercad = false;
        let mut trace = false;
        let mut backup = false;
        let mut restore = false;
        let mut open_id = None;
        let mut delete_id = None;
        let mut move_to: Option<(u64, Option<String>)> = None;
        let screen = ctx.screen_rect();
        let ink = egui::Color32::from_rgb(87, 63, 38);
        let title = egui::Color32::from_rgb(35, 26, 17);
        let muted = egui::Color32::from_rgb(150, 129, 106);
        let card = egui::Color32::from_rgb(252, 251, 248);
        let line = egui::Color32::from_rgb(237, 229, 215);
        let orange = egui::Color32::from_rgb(221, 121, 6);
        egui::Area::new(egui::Id::new("home-dashboard-fill"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_rgb(250, 247, 243));
            });
        egui::Area::new(egui::Id::new("home-dashboard"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.set_width(screen.width());
                ui.set_min_height(screen.height());
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgb(250, 247, 243))
                    .show(ui, |ui| {
                        let bar = ui.available_width().max(screen.width());
                        let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(bar, 64.0), egui::Sense::hover());
                        ui.painter().rect_filled(bar_rect, 0.0, egui::Color32::WHITE);
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bar_rect.shrink2(egui::vec2(16.0, 8.0))), |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new("PrintCaddy").size(23.0).strong().color(title));
                                    ui.label(egui::RichText::new("Easy 3D CAD for 3D printing").size(13.0).color(muted));
                                });
                                ui.add_space(24.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.home_query)
                                        .hint_text("Search designs")
                                        .desired_width(420.0),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.menu_button(lang_label(&self.lang), |ui| {
                                        for (code, label) in [("en", "English"), ("de", "Deutsch"), ("fr", "Français"), ("es", "Español")] {
                                            if ui.button(label).clicked() {
                                                self.lang = code.into();
                                            }
                                        }
                                    });
                                    let (lang_icon, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                                    draw_glyph(ui.painter(), lang_icon, "language", ink);
                                    ui.menu_button("System", |ui| {
                                        for theme in crate::theme::ThemeId::ALL {
                                            if ui.selectable_label(self.theme == theme, theme.label()).clicked() {
                                                self.theme = theme;
                                                library::store_settings(theme.label(), self.mobile);
                                            }
                                        }
                                    });
                                    let (theme_icon, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                                    draw_glyph(ui.painter(), theme_icon, "theme", ink);
                                });
                            });
                        });
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.set_width(screen.width());
                            ui.add_space(18.0);
                            ui.horizontal(|ui| {
                                ui.add_space(22.0);
                                ui.vertical(|ui| {
                                    ui.set_max_width((screen.width() - 64.0).max(280.0));
                                    if self.home_guide {
                                    egui::Frame::NONE
                                        .fill(egui::Color32::WHITE)
                                        .stroke(egui::Stroke::new(1.0, line))
                                        .corner_radius(10.0)
                                        .inner_margin(16.0)
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let (chev, chev_hit) = ui.allocate_exact_size(egui::vec2(18.0, 22.0), egui::Sense::click());
                                                draw_glyph(ui.painter(), chev, if self.home_welcome { "down" } else { "chevron" }, ink);
                                                if chev_hit.clicked() {
                                                    self.home_welcome = !self.home_welcome;
                                                }
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        egui::RichText::new("Welcome to PrintCaddy")
                                                            .size(17.0)
                                                            .strong()
                                                            .color(ink),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "A short guide, especially for people switching from Tinkercad",
                                                        )
                                                        .color(muted)
                                                        .size(13.0),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        let (mark, hit) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                                                        draw_glyph(ui.painter(), mark, "close", muted);
                                                        if hit.clicked() {
                                                            self.home_guide = false;
                                                        }
                                                    },
                                                );
                                            });
                                            if self.home_welcome {
                                                ui.add_space(6.0);
                                                ui.label("PrintCaddy is CAD for 3D printing, right in your browser. Free, no account, no installation.");
                                                ui.label(egui::RichText::new("Know Tinkercad?").strong().color(orange));
                                                ui.label("Drag shapes onto the workplane, group holes, align, and mirror. The controls are deliberately the same.");
                                                for (name, body) in [
                                                    ("Start a design", "\"Create new 3D design\" opens an empty workplane. An existing file goes through the tile next to it."),
                                                    ("Place shapes", "Drag a box, cylinder, text or any other shape from the shape library onto the workplane, then set size and position."),
                                                    ("Group in the cut-outs", "Every shape is either a solid or a cut-out. Grouping makes the cut-out remove material."),
                                                    ("Break the edges and export", "Chamfer and fillet work on the edges you click. When done, send it to the slicer as STL or 3MF."),
                                                ] {
                                                    ui.label(egui::RichText::new(name).strong().color(ink));
                                                    ui.label(body);
                                                }
                                            }
                                        });
                                    ui.add_space(16.0);
                                    }
                                    let tile_w = ((ui.available_width() - 32.0) / 5.0).clamp(168.0, 250.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        if home_tile(ui, "create", "Create new 3D design", tile_w) { create = true; }
                                        if home_tile(ui, "clock", "Continue workplane", tile_w) { back = true; }
                                        if home_tile(ui, "import", "Open a design or import geometry", tile_w) { import = true; }
                                        if home_tile(ui, "import", "Import from Tinkercad", tile_w) { tinkercad = true; }
                                        if home_tile(ui, "chart", "Image to SVG", tile_w) { trace = true; }
                                    });
                                    ui.add_space(12.0);
                                    if self.install_banner {
                                        egui::Frame::NONE
                                            .fill(egui::Color32::from_rgb(255, 241, 220))
                                            .stroke(egui::Stroke::new(2.0, egui::Color32::from_rgb(224, 138, 44)))
                                            .corner_radius(10.0)
                                            .inner_margin(14.0)
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let (badge, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                                                    ui.painter().rect_filled(badge, 8.0, orange);
                                                    draw_glyph(ui.painter(), badge.shrink(8.0), "download", Color32::WHITE);
                                                    ui.vertical(|ui| {
                                                        ui.set_width((ui.available_width() - 180.0).max(160.0));
                                                        ui.label(egui::RichText::new("Install PrintCaddy as an app").strong().size(15.0).color(egui::Color32::from_rgb(74, 47, 16)));
                                                        ui.label(egui::RichText::new("As an app, PrintCaddy starts faster, works without internet, has its own icon and window, and does not have to be loaded again each time. You lose nothing: your designs stay as they are, and PrintCaddy still tells you when a new version is out.").size(13.0).color(egui::Color32::from_rgb(90, 58, 24)));
                                                    });
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                                        let (mark, hit) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                                                        draw_glyph(ui.painter(), mark, "close", egui::Color32::from_rgb(120, 80, 40));
                                                        if hit.clicked() {
                                                            library::dismiss_install();
                                                            self.install_banner = false;
                                                        }
                                                        ui.vertical(|ui| {
                                                            ui.spacing_mut().item_spacing.y = 2.0;
                                                            let install = egui::Button::new(egui::RichText::new("Install now").color(Color32::WHITE).strong())
                                                                .fill(orange)
                                                                .corner_radius(8.0);
                                                            if ui.add(install).clicked() && !files::prompt_install() {
                                                                self.notice = "This browser has not offered to install the page. Chrome or Edge on https can.".into();
                                                            }
                                                            if ui.add(egui::Button::new("Not now").frame(false)).clicked() {
                                                                library::snooze_install(library::now_ms());
                                                                self.install_banner = false;
                                                            }
                                                        });
                                                    });
                                                });
                                            });
                                        ui.add_space(12.0);
                                    }
                                    ui.horizontal(|ui| {
                                        let count = self.projects.len();
                                        ui.label(egui::RichText::new(format!("Designs ({count})")).size(28.0).strong().color(egui::Color32::from_rgb(85, 60, 33)));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if icon_choice(ui, "list", self.home_list) { self.home_list = true; }
                                            if icon_choice(ui, "grid", !self.home_list) { self.home_list = false; }
                                            egui::ComboBox::from_id_salt("home-sort")
                                                .selected_text(if self.home_by_name { "Name" } else { "Recent" })
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut self.home_by_name, false, "Recent");
                                                    ui.selectable_value(&mut self.home_by_name, true, "Name");
                                                });
                                            let (sort_icon, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                                            draw_glyph(ui.painter(), sort_icon, "sort", ink);
                                            if text_icon_button(ui, "restore", "Restore backup").clicked() { restore = true; }
                                            if text_icon_button(ui, "archive", "Back up all").clicked() { backup = true; }
                                            if text_icon_button(ui, "folder", "New folder").clicked() { self.naming_folder = true; }
                                        });
                                    });
                                    if let Some(folder) = &self.open_folder {
                                        if ui.button(format!("Designs / {folder}")).clicked() {
                                            self.open_folder = None;
                                        }
                                    }
                                    if self.naming_folder {
                                        ui.horizontal(|ui| {
                                            ui.label("Folder name");
                                            ui.text_edit_singleline(&mut self.folder_draft);
                                            if ui.button("Create").clicked() {
                                                let name = self.folder_draft.trim().to_string();
                                                if !name.is_empty() && !self.folders.iter().any(|folder| folder == &name) {
                                                    self.folders.push(name);
                                                    library::store_folders(&self.folders);
                                                }
                                                self.folder_draft.clear();
                                                self.naming_folder = false;
                                            }
                                        });
                                    }
                                    ui.add_space(8.0);
                                    let mut listed = library::listed_projects(&self.projects, &self.home_query, self.home_by_name);
                                    listed.retain(|project| project.folder == self.open_folder);
                                    if self.open_folder.is_none() {
                                        ui.horizontal_wrapped(|ui| {
                                            for folder in self.folders.clone() {
                                                let count = self.projects.iter().filter(|project| project.folder.as_deref() == Some(folder.as_str())).count();
                                                egui::Frame::NONE.fill(card).stroke(egui::Stroke::new(1.0, line)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                                                    ui.set_width(190.0);
                                                    ui.label(egui::RichText::new("Folder").color(muted).size(12.0));
                                                    ui.label(egui::RichText::new(&folder).strong().color(ink));
                                                    ui.label(format!("{count} design{}", if count == 1 { "" } else { "s" }));
                                                    if ui.button("Open").clicked() {
                                                        self.open_folder = Some(folder.clone());
                                                    }
                                                });
                                            }
                                        });
                                    }
                                    if listed.is_empty() && self.open_folder.is_none() && self.folders.is_empty() {
                                        egui::Frame::NONE
                                            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(230, 220, 205)))
                                            .corner_radius(8.0)
                                            .inner_margin(28.0)
                                            .show(ui, |ui| {
                                                ui.set_min_width((screen.width() - 120.0).max(240.0));
                                                ui.vertical_centered(|ui| {
                                                    ui.label(egui::RichText::new("No designs yet").strong().size(16.0).color(ink));
                                                    ui.label("Create a 3D design and it will appear here.");
                                                });
                                            });
                                    } else if listed.is_empty() {
                                        ui.label("Nothing in this folder yet.");
                                    } else if self.home_list {
                                        for project in listed {
                                            ui.horizontal(|ui| {
                                                let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 28.0), egui::Sense::hover());
                                                ui.painter().rect_filled(rect, 4.0, egui::Color32::from_rgb(0x8A, 0x98, 0xA6));
                                                ui.label(egui::RichText::new(&project.name).strong().color(ink));
                                                if ui.button("Open").clicked() {
                                                    open_id = Some(project.id);
                                                }
                                                if ui.button("Delete").clicked() {
                                                    delete_id = Some(project.id);
                                                }
                                                egui::ComboBox::from_id_salt(("move", project.id))
                                                    .selected_text(project.folder.clone().unwrap_or_else(|| "Move".into()))
                                                    .show_ui(ui, |ui| {
                                                        if ui.button("Designs (no folder)").clicked() {
                                                            move_to = Some((project.id, None));
                                                        }
                                                        for folder in &self.folders {
                                                            if ui.button(folder).clicked() {
                                                                move_to = Some((project.id, Some(folder.clone())));
                                                            }
                                                        }
                                                    });
                                            });
                                        }
                                    } else {
                                        ui.horizontal_wrapped(|ui| {
                                            for project in listed {
                                                egui::Frame::NONE
                                                    .fill(card)
                                                    .stroke(egui::Stroke::new(1.0, line))
                                                    .corner_radius(8.0)
                                                    .inner_margin(10.0)
                                                    .show(ui, |ui| {
                                                        ui.set_width(190.0);
                                                        let (rect, _) = ui.allocate_exact_size(egui::vec2(190.0, 110.0), egui::Sense::hover());
                                                        ui.painter().rect_filled(rect, 6.0, egui::Color32::from_rgb(248, 245, 239));
                                                        ui.painter().rect_filled(
                                                            egui::Rect::from_center_size(rect.center(), egui::vec2(54.0, 40.0)),
                                                            4.0,
                                                            egui::Color32::from_rgb(0x8A, 0x98, 0xA6),
                                                        );
                                                        ui.label(egui::RichText::new(&project.name).strong().color(ink));
                                                        ui.horizontal(|ui| {
                                                            if ui.button("Open").clicked() {
                                                                open_id = Some(project.id);
                                                            }
                                                            if ui.button("Delete").clicked() {
                                                                delete_id = Some(project.id);
                                                            }
                                                        });
                                                        egui::ComboBox::from_id_salt(("move-card", project.id))
                                                            .selected_text("Move")
                                                            .show_ui(ui, |ui| {
                                                                if ui.button("Designs (no folder)").clicked() {
                                                                    move_to = Some((project.id, None));
                                                                }
                                                                for folder in &self.folders {
                                                                    if ui.button(folder).clicked() {
                                                                        move_to = Some((project.id, Some(folder.clone())));
                                                                    }
                                                                }
                                                            });
                                                    });
                                            }
                                        });
                                    }
                                    ui.add_space(28.0);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("User guide").color(ink).size(14.0));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(egui::RichText::new("v1").color(ink).size(14.0));
                                            ui.label(egui::RichText::new("·").color(muted));
                                            if ui.link("What is new?").clicked() {
                                                self.show_home = false;
                                                self.show_updates = true;
                                            }
                                            ui.label(egui::RichText::new("·").color(muted));
                                            ui.label(egui::RichText::new("Source code & license (MIT)").color(ink).size(14.0));
                                        });
                                    });
                                    ui.add_space(8.0);
                                    ui.label(egui::RichText::new("Tinkercad is a trademark of Autodesk, Inc. PrintCaddy is an independent project and is not affiliated with, endorsed or sponsored by Autodesk.").size(12.0).color(muted));
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("PrintCaddy — this Rust port. The live site is based on layerling by hermedia, licensed under the GNU AGPL-3.0.").size(12.0).color(muted));
                                    ui.add_space(10.0);
                                    if ui.button("Check for updates").clicked() {
                                        self.show_home = false;
                                        self.show_updates = true;
                                    }
                                });
                            });
                            ui.add_space(28.0);
                        });
                    });
            });
        if create {
            self.doc = printcaddy_core::Document::new();
            self.history = History::default();
            self.project_name = "Untitled".into();
            self.current_saved = None;
            self.show_home = false;
            self.notice = "New design. The workplane is empty.".into();
        }
        if back {
            self.show_home = false;
        }
        if import {
            self.show_home = false;
            self.show_import = true;
        }
        if tinkercad {
            self.show_tinkercad = true;
        }
        if trace {
            self.show_trace = true;
        }
        if backup {
            let bytes = library::pack_design_backup(&self.projects, &self.folders);
            files::download_named("printcaddy-backup.zip", "application/zip", &bytes);
            self.notice = "Backed up every design in this browser.".into();
        }
        if restore {
            files::pick_file(self.incoming.clone(), ".zip,application/zip");
        }
        if let Some(id) = open_id {
            match library::open_saved(&self.projects, id) {
                Ok(doc) => {
                    let name = self
                        .projects
                        .iter()
                        .find(|project| project.id == id)
                        .map(|project| project.name.clone())
                        .unwrap_or_else(|| "Design".into());
                    self.doc = doc;
                    self.history = History::default();
                    self.project_name = name.clone();
                    self.current_saved = Some(id);
                    self.show_home = false;
                    self.notice = format!("Opened {name}.");
                }
                Err(err) => self.notice = err.to_string(),
            }
        }
        if let Some(id) = delete_id {
            self.projects.retain(|project| project.id != id);
            if self.current_saved == Some(id) {
                self.current_saved = None;
            }
            library::store(&self.projects);
            self.notice = "Deleted the design.".into();
        }
        if let Some((id, folder)) = move_to {
            if let Some(project) = self.projects.iter_mut().find(|project| project.id == id) {
                project.folder = folder;
            }
            library::store(&self.projects);
        }
        let signed = self.drive_text.starts_with("Signed in");
        egui::Area::new(egui::Id::new("google-chip"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(screen.right() - 248.0, screen.bottom() - 52.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::WHITE)
                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(220, 214, 206)))
                    .corner_radius(20.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 4.0, egui::Color32::from_rgb(160, 160, 160));
                            ui.label(if signed { "Signed in" } else { "Not signed in" });
                            let sign = egui::Button::new(egui::RichText::new("Sign in with Google").color(Color32::WHITE).size(13.0))
                                .fill(egui::Color32::from_rgb(26, 115, 232))
                                .corner_radius(6.0);
                            if ui.add(sign).clicked() {
                                drive::sign_in(self.drive_note.clone());
                            }
                        });
                    });
            });
        if self.show_tinkercad {
            egui::Window::new("Import from Tinkercad")
                .order(egui::Order::Tooltip)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -40.0))
                .collapsible(false)
                .resizable(false)
                .min_width(480.0)
                .show(ctx, |ui| {
                ui.label(egui::RichText::new("Easiest way").strong());
                ui.label("1. In Tinkercad, click Export, then .STL. A file is saved.");
                ui.label("2. Choose that file below. Each object comes in as its own piece, in #8A98A6. Holes stay holes when the file says so.");
                ui.label("A bookmark .json (tinkercad-evaluated-world-v1) is converted here. STL, OBJ, SVG and 3MF use the same importer as Open.");
                if ui.button("Choose file…").clicked() {
                    self.awaiting_tinkercad = true;
                    files::pick_file(self.incoming.clone(), ".json,.stl,.obj,.svg,.3mf,.zip");
                }
                if ui.button("Close").clicked() {
                    self.show_tinkercad = false;
                }
            });
        }
        if self.show_trace {
            egui::Window::new("Image to SVG")
                .order(egui::Order::Tooltip)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -20.0))
                .collapsible(false)
                .resizable(false)
                .min_width(420.0)
                .show(ctx, |ui| {
                ui.label("Choose a picture to start. Logos, drawings and clear photos with good contrast work best.");
                ui.label("One colour outline is the default. The picture becomes an SVG outline and is added as a shape.");
                ui.horizontal(|ui| {
                    ui.label("Style");
                    ui.label(if self.trace_invert { "Inverted" } else { "One colour outline" });
                });
                let mut threshold = self.trace_threshold as i32;
                if ui.add(egui::Slider::new(&mut threshold, 0..=255).text("Threshold")).changed() {
                    self.trace_threshold = threshold as u8;
                    self.trace_auto = false;
                }
                if ui.checkbox(&mut self.trace_invert, "Invert").changed() {}
                let mut detail = self.trace_detail as i32;
                if ui.add(egui::Slider::new(&mut detail, 1..=5).text("Detail")).changed() {
                    self.trace_detail = detail as u8;
                }
                let mut specks = self.trace_specks as i32;
                if ui.add(egui::Slider::new(&mut specks, 0..=40).text("Specks")).changed() {
                    self.trace_specks = specks as u32;
                }
                ui.add(egui::Slider::new(&mut self.trace_width, 10.0..=300.0).text("Width mm"));
                ui.label("Threshold starts at 128 and switches to the picture's own cut when you choose a file, unless you have moved the slider.");
                if ui.button("Choose a picture…").clicked() {
                    self.awaiting_trace = true;
                    files::pick_file(self.incoming.clone(), ".png,.jpg,.jpeg,image/png,image/jpeg");
                }
                if ui.button("Close").clicked() {
                    self.show_trace = false;
                }
            });
        }
    }

    fn projects_window(&mut self, ctx: &egui::Context) {
        if !self.show_projects {
            return;
        }
        let mut open = true;
        let mut save = false;
        let mut export = false;
        let mut import = false;
        let mut open_id = None;
        let mut delete_id = None;
        let mut rename_id = None;
        egui::Window::new("Projects")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut self.project_name);
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    export = ui.button("Export file").clicked();
                    import = ui.button("Import file").clicked();
                });
                ui.separator();
                ui.label("In this browser");
                let projects = self.projects.clone();
                for project in projects {
                    ui.horizontal(|ui| {
                        ui.label(project.name.clone());
                        if ui.button("Open").clicked() {
                            open_id = Some(project.id);
                        }
                        if ui.button("Rename").clicked() {
                            rename_id = Some(project.id);
                        }
                        if ui.button("Delete").clicked() {
                            delete_id = Some(project.id);
                        }
                    });
                }
                ui.separator();
                ui.label(&self.drive_text);
                ui.horizontal(|ui| {
                    if ui.button("Save to Drive").clicked() {
                        drive::save(
                            self.project_name.clone(),
                            printcaddy_core::document_to_json(&self.doc),
                            self.drive_note.clone(),
                        );
                        self.drive_text = "Signing in to Google Drive…".into();
                    }
                    if ui.button("Open from Drive").clicked() {
                        drive::open_latest(self.drive_note.clone(), self.drive_file.clone());
                        self.drive_text = "Signing in to Google Drive…".into();
                    }
                });
                ui.small("Uses the TypeScript site's existing Google client. If Google refuses this site, that client must allow https://rrkennedy69.github.io as a JavaScript origin.");
            });
        if save {
            let id = library::save_current(&mut self.projects, &self.project_name, &self.doc);
            self.notice = format!("Saved {} ({id})", self.project_name);
        }
        if let Some(id) = open_id {
            match library::open_saved(&self.projects, id) {
                Ok(doc) => {
                    let name = self
                        .projects
                        .iter()
                        .find(|project| project.id == id)
                        .map(|project| project.name.clone())
                        .unwrap_or_else(|| "Project".into());
                    self.doc = doc;
                    self.history = History::default();
                    self.project_name = name.clone();
                    self.notice = format!("Opened {name}. Undo starts empty.");
                }
                Err(err) => self.notice = err.to_string(),
            }
        }
        if let Some(id) = rename_id {
            if let Some(project) = self.projects.iter_mut().find(|project| project.id == id) {
                project.name = self.project_name.clone();
            }
            library::store(&self.projects);
            self.notice = format!("Renamed to {}", self.project_name);
        }
        if let Some(id) = delete_id {
            self.projects.retain(|project| project.id != id);
            library::store(&self.projects);
            self.notice = "Deleted the saved project.".into();
        }
        if export {
            let name = format!("{}.printcaddy.json", self.project_name.replace(' ', "-"));
            files::download_text(&name, &printcaddy_core::document_to_json(&self.doc));
            self.notice = "Exported the project file.".into();
        }
        if import {
            files::pick_text(self.project_in.clone());
        }
        self.show_projects = open;
    }

    fn updates_window(&mut self, ctx: &egui::Context) {
        if !self.show_updates {
            return;
        }
        let mut open = true;
        let mut reload = false;
        egui::Window::new("Check for updates")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(&self.update_text);
                if ui.button("Check now").clicked() {
                    self.start_update_check();
                }
                if self.update_newer && ui.button("Reload").clicked() {
                    reload = true;
                }
            });
        if reload {
            reload_page();
        }
        self.show_updates = open;
    }

    fn start_update_check(&mut self) {
        self.update_text = "Checking the published page…".into();
        self.update_newer = false;
        let slot = self.update_slot.clone();
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            *slot.borrow_mut() = Some(fetch_update_report().await);
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            *slot.borrow_mut() = Some("CURRENT This check runs in the browser.".into());
        }
    }

    fn take_project(&mut self) {
        let Some((name, text)) = self.project_in.borrow_mut().take() else {
            return;
        };
        match printcaddy_core::document_from_json(&text) {
            Ok(doc) => {
                self.doc = doc;
                self.history = History::default();
                self.project_name = name
                    .trim_end_matches(".printcaddy.json")
                    .trim_end_matches(".json")
                    .to_string();
                self.notice = format!("Imported {name}. Undo starts empty.");
            }
            Err(err) => self.notice = err.to_string(),
        }
    }

    fn take_drive(&mut self) {
        if let Some(text) = self.drive_note.borrow_mut().take() {
            self.drive_text = text;
        }
        if let Some(body) = self.drive_file.borrow_mut().take() {
            match printcaddy_core::document_from_json(&body) {
                Ok(doc) => {
                    self.doc = doc;
                    self.history = History::default();
                    self.notice = "Opened the project from Google Drive. Undo starts empty.".into();
                }
                Err(err) => self.drive_text = err.to_string(),
            }
        }
        if let Some(report) = self.update_slot.borrow_mut().take() {
            self.update_newer = report.starts_with("NEWER");
            self.update_text = report
                .trim_start_matches("NEWER ")
                .trim_start_matches("CURRENT ")
                .to_string();
            self.notice = self.update_text.clone();
        }
    }
}

struct LibraryItem {
    label: &'static str,
    icon: &'static str,
    shape: Option<Shape>,
    sketch: bool,
}

fn library_items() -> &'static [LibraryItem] {
    &[
        LibraryItem { label: "Box", icon: "box", shape: Some(Shape::Box), sketch: false },
        LibraryItem { label: "Rounded Box", icon: "roundedBox", shape: Some(Shape::RoundedBox), sketch: false },
        LibraryItem { label: "Sketch", icon: "sketch", shape: None, sketch: true },
        LibraryItem { label: "Cylinder", icon: "cylinder", shape: Some(Shape::Cylinder), sketch: false },
        LibraryItem { label: "Capsule", icon: "slot", shape: Some(Shape::Capsule), sketch: false },
        LibraryItem { label: "Ellipse", icon: "ellipse", shape: Some(Shape::Ellipse), sketch: false },
        LibraryItem { label: "Polygon", icon: "polygon", shape: Some(Shape::Polygon), sketch: false },
        LibraryItem { label: "Sphere", icon: "sphere", shape: Some(Shape::Sphere), sketch: false },
        LibraryItem { label: "Cone", icon: "cone", shape: Some(Shape::Cone), sketch: false },
        LibraryItem { label: "Pyramid", icon: "pyramid", shape: Some(Shape::Pyramid), sketch: false },
        LibraryItem { label: "Wedge", icon: "wedge", shape: Some(Shape::Wedge), sketch: false },
        LibraryItem { label: "Round Roof", icon: "round-roof", shape: Some(Shape::RoundRoof), sketch: false },
        LibraryItem { label: "Half Sphere", icon: "half-sphere", shape: Some(Shape::HalfSphere), sketch: false },
        LibraryItem { label: "Paraboloid", icon: "paraboloid", shape: Some(Shape::Paraboloid), sketch: false },
        LibraryItem { label: "Torus", icon: "torus", shape: Some(Shape::Torus), sketch: false },
        LibraryItem { label: "Loft", icon: "loft", shape: None, sketch: false },
        LibraryItem { label: "Vase", icon: "vase", shape: None, sketch: false },
        LibraryItem { label: "Tube", icon: "tube", shape: Some(Shape::Tube), sketch: false },
        LibraryItem { label: "Bent Tube", icon: "bentTube", shape: None, sketch: false },
        LibraryItem { label: "Counterbore", icon: "counterbore", shape: None, sketch: false },
        LibraryItem { label: "Countersink", icon: "countersink", shape: None, sketch: false },
        LibraryItem { label: "Teardrop hole", icon: "teardrop", shape: None, sketch: false },
        LibraryItem { label: "Text", icon: "text", shape: Some(Shape::Text), sketch: false },
        LibraryItem { label: "Name tag", icon: "nameTag", shape: Some(Shape::NameTag), sketch: false },
        LibraryItem { label: "Icon tag", icon: "iconTag", shape: None, sketch: false },
        LibraryItem { label: "QR code", icon: "qrCode", shape: None, sketch: false },
        LibraryItem { label: "Thread", icon: "thread", shape: None, sketch: false },
        LibraryItem { label: "Screw", icon: "thread", shape: None, sketch: false },
        LibraryItem { label: "Nut", icon: "thread", shape: None, sketch: false },
        LibraryItem { label: "Spring", icon: "spring", shape: None, sketch: false },
        LibraryItem { label: "Gridfinity", icon: "gridfinity", shape: None, sketch: false },
        LibraryItem { label: "Gear", icon: "gear", shape: None, sketch: false },
        LibraryItem { label: "Knurl", icon: "knurl", shape: None, sketch: false },
        LibraryItem { label: "Hinge", icon: "hinge", shape: None, sketch: false },
        LibraryItem { label: "Dovetail", icon: "dovetail", shape: None, sketch: false },
        LibraryItem { label: "Star", icon: "star", shape: Some(Shape::Star), sketch: false },
        LibraryItem { label: "Heart", icon: "heart", shape: Some(Shape::Heart), sketch: false },
        LibraryItem { label: "Crescent", icon: "crescent", shape: None, sketch: false },
        LibraryItem { label: "Ruler", icon: "ruler", shape: None, sketch: false },
    ]
}

enum HeaderIcon {
    Help,
    Lock { closed: bool },
    Eye { off: bool },
}

/// Live inspector header icons: 26 px, ink `#8c735d`, orange when the state is on.
fn header_icon(ui: &mut egui::Ui, tip: &str, active: bool, icon: HeaderIcon) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 6.0, Color32::from_rgb(233, 224, 211));
    }
    let ink = if active {
        Color32::from_rgb(211, 113, 12)
    } else if response.hovered() {
        Color32::from_rgb(59, 40, 23)
    } else if matches!(icon, HeaderIcon::Help) {
        Color32::from_rgba_unmultiplied(140, 115, 93, 153)
    } else {
        Color32::from_rgb(140, 115, 93)
    };
    paint_header_icon(ui.painter(), rect.center(), ink, icon);
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip)
    }
}

fn paint_header_icon(painter: &egui::Painter, center: Pos2, ink: Color32, icon: HeaderIcon) {
    let stroke = egui::Stroke::new(1.4_f32, ink);
    match icon {
        HeaderIcon::Help => {
            painter.circle_stroke(center, 8.0, stroke);
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(13.0),
                ink,
            );
        }
        HeaderIcon::Lock { closed } => {
            let body = egui::Rect::from_center_size(center + egui::vec2(0.0, 3.2), egui::vec2(12.0, 8.4));
            painter.rect_stroke(body, 1.4, stroke, egui::StrokeKind::Inside);
            let mut shackle = Vec::new();
            let steps = if closed { 8 } else { 6 };
            for step in 0..=steps {
                let t = std::f32::consts::PI + step as f32 / 8.0 * std::f32::consts::PI;
                let lift = if closed { 0.0 } else { -2.4 };
                let shift = if closed { 0.0 } else { -1.2 };
                shackle.push(
                    center + egui::vec2(t.cos() * 4.4 + shift, -t.sin() * 4.4 + lift - 1.4),
                );
            }
            painter.add(egui::Shape::line(shackle, stroke));
        }
        HeaderIcon::Eye { off } => {
            let mut lid = Vec::new();
            for step in 0..=18 {
                let t = step as f32 / 18.0 * std::f32::consts::TAU;
                lid.push(center + egui::vec2(t.cos() * 8.4, t.sin() * 5.0));
            }
            painter.add(egui::Shape::closed_line(lid, stroke));
            painter.circle_filled(center, 2.1, ink);
            if off {
                painter.line_segment(
                    [center + egui::vec2(-7.4, 5.4), center + egui::vec2(7.4, -5.4)],
                    stroke,
                );
            }
        }
    }
}

fn state_card(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(255, 255, 255))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::from(egui::vec2(18.0, 16.0)))
        .show(ui, body);
    ui.add_space(10.0);
}

fn section_card(ui: &mut egui::Ui, title: &str, open: &mut bool, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(255, 255, 255))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(14, 0))
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 47.0), Sense::click());
            if response.clicked() {
                *open = !*open;
            }
            let ink = if response.hovered() {
                Color32::from_rgb(195, 115, 31)
            } else {
                Color32::from_rgb(93, 71, 49)
            };
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(18.0),
                ink,
            );
            let tip = rect.right_center() - egui::vec2(6.0, 0.0);
            let dy = if *open { -1.0 } else { 1.0 };
            ui.painter().line_segment(
                [tip + egui::vec2(-5.0, -2.0 * dy), tip + egui::vec2(0.0, 3.0 * dy)],
                egui::Stroke::new(1.6_f32, ink),
            );
            ui.painter().line_segment(
                [tip + egui::vec2(0.0, 3.0 * dy), tip + egui::vec2(5.0, -2.0 * dy)],
                egui::Stroke::new(1.6_f32, ink),
            );
            if *open {
                body(ui);
                ui.add_space(14.0);
            }
        });
    ui.add_space(10.0);
}

fn mode_tile(
    ui: &mut egui::Ui,
    color: printcaddy_core::Color,
    title: &str,
    key: &str,
    on: bool,
    hole: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 96.0), Sense::click());
    let swatch = egui::Rect::from_center_size(rect.center() - egui::vec2(0.0, 12.0), egui::vec2(64.0, 64.0));
    if on {
        ui.painter().rect_stroke(
            swatch,
            10.0,
            egui::Stroke::new(4.0_f32, Color32::from_rgb(247, 160, 70)),
            egui::StrokeKind::Inside,
        );
    }
    let inner = swatch.shrink(4.0);
    ui.painter().rect_filled(inner, 8.0, Color32::WHITE);
    let face = inner.shrink(4.0);
    if hole {
        let painter = ui.painter().with_clip_rect(face);
        painter.rect_filled(face, 6.0, Color32::from_rgb(222, 222, 222));
        let dark = egui::Stroke::new(7.0_f32, Color32::from_rgb(184, 184, 184));
        let mut offset = -face.height();
        while offset < face.width() + face.height() {
            painter.line_segment(
                [
                    egui::pos2(face.left() + offset, face.top()),
                    egui::pos2(face.left() + offset + face.height(), face.bottom()),
                ],
                dark,
            );
            offset += 14.0;
        }
    } else {
        ui.painter()
            .rect_filled(face, 6.0, Color32::from_rgb(color.r, color.g, color.b));
    }
    ui.painter().text(
        egui::pos2(rect.center().x, swatch.bottom() + 14.0),
        egui::Align2::CENTER_CENTER,
        format!("{title} {key}"),
        egui::FontId::proportional(14.0),
        if on {
            Color32::from_rgb(247, 161, 70)
        } else {
            Color32::from_rgb(116, 97, 78)
        },
    );
    response
}

fn value_box(ui: &mut egui::Ui, value: &mut f32, unit: &str, decimals: usize, range: std::ops::RangeInclusive<f32>) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(108.0, 31.0), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, Color32::WHITE);
    ui.painter().rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0_f32, Color32::from_rgb(216, 201, 186)),
        egui::StrokeKind::Inside,
    );
    let mut changed = false;
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect.shrink(4.0)), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                egui::RichText::new(unit)
                    .size(11.0)
                    .color(Color32::from_rgb(129, 111, 93)),
            );
            ui.visuals_mut().widgets.inactive.bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().widgets.hovered.bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().widgets.active.bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
            ui.visuals_mut().widgets.hovered.bg_stroke = egui::Stroke::NONE;
            ui.visuals_mut().widgets.active.bg_stroke = egui::Stroke::NONE;
            changed = ui
                .add(
                    egui::DragValue::new(value)
                        .speed(0.1)
                        .fixed_decimals(decimals)
                        .range(range),
                )
                .changed();
        });
    });
    changed
}

fn track_slider(ui: &mut egui::Ui, value: &mut f32, min: f32, max: f32) -> bool {
    let before = *value;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::click_and_drag());
    let span = (max - min).max(0.001);
    if let Some(pointer) = response.interact_pointer_pos() {
        if response.dragged() || response.clicked() {
            let t = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            *value = min + t * span;
        }
    }
    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let track = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 5.0));
    ui.painter()
        .rect_filled(track, 99.0, Color32::from_rgb(232, 227, 218));
    let fill = egui::Rect::from_min_max(
        track.left_top(),
        egui::pos2(track.left() + track.width() * t, track.bottom()),
    );
    ui.painter()
        .rect_filled(fill, 99.0, Color32::from_rgb(210, 112, 9));
    let thumb = egui::pos2(track.left() + track.width() * t, track.center().y);
    ui.painter().circle_filled(thumb, 8.5, Color32::WHITE);
    ui.painter().circle_stroke(
        thumb,
        7.2,
        egui::Stroke::new(2.0_f32, Color32::from_rgb(210, 112, 9)),
    );
    (*value - before).abs() > 1e-4
}

fn dim_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    unit: &str,
    decimals: usize,
    _orange: Color32,
) -> bool {
    let before = *value;
    let mut changed = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(14.0).color(Color32::from_rgb(93, 71, 49)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let max = if unit == "in" { 8.0 } else { 400.0 };
            changed = value_box(ui, value, unit, decimals, 0.01..=max);
        });
    });
    let max = if unit == "in" { 8.0 } else { 200.0 };
    track_slider(ui, value, 0.0, max);
    (*value - before).abs() > 1e-4
}

fn value_row(ui: &mut egui::Ui, label: &str, value: &mut f32, unit: &str, decimals: usize) -> bool {
    ui.add_space(6.0);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(14.0).color(Color32::from_rgb(93, 71, 49)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = value_box(ui, value, unit, decimals, -4000.0..=4000.0);
        });
    });
    changed
}

fn shape_icon_key(shape: Shape) -> &'static str {
    match shape {
        Shape::Box => "box",
        Shape::RoundedBox => "roundedBox",
        Shape::Cylinder => "cylinder",
        Shape::Capsule => "slot",
        Shape::Ellipse => "ellipse",
        Shape::Polygon => "polygon",
        Shape::Sphere => "sphere",
        Shape::Cone => "cone",
        Shape::Pyramid => "pyramid",
        Shape::Wedge => "wedge",
        Shape::RoundRoof => "round-roof",
        Shape::HalfSphere => "half-sphere",
        Shape::Paraboloid => "paraboloid",
        Shape::Torus => "torus",
        Shape::Tube => "tube",
        Shape::Star => "star",
        Shape::Heart => "heart",
        Shape::Text => "text",
        Shape::NameTag => "nameTag",
    }
}

fn lang_label(code: &str) -> &'static str {
    match code {
        "de" => "DE",
        "fr" => "FR",
        "es" => "ES",
        _ => "EN",
    }
}

fn key_name(key: egui::Key) -> &'static str {
    key.name()
}

fn number(ui: &mut egui::Ui, label: &str, value: &mut f32) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).speed(0.1).fixed_decimals(2))
    })
    .inner
    .changed()
}

fn midpoint(a: Pos2, b: Pos2) -> Pos2 {
    Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

fn touch_key(id: egui::TouchId) -> u64 {
    id.0
}

fn reload_page() {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            if let Ok(path) = window.location().pathname() {
                let fresh = js_sys::Date::now();
                let _ = window.location().set_href(&format!("{path}?fresh={fresh}"));
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn fetch_update_report() -> String {
    use printcaddy_core::compare_builds;
    use printcaddy_core::UpdateReport;
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return "CURRENT The browser window is missing.".into();
    };
    let current = window
        .document()
        .and_then(|document| document.document_element())
        .map(|element| element.inner_html())
        .unwrap_or_default();
    let url = format!(
        "https://rrkennedy69.github.io/printcaddy-rs/index.html?fresh={}",
        js_sys::Date::now()
    );
    let init = web_sys::RequestInit::new();
    init.set_cache(web_sys::RequestCache::NoStore);
    let request = match web_sys::Request::new_with_str_and_init(&url, &init) {
        Ok(request) => request,
        Err(_) => return "CURRENT Could not ask the published page.".into(),
    };
    let response =
        match wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request)).await {
            Ok(response) => response,
            Err(_) => return "CURRENT Could not reach the published page.".into(),
        };
    let Ok(response) = response.dyn_into::<web_sys::Response>() else {
        return "CURRENT Could not read the published page.".into();
    };
    if !response.ok() {
        return format!(
            "CURRENT The published page returned HTTP {}.",
            response.status()
        );
    }
    let Ok(text_promise) = response.text() else {
        return "CURRENT Could not read the published page.".into();
    };
    let Ok(text) = wasm_bindgen_futures::JsFuture::from(text_promise).await else {
        return "CURRENT Could not read the published page.".into();
    };
    let remote = text.as_string().unwrap_or_default();
    match compare_builds(&current, &remote) {
        UpdateReport::Current => "CURRENT This is the current build.".into(),
        UpdateReport::Newer { remote, .. } => {
            format!("NEWER A newer build is published ({remote}).")
        }
        UpdateReport::Unknown => "CURRENT The published page did not name a build.".into(),
    }
}

fn ray_onto_plane(ray: Ray, origin: glam::Vec3, normal: glam::Vec3) -> Option<glam::Vec3> {
    let normal = normal.normalize_or_zero();
    if normal.length_squared() < 1e-8 {
        return None;
    }
    let denom = ray.direction.dot(normal);
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = (origin - ray.origin).dot(normal) / denom;
    if t < 0.0 {
        return None;
    }
    Some(ray.origin + ray.direction * t)
}

fn format_duration(seconds: f32) -> String {
    let total = seconds.round().max(0.0) as u32;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    if hours > 0 {
        format!("{hours} h {minutes} min")
    } else {
        format!("{minutes} min")
    }
}

fn path_color(kind: PathKind) -> Color32 {
    let rgb = match kind {
        PathKind::OuterWall => [237, 115, 33],
        PathKind::InnerWall => [242, 191, 51],
        PathKind::Skin => [217, 64, 77],
        PathKind::Infill => [166, 77, 191],
        PathKind::Skirt => [102, 153, 230],
    };
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn colour_from_hex(text: &str) -> printcaddy_core::Color {
    let hex = text.trim().trim_start_matches('#');
    let hex = &hex[..hex.len().min(6)];
    u32::from_str_radix(hex, 16)
        .map(printcaddy_core::Color::from_hex)
        .unwrap_or(DEFAULT_MODEL_COLOR)
}

fn home_tile(ui: &mut egui::Ui, kind: &str, label: &str, width: f32) -> bool {
    let ink = Color32::from_rgb(86, 62, 37);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 88.0), Sense::click());
    let fill = if response.hovered() {
        Color32::from_rgb(255, 250, 244)
    } else {
        Color32::from_rgb(252, 251, 248)
    };
    let border = if response.hovered() {
        Color32::from_rgb(243, 164, 82)
    } else {
        Color32::from_rgb(237, 229, 215)
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().rect_stroke(rect, 8.0, egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    if kind == "create" {
        let square = Rect::from_min_size(rect.min + egui::vec2(14.0, 22.0), egui::vec2(44.0, 44.0));
        ui.painter().rect_filled(square, 8.0, Color32::from_rgb(221, 121, 6));
        draw_glyph(ui.painter(), square.shrink(12.0), "plus", Color32::WHITE);
        let galley = ui.painter().layout(
            label.to_string(),
            egui::FontId::new(16.0, egui::FontFamily::Proportional),
            ink,
            (rect.right() - square.right() - 20.0).max(70.0),
        );
        ui.painter().galley(square.right_top() + egui::vec2(12.0, 6.0), galley, ink);
    } else {
        let icon = Rect::from_min_size(rect.min + egui::vec2(16.0, 28.0), egui::vec2(28.0, 28.0));
        draw_glyph(ui.painter(), icon, kind, ink);
        let galley = ui.painter().layout(
            label.to_string(),
            egui::FontId::new(16.0, egui::FontFamily::Proportional),
            ink,
            (rect.right() - icon.right() - 18.0).max(70.0),
        );
        ui.painter().galley(icon.right_top() + egui::vec2(12.0, -4.0), galley, ink);
    }
    response.clicked()
}

fn text_icon_button(ui: &mut egui::Ui, kind: &str, label: &str) -> egui::Response {
    let ink = Color32::from_rgb(86, 62, 37);
    let line = Color32::from_rgb(220, 210, 196);
    let width = 18.0 + 8.0 + label.len() as f32 * 7.2;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width.max(96.0), 32.0), Sense::click());
    ui.painter().rect_filled(rect, 8.0, Color32::WHITE);
    ui.painter().rect_stroke(rect, 8.0, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
    let icon = Rect::from_min_size(rect.min + egui::vec2(8.0, 7.0), egui::vec2(18.0, 18.0));
    draw_glyph(ui.painter(), icon, kind, ink);
    ui.painter().text(
        icon.right_center() + egui::vec2(6.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        ink,
    );
    response
}

fn icon_choice(ui: &mut egui::Ui, kind: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::click());
    let fill = if on { Color32::from_rgb(55, 42, 30) } else { Color32::WHITE };
    let ink = if on { Color32::WHITE } else { Color32::from_rgb(86, 62, 37) };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().rect_stroke(rect, 8.0, egui::Stroke::new(1.0, Color32::from_rgb(220, 210, 196)), egui::StrokeKind::Inside);
    draw_glyph(ui.painter(), rect.shrink(8.0), kind, ink);
    response.clicked()
}

fn draw_glyph(painter: &egui::Painter, rect: Rect, kind: &str, color: Color32) {
    let stroke = egui::Stroke::new(1.8, color);
    let c = rect.center();
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], stroke);
    match kind {
        "plus" | "create" => {
            line(Pos2::new(rect.left(), c.y), Pos2::new(rect.right(), c.y));
            line(Pos2::new(c.x, rect.top()), Pos2::new(c.x, rect.bottom()));
        }
        "clock" => {
            painter.circle_stroke(c, rect.width() * 0.42, stroke);
            line(c, Pos2::new(c.x, rect.top() + rect.height() * 0.22));
            line(c, Pos2::new(rect.right() - rect.width() * 0.22, c.y));
        }
        "import" => {
            let box_top = rect.top() + rect.height() * 0.38;
            line(Pos2::new(rect.left(), box_top), Pos2::new(rect.left(), rect.bottom()));
            line(Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom()));
            line(Pos2::new(rect.right(), rect.bottom()), Pos2::new(rect.right(), box_top));
            line(Pos2::new(rect.left(), box_top), Pos2::new(rect.left() + rect.width() * 0.22, box_top));
            line(Pos2::new(rect.right() - rect.width() * 0.22, box_top), Pos2::new(rect.right(), box_top));
            line(Pos2::new(c.x, rect.top()), Pos2::new(c.x, box_top + 2.0));
            line(Pos2::new(c.x - 4.0, box_top - 2.0), Pos2::new(c.x, box_top + 2.0));
            line(Pos2::new(c.x + 4.0, box_top - 2.0), Pos2::new(c.x, box_top + 2.0));
        }
        "chart" => {
            line(Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom()));
            line(Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.left(), rect.top()));
            painter.line(
                vec![
                    Pos2::new(rect.left() + 2.0, rect.bottom() - 4.0),
                    Pos2::new(rect.left() + rect.width() * 0.4, c.y),
                    Pos2::new(rect.right() - 2.0, rect.top() + 3.0),
                ],
                stroke,
            );
        }
        "folder" => {
            line(Pos2::new(rect.left(), rect.top() + 6.0), Pos2::new(rect.left() + rect.width() * 0.42, rect.top() + 6.0));
            line(Pos2::new(rect.left() + rect.width() * 0.42, rect.top() + 6.0), Pos2::new(rect.left() + rect.width() * 0.55, rect.top()));
            line(Pos2::new(rect.left() + rect.width() * 0.55, rect.top()), Pos2::new(rect.right(), rect.top()));
            line(Pos2::new(rect.right(), rect.top()), Pos2::new(rect.right(), rect.bottom()));
            line(Pos2::new(rect.right(), rect.bottom()), Pos2::new(rect.left(), rect.bottom()));
            line(Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.left(), rect.top() + 6.0));
            line(Pos2::new(c.x, rect.top() + 4.0), Pos2::new(c.x, rect.bottom() - 4.0));
            line(Pos2::new(c.x - 3.0, rect.center().y - 1.0), Pos2::new(c.x + 3.0, rect.center().y - 1.0));
        }
        "archive" => {
            line(rect.left_top(), rect.right_top());
            line(rect.right_top(), rect.right_bottom());
            line(rect.right_bottom(), rect.left_bottom());
            line(rect.left_bottom(), rect.left_top());
            line(Pos2::new(rect.left(), c.y), Pos2::new(rect.right(), c.y));
        }
        "restore" => {
            line(rect.left_bottom(), rect.right_bottom());
            line(rect.left_bottom(), Pos2::new(rect.left(), c.y));
            line(rect.right_bottom(), Pos2::new(rect.right(), c.y));
            line(Pos2::new(c.x, rect.top()), Pos2::new(c.x, rect.bottom() - 3.0));
            line(Pos2::new(c.x - 4.0, rect.top() + 4.0), Pos2::new(c.x, rect.top()));
            line(Pos2::new(c.x + 4.0, rect.top() + 4.0), Pos2::new(c.x, rect.top()));
        }
        "grid" => {
            let mid_x = c.x;
            let mid_y = c.y;
            line(Pos2::new(mid_x, rect.top()), Pos2::new(mid_x, rect.bottom()));
            line(Pos2::new(rect.left(), mid_y), Pos2::new(rect.right(), mid_y));
            painter.rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Inside);
        }
        "sort" => {
            for (step, reach) in [(0.2, 1.0), (0.5, 0.7), (0.8, 0.4)] {
                let y = rect.top() + rect.height() * step;
                line(Pos2::new(rect.left(), y), Pos2::new(rect.left() + rect.width() * reach, y));
            }
        }
        "list" => {
            for step in [0.2, 0.5, 0.8] {
                let y = rect.top() + rect.height() * step;
                line(Pos2::new(rect.left(), y), Pos2::new(rect.right(), y));
            }
        }
        "theme" => {
            painter.circle_stroke(c, rect.width() * 0.28, stroke);
            for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                let inner = rect.width() * 0.38;
                let outer = rect.width() * 0.48;
                line(
                    Pos2::new(c.x + dx * inner, c.y + dy * inner),
                    Pos2::new(c.x + dx * outer, c.y + dy * outer),
                );
            }
        }
        "language" => {
            painter.circle_stroke(c, rect.width() * 0.42, stroke);
            line(Pos2::new(c.x, rect.top() + 1.0), Pos2::new(c.x, rect.bottom() - 1.0));
            line(Pos2::new(rect.left() + 1.0, c.y), Pos2::new(rect.right() - 1.0, c.y));
        }
        "download" => {
            line(Pos2::new(c.x, rect.top()), Pos2::new(c.x, rect.bottom() - 4.0));
            line(Pos2::new(c.x - 4.0, rect.bottom() - 8.0), Pos2::new(c.x, rect.bottom() - 4.0));
            line(Pos2::new(c.x + 4.0, rect.bottom() - 8.0), Pos2::new(c.x, rect.bottom() - 4.0));
            line(Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom()));
        }
        "chevron" => {
            line(Pos2::new(rect.left() + 2.0, rect.top() + 2.0), Pos2::new(rect.right() - 2.0, c.y));
            line(Pos2::new(rect.right() - 2.0, c.y), Pos2::new(rect.left() + 2.0, rect.bottom() - 2.0));
        }
        "down" => {
            line(Pos2::new(rect.left() + 2.0, rect.top() + 4.0), Pos2::new(c.x, rect.bottom() - 2.0));
            line(Pos2::new(c.x, rect.bottom() - 2.0), Pos2::new(rect.right() - 2.0, rect.top() + 4.0));
        }
        "close" => {
            line(rect.left_top(), rect.right_bottom());
            line(rect.right_top(), rect.left_bottom());
        }
        _ => {
            painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
        }
    }
}

fn fit_trace(width: usize, height: usize, gray: &[u8]) -> (usize, usize, Vec<u8>) {
    let long = width.max(height);
    if long <= 700 || width == 0 || height == 0 {
        return (width, height, gray.to_vec());
    }
    let scale = 700.0 / long as f32;
    let next_w = ((width as f32) * scale).round().max(1.0) as usize;
    let next_h = ((height as f32) * scale).round().max(1.0) as usize;
    let mut out = vec![0u8; next_w * next_h];
    for y in 0..next_h {
        for x in 0..next_w {
            let src_x = (x * width / next_w).min(width - 1);
            let src_y = (y * height / next_h).min(height - 1);
            out[y * next_w + x] = gray[src_y * width + src_x];
        }
    }
    (next_w, next_h, out)
}

fn swatch(ui: &mut egui::Ui, color: printcaddy_core::Color) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::click());
    ui.painter()
        .rect_filled(rect, 3.0, Color32::from_rgb(color.r, color.g, color.b));
    response
}
