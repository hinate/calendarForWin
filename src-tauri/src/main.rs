// 在 Windows Release 模式下隐藏黑色命令行控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};

const DATA_FILENAME: &str = "calendarforwin_store.json";

/// 解析 Windows %APPDATA%\com.calendarforwin.app\calendarforwin_store.json 路径
fn resolve_store_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let mut dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法获取应用数据目录: {}", e))?;
    fs::create_dir_all(&dir).map_err(|e| format!("创建应用数据目录失败: {}", e))?;
    dir.push(DATA_FILENAME);
    Ok(dir)
}

/// 构造带超时与 User-Agent 的 HTTP 客户端
fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("calendarForWin/1.0 (Windows; Tauri)")
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {}", e))
}

/// 轻量级 XML 标签提取工具（兼容带命名空间前缀的标签，如 <D:href> / <href>）
fn extract_xml_tag_values(xml: &str, local_name: &str) -> Vec<String> {
    let mut results = Vec::new();
    let lower_xml = xml.to_lowercase();
    let lower_tag = local_name.to_lowercase();
    let mut search_from = 0usize;

    while let Some(lt_rel) = lower_xml[search_from..].find('<') {
        let lt_pos = search_from + lt_rel;
        let Some(gt_rel) = lower_xml[lt_pos..].find('>') else {
            break;
        };
        let gt_pos = lt_pos + gt_rel;
        let open_inner = lower_xml[lt_pos + 1..gt_pos].trim();

        if open_inner.starts_with('/')
            || open_inner.starts_with('!')
            || open_inner.starts_with('?')
            || open_inner.ends_with('/')
        {
            search_from = gt_pos + 1;
            continue;
        }

        let tag_full = open_inner.split_whitespace().next().unwrap_or("");
        let tag_local = tag_full.rsplit(':').next().unwrap_or(tag_full);

        if tag_local == lower_tag {
            let content_start = gt_pos + 1;
            let close_pattern = format!("</{}", tag_full);
            if let Some(close_rel) = lower_xml[content_start..].find(&close_pattern) {
                let raw = &xml[content_start..content_start + close_rel];
                let decoded = raw
                    .replace("&amp;", "&")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&#13;", "\r");
                results.push(decoded.trim().to_string());
                search_from = content_start + close_rel + close_pattern.len();
                continue;
            }
        }
        search_from = gt_pos + 1;
    }

    results
}

/// 将相对路径拼接为完整的 CalDAV URL
fn resolve_caldav_url(base: &str, href: &str) -> String {
    let trimmed = href.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if let Some(scheme_idx) = base.find("://") {
        let after_scheme = &base[scheme_idx + 3..];
        let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
        let origin = &base[..scheme_idx + 3 + host_end];
        if trimmed.starts_with('/') {
            return format!("{}{}", origin, trimmed);
        }
        return format!("{}/{}", origin, trimmed);
    }
    trimmed.to_string()
}

#[tauri::command]
fn load_app_data(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let path = resolve_store_path(&app)?;
    if !path.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(&path).map_err(|e| format!("读取本地数据失败: {}", e))?;
    Ok(Some(content))
}

#[tauri::command]
fn save_app_data(app: tauri::AppHandle, json_data: String) -> Result<(), String> {
    let path = resolve_store_path(&app)?;
    let tmp_path = path.with_extension("json.tmp");
    let bak_path = path.with_extension("json.bak");

    fs::write(&tmp_path, json_data.as_bytes()).map_err(|e| format!("写入临时文件失败: {}", e))?;

    if path.exists() {
        let _ = fs::remove_file(&bak_path);
        fs::rename(&path, &bak_path).map_err(|e| format!("备份旧数据失败: {}", e))?;
    }

    if let Err(e) = fs::rename(&tmp_path, &path) {
        if bak_path.exists() {
            let _ = fs::rename(&bak_path, &path);
        }
        return Err(format!("提交数据文件失败: {}", e));
    }

    let _ = fs::remove_file(&bak_path);
    Ok(())
}

