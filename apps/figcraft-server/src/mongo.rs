//! MongoDB persistence backend for `figcraft-server` accounts, settings, documents, and
//! project-scoped AI chat sessions (schema parity with zenuxs-desigen).

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::Engine as _;
use figcraft_collab_net::token;
use mongodb::IndexModel;
use mongodb::bson::{Bson, DateTime as BsonDateTime, Document as BsonDoc, doc};
use mongodb::options::{IndexOptions, UpdateOptions};
use mongodb::sync::{Client, Collection, Database};
use password_hash::SaltString;
use rand_core::OsRng;
use serde_json::{Value, json};

use crate::accounts::{MAX_ACCOUNTS, MAX_DOCUMENTS, SESSION_LIFETIME};

const DEFAULT_DB_NAME: &str = "sycnui";
const LOCKOUT: Duration = Duration::from_secs(60);
const MAX_TRIES: usize = 5;

/// Cloud database store backed by MongoDB (`users`, `sessions`, `usersettings`, `designdocuments`,
/// and `projectchats`).
pub struct MongoStore {
    db: Database,
    locked: HashMap<IpAddr, Instant>,
    failures: HashMap<IpAddr, usize>,
}

impl MongoStore {
    /// Connect to MongoDB at `uri` and ensure indexes on all five cloud collections.
    pub fn connect(uri: &str) -> Result<Self, String> {
        let client = Client::with_uri_str(uri).map_err(|e| format!("mongodb connect: {e}"))?;
        let db_name = db_name_from_uri(uri).unwrap_or(DEFAULT_DB_NAME);
        let db = client.database(db_name);
        db.run_command(doc! { "ping": 1 }).run().map_err(|e| format!("mongodb ping failed: {e}"))?;
        let store = Self { db, locked: HashMap::new(), failures: HashMap::new() };
        store.ensure_indexes()?;
        Ok(store)
    }

    fn users(&self) -> Collection<BsonDoc> {
        self.db.collection("users")
    }

    fn sessions(&self) -> Collection<BsonDoc> {
        self.db.collection("sessions")
    }

    fn settings(&self) -> Collection<BsonDoc> {
        self.db.collection("usersettings")
    }

    fn documents(&self) -> Collection<BsonDoc> {
        self.db.collection("designdocuments")
    }

    fn project_chats(&self) -> Collection<BsonDoc> {
        self.db.collection("projectchats")
    }

    fn ensure_indexes(&self) -> Result<(), String> {
        let uniq = IndexOptions::builder().unique(true).build();
        self.users()
            .create_index(IndexModel::builder().keys(doc! { "sub": 1 }).options(uniq.clone()).build())
            .run()
            .map_err(|e| format!("users.sub index: {e}"))?;
        self.users()
            .create_index(IndexModel::builder().keys(doc! { "email": 1 }).options(uniq.clone()).build())
            .run()
            .map_err(|e| format!("users.email index: {e}"))?;
        self.users()
            .create_index(IndexModel::builder().keys(doc! { "clerkId": 1 }).build())
            .run()
            .map_err(|e| format!("users.clerkId index: {e}"))?;
        self.sessions()
            .create_index(IndexModel::builder().keys(doc! { "tokenHash": 1 }).options(uniq.clone()).build())
            .run()
            .map_err(|e| format!("sessions.tokenHash index: {e}"))?;
        self.settings()
            .create_index(IndexModel::builder().keys(doc! { "ownerSub": 1 }).options(uniq.clone()).build())
            .run()
            .map_err(|e| format!("usersettings.ownerSub index: {e}"))?;
        self.documents()
            .create_index(IndexModel::builder().keys(doc! { "documentId": 1 }).options(uniq.clone()).build())
            .run()
            .map_err(|e| format!("designdocuments.documentId index: {e}"))?;
        self.documents()
            .create_index(IndexModel::builder().keys(doc! { "ownerSub": 1, "updatedAt": -1 }).build())
            .run()
            .map_err(|e| format!("designdocuments.ownerSub index: {e}"))?;
        self.project_chats()
            .create_index(IndexModel::builder().keys(doc! { "ownerSub": 1, "documentId": 1 }).options(uniq).build())
            .run()
            .map_err(|e| format!("projectchats index: {e}"))?;
        Ok(())
    }

