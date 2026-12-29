use super::*;
use crate::{port_view, progress};
use serde::de::{
    DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor,
};
use std::{fs::File, io::BufReader, path::PathBuf};

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1,"pattern":r"\S"});
    vec![
        tool(
            "migrate_clothing_ids",
            "Compare two offline FiveM resources. Save an ID map, rollback copy and optional appearance candidates to a new private folder. Review before use. Supply trusted reports for converted or merged assets.",
            false,
            json!({
                "old_resource":path, "new_resource":path, "destination":path,
                "appearances":{"type":"string","minLength":1,"description":"Local JSON, JSONL, NDJSON, CSV or TSV export."},
                "offsets":{"type":"string","minLength":1,"description":"Old and new collection offsets JSON for global IDs. Requires appearances."},
                "optimisation_reports":{"type":"array","minItems":1,"maxItems":32,"uniqueItems":true,"items":path},
                "merge_report":path
            }),
            &["old_resource", "new_resource", "destination"],
        ),
        tool(
            "inspect_migration",
            "Page a saved migration folder. Filter mapping rows by status. Use unresolved for all IDs without a verified match.",
            true,
            json!({
                "source":path,
                "section":{"type":"string","enum":["mapping","review","appearance_edits","held_records","unmatched_new","skipped_old","skipped_new"],"default":"mapping"},
                "status":{"type":"string","enum":["unresolved","ambiguous","missing_or_modified","appearance_changed","conflicting_reports","cyclic_reports","moved","unchanged","optimised","merged"]},
                "offset":{"type":"integer","minimum":0,"default":0},
                "limit":{"type":"integer","minimum":1,"maximum":500,"default":100}
            }),
            &["source"],
        ),
        tool(
            "check_migration_backup",
            "Verify all files in a trusted migration folder against rollback-checks.json. Supply destination to restore verified copies outside the source in a new folder. No live deployment.",
            false,
            json!({"source":path,"destination":path}),
            &["source"],
        ),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let path = |key: &str| {
        args[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(Path::new)
            .with_context(|| format!("Expected nonempty {key}"))
    };
    let optional = |key: &str| args.get(key).map(|_| path(key)).transpose();
    match name {
        "migrate_clothing_ids" => {
            let appearances = optional("appearances")?;
            let offsets = optional("offsets")?;
            ensure!(
                offsets.is_none() || appearances.is_some(),
                "offsets requires appearances"
            );
            if let Some(file) = appearances {
                let ext = file
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or_default();
                ensure!(
                    ["json", "jsonl", "ndjson", "csv", "tsv"]
                        .iter()
                        .any(|v| ext.eq_ignore_ascii_case(v)),
                    "Expected a JSON, JSONL, NDJSON, CSV or TSV appearance export"
                );
            }
            let reports = args
                .get("optimisation_reports")
                .map(serde::Deserialize::deserialize)
                .transpose()?
                .unwrap_or_else(Vec::<PathBuf>::new);
            let summary = port_view::migrate_files(
                path("old_resource")?,
                path("new_resource")?,
                appearances,
                offsets,
                (&reports, optional("merge_report")?),
                path("destination")?,
                None,
            )?;
            text_content(&summary)
        }
        "inspect_migration" => {
            let (offset, limit) = page_args(args, 100, 500)?;
            let section = args["section"].as_str().unwrap_or("mapping");
            let status = args["status"].as_str();
            ensure!(
                section == "mapping" || status.is_none(),
                "status applies only to mapping"
            );
            let edits = section == "appearance_edits";
            let source = path("source")?;
            let report = source.join("migration.json");
            ensure!(
                project::store::unlinked(&report)?.is_some_and(|m| m.is_file()),
                "Choose a migration folder containing migration.json"
            );
            let file = if edits {
                let file = source.join("appearance-edits.json");
                ensure!(
                    project::store::unlinked(&file)?.is_some_and(|m| m.is_file()),
                    "No appearance edits report in this migration"
                );
                file
            } else {
                report
            };
            let mut parser =
                serde_json::Deserializer::from_reader(BufReader::new(File::open(file)?));
            let page = Page {
                section,
                status,
                offset,
                limit,
            };
            let (total, rows) = if edits {
                parser.deserialize_seq(page)
            } else {
                parser.deserialize_map(page)
            }
            .context("Reading migration report")?;
            parser.end()?;
            let next = offset.saturating_add(rows.len() as u64);
            text_content(
                &json!({"section":section,"total":total,"offset":offset,"next_offset":(next < total).then_some(next),"rows":rows}),
            )
        }
        "check_migration_backup" => {
            let destination = optional("destination")?;
            let count = port_view::check_backup(path("source")?, destination)?;
            text_content(&json!({"verified":true,"files":count,"destination":destination}))
        }
        _ => anyhow::bail!("Unknown migration tool"),
    }
}

// Reports can span an entire server. Retain only the requested rows, even for deep pages.
#[derive(Clone, Copy)]
struct Page<'a> {
    section: &'a str,
    status: Option<&'a str>,
    offset: u64,
    limit: u64,
}

