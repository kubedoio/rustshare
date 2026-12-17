use crate::buzz_observation::MAX_BUZZ_EVENT_REQUEST_BYTES;
use crate::state::AppState;
use axum::Router;
use rustshare_core::services::MAX_CHAT_EVENT_REQUEST_BYTES;

pub fn health_routes() -> Router<AppState> {
    use axum::routing::get;
    Router::new()
        .route("/health", get(crate::health_check))
        .route("/health/ready", get(crate::handlers::readiness_check))
}

pub fn auth_routes() -> Router<AppState> {
    use axum::routing::{get, post};
    Router::new()
        .route("/api/v1/auth/config", get(crate::oidc::auth_config))
        .route("/api/v1/auth/login", post(crate::handlers::login))
        .route("/api/v1/auth/logout", post(crate::handlers::logout))
        .route("/api/v1/auth/oidc/login", get(crate::oidc::oidc_login))
        .route(
            "/api/v1/auth/oidc/callback",
            get(crate::oidc::oidc_callback),
        )
        .route(
            "/api/v1/auth/oidc/mobile/authorize",
            post(crate::oidc::mobile_oidc_authorize),
        )
        .route(
            "/api/v1/auth/oidc/mobile/exchange",
            post(crate::oidc::mobile_oidc_exchange),
        )
}

pub fn device_auth_routes() -> Router<AppState> {
    use axum::routing::{get, post};
    Router::new()
        .route(
            "/api/v1/auth/device/qr-info",
            get(crate::handlers::device_auth::device_qr_info),
        )
        .route(
            "/api/v1/auth/device/request",
            post(crate::handlers::device_auth::device_request),
        )
        .route(
            "/api/v1/auth/device/poll",
            post(crate::handlers::device_auth::device_poll),
        )
        .route(
            "/api/v1/auth/device/approve",
            post(crate::handlers::device_auth::device_approve),
        )
}

pub fn device_management_routes() -> Router<AppState> {
    use axum::routing::{delete, get};
    Router::new()
        .route(
            "/api/v1/user/devices",
            get(crate::handlers::devices::list_devices),
        )
        .route(
            "/api/v1/user/devices/{id}",
            delete(crate::handlers::devices::revoke_device),
        )
}

pub fn connector_routes() -> Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{get, patch, post};
    Router::new()
        .route(
            "/api/v1/connectors",
            get(crate::handlers::connectors::list_connectors),
        )
        .route(
            "/api/v1/connectors",
            post(crate::handlers::connectors::register_connector),
        )
        .route(
            "/api/v1/connectors/worker/session",
            get(crate::handlers::connectors::worker_session),
        )
        .route(
            "/api/v1/connectors/worker/files/import",
            post(crate::handlers::connectors::import_connector_file)
                .layer(DefaultBodyLimit::max(4 * 1024 * 1024 + 32 * 1024)),
        )
        .route(
            "/api/v1/connectors/worker/files/forget",
            post(crate::handlers::connectors::forget_connector_file)
                .layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/v1/connectors/worker/lease",
            post(crate::handlers::connectors::claim_worker_lease),
        )
        .route(
            "/api/v1/connectors/worker/lease/{lease_id}/renew",
            post(crate::handlers::connectors::renew_worker_lease),
        )
        .route(
            "/api/v1/connectors/worker/lease/{lease_id}/ack",
            post(crate::handlers::connectors::acknowledge_worker_lease),
        )
        .route(
            "/api/v1/connectors/worker/lease/{lease_id}/fail",
            post(crate::handlers::connectors::fail_worker_lease),
        )
        .route(
            "/api/v1/connectors/{id}/worker-credentials",
            post(crate::handlers::connectors::rotate_worker_credential),
        )
        .route(
            "/api/v1/connectors/{id}",
            get(crate::handlers::connectors::get_connector),
        )
        .route(
            "/api/v1/connectors/{id}",
            patch(crate::handlers::connectors::update_connector),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

pub fn feature_routes() -> Router<AppState> {
    use axum::routing::get;
    Router::new().route("/api/v1/features", get(crate::handlers::get_features))
}

pub fn file_routes() -> Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{delete, get, patch, post, put};
    Router::new()
        .route("/api/v1/files", get(crate::handlers::list_files))
        .route(
            "/api/v1/files/starred",
            get(crate::handlers::list_starred_items),
        )
        .route(
            "/api/v1/files/deleted",
            get(crate::handlers::list_deleted_items),
        )
        .route(
            "/api/v1/files/upload",
            post(crate::handlers::upload_file).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/v1/files/{id}", get(crate::handlers::get_file))
        .route("/api/v1/files/{id}", put(crate::handlers::update_file))
        .route("/api/v1/files/{id}", delete(crate::handlers::delete_file))
        .route(
            "/api/v1/files/{id}/star",
            patch(crate::handlers::toggle_file_star),
        )
        .route(
            "/api/v1/files/{id}/restore-from-trash",
            post(crate::handlers::restore_file_from_trash),
        )
        .route(
            "/api/v1/files/{id}/permanent",
            delete(crate::handlers::permanently_delete_file),
        )
        .route(
            "/api/v1/files/{id}/download",
            get(crate::handlers::download_file),
        )
        .route(
            "/api/v1/files/{id}/content",
            get(crate::handlers::download_file_content),
        )
        .route(
            "/api/v1/files/{id}/preview",
            get(crate::handlers::preview_file),
        )
        .route(
            "/api/v1/files/{id}/versions",
            get(crate::handlers::get_file_versions),
        )
        .route(
            "/api/v1/files/{id}/restore",
            post(crate::handlers::restore_file_version),
        )
        .route("/api/v1/files/{id}/move", post(crate::handlers::move_file))
        .route(
            "/api/v1/files/{id}/rename",
            post(crate::handlers::rename_file),
        )
        .route(
            "/api/v1/files/{id}/color",
            patch(crate::handlers::set_file_color),
        )
        .route(
            "/api/v1/files/{id}/thumbnail",
            get(crate::handlers::get_file_thumbnail),
        )
        .route("/api/v1/files/{id}/edit", post(crate::handlers::edit_file))
}

pub fn upload_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        .route(
            "/api/v1/uploads/sessions",
            post(crate::handlers::upload::create_upload_session),
        )
        .route(
            "/api/v1/uploads/sessions",
            get(crate::handlers::upload::list_upload_sessions),
        )
        .route(
            "/api/v1/uploads/sessions/{id}",
            get(crate::handlers::upload::get_upload_session_status),
        )
        .route(
            "/api/v1/uploads/sessions/{id}",
            delete(crate::handlers::upload::abort_upload_session),
        )
        .route(
            "/api/v1/uploads/sessions/{id}/chunks/{index}",
            put(crate::handlers::upload::upload_chunk),
        )
        .route(
            "/api/v1/uploads/sessions/{id}/complete",
            post(crate::handlers::upload::complete_upload),
        )
}

