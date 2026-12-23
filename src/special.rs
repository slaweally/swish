//! Rules that edit a file instead of deleting it: browser databases, JSON, INI.
//! Ported from BleachBit's Special.py. Bookmarks are always kept.
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub enum Special {
    Vacuum,
    ChromeHistory,
    ChromeFavicons,
    ChromeAutofill,
    ChromeKeywords,
    ChromeDatabasesDb,
    MozillaHistory,
    MozillaFavicons,
    Json(String),
    Ini {
        section: String,
        param: Option<String>,
    },
    OfficeHistory,
}

impl Special {
    pub fn from_command(cmd: &str, a: &roxmltree::Node) -> Option<Special> {
        let at = |n: &str| a.attribute(n).unwrap_or("").to_string();
        Some(match cmd {
            "sqlite.vacuum" => Special::Vacuum,
            "chrome.history" => Special::ChromeHistory,
            "chrome.favicons" => Special::ChromeFavicons,
            "chrome.autofill" => Special::ChromeAutofill,
            "chrome.keywords" => Special::ChromeKeywords,
            "chrome.databases_db" => Special::ChromeDatabasesDb,
            "mozilla.url.history" => Special::MozillaHistory,
            "mozilla.favicons" => Special::MozillaFavicons,
            "json" => Special::Json(at("address")),
            "ini" => Special::Ini {
                section: at("section"),
                param: Some(at("parameter")).filter(|p| !p.is_empty()),
            },
            "office_registrymodifications" => Special::OfficeHistory,
            _ => return None,
        })
    }

    /// How many rows/entries would be removed, without changing the file.
    pub fn preview(&self, path: &Path) -> Result<usize, String> {
        self.run(path, false)
    }

    /// Cleans the file and returns how many rows/entries were removed.
    pub fn apply(&self, path: &Path) -> Result<usize, String> {
        self.run(path, true)
    }

    fn run(&self, path: &Path, apply: bool) -> Result<usize, String> {
        match self {
            Special::Vacuum if !apply => Ok(1), // one database to compact
            Special::Json(addr) => clean_json(path, addr, apply),
            Special::Ini { section, param } => clean_ini(path, section, param.as_deref(), apply),
            Special::OfficeHistory => clean_office(path, apply),
            _ => run_sqlite(self, path, apply),
        }
    }
}

// ---------- SQLite ----------

