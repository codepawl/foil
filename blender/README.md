# foil for Blender

By default, foil creates a new UV map on the active mesh and selects it in the editor. Your original coordinates and render map stay in place.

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
4. Choose an operation. The 0.1.0 ZIP adds a map named `foil` or `foil.001` under **UV Maps**.

| Operation | Result |
| --- | --- |
| Unwrap with foil | Cut and flatten the mesh, then pack it into one tile. Marked seams guide the cuts. |
| Pack islands with foil | Fit existing islands in one tile. Islands keep their shapes and relative sizes. |
| Optimize UVs with foil | Adjust interior UVs to reduce area distortion. Island outlines stay in place. |

Use **F9** after unwrapping or packing to set the margin and texture size. **Ctrl Z** undoes the operation.

## Edit UVs in a local build

The options in this section require a [local build](#build-and-check-a-local-zip). The 0.1.0 ZIP only has margin and texture size.

In the UV Editor, press **N** and open **foil**. The 3D Viewport also keeps the **Object > foil** and **UV > foil** menus.

### Find problem faces

1. Open **Check UVs** and set the texture size and margin.
2. In Edit Mode, choose a problem under **Select faces** or keep **Report only**.
3. Confirm the check. Blender reports the island count, density, flagged faces and pairs of overlapping or closely spaced triangles.
4. Turn on **Stretch heatmap** to see Blender's angle or area overlay.

The check covers the active map. It leaves UVs and materials intact.
**Flipped** includes intentional mirrors. **Tiny islands** uses area in square pixels.
**High stretch** compares the largest and smallest scales on each triangle. A ratio of `1` means uniform scale.

### Pack several meshes or tiles

1. Select meshes with an active UV map on each.
2. Choose **Pack selected meshes** to give them one atlas.
3. Set **First UDIM** and **Tile count** for consecutive tiles, such as `1010` and `1011`.
4. Set **Density (px/m)** to a target or leave it at `0` to fit automatically.
5. Confirm the settings. Each mesh gets its own map with coordinates in the same atlas.

Shared atlases and UDIM layouts support margins up to 1/16 of the texture width.
Density uses world scale and the scene's unit scale. Fixed islands keep their coordinates.
If a target needs more room, add tiles or reduce the density. The maps stay intact when packing fails.
For a single mesh, use **Pack islands** and press **F9** for the same controls.

### Clean up or straighten islands

[Automatic cleanup](../README.md#automatic-cleanup) checks small islands during Balanced and Compact unwrapping. To run that step on an existing map, choose **Clean up islands**.
**Max triangles** sets the size limit for small islands.

1. In Edit Mode, select an open strip of quads with cuts on both sides.
2. Choose **Straighten quad strips**. The sides become parallel and the ends line up at right angles.

### Paint where foil can cut

1. Under **Seam weights**, choose **Prefer cuts** or **Protect edges**. This activates the `foil prefer` or `foil protect` vertex group.
2. In the 3D Viewport, enter Weight Paint mode.
3. Paint both ends of an edge with a weight of at least `0.5`.
4. Return to Object Mode and run **Unwrap** with **Symmetry** off.

Preferred edges guide the cuts. Protected edges must stay connected.
Clear conflicting seams or weights before unwrapping. Turn off **Use seam weights** to ignore the groups.

### Work on selected faces

1. Choose the source UV map under **Object Data Properties > UV Maps**.
2. Enter Edit Mode, select faces in the 3D Viewport and open **UV > foil**.
3. Run an operation. The other faces keep their UVs and you stay in Edit Mode.
4. Press **F9** to adjust the result. Turn off **Selected mesh faces only** to include the whole active mesh.

When **Sync UV selection** is off, foil uses the faces selected in the 3D Viewport.

The first unwrap needs the whole mesh. When working on a selection, leave enough room in the tile for the new islands and their margins. If they cannot fit, foil stops before writing the map.

### Choose the output and constraints

If the source map has pins, foil opens the settings before unwrapping or packing. Keep **Respect pins** on to protect the pinned area. If the fixed islands fill the tile, free some space first.

Press **F9** in either mode. **Output > New map** names the result after the operation, such as `foil pack`. Use **Map name** to choose your own name. Blender adds a suffix for duplicates.

**Update active** writes directly to the source map. This changes the rendered texture placement if that map drives a material. When all eight map slots are in use, foil opens the settings before running. Choose **Update active** or cancel and free a slot.

| Option | Effect |
| --- | --- |
| Respect pins | Enabled by default. Unwrap keeps each face with a pin in place. Pack keeps the whole pinned island in place. Optimize fixes pinned UV points. Pin flags carry over even if you turn this off. |
| Material boundaries | Treat edges between different material slots as cuts. This leaves your marked seams unchanged. |
| Lock rotation | Pack keeps the current island orientation. Unwrap keeps the orientation it computes before packing. |

### Choose how foil unwraps the mesh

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

**Symmetry** gives matching halves the same cuts and packs corresponding islands side by side as mirrored pairs.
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

The extension uses the base mesh. Apply any modifiers you want to include first.
Unwrap uses local coordinates. Density and diagnostics include the object's world scale.

Blender triangulates the mesh for foil without changing your polygons.
If a polygon corner needs two UVs, the operator stops before adding a map. Triangulate the reported face and try again.

## Build and check a local ZIP

Use Rust with Cargo and Python 3.11 or newer. Build on the target platform with a native Python interpreter and Rust toolchain.

1. From the repository root, run `uv run --no-project --with maturin==1.16.0 python blender/build.py`.
2. Look for the ZIP under `blender/target/`. Its name includes the version and platform.
3. Run `uv run --no-project python blender/smoke.py --blender /path/to/blender`.

The check validates the ZIP and installs it into a temporary Blender profile. It runs the operators and checks that failed writes leave existing maps intact. Blender prints the expected errors for invalid inputs. The last check prints `foil Blender extension checks passed`.

## Source and licenses

The Python add-on uses [GPL version 3 or later](extension/COPYING). The native library uses the [MIT license](../LICENSE).
The ZIP includes a Python wheel and its Rust source. It runs offline without a separate Python installation.
To rebuild the wheel, extract the ZIP and run `maturin build --locked --release` in `source/blender` with maturin 1.16.0.
