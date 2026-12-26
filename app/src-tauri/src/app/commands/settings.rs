use crate::app::{
    commands::{
        dto::{
            AddRecentFileRequest, ClearRecentFilesRequest, ListRecentFilesRequest,
            PinRecentFileRequest, PruneRecentFilesRequest, PruneRecentFilesResponse,
            RemoveRecentFileRequest, ResetSettingsRequest, SettingsInfoResponse,
            UpdateSettingsRequest,
        },
        run_blocking, validate_non_empty_path,
    },
    notifications::{clamp_notification_min_duration_ms, validate_notification_sound},
    settings::{
        AppSettings, RecentFileEntry, SETTINGS_CHANGED_EVENT, clamp_max_recent_files,
        normalize_thread_count, validate_default_ignore_patterns, validate_font_family_id,
        validate_optional_settings_path, validate_theme_id,
    },
    state::AppState,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use std::collections::HashSet;
use std::path::Path;
use tauri::{Emitter, Manager};

fn emit_settings_changed<R: tauri::Runtime>(app: &tauri::AppHandle<R>, settings: &AppSettings) {
    let _ = app.emit(SETTINGS_CHANGED_EVENT, settings);
}

/// Returns the active local application settings managed by [`AppState`].
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn get_settings(state: tauri::State<'_, AppState>) -> AppSettings {
    state.settings()
}

/// Returns the active local settings together with the resolved `settings.json` path and whether
/// disk persistence is currently enabled.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn get_settings_info(state: tauri::State<'_, AppState>) -> SettingsInfoResponse {
    let path = state.settings_path();
    SettingsInfoResponse {
        persisted: path.is_some(),
        settings_path: path.map(|p| p.to_string_lossy().into_owned()),
        settings: state.settings(),
    }
}

/// Applies a partial update to the local application settings, validates all supplied fields,
/// persists the updated `settings.json` atomically to disk, and emits `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] or [`BulkHashError::InvalidIgnorePattern`] if any
/// supplied setting value fails validation, or [`BulkHashError::SettingsError`] if writing
/// `settings.json` fails.
#[tauri::command]
pub async fn update_settings<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: UpdateSettingsRequest,
) -> Result<AppSettings, BulkHashError> {
    let app_for_io = app.clone();
    let updated = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        state.update_settings_and_persist(|current| {
            if let Some(algorithm) = request.default_algorithm {
                current.default_algorithm = algorithm;
            }
            if let Some(compression) = request.default_compression_level {
                current.default_compression_level = compression;
            }
            if let Some(thread_patch) = request.default_thread_count {
                current.default_thread_count = normalize_thread_count(thread_patch);
            }
            if let Some(hidden_filter) = request.default_hidden_filter {
                current.default_hidden_filter = hidden_filter;
            }
            if let Some(case_insensitive) = request.default_ignore_case_insensitive {
                current.default_ignore_case_insensitive = case_insensitive;
            }
            if let Some(patterns) = request.default_ignore_patterns {
                current.default_ignore_patterns = validate_default_ignore_patterns(
                    &patterns,
                    current.default_ignore_case_insensitive,
                )?;
            }
            if let Some(save_dir_patch) = request.default_save_directory {
                current.default_save_directory = validate_optional_settings_path(
                    save_dir_patch.as_deref(),
                    "default_save_directory",
                )?;
            }
            if let Some(scan_dir_patch) = request.default_scan_directory {
                current.default_scan_directory = validate_optional_settings_path(
                    scan_dir_patch.as_deref(),
                    "default_scan_directory",
                )?;
            }
            if let Some(theme) = request.theme {
                current.theme = theme;
            }
            if let Some(light_theme) = request.light_theme {
                current.light_theme = validate_theme_id(&light_theme, "light_theme")?;
            }
            if let Some(dark_theme) = request.dark_theme {
                current.dark_theme = validate_theme_id(&dark_theme, "dark_theme")?;
            }
            if let Some(font_family) = request.font_family {
                current.font_family = validate_font_family_id(&font_family, "font_family")?;
            }
            if let Some(locale) = request.locale {
                current.locale = locale;
            }
            if let Some(custom_titlebar_enabled) = request.custom_titlebar_enabled {
                current.custom_titlebar_enabled = custom_titlebar_enabled;
            }
            if let Some(sound_effects) = request.sound_effects_enabled {
                current.sound_effects_enabled = sound_effects;
            }
            if let Some(onboarding_completed) = request.onboarding_completed {
                current.onboarding_completed = onboarding_completed;
            }
            if let Some(diff_view_mode) = request.diff_view_mode {
                current.diff_view_mode = diff_view_mode;
            }
            if let Some(diff_hide_unchanged) = request.diff_hide_unchanged {
                current.diff_hide_unchanged = diff_hide_unchanged;
            }
            if let Some(max_recent) = request.max_recent_files {
                current.max_recent_files = clamp_max_recent_files(max_recent);
            }
            if let Some(notif) = request.notifications {
                if let Some(enabled) = notif.enabled {
                    current.notifications.enabled = enabled;
                }
                if let Some(only_when_unfocused) = notif.only_when_unfocused {
                    current.notifications.only_when_unfocused = only_when_unfocused;
                }
                if let Some(min_duration_ms) = notif.min_duration_ms {
                    current.notifications.min_duration_ms =
                        clamp_notification_min_duration_ms(min_duration_ms);
                }
                if let Some(notify_on_error) = notif.notify_on_error {
                    current.notifications.notify_on_error = notify_on_error;
                }
                if let Some(locale) = notif.locale {
                    current.notifications.locale = locale;
                }
                if let Some(sound_patch) = notif.sound {
                    current.notifications.sound =
                        validate_notification_sound(sound_patch.as_deref(), "notifications.sound")?;
                }
            }
            Ok(())
        })
    })
    .await?;

    emit_settings_changed(&app, &updated);
    Ok(updated)
}

