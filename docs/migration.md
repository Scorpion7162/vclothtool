# Compare FiveM builds and migrate clothing IDs

Use **Ctrl+K → Migrate clothing IDs**. Choose the old and new static FiveM resources. The application reads local files only. Compare one edition at a time.

- For a normal resource, select the folder containing its manifest and stream directory.
- For a size-split export, select the outer folder containing INSTALL.md and all the resource folders. Selecting a single asset folder can omit other garments, so the tool rejects individual generated shards.
- For a paired export, select the **Legacy** or **Enhanced** directory directly inside the export. Keep the top-level INSTALL.md in place. The tool checks the selected edition and leaves its sibling alone.

When an appearance names a clothing field and also supplies a slot ID, both must agree. For example, `pants` with `componentId` 11 describes two different slots. The migration report flags that field for review. The complete-records file keeps the whole affected outfit unchanged. Correct the conflict in a copy of the export before retrying.

Migration checks split layouts before matching files. If a resource changes during the comparison, start again from a stable copy.

1. Choose an optional UTF-8 JSON, JSON Lines, NDJSON, CSV or TSV export of saved appearances. Cancel this picker to compare builds alone.
2. If your appearance records use global drawable numbers, supply a JSON file describing the two sets of collection offsets. Cancel this picker to process only entries with an explicit collection.
3. Choose a new output folder outside both resources. Allow enough space for a copy of the old resource and up to three copies of the appearance data.
4. Inspect `migration.json` before using the candidate. Review skipped assets, unresolved entries and unmatched new variations. Paths in the review list identify the affected records.

The report lists gender, collection, component or prop slot, drawable and texture for each old variation. Matching requires the same gender, slot, model bytes and external texture bytes. An identical variation at the same ID takes priority. A move requires one unique match. Changed models, re-encoded textures and ambiguous moves require manual review. Embedded-only models use texture 0. Alternate models and nonstandard names are listed separately.

## Affected records

Choose **Affected records** to see one row per top-level appearance record with edits or issues. Search by path, outfit name or status. Each row shows the number of proposed edits and issues. Unchanged records without issues are omitted. One database row can contain several nested outfits.

- **Edits only** means all proposed edits for that record appear in both candidates when two candidates exist.
- **Partial only** means the standard candidate applies the matched edits. The complete-records candidate leaves the whole record unchanged.
- **Needs review** means the record has issues and no proposed edits.

Choose **Inspect** to see just that record’s issues and edits. F2 switches between those tabs. **All records** restores the previous search and page. Two outfits with the same name remain separate. An export without affected records has no extra tab.

The review uses the first non-empty top-level outfit name, label or name, limited to 96 characters. The file path or row number remains the identifier. The app does not add these display labels to the migration report. The original export and candidate still contain the original fields, so keep them private.

## Verify and restore a backup

Starting with 0.1.82, keep **rollback-checks.json** alongside the **rollback** directory. This index records the size and SHA-256 of every original file copied into the backup. Keep a trusted copy of the index separately. The checks detect changes relative to the supplied index. They cannot establish who created it. Older migrations have no index and need manual comparison with trusted originals.

- Choose **Ctrl+K → Verify migration backup** and select the migration folder containing the index. The check reports missing, unexpected or damaged files. Candidate edits are outside its scope.
- Choose **Ctrl+K → Restore migration backup** and select the same migration folder, then give a new destination outside it. Restore checks each file as it copies and publishes the folder only when every check passes. It leaves the migration and any existing deployment alone.
- The restored folder contains **resource** and any original appearance export, offsets or transformation reports supplied to the migration. Keep the resource's original deployment name and layout. A paired backup contains the selected edition only. Restore scripts, configuration and database records from their respective backups and procedures.

Verification and restore recheck the index after reading the files. If the index changes during the check or a backup file fails validation, restore stops without publishing the destination. Wait for syncing to finish, compare the index with your trusted copy and run **Verify migration backup** again. If the mismatch persists, recover the matching index and files from the same trusted backup. Editing the index to match changed files defeats the check.

## Renamed resources

From 0.1.74, new manual and automatic merge reports distinguish collections that inherit the export name from fixed collection names. For example, exporting a project as `summer` before a merge and `winter` afterwards can move a saved outfit from `summer_02` to `winter`. No folder renaming or report edits are needed.

Migration checks each gender against both exported inventories. It excludes fixed collections and checks that the remaining names form the expected page sequence. A missing fixed collection, extra collection or unexpected page stops the migration. The model and texture checks still apply. Keep explicit project and garment collection names unchanged. Older reports have no page information and still require the collection names in their mappings.