    /// Purge every document in every cloud collection (clean-slate database reset).
    pub fn purge_all(&self) -> Result<(), String> {
        self.users().delete_many(doc! {}).run().map_err(|e| e.to_string())?;
        self.sessions().delete_many(doc! {}).run().map_err(|e| e.to_string())?;
        self.settings().delete_many(doc! {}).run().map_err(|e| e.to_string())?;
        self.documents().delete_many(doc! {}).run().map_err(|e| e.to_string())?;
        self.project_chats().delete_many(doc! {}).run().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn account_count(&self) -> usize {
        self.users().count_documents(doc! {}).run().unwrap_or(0) as usize
    }

    pub fn register(&mut self, email: &str, password: &str, name: &str) -> Result<String, String> {
        let email = email.trim().to_lowercase();
        let name = name.trim();
        if !email.contains('@') || email.len() > 254 || email.split('@').nth(1).is_none_or(|d| d.is_empty() || !d.contains('.')) {
            return Err("that is not an email address".into());
        }
        if password.len() < 8 {
            return Err("the password needs at least 8 characters".into());
        }
        if password.len() > 1024 {
            return Err("the password is too long".into());
        }
        if self.account_count() >= MAX_ACCOUNTS {
            return Err("this server keeps no more accounts".into());
        }
        if self.users().find_one(doc! { "email": &email }).run().map_err(|e| e.to_string())?.is_some() {
            return Err("an account with this email already exists".into());
        }
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default().hash_password(password.as_bytes(), &salt).map_err(|e| e.to_string())?.to_string();
        let sub = token::file_id()?;
        let now = BsonDateTime::now();
        self.users()
            .insert_one(doc! {
                "sub": &sub,
                "email": &email,
                "name": name,
                "passwordHash": hash,
                "lastLoginAt": now,
                "createdAt": now,
                "updatedAt": now,
            })
            .run()
            .map_err(|e| format!("failed creating user: {e}"))?;
        Ok(sub)
    }

    pub fn login(&mut self, email: &str, password: &str, from: IpAddr) -> Result<(String, String), String> {
        if self.locked.get(&from).is_some_and(|until| *until > Instant::now()) {
            return Err("too many tries; wait a minute".into());
        }
        let email_norm = email.trim().to_lowercase();
        let Some(user) = self.users().find_one(doc! { "email": &email_norm }).run().map_err(|e| e.to_string())? else {
            self.note_failure(from);
            return Err("no account with this email, or the password is wrong".into());
        };
        let hash = user.get_str("passwordHash").unwrap_or_default();
        let sub = user.get_str("sub").unwrap_or_default().to_string();
        let ok = PasswordHash::new(hash).and_then(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed)).is_ok();
        if !ok || sub.is_empty() {
            self.note_failure(from);
            return Err("no account with this email, or the password is wrong".into());
        }
        self.locked.remove(&from);
        self.failures.remove(&from);

        let raw_token = token::secret()?;
        let token_hash = crate::store::hash(&raw_token);
        let now_dt = BsonDateTime::now();
        let expires_ms = now_dt.timestamp_millis().saturating_add(SESSION_LIFETIME.as_millis() as i64);
        let expires_dt = BsonDateTime::from_millis(expires_ms);
        self.sessions()
            .insert_one(doc! {
                "tokenHash": token_hash,
                "sub": &sub,
                "lastUsedAt": now_dt,
                "expiresAt": expires_dt,
                "createdAt": now_dt,
                "ip": from.to_string(),
            })
            .run()
            .map_err(|e| format!("failed creating session: {e}"))?;
        let _ = self.users().update_one(doc! { "sub": &sub }, doc! { "$set": { "lastLoginAt": now_dt, "updatedAt": now_dt } }).run();
        Ok((raw_token, sub))
    }

