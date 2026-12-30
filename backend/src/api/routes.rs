use super::{admin, ai, cluster, csp, project, search, trace};
use crate::state::AppState;
use axum::Router;
use axum::http::{HeaderName, HeaderValue, header};
use axum::routing::{delete, get, post, put};
use std::path::PathBuf;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

pub fn router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/auth/login", post(admin::login))
        .route("/auth/logout", post(admin::logout))
        .route("/auth/me", get(admin::me))
        .route("/auth/password", post(admin::change_password))
        .route("/users", get(admin::users).post(admin::create_user))
        .route("/users/{id}", delete(admin::delete_user))
        .route("/audit", get(admin::audit_log))
        .route("/servers", get(admin::servers).post(admin::create_server))
        .route("/servers/{id}", put(admin::update_server).delete(admin::delete_server))
        .route("/servers/{id}/files", post(admin::server_files))
        .route("/servers/{id}/test", post(admin::test_server))
        .route("/servers/{id}/health", post(admin::server_health))
        .route("/servers/{id}/health/ask", post(ai::ask_health))
        .route("/servers/try", post(admin::try_server))
        .route("/mock/load", post(admin::load_mock))
        .route("/cloud/connect", post(cluster::connect))
        .route("/cloud/try", post(cluster::try_cluster))
        .route("/cloud/connections", get(cluster::connections))
        .route("/cloud/connections/{id}", delete(cluster::delete_connection))
        .route("/cloud/connections/{id}/discover", post(cluster::discover))
        .route("/cluster/test-connection", post(cluster::test_connection))
        .route("/clusters", get(cluster::clusters))
        .route("/clusters/{id}/health", post(cluster::cluster_health))
        .route("/clusters/{id}/health/ask", post(ai::ask_cluster_health))
        .route("/cluster/nodes", get(cluster::nodes))
        .route("/cluster/node-pools", get(cluster::node_pools))
        .route("/cluster/namespaces", get(cluster::namespaces))
        .route("/cluster/pods", get(cluster::pods))
        .route("/cluster/watch", get(cluster::watch))
        .route("/pods/{pod_id}/containers", get(cluster::containers))
        .route("/pods/{pod_id}/logs", get(cluster::logs))
        .route("/pods/configuration", post(cluster::save_configuration))
        .route("/pods/configuration/{id}", put(cluster::update_configuration))
        .route("/pods/arrangement", put(cluster::save_arrangement))
        .route("/search/rules", get(search::rules).post(search::create_rule))
        .route("/search/rules/{id}", put(search::update_rule).delete(search::delete_rule))
        .route("/detection/rules", get(search::detection_rules).post(search::create_detection_rule))
        .route("/detection/rules/{id}", delete(search::delete_detection_rule))
        .route("/search/profiles", get(search::profiles).post(search::create_profile))
        .route("/search/profiles/{id}", delete(search::delete_profile))
        .route("/flows", get(trace::flows).post(trace::create_flow))
        .route("/flows/{id}", put(trace::update_flow).delete(trace::delete_flow))
        .route("/projects", get(project::projects).post(project::create_project))
        .route("/projects/{id}", put(project::update_project).delete(project::delete_project))
        .route("/aws/profiles", get(trace::aws_profiles))
        .route("/search/execute", post(search::execute))
        .route("/search/{id}/events", get(search::events))
        .route("/ai/models", get(ai::engines))
        .route("/search/{id}/ask", post(ai::ask))
        .route("/search/{id}/cancel", post(search::cancel))
        .route("/search/history", get(search::history).delete(search::clear_history))
        .route("/search/history/{id}", delete(search::delete_history))
        .route("/settings", get(search::settings).put(search::save_settings))
        .route("/search/results/{id}", get(search::results))
        .route("/search/export/{id}", get(search::export))
        .fallback(|| async { crate::error::AppError::NotFound })
        .with_state(state);

    let mut app = Router::new().nest("/api", api);
    let policies = static_dir.as_deref().map(csp::Policies::read).unwrap_or_default();
    if let Some(dir) = static_dir {
        app = app.fallback_service(ServeDir::new(&dir).not_found_service(ServeFile::new(dir.join("404.html"))));
    }
    let set = |name: HeaderName, value: &'static str| SetResponseHeaderLayer::if_not_present(name, HeaderValue::from_static(value));
    app.layer(set(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(set(header::X_FRAME_OPTIONS, "DENY"))
        .layer(set(header::REFERRER_POLICY, "no-referrer"))
        .layer(set(header::CACHE_CONTROL, "no-store"))
        .layer(axum::middleware::from_fn_with_state(policies, csp::apply))
}