## When you merged and then optimised

Choose **Ctrl+K → Migrate merged and optimised IDs**. Select the resource from before the merge and the final optimised resource. Select the trusted optimisation reports together, then the single merge mapping. No export between these steps is needed.

The merge mapping fixes the destination slot. If its model or texture changed, the tool requires an unbroken chain of variation fingerprints to that exact destination. Missing or conflicting proof for a merged variation stops publication. A newly added external texture still needs manual review. Compare separate stages if there were additional merges or collection or ID changes after the merge.

A row can count towards both merged and optimised totals. In migration.json, merged rows retain the merged status and report_steps records the conversion passes. Keep both types of report in the rollback folder.

## After merging duplicate garments

For add-on projects, keep a local FiveM build from immediately before removing duplicates. Export the mapping **before accepting the review**.

1. Choose **Issues → Remove all duplicates**. In **Review duplicate removal**, open **Texture IDs** to check where each exported variation will go. Check **Drawable IDs** and **Saved outfits** for other changes.
2. Choose **Export mapping** or press **Ctrl+S**. Save `merge-impact.json` under a new filename. This exports the proposal only. Choose **Remove all** to apply it, then save the project and build the updated resource. Discard the mapping if you cancel, undo or change the proposal.
3. Choose **Ctrl+K → Migrate merged clothing IDs**. Select the old local resource, the new local resource and then the trusted mapping from that review. Cancel the appearance export picker to compare IDs alone. Inspect `migration.json` before using any candidate.

One removal review can cover several groups. Its version 2 report stores them together in `merge_groups`. Select that one file for the entire operation. **Merge marked garments** still exports a version 1 mapping for a single group. The command accepts either version. A removal with no exported duplicates has no mapping to export.