    fn note_failure(&mut self, from: IpAddr) {
        if self.locked.get(&from).is_some_and(|until| *until > Instant::now()) {
            return;
        }
        self.failures.entry(from).and_modify(|n| *n += 1).or_insert(1);
        if self.failures.get(&from).copied().unwrap_or(0) >= MAX_TRIES {
            self.failures.remove(&from);
            self.locked.insert(from, Instant::now() + LOCKOUT);
        }
    }

    /// Link an authenticated Clerk user (`clerk_sub`) to an existing MongoDB user (by `clerkId`,
    /// `external_id`, or `email`) or provision a new cloud account cleanly.
    pub fn find_or_provision_clerk_user(
        &self,
        clerk_sub: &str,
        email: &str,
        name: &str,
        hint_external_id: &str,
    ) -> Result<(String, String, String), String> {
        let email_norm = email.trim().to_lowercase();
        let name_clean = name.trim();
        let now_dt = BsonDateTime::now();

        let existing =
            self.users()
                .find_one(doc! { "clerkId": clerk_sub })
                .run()
                .map_err(|e| e.to_string())?
                .or_else(|| {
                    if !hint_external_id.is_empty() { self.users().find_one(doc! { "sub": hint_external_id }).run().ok().flatten() } else { None }
                })
                .or_else(|| if !email_norm.is_empty() { self.users().find_one(doc! { "email": &email_norm }).run().ok().flatten() } else { None });

        if let Some(doc) = existing {
            let sub = doc.get_str("sub").unwrap_or_default().to_string();
            let cur_email = doc.get_str("email").unwrap_or_default().to_string();
            let cur_name = doc.get_str("name").unwrap_or_default().to_string();
            let final_email = if cur_email.is_empty() { email_norm } else { cur_email };
            let final_name = if !name_clean.is_empty() { name_clean.to_string() } else { cur_name };
            let _ = self
                .users()
                .update_one(
                    doc! { "sub": &sub },
                    doc! {
                        "$set": {
                            "clerkId": clerk_sub,
                            "email": &final_email,
                            "name": &final_name,
                            "lastLoginAt": now_dt,
                            "updatedAt": now_dt,
                        }
                    },
                )
                .run();
            return Ok((sub, final_email, final_name));
        }

        if self.account_count() >= MAX_ACCOUNTS {
            return Err("this server keeps no more accounts".into());
        }
        let sub = token::file_id()?;
        self.users()
            .insert_one(doc! {
                "sub": &sub,
                "clerkId": clerk_sub,
                "email": &email_norm,
                "name": name_clean,
                "passwordHash": "",
                "lastLoginAt": now_dt,
                "createdAt": now_dt,
                "updatedAt": now_dt,
            })
            .run()
            .map_err(|e| format!("failed provisioning Clerk user: {e}"))?;
        Ok((sub, email_norm, name_clean.to_string()))
    }

    /// Issue a durable cloud session token for an already-verified `sub`.
    pub fn issue_session_for_sub(&self, sub: &str, from: IpAddr) -> Result<String, String> {
        let raw_token = token::secret()?;
        let token_hash = crate::store::hash(&raw_token);
        let now_dt = BsonDateTime::now();
        let expires_ms = now_dt.timestamp_millis().saturating_add(SESSION_LIFETIME.as_millis() as i64);
        let expires_dt = BsonDateTime::from_millis(expires_ms);
        self.sessions()
            .insert_one(doc! {
                "tokenHash": token_hash,
                "sub": sub,
                "lastUsedAt": now_dt,
                "expiresAt": expires_dt,
                "createdAt": now_dt,
                "ip": from.to_string(),
            })
            .run()
            .map_err(|e| format!("failed creating session: {e}"))?;
        Ok(raw_token)
    }