pub fn note_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        .route("/api/v1/notes", post(crate::handlers::create_note))
        .route("/api/v1/notes", get(crate::handlers::list_notes))
        .route(
            "/api/v1/notes/recent",
            get(crate::handlers::list_recent_notes),
        )
        .route("/api/v1/notes/{id}", get(crate::handlers::get_note))
        .route("/api/v1/notes/{id}", put(crate::handlers::save_note))
        .route(
            "/api/v1/notes/{id}/rename",
            post(crate::handlers::rename_note),
        )
        .route("/api/v1/notes/{id}/move", post(crate::handlers::move_note))
        .route(
            "/api/v1/notes/{id}/visibility",
            post(crate::handlers::toggle_visibility),
        )
        .route("/api/v1/notes/{id}", delete(crate::handlers::delete_note))
        .route(
            "/api/v1/notes/{id}/duplicate",
            post(crate::handlers::duplicate_note),
        )
        .route(
            "/api/v1/notes/{id}/resolve-conflict",
            post(crate::handlers::resolve_conflict),
        )
}

pub fn note_public_routes() -> Router<AppState> {
    use axum::routing::get;
    Router::new().route(
        "/api/v1/public/notes/{share_id}",
        get(crate::handlers::get_public_note),
    )
}

pub fn replication_routes() -> Router<AppState> {
    use axum::routing::get;
    Router::new()
        .route(
            "/api/admin/replication/jobs",
            get(crate::replication_handlers::list_replication_jobs),
        )
        .route(
            "/api/admin/replication/summary",
            get(crate::replication_handlers::get_replication_summary),
        )
        .route(
            "/api/admin/replication/targets",
            get(crate::replication_handlers::list_replication_targets),
        )
        .route(
            "/api/v1/files/{id}/replication",
            get(crate::replication_handlers::get_file_replication_status),
        )
        .route(
            "/api/v1/admin/replication/jobs",
            get(crate::replication_handlers::list_replication_jobs),
        )
        .route(
            "/api/v1/admin/replication/summary",
            get(crate::replication_handlers::get_replication_summary),
        )
        .route(
            "/api/v1/admin/replication/targets",
            get(crate::replication_handlers::list_replication_targets),
        )
}

pub fn object_gc_routes() -> Router<AppState> {
    use axum::routing::post;
    Router::new()
        .route(
            "/api/admin/object-gc/orphan-scan",
            post(crate::object_gc_scan::post_orphan_scan),
        )
        .route(
            "/api/admin/object-gc/orphan-reconcile",
            post(crate::object_gc_reconcile::post_orphan_reconcile),
        )
}

pub fn application_routes() -> Router<AppState> {
    use axum::routing::{get, post};
    Router::new()
        .route(
            "/api/v1/applications",
            get(crate::handlers::list_enabled_applications),
        )
        .route(
            "/api/v1/applications/{key}",
            get(crate::handlers::get_application),
        )
        .route(
            "/api/v1/applications/{key}/summary",
            get(crate::handlers::get_application_summary),
        )
        .route(
            "/api/v1/workspace-surface",
            get(crate::handlers::get_workspace_surface),
        )
        .route(
            "/api/v1/applications/from-template",
            post(crate::handlers::create_from_template),
        )
}

