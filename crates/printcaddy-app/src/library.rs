//! Designs kept in this browser. The undo stack is not stored with them.

use printcaddy_core::{
    document_from_json, document_to_json, Document, LoadedFilament, ProjectError,
};

#[derive(Clone, Debug)]
pub struct SavedProject {
    pub id: u64,
    pub name: String,
    pub body: String,
    /// Folder name on the start page. None is the top level.
    pub folder: Option<String>,
}

const KEY: &str = "printcaddy.projects.v1";
const LOADED: &str = "printcaddy.loaded.v1";

pub fn load_filaments() -> Vec<LoadedFilament> {
    read_key(LOADED)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn store_filaments(filaments: &[LoadedFilament]) {
    if let Ok(text) = serde_json::to_string(filaments) {
        write_key(LOADED, &text);
    }
}
const SETTINGS: &str = "printcaddy.settings.v1";

pub fn load() -> Vec<SavedProject> {
    let Some(raw) = read_key(KEY) else {
        return Vec::new();
    };
    parse_library(&raw)
}

pub fn store(projects: &[SavedProject]) {
    write_key(KEY, &format_library(projects));
}

pub fn load_settings() -> (String, bool) {
    let Some(raw) = read_key(SETTINGS) else {
        return ("Light".into(), false);
    };
    let theme = field(&raw, "theme").unwrap_or_else(|| "Light".into());
    let mobile = raw.contains("\"mobile\":true");
    (theme, mobile)
}

pub fn store_settings(theme: &str, mobile: bool) {
    write_key(
        SETTINGS,
        &format!(
            "{{\"theme\":\"{theme}\",\"mobile\":{}}}",
            if mobile { "true" } else { "false" }
        ),
    );
}

/// Keep the open design under `id`, or store a new one. Newest ids are the recent list.
pub fn save_or_update(projects: &mut Vec<SavedProject>, id: Option<u64>, name: &str, doc: &Document) -> u64 {
    let body = document_to_json(doc);
    if let Some(id) = id {
        if let Some(project) = projects.iter_mut().find(|project| project.id == id) {
            project.name = name.to_string();
            project.body = body;
            store(projects);
            return id;
        }
    }
    let id = projects.iter().map(|project| project.id).max().unwrap_or(0) + 1;
    projects.push(SavedProject {
        id,
        name: name.to_string(),
        body,
        folder: None,
    });
    store(projects);
    id
}

/// Designs matching the search, newest first, or A to Z when `by_name` is set.
pub fn listed_projects(projects: &[SavedProject], query: &str, by_name: bool) -> Vec<SavedProject> {
    let query = query.trim().to_lowercase();
    let mut listed: Vec<SavedProject> = projects
        .iter()
        .filter(|project| query.is_empty() || project.name.to_lowercase().contains(&query))
        .cloned()
        .collect();
    if by_name {
        listed.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    } else {
        listed.sort_by(|left, right| right.id.cmp(&left.id));
    }
    listed
}

pub fn save_current(projects: &mut Vec<SavedProject>, name: &str, doc: &Document) -> u64 {
    let body = document_to_json(doc);
    let id = projects.iter().map(|project| project.id).max().unwrap_or(0) + 1;
    projects.push(SavedProject {
        id,
        name: name.to_string(),
        body,
        folder: None,
    });
    store(projects);
    id
}

pub fn open_saved(projects: &[SavedProject], id: u64) -> Result<Document, ProjectError> {
    let project = projects
        .iter()
        .find(|project| project.id == id)
        .ok_or(ProjectError::NotAProject)?;
    document_from_json(&project.body)
}

fn format_library(projects: &[SavedProject]) -> String {
    let mut out = String::from("[");
    for (index, project) in projects.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let folder = project
            .folder
            .as_ref()
            .map(|name| format!(",\"folder\":{}", serde_json_string(name)))
            .unwrap_or_default();
        out.push_str(&format!(
            "{{\"id\":{},\"name\":{},\"body\":{}{folder}}}",
            project.id,
            serde_json_string(&project.name),
            serde_json_string(&project.body)
        ));
    }
    out.push(']');
    out
}

fn parse_library(raw: &str) -> Vec<SavedProject> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            Some(SavedProject {
                id: item.get("id")?.as_u64()?,
                name: item.get("name")?.as_str()?.to_string(),
                body: item.get("body")?.as_str()?.to_string(),
                folder: item.get("folder").and_then(|value| value.as_str()).map(str::to_string),
            })
        })
        .collect()
}