    /// List non-secret user summaries `(sub, email, name)`.
    pub fn list_user_summaries(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        let Ok(cursor) = self.users().find(doc! {}).run() else {
            return out;
        };
        for item in cursor.flatten() {
            let sub = item.get_str("sub").unwrap_or_default().to_string();
            let email = item.get_str("email").unwrap_or_default().to_string();
            let name = item.get_str("name").unwrap_or_default().to_string();
            if !sub.is_empty() && !email.is_empty() {
                out.push((sub, email, name));
            }
        }
        out
    }

    pub fn session_user(&self, token: &str) -> Option<(String, String, String)> {
        let token_hash = crate::store::hash(token);
        let sess = self.sessions().find_one(doc! { "tokenHash": &token_hash }).run().ok()??;
        if sess.get("revokedAt").is_some() {
            return None;
        }
        let exp = sess.get_datetime("expiresAt").ok()?;
        if exp.timestamp_millis() < BsonDateTime::now().timestamp_millis() {
            return None;
        }
        let sub = sess.get_str("sub").ok()?.to_string();
        let user = self.users().find_one(doc! { "sub": &sub }).run().ok()??;
        let email = user.get_str("email").unwrap_or("").to_string();
        let name = user.get_str("name").unwrap_or("").to_string();
        let _ = self.sessions().update_one(doc! { "tokenHash": &token_hash }, doc! { "$set": { "lastUsedAt": BsonDateTime::now() } }).run();
        Some((sub, email, name))
    }

    pub fn logout(&self, token: &str) {
        let token_hash = crate::store::hash(token);
        let _ = self.sessions().update_one(doc! { "tokenHash": token_hash }, doc! { "$set": { "revokedAt": BsonDateTime::now() } }).run();
    }

    pub fn list_documents(&self, sub: &str) -> Vec<Value> {
        let mut out = Vec::new();
        let Ok(cursor) = self.documents().find(doc! { "ownerSub": sub }).run() else {
            return out;
        };
        for item in cursor.flatten() {
            let id = item.get_str("documentId").unwrap_or_default().to_string();
            let title = item.get_str("title").unwrap_or("Untitled").to_string();
            let updated = item.get_datetime("updatedAt").map(|d| (d.timestamp_millis() / 1000).to_string()).unwrap_or_default();
            if !id.is_empty() {
                out.push(json!({"id": id, "name": title, "updatedAt": updated}));
            }
        }
        out.sort_by(|a, b| a["id"].as_str().unwrap_or_default().cmp(b["id"].as_str().unwrap_or_default()));
        out
    }

    pub fn put_document(&self, sub: &str, doc_id: &str, title: &str, bytes: &[u8]) -> Result<(), String> {
        if !doc_id_ok(doc_id) {
            return Err("the document's id is not one this server keeps".into());
        }
        let count = self.documents().count_documents(doc! { "ownerSub": sub }).run().unwrap_or(0) as usize;
        let exists = self.documents().find_one(doc! { "documentId": doc_id }).run().map_err(|e| e.to_string())?;
        if let Some(existing) = &exists {
            if existing.get_str("ownerSub").unwrap_or_default() != sub {
                return Err("document id already in use".into());
            }
        } else if count >= MAX_DOCUMENTS {
            return Err("this account keeps no more documents".into());
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let now = BsonDateTime::now();
        let opts = UpdateOptions::builder().upsert(true).build();
        self.documents()
            .update_one(
                doc! { "documentId": doc_id, "ownerSub": sub },
                doc! {
                    "$set": {
                        "documentId": doc_id,
                        "ownerSub": sub,
                        "title": title,
                        "payloadBase64": b64,
                        "updatedAt": now,
                    },
                    "$inc": { "version": 1i64 },
                    "$setOnInsert": { "createdAt": now },
                },
            )
            .with_options(opts)
            .run()
            .map_err(|e| format!("failed saving document: {e}"))?;
        Ok(())
    }

    pub fn get_document(&self, sub: &str, doc_id: &str) -> Result<Vec<u8>, String> {
        if !doc_id_ok(doc_id) {
            return Err("the document's id is not one this server keeps".into());
        }
        let Some(found) = self.documents().find_one(doc! { "documentId": doc_id, "ownerSub": sub }).run().map_err(|e| e.to_string())? else {
            return Err("there is no document with this id".into());
        };
        let b64 = found.get_str("payloadBase64").map_err(|_| "corrupt cloud document payload".to_string())?;
        base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| format!("corrupt base64 document: {e}"))
    }

