# Custom peds and decorations

Choose **Inspect ped or makeup** and select a directory containing prepared Legacy assets. Choose **Build ped or makeup** with the same input and a new destination folder. Its parent must exist. You may provide either group below or both together.

## Example input

    input/
      peds.meta
      ink_overlays.xml
      shop_tattoo.meta
      stream/
        scout.yft
        scout.ydd
        scout.ytd
        scout.ymt
        ink.ytd

The scanner visits subfolders recursively. Each recognized filename must be unique across the tree, ignoring ASCII case. Use letters A–Z or a–z, digits, underscores, hyphens, dots, carets and @ signs. The builder lowercases filenames and flattens the hierarchy. It copies XML and META files to the resource root and YFT, YDD, YTD, YMT and optional YLD files into stream. Keep unrelated files in a separate directory. Unrecognized XML or META documents stop the build. Other extensions, including existing scripts and manifests, are ignored.

## Custom ped

Supply a UTF-8 peds.meta document with root CPedModelInfo__InitDataList. Every InitDatas/Item/Name must match a complete set of files. For Scout, supply scout.ydd, scout.ytd, scout.ymt and scout.yft. A ped with separate streamed component filenames alone does not satisfy this convention.

The inspector reads the Legacy RSC7 envelopes, checks texture dictionary entries and follows the [fragment drawable](https://github.com/dexyfex/CodeWalker/blob/master/CodeWalker.Core/GameFiles/Resources/Frag.cs) to its [skeleton](https://github.com/dexyfex/CodeWalker/blob/master/CodeWalker.Core/GameFiles/Resources/Drawable.cs). It requires a nonempty bone array and a parent table with at least one root (0xffff). Every other bone must point to an earlier index. The summary includes the bone count. Supply a finished rig and matching model. Skin weights, transforms, animations and YMT semantics require separate verification.

## Head and torso decorations

Supply a UTF-8 XML document such as ink_overlays.xml with root PedDecorationCollection and a direct nameHash child such as ink_overlays. Each presets/Item needs the following text fields.

| Field | Example | Meaning |
| --- | --- | --- |
| nameHash | ink_a | Unique preset within the collection |
| txdHash | ink | Filename stem of ink.ytd |
| txtHash | mark | Texture name inside that dictionary |
| type | TYPE_TATTOO | Supplied decoration type |
| zone | ZONE_HEAD | Supplied body zone |

For a torso tattoo, add a second item with its own nameHash and ZONE_TORSO. Preserve the original placement, rotation, scale, gender and other game fields. The inspector checks named references and reports type and zone. It does not validate all values, place artwork or handle a separate makeup shop schema.

An optional shop_tattoo.meta must include at least one Item with a preset. Each such Item needs a collection and preset matching the collection and item nameHash values. Use text names for all references. Comparisons ignore ASCII case.

## Output verification

The builder creates fxmanifest.lua with [FiveM data file registrations](https://docs.fivem.net/docs/game-references/data-files/) for the supplied PED_METADATA_FILE, PED_OVERLAY_FILE and TATTOO_SHOP_DLC_FILE inputs. It re-inspects staged files before publishing. Existing destinations are refused.

Run cargo test extras::tests to check both structural fixtures. Tests compare the output file set, manifest and copied bytes, reopen each package and exercise invalid references and a broken skeleton. Synthetic payloads omit render geometry and other game data. Verify the finished resource in FiveM by spawning the ped, checking animation and applying each named decoration on its intended body zone.

## Freemode face overlays

**Makeup from PNG** replaces the diffuse entry of an existing Legacy mp_fm_faov_*.ytd and tests the saved copy for transparency before publishing. The dictionary stem must match the diffuse entry. Prepared replacement dictionaries can also be inspected and packaged as a group. Their manifest has no PED_OVERLAY_FILE registration because they use existing facial slots.

The [FiveM data-file list](https://docs.fivem.net/docs/game-references/data-files/) and [facial overlay mounter proposal](https://github.com/citizenfx/fivem/pull/4152) distinguish facial slot metadata from tattoo collections. The packager rejects CPedFacialOverlays instead of registering it as a tattoo.