#[tauri::command]
async fn fetch_ics_url(url: String) -> Result<String, String> {
    let normalized = url.trim().replacen("webcal://", "https://", 1);
    if !normalized.starts_with("http://") && !normalized.starts_with("https://") {
        return Err("订阅链接必须以 https://、http:// 或 webcal:// 开头".to_string());
    }
    let client = build_http_client()?;
    let resp = client
        .get(&normalized)
        .send()
        .await
        .map_err(|e| format!("请求远程日历失败: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("远程服务器返回错误状态码: {}", resp.status()));
    }
    resp.text()
        .await
        .map_err(|e| format!("读取远程日历内容失败: {}", e))
}

#[tauri::command]
fn export_file_to_desktop(
    app: tauri::AppHandle,
    filename: String,
    content: String,
) -> Result<String, String> {
    let dir = app
        .path()
        .desktop_dir()
        .or_else(|_| app.path().document_dir())
        .map_err(|e| format!("无法获取桌面路径: {}", e))?;

    let safe_name = Path::new(&filename)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let final_name = if safe_name.is_empty() {
        "calendarForWin_export.ics".to_string()
    } else {
        safe_name
    };

    let target = dir.join(final_name);
    fs::write(&target, content.as_bytes()).map_err(|e| format!("导出文件写入失败: {}", e))?;
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
async fn sync_icloud_caldav(apple_id: String, app_password: String) -> Result<Vec<String>, String> {
    let user = apple_id.trim();
    let pass = app_password.trim();
    if user.is_empty() || pass.is_empty() {
        return Err("请填写完整的 Apple ID 与 App 专用密码".to_string());
    }

    let client = build_http_client()?;
    let propfind = Method::from_bytes(b"PROPFIND").map_err(|e| e.to_string())?;
    let report = Method::from_bytes(b"REPORT").map_err(|e| e.to_string())?;

    let root_url = "https://caldav.icloud.com/";
    let principal_body = r#"<d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;
    let resp1 = client
        .request(propfind.clone(), root_url)
        .basic_auth(user, Some(pass))
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(principal_body)
        .send()
        .await
        .map_err(|e| format!("连接 iCloud 服务器失败: {}", e))?;

    if resp1.status().as_u16() == 401 {
        return Err("iCloud 认证失败：请确认已使用「App 专用密码」而非 Apple ID 登录密码".to_string());
    }
    if !resp1.status().is_success() {
        return Err(format!("iCloud Principal 查询失败: HTTP {}", resp1.status()));
    }
    let xml1 = resp1.text().await.map_err(|e| e.to_string())?;
    let principal_href = extract_xml_tag_values(&xml1, "href")
        .into_iter()
        .find(|h| h.contains("principal"))
        .ok_or_else(|| "未能解析 iCloud 用户 Principal 路径".to_string())?;
    let principal_url = resolve_caldav_url(root_url, &principal_href);

    let home_body = r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#;
    let resp2 = client
        .request(propfind.clone(), &principal_url)
        .basic_auth(user, Some(pass))
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(home_body)
        .send()
        .await
        .map_err(|e| format!("获取 iCloud 日历主目录失败: {}", e))?;

    let xml2 = resp2.text().await.map_err(|e| e.to_string())?;
    let home_href = extract_xml_tag_values(&xml2, "href")
        .into_iter()
        .find(|h| h.contains("calendars"))
        .ok_or_else(|| "未能解析 iCloud 日历主目录".to_string())?;
    let home_url = resolve_caldav_url(&principal_url, &home_href);

    let list_body = r#"<d:propfind xmlns:d="DAV:"><d:prop><d:displayname/><d:resourcetype/></d:prop></d:propfind>"#;
    let resp3 = client
        .request(propfind, &home_url)
        .basic_auth(user, Some(pass))
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(list_body)
        .send()
        .await
        .map_err(|e| format!("枚举 iCloud 日历集合失败: {}", e))?;

    let xml3 = resp3.text().await.map_err(|e| e.to_string())?;
    let mut cal_urls: Vec<String> = extract_xml_tag_values(&xml3, "href")
        .into_iter()
        .filter(|h| {
            h.contains("/calendars/")
                && !h.ends_with("/calendars/")
                && !h.contains("inbox")
                && !h.contains("outbox")
                && !h.contains("notification")
        })
        .map(|h| resolve_caldav_url(&home_url, &h))
        .collect();
    cal_urls.sort();
    cal_urls.dedup();

    let report_body = r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter></c:calendar-query>"#;
    let mut ics_payloads = Vec::new();

    for cal_url in cal_urls.into_iter().take(6) {
        if let Ok(resp) = client
            .request(report.clone(), &cal_url)
            .basic_auth(user, Some(pass))
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(report_body)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(xml_cal) = resp.text().await {
                    for data in extract_xml_tag_values(&xml_cal, "calendar-data") {
                        if data.contains("BEGIN:VEVENT") {
                            ics_payloads.push(data);
                        }
                    }
                }
            }
        }
    }

    Ok(ics_payloads)
}

