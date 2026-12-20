# foil for Blender

Each operation creates and selects a new UV map on the active mesh. Your existing maps keep their coordinates. Blender keeps the original render map active, so switching the editor to the new map leaves your material alone.

## Install

1. Choose the ZIP for your operating system and processor. Keep the file zipped.
2. Open **Edit > Preferences > Get Extensions** in Blender 4.2 or later.
3. Open the dropdown at the top right and choose **Install from Disk**.
4. Select the ZIP and enable the extension.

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

The extension processes the entire base mesh in object space. Apply any modifiers or scale that you want to include first. It uses Blender's triangulation without changing your polygons. If a polygon corner needs two UVs, the operator stops before adding a map. Triangulate the reported face and try again.

## Build and check a local ZIP

Use Rust with Cargo and Python 3.11 or newer. Build on the target platform with a native Python interpreter and Rust toolchain.

1. From the repository root, run `uv run --no-project python blender/build.py`.
2. Look for the ZIP under `blender/target/`. Its name includes the version and platform.
3. Run `uv run --no-project python blender/smoke.py --blender /path/to/blender`.

The check validates the ZIP and installs it into a temporary Blender profile. It exercises all three operations and checks that invalid inputs leave existing maps intact. Blender prints the expected errors for missing or degenerate UVs. The last check prints `foil Blender extension checks passed`.
