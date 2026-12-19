use crate::app::{
    commands::{
        dto::{
            NotificationPermissionResponse, SendNotificationRequest, SendNotificationResponse,
            SendTestNotificationRequest, UpdateNotificationSettingsRequest,
        },
        run_blocking,
    },
    notifications::{
        MAX_NOTIFICATION_BODY_LEN, MAX_NOTIFICATION_TITLE_LEN, NotificationCategory,
        NotificationDispatchOutcome, NotificationPayload, NotificationSettings,
        build_test_notification_payload, check_notification_permission,
        clamp_notification_min_duration_ms, dispatch_notification_payload, is_app_in_background,
        request_os_notification_permission, validate_notification_sound,
        validate_notification_text,
    },
    state::AppState,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use tauri::Manager;

/// Returns the active OS desktop notification settings managed by [`AppState`].
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn get_notification_settings(state: tauri::State<'_, AppState>) -> NotificationSettings {
    state.notification_settings()
}

/// Applies a partial update to the active OS desktop notification settings and returns the
/// normalized configuration.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if `sound` contains NUL/control characters or
/// exceeds the supported length limit.
#[tauri::command]
pub async fn update_notification_settings<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: UpdateNotificationSettingsRequest,
) -> Result<NotificationSettings, BulkHashError> {
    let mut current = state.notification_settings();

    if let Some(enabled) = request.enabled {
        current.enabled = enabled;
    }
    if let Some(only_when_unfocused) = request.only_when_unfocused {
        current.only_when_unfocused = only_when_unfocused;
    }
    if let Some(min_duration_ms) = request.min_duration_ms {
        current.min_duration_ms = clamp_notification_min_duration_ms(min_duration_ms);
    }
    if let Some(notify_on_error) = request.notify_on_error {
        current.notify_on_error = notify_on_error;
    }
    if let Some(locale) = request.locale {
        current.locale = locale;
    }
    if let Some(sound_patch) = request.sound {
        current.sound = validate_notification_sound(sound_patch.as_deref(), "sound")?;
    }

    run_blocking(move || {
        let state = app.state::<AppState>();
        Ok(state.set_notification_settings(current))
    })
    .await
}

/// Checks whether the operating system currently allows `BulkHash` to display desktop
/// notifications.
///
/// # Errors
///
/// Returns [`BulkHashError::NotificationError`] if the platform permission query fails.
#[tauri::command]
pub async fn get_notification_permission<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<NotificationPermissionResponse, BulkHashError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let permission = check_notification_permission(&app, &state)?;
        Ok(NotificationPermissionResponse::from_permission(permission))
    })
    .await
}

/// Requests OS desktop notification permission from the platform and returns the resulting state.
///
/// # Errors
///
/// Returns [`BulkHashError::AppShuttingDown`] during shutdown or
/// [`BulkHashError::NotificationError`] if the platform permission request fails.
#[tauri::command]
pub async fn request_notification_permission<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
) -> Result<NotificationPermissionResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    run_blocking(move || {
        let state = app.state::<AppState>();
        let permission = request_os_notification_permission(&app, &state)?;
        Ok(NotificationPermissionResponse::from_permission(permission))
    })
    .await
}

/// Validates and sends an OS desktop notification via the native notification backend.
///
/// # Errors
///
/// Returns [`BulkHashError::AppShuttingDown`] during shutdown, [`BulkHashError::InvalidArgument`]
/// when `title`, `body`, or `sound` fails validation, or [`BulkHashError::NotificationError`] if
/// the OS notification daemon rejects delivery.
#[tauri::command]
pub async fn send_notification<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: SendNotificationRequest,
) -> Result<SendNotificationResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let title = validate_notification_text(&request.title, "title", MAX_NOTIFICATION_TITLE_LEN)?;
    let body = validate_notification_text(&request.body, "body", MAX_NOTIFICATION_BODY_LEN)?;
    let requested_sound = validate_notification_sound(request.sound.as_deref(), "sound")?;
    let respect_enabled = request.respect_enabled_setting;
    let only_when_unfocused = request.only_when_unfocused;
    let category = request.category.unwrap_or(NotificationCategory::Custom);

    run_blocking(move || {
        let state = app.state::<AppState>();
        let settings = state.notification_settings();
        let permission = check_notification_permission(&app, &state)?;

        if respect_enabled && !settings.enabled {
            return Ok(SendNotificationResponse {
                delivered: false,
                notification_id: None,
                outcome: NotificationDispatchOutcome::SuppressedDisabled,
                permission,
            });
        }

        if only_when_unfocused && !is_app_in_background(&app, &state) {
            return Ok(SendNotificationResponse {
                delivered: false,
                notification_id: None,
                outcome: NotificationDispatchOutcome::SuppressedWindowFocused,
                permission,
            });
        }

        if !permission.is_granted() {
            return Ok(SendNotificationResponse {
                delivered: false,
                notification_id: None,
                outcome: NotificationDispatchOutcome::SuppressedPermissionDenied,
                permission,
            });
        }

        let id = state.next_notification_id();
        let payload = NotificationPayload {
            id,
            title,
            body,
            sound: requested_sound.or(settings.sound),
            category: Some(category),
            job_id: None,
            job_kind: None,
            snapshot_id: None,
            diff_id: None,
            target_path: None,
        };

        dispatch_notification_payload(&app, &state, &payload)?;

        Ok(SendNotificationResponse {
            delivered: true,
            notification_id: Some(id),
            outcome: NotificationDispatchOutcome::Sent,
            permission,
        })
    })
    .await
}

/// Sends an immediate localized test OS desktop notification so the user can verify desktop
/// notification delivery regardless of window focus or minimum scan duration.
///
/// # Errors
///
/// Returns [`BulkHashError::AppShuttingDown`] during shutdown or
/// [`BulkHashError::NotificationError`] if the OS notification backend returns an error.
#[tauri::command]
pub async fn send_test_notification<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: Option<SendTestNotificationRequest>,
) -> Result<SendNotificationResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let requested_locale = request.and_then(|req| req.locale);
    run_blocking(move || {
        let state = app.state::<AppState>();
        let settings = state.notification_settings();
        let locale = requested_locale.unwrap_or(settings.locale);
        let permission = check_notification_permission(&app, &state)?;
        if !permission.is_granted() {
            return Ok(SendNotificationResponse {
                delivered: false,
                notification_id: None,
                outcome: NotificationDispatchOutcome::SuppressedPermissionDenied,
                permission,
            });
        }

        let id = state.next_notification_id();
        let payload = build_test_notification_payload(id, locale, settings.sound);
        dispatch_notification_payload(&app, &state, &payload)?;

        Ok(SendNotificationResponse {
            delivered: true,
            notification_id: Some(id),
            outcome: NotificationDispatchOutcome::Sent,
            permission,
        })
    })
    .await
}
