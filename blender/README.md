# foil for Blender

Each operation creates and selects a new UV map on the active mesh. Your existing maps keep their coordinates. Blender keeps the original render map active, so switching the editor to the new map leaves your material alone.

## Install

| Platform | Download |
| --- | --- |
| Windows x64 | [foil for Windows](https://github.com/codepawl/foil/releases/download/v0.1.0/foil-0.1.0-windows-x64.zip) |
| macOS on Apple silicon | [foil for macOS](https://github.com/codepawl/foil/releases/download/v0.1.0/foil-0.1.0-macos-arm64.zip) |
| Linux x64 | [foil for Linux](https://github.com/codepawl/foil/releases/download/v0.1.0/foil-0.1.0-linux-x64.zip) |

1. Download your platform ZIP from the table. Keep the file zipped.
2. Open **Edit > Preferences > Get Extensions** in Blender 4.2 or later.
3. Open the dropdown at the top right and choose **Install from Disk**.
4. Select the ZIP and enable the extension.

### Install through Get Extensions

You can also add the CodePawl repository to Blender. Choose one installation method to avoid duplicate menu entries.

1. Open **Edit > Preferences > Get Extensions** and allow online access.
2. Open **Repositories > + > Add Remote Repository**.
3. Paste `https://github.com/codepawl/foil/releases/latest/download/index.json` into the URL field.
4. Add the repository and search for `foil` in **Get Extensions**.
5. Click **Install**. Blender chooses the archive for your platform.

## Use foil

1. Select one editable mesh in Object Mode. Make shared mesh data single user first.
2. For packing or optimization, select a source map under **Object Data Properties > UV Maps**.
3. In the 3D Viewport, open **Object > foil** or press **F3** and search for `foil`.
4. Choose an operation. A new map named `foil` or `foil.001` appears under **UV Maps**.

| Operation | Result |
| --- | --- |
| Unwrap with foil | Cut and flatten the mesh, then pack it into one tile. Marked seams guide the cuts. |
| Pack islands with foil | Fit existing islands in one tile. Islands keep their shapes and relative sizes. |
| Optimize UVs with foil | Adjust interior UVs to reduce area distortion. Island outlines stay in place. |

Use **F9** after unwrapping or packing to set the margin and texture size. **Ctrl Z** undoes the operation.

### Choose how foil unwraps the mesh

These controls are available in a [local build](#build-and-check-a-local-zip). The 0.1.0 ZIP only has margin and texture size.

1. Run **Unwrap with foil**.
2. Press **F9** to open **Adjust Last Operation**.
3. Choose a **Preset** for the mesh.

| Preset | What foil tries to do |
| --- | --- |
| Balanced | Keep the original balance between stretch and the number of cuts. |
| Fewer islands | Join small islands to their neighbors while keeping marked seams. |
| Low stretch | Reduce stretching, even if that requires more cuts. |
| Compact | Fit the islands into less space so the mesh uses more of the texture. |

**Front** tells foil where to avoid visible cuts. For a face that looks along local negative Y, choose **-Y**.
**Auto** considers surface visibility without a preferred direction.

**Symmetry** gives matching halves the same cuts and packs them separately.
For left and right halves along local X, choose **X**.
The mirror plane runs through the center of the bounding box. Both halves need matching polygon outlines.
If a polygon crosses the plane, split it along the plane or choose **Off**.

## Check the result

1. Open the **UV Editing** workspace.
2. In the 3D Viewport, enter Edit Mode and press **A** to select all faces.
3. Under **Object Data Properties > UV Maps**, switch between the original map and the new map.

The UV Editor shows the selected map. To use the new map for one texture, add a **UV Map** node in the Shader Editor.
Select the new map and connect the **UV** output to the **Vector** input of the **Image Texture** node.

## Mesh requirements

The extension processes the entire base mesh in object space. Apply any modifiers or scale that you want to include first. It uses Blender's triangulation without changing your polygons. If a polygon corner needs two UVs, the operator stops before adding a map. Triangulate the reported face and try again.

## Build and check a local ZIP

Use Rust with Cargo and Python 3.11 or newer. Build on the target platform with a native Python interpreter and Rust toolchain.

1. From the repository root, run `uv run --no-project --with maturin==1.16.0 python blender/build.py`.
2. Look for the ZIP under `blender/target/`. Its name includes the version and platform.
3. Run `uv run --no-project python blender/smoke.py --blender /path/to/blender`.

The check validates the ZIP and installs it into a temporary Blender profile. It exercises all three operations and checks that invalid inputs leave existing maps intact. Blender prints the expected errors for missing or degenerate UVs. The last check prints `foil Blender extension checks passed`.

## Source and licenses

The Python add-on uses [GPL version 3 or later](extension/COPYING). The native library uses the [MIT license](../LICENSE).
The ZIP includes a Python wheel and its Rust source. It runs offline without a separate Python installation.
To rebuild the wheel, extract the ZIP and run `maturin build --locked --release` in `source/blender` with maturin 1.16.0.