pub fn mail_routes() -> Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{delete, get, patch, post};
    Router::new()
        .route(
            "/api/v1/mail/messages",
            get(crate::handlers::mail::list_mail_messages),
        )
        .route(
            "/api/v1/mail/messages/{id}",
            get(crate::handlers::mail::get_mail_message),
        )
        .route(
            "/api/v1/mail/messages/{id}/parts",
            get(crate::handlers::mail::list_mail_message_parts),
        )
        .route(
            "/api/v1/mail/messages/{id}/parts/{part_id}",
            get(crate::handlers::mail::get_mail_message_part),
        )
        .route(
            "/api/v1/mail/messages/{id}/source",
            get(crate::handlers::mail::download_mail_message_source),
        )
        .route(
            "/api/v1/mail/messages/{id}/attachments",
            get(crate::handlers::mail::list_mail_message_attachments),
        )
        .route(
            "/api/v1/mail/messages/{id}/attachments/{attachment_id}",
            get(crate::handlers::mail::download_mail_message_attachment),
        )
        .route(
            "/api/v1/mail/messages/{id}/links",
            get(crate::handlers::mail::list_mail_links)
                .post(crate::handlers::mail::create_mail_link),
        )
        .route(
            "/api/v1/mail/messages/{id}/links/{link_id}",
            delete(crate::handlers::mail::delete_mail_link),
        )
        .route(
            "/api/v1/mail/upload",
            post(crate::handlers::mail::upload_mail).layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/api/v1/mail/send",
            post(crate::handlers::mail::send_mail_message),
        )
        .route(
            "/api/v1/mail/accounts",
            get(crate::handlers::mail::list_mail_accounts)
                .post(crate::handlers::mail::create_mail_account),
        )
        .route(
            "/api/v1/mail/accounts/{id}",
            get(crate::handlers::mail::get_mail_account)
                .patch(crate::handlers::mail::update_mail_account)
                .delete(crate::handlers::mail::delete_mail_account),
        )
        .route(
            "/api/v1/mail/accounts/{id}/test",
            post(crate::handlers::mail::test_mail_account),
        )
        .route(
            "/api/v1/mail/accounts/{id}/smtp",
            get(crate::handlers::mail::get_smtp_settings_handler)
                .put(crate::handlers::mail::create_or_update_smtp_settings_handler)
                .delete(crate::handlers::mail::delete_smtp_settings_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/smtp/test",
            post(crate::handlers::mail::test_smtp_connection_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/send",
            post(crate::handlers::mail::send_outbound_mail_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/reply",
            post(crate::handlers::mail::reply_mail_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/reply-all",
            post(crate::handlers::mail::reply_all_mail_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/forward",
            post(crate::handlers::mail::forward_mail_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/drafts",
            get(crate::handlers::mail::list_drafts_handler)
                .post(crate::handlers::mail::create_draft_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/drafts/{draft_id}",
            get(crate::handlers::mail::get_draft_handler)
                .put(crate::handlers::mail::update_draft_handler)
                .delete(crate::handlers::mail::discard_draft_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/drafts/{draft_id}/send",
            post(crate::handlers::mail::send_draft_handler),
        )
        .route(
            "/api/v1/mail/accounts/{id}/folders",
            get(crate::handlers::mail::list_mail_account_folders),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages",
            get(crate::handlers::mail::list_mail_account_messages),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/mark-read",
            post(crate::handlers::mail::mark_mail_message_read),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/mark-unread",
            post(crate::handlers::mail::mark_mail_message_unread),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/star",
            post(crate::handlers::mail::star_mail_message),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/unstar",
            post(crate::handlers::mail::unstar_mail_message),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/body",
            get(crate::handlers::mail::get_remote_mail_message_body),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/attachments/{index}",
            get(crate::handlers::mail::download_remote_mail_attachment),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/source",
            get(crate::handlers::mail::download_remote_mail_message_source),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/move",
            post(crate::handlers::mail::move_mail_message),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/archive",
            post(crate::handlers::mail::archive_mail_message),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}/trash",
            post(crate::handlers::mail::trash_mail_message),
        )
        .route(
            "/api/v1/mail/accounts/{id}/messages/{uid}",
            delete(crate::handlers::mail::delete_mail_message),
        )
        .route(
            "/api/v1/mail/accounts/{id}/import",
            post(crate::handlers::mail::create_mail_import_job),
        )
        .route(
            "/api/v1/mail/import-jobs",
            get(crate::handlers::mail::list_mail_import_jobs),
        )
        .route(
            "/api/v1/mail/import-jobs/{id}",
            get(crate::handlers::mail::get_mail_import_job),
        )
        .route(
            "/api/v1/mail/accounts/{id}/archive-jobs",
            get(crate::handlers::mail::list_mail_archive_jobs)
                .post(crate::handlers::mail::create_mail_archive_job),
        )
        .route(
            "/api/v1/mail/archive-jobs/{job_id}",
            get(crate::handlers::mail::get_mail_archive_job)
                .delete(crate::handlers::mail::delete_mail_archive_job),
        )
        .route(
            "/api/v1/mail/archive-jobs/{job_id}/cancel",
            patch(crate::handlers::mail::cancel_mail_archive_job),
        )
}

pub fn calendar_routes() -> Router<AppState> {
    use axum::routing::delete;
    // Bound the whole multipart request as well as the import handler's
    // per-file limit, so ignored fields cannot consume the server-wide 2 GiB.
    const MAX_CALENDAR_IMPORT_REQUEST_BYTES: usize = 11 * 1024 * 1024;

    use axum::routing::{get, patch, post};
    Router::new()
        .route(
            "/api/v1/calendar/events",
            get(crate::handlers::calendar::list_calendar_events)
                .post(crate::handlers::calendar::create_calendar_event),
        )
        .route(
            "/api/v1/calendar/events/{id}",
            get(crate::handlers::calendar::get_calendar_event)
                .patch(crate::handlers::calendar::update_calendar_event)
                .delete(crate::handlers::calendar::delete_calendar_event),
        )
        .route(
            "/api/v1/calendar/events/{id}/export",
            get(crate::handlers::calendar::export_calendar_event),
        )
        .route(
            "/api/v1/calendar/events/{id}/meeting",
            post(crate::handlers::calendar::create_calendar_event_meeting),
        )
        .route(
            "/api/v1/calendar/events/{id}/notes",
            post(crate::handlers::calendar::open_calendar_event_note)
                .delete(crate::handlers::calendar::unlink_calendar_event_note),
        )
        .route(
            "/api/v1/calendar/notes/{note_id}/event",
            get(crate::handlers::calendar::get_calendar_event_for_note),
        )
        .route(
            "/api/v1/calendar/events/{id}/mail-link",
            get(crate::handlers::calendar::get_calendar_event_mail_link),
        )
        .route(
            "/api/v1/calendar/mail-links",
            get(crate::handlers::calendar::list_calendar_mail_links)
                .post(crate::handlers::calendar::create_calendar_mail_link),
        )
        .route(
            "/api/v1/calendar/mail-links/{id}",
            delete(crate::handlers::calendar::delete_calendar_mail_link),
        )
        .route(
            "/api/v1/calendar/sources",
            get(crate::handlers::calendar::list_calendar_sources)
                .post(crate::handlers::calendar::create_calendar_source),
        )
        .route(
            "/api/v1/calendar/sources/{id}",
            patch(crate::handlers::calendar::update_calendar_source)
                .delete(crate::handlers::calendar::delete_calendar_source),
        )
        .route(
            "/api/v1/calendar/sources/{kind}/connect",
            get(crate::handlers::calendar::connect_calendar_source),
        )
        .route(
            "/api/v1/calendar/providers",
            get(crate::handlers::calendar::get_calendar_providers),
        )
        .route(
            "/api/v1/calendar/oauth/{kind}/callback",
            get(crate::handlers::calendar::calendar_oauth_callback),
        )
        .route(
            "/api/v1/calendar/sources/{id}/disconnect",
            post(crate::handlers::calendar::disconnect_calendar_source),
        )
        .route(
            "/api/v1/calendar/sources/{id}/resync",
            post(crate::handlers::calendar::resync_calendar_source),
        )
        .route(
            "/api/v1/calendar/import/preview",
            post(crate::handlers::calendar::preview_calendar_import).layer(
                axum::extract::DefaultBodyLimit::max(MAX_CALENDAR_IMPORT_REQUEST_BYTES),
            ),
        )
        .route(
            "/api/v1/calendar/import",
            post(crate::handlers::calendar::import_calendar_file).layer(
                axum::extract::DefaultBodyLimit::max(MAX_CALENDAR_IMPORT_REQUEST_BYTES),
            ),
        )
        .route(
            "/api/v1/calendar/import-jobs",
            get(crate::handlers::calendar::list_calendar_import_jobs),
        )
        .route(
            "/api/v1/calendar/import-jobs/{id}",
            get(crate::handlers::calendar::get_calendar_import_job),
        )
}

pub fn kanban_routes() -> Router<AppState> {
    use axum::routing::{delete, get, patch, post, put};
    Router::new()
        .route(
            "/api/v1/applications/kanban/boards",
            get(crate::handlers::list_boards),
        )
        .route(
            "/api/v1/applications/kanban/boards",
            post(crate::handlers::create_board),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}",
            get(crate::handlers::get_board),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}",
            patch(crate::handlers::update_board),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}/archive",
            post(crate::handlers::archive_board),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}/cards",
            get(crate::handlers::list_cards),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}/cards",
            post(crate::handlers::create_card),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}",
            get(crate::handlers::get_card),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/detail",
            get(crate::handlers::get_card_detail),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}",
            patch(crate::handlers::update_card),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/description",
            put(crate::handlers::update_card_description),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/move",
            post(crate::handlers::move_card),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/archive",
            post(crate::handlers::archive_card),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}",
            delete(crate::handlers::delete_card),
        )
        // Labels
        .route(
            "/api/v1/applications/kanban/boards/{board_id}/labels",
            post(crate::handlers::create_label),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}/labels/{label_id}",
            patch(crate::handlers::update_label),
        )
        .route(
            "/api/v1/applications/kanban/boards/{board_id}/labels/{label_id}",
            delete(crate::handlers::delete_label),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/labels",
            post(crate::handlers::add_card_label),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/labels/{label_id}",
            delete(crate::handlers::remove_card_label),
        )
        // Assignees
        .route(
            "/api/v1/applications/kanban/assignable-users",
            get(crate::handlers::get_assignable_users),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/assignees",
            post(crate::handlers::assign_card_member),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/assignees/{assignee_id}",
            delete(crate::handlers::unassign_card_member),
        )
        // Attachments
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/attachments",
            post(crate::handlers::add_card_attachment),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/attachments/{attachment_id}",
            delete(crate::handlers::delete_card_attachment),
        )
        // Checklists
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/checklists",
            post(crate::handlers::create_checklist),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/checklists/{checklist_id}/items",
            post(crate::handlers::create_checklist_item),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/checklists/{checklist_id}/items/{item_id}",
            patch(crate::handlers::toggle_checklist_item),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/checklists/{checklist_id}/items/{item_id}",
            delete(crate::handlers::delete_checklist_item),
        )
        .route(
            "/api/v1/applications/kanban/cards/{card_id}/checklists/{checklist_id}",
            delete(crate::handlers::delete_checklist),
        )
}