fn field(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = raw.find(&needle)? + needle.len();
    let end = raw[start..].find('"')? + start;
    Some(raw[start..end].to_string())
}

fn serde_json_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

fn read_key(key: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()?.local_storage().ok()??;
        storage.get_item(key).ok()?
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = key;
        None
    }
}

const FOLDERS: &str = "printcaddy.folders.v1";
const INSTALL_DISMISSED: &str = "printcaddy.installDismissed";
const INSTALL_SNOOZED: &str = "printcaddy.installSnoozed";

pub fn load_folders() -> Vec<String> {
    read_key(FOLDERS)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn store_folders(folders: &[String]) {
    if let Ok(text) = serde_json::to_string(folders) {
        write_key(FOLDERS, &text);
    }
}

/// "Not now" hides the install card for two weeks.
pub fn install_snoozed(stored_ms: Option<u64>, now_ms: u64) -> bool {
    let Some(stored_ms) = stored_ms else {
        return false;
    };
    now_ms.saturating_sub(stored_ms) < 14 * 24 * 60 * 60 * 1000
}

pub fn install_dismissed() -> bool {
    read_key(INSTALL_DISMISSED).as_deref() == Some("1")
}

pub fn dismiss_install() {
    write_key(INSTALL_DISMISSED, "1");
}

pub fn snooze_install(now_ms: u64) {
    write_key(INSTALL_SNOOZED, &now_ms.to_string());
}

pub fn install_snooze_stamp() -> Option<u64> {
    read_key(INSTALL_SNOOZED).and_then(|text| text.parse().ok())
}

/// Milliseconds since the epoch. The wasm target has no `SystemTime`.
pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

/// One ZIP of every design, laid out like the live backup: a top-level `.lyl`, or `Folders/Name/Design.lyl`.
pub fn pack_design_backup(projects: &[SavedProject], folders: &[String]) -> Vec<u8> {
    let mut files = Vec::new();
    let mut used = std::collections::HashSet::new();
    for project in projects {
        let safe = safe_name(&project.name);
        let dir = project
            .folder
            .as_ref()
            .map(|folder| format!("Folders/{}/", safe_name(folder)))
            .unwrap_or_default();
        let mut path = format!("{dir}{safe}.lyl");
        let mut number = 2;
        while !used.insert(path.to_lowercase()) {
            path = format!("{dir}{safe} ({number}).lyl");
            number += 1;
        }
        files.push((path, project.body.as_bytes().to_vec()));
    }
    for folder in folders {
        let occupied = projects.iter().any(|project| project.folder.as_deref() == Some(folder));
        if !occupied {
            files.push((format!("Folders/{}/", safe_name(folder)), Vec::new()));
        }
    }
    zip_store(&files)
}

/// Designs and empty folders from a backup ZIP. A `.lyl` whose text is this port's JSON comes back as a design.
pub fn unpack_design_backup(bytes: &[u8]) -> (Vec<SavedProject>, Vec<String>) {
    let mut projects = Vec::new();
    let mut folders = Vec::new();
    for (path, data) in zip_read(bytes) {
        if path.ends_with('/') {
            if let Some(name) = path.strip_prefix("Folders/").and_then(|rest| rest.strip_suffix('/')) {
                if !name.is_empty() && !name.contains('/') {
                    folders.push(name.to_string());
                }
            }
            continue;
        }
        if !path.to_lowercase().ends_with(".lyl") {
            continue;
        }
        let text = String::from_utf8_lossy(&data).to_string();
        if serde_json::from_str::<serde_json::Value>(&text).is_err() {
            continue;
        }
        let mut parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let file = parts.pop().unwrap_or(&path);
        let name = file.trim_end_matches(".lyl").trim_end_matches(".LYL").to_string();
        let folder = if parts.first() == Some(&"Folders") {
            parts.get(1).map(|part| (*part).to_string())
        } else {
            None
        };
        projects.push(SavedProject {
            id: projects.len() as u64 + 1,
            name,
            body: text,
            folder,
        });
    }
    (projects, folders)
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            ch if ch.is_control() => '-',
            ch => ch,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_string();
    if cleaned.is_empty() { "design".into() } else { cleaned.chars().take(120).collect() }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
        }
    }
    !crc
}