/// Resets application settings back to factory defaults (optionally preserving `recent_files`),
/// persists the reset settings to disk, and emits `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::SettingsError`] if persisting `settings.json` fails.
#[tauri::command]
pub async fn reset_settings<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: Option<ResetSettingsRequest>,
) -> Result<AppSettings, BulkHashError> {
    let preserve_recent_files = request.is_some_and(|req| req.preserve_recent_files);
    let app_for_io = app.clone();
    let updated = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        state.update_settings_and_persist(|current| {
            let saved_recent = if preserve_recent_files {
                std::mem::take(&mut current.recent_files)
            } else {
                Vec::new()
            };
            *current = AppSettings::default();
            if preserve_recent_files {
                current.recent_files = saved_recent;
            }
            Ok(())
        })
    })
    .await?;

    emit_settings_changed(&app, &updated);
    Ok(updated)
}

/// Reloads `settings.json` from disk into [`AppState`] and emits `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::SettingsError`] if reading `settings.json` fails due to an OS I/O
/// error other than `NotFound`.
#[tauri::command]
pub async fn reload_settings<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<AppSettings, BulkHashError> {
    let app_for_io = app.clone();
    let settings = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        Ok(state.load_settings_from_disk()?.into_settings())
    })
    .await?;
    emit_settings_changed(&app, &settings);
    Ok(settings)
}

/// Lists recent file/directory entries (pinned first, then newest first), optionally filtered by
/// `kind` and capped by `limit`.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn list_recent_files(
    state: tauri::State<'_, AppState>,
    request: Option<ListRecentFilesRequest>,
) -> Vec<RecentFileEntry> {
    let filter_kind = request.as_ref().and_then(|req| req.kind);
    let limit = request.as_ref().and_then(|req| req.limit);

    let iter = state
        .settings()
        .recent_files
        .into_iter()
        .filter(|entry| filter_kind.is_none_or(|kind| entry.kind == kind));

    match limit {
        Some(max) => iter.take(max).collect(),
        None => iter.collect(),
    }
}

/// Inserts or updates an entry in `recent_files`, persists `settings.json`, and emits
/// `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if `path` is empty or contains NUL/`..` traversal,
/// or [`BulkHashError::SettingsError`] if persisting `settings.json` fails.
#[tauri::command]
pub async fn add_recent_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: AddRecentFileRequest,
) -> Result<Vec<RecentFileEntry>, BulkHashError> {
    let _ = validate_non_empty_path(&request.path, "path")?;
    let mut entry = RecentFileEntry::new(request.path, request.kind);
    if request.label.is_some() {
        entry.label = request.label;
    }
    entry.algorithm = request.algorithm;
    entry.file_count = request.file_count;
    entry.encrypted = request.encrypted;
    entry.pinned = request.pinned;

    let app_for_io = app.clone();
    let updated = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        state.update_settings_and_persist(|current| {
            current.record_recent_entry(entry);
            Ok(())
        })
    })
    .await?;

    emit_settings_changed(&app, &updated);
    Ok(updated.recent_files)
}