impl<'de> DeserializeSeed<'de> for Page<'_> {
    type Value = (u64, Vec<Value>);
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Page<'_> {
    type Value = (u64, Vec<Value>);

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "migration report with a {} array", self.section)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut result = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == self.section {
                if result.is_some() {
                    return Err(A::Error::custom("Duplicate migration section"));
                }
                result = Some(map.next_value_seed(self)?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        result.ok_or_else(|| A::Error::custom("Missing migration section"))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut total = 0;
        let mut rows = Vec::new();
        loop {
            progress::checkpoint().map_err(A::Error::custom)?;
            let selected = total >= self.offset && (rows.len() as u64) < self.limit;
            if self.status.is_none() && !selected {
                if seq.next_element::<IgnoredAny>()?.is_none() {
                    break;
                }
            } else {
                let Some(row) = seq.next_element::<Value>()? else {
                    break;
                };
                let matches = match self.status {
                    Some("unresolved") => row.get("new").is_some_and(Value::is_null),
                    Some(status) => row["status"] == status,
                    None => true,
                };
                if !matches {
                    continue;
                }
                if selected {
                    rows.push(row);
                }
            }
            total += 1;
        }
        Ok((total, rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn invoke(name: &str, args: Value) -> Result<Value> {
        let content = super::super::call(&json!({"name":name,"arguments":args}))?;
        Ok(serde_json::from_str(content["text"].as_str().unwrap())?)
    }

    fn resource(root: &Path, id: u32, texture: &[u8]) -> Result<()> {
        let stream = root.join("stream");
        fs::create_dir_all(&stream)?;
        fs::write(
            root.join("fxmanifest.lua"),
            "fx_version 'cerulean'\ngame 'gta5'\n",
        )?;
        let prefix = "mp_f_freemode_01_pack^lowr";
        fs::write(stream.join(format!("{prefix}_{id:03}_u.ydd")), b"model")?;
        fs::write(
            stream.join(format!("{prefix}_diff_{id:03}_a_uni.ytd")),
            texture,
        )?;
        Ok(())
    }

    #[test]
    fn inspection_filters_conflicting_and_cyclic_reports() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mapping = json!([
            {"new":null,"status":"conflicting_reports"},
            {"new":null,"status":"cyclic_reports"},
            {"new":{},"status":"moved"}
        ]);
        fs::write(
            tmp.path().join("migration.json"),
            json!({"mapping":mapping}).to_string(),
        )?;
        for index in 0..2 {
            let page = invoke(
                "inspect_migration",
                json!({"source":tmp.path(),"status":mapping[index]["status"]}),
            )?;
            assert_eq!(page["total"], 1);
            assert_eq!(page["rows"][0], mapping[index]);
        }
        let unresolved = invoke(
            "inspect_migration",
            json!({"source":tmp.path(),"status":"unresolved"}),
        )?;
        assert_eq!(unresolved["total"], 2);
        Ok(())
    }

    #[test]
    fn inspection_rejects_damaged_reports_and_ambiguous_sections() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let report = tmp.path().join("migration.json");
        for invalid in [
            r#"{"mapping":[{}, {"status":"merged"}"#,
            r#"{"mapping":[],"mapping":[]}"#,
            r#"{"mapping":{}}"#,
            r#"{"review":[]}"#,
            r#"{"mapping":[]} {}"#,
        ] {
            fs::write(&report, invalid)?;
            assert!(invoke("inspect_migration", json!({"source":tmp.path(),"limit":1})).is_err());
        }
        Ok(())
    }

    #[test]
    fn offline_candidates_paging_and_verified_rollback() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let (old, new, dest) = (root.join("old"), root.join("new"), root.join("result"));
        resource(&old, 0, b"removed")?;
        resource(&old, 1, b"kept")?;
        resource(&new, 2, b"kept")?;
        let db = root.join("outfits.json");
        let offsets = root.join("offsets.json");
        let base = |first: u32| json!([{"gender":"female","collection":"pack","slot":"lowr","first":first,"count":3}]);
        fs::write(
            &offsets,
            json!({"old":base(100),"new":base(200)}).to_string(),
        )?;
        let original =
            json!([{"sex":1,"pants_1":101,"pants_2":0},{"sex":1,"pants_1":100,"pants_2":0}])
                .to_string();
        fs::write(&db, &original)?;
        let args = json!({"old_resource":old,"new_resource":new,"destination":dest,"appearances":db,"offsets":offsets});
        let report = invoke("migrate_clothing_ids", args.clone())?;
        assert_eq!(report["unresolved"], 1);
        assert_eq!(report["moved"], 1);
        assert_eq!(report["changed"], 1);
        assert!(invoke("migrate_clothing_ids", args).is_err());
        let candidate: Value = serde_json::from_slice(&fs::read(dest.join("candidate.json"))?)?;
        assert_eq!(candidate[0]["pants_1"], 202);
        assert_eq!(candidate[1]["pants_1"], 100);
        assert_eq!(fs::read_to_string(db)?, original);
        let page = |args: Value| invoke("inspect_migration", args);
        let first = page(json!({"source":dest,"limit":1}))?;
        assert_eq!(first["total"], 2);
        assert_eq!(first["next_offset"], 1);
        let last = page(json!({"source":dest,"offset":first["next_offset"]}))?;
        assert!(last["next_offset"].is_null());
        assert_eq!(last["rows"][0]["status"], "moved");
        assert_eq!(
            page(json!({"source":dest,"status":"unresolved"}))?["rows"],
            first["rows"]
        );
        assert_eq!(
            page(json!({"source":dest,"section":"appearance_edits"}))?["rows"][0]["new"]["drawable"],
            202
        );
        assert_eq!(
            page(json!({"source":dest,"offset":u64::MAX}))?["rows"],
            json!([])
        );
        for section in [
            "review",
            "held_records",
            "unmatched_new",
            "skipped_old",
            "skipped_new",
        ] {
            assert!(page(json!({"source":dest,"section":section}))?["rows"].is_array());
        }
        for invalid in [
            json!({"section":"review","status":"moved"}),
            json!({"limit":0}),
            json!({"status":"bad"}),
            json!({"section":"../rollback"}),
        ] {
            let mut arg = invalid;
            arg["source"] = json!(dest);
            assert!(page(arg).is_err());
        }
        let check = |args: Value| invoke("check_migration_backup", args);
        let count = check(json!({"source":dest}))?["files"].clone();
        let out = root.join("restored");
        let restore = json!({"source":dest,"destination":out});
        assert_eq!(check(restore.clone())?["files"], count);
        assert_eq!(fs::read_to_string(out.join("original.json"))?, original);
        assert!(check(restore).is_err());
        assert!(check(json!({"source":dest,"destination":dest.join("nested")})).is_err());
        fs::write(dest.join("rollback/original.json"), b"[]")?;
        let failed = root.join("failed");
        assert!(check(json!({"source":dest,"destination":failed})).is_err());
        assert!(!failed.exists());
        Ok(())
    }

    #[test]
    fn trusted_conversions_and_merges_require_consistent_reports() -> Result<()> {
        use sha2::{Digest, Sha256};
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let (old, new, dest) = (root.join("old"), root.join("new"), root.join("result"));
        resource(&old, 0, b"raw")?;
        resource(&old, 1, b"raw")?;
        resource(&new, 0, b"converted")?;
        let key = |texture: &[u8]| {
            crate::pack_optimise::variation_key(
                "female",
                "lowr",
                &Sha256::digest(b"model").into(),
                Some(&Sha256::digest(texture).into()),
            )
        };
        let report = root.join("optimisation.json");
        fs::write(
            &report,
            json!({"variation_links":[[key(b"raw"),key(b"converted")]]}).to_string(),
        )?;
        let merge = root.join("merge-impact.json");
        let id = |n: u32| json!({"collection":"pack","drawable":n,"texture":0});
        let entry = |n: u32| json!({"source_row":n,"source_variation":0,"target_variation":0,"before":id(n),"after":id(0),"check_appearance":false});
        fs::write(&merge,json!({"version":1,"gender":"female","slot":"lowr","keep_before":0,"mappings":[entry(0),entry(1)]}).to_string())?;
        let migrate = |options: Value| {
            let mut args = json!({"old_resource":old,"new_resource":new,"destination":dest});
            args.as_object_mut()
                .unwrap()
                .extend(options.as_object().unwrap().clone());
            invoke("migrate_clothing_ids", args)
        };
        for options in [
            json!({"merge_report":merge}),
            json!({"optimisation_reports":[report,report]}),
            json!({"optimisation_reports":[]}),
            json!({"offsets":report}),
            json!({"appearances":"players.sql"}),
            json!({"destination":old.join("output")}),
        ] {
            assert!(migrate(options).is_err());
            assert!(!dest.exists());
        }
        let result = migrate(json!({"merge_report":merge,"optimisation_reports":[report]}))?;
        assert_eq!(result["merged"], 2);
        assert_eq!(result["optimised"], 2);
        assert!(result["candidate"].is_null());
        assert!(
            invoke(
                "inspect_migration",
                json!({"source":dest,"section":"appearance_edits"})
            )
            .is_err()
        );
        let rows = invoke(
            "inspect_migration",
            json!({"source":dest,"status":"merged","limit":1}),
        )?;
        assert_eq!(rows["rows"][0]["report_steps"], json!([1]));
        assert_eq!(rows["next_offset"], 1);
        Ok(())
    }
}
