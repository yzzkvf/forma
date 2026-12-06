// Forma Studio — Built-in Parametric Presets (Forma-Pipe & Forma-DSL)
// Author: Deepak Samuel Rajan
// License: GPL-3.0-or-later

use forma_lang::Dialect;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    Flange,
    Gear,
    Enclosure,
    Bracket,
}

impl PresetKind {
    pub const ALL: [Self; 4] = [Self::Flange, Self::Gear, Self::Enclosure, Self::Bracket];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flange => "Flange",
            Self::Gear => "Gear",
            Self::Enclosure => "Enclosure",
            Self::Bracket => "Bracket",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Flange => "preset-flange",
            Self::Gear => "preset-gear",
            Self::Enclosure => "preset-enclosure",
            Self::Bracket => "preset-bracket",
        }
    }

    pub fn script(self, dialect: Dialect) -> &'static str {
        match (self, dialect) {
            (Self::Flange, Dialect::Pipe) => FLANGE_PIPE,
            (Self::Gear, Dialect::Pipe) => GEAR_PIPE,
            (Self::Enclosure, Dialect::Pipe) => ENCLOSURE_PIPE,
            (Self::Bracket, Dialect::Pipe) => BRACKET_PIPE,
            (Self::Flange, Dialect::Compact) => FLANGE_DSL,
            (Self::Gear, Dialect::Compact) => GEAR_DSL,
            (Self::Enclosure, Dialect::Compact) => ENCLOSURE_DSL,
            (Self::Bracket, Dialect::Compact) => BRACKET_DSL,
        }
    }
}

pub const FLANGE_PIPE: &str = r#"units("mm")

flange = box(40, 20, 4)
  | mat("brushed_steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
  | bevel("vertical", 1.5, segs=2)
  | cut(cyl(5, 10))
  | cut(cyl(2.2, 10), at=[(-14, -5, 0), (-14, 5, 0), (14, -5, 0), (14, 5, 0)])

boss = cyl(8, 6)
  | mat("brass", color=(0.82, 0.66, 0.32), metallic=0.88, roughness=0.28)
  | cut(cyl(5, 10))
  | on(flange)
"#;

pub const GEAR_PIPE: &str = r#"units("mm")

gear_wheel = gear(18, m=2.0, h=8.0, bore=6.0)
  | mat("steel", color=(0.65, 0.70, 0.78), metallic=0.9, roughness=0.25)
"#;

pub const ENCLOSURE_PIPE: &str = r#"units("mm")

case = box(70, 46, 24)
  | mat("anodized_alu", color=(0.24, 0.30, 0.38), metallic=0.75, roughness=0.35)
  | bevel("vertical", 3.0, segs=2)
  | shell(2.5, open_top=true)
  | cut(box(12, 10, 6), at=(34, 0, 8))
  | cut(cyl(2.0, 6, axis=x), at=(34, -12, 8))
"#;

pub const BRACKET_PIPE: &str = r#"units("mm")

arm = box(44, 18, 5)
  | mat("powder_coat", color=(0.20, 0.52, 0.72), metallic=0.3, roughness=0.45)
  | bevel("vertical", 2.0, segs=2)
  | cut(cyl(2.2, 10), at=[(-14, 0, 0), (14, 0, 0)])

wall = box(5, 18, 28)
  | mat("powder_coat", color=(0.20, 0.52, 0.72), metallic=0.3, roughness=0.45)
  | align(x, min, -22)
  | align_z0(2.5)
  | cut(cyl(3.0, 12, axis=x), at=(-19.5, 0, 18))

bracket = arm | add(wall)
"#;

pub const FLANGE_DSL: &str = r#"units mm
new flange box 40 20 4
bev flange vertical 1.5 2
sub flange cyl 5 10
sub flange cyl 2.2 10 @ -14 -5 0 , -14 5 0 , 14 -5 0 , 14 5 0
new boss cyl 8 6 z0 2
sub boss cyl 5 10 z0 0
"#;

pub const GEAR_DSL: &str = r#"units mm
new hub cyl 16 8 24
sub hub cyl 6 12
new collar cyl 10 4 z0 4
sub collar cyl 6 8 z0 2
"#;

pub const ENCLOSURE_DSL: &str = r#"units mm
new case box 70 46 24
bev case vertical 3 2
shl case 2.5 open
sub case box 12 10 6 @ 34 0 8
"#;

pub const BRACKET_DSL: &str = r#"units mm
new arm box 44 18 5
bev arm vertical 2 2
sub arm cyl 2.2 10 @ -14 0 0 , 14 0 0
new wall box 5 18 28 @ -19.5 0 16.5
sub wall cyl 3 12 24 x @ -19.5 0 20
add arm wall
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use forma_core::export::export_mesh_bytes_with_unit;
    use forma_core::render::{render_blueprint_svg_string_with_unit, render_quad_png_bytes};
    use forma_core::Scene;
    use forma_lang::eval_script;

    #[test]
    fn all_presets_evaluate_and_export() {
        for preset in PresetKind::ALL {
            for dialect in [Dialect::Pipe, Dialect::Compact] {
                let mut scene = Scene::new();
                let obs = eval_script(&mut scene, dialect, preset.script(dialect))
                    .unwrap_or_else(|e| panic!("{} ({dialect:?}) failed: {e}", preset.label()));
                assert!(obs.ok, "{} ({dialect:?}) not ok", preset.label());
                assert!(!obs.parts.is_empty(), "{} ({dialect:?}) has no parts", preset.label());

                let mesh = scene.merged_scene_mesh().unwrap();
                let png = render_quad_png_bytes(&mesh, 256).unwrap();
                assert!(!png.is_empty());
                let svg = render_blueprint_svg_string_with_unit(&mesh, preset.label(), scene.unit).unwrap();
                assert!(svg.contains("<svg"));

                for ext in ["glb", "step", "stl", "3mf", "obj"] {
                    let bytes = export_mesh_bytes_with_unit(&mesh, ext, scene.unit)
                        .unwrap_or_else(|e| panic!("{} ({dialect:?}) export .{ext} failed: {e}", preset.label()));
                    assert!(!bytes.is_empty());
                }
            }
        }
    }
}
