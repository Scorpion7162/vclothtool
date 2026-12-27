# Port an existing FiveM clothing resource

For Durty resources that grzyClothTool cannot match to YDD files, choose **Port for grzy**. Select the resource root and a new destination, review the filenames and press Enter. In grzyClothTool, choose **Open addon** and select the copied shop metadata. Studio drops the trailing `_shop` from a registered filename when the XML confirms the shorter collection name. It updates the matching manifest paths, keeping the metadata and streamed assets byte-identical. Explicit shop registrations are required. Conflicting names cancel the port.

Choose **Port FiveM resource** for an existing resource whose in-game collection names,
drawable indexes and texture assignments need to stay the same. Choose the folder
containing `fxmanifest.lua` or legacy `__resource.lua` and `stream`, then choose a destination. The port keeps
the source folder's relative asset layout and copies the original manifest, shop
metadata, variation YMTs, creature metadata, first-person alternates and streamed
payloads byte for byte. Changing the output folder name leaves the collection IDs
inside those files intact.

For a paired build, select the parent containing `Legacy/<resource>` and
`Enhanced/<resource>`. Each edition needs one resource with the same folder
name. Choose a destination outside the source. Both editions are published
together under the new name. The port checks that streamed YDD, YTD, YLD, YDR and YTYP
filenames match across editions, ignoring case and subfolders. Empty files and
duplicate names in either set stop the port. This check does not convert or
certify Enhanced files.

MCP `preview_port` lists both manifest paths in `manifests` for a paired port.
Pass the exact edition-prefixed path from its file list to `preview_port_file`.
For example, use `Enhanced/wardrobe/fxmanifest.lua` when the destination name
is `wardrobe`.

When both manifests exist, the modern manifest takes precedence. Literal file and data_file references must resolve to copied assets. Wildcard entries remain for the runtime to resolve. The manifest must use static FiveM declarations. Ports support clothing assets and
metadata with the `.ydd`, `.ytd`, `.yld`, `.ymt`, `.meta`, `.yft`, `.ycd`, `.ydr`, `.ytyp` and `.xml`
extensions. A manifest that declares client or server scripts or uses dynamic Lua
is rejected. Unreferenced files outside the supported extensions are skipped.
The source stays in place. A port preserves whichever GTA edition the source
assets target.

Choose **Import folder** when you want to edit the garments, mix collections, or
rebuild under a different collection name. Import groups models, textures,
physics and first-person drawables by their filenames. Building an add-on from
the project allocates new collection-local indexes and generates new metadata.
Shop outfits and custom metadata from an existing resource require a port to
retain their original data.

## Check a local resource

Choose **Issues → External resource checks → Verify resource** and select the resource folder. Streamed filenames and shop collection names can differ in case. If you see **Collection hash differs**, check that the variation YMT belongs to the shop XML. Its collection hash must match the original or lower-case `dlcName`. Renaming a file leaves the stored hash unchanged.

To check a port byte for byte, set `VCLOTHTOOL_PORT_FIXTURE` to the source folder and run
`cargo test pack::port::tests::compare_local_resource -- --ignored --nocapture`.
The test ports into a temporary folder, compares copied files byte for byte and
checks the garment assignments and import warning counts before and after.