Keep fixed collection names consistent with the mapping. For separate removal operations, compare each pair of consecutive builds with its own mapping. If optimisation followed removal, use **Migrate merged and optimised IDs** as described above. If **Optimise entire pack** performed the merges itself, use [the optimisation report](#migrate-after-optimisation).

The report identifies which copy you kept when identical garments swap IDs. The tool checks the model and texture bytes against both resources, reserves the merged slots and matches the remaining garments separately. The mapping alone cannot prove which identical copy you intended to keep. Only use a report from the merge you applied.

Check **Review** for garments that gained an external texture. These stay unresolved. A copy of the mapping is saved in `rollback/merge-impact.json`.

## Migrate after optimisation

When an accepted **Optimise entire pack** operation merged add-on garments or changed the model or texture bytes, choose **Ctrl+K → Migrate optimised clothing IDs**. Select the two resources, then the `optimisation.json` generated by that operation. Continue with the appearance export and offsets as above. Choose only reports you trust. Each contains original file paths and the mapping information used to propose edits. A modified report could direct an incorrect edit.

- From 0.1.29, the report records fingerprints of complete variations before and after conversion. Each includes gender, slot, model and external texture when present. No source paths in the report are opened.
- From 0.1.73, the optimiser records every accepted automatic add-on merge in `merge_groups`, even if no textures were converted. Use the single `optimisation.json` for the whole operation. No separate merge mapping is needed. Retained variations and moved textures have explicit destinations. The tool checks both resources against those destinations before matching remaining slots. This distinguishes multiple groups with identical files. `merged` counts source variations including retained slots. An optimised variation can also count as merged.
- Keep the fixed collection names and export layout used by the impact preview. Inherited names can change with the resource. A missing slot, stale mapping or unverified conversion stops publication. Compare separate merge operations using their intermediate builds. A single optimisation operation may include many groups.
- For slots outside a merge, exact matching takes priority. When no original match exists, an optimised match requires a recorded link to a single target with the same gender, slot and texture arrangement. Review rows marked `optimised` in `migration.json`. Unresolved and ambiguous entries stay unchanged.
- In 0.1.38, copy the reports from successive passes into one folder with distinct filenames. Ctrl+click them in the report picker in any order. Select up to 32 files, each up to 64 MiB and together up to 256 MiB. Use reports from the same project history. The tool follows the fingerprints and uses each pass at most once per variation. The 0.1.37 installer accepts one report.
- In the mapping view, **optimised · 2 passes** indicates two conversions. In `migration.json`, `optimisation_reports` lists the retained rollback copies. A variation with `report_steps` of `[2, 1]` followed the second report then the first. A single report still uses `rollback/optimisation.json`.
- Conflicting or circular conversions, multiple matching destinations and missing links require manual review. Check the unresolved entries before using the candidate. An edit or export override outside the recorded conversions can also break the chain.
- The rollback folder retains every supplied report. Inputs are compared with the staged copies again before publication. If a file changed, repeat the comparison using a stable copy. Linked resource folders must be replaced with independent copies before migration.

## CSV database exports

Version 0.1.46 reads comma-separated or semicolon-separated `.csv` files and tab-separated `.tsv` files. Version 0.1.45 reads comma-separated CSV. Export as UTF-8 with a header row and an optional UTF-8 BOM.

For CSV, the first row determines the separator. Quote headings containing commas or semicolons. The editor rejects mixed unquoted separators in the header. Quote JSON cells and double their internal quotation marks. For TSV, a JSON object or array can also be written directly in a single cell. Use actual tabs between columns. Keep raw JSON on one line without literal tabs, or quote the field using CSV rules. Edited fields retain their original separator and TSV quoting style.

Use up to 4,096 columns and 64 MiB per file. Include at least one JSON column named `skin`, `appearance`, `outfit`, `components`, `props`, `outfitdata`, `outfit_data` or `data`. Header matching ignores case. The tool reads optional `model`, `gender` and `sex` columns to identify the character. A blank field supplies no identity.

For example, this outfit references the fourth drawable in a collection, with the IDs stored as text.

```csv
identifier,sex,outfitData
000123,1,"{""pants"":{""collection"":""original"",""item"":""003"",""texture"":""00""}}"
```

The output keeps the original header, blank lines, line endings and unrelated fields. Only JSON cells with matched edits are rewritten. Review paths such as `/row/1/outfitdata/pants` count nonblank records after the header. Quoted multiline cells belong to one record. A malformed JSON cell is flagged and kept intact. Invalid CSV structure or duplicate column names stop publication.

## Appearance records

Use a JSON array or object, or one object per nonblank line for .jsonl and .ndjson. The size limit is 64 MiB. For line-based exports, /line/N identifies the original line starting at 1. Export only the records needed. The tool accepts component and prop arrays such as those in illenium-appearance and fivem-appearance, qb-clothing item/texture pairs, and common ESX skinchanger fields. JSON-encoded skin and outfit columns are recognised. The model field accepts freemode names and signed or unsigned decimal hashes, including numbers stored as strings. A parent sex field of 0 or 1 can identify male or female clothing in nested records. An unrecognised explicit model leaves those clothing entries for review. This is a field-based conversion. Custom fields and unsupported appearance data require manual checks. Drawable and texture IDs can be integers or decimal strings. Numeric strings stay strings and retain leading zero padding where possible. An unequipped drawable of `-1` is left alone. SQL dumps are unsupported.

```json
[
  {
    "model": "mp_f_freemode_01",
    "components": [
      {"component_id": 4, "collection": "original", "drawable": 2, "texture": 0}
    ]
  },
  {"gender":"female", "skin":{"pants":{"item":502,"texture":0}}},
  {"sex":1, "pants_1":502, "pants_2":0}
]
```

Global drawable IDs depend on load order. Use verified offsets for each gender and slot in both configurations. For example, the following offsets identify 502 as drawable 2 in the old collection. If the matching variation moves to drawable 3 in the replacement collection, the global result is 603.

```json
{
  "old": [{"gender":"female","slot":"lowr","collection":"original","first":500,"count":8}],
  "new": [{"gender":"female","slot":"lowr","collection":"replacement","first":600,"count":8}]
}
```

## Collection names and paired IDs

When the old resource contains hair for the character’s gender, the converter checks `hair.style` and `hair.texture` together. It preserves dye fields such as `color` and `highlight`. The hair object can inherit `model`, `gender` or `sex` from its parent. Use `sex` 0 for male or 1 for female.

For a local hairstyle, put the collection name inside the hair object, as in `{"sex":1,"hair":{"collection":"original","style":2,"texture":0,"color":7,"highlight":13}}`. With no collection name, or with both a name and a collection index, `style` is global and requires old and new offsets for the `hair` slot.

The converter also accepts qb-clothing’s `hair.item` with `hair.texture`. If the same hair object contains `style` alongside `item` or `drawable`, it leaves the conflicting fields unchanged and flags the record for review.

In 0.1.44 the converter accepts a short collection suffix such as `original` or a full stream namespace such as `mp_f_freemode_01_original`. For a prop use `mp_f_freemode_01_p_original`. Use an empty suffix for the base collection. The same rules apply to the offsets file. Names are matched case-insensitively. The export retains the short or full form and the original field spelling. A full name still requires a matching character identity.

Use one spelling per field. The component and prop keys accept `component_id` or `componentId`, and `prop_id` or `propId`. The collection key accepts `collection`, `collection_name` or `collectionName`. Conflicting identities, ambiguous names and repeated aliases are flagged for review.

- With a collection name only, the drawable is local to that collection.
- Without a collection name, the drawable is global and needs offsets.
- With a collection name and `collectionIndex` or `collection_index`, the converter expects that index to be the local drawable, and the drawable field to be global. Supply both old and new offsets. The old global ID must identify the same collection and local index. Otherwise the record is flagged and that entry stays unchanged. Verify that your export follows this convention before using the result.

For example, with the offsets above, `"drawable":"0502"` and `"collectionIndex":"002"` in `mp_f_freemode_01_original` become `"drawable":"0603"` and `"collectionIndex":"003"` in `mp_f_freemode_01_replacement` if the variation moved to local drawable 3. The edit report includes both numbers.

Unknown global ranges are left unchanged. Entries outside the chosen resource can appear in the review list.

## Check ambiguous records

If an entry contains both `item` and `drawable`, migration leaves the entry unchanged even when the IDs agree. The same applies to an ESX `arms` number or string alongside `arms_1`. In **Needs review**, inspect the reported path. Keep the field your appearance script reads in a copy of the export, then rerun migration.

An unknown or conflicting character model leaves the affected record and its nested outfits unchanged. Review the reported paths before using the candidate. Duplicate JSON keys or numbers that cannot be preserved stop conversion of the input document. When the problem is inside a JSON string, the editor keeps that field intact and flags it for review. Export large account identifiers as strings.

## Keep records together

In 0.1.44, if one appearance record contains both a matched change and a review issue, the tool creates two alternatives. Use only one.

- **complete-records** leaves the entire affected record unchanged. For example, if trousers move but the hat cannot be matched, both keep their previous IDs. A missing or malformed component or prop ID also holds back the record, including when a clothing list is stored as a JSON string. Other records with verified changes still migrate.
- **candidate** applies every matched change. In this example the trousers move and the hat stays unchanged.

Both files use the original export format. A record is one CSV or TSV row including all its JSON columns, one JSON Lines or NDJSON object, one top-level JSON array element or a whole single-object JSON export. A single object wrapping multiple outfits is treated as one record. CSV and TSV rows and line-based records left untouched keep their original bytes. JSON arrays may be reformatted.

Check **Needs review** for unresolved fields. Filter **Outfit edits** by `Partial only` to see changes included only in **candidate**. Those edits have `held_back` set to true in `appearance-edits.json`. In `migration.json`, `held_records` lists the affected paths (an empty string denotes the root object), `held_edits` counts the excluded changes and `complete_records_candidate` names the alternative file. When the two exports would be identical, only **candidate** is written.

Review both the mapping and the original outfit before deployment. An unchanged ID can point to different clothing in the new build. Custom fields the tool cannot recognise may still require manual checks.

## Rollback

The tool never updates a database or deployment. The new folder contains the proposed appearance export in `candidate.json`, `candidate.jsonl`, `candidate.ndjson`, `candidate.csv` or `candidate.tsv` if supplied. Inspect `appearance-edits.json` for each field path and the old and new IDs. A null collection or a separate `collection_index` indicates a global drawable. The rollback folder also contains a copy of any supplied offsets file. Compare it with the original, especially if any entries need review. Test changes on a private copy first. The candidate can contain partial migrations.

Keep the output private. The `rollback` folder contains the original appearance export byte for byte and a copy of supported static assets and manifest in `resource`. For split packs, the rollback copy preserves the original group folders and installation guide. For paired packs, only the selected edition is copied. Keep the other edition separately. To undo a later manual deployment, restore the static resource using the previous folder name and restore the original export through the database import workflow. Preserve separate backups of scripts, configuration and live data.

### Reviewing changes in the app

After the output is saved, the review opens on the first non-empty tab. **Needs review** lists unmatched old IDs, skipped files and appearance records with problems. **Outfit edits** shows each changed field, **ID mapping** lists confirmed pairs and **New assets** lists target IDs without a source match. Numbers are drawable / texture. Type to filter either column, use F2 to cycle tabs, arrow keys to change pages and Esc to close. Closing the review leaves the candidate and rollback copies on disk.