/// Removes matching entries from `recent_files`, persists `settings.json`, and emits
/// `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if `path` is empty, or
/// [`BulkHashError::SettingsError`] if persisting `settings.json` fails.
#[tauri::command]
pub async fn remove_recent_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: RemoveRecentFileRequest,
) -> Result<Vec<RecentFileEntry>, BulkHashError> {
    let _ = validate_non_empty_path(&request.path, "path")?;
    let app_for_io = app.clone();
    let updated = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        state.update_settings_and_persist(|current| {
            let _ = current.remove_recent_entry(&request.path, request.kind);
            Ok(())
        })
    })
    .await?;

    emit_settings_changed(&app, &updated);
    Ok(updated.recent_files)
}

/// Pins or unpins a matching entry in `recent_files`, persists `settings.json`, and emits
/// `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if `path` is empty, or
/// [`BulkHashError::SettingsError`] if persisting `settings.json` fails.
#[tauri::command]
pub async fn toggle_pin_recent_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: PinRecentFileRequest,
) -> Result<Vec<RecentFileEntry>, BulkHashError> {
    let _ = validate_non_empty_path(&request.path, "path")?;
    let app_for_io = app.clone();
    let updated = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        state.update_settings_and_persist(|current| {
            let _ = current.set_recent_pinned(&request.path, request.kind, request.pinned);
            Ok(())
        })
    })
    .await?;

    emit_settings_changed(&app, &updated);
    Ok(updated.recent_files)
}

/// Clears `recent_files` (optionally preserving pinned entries), persists `settings.json`, and
/// emits `bulkhash:settings-changed`.
///
/// # Errors
///
/// Returns [`BulkHashError::SettingsError`] if persisting `settings.json` fails.
#[tauri::command]
pub async fn clear_recent_files<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: Option<ClearRecentFilesRequest>,
) -> Result<Vec<RecentFileEntry>, BulkHashError> {
    let keep_pinned = request.is_some_and(|req| req.keep_pinned);
    let app_for_io = app.clone();
    let updated = run_blocking(move || {
        let state = app_for_io.state::<AppState>();
        state.update_settings_and_persist(|current| {
            let _ = current.clear_recent_entries(keep_pinned);
            Ok(())
        })
    })
    .await?;

    emit_settings_changed(&app, &updated);
    Ok(updated.recent_files)
}

/// Checks all recorded `recent_files` paths on disk in a background worker thread and removes
/// entries whose files or directories no longer exist.
///
/// # Errors
///
/// Returns [`BulkHashError::SettingsError`] if persisting the pruned `settings.json` fails.
#[tauri::command]
pub async fn prune_missing_recent_files<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: Option<PruneRecentFilesRequest>,
) -> Result<PruneRecentFilesResponse, BulkHashError> {
    let keep_pinned = request.is_some_and(|req| req.keep_pinned);
    let paths_to_check: Vec<String> = state
        .settings()
        .recent_files
        .into_iter()
        .filter(|entry| !(keep_pinned && entry.pinned))
        .map(|entry| entry.path)
        .collect();

    let app_for_io = app.clone();
    let (removed_count, updated) = run_blocking(move || {
        let mut missing_paths = HashSet::new();
        for path in paths_to_check {
            if !Path::new(&path).try_exists().unwrap_or(false) {
                missing_paths.insert(path);
            }
        }

        let state = app_for_io.state::<AppState>();
        let mut removed_count = 0usize;
        let updated = state.update_settings_and_persist(|current| {
            let before = current.recent_files.len();
            current.recent_files.retain(|entry| {
                if keep_pinned && entry.pinned {
                    return true;
                }
                !missing_paths.contains(&entry.path)
            });
            removed_count = before.saturating_sub(current.recent_files.len());
            Ok(())
        })?;
        Ok((removed_count, updated))
    })
    .await?;

    if removed_count > 0 {
        emit_settings_changed(&app, &updated);
    }

    Ok(PruneRecentFilesResponse {
        removed_count,
        recent_files: updated.recent_files,
    })
}
