/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2025 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use futures_util::StreamExt;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, warn};
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS_IFACE: &str = "org.freedesktop.portal.GlobalShortcuts";

static TOKEN_SEQ: AtomicU32 = AtomicU32::new(1);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalShortcut {
    pub id: String,
    pub description: String,
    pub trigger: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PortalStatus {
    pub available: bool,
    pub version: u32,
    pub session_ready: bool,
    pub shortcuts: Vec<PortalShortcut>,
    pub error: Option<String>,
}

pub struct GlobalShortcutsPortal {
    conn: Option<Connection>,
    session_path: Arc<RwLock<Option<String>>>,
    status: Arc<RwLock<PortalStatus>>,
}

impl GlobalShortcutsPortal {
    pub async fn connect(on_shortcut: Arc<dyn Fn(String, bool) + Send + Sync>) -> Self {
        let status = Arc::new(RwLock::new(PortalStatus::default()));
        let session_path = Arc::new(RwLock::new(None));

        let Ok(conn) = Connection::session().await else {
            status.write().await.error = Some("Failed to connect to D-Bus session".into());
            return Self {
                conn: None,
                session_path,
                status,
            };
        };

        // Check portal version
        let version = conn
            .call_method(
                Some(PORTAL_BUS),
                PORTAL_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(SHORTCUTS_IFACE, "version"),
            )
            .await
            .ok()
            .and_then(|m| m.body().deserialize::<OwnedVariant>().ok())
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);

        if version == 0 {
            status.write().await.error =
                Some("org.freedesktop.portal.GlobalShortcuts is not supported by your desktop".into());
            return Self {
                conn: Some(conn),
                session_path,
                status,
            };
        }

        {
            let mut st = status.write().await;
            st.available = true;
            st.version = version;
        }

        // Subscribe to Activated/Deactivated signals
        let conn_clone = conn.clone();
        let session_clone = session_path.clone();
        tokio::spawn(async move {
            let Ok(rule) = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(SHORTCUTS_IFACE)
                .path(PORTAL_PATH)
                .build()
            else {
                return;
            };

            let Ok(stream) = MessageStream::for_match_rule(rule, &conn_clone, None).await else {
                return;
            };

            let mut stream = std::pin::pin!(stream);
            while let Some(Ok(msg)) = stream.next().await {
                let header = msg.header();
                let member = header.member().map(|m| m.as_str()).unwrap_or("");
                let pressed = match member {
                    "Activated" => true,
                    "Deactivated" => false,
                    _ => continue,
                };
                if let Ok((sess, id, _ts, _opts)) =
                    msg.body()
                        .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedVariant>)>()
                {
                    let current = session_clone.read().await;
                    if current.as_deref() == Some(sess.as_str()) {
                        on_shortcut(id, pressed);
                    }
                }
            }
        });

        let instance = Self {
            conn: Some(conn),
            session_path,
            status,
        };
        instance.create_session().await;
        instance
    }

    async fn create_session(&self) {
        let Some(conn) = &self.conn else {
            return;
        };

        let token = format!("tuffcord_{}", TOKEN_SEQ.fetch_add(1, Ordering::Relaxed));
        let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
        options.insert("handle_token", Variant::from(token.as_str()));
        options.insert("session_handle_token", Variant::from(token.as_str()));

        let Some(unique) = conn.unique_name() else {
            return;
        };
        let sender = unique.as_str().trim_start_matches(':').replace('.', "_");
        let req_path = format!("{PORTAL_PATH}/request/{sender}/{token}");

        let Ok(rule) = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Request")
            .member("Response")
            .path(req_path.as_str())
            .build()
        else {
            return;
        };

        let stream = match MessageStream::for_match_rule(rule, conn, None).await {
            Ok(s) => s,
            Err(err) => {
                warn!("Failed to subscribe portal Response signal: {err}");
                return;
            }
        };

        if let Err(err) = conn
            .call_method(
                Some(PORTAL_BUS),
                PORTAL_PATH,
                Some(SHORTCUTS_IFACE),
                "CreateSession",
                &(options,),
            )
            .await
        {
            self.status.write().await.error = Some(format!("CreateSession failed: {err}"));
            return;
        }

        let mut pinned = std::pin::pin!(stream);
        if let Some(Ok(msg)) = pinned.next().await
            && let Ok((code, results)) = msg
                .body()
                .deserialize::<(u32, HashMap<String, OwnedVariant>)>()
        {
            if code == 0
                && let Some(handle) = results.get("session_handle")
            {
                let path_str = match OwnedObjectPath::try_from(handle.clone()) {
                    Ok(p) => Some(p.as_str().to_string()),
                    Err(_) => <&str>::try_from(handle).ok().map(str::to_string),
                };
                if let Some(path) = path_str {
                    debug!("GlobalShortcuts portal session ready: {path}");
                    *self.session_path.write().await = Some(path);
                    self.status.write().await.session_ready = true;
                    return;
                }
            }
            self.status.write().await.error =
                Some(format!("GlobalShortcuts CreateSession returned code {code}"));
        }
    }

    #[allow(dead_code)]
    pub async fn status(&self) -> PortalStatus {
        self.status.read().await.clone()
    }

    #[allow(dead_code)]
    pub async fn configure_shortcuts(&self) -> Result<(), String> {
        let Some(conn) = &self.conn else {
            return Err("D-Bus unavailable".into());
        };
        let Some(sess) = self.session_path.read().await.clone() else {
            return Err("Portal session not ready".into());
        };
        let options: HashMap<&str, Variant<'_>> = HashMap::new();
        let obj = OwnedObjectPath::try_from(sess).map_err(|e| e.to_string())?;
        conn.call_method(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            Some(SHORTCUTS_IFACE),
            "ConfigureShortcuts",
            &(obj, "", options),
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