pub fn decision_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        .route("/api/v1/decisions", get(crate::handlers::list_decisions))
        .route("/api/v1/decisions", post(crate::handlers::create_decision))
        .route("/api/v1/decisions/{id}", get(crate::handlers::get_decision))
        .route(
            "/api/v1/decisions/{id}/meetings",
            get(crate::handlers::meeting_decisions::decision_meetings),
        )
        .route(
            "/api/v1/decisions/{id}",
            put(crate::handlers::update_decision),
        )
        .route(
            "/api/v1/decisions/{id}",
            delete(crate::handlers::delete_decision),
        )
        .route(
            "/api/v1/decisions/{id}/rename",
            post(crate::handlers::rename_decision),
        )
        .route(
            "/api/v1/decisions/{id}/move",
            post(crate::handlers::move_decision),
        )
        .route(
            "/api/v1/decisions/{id}/duplicate",
            post(crate::handlers::duplicate_decision),
        )
}

pub fn meeting_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        .route("/api/v1/meetings", get(crate::handlers::list_meetings))
        .route("/api/v1/meetings", post(crate::handlers::create_meeting))
        .route("/api/v1/meetings/{id}", get(crate::handlers::get_meeting))
        .route(
            "/api/v1/meetings/{id}/actions",
            get(crate::handlers::meeting_actions::list_meeting_actions)
                .post(crate::handlers::meeting_actions::create_meeting_action),
        )
        .route(
            "/api/v1/meetings/{id}/actions/{action_id}",
            get(crate::handlers::meeting_actions::get_meeting_action)
                .put(crate::handlers::meeting_actions::update_meeting_action),
        )
        .route(
            "/api/v1/meetings/{id}/action-assignees",
            get(crate::handlers::meeting_actions::action_assignees),
        )
        .route(
            "/api/v1/meetings/{id}/decisions",
            get(crate::handlers::meeting_decisions::list_meeting_decisions)
                .post(crate::handlers::meeting_decisions::create_meeting_decision),
        )
        .route(
            "/api/v1/meetings/{id}/decisions/links",
            post(crate::handlers::meeting_decisions::link_meeting_decision),
        )
        .route(
            "/api/v1/meetings/{id}/decisions/{link_id}",
            delete(crate::handlers::meeting_decisions::unlink_meeting_decision),
        )
        .route(
            "/api/v1/meetings/{id}",
            put(crate::handlers::update_meeting),
        )
        .route(
            "/api/v1/meetings/{id}",
            delete(crate::handlers::delete_meeting),
        )
        .route(
            "/api/v1/meetings/{id}/move",
            post(crate::handlers::move_meeting),
        )
        .route(
            "/api/v1/meetings/{id}/duplicate",
            post(crate::handlers::duplicate_meeting),
        )
        .route(
            "/api/v1/meetings/{id}/resources",
            get(crate::handlers::meetings::list_meeting_resources)
                .post(crate::handlers::meetings::link_meeting_resource),
        )
        .route(
            "/api/v1/meetings/{id}/resources/{link_id}",
            delete(crate::handlers::meetings::unlink_meeting_resource),
        )
}

pub fn standup_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        .route("/api/v1/standups", get(crate::handlers::list_standups))
        .route("/api/v1/standups", post(crate::handlers::create_standup))
        .route("/api/v1/standups/{id}", get(crate::handlers::get_standup))
        .route(
            "/api/v1/standups/{id}",
            put(crate::handlers::update_standup),
        )
        .route(
            "/api/v1/standups/{id}",
            delete(crate::handlers::delete_standup),
        )
        .route(
            "/api/v1/standups/{id}/move",
            post(crate::handlers::move_standup),
        )
        .route(
            "/api/v1/standups/{id}/duplicate",
            post(crate::handlers::duplicate_standup),
        )
}

pub fn brainstorming_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        .route(
            "/api/v1/applications/brainstorming/boards",
            get(crate::handlers::list_brainstorm_boards),
        )
        .route(
            "/api/v1/applications/brainstorming/boards",
            post(crate::handlers::create_brainstorm_board),
        )
        .route(
            "/api/v1/applications/brainstorming/boards/{board_id}",
            get(crate::handlers::get_brainstorm_board),
        )
        .route(
            "/api/v1/applications/brainstorming/boards/{board_id}/source",
            get(crate::handlers::get_brainstorm_board_source),
        )
        .route(
            "/api/v1/applications/brainstorming/boards/{board_id}/source",
            put(crate::handlers::save_brainstorm_board_source).layer(
                axum::extract::DefaultBodyLimit::max(
                    crate::services::brainstorming_service::MAX_BRAINSTORM_SOURCE_BYTES,
                ),
            ),
        )
        .route(
            "/api/v1/applications/brainstorming/boards/{board_id}/preview",
            put(crate::handlers::update_brainstorm_board_preview),
        )
        .route(
            "/api/v1/applications/brainstorming/boards/{board_id}",
            delete(crate::handlers::delete_brainstorm_board),
        )
}

