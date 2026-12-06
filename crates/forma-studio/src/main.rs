// Forma Studio — Native GPUI Desktop Workbench
// Author: Deepak Samuel Rajan
// License: GPL-3.0-or-later

mod presets;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use forma_core::export::export_mesh_bytes_with_unit;
use forma_core::render::{
    render_blueprint_svg_string_with_unit, render_quad_png_bytes, render_view_png_bytes,
};
use forma_core::{MeshInvariants, Observation, PolyMesh, Scene, Unit};
use forma_lang::{eval_script, Dialect};
use gpui::{
    div, img, prelude::*, px, rgb, size, App, Application, Bounds, ClipboardItem, Context,
    ElementId, Entity, FocusHandle, Focusable, FontWeight, Image, ImageFormat, KeyDownEvent,
    Render, Rgba, Stateful, Div, Window, WindowBounds, WindowOptions,
};

use presets::PresetKind;

const EXPORT_FORMATS: [&str; 7] = ["glb", "step", "stl", "3mf", "obj", "svg", "png"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Quad,
    Iso,
    Front,
    Right,
    Top,
    Blueprint,
}

impl ViewMode {
    const ALL: [Self; 6] = [
        Self::Quad,
        Self::Iso,
        Self::Front,
        Self::Right,
        Self::Top,
        Self::Blueprint,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Quad => "view-quad",
            Self::Iso => "view-iso",
            Self::Front => "view-front",
            Self::Right => "view-right",
            Self::Top => "view-top",
            Self::Blueprint => "view-blueprint",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Quad => "4-View",
            Self::Iso => "Iso",
            Self::Front => "Front",
            Self::Right => "Right",
            Self::Top => "Top",
            Self::Blueprint => "Blueprint / Stats",
        }
    }

    fn as_view_str(self) -> &'static str {
        match self {
            Self::Quad => "quad",
            Self::Iso => "iso",
            Self::Front => "front",
            Self::Right => "right",
            Self::Top => "top",
            Self::Blueprint => "blueprint",
        }
    }
}

fn dialect_name(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Pipe => "Forma-Pipe",
        Dialect::Compact => "Forma-DSL",
    }
}

/// Shared styled toolbar chip to keep button appearance consistent across controls.
fn toolbar_chip(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    active_bg: Rgba,
    hover_bg: Rgba,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_sm()
        .cursor_pointer()
        .bg(if active { active_bg } else { rgb(0x27272a) })
        .hover(move |s| s.bg(hover_bg))
        .text_color(if active { rgb(0xffffff) } else { rgb(0xd4d4d8) })
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .child(label.into())
}

struct EditorBuffer {
    text: String,
    cursor_pos: usize,
}

