# Keyboard shortcuts and garment properties

Press **Ctrl+K**, search for **Keyboard shortcuts** and press Enter. Search by action, select a row and press an available Ctrl or Ctrl+Shift combination, then Enter. You can also type a letter or function key for Ctrl+Shift, or press Tab first for Ctrl alone. For example, Tab then F7 then Enter assigns Ctrl+F7. The picker identifies occupied or reserved keys. Backspace clears the combination, then returns to the action list. Select **Remove shortcut** to free a key. **Restore default shortcuts** restores the initial bindings. Existing application shortcuts remain available. The editor stores additional bindings in the local vClothTool settings folder.

**Ctrl+Shift+C** copies the active garment’s sound, drawable flags, prop rendering, equip blink, automatic compression setting, embedded size limit and map size limits. Select a garment in the same category and press **Ctrl+Shift+V** to paste. **Ctrl+Z** undoes the change. Both commands also appear in the command palette.

The copied values stay available across tabs until you close the editor. The destination keeps its model, textures, IDs, collection, labels, tags and per-file encoding overrides. A reserved slot cannot supply or receive properties. Custom shortcuts apply in the garment workspace. Gender, prop and category filters keep garment shortcuts active. Click the search field or press **Ctrl+F** to edit the search text. While typing, copy and paste operate on text. Select a garment to resume garment shortcuts without clearing the filters. Text fields, texture editing and tattoo editing retain their own keyboard behaviour.

## Reusable workspace layouts

In 0.1.52, open Ctrl+K and choose **Browse workspace**, **Textures workspace** or **Issues workspace**. Browse opens a wide grid with the inspector folded. Textures and Issues use a compact list and open the corresponding inspector tab. Assign shortcuts to these commands for direct access.

Arrange the panels, then choose **Save current layout as browse workspace** or its Textures or Issues equivalent. This replaces the named layout on this PC. Use **Reset browse workspace** or the matching reset command to restore its default. The settings include sidebar widths and visibility, folder grouping, thumbnail size, browser mode, inspector tab, outfit section, advanced controls and expanded viewport. Compare falls back to Grid when nothing is marked.

Each project also remembers its last arrangement on close. Applying a layout leaves the project’s selection, camera, favourites and garment files alone.

## Inspector controls

Drag left or right on heel height, hair compression, specular intensity or falloff. Hold Shift for smaller steps and press Esc to cancel. The readout updates while dragging. Releasing the button applies the adjustment once. In **Exact size**, drag W or H in 16 px increments or hold Shift for 1 px steps. An empty field starts from 1024 px. Choose **Apply size** to commit.

Right-click a garment and choose **Open containing folder** to reveal its model. The command palette can also reveal the current texture. **Rename marked garments** previews the old and proposed catalogue names as you type. In 0.1.52, review eight rows at a time in project order. Hover over a row for its full source path and names. Click a row to exclude it or include it again. The numbers stay fixed, so skipping row 11 leaves 010 followed by 012.

- Use Up and Down to move the cursor and Ctrl+Space to toggle the current row.
- Use Page Up, Page Down, Home and End to navigate. Ctrl+G or clicking the range opens a row number field. Enter jumps to that row. Esc dismisses the field.
- Apply changes the selected language across all pages. Ctrl+Z undoes the rename in one step. Esc outside the jump field cancels the rename.