fn zip_store(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let offset = out.len() as u32;
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        central.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn zip_read(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut end = None;
    for index in (0..bytes.len().saturating_sub(21)).rev() {
        if bytes[index..].starts_with(&0x06054b50u32.to_le_bytes()) {
            end = Some(index);
            break;
        }
    }
    let Some(end) = end else {
        return Vec::new();
    };
    if end + 22 > bytes.len() {
        return Vec::new();
    }
    let count = u16::from_le_bytes([bytes[end + 10], bytes[end + 11]]) as usize;
    let mut cursor = u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap_or([0; 4])) as usize;
    let mut files = Vec::new();
    for _ in 0..count {
        if cursor + 46 > bytes.len() || bytes[cursor..].len() < 4 || u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) != 0x02014b50 {
            break;
        }
        let method = u16::from_le_bytes([bytes[cursor + 10], bytes[cursor + 11]]);
        let size = u32::from_le_bytes(bytes[cursor + 20..cursor + 24].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes([bytes[cursor + 28], bytes[cursor + 29]]) as usize;
        let extra = u16::from_le_bytes([bytes[cursor + 30], bytes[cursor + 31]]) as usize;
        let comment = u16::from_le_bytes([bytes[cursor + 32], bytes[cursor + 33]]) as usize;
        let offset = u32::from_le_bytes(bytes[cursor + 42..cursor + 46].try_into().unwrap()) as usize;
        let name = String::from_utf8_lossy(&bytes[cursor + 46..cursor + 46 + name_len]).to_string();
        cursor += 46 + name_len + extra + comment;
        if method != 0 || offset + 30 > bytes.len() {
            continue;
        }
        let local_name = u16::from_le_bytes([bytes[offset + 26], bytes[offset + 27]]) as usize;
        let local_extra = u16::from_le_bytes([bytes[offset + 28], bytes[offset + 29]]) as usize;
        let start = offset + 30 + local_name + local_extra;
        if start + size > bytes.len() {
            continue;
        }
        files.push((name, bytes[start..start + size].to_vec()));
    }
    files
}

#[cfg(test)]
mod tests {
    use super::{install_snoozed, listed_projects, pack_design_backup, save_or_update, unpack_design_backup, SavedProject};
    use printcaddy_core::Document;

    #[test]
    fn recent_list_is_newest_first_and_search_filters_names() {
        let mut projects = Vec::new();
        let first = save_or_update(&mut projects, None, "Bracket", &Document::new());
        let second = save_or_update(&mut projects, None, "Clip", &Document::new());
        let listed = listed_projects(&projects, "", false);
        assert_eq!(listed[0].id, second);
        assert_eq!(listed[1].id, first);
        let found = listed_projects(&projects, "bra", false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Bracket");
        let named = listed_projects(&projects, "", true);
        assert_eq!(named[0].name, "Bracket");
        let again = save_or_update(&mut projects, Some(first), "Bracket 2", &Document::new());
        assert_eq!(again, first);
        assert_eq!(projects.iter().find(|project| project.id == first).unwrap().name, "Bracket 2");
    }

    #[test]
    fn an_empty_search_keeps_every_saved_design() {
        let projects = vec![SavedProject {
            id: 1,
            name: "One".into(),
            body: "{}".into(),
            folder: None,
        }];
        assert_eq!(listed_projects(&projects, "   ", false).len(), 1);
    }

    #[test]
    fn a_backup_round_trip_keeps_the_folder() {
        let projects = vec![SavedProject {
            id: 3,
            name: "Clip".into(),
            body: "{\"ok\":true}".into(),
            folder: Some("Parts".into()),
        }];
        let zip = pack_design_backup(&projects, &["Empty".into()]);
        let (back, folders) = unpack_design_backup(&zip);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Clip");
        assert_eq!(back[0].folder.as_deref(), Some("Parts"));
        assert_eq!(back[0].body, "{\"ok\":true}");
        assert!(folders.iter().any(|folder| folder == "Empty"));
    }

    #[test]
    fn not_now_hides_the_install_card_for_two_weeks() {
        let now = 1_000_000_000_000;
        assert!(!install_snoozed(None, now));
        assert!(install_snoozed(Some(now - 1000), now));
        assert!(!install_snoozed(Some(now - 15 * 24 * 60 * 60 * 1000), now));
    }
}

fn write_key(key: &str, value: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) =
            web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        {
            let _ = storage.set_item(key, value);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (key, value);
    }
}