impl EditorBuffer {
    fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor_pos = text.len();
        Self { text, cursor_pos }
    }

    fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor_pos = self.text.len();
    }

    fn clamped_pos(&self) -> usize {
        self.cursor_pos.min(self.text.len())
    }

    fn line_col(&self) -> (usize, usize) {
        let pos = self.clamped_pos();
        let prefix = &self.text[..pos];
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
        (line, prefix[line_start..].chars().count())
    }

    fn insert_text(&mut self, input: &str) {
        let normalized = if input.contains('\r') {
            std::borrow::Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            std::borrow::Cow::Borrowed(input)
        };
        let pos = self.clamped_pos();
        self.text.insert_str(pos, &normalized);
        self.cursor_pos = pos + normalized.len();
    }

    fn insert_newline_with_indent(&mut self) {
        let pos = self.clamped_pos();
        let line_start = self.text[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = self.text[line_start..pos]
            .chars()
            .take_while(|c| *c == ' ')
            .collect();
        self.insert_text(&format!("\n{indent}"));
    }

    fn delete_char(&mut self, backward: bool) -> bool {
        let pos = self.clamped_pos();
        if backward {
            if pos == 0 || self.text.is_empty() {
                return false;
            }
            let prev = self.text[..pos]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.text.remove(prev);
            self.cursor_pos = prev;
        } else {
            if pos >= self.text.len() {
                return false;
            }
            self.text.remove(pos);
        }
        true
    }

    fn move_line_start(&mut self) {
        let pos = self.clamped_pos();
        self.cursor_pos = self.text[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
    }

    fn move_line_end(&mut self) {
        let pos = self.clamped_pos();
        self.cursor_pos = self.text[pos..]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(self.text.len());
    }

    fn move_horizontal(&mut self, forward: bool) -> bool {
        let pos = self.clamped_pos();
        if forward {
            if let Some(ch) = self.text[pos..].chars().next() {
                self.cursor_pos = pos + ch.len_utf8();
                return true;
            }
        } else if pos > 0 {
            self.cursor_pos = self.text[..pos]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            return true;
        }
        false
    }

    fn move_vertical(&mut self, delta: isize) {
        let (cur_line, cur_col) = self.line_col();
        let mut lines = Vec::new();
        let mut offset = 0usize;
        for line in self.text.split('\n') {
            lines.push((offset, line));
            offset += line.len() + 1;
        }
        let target_line =
            (cur_line as isize + delta).clamp(0, lines.len().saturating_sub(1) as isize) as usize;
        let (start_off, text) = lines[target_line];
        let byte_in_line = text
            .char_indices()
            .nth(cur_col)
            .map(|(i, _)| i)
            .unwrap_or(text.len());
        self.cursor_pos = (start_off + byte_in_line).min(self.text.len());
    }
}

struct StudioApp {
    focus_handle: FocusHandle,
    dialect: Dialect,
    active_preset: Option<PresetKind>,
    editor: EditorBuffer,
    view_mode: ViewMode,
    selected_part: Option<String>,
    scene: Scene,
    observation: Option<Observation>,
    preview_image: Option<Arc<Image>>,
    blueprint_image: Option<Arc<Image>>,
    last_mesh: Option<PolyMesh>,
    last_invariants: Option<MeshInvariants>,
    last_unit: Unit,
    status_message: String,
    error_message: Option<String>,
}

impl Focusable for StudioApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl StudioApp {
    fn new(cx: &mut Context<Self>) -> Self {
        let initial_script = PresetKind::Flange.script(Dialect::Pipe);
        let mut app = Self {
            focus_handle: cx.focus_handle(),
            dialect: Dialect::Pipe,
            active_preset: Some(PresetKind::Flange),
            editor: EditorBuffer::new(initial_script),
            view_mode: ViewMode::Quad,
            selected_part: None,
            scene: Scene::new(),
            observation: None,
            preview_image: None,
            blueprint_image: None,
            last_mesh: None,
            last_invariants: None,
            last_unit: Unit::Millimeter,
            status_message: "Ready".to_string(),
            error_message: None,
        };
        app.evaluate();
        app
    }

    fn current_target_mesh(&self, scene: &Scene) -> Result<(PolyMesh, String), String> {
        if let Some(part_name) = &self.selected_part {
            if let Ok(mesh) = scene.get_part(part_name) {
                return Ok(((**mesh).clone(), part_name.clone()));
            }
        }
        let title = scene
            .last_part_name()
            .unwrap_or("forma_scene")
            .to_string();
        let mesh = scene
            .merged_scene_mesh()
            .map_err(|e| e.to_string())?;
        Ok((mesh, title))
    }

    fn refresh_preview(&mut self) {
        let target = match self.current_target_mesh(&self.scene) {
            Ok(res) => res,
            Err(err) => {
                self.preview_image = None;
                self.blueprint_image = None;
                self.last_mesh = None;
                self.last_invariants = None;
                self.error_message = Some(err);
                return;
            }
        };

        let (mesh, title) = target;
        let inv = MeshInvariants::compute(&mesh);
        let unit = self.scene.unit;

        if self.view_mode == ViewMode::Blueprint {
            match render_blueprint_svg_string_with_unit(&mesh, &title, unit) {
                Ok(svg) => {
                    self.blueprint_image =
                        Some(Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())));
                    self.error_message = None;
                }
                Err(e) => {
                    self.error_message = Some(e);
                    self.status_message = "Blueprint render failed".to_string();
                }
            }
        } else {
            let png_res = if self.view_mode == ViewMode::Quad {
                render_quad_png_bytes(&mesh, 640)
            } else {
                render_view_png_bytes(&mesh, 760, self.view_mode.as_view_str())
            };
            match png_res {
                Ok(bytes) => {
                    self.preview_image = Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
                    self.error_message = None;
                }
                Err(e) => {
                    self.error_message = Some(e);
                    self.status_message = "Render failed".to_string();
                }
            }
        }

        self.last_mesh = Some(mesh);
        self.last_invariants = Some(inv);
        self.last_unit = unit;
    }

    fn evaluate(&mut self) {
        let mut fresh_scene = Scene::new();
        match eval_script(&mut fresh_scene, self.dialect, &self.editor.text) {
            Ok(obs) => {
                if let Some(sel) = &self.selected_part {
                    if !obs.parts.contains_key(sel) {
                        self.selected_part = None;
                    }
                }
                self.scene = fresh_scene;
                let elapsed = obs.elapsed_ms;
                let part_count = obs.parts.len();
                self.observation = Some(obs);
                self.refresh_preview();
                if self.error_message.is_none() {
                    self.status_message = format!(
                        "Evaluated ({}) in {elapsed:.1} ms | {part_count} part(s) | unit={}",
                        dialect_name(self.dialect),
                        self.last_unit.symbol()
                    );
                }
            }
            Err(err) => {
                self.error_message = Some(err);
                self.status_message = "Eval error (scene preserved)".to_string();
            }
        }
    }

    fn set_dialect(&mut self, dialect: Dialect, cx: &mut Context<Self>) {
        if self.dialect == dialect {
            return;
        }
        self.dialect = dialect;
        if let Some(preset) = self.active_preset {
            self.editor.set_text(preset.script(dialect));
        }
        self.selected_part = None;
        self.evaluate();
        cx.notify();
    }

    fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        self.view_mode = mode;
        self.refresh_preview();
        cx.notify();
    }

    fn select_part(&mut self, part: Option<String>, cx: &mut Context<Self>) {
        self.selected_part = part;
        self.refresh_preview();
        cx.notify();
    }

    fn load_preset(&mut self, preset: PresetKind, cx: &mut Context<Self>) {
        self.active_preset = Some(preset);
        self.editor.set_text(preset.script(self.dialect));
        self.selected_part = None;
        self.evaluate();
        if self.error_message.is_none() {
            self.status_message = format!("Loaded preset: {}", preset.label());
        }
        cx.notify();
    }

    fn export_current(&mut self, ext: &str, cx: &mut Context<Self>) {
        let Some(mesh) = &self.last_mesh else {
            self.error_message = Some("No mesh available to export".to_string());
            cx.notify();
            return;
        };

        let title = self
            .selected_part
            .clone()
            .unwrap_or_else(|| "forma_studio_model".to_string());

        let bytes_res = match ext {
            "svg" => render_blueprint_svg_string_with_unit(mesh, &title, self.last_unit)
                .map(String::into_bytes),
            "png" => {
                if self.view_mode == ViewMode::Quad || self.view_mode == ViewMode::Blueprint {
                    render_quad_png_bytes(mesh, 1024)
                } else {
                    render_view_png_bytes(mesh, 1024, self.view_mode.as_view_str())
                }
            }
            "glb" if self.selected_part.is_none() && self.scene.part_names().len() > 1 => {
                self.scene
                    .export_scene_glb_bytes(true)
                    .map_err(|e| e.to_string())
            }
            _ => export_mesh_bytes_with_unit(mesh, ext, self.last_unit),
        };

        match bytes_res {
            Ok(bytes) => {
                let out_dir = PathBuf::from("exports");
                if let Err(e) = fs::create_dir_all(&out_dir) {
                    self.error_message = Some(format!("Failed to create ./exports/: {e}"));
                    cx.notify();
                    return;
                }
                let out_path = out_dir.join(format!("forma_studio_model.{ext}"));
                match fs::write(&out_path, &bytes) {
                    Ok(()) => {
                        self.error_message = None;
                        self.status_message =
                            format!("Exported ./{} ({} bytes)", out_path.display(), bytes.len());
                    }
                    Err(e) => {
                        self.error_message = Some(format!("Write failed: {e}"));
                    }
                }
            }
            Err(e) => {
                self.error_message = Some(format!("Export failed: {e}"));
            }
        }
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let cmd_or_ctrl = ks.modifiers.platform || ks.modifiers.control;

        if cmd_or_ctrl {
            match ks.key.as_str() {
                "enter" | "r" => {
                    self.evaluate();
                    cx.notify();
                }
                "c" => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.editor.text.clone()));
                    self.status_message = "Copied script to clipboard".to_string();
                    cx.notify();
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.editor.insert_text(&text);
                        self.active_preset = None;
                        cx.notify();
                    }
                }
                "left" if ks.modifiers.platform => {
                    self.editor.move_line_start();
                    cx.notify();
                }
                "right" if ks.modifiers.platform => {
                    self.editor.move_line_end();
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        match ks.key.as_str() {
            "backspace" if self.editor.delete_char(true) => {
                self.active_preset = None;
                cx.notify();
            }
            "delete" if self.editor.delete_char(false) => {
                self.active_preset = None;
                cx.notify();
            }
            "enter" => {
                self.editor.insert_newline_with_indent();
                self.active_preset = None;
                cx.notify();
            }
            "tab" => {
                self.editor.insert_text("  ");
                self.active_preset = None;
                cx.notify();
            }
            "home" => {
                self.editor.move_line_start();
                cx.notify();
            }
            "end" => {
                self.editor.move_line_end();
                cx.notify();
            }
            "left" if self.editor.move_horizontal(false) => cx.notify(),
            "right" if self.editor.move_horizontal(true) => cx.notify(),
            "up" => {
                self.editor.move_vertical(-1);
                cx.notify();
            }
            "down" => {
                self.editor.move_vertical(1);
                cx.notify();
            }
            _ => {
                if let Some(ch) = &ks.key_char {
                    self.editor.insert_text(ch);
                    self.active_preset = None;
                    cx.notify();
                }
            }
        }
    }

    fn dialect_button(
        &self,
        id: &'static str,
        label: &'static str,
        dialect: Dialect,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.dialect == dialect;
        toolbar_chip(
            id,
            label,
            active,
            rgb(0x2563eb),
            if active { rgb(0x1d4ed8) } else { rgb(0x3f3f46) },
        )
        .on_click(cx.listener(move |this, _, _, cx| this.set_dialect(dialect, cx)))
    }

    fn preset_button(&self, preset: PresetKind, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active_preset == Some(preset);
        toolbar_chip(
            preset.id(),
            preset.label(),
            active,
            rgb(0x3f3f46),
            rgb(0x3f3f46),
        )
        .border_1()
        .border_color(if active { rgb(0x71717a) } else { rgb(0x27272a) })
        .on_click(cx.listener(move |this, _, _, cx| this.load_preset(preset, cx)))
    }

    fn view_button(&self, mode: ViewMode, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.view_mode == mode;
        toolbar_chip(
            mode.id(),
            mode.label(),
            active,
            rgb(0x3b82f6),
            if active { rgb(0x2563eb) } else { rgb(0x3f3f46) },
        )
        .on_click(cx.listener(move |this, _, _, cx| this.set_view_mode(mode, cx)))
    }

    fn export_button(&self, ext: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        toolbar_chip(ext, format!(".{ext}"), false, rgb(0x27272a), rgb(0x3f3f46))
            .on_click(cx.listener(move |this, _, _, cx| this.export_current(ext, cx)))
    }

    fn stats_lines(&self) -> Vec<String> {
        let inspected_label = self
            .selected_part
            .as_deref()
            .unwrap_or("All Scene Parts");

        match &self.last_invariants {
            Some(inv) => {
                let u = self.last_unit.symbol();
                vec![
                    format!(
                        "Target: {inspected_label}  |  Unit: {u}  |  Components: {}",
                        inv.components
                    ),
                    format!(
                        "Mesh: V={}  F={}  T={}  |  Genus: {}  |  WT: {} (NM={})",
                        inv.verts,
                        inv.faces,
                        inv.tris,
                        inv.genus,
                        if inv.watertight { "ok" } else { "ERR" },
                        inv.non_manifold_edges
                    ),
                    format!(
                        "BBox: [{:.2}, {:.2}, {:.2}] -> [{:.2}, {:.2}, {:.2}] {u}",
                        inv.bbox_min[0],
                        inv.bbox_min[1],
                        inv.bbox_min[2],
                        inv.bbox_max[0],
                        inv.bbox_max[1],
                        inv.bbox_max[2],
                    ),
                    format!(
                        "Size: {:.2} x {:.2} x {:.2} {u}  |  Vol: {:.3} {u}^3  |  Area: {:.2} {u}^2",
                        inv.size[0],
                        inv.size[1],
                        inv.size[2],
                        inv.volume,
                        inv.surface_area
                    ),
                ]
            }
            None => vec!["No active geometry".to_string()],
        }
    }

    fn render_editor_lines(&self) -> Vec<impl IntoElement> {
        let (cur_line, _) = self.editor.line_col();
        let cursor_pos = self.editor.clamped_pos();
        let mut offset = 0usize;
        let mut rows = Vec::new();

        for (idx, raw_line) in self.editor.text.split('\n').enumerate() {
            let line_end = offset + raw_line.len();
            let is_cur = idx == cur_line;
            let display = if is_cur && cursor_pos >= offset && cursor_pos <= line_end {
                let rel = cursor_pos - offset;
                let mut s = String::with_capacity(raw_line.len() + 1);
                s.push_str(&raw_line[..rel]);
                s.push('|');
                s.push_str(&raw_line[rel..]);
                s
            } else {
                raw_line.to_string()
            };

            rows.push(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .px_2()
                    .py(px(1.0))
                    .rounded_xs()
                    .bg(if is_cur { rgb(0x1f2430) } else { rgb(0x141418) })
                    .child(
                        div()
                            .w(px(26.0))
                            .text_color(if is_cur { rgb(0x60a5fa) } else { rgb(0x52525b) })
                            .child(format!("{:>3}", idx + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_color(if display.is_empty() {
                                rgb(0x52525b)
                            } else {
                                rgb(0xe4e4e7)
                            })
                            .child(if display.is_empty() {
                                " ".to_string()
                            } else {
                                display
                            }),
                    ),
            );
            offset = line_end + 1;
        }
        rows
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_2()
            .bg(rgb(0x18181b))
            .border_b_1()
            .border_color(rgb(0x27272a))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child("Forma Studio"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0xa1a1aa))
                            .child("by Deepak Samuel Rajan"),
                    )
                    .child(div().w(px(8.0)))
                    .child(self.dialect_button("dialect-pipe", "Forma-Pipe", Dialect::Pipe, cx))
                    .child(self.dialect_button("dialect-dsl", "Forma-DSL", Dialect::Compact, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        toolbar_chip(
                            "run-btn",
                            "Run (Cmd+Enter)",
                            true,
                            rgb(0x16a34a),
                            rgb(0x15803d),
                        )
                        .px_3()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.evaluate();
                            cx.notify();
                        })),
                    )
                    .children(PresetKind::ALL.into_iter().map(|p| self.preset_button(p, cx)))
                    .child(div().w(px(6.0)))
                    .children(ViewMode::ALL.into_iter().map(|m| self.view_button(m, cx)))
                    .child(div().w(px(6.0)))
                    .children(EXPORT_FORMATS.into_iter().map(|ext| self.export_button(ext, cx))),
            )
    }

    fn render_inspector_pane(&self, stats_lines: Vec<String>, cx: &mut Context<Self>) -> impl IntoElement {
        let parts: Vec<(String, MeshInvariants)> = self
            .observation
            .as_ref()
            .map(|obs| {
                obs.parts
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();

        div()
            .p_3()
            .border_t_1()
            .border_color(rgb(0x27272a))
            .bg(rgb(0x18181b))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xd4d4d8))
                            .child("Scene Inspector"),
                    )
                    .child(
                        toolbar_chip(
                            "select-all-parts",
                            "All Parts",
                            self.selected_part.is_none(),
                            rgb(0x2563eb),
                            rgb(0x3f3f46),
                        )
                        .py(px(2.0))
                        .on_click(cx.listener(|this, _, _, cx| this.select_part(None, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(parts.into_iter().map(|(name, p)| {
                        let selected = self.selected_part.as_deref() == Some(name.as_str());
                        let label = format!(
                            "{} (V:{} F:{} g:{}{})",
                            name,
                            p.verts,
                            p.faces,
                            p.genus,
                            if p.watertight { "" } else { " !WT" }
                        );
                        let part_name = name.clone();
                        div()
                            .id(gpui::SharedString::from(format!("part-{name}")))
                            .px_2()
                            .py(px(2.0))
                            .rounded_xs()
                            .cursor_pointer()
                            .bg(if selected { rgb(0x2563eb) } else { rgb(0x27272a) })
                            .hover(|s| s.bg(rgb(0x3f3f46)))
                            .text_xs()
                            .font_family("Menlo")
                            .text_color(if p.watertight { rgb(0x86efac) } else { rgb(0xf87171) })
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_part(Some(part_name.clone()), cx);
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .pt_1()
                    .border_t_1()
                    .border_color(rgb(0x27272a))
                    .children(stats_lines.into_iter().map(|line| {
                        div()
                            .text_xs()
                            .font_family("Menlo")
                            .text_color(rgb(0xa1a1aa))
                            .child(line)
                    })),
            )
    }

    fn render_editor_pane(&self, stats_lines: Vec<String>, cx: &mut Context<Self>) -> impl IntoElement {
        let (cur_line, cur_col) = self.editor.line_col();
        div()
            .flex()
            .flex_col()
            .w(px(470.0))
            .border_r_1()
            .border_color(rgb(0x27272a))
            .bg(rgb(0x141418))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(0xa1a1aa))
                    .border_b_1()
                    .border_color(rgb(0x27272a))
                    .child(format!("{} Script (Cmd+Enter to run)", dialect_name(self.dialect)))
                    .child(format!("Ln {}, Col {}", cur_line + 1, cur_col + 1)),
            )
            .child(
                div()
                    .id("script-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .p_2()
                    .text_xs()
                    .font_family("Menlo")
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle);
                        cx.notify();
                    }))
                    .children(self.render_editor_lines()),
            )
            .child(self.render_inspector_pane(stats_lines, cx))
    }

    fn render_viewport(&self, stats_lines: Vec<String>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .bg(rgb(0x0c0c0f))
            .p_4()
            .gap_2()
            .when(self.view_mode == ViewMode::Blueprint, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded_sm()
                        .bg(rgb(0x18181b))
                        .border_1()
                        .border_color(rgb(0x27272a))
                        .children(stats_lines.into_iter().map(|line| {
                            div()
                                .text_xs()
                                .font_family("Menlo")
                                .text_color(rgb(0x93c5fd))
                                .child(line)
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .children(if self.view_mode == ViewMode::Blueprint {
                        self.blueprint_image
                            .clone()
                            .map(|image| img(image).max_w_full().max_h_full().rounded_md())
                    } else {
                        self.preview_image
                            .clone()
                            .map(|image| img(image).max_w_full().max_h_full().rounded_md())
                    }),
            )
    }

    fn render_status_bar(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_1()
            .bg(rgb(0x18181b))
            .border_t_1()
            .border_color(rgb(0x27272a))
            .text_xs()
            .child(
                div()
                    .text_color(if self.error_message.is_some() {
                        rgb(0xf87171)
                    } else {
                        rgb(0x86efac)
                    })
                    .child(
                        self.error_message
                            .clone()
                            .unwrap_or_else(|| self.status_message.clone()),
                    ),
            )
            .child(
                div()
                    .text_color(rgb(0x71717a))
                    .child("Forma Kernel + GPUI Workbench"),
            )
    }
}

impl Render for StudioApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stats_lines = self.stats_lines();
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x111114))
            .text_color(rgb(0xf4f4f5))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_editor_pane(stats_lines.clone(), cx))
                    .child(self.render_viewport(stats_lines)),
            )
            .child(self.render_status_bar())
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1360.0), px(820.0)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_window, cx| -> Entity<StudioApp> { cx.new(StudioApp::new) },
            )
            .expect("failed to open Forma Studio window");

        let _ = window.update(cx, |app, window, cx| {
            window.focus(&app.focus_handle);
            cx.activate(true);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_cursor_and_line_movement() {
        let mut ed = EditorBuffer::new("units(\"mm\")\n  abc\n12345");
        assert_eq!(ed.line_col(), (2, 5));

        ed.move_line_start();
        assert_eq!(ed.line_col(), (2, 0));

        ed.move_vertical(-1);
        assert_eq!(ed.line_col(), (1, 0));

        ed.move_line_end();
        assert_eq!(ed.line_col(), (1, 5));

        ed.insert_newline_with_indent();
        assert_eq!(ed.line_col(), (2, 2));

        ed.insert_text("x\r\ny");
        assert!(!ed.text.contains('\r'));

        assert!(ed.delete_char(true));
        assert!(ed.move_horizontal(false));
    }
}