pub fn chat_integration_routes() -> Router<AppState> {
    // Webhook bytes are buffered before the handler can authenticate their
    // signature, so keep this public request path tightly bounded.
    use axum::routing::{get, patch, post};
    Router::new()
        .route(
            "/api/v1/applications/chat/status",
            get(crate::handlers::chat_app::chat_status),
        )
        .route(
            "/api/v1/applications/chat/channels",
            get(crate::handlers::chat_app::list_channels),
        )
        .route(
            "/api/v1/applications/chat/messages",
            get(crate::handlers::chat_app::list_messages),
        )
        .route(
            "/api/v1/applications/chat/messages/{message_id}",
            get(crate::handlers::chat_app::get_message),
        )
        .route(
            "/api/v1/applications/chat/identity-binding/challenge",
            post(crate::handlers::chat_identity::create_challenge),
        )
        .route(
            "/api/v1/applications/chat/identity-binding/verify",
            post(crate::handlers::chat_identity::verify_binding),
        )
        .route(
            "/api/v1/applications/chat/identity-replacements",
            post(crate::handlers::chat_identity::initiate_replacement),
        )
        .route(
            "/api/v1/applications/chat/identity-replacements/{operation_id}",
            get(crate::handlers::chat_identity::replacement_status),
        )
        .route(
            "/api/v1/applications/chat/admission",
            post(crate::handlers::chat_identity::admit_identity),
        )
        .route(
            "/api/v1/applications/chat/attachments/prepare",
            post(crate::handlers::chat_resource::prepare_attachment),
        )
        .route(
            "/api/v1/applications/chat/attachments/preview",
            post(crate::handlers::chat_resource::preview_attachment),
        )
        .route(
            "/api/v1/applications/chat/attachments/open",
            post(crate::handlers::chat_resource::open_attachment),
        )
        .route(
            "/api/v1/admin/applications/chat/workspaces/{workspace_id}/community",
            post(crate::handlers::chat_identity::configure_mapping),
        )
        .route(
            "/api/v1/admin/applications/chat/workspaces/{workspace_id}/community",
            get(crate::handlers::chat_identity::get_community_mapping),
        )
        .route(
            "/api/v1/admin/applications/chat/workspaces/{workspace_id}/community",
            patch(crate::handlers::chat_identity::update_community_mapping),
        )
        .route(
            "/api/v1/admin/applications/chat/workspaces/{workspace_id}/provision",
            post(crate::handlers::chat_identity::provision_community_mapping),
        )
        .route(
            "/api/v1/admin/applications/chat/principals/{principal_id}/revoke",
            post(crate::handlers::chat_identity::revoke_principal),
        )
        .route(
            "/api/v1/admin/applications/chat/replacements/{operation_id}/recover",
            post(crate::handlers::chat_identity::recover_replacement),
        )
        .route(
            "/api/v1/admin/applications/memory/chat/reconcile",
            post(crate::handlers::memory_reconcile::reconcile_chat_memory),
        )
        .route(
            "/api/v1/admin/applications/memory/files/reconcile",
            post(crate::handlers::memory_reconcile::reconcile_files_memory),
        )
        .route(
            "/api/v1/admin/applications/memory/files/reconcile/status",
            get(crate::memory_files_reconcile_worker::get_status),
        )
        .route(
            "/api/v1/admin/applications/memory/files/reconcile/retry",
            post(crate::memory_files_reconcile_worker::retry),
        )
        .route(
            "/api/v1/admin/applications/memory/files/orphans/status",
            get(crate::handlers::memory_orphan_cleanup::get_status),
        )
        .route(
            "/api/v1/admin/applications/memory/files/orphans/retry",
            post(crate::handlers::memory_orphan_cleanup::retry),
        )
        .route(
            "/api/v1/integrations/chat/unfurl",
            post(crate::handlers::chat_integration::unfurl_link),
        )
        .route(
            "/api/v1/integrations/chat/unfurl/public",
            post(crate::handlers::chat_integration::unfurl_link_public),
        )
        .route(
            "/api/v1/integrations/chat/events",
            post(crate::handlers::chat_integration::receive_chat_event)
                .layer(chat_event_body_limit()),
        )
        .route(
            "/api/v1/integrations/webhooks/dispatch",
            post(crate::handlers::chat_integration::dispatch_webhooks),
        )
        .route(
            "/api/v1/admin/integrations/chat/webhooks",
            get(crate::handlers::chat_integration::list_chat_webhooks),
        )
        .route(
            "/api/v1/admin/integrations/chat/webhooks",
            post(crate::handlers::chat_integration::register_chat_webhook),
        )
}

fn chat_event_body_limit() -> axum::extract::DefaultBodyLimit {
    axum::extract::DefaultBodyLimit::max(MAX_CHAT_EVENT_REQUEST_BYTES)
}

/// Buzz event ingestion (observation half of the Buzz → Elembra Memory
/// projection, ADR-0033/ADR-0034).
pub fn buzz_observation_routes() -> Router<AppState> {
    // The request is buffered before its HMAC is checked; bound unauthenticated
    // traffic independently of the global upload allowance.
    use axum::routing::post;
    Router::new().route(
        "/api/v1/integrations/buzz/events",
        post(crate::handlers::buzz_events::receive_buzz_event).layer(buzz_event_body_limit()),
    )
}

fn buzz_event_body_limit() -> axum::extract::DefaultBodyLimit {
    axum::extract::DefaultBodyLimit::max(MAX_BUZZ_EVENT_REQUEST_BYTES)
}

/// Internal Memory-worker source contract. HMAC authenticates the workload;
/// handlers derive one-file scope from current Files state.
pub fn memory_worker_routes() -> Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::post;
    Router::new()
        .route(
            "/internal/v1/memory/files/snapshot",
            post(crate::memory_worker_files_api::files_snapshot),
        )
        .route(
            "/internal/v1/memory/files/reconcile/tenants",
            post(crate::memory_worker_reconcile_api::tenant_page),
        )
        .route(
            "/internal/v1/memory/files/reconcile/page",
            post(crate::memory_worker_reconcile_api::source_page),
        )
        .layer(DefaultBodyLimit::max(4 * 1024))
}