    pub fn delete_document(&self, sub: &str, doc_id: &str) -> Result<(), String> {
        if !doc_id_ok(doc_id) {
            return Err("the document's id is not one this server keeps".into());
        }
        let res = self.documents().delete_one(doc! { "documentId": doc_id, "ownerSub": sub }).run().map_err(|e| e.to_string())?;
        let _ = self.project_chats().delete_one(doc! { "documentId": doc_id, "ownerSub": sub }).run();
        if res.deleted_count > 0 { Ok(()) } else { Err("there is no document with this id".into()) }
    }

    pub fn get_settings(&self, sub: &str) -> Result<Value, String> {
        let Some(found) = self.settings().find_one(doc! { "ownerSub": sub }).run().map_err(|e| e.to_string())? else {
            return Ok(json!({ "success": true, "settings": Value::Null }));
        };
        let v: Value = mongodb::bson::from_bson(Bson::Document(found)).map_err(|e| e.to_string())?;
        Ok(json!({
            "success": true,
            "settings": {
                "ownerSub": sub,
                "aiModelSettings": v.get("aiModelSettings").cloned().unwrap_or_else(|| json!({})),
                "mcpServers": v.get("mcpServers").cloned().unwrap_or_else(|| json!({})),
                "skills": v.get("skills").cloned().unwrap_or_else(|| json!({})),
                "credentials": v.get("credentials").cloned().unwrap_or_else(|| json!({})),
                "prefs": v.get("prefs").cloned().unwrap_or_else(|| json!({})),
            }
        }))
    }

    pub fn put_settings(&self, sub: &str, body: &Value) -> Result<Value, String> {
        let mut set_doc = doc! { "ownerSub": sub, "updatedAt": BsonDateTime::now() };
        for field in ["aiModelSettings", "mcpServers", "skills", "credentials", "prefs"] {
            if let Some(val) = body.get(field)
                && let Ok(bson_val) = mongodb::bson::to_bson(val)
            {
                set_doc.insert(field, bson_val);
            }
        }
        let opts = UpdateOptions::builder().upsert(true).build();
        self.settings()
            .update_one(doc! { "ownerSub": sub }, doc! { "$set": set_doc })
            .with_options(opts)
            .run()
            .map_err(|e| format!("failed saving settings: {e}"))?;
        self.get_settings(sub)
    }

    pub fn list_chats(&self, sub: &str) -> Vec<Value> {
        let mut out = Vec::new();
        let Ok(cursor) = self.project_chats().find(doc! { "ownerSub": sub }).run() else {
            return out;
        };
        for item in cursor.flatten() {
            let doc_id = item.get_str("documentId").unwrap_or_default().to_string();
            let title = item.get_str("title").unwrap_or("").to_string();
            let count = item.get_array("messages").map(|a| a.len()).unwrap_or(0);
            if !doc_id.is_empty() {
                out.push(json!({"documentId": doc_id, "title": title, "count": count}));
            }
        }
        out
    }