enum Op {
    Del(&'static str, String),
    Sql(String),
    /// Delete rows of `table` whose `id` is in the list.
    DelIds(&'static str, Vec<i64>),
}

fn has(conn: &Connection, schema: &str, table: &str) -> bool {
    conn.query_row(
        &format!("select 1 from {schema}.sqlite_master where type='table' and name=?1"),
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

fn bookmark_urls(path: &Path) -> Vec<String> {
    fn walk(n: &Value, out: &mut Vec<String>) {
        match n.get("type").and_then(Value::as_str) {
            Some("folder") => n["children"]
                .as_array()
                .into_iter()
                .flatten()
                .for_each(|c| walk(c, out)),
            Some("url") => out.extend(n["url"].as_str().map(str::to_string)),
            _ => {}
        }
    }
    let mut out = vec![];
    let Some(js) = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
    else {
        return out;
    };
    for root in js["roots"].as_object().into_iter().flat_map(|r| r.values()) {
        walk(root, &mut out);
    }
    out
}

fn sibling(path: &Path, name: &str) -> Option<std::path::PathBuf> {
    Some(path.parent()?.join(name)).filter(|p| p.exists())
}

fn origin(url: &str) -> String {
    let u = url.strip_prefix("fake-favicon-uri:").unwrap_or(url);
    match u.split_once("://") {
        Some((scheme, rest)) => format!(
            "{scheme}://{}",
            rest.split(['/', '?', '#']).next().unwrap_or("")
        ),
        None => u.to_string(),
    }
}

fn all_rows(tables: &[&'static str]) -> Vec<Op> {
    tables.iter().map(|t| Op::Del(t, String::new())).collect()
}

fn run_sqlite(kind: &Special, path: &Path, apply: bool) -> Result<usize, String> {
    let flags = if apply {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let conn = Connection::open_with_flags(path, flags).map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_millis(1500))
        .map_err(|e| e.to_string())?;
    // overwrite deleted content with zeros so it cannot be carved out of the file
    conn.pragma_update(None, "secure_delete", "ON").ok();
    // never touch a database that is already damaged, and never start a rewrite the disk cannot hold
    // (VACUUM needs about the file's size in free space)
    if apply {
        let ok: String = conn
            .query_row("pragma quick_check(1)", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if ok != "ok" {
            return Err("database check failed".into());
        }
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if free_bytes(path).is_some_and(|f| f < size.saturating_mul(2).saturating_add(1 << 20)) {
            return Err("not enough free disk space".into());
        }
    }
    let e = |e: rusqlite::Error| e.to_string();
    let m = |t: &str| has(&conn, "main", t);

    let mut ops: Vec<Op> = vec![];
    match kind {
        Special::Vacuum => {}
        Special::ChromeHistory => {
            conn.execute_batch("create temp table keep(url text)")
                .map_err(e)?;
            for u in sibling(path, "Bookmarks")
                .map(|b| bookmark_urls(&b))
                .unwrap_or_default()
            {
                conn.execute("insert into keep values (?1)", [u])
                    .map_err(e)?;
            }
            if m("urls") {
                ops.push(Op::Del(
                    "urls",
                    "where url not in (select url from keep)".into(),
                ));
                ops.push(Op::Sql(
                    "update urls set visit_count=0, typed_count=0, last_visit_time=0".into(),
                ));
            }
            ops.extend(all_rows(&[
                "visits",
                "keyword_search_terms",
                "downloads",
                "downloads_url_chains",
                "segments",
                "segment_usage",
            ]));
        }
        Special::ChromeFavicons => {
            let hist = sibling(path, "History");
            let keep_where = match &hist {
                Some(h) => {
                    conn.execute("attach database ?1 as History", [h.to_string_lossy()])
                        .map_err(e)?;
                    "where page_url not in (select distinct url from History.urls)".to_string()
                }
                None => String::new(),
            };
            ops.push(Op::Del("icon_mapping", keep_where));
            ops.push(Op::Del(
                "favicon_bitmaps",
                "where icon_id not in (select distinct icon_id from icon_mapping)".into(),
            ));
            ops.push(Op::Del(
                "favicons",
                "where id not in (select distinct icon_id from icon_mapping)".into(),
            ));
        }
        Special::ChromeAutofill => ops.extend(all_rows(&[
            "autofill",
            "autofill_profile_names",
            "autofill_profile_emails",
            "autofill_profile_phones",
            "autofill_profiles",
            "local_addresses",
            "local_addresses_type_tokens",
            "server_addresses",
        ])),
        Special::ChromeKeywords => {
            for t in ["keywords", "keywords_backup"] {
                ops.push(Op::Del(t, "where not date_created = 0".into()));
                ops.push(Op::Sql(format!("update {t} set usage_count = 0")));
            }
        }
        Special::ChromeDatabasesDb => ops.push(Op::Del(
            "Databases",
            "where origin not like 'chrome-%'".into(),
        )),
        Special::MozillaHistory => {
            let unbookmarked = "where id in (select moz_places.id from moz_places left join moz_bookmarks on moz_bookmarks.fk = moz_places.id where moz_bookmarks.id is null)";
            if m("moz_places") {
                ops.push(Op::Del("moz_places", unbookmarked.into()));
                ops.push(Op::Sql(
                    "update moz_places set visit_count=0, frecency=-1, last_visit_date=null".into(),
                ));
                ops.push(Op::Del("moz_annos", "where id in (select moz_annos.id from moz_annos left join moz_places on moz_annos.place_id = moz_places.id where moz_places.id is null)".into()));
                ops.push(Op::Del("moz_favicons", "where id not in (select favicon_id from moz_places where favicon_id is not null)".into()));
                ops.push(Op::Del(
                    "moz_origins",
                    "where id not in (select distinct origin_id from moz_places)".into(),
                ));
                ops.push(Op::Sql("update moz_origins set frecency=-1".into()));
            }
            ops.push(Op::Del(
                "moz_meta",
                "where key like 'origin_frecency_%' or key = 'bookmarks/lastusedfolders'".into(),
            ));
            ops.extend(all_rows(&[
                "moz_historyvisits",
                "moz_inputhistory",
                "moz_hosts",
            ]));
        }
        Special::MozillaFavicons => {
            let places = sibling(path, "places.sqlite")
                .ok_or("places.sqlite not found next to favicons.sqlite")?;
            conn.execute("attach database ?1 as places", [places.to_string_lossy()])
                .map_err(e)?;
            let bookmarked = "select url from places.moz_places where id in (select distinct fk from places.moz_bookmarks where fk is not null)";
            ops.push(Op::Del(
                "moz_pages_w_icons",
                format!("where page_url not in ({bookmarked})"),
            ));
            ops.push(Op::Del(
                "moz_icons_to_pages",
                "where page_id not in (select id from moz_pages_w_icons)".into(),
            ));
            // Icons of bookmarked sites are kept whatever their path, as Firefox stores them deep (BleachBit #1537)
            let keep: std::collections::HashSet<String> = conn
                .prepare(&format!("{bookmarked} and url not like 'javascript:%'"))
                .and_then(|mut s| {
                    s.query_map([], |r| r.get::<_, String>(0))?
                        .collect::<Result<Vec<_>, _>>()
                })
                .map_err(e)?
                .iter()
                .map(|u| origin(u))
                .collect();
            let ids: Vec<i64> = conn
                .prepare("select id, icon_url from moz_icons where id not in (select icon_id from moz_icons_to_pages)")
                .and_then(|mut s| s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>())
                .map_err(e)?
                .into_iter()
                .filter(|(_, u)| !keep.contains(&origin(u)))
                .map(|(i, _)| i)
                .collect();
            ops.push(Op::DelIds("moz_icons", ids));
        }
        _ => unreachable!("not a database rule"),
    }

    let mut n = 0;
    if apply {
        let tx = conn.unchecked_transaction().map_err(e)?;
        for op in &ops {
            n += match op {
                Op::Del(t, w) if m(t) => conn
                    .execute(&format!("delete from {t} {w}"), [])
                    .map_err(e)?,
                Op::Sql(s) => {
                    // the statements are "update <table> ..." so skip when the table is missing
                    let table = s.split_whitespace().nth(1).unwrap_or("");
                    if m(table) {
                        conn.execute(s, []).map_err(e)?;
                    }
                    0
                }
                Op::DelIds(t, ids) if m(t) => ids
                    .iter()
                    .map(|i| {
                        conn.execute(&format!("delete from {t} where id=?1"), [i])
                            .unwrap_or(0)
                    })
                    .sum(),
                _ => 0,
            };
        }
        tx.commit().map_err(e)?;
        conn.execute_batch("vacuum").map_err(e)?;
    } else {
        for op in &ops {
            n += match op {
                Op::Del(t, w) if m(t) => conn
                    .query_row(&format!("select count(*) from {t} {w}"), [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .map_err(e)? as usize,
                Op::DelIds(t, ids) if m(t) => ids.len(),
                _ => 0,
            };
        }
    }
    Ok(n)
}

// ---------- JSON, INI, Office ----------

fn delete_key(node: &mut Value, keys: &[&str]) -> usize {
    let (Some(map), Some((key, rest))) = (node.as_object_mut(), keys.split_first()) else {
        return 0;
    };
    let hit: Vec<String> = if *key == "*" {
        map.keys().cloned().collect()
    } else {
        map.keys().filter(|k| k == key).cloned().collect()
    };
    let mut n = 0;
    for k in hit {
        if rest.is_empty() {
            map.shift_remove(&k);
            n += 1;
        } else if let Some(child) = map.get_mut(&k) {
            n += delete_key(child, rest);
        }
    }
    n
}

/// Writes through a temp file so a crash cannot leave a half-written config.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("swish-tmp");
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

fn clean_json(path: &Path, address: &str, apply: bool) -> Result<usize, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut js: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let n = delete_key(&mut js, &address.split('/').collect::<Vec<_>>());
    if apply && n > 0 {
        write_atomic(path, &serde_json::to_vec(&js).map_err(|e| e.to_string())?)?;
    }
    Ok(n)
}

fn clean_ini(
    path: &Path,
    section: &str,
    param: Option<&str>,
    apply: bool,
) -> Result<usize, String> {
    let raw = fs::read(path).map_err(|e| e.to_string())?;
    let bom = raw.starts_with(&[0xEF, 0xBB, 0xBF]);
    let text = String::from_utf8(raw[if bom { 3 } else { 0 }..].to_vec())
        .map_err(|_| "not valid UTF-8, left untouched".to_string())?;
    let (mut out, mut in_section, mut removed) = (String::new(), false, 0);
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_section = &t[1..t.len() - 1] == section;
            if in_section && param.is_none() {
                removed += 1;
                continue;
            }
        } else if in_section {
            let key = t.split_once('=').map(|(k, _)| k.trim());
            if param.is_none() || key == param {
                removed += 1;
                continue;
            }
        }
        out.push_str(line);
    }
    if apply && removed > 0 {
        let mut bytes = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
        bytes.extend(out.into_bytes());
        write_atomic(path, &bytes)?;
    }
    Ok(removed)
}

fn clean_office(path: &Path, apply: bool) -> Result<usize, String> {
    let xml = fs::read_to_string(path).map_err(|e| e.to_string())?;
    if xml.contains("<!DOCTYPE") {
        return Err("DTD not allowed".into());
    }
    let re = Regex::new(
        r#"(?s)<item oor:path="/org\.openoffice\.Office\.Histories/Histories/[^"]*">.*?</item>\s*"#,
    )
    .expect("static regex");
    let n = re.find_iter(&xml).count();
    if apply && n > 0 {
        write_atomic(path, re.replace_all(&xml, "").as_bytes())?;
    }
    Ok(n)
}

/// Free bytes on the drive that holds `path`.
fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let dir = path.parent()?;
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: NUL-terminated path; only the first out value is wanted
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            w.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("swish_test_{name}"));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn vacuum_shrinks_the_file_keeps_the_data_and_skips_a_damaged_database() {
        let d = scratch("vacuum");
        let db = d.join("big.sqlite");
        let c = Connection::open(&db).unwrap();
        c.execute_batch("create table t(id integer primary key, v text)")
            .unwrap();
        c.execute_batch("begin").unwrap();
        for i in 0..4000 {
            c.execute("insert into t(v) values (?1)", [format!("{i:0>200}")])
                .unwrap();
        }
        c.execute_batch("commit").unwrap();
        c.execute("delete from t where id > 10", []).unwrap();
        drop(c);
        let before = fs::metadata(&db).unwrap().len();
        Special::Vacuum.apply(&db).unwrap();
        let after = fs::metadata(&db).unwrap().len();
        assert!(after < before / 2, "{before} -> {after}");
        let c = Connection::open(&db).unwrap();
        let n: i64 = c
            .query_row("select count(*) from t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 10, "the kept rows are still there");
        drop(c);
        // a file that is not a database is refused and left as it was
        let bad = d.join("bad.sqlite");
        fs::write(&bad, vec![7u8; 5000]).unwrap();
        assert!(Special::Vacuum.apply(&bad).is_err());
        assert_eq!(fs::read(&bad).unwrap(), vec![7u8; 5000]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn chrome_history_keeps_bookmarks() {
        let d = scratch("chrome");
        let db = d.join("History");
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "create table urls(id integer primary key, url text, title text, visit_count int, typed_count int, last_visit_time int);
             insert into urls values (1,'https://keep.me','k',5,1,99),(2,'https://drop.me','d',3,0,98);
             create table visits(id integer primary key, url int);
             insert into visits values (1,1),(2,2);",
        )
        .unwrap();
        drop(c);
        fs::write(d.join("Bookmarks"), r#"{"roots":{"bar":{"type":"folder","children":[{"type":"url","url":"https://keep.me"}]}}}"#).unwrap();
        // preview changes nothing: 1 url + 2 visits
        assert_eq!(Special::ChromeHistory.preview(&db).unwrap(), 3);
        assert_eq!(
            Connection::open(&db)
                .unwrap()
                .query_row("select count(*) from urls", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(Special::ChromeHistory.apply(&db).unwrap(), 3);
        let c = Connection::open(&db).unwrap();
        let rows: Vec<(String, i64)> = c
            .prepare("select url, visit_count from urls")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(rows, vec![("https://keep.me".to_string(), 0)]);
        assert_eq!(
            c.query_row("select count(*) from visits", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn firefox_history_keeps_bookmarked_places() {
        let d = scratch("moz");
        let db = d.join("places.sqlite");
        Connection::open(&db)
            .unwrap()
            .execute_batch(
                "create table moz_places(id integer primary key, url text, visit_count int, frecency int, last_visit_date int, origin_id int);
                 create table moz_bookmarks(id integer primary key, fk int);
                 create table moz_historyvisits(id integer primary key);
                 insert into moz_places values (1,'https://a',2,5,1,1),(2,'https://b',2,5,1,1);
                 insert into moz_bookmarks values (1,1);
                 insert into moz_historyvisits values (1),(2),(3);",
            )
            .unwrap();
        assert!(Special::MozillaHistory.apply(&db).unwrap() >= 4);
        let c = Connection::open(&db).unwrap();
        assert_eq!(
            c.query_row("select url from moz_places", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "https://a"
        );
        assert_eq!(
            c.query_row("select count(*) from moz_historyvisits", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn missing_tables_are_ignored() {
        let d = scratch("empty");
        let db = d.join("Web Data");
        Connection::open(&db)
            .unwrap()
            .execute_batch("create table other(x)")
            .unwrap();
        assert_eq!(Special::ChromeAutofill.apply(&db).unwrap(), 0);
        assert_eq!(Special::ChromeKeywords.apply(&db).unwrap(), 0);
    }

    #[test]
    fn json_wildcard_delete() {
        let d = scratch("json");
        let f = d.join("Preferences");
        fs::write(
            &f,
            r#"{"keep":1,"info":{"a":{"user_name":"x","k":1},"b":{"user_name":"y"}}}"#,
        )
        .unwrap();
        let s = Special::Json("info/*/user_name".into());
        assert_eq!(s.preview(&f).unwrap(), 2);
        assert_eq!(s.apply(&f).unwrap(), 2);
        assert_eq!(
            fs::read_to_string(&f).unwrap(),
            r#"{"keep":1,"info":{"a":{"k":1},"b":{}}}"#
        );
    }

    #[test]
    fn ini_parameter_and_section() {
        let d = scratch("ini");
        let f = d.join("vlc.ini");
        fs::write(&f, "[A]\nx=1\ny=2\n[B]\nz=3\n").unwrap();
        Special::Ini {
            section: "A".into(),
            param: Some("x".into()),
        }
        .apply(&f)
        .unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "[A]\ny=2\n[B]\nz=3\n");
        Special::Ini {
            section: "B".into(),
            param: None,
        }
        .apply(&f)
        .unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "[A]\ny=2\n");
    }

    #[test]
    fn office_history_removed() {
        let d = scratch("office");
        let f = d.join("registrymodifications.xcu");
        fs::write(&f, r#"<oor:items><item oor:path="/org.openoffice.Office.Histories/Histories/X"><prop/></item><item oor:path="/other"><prop/></item></oor:items>"#).unwrap();
        assert_eq!(Special::OfficeHistory.apply(&f).unwrap(), 1);
        assert_eq!(
            fs::read_to_string(&f).unwrap(),
            r#"<oor:items><item oor:path="/other"><prop/></item></oor:items>"#
        );
    }
}