#[derive(Debug, Serialize, Deserialize)]
struct GoogleEventItem {
    id: String,
    summary: String,
    description: Option<String>,
    location: Option<String>,
    start_date: String,
    end_date: String,
    start_time: String,
    end_time: String,
    all_day: bool,
}

#[derive(Debug, Serialize)]
struct GoogleSyncResult {
    mode: String,
    ics_text: Option<String>,
    events: Vec<GoogleEventItem>,
}

fn parse_google_datetime(dt: &str) -> (String, String) {
    if dt.len() >= 16 {
        (dt[0..10].to_string(), dt[11..16].to_string())
    } else if dt.len() >= 10 {
        (dt[0..10].to_string(), "09:00".to_string())
    } else {
        ("2026-01-01".to_string(), "09:00".to_string())
    }
}

#[tauri::command]
async fn sync_google_calendar(mode: String, credential: String) -> Result<GoogleSyncResult, String> {
    let cred = credential.trim();
    if cred.is_empty() {
        return Err("请填写 Google 日历凭据（OAuth Access Token 或私有 iCal 链接）".to_string());
    }

    if mode == "ical" {
        let ics = fetch_ics_url(cred.to_string()).await?;
        return Ok(GoogleSyncResult {
            mode,
            ics_text: Some(ics),
            events: Vec::new(),
        });
    }

    let client = build_http_client()?;
    let api_url = "https://www.googleapis.com/calendar/v3/calendars/primary/events?singleEvents=true&maxResults=250&orderBy=startTime";
    let resp = client
        .get(api_url)
        .bearer_auth(cred)
        .send()
        .await
        .map_err(|e| format!("请求 Google Calendar API 失败: {}", e))?;

    if resp.status().as_u16() == 401 {
        return Err("Google OAuth Token 已过期或无效，请重新获取 Access Token".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("Google API 返回错误: HTTP {}", resp.status()));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 Google 日历 JSON 失败: {}", e))?;

    let mut events = Vec::new();
    if let Some(items) = body.get("items").and_then(|v| v.as_array()) {
        for item in items {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let summary = item.get("summary").and_then(|v| v.as_str()).unwrap_or("(无标题)").to_string();
            let description = item.get("description").and_then(|v| v.as_str()).map(|s| s.to_string());
            let location = item.get("location").and_then(|v| v.as_str()).map(|s| s.to_string());

            let start_obj = item.get("start");
            let end_obj = item.get("end");

            let (all_day, start_date, start_time) =
                if let Some(d) = start_obj.and_then(|s| s.get("date")).and_then(|v| v.as_str()) {
                    (true, d.to_string(), "00:00".to_string())
                } else if let Some(dt) = start_obj.and_then(|s| s.get("dateTime")).and_then(|v| v.as_str()) {
                    let (d, t) = parse_google_datetime(dt);
                    (false, d, t)
                } else {
                    continue;
                };

            let (end_date, end_time) =
                if let Some(d) = end_obj.and_then(|s| s.get("date")).and_then(|v| v.as_str()) {
                    (d.to_string(), "23:59".to_string())
                } else if let Some(dt) = end_obj.and_then(|s| s.get("dateTime")).and_then(|v| v.as_str()) {
                    parse_google_datetime(dt)
                } else {
                    (start_date.clone(), "10:00".to_string())
                };

            events.push(GoogleEventItem {
                id,
                summary,
                description,
                location,
                start_date,
                end_date,
                start_time,
                end_time,
                all_day,
            });
        }
    }

    Ok(GoogleSyncResult {
        mode,
        ics_text: None,
        events,
    })
}

#[tauri::command]
async fn push_google_event(
    access_token: String,
    title: String,
    start_date: String,
    end_date: String,
    start_time: String,
    end_time: String,
    all_day: bool,
    location: Option<String>,
    notes: Option<String>,
) -> Result<String, String> {
    let client = build_http_client()?;
    let payload = if all_day {
        serde_json::json!({
            "summary": title,
            "location": location.unwrap_or_default(),
            "description": notes.unwrap_or_default(),
            "start": { "date": start_date },
            "end": { "date": end_date }
        })
    } else {
        serde_json::json!({
            "summary": title,
            "location": location.unwrap_or_default(),
            "description": notes.unwrap_or_default(),
            "start": { "dateTime": format!("{}T{}:00+08:00", start_date, start_time) },
            "end": { "dateTime": format!("{}T{}:00+08:00", end_date, end_time) }
        })
    };

    let resp = client
        .post("https://www.googleapis.com/calendar/v3/calendars/primary/events")
        .bearer_auth(access_token.trim())
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("推送日程到 Google 失败: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Google 写入拒绝: HTTP {}", resp.status()));
    }
    let body: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(body.get("id").and_then(|v| v.as_str()).unwrap_or("ok").to_string())
}

