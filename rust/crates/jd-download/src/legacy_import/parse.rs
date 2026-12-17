use super::{
    Error, ExcludedCategory, ExcludedItem, FilterMatchType, HashAlgorithm, ImportedFilterRule,
    ImportedPackagizerRule, ImportedPreferences, LegacyHashInfo, RegexCondition, UnsupportedField,
    safety::{is_credential_property, sanitize_filename},
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct ParsedDownloadList {
    pub root_path: Option<String>,
    pub packages: Vec<ParsedDownloadPackage>,
    pub unsupported_fields: Vec<UnsupportedField>,
    pub excluded_items: Vec<ExcludedItem>,
}

#[derive(Clone, Debug)]
pub struct ParsedDownloadPackage {
    pub name: String,
    pub raw_folder: String,
    pub priority: i32,
    pub comment: Option<String>,
    pub links: Vec<ParsedDownloadLink>,
}

#[derive(Clone, Debug)]
pub struct ParsedDownloadLink {
    pub index: u32,
    pub raw_url: String,
    pub filename: String,
    pub size: Option<u64>,
    pub has_partial_state: bool,
    pub enabled: bool,
    pub priority: i32,
    pub hash_info: Option<LegacyHashInfo>,
}

#[derive(Clone, Debug)]
pub struct ParsedLinkCollector {
    pub packages: Vec<ParsedCrawledPackage>,
    pub unsupported_fields: Vec<UnsupportedField>,
    pub excluded_items: Vec<ExcludedItem>,
}

#[derive(Clone, Debug)]
pub struct ParsedCrawledPackage {
    pub name: String,
    pub links: Vec<ParsedCrawledLink>,
}

#[derive(Clone, Debug)]
pub struct ParsedCrawledLink {
    pub index: u32,
    pub raw_url: String,
    pub filename: String,
    pub enabled: bool,
    pub size: Option<u64>,
}

pub fn parse_priority(raw: Option<&str>) -> i32 {
    match raw.map(str::trim) {
        Some("HIGHEST") => 3,
        Some("HIGHER") => 2,
        Some("HIGH") => 1,
        Some("LOW") => -1,
        Some("LOWER") => -2,
        Some("LOWEST") => -3,
        _ => 0,
    }
}

pub fn parse_hash_info(raw: &str) -> Option<LegacyHashInfo> {
    let parts: Vec<&str> = raw.split('|').collect();
    let (alg_str, trust_str, hex_str) = match parts.as_slice() {
        [alg, trust, hex] => (*alg, *trust, *hex),
        [alg, trust, _forced, hex] => (*alg, *trust, *hex),
        _ => return None,
    };
    let algorithm = match alg_str.trim().to_ascii_uppercase().as_str() {
        "SHA256" | "SHA-256" => HashAlgorithm::Sha256,
        "SHA512" | "SHA-512" => HashAlgorithm::Sha512,
        "SHA1" | "SHA-1" => HashAlgorithm::Sha1,
        "MD5" => HashAlgorithm::Md5,
        _ => return None,
    };
    let expected_len = match algorithm {
        HashAlgorithm::Sha256 => 64,
        HashAlgorithm::Sha512 => 128,
        HashAlgorithm::Sha1 => 40,
        HashAlgorithm::Md5 => 32,
    };
    let hex = hex_str.trim().to_ascii_lowercase();
    if hex.len() != expected_len || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(LegacyHashInfo {
        algorithm,
        hex,
        trustworthy: trust_str.trim() == "1",
    })
}

pub fn parse_download_list(
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<ParsedDownloadList, Error> {
    let mut root_path = None;
    let mut pkg_map: BTreeMap<u32, ParsedDownloadPackage> = BTreeMap::new();
    let mut links_by_pkg: BTreeMap<u32, Vec<ParsedDownloadLink>> = BTreeMap::new();
    let mut unsupported_fields = Vec::new();
    let mut excluded_items = Vec::new();

    for (name, bytes) in entries {
        if name.eq_ignore_ascii_case("extraInfo") {
            let val: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
            root_path = val
                .get("rootPath")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            continue;
        }
        let Some((pkg_idx, link_idx)) = parse_entry_indices(name) else {
            unsupported_fields.push(UnsupportedField {
                source: "downloadList".to_owned(),
                field: name.clone(),
                reason: "unrecognized archive entry name".to_owned(),
            });
            continue;
        };
        let val: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
        let obj = val.as_object().ok_or(Error::InvalidJson)?;
        if let Some(child_idx) = link_idx {
            let link =
                parse_download_link(child_idx, obj, &mut unsupported_fields, &mut excluded_items);
            links_by_pkg.entry(pkg_idx).or_default().push(link);
        } else {
            let pkg = parse_download_package(pkg_idx, obj, &mut unsupported_fields);
            pkg_map.insert(pkg_idx, pkg);
        }
    }

    let mut packages = Vec::with_capacity(pkg_map.len());
    for (idx, mut pkg) in pkg_map {
        if let Some(mut links) = links_by_pkg.remove(&idx) {
            links.sort_by_key(|l| l.index);
            pkg.links = links;
        }
        packages.push(pkg);
    }
    for (orphan_idx, orphan_links) in links_by_pkg {
        unsupported_fields.push(UnsupportedField {
            source: "downloadList".to_owned(),
            field: format!("package_{orphan_idx}"),
            reason: format!(
                "{} orphan link(s) without parent package",
                orphan_links.len()
            ),
        });
    }

    Ok(ParsedDownloadList {
        root_path,
        packages,
        unsupported_fields,
        excluded_items,
    })
}

fn parse_download_package(
    index: u32,
    obj: &Map<String, Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> ParsedDownloadPackage {
    let props = obj.get("properties").and_then(Value::as_object);
    let priority = parse_priority(
        props
            .and_then(|p| p.get("PRIORITY"))
            .and_then(Value::as_str),
    );
    let comment = props
        .and_then(|p| p.get("COMMENT"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if let Some(p) = props {
        for key in p.keys() {
            if !matches!(
                key.as_str(),
                "PRIORITY" | "COMMENT" | "EXPANDED" | "PACKAGE_KEY"
            ) {
                unsupported.push(UnsupportedField {
                    source: format!("downloadList.package.{index}"),
                    field: format!("properties.{key}"),
                    reason: "unsupported package property".to_owned(),
                });
            }
        }
    }
    ParsedDownloadPackage {
        name: obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Imported Package")
            .to_owned(),
        raw_folder: obj
            .get("downloadFolder")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        priority,
        comment,
        links: Vec::new(),
    }
}

fn parse_download_link(
    index: u32,
    obj: &Map<String, Value>,
    unsupported: &mut Vec<UnsupportedField>,
    excluded: &mut Vec<ExcludedItem>,
) -> ParsedDownloadLink {
    let props = obj.get("properties").and_then(Value::as_object);
    let final_state = obj
        .get("finalLinkState")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let current = obj
        .get("current")
        .and_then(Value::as_i64)
        .and_then(|v| u64::try_from(v).ok())
        .unwrap_or(0);
    let has_chunks = obj
        .get("chunkProgress")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let is_finished = final_state
        .as_deref()
        .is_some_and(|s| s.starts_with("FINISHED"));
    let has_partial_state = !is_finished && (has_chunks || current > 0);
    if obj
        .get("propertiesString")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        excluded.push(ExcludedItem {
            category: ExcludedCategory::ProtectedUrl,
            source: format!("downloadList.link.{index}"),
            reason: "encrypted propertiesString excluded".to_owned(),
        });
    }
    let filename = extract_filename(obj, props, index);
    let hash_info = extract_hash_info(props);
    let priority = parse_priority(
        props
            .and_then(|p| p.get("PRIORITY2"))
            .and_then(Value::as_str),
    );
    scan_link_properties(props, index, unsupported, excluded);

    let size = obj
        .get("size")
        .and_then(Value::as_i64)
        .and_then(|v| (v >= 0).then(|| u64::try_from(v).ok()).flatten());

    ParsedDownloadLink {
        index,
        raw_url: obj
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        filename,
        size,
        has_partial_state,
        enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        priority,
        hash_info,
    }
}

fn extract_filename(
    obj: &Map<String, Value>,
    props: Option<&Map<String, Value>>,
    index: u32,
) -> String {
    let candidates = [
        props
            .and_then(|p| p.get("FORCED_FILENAME"))
            .and_then(Value::as_str),
        props
            .and_then(|p| p.get("FINAL_FILENAME"))
            .and_then(Value::as_str),
        obj.get("name").and_then(Value::as_str),
    ];
    for candidate in candidates.into_iter().flatten() {
        if let Some(clean) = sanitize_filename(candidate) {
            return clean;
        }
    }
    format!("imported-link-{index}.bin")
}

fn extract_hash_info(props: Option<&Map<String, Value>>) -> Option<LegacyHashInfo> {
    let p = props?;
    if let Some(raw) = p.get("HASHINFO").and_then(Value::as_str)
        && let Some(parsed) = parse_hash_info(raw)
    {
        return Some(parsed);
    }
    for (key, alg, len) in [
        ("SHA256", HashAlgorithm::Sha256, 64),
        ("SHA1", HashAlgorithm::Sha1, 40),
        ("MD5", HashAlgorithm::Md5, 32),
    ] {
        if let Some(raw) = p.get(key).and_then(Value::as_str) {
            let hex = raw.trim().to_ascii_lowercase();
            if hex.len() == len && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Some(LegacyHashInfo {
                    algorithm: alg,
                    hex,
                    trustworthy: true,
                });
            }
        }
    }
    None
}

fn scan_link_properties(
    props: Option<&Map<String, Value>>,
    index: u32,
    unsupported: &mut Vec<UnsupportedField>,
    excluded: &mut Vec<ExcludedItem>,
) {
    let Some(p) = props else {
        return;
    };
    for key in p.keys() {
        if is_credential_property(key) {
            excluded.push(ExcludedItem {
                category: ExcludedCategory::Credentials,
                source: format!("downloadList.link.{index}.properties.{key}"),
                reason: "credential or password property stripped".to_owned(),
            });
            continue;
        }
        if !matches!(
            key.as_str(),
            "FORCED_FILENAME"
                | "FINAL_FILENAME"
                | "HASHINFO"
                | "SHA256"
                | "SHA1"
                | "MD5"
                | "PRIORITY2"
                | "COMMENT"
                | "VERIFIEDFILESIZE"
                | "FINISHTIME"
                | "DOWNLOADTIME"
                | "LINKDUPEID"
        ) {
            unsupported.push(UnsupportedField {
                source: format!("downloadList.link.{index}"),
                field: format!("properties.{key}"),
                reason: "unsupported link property".to_owned(),
            });
        }
    }
}

pub fn parse_link_collector(
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<ParsedLinkCollector, Error> {
    let mut pkg_map: BTreeMap<u32, ParsedCrawledPackage> = BTreeMap::new();
    let mut links_by_pkg: BTreeMap<u32, Vec<ParsedCrawledLink>> = BTreeMap::new();
    let mut unsupported_fields = Vec::new();
    let mut excluded_items = Vec::new();

    for (name, bytes) in entries {
        if name.eq_ignore_ascii_case("extraInfo") {
            let _: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
            continue;
        }
        let Some((pkg_idx, link_idx)) = parse_entry_indices(name) else {
            unsupported_fields.push(UnsupportedField {
                source: "linkcollector".to_owned(),
                field: name.clone(),
                reason: "unrecognized archive entry name".to_owned(),
            });
            continue;
        };
        let val: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
        let obj = val.as_object().ok_or(Error::InvalidJson)?;
        if let Some(child_idx) = link_idx {
            let link =
                parse_crawled_link(child_idx, obj, &mut unsupported_fields, &mut excluded_items);
            links_by_pkg.entry(pkg_idx).or_default().push(link);
        } else {
            let pkg = ParsedCrawledPackage {
                name: obj
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Imported Inbox Package")
                    .to_owned(),
                links: Vec::new(),
            };
            pkg_map.insert(pkg_idx, pkg);
        }
    }

    let mut packages = Vec::with_capacity(pkg_map.len());
    for (idx, mut pkg) in pkg_map {
        if let Some(mut links) = links_by_pkg.remove(&idx) {
            links.sort_by_key(|l| l.index);
            pkg.links = links;
        }
        packages.push(pkg);
    }

    Ok(ParsedLinkCollector {
        packages,
        unsupported_fields,
        excluded_items,
    })
}

fn parse_crawled_link(
    index: u32,
    obj: &Map<String, Value>,
    unsupported: &mut Vec<UnsupportedField>,
    excluded: &mut Vec<ExcludedItem>,
) -> ParsedCrawledLink {
    if let Some(archive_info) = obj.get("archiveInfo").and_then(Value::as_object)
        && archive_info
            .get("extractionPasswords")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    {
        excluded.push(ExcludedItem {
            category: ExcludedCategory::Credentials,
            source: format!("linkcollector.link.{index}.archiveInfo.extractionPasswords"),
            reason: "archive extraction passwords excluded".to_owned(),
        });
    }
    let dl_obj = obj.get("downloadLink").and_then(Value::as_object);
    let raw_url = dl_obj
        .and_then(|d| d.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let dl_props = dl_obj
        .and_then(|d| d.get("properties"))
        .and_then(Value::as_object);
    scan_link_properties(dl_props, index, unsupported, excluded);
    let filename = obj
        .get("name")
        .and_then(Value::as_str)
        .and_then(sanitize_filename)
        .or_else(|| dl_obj.map(|d| extract_filename(d, dl_props, index)))
        .unwrap_or_else(|| format!("crawled-link-{index}.bin"));
    let size = dl_obj
        .and_then(|d| d.get("size"))
        .and_then(Value::as_i64)
        .and_then(|v| (v >= 0).then(|| u64::try_from(v).ok()).flatten());
    ParsedCrawledLink {
        index,
        raw_url,
        filename,
        enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        size,
    }
}

pub fn parse_packagizer_rules(
    bytes: &[u8],
) -> Result<(Vec<ImportedPackagizerRule>, Vec<UnsupportedField>), Error> {
    let val: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
    let arr = val.as_array().ok_or(Error::InvalidJson)?;
    let mut rules = Vec::new();
    let mut unsupported = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("packagizer-{idx}"), ToOwned::to_owned);
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Unnamed Packagizer Rule")
            .to_owned();
        for flag in [
            "autoStartEnabled",
            "autoForcedStartEnabled",
            "autoAddEnabled",
        ] {
            if obj.get(flag).and_then(Value::as_bool) == Some(true) {
                unsupported.push(UnsupportedField {
                    source: format!("packagizer.{id}"),
                    field: flag.to_owned(),
                    reason: "auto-start and auto-add actions are disabled for safety".to_owned(),
                });
            }
        }
        if obj
            .get("moveto")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
        {
            unsupported.push(UnsupportedField {
                source: format!("packagizer.{id}"),
                field: "moveto".to_owned(),
                reason: "post-download moveto action is not imported automatically".to_owned(),
            });
        }
        rules.push(ImportedPackagizerRule {
            id,
            name,
            enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            stop_after: obj
                .get("stopAfterThisRule")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            filename_filter: parse_regex_filter(obj.get("filenameFilter")),
            hoster_filter: parse_regex_filter(obj.get("hosterURLFilter")),
            source_filter: parse_regex_filter(obj.get("sourceURLFilter")),
            package_name: obj
                .get("packageName")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            download_destination: obj
                .get("downloadDestination")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            priority: obj
                .get("priority")
                .and_then(Value::as_str)
                .map(|p| parse_priority(Some(p))),
            comment: obj
                .get("comment")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
        });
    }
    Ok((rules, unsupported))
}

pub fn parse_filter_rules(
    bytes: &[u8],
) -> Result<(Vec<ImportedFilterRule>, Vec<UnsupportedField>), Error> {
    let val: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
    let arr = val.as_array().ok_or(Error::InvalidJson)?;
    let mut rules = Vec::new();
    let mut unsupported = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("filter-{idx}"), ToOwned::to_owned);
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Unnamed Filter Rule")
            .to_owned();
        if obj
            .get("conditionFilter")
            .and_then(Value::as_object)
            .and_then(|c| c.get("enabled"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            unsupported.push(UnsupportedField {
                source: format!("filter.{id}"),
                field: "conditionFilter".to_owned(),
                reason: "custom Java conditionFilter not supported".to_owned(),
            });
        }
        rules.push(ImportedFilterRule {
            id,
            name,
            enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            accept: obj.get("accept").and_then(Value::as_bool).unwrap_or(false),
            filename_filter: parse_regex_filter(obj.get("filenameFilter")),
            hoster_filter: parse_regex_filter(obj.get("hosterURLFilter")),
            source_filter: parse_regex_filter(obj.get("sourceURLFilter")),
        });
    }
    Ok((rules, unsupported))
}

pub fn parse_general_settings(
    bytes: &[u8],
) -> Result<(ImportedPreferences, Vec<UnsupportedField>), Error> {
    let val: Value = serde_json::from_slice(bytes).map_err(|_| Error::InvalidJson)?;
    let obj = val.as_object().ok_or(Error::InvalidJson)?;
    let mut lower_map: BTreeMap<String, &Value> = BTreeMap::new();
    for (k, v) in obj {
        lower_map.insert(k.to_ascii_lowercase(), v);
    }
    let mut prefs = ImportedPreferences::default();
    let mut unsupported = Vec::new();

    prefs.default_download_folder = lower_map
        .get("defaultdownloadfolder")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    prefs.max_simultaneous_downloads = lower_map
        .get("maxsimultanedownloads")
        .and_then(|v| v.as_u64())
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0);
    let per_host_enabled = lower_map
        .get("maxdownloadsperhostenabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if per_host_enabled {
        prefs.max_downloads_per_host = lower_map
            .get("maxsimultanedownloadsperhost")
            .and_then(|v| v.as_u64())
            .and_then(|v| u16::try_from(v).ok())
            .filter(|&v| v > 0);
    }
    prefs.max_chunks_per_file = lower_map
        .get("maxchunksperfile")
        .and_then(|v| v.as_u64())
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0);
    let speed_enabled = lower_map
        .get("downloadspeedlimitenabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    prefs.download_speed_limit_bytes = if speed_enabled {
        lower_map.get("downloadspeedlimit").and_then(|v| v.as_u64())
    } else {
        Some(0)
    };
    prefs.hash_check_enabled = lower_map.get("hashcheckenabled").and_then(|v| v.as_bool());

    for key in lower_map.keys() {
        match key.as_str() {
            "defaultdownloadfolder"
            | "maxsimultanedownloads"
            | "maxsimultanedownloadsperhost"
            | "maxdownloadsperhostenabled"
            | "maxchunksperfile"
            | "downloadspeedlimit"
            | "downloadspeedlimitenabled"
            | "hashcheckenabled" => {}
            "autostartdownloadoption" => {
                unsupported.push(UnsupportedField {
                    source: "GeneralSettings".to_owned(),
                    field: key.clone(),
                    reason: "auto-start on startup is excluded; imported jobs never auto-start"
                        .to_owned(),
                });
            }
            _ => {
                unsupported.push(UnsupportedField {
                    source: "GeneralSettings".to_owned(),
                    field: key.clone(),
                    reason: "unmapped Java GeneralSettings preference".to_owned(),
                });
            }
        }
    }
    Ok((prefs, unsupported))
}

fn parse_regex_filter(val: Option<&Value>) -> Option<RegexCondition> {
    let obj = val?.as_object()?;
    if !obj.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let pattern = obj.get("regex").and_then(Value::as_str)?.to_owned();
    if pattern.is_empty() {
        return None;
    }
    let match_type = match obj.get("matchType").and_then(Value::as_str) {
        Some("CONTAINS_NOT") => FilterMatchType::ContainsNot,
        Some("EQUALS") => FilterMatchType::Equals,
        Some("EQUALS_NOT") => FilterMatchType::EqualsNot,
        _ => FilterMatchType::Contains,
    };
    Some(RegexCondition {
        pattern,
        use_regex: obj
            .get("useRegex")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        match_type,
    })
}

fn parse_entry_indices(name: &str) -> Option<(u32, Option<u32>)> {
    if let Some((pkg, link)) = name.split_once('_') {
        let p = pkg.parse::<u32>().ok()?;
        let l = link.parse::<u32>().ok()?;
        Some((p, Some(l)))
    } else {
        let p = name.parse::<u32>().ok()?;
        Some((p, None))
    }
}