    pub fn get_chat(&self, sub: &str, doc_id: &str) -> Result<Value, String> {
        if !doc_id_ok(doc_id) {
            return Err("invalid document id".into());
        }
        let Some(found) = self.project_chats().find_one(doc! { "ownerSub": sub, "documentId": doc_id }).run().map_err(|e| e.to_string())? else {
            return Ok(json!({ "success": true, "chat": Value::Null }));
        };
        let v: Value = mongodb::bson::from_bson(Bson::Document(found)).map_err(|e| e.to_string())?;
        Ok(json!({
            "success": true,
            "chat": {
                "documentId": doc_id,
                "title": v.get("title").cloned().unwrap_or_else(|| json!("")),
                "messages": v.get("messages").cloned().unwrap_or_else(|| json!([])),
                "draft": v.get("draft").cloned().unwrap_or_else(|| json!("")),
            }
        }))
    }

    pub fn put_chat(&self, sub: &str, doc_id: &str, body: &Value) -> Result<(), String> {
        if !doc_id_ok(doc_id) {
            return Err("invalid document id".into());
        }
        let title = body.get("title").and_then(Value::as_str).unwrap_or("");
        let draft = body.get("draft").and_then(Value::as_str).unwrap_or("");
        let msgs = body.get("messages").cloned().unwrap_or_else(|| json!([]));
        let msgs_bson = mongodb::bson::to_bson(&msgs).map_err(|e| e.to_string())?;
        let now = BsonDateTime::now();
        let opts = UpdateOptions::builder().upsert(true).build();
        self.project_chats()
            .update_one(
                doc! { "ownerSub": sub, "documentId": doc_id },
                doc! {
                    "$set": {
                        "ownerSub": sub,
                        "documentId": doc_id,
                        "title": title,
                        "messages": msgs_bson,
                        "draft": draft,
                        "updatedAt": now,
                    },
                    "$setOnInsert": { "createdAt": now },
                },
            )
            .with_options(opts)
            .run()
            .map_err(|e| format!("failed saving project chat: {e}"))?;
        Ok(())
    }
}

fn doc_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && !id.starts_with('.')
}

fn db_name_from_uri(uri: &str) -> Option<&str> {
    let rest = uri.strip_prefix("mongodb://").or_else(|| uri.strip_prefix("mongodb+srv://"))?;
    let after_slash = rest.split_once('/')?.1;
    let db = after_slash.split('?').next()?.trim();
    if db.is_empty() { None } else { Some(db) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    #[test]
    fn mongo_cloud_store_roundtrip_and_purge_against_local_db() {
        let Ok(mut store) = MongoStore::connect("mongodb://127.0.0.1:27017/sycnui_test") else {
            return;
        };
        store.purge_all().expect("purge");
        let sub = store.register("test@sycnui.dev", "secret1234", "Azaz").expect("register");
        let ip: IpAddr = "127.0.0.1".parse().expect("ip");
        let (tok, sub2) = store.login("test@sycnui.dev", "secret1234", ip).expect("login");
        assert_eq!(sub, sub2);
        let (_, email, name) = store.session_user(&tok).expect("session");
        assert_eq!(email, "test@sycnui.dev");
        assert_eq!(name, "Azaz");

        store
            .put_settings(&sub, &json!({"aiModelSettings": {"model": "ag/gemini-4-hydrogen-medium"}, "credentials": {"openai": "sk-test"}}))
            .expect("put_settings");
        let got_settings = store.get_settings(&sub).expect("get_settings");
        assert_eq!(got_settings["settings"]["aiModelSettings"]["model"], "ag/gemini-4-hydrogen-medium");

        store.put_document(&sub, "proj-1", "Home Page", b"figcraft-doc-bytes").expect("put_document");
        assert_eq!(store.list_documents(&sub).len(), 1);
        assert_eq!(store.get_document(&sub, "proj-1").expect("get_document"), b"figcraft-doc-bytes");

        store
            .put_chat(&sub, "proj-1", &json!({"title": "Home Page", "messages": [{"role": "user", "content": "hyy"}], "draft": "next"}))
            .expect("put_chat");
        let chat = store.get_chat(&sub, "proj-1").expect("get_chat");
        assert_eq!(chat["chat"]["messages"][0]["content"], "hyy");

        store.purge_all().expect("cleanup purge");
        assert_eq!(store.account_count(), 0);
    }
}