#[tauri::command]
fn window_minimize(window: tauri::WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|e| format!("最小化窗口失败: {}", e))
}

#[tauri::command]
fn window_toggle_fullscreen(window: tauri::WebviewWindow) -> Result<bool, String> {
    let current = window.is_fullscreen().map_err(|e| format!("查询全屏状态失败: {}", e))?;
    let next = !current;
    window.set_fullscreen(next).map_err(|e| format!("切换全屏失败: {}", e))?;
    Ok(next)
}

#[tauri::command]
fn window_close_action(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    mode: String,
) -> Result<(), String> {
    if mode == "tray" {
        window.hide().map_err(|e| format!("隐藏至系统托盘失败: {}", e))
    } else if mode == "minimize" {
        window.minimize().map_err(|e| format!("最小化窗口失败: {}", e))
    } else {
        app.exit(0);
        Ok(())
    }
}

#[tauri::command]
fn window_start_dragging(window: tauri::WebviewWindow) -> Result<(), String> {
    window.start_dragging().map_err(|e| format!("拖拽窗口失败: {}", e))
}

#[tauri::command]
fn window_set_desktop_mode(window: tauri::WebviewWindow, enabled: bool) -> Result<bool, String> {
    window.set_always_on_bottom(enabled).map_err(|e| format!("设置窗口置底状态失败: {}", e))?;
    window.set_skip_taskbar(enabled).map_err(|e| format!("设置任务栏隐藏状态失败: {}", e))?;
    Ok(enabled)
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let item_show = MenuItem::with_id(app, "show", "显示 calendarForWin", true, None::<&str>)?;
            let item_desktop = MenuItem::with_id(app, "desktop_mode", "切换桌面月历模式", true, None::<&str>)?;
            let item_new = MenuItem::with_id(app, "new_event", "快速新建日程", true, None::<&str>)?;
            let item_quit = MenuItem::with_id(app, "quit", "退出 calendarForWin", true, None::<&str>)?;

            let menu = Menu::with_items(app, &[&item_show, &item_desktop, &item_new, &item_quit])?;

            let mut tray_builder = TrayIconBuilder::with_id("calendarForWin-tray")
                .tooltip("calendarForWin - 桌面日历")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "desktop_mode" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.emit("tray-action", "toggle-desktop-mode");
                        }
                    }
                    "new_event" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                            let _ = win.emit("tray-action", "new-event");
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder.build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_app_data,
            save_app_data,
            fetch_ics_url,
            export_file_to_desktop,
            sync_icloud_caldav,
            sync_google_calendar,
            push_google_event,
            window_minimize,
            window_toggle_fullscreen,
            window_close_action,
            window_start_dragging,
            window_set_desktop_mode
        ])
        .run(tauri::generate_context!())
        .expect("启动 calendarForWin 时发生错误");
}
