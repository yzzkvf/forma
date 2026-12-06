# Forma Studio

Forma Studio is an opt-in native GPUI desktop workbench for Forma 3D modeling, live preview, scene inspection, and export.

It is excluded from `default-members` in the workspace `Cargo.toml` so standard workspace builds (`cargo build`, `cargo test`) do not require GPUI or desktop graphics dependencies.

## Build and Run

```bash
# Build in release mode
cargo build --release -p forma-studio

# Run directly
cargo run -p forma-studio
```

## Features

- **Dialect Toggle**: Switch live between **Forma-Pipe** and **Forma-DSL**.
- **Presets**: Built-in **Flange**, **Gear**, **Enclosure**, and **Bracket** templates.
- **Script Editor**: Editable script pane with line numbers, cursor position (`Ln`, `Col`), auto-indentation, and a **Run** button.
- **Multi-View 3D Preview**: Switch between **4-View**, **Iso**, **Front**, **Right**, **Top**, and **Blueprint** (SVG blueprint / stats) modes.
- **Scene Inspector**: Displays parts list, vertex/face counts, genus, watertightness, bounding box dimensions, and active unit.
- **One-Click Export**: Exports directly to `./exports/` with status feedback.

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Cmd+Enter` / `Ctrl+Enter` | Evaluate and run script |
| `Cmd+C` / `Ctrl+C` | Copy script to clipboard |
| `Cmd+V` / `Ctrl+V` | Paste from clipboard |

## Export Formats

Exports are written to `./exports/`:

- `.glb` (glTF Binary)
- `.step` (STEP CAD)
- `.stl` (STL)
- `.3mf` (3MF)
- `.obj` (Wavefront OBJ)
- `.svg` (SVG Blueprint)
- `.png` (PNG Render)

## Author & License

- **Author**: Deepak Samuel Rajan
- **License**: GPL-3.0-or-later