pub fn admin_routes() -> Router<AppState> {
    const MAX_BULK_ONBOARDING_REQUEST_BYTES: usize = 1024 * 1024;
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{delete, get, patch, post, put};
    Router::new()
        .route(
            "/api/v1/admin/applications",
            get(crate::handlers::admin::applications::list_applications),
        )
        .route(
            "/api/v1/admin/applications/{key}",
            get(crate::handlers::admin::applications::get_application),
        )
        .route(
            "/api/v1/admin/applications/{key}/enable",
            post(crate::handlers::admin::applications::enable_application),
        )
        .route(
            "/api/v1/admin/applications/{key}/disable",
            post(crate::handlers::admin::applications::disable_application),
        )
        .route(
            "/api/v1/admin/applications/{key}",
            patch(crate::handlers::admin::applications::update_application),
        )
        .route(
            "/api/v1/admin/applications/{key}/templates",
            get(crate::handlers::admin::templates::list_templates_by_application),
        )
        .route(
            "/api/v1/admin/templates",
            get(crate::handlers::admin::templates::list_templates),
        )
        .route(
            "/api/v1/admin/templates",
            post(crate::handlers::admin::templates::create_template),
        )
        .route(
            "/api/v1/admin/templates/{key}",
            get(crate::handlers::admin::templates::get_template),
        )
        .route(
            "/api/v1/admin/templates/{key}",
            put(crate::handlers::admin::templates::update_template),
        )
        .route(
            "/api/v1/admin/templates/{key}",
            delete(crate::handlers::admin::templates::delete_template),
        )
        .route(
            "/api/v1/admin/templates/{key}/duplicate",
            post(crate::handlers::admin::templates::duplicate_template),
        )
        .route(
            "/api/v1/admin/users",
            get(crate::handlers::admin::users::list_admin_users),
        )
        .route(
            "/api/v1/admin/users",
            post(crate::handlers::admin::users::create_admin_user),
        )
        .route(
            "/api/v1/admin/users/{id}",
            get(crate::handlers::admin::users::get_admin_user),
        )
        .route(
            "/api/v1/admin/users/{id}",
            patch(crate::handlers::admin::users::update_admin_user),
        )
        .route(
            "/api/v1/admin/users/{id}/disable",
            post(crate::handlers::admin::users::disable_admin_user),
        )
        .route(
            "/api/v1/admin/users/{id}/enable",
            post(crate::handlers::admin::users::enable_admin_user),
        )
        .route(
            "/api/v1/admin/users/{id}",
            delete(crate::handlers::admin::users::delete_admin_user),
        )
        .route(
            "/api/v1/admin/audit",
            get(crate::handlers::admin::audit::list_audit_log),
        )
        .route(
            "/api/v1/organization-admin/capability",
            get(crate::handlers::organization_admin::capability),
        )
        .route("/api/v1/organization-admin/users", get(crate::handlers::organization_admin::users))
        .route(
            "/api/v1/organization-admin/users/bulk",
            post(crate::handlers::organization_admin::bulk_invite_users)
                .layer(DefaultBodyLimit::max(MAX_BULK_ONBOARDING_REQUEST_BYTES)),
        )
        .route(
            "/api/v1/organization-admin/users/offboard",
            post(crate::handlers::organization_admin::offboard_users)
                .layer(DefaultBodyLimit::max(MAX_BULK_ONBOARDING_REQUEST_BYTES)),
        )
        .route(
            "/api/v1/organization-admin/invitations",
            get(crate::handlers::organization_admin::invitations::list_invitations),
        )
        .route(
            "/api/v1/organization-admin/invitations/{id}/resend",
            post(crate::handlers::organization_admin::invitations::resend_invitation),
        )
        .route(
            "/api/v1/organization-admin/invitations/{id}/cancel",
            post(crate::handlers::organization_admin::invitations::cancel_invitation),
        )
        .route("/api/v1/organization-admin/users/{id}", get(crate::handlers::organization_admin::user))
        .route("/api/v1/organization-admin/groups", get(crate::handlers::organization_admin::groups).post(crate::handlers::organization_admin::create_group))
        .route("/api/v1/organization-admin/groups/{id}", get(crate::handlers::organization_admin::group))
        .route("/api/v1/organization-admin/groups/{id}", patch(crate::handlers::organization_admin::update_group).delete(crate::handlers::organization_admin::delete_group))
        .route("/api/v1/organization-admin/groups/{id}/members", get(crate::handlers::organization_admin::members).post(crate::handlers::organization_admin::add_member))
        .route("/api/v1/organization-admin/groups/{id}/members/{user_id}", delete(crate::handlers::organization_admin::remove_member))
        .route("/api/v1/organization-admin/audit", get(crate::handlers::organization_admin::audit))
        .route(
            "/api/v1/admin/organizations/{tenant_id}/administrators",
            get(crate::handlers::admin::organization_administrators::list_organization_administrators),
        )
        .route(
            "/api/v1/admin/organizations/{tenant_id}/administrators/{user_id}",
            post(crate::handlers::admin::organization_administrators::grant_organization_administrator),
        )
        .route(
            "/api/v1/admin/organizations/{tenant_id}/administrators/{user_id}",
            delete(crate::handlers::admin::organization_administrators::revoke_organization_administrator),
        )
        .route(
            "/api/v1/admin/workflows",
            get(crate::handlers::admin::workflows::list_workflows),
        )
        .route(
            "/api/v1/admin/workflows/{id}",
            get(crate::handlers::admin::workflows::get_workflow),
        )
        .route(
            "/api/v1/admin/workflows/{id}",
            put(crate::handlers::admin::workflows::update_workflow),
        )
        .route(
            "/api/v1/admin/workflows/{id}/enable",
            post(crate::handlers::admin::workflows::enable_workflow),
        )
        .route(
            "/api/v1/admin/workflows/{id}/disable",
            post(crate::handlers::admin::workflows::disable_workflow),
        )
        .route(
            "/api/v1/admin/groups",
            get(crate::handlers::admin::groups::list_groups),
        )
        .route(
            "/api/v1/admin/groups",
            post(crate::handlers::admin::groups::create_group),
        )
        .route(
            "/api/v1/admin/groups/{id}",
            get(crate::handlers::admin::groups::get_group),
        )
        .route(
            "/api/v1/admin/groups/{id}",
            patch(crate::handlers::admin::groups::update_group),
        )
        .route(
            "/api/v1/admin/groups/{id}",
            delete(crate::handlers::admin::groups::delete_group),
        )
        .route(
            "/api/v1/admin/groups/{id}/members",
            post(crate::handlers::admin::groups::add_member),
        )
        .route(
            "/api/v1/admin/groups/{id}/members/{user_id}",
            delete(crate::handlers::admin::groups::remove_member),
        )
        .route(
            "/api/v1/admin/config/oidc",
            get(crate::handlers::admin::config::get_oidc_config),
        )
        .route(
            "/api/v1/admin/config/oidc",
            put(crate::handlers::admin::config::update_oidc_config),
        )
        .route(
            "/api/v1/admin/config/oidc/test",
            post(crate::handlers::admin::config::test_oidc_config),
        )
        .route(
            "/api/v1/admin/config/smtp",
            get(crate::handlers::admin::config::get_smtp_config),
        )
        .route(
            "/api/v1/admin/config/smtp",
            put(crate::handlers::admin::config::update_smtp_config),
        )
        .route(
            "/api/v1/admin/config/smtp/test",
            post(crate::handlers::admin::config::test_smtp_config),
        )
        .route(
            "/api/v1/admin/config/security",
            get(crate::handlers::admin::config::get_security_config),
        )
        .route(
            "/api/v1/admin/config/security",
            put(crate::handlers::admin::config::update_security_config),
        )
        .route(
            "/api/v1/admin/integrations/webhooks",
            get(crate::handlers::admin::webhooks::list_webhooks),
        )
        .route(
            "/api/v1/admin/integrations/webhooks",
            post(crate::handlers::admin::webhooks::create_webhook),
        )
        .route(
            "/api/v1/admin/integrations/webhooks/{id}",
            patch(crate::handlers::admin::webhooks::update_webhook),
        )
        .route(
            "/api/v1/admin/integrations/webhooks/{id}",
            delete(crate::handlers::admin::webhooks::delete_webhook),
        )
        .route(
            "/api/v1/admin/integrations/webhooks/{id}/test",
            post(crate::handlers::admin::webhooks::test_webhook),
        )
}

pub fn scim_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post};
    Router::new()
        .route(
            "/api/v1/scim/users",
            post(crate::handlers::scim::provision_user),
        )
        .route(
            "/api/v1/scim/users/{external_id}",
            delete(crate::handlers::scim::deprovision_user),
        )
        .route(
            "/api/v1/scim/groups",
            post(crate::handlers::scim::provision_group),
        )
        .route(
            "/api/v1/scim/groups/{external_id}",
            delete(crate::handlers::scim::delete_group),
        )
        .route(
            "/scim/v2/Users",
            get(crate::handlers::scim_v2::list_users).post(crate::handlers::scim_v2::create_user),
        )
        .route(
            "/scim/v2/Users/{id}",
            get(crate::handlers::scim_v2::get_user)
                .put(crate::handlers::scim_v2::update_user)
                .patch(crate::handlers::scim_v2::patch_user)
                .delete(crate::handlers::scim_v2::delete_user),
        )
        .route(
            "/scim/v2/Groups",
            get(crate::handlers::scim_v2::list_groups).post(crate::handlers::scim_v2::create_group),
        )
        .route(
            "/scim/v2/Groups/{id}",
            get(crate::handlers::scim_v2::get_group)
                .put(crate::handlers::scim_v2::update_group)
                .patch(crate::handlers::scim_v2::patch_group)
                .delete(crate::handlers::scim_v2::delete_group),
        )
        .route(
            "/scim/v2/ServiceProviderConfig",
            get(crate::handlers::scim_v2::get_service_provider_config),
        )
        .route(
            "/scim/v2/ResourceTypes",
            get(crate::handlers::scim_v2::get_resource_types),
        )
        .route(
            "/scim/v2/Schemas",
            get(crate::handlers::scim_v2::get_schemas),
        )
}

