-- One schema for SQLite and Postgres: text ids, text times and JSON, integers for flags, no NULLs.
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE, password_hash TEXT NOT NULL, role TEXT NOT NULL,
  allowed_clusters TEXT NOT NULL DEFAULT '', allowed_namespaces TEXT NOT NULL DEFAULT '', allowed_servers TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE, expires_at BIGINT NOT NULL);
CREATE TABLE IF NOT EXISTS cloud_connections (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, provider TEXT NOT NULL, account_identifier TEXT NOT NULL DEFAULT '',
  region TEXT NOT NULL DEFAULT '', authentication_reference TEXT NOT NULL DEFAULT '{}', secret_encrypted TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS clusters (
  id TEXT PRIMARY KEY, connection_id TEXT NOT NULL REFERENCES cloud_connections (id) ON DELETE CASCADE,
  cluster_name TEXT NOT NULL, cluster_endpoint TEXT NOT NULL DEFAULT '', connection_status TEXT NOT NULL DEFAULT 'discovered',
  details TEXT NOT NULL DEFAULT '{}', UNIQUE (connection_id, cluster_name, details));
CREATE TABLE IF NOT EXISTS pods (
  id TEXT PRIMARY KEY, cluster_id TEXT NOT NULL REFERENCES clusters (id) ON DELETE CASCADE, actual_pod_name TEXT NOT NULL,
  namespace TEXT NOT NULL, node_name TEXT NOT NULL DEFAULT '', workload_reference TEXT NOT NULL,
  container_metadata TEXT NOT NULL DEFAULT '[]', last_seen TEXT NOT NULL,
  UNIQUE (cluster_id, namespace, actual_pod_name));
CREATE TABLE IF NOT EXISTS pod_configurations (
  id TEXT PRIMARY KEY, cluster_id TEXT NOT NULL REFERENCES clusters (id) ON DELETE CASCADE, workload_reference TEXT NOT NULL,
  display_name TEXT NOT NULL DEFAULT '', serial_number BIGINT NOT NULL DEFAULT 0, sort_order BIGINT NOT NULL DEFAULT 0,
  group_name TEXT NOT NULL DEFAULT '', enabled BIGINT NOT NULL DEFAULT 1,
  search_configuration TEXT NOT NULL DEFAULT '{}', UNIQUE (cluster_id, workload_reference));
CREATE TABLE IF NOT EXISTS search_rules (
  id TEXT PRIMARY KEY, cluster_id TEXT NOT NULL DEFAULT '', search_text TEXT NOT NULL, replacement_text TEXT NOT NULL,
  matching_mode TEXT NOT NULL DEFAULT 'literal', case_sensitive BIGINT NOT NULL DEFAULT 0, enabled BIGINT NOT NULL DEFAULT 1);
CREATE TABLE IF NOT EXISTS flows (id TEXT PRIMARY KEY, name TEXT NOT NULL, definition TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS detection_rules (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, pattern TEXT NOT NULL, classification TEXT NOT NULL, severity TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS search_profiles (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE, name TEXT NOT NULL, config TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS servers (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'ssh', host TEXT NOT NULL DEFAULT '', port BIGINT NOT NULL DEFAULT 22,
  username TEXT NOT NULL DEFAULT '', key_path TEXT NOT NULL DEFAULT '', key_encrypted TEXT NOT NULL DEFAULT '', log_paths TEXT NOT NULL,
  utc_offset TEXT NOT NULL DEFAULT '+00:00');
CREATE TABLE IF NOT EXISTS search_history (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE, cluster_id TEXT NOT NULL DEFAULT '',
  search_value TEXT NOT NULL, time_range TEXT NOT NULL, result_summary TEXT NOT NULL, results TEXT NOT NULL, search_timestamp TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS audit_log (
  id TEXT PRIMARY KEY, username TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL, at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS projects (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, cluster_id TEXT NOT NULL, namespace TEXT NOT NULL DEFAULT '', pods TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