pub fn folder_routes() -> Router<AppState> {
    use axum::routing::{delete, get, patch, post};
    Router::new()
        .route("/api/v1/folders", post(crate::handlers::create_folder))
        .route(
            "/api/v1/folders/root/contents",
            get(crate::handlers::get_root_contents),
        )
        .route(
            "/api/v1/folders/tree",
            get(crate::handlers::get_folder_tree),
        )
        .route(
            "/api/v1/folders/{id}/contents",
            get(crate::handlers::get_folder_contents),
        )
        .route(
            "/api/v1/folders/{id}/star",
            patch(crate::handlers::toggle_folder_star),
        )
        .route(
            "/api/v1/folders/{id}/restore-from-trash",
            post(crate::handlers::restore_folder_from_trash),
        )
        .route(
            "/api/v1/folders/{id}/permanent",
            delete(crate::handlers::permanently_delete_folder),
        )
        .route(
            "/api/v1/folders/{id}/move",
            post(crate::handlers::move_folder),
        )
        .route(
            "/api/v1/folders/{id}/rename",
            post(crate::handlers::rename_folder),
        )
        .route(
            "/api/v1/folders/{id}/download",
            get(crate::handlers::download_folder),
        )
        .route("/api/v1/folders/{id}", get(crate::handlers::get_folder))
        .route(
            "/api/v1/folders/{id}",
            delete(crate::handlers::delete_folder),
        )
}

pub fn share_routes() -> Router<AppState> {
    use axum::routing::{delete, get, post, put};
    Router::new()
        // Public file/folder shares
        .route(
            "/api/v1/files/{file_id}/shares",
            post(crate::handlers::create_public_file_share),
        )
        .route(
            "/api/v1/folders/{folder_id}/shares",
            post(crate::handlers::create_public_folder_share),
        )
        .route(
            "/api/v1/files/{file_id}/shares",
            get(crate::handlers::list_public_file_shares),
        )
        .route(
            "/api/v1/folders/{folder_id}/shares",
            get(crate::handlers::list_public_folder_shares),
        )
        .route("/api/v1/shares", get(crate::handlers::list_user_shares))
        .route(
            "/api/v1/shares/{id}/access-log",
            get(crate::handlers::get_share_access_log),
        )
        .route("/api/v1/shares/{id}", delete(crate::handlers::revoke_share))
        // Internal user shares
        .route(
            "/api/v1/files/{id}/share",
            post(crate::handlers::create_file_share),
        )
        .route(
            "/api/v1/folders/{id}/share",
            post(crate::handlers::create_folder_share),
        )
        .route(
            "/api/v1/shares/received",
            get(crate::handlers::list_received_shares),
        )
        .route(
            "/api/v1/files/{id}/recipients",
            get(crate::handlers::list_file_recipients),
        )
        .route(
            "/api/v1/folders/{id}/recipients",
            get(crate::handlers::list_folder_recipients),
        )
        .route(
            "/api/v1/shares/{id}/permission",
            put(crate::handlers::update_recipient_permission),
        )
        .route(
            "/api/v1/shares/{id}/recipient",
            delete(crate::handlers::remove_recipient),
        )
        .route(
            "/api/v1/shares/folders/{id}/contents",
            get(crate::handlers::get_user_shared_folder_contents),
        )
        .route(
            "/api/v1/shares/folders/{id}/tree",
            get(crate::handlers::get_user_shared_folder_tree),
        )
        // Group shares
        .route(
            "/api/v1/files/{id}/share/group",
            post(crate::handlers::create_file_group_share),
        )
        .route(
            "/api/v1/files/{id}/share/groups",
            get(crate::handlers::list_file_group_shares),
        )
        .route(
            "/api/v1/folders/{id}/share/group",
            post(crate::handlers::create_folder_group_share),
        )
        .route(
            "/api/v1/folders/{id}/share/groups",
            get(crate::handlers::list_folder_group_shares),
        )
        .route(
            "/api/v1/shares/{id}/group",
            delete(crate::handlers::revoke_group_share),
        )
        .route(
            "/api/v1/shares/{id}/group/permission",
            put(crate::handlers::update_group_share_permission),
        )
}

pub fn user_routes() -> Router<AppState> {
    use axum::routing::{delete, get, patch, post};
    Router::new()
        .route("/api/users/me", get(crate::handlers::get_user_profile))
        .route("/api/v1/users/me", get(crate::handlers::get_user_profile))
        .route("/api/v1/me", get(crate::handlers::get_user_profile))
        .route(
            "/api/users/me/theme",
            patch(crate::handlers::update_user_theme),
        )
        .route(
            "/api/v1/users/me/theme",
            patch(crate::handlers::update_user_theme),
        )
        .route(
            "/api/v1/me/theme",
            patch(crate::handlers::update_user_theme),
        )
        .route(
            "/api/users/me/sessions",
            get(crate::handlers::list_user_sessions),
        )
        .route(
            "/api/v1/users/me/sessions",
            get(crate::handlers::list_user_sessions),
        )
        .route(
            "/api/v1/me/sessions",
            get(crate::handlers::list_user_sessions),
        )
        .route(
            "/api/users/me/security-events",
            get(crate::handlers::list_user_security_events),
        )
        .route(
            "/api/v1/users/me/security-events",
            get(crate::handlers::list_user_security_events),
        )
        .route(
            "/api/v1/me/security-events",
            get(crate::handlers::list_user_security_events),
        )
        .route(
            "/api/users/me/sessions/{id}",
            delete(crate::handlers::delete_user_session),
        )
        .route(
            "/api/v1/users/me/sessions/{id}",
            delete(crate::handlers::delete_user_session),
        )
        .route(
            "/api/v1/me/sessions/{id}",
            delete(crate::handlers::delete_user_session),
        )
        .route(
            "/api/users/me/password",
            patch(crate::handlers::update_user_password),
        )
        .route(
            "/api/v1/users/me/password",
            patch(crate::handlers::update_user_password),
        )
        .route(
            "/api/v1/me/password",
            patch(crate::handlers::update_user_password),
        )
        .route(
            "/api/v1/users/me/profile",
            get(crate::handlers::get_profile),
        )
        .route(
            "/api/v1/users/me/profile",
            patch(crate::handlers::update_profile),
        )
        .route(
            "/api/v1/users/me/trash-retention",
            patch(crate::handlers::update_trash_retention),
        )
        .route(
            "/api/v1/users/me/avatar",
            post(crate::handlers::upload_avatar).delete(crate::handlers::delete_avatar),
        )
        .route(
            "/api/v1/users/{id}/avatar",
            get(crate::handlers::get_avatar),
        )
        .route(
            "/api/v1/users/me/applications",
            get(crate::handlers::list_application_user_preferences),
        )
        .route(
            "/api/v1/users/me/applications/{key}",
            patch(crate::handlers::update_user_application_preference),
        )
        .route(
            "/api/v1/users/me/dashboard-config",
            get(crate::handlers::get_dashboard_config)
                .put(crate::handlers::update_dashboard_config),
        )
}

pub fn group_routes() -> Router<AppState> {
    use axum::routing::get;
    Router::new()
        .route("/api/v1/groups/my", get(crate::handlers::list_my_groups))
        .route("/api/v1/groups/my/{id}", get(crate::handlers::get_my_group))
}

pub fn notification_routes() -> Router<AppState> {
    use axum::routing::{delete, get, put};
    Router::new()
        .route(
            "/api/v1/notifications",
            get(crate::handlers::list_notifications),
        )
        .route(
            "/api/v1/notifications/unread-count",
            get(crate::handlers::count_unread_notifications),
        )
        .route(
            "/api/v1/notifications/{id}/read",
            put(crate::handlers::mark_notification_read),
        )
        .route(
            "/api/v1/notifications/{id}",
            delete(crate::handlers::delete_notification),
        )
        .route("/api/v1/activity", get(crate::handlers::list_activity))
}

pub fn invite_routes() -> Router<AppState> {
    use axum::routing::{get, post};
    Router::new()
        .route("/api/v1/invites", post(crate::handlers::create_invite))
        .route("/api/v1/invites/{token}", get(crate::handlers::get_invite))
        .route(
            "/api/v1/invites/{token}/accept",
            post(crate::handlers::accept_invite),
        )
}

pub fn ai_routes() -> Router<AppState> {
    use axum::routing::post;
    Router::new().route(
        "/api/v1/ai/summarize",
        post(crate::handlers::summarize_file),
    )
}

pub fn search_routes() -> Router<AppState> {
    use axum::routing::{get, post};
    Router::new()
        .route("/api/v1/search", post(crate::handlers::unified_search))
        .route(
            "/api/v1/memory/catalog",
            get(crate::handlers::search::memory_catalog),
        )
        .route("/api/v1/memory/ask", post(crate::handlers::ask_workspace))
        .route(
            "/api/v1/memory/citations/open",
            post(crate::handlers::open_citation),
        )
}

pub fn trash_routes() -> Router<AppState> {
    use axum::routing::{delete, get};
    Router::new()
        .route(
            "/api/v1/trash/summary",
            get(crate::handlers::get_trash_summary),
        )
        .route("/api/v1/trash/empty", delete(crate::handlers::empty_trash))
}

pub fn public_share_routes() -> Router<AppState> {
    use axum::routing::{get, post};
    Router::new()
        .route(
            "/api/v1/public/share/{token}/session",
            post(crate::handlers::create_session),
        )
        .route(
            "/api/v1/public/share/{token}/info",
            get(crate::handlers::get_share_info),
        )
        .route(
            "/api/v1/public/share/{token}/info/session",
            get(crate::handlers::get_share_info_with_session),
        )
        .route(
            "/api/v1/public/share/{token}/file",
            get(crate::handlers::download_shared_file),
        )
        .route(
            "/api/v1/public/share/{token}/folder/contents",
            get(crate::handlers::get_shared_folder_contents),
        )
        .route(
            "/api/v1/public/share/{token}/folder/files/{file_id}",
            get(crate::handlers::download_shared_folder_file),
        )
        .route(
            "/api/v1/public/share/{token}/folder/upload",
            post(crate::handlers::upload_shared_folder_file),
        )
}

/// Vault sync routes.
///
/// Rate limiting is applied globally in `main.rs` via `rate_limit_middleware`,
/// which classifies these endpoints as `VaultSyncRead`, `VaultSyncWrite`, or
/// `VaultSyncUpload` based on method and path.
pub fn vault_sync_routes() -> Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{delete, get, patch, post, put};
    Router::new()
        .route(
            "/api/vault-sync/v1/vaults",
            post(crate::handlers::vault_sync::create_vault),
        )
        .route(
            "/api/vault-sync/v1/vaults",
            get(crate::handlers::vault_sync::list_vaults),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}",
            get(crate::handlers::vault_sync::get_vault),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/write-policy",
            patch(crate::handlers::vault_sync::update_vault_write_policy),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/manifest",
            get(crate::handlers::vault_sync::get_manifest),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/files/{*path}",
            get(crate::handlers::vault_sync::download_file),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/files/{*path}",
            put(crate::handlers::vault_sync::upload_file),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/files/{*path}",
            delete(crate::handlers::vault_sync::delete_file),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/content/{*path}",
            get(crate::handlers::vault_sync::get_file_content),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/content/{*path}",
            put(crate::handlers::vault_sync::save_file_content),
        )
        .route(
            "/api/vault-sync/v1/vaults/{vault_id}/rename",
            post(crate::handlers::vault_sync::rename_file),
        )
        .route(
            "/api/vault-sync/v1/devices/register",
            post(crate::handlers::vault_sync::register_device),
        )
        .route(
            "/api/vault-sync/v1/devices/{device_id}",
            delete(crate::handlers::vault_sync::revoke_device),
        )
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
}

pub fn sync_routes() -> Router<AppState> {
    use axum::routing::get;
    Router::new()
        .route("/api/ws", get(crate::handlers::sync_handler))
        .route("/api/ws/collab", get(crate::handlers::collab_handler))
        .route("/api/v1/sync/cursor", get(crate::handlers::get_sync_cursor))
        .route("/api/v1/sync/delta", get(crate::handlers::get_sync_delta))
}

#[cfg(test)]
mod webhook_body_limit_tests {
    use super::*;
    use axum::{
        body::{Body, Bytes},
        http::{Request, StatusCode},
        routing::post,
    };
    use tower::ServiceExt;

    #[test]
    fn production_chat_and_buzz_routes_use_the_tested_body_limits() {
        let routes = include_str!("routes.rs");
        let chat_routes = routes
            .split("pub fn chat_integration_routes")
            .nth(1)
            .unwrap()
            .split("pub fn chat_event_body_limit")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<String>();
        let buzz_routes = routes
            .split("pub fn buzz_observation_routes")
            .nth(1)
            .unwrap()
            .split("pub fn buzz_event_body_limit")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<String>();

        assert!(chat_routes.contains("receive_chat_event).layer(chat_event_body_limit())"));
        assert!(buzz_routes.contains("receive_buzz_event).layer(buzz_event_body_limit())"));
    }

    #[tokio::test]
    async fn oversized_chat_event_body_is_rejected_before_handler_authentication() {
        let app = Router::new().route(
            "/api/v1/integrations/chat/events",
            post(|_: Bytes| async { StatusCode::UNAUTHORIZED }).layer(chat_event_body_limit()),
        );
        let request = Request::post("/api/v1/integrations/chat/events")
            .body(Body::from(vec![0; MAX_CHAT_EVENT_REQUEST_BYTES + 1]))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn oversized_buzz_body_is_rejected_before_missing_signature_response() {
        let app = Router::new().route(
            "/api/v1/integrations/buzz/events",
            post(|_: Bytes| async { StatusCode::UNAUTHORIZED }).layer(buzz_event_body_limit()),
        );
        let request = Request::post("/api/v1/integrations/buzz/events")
            .body(Body::from(vec![0; MAX_BUZZ_EVENT_REQUEST_BYTES + 1]))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }
}
