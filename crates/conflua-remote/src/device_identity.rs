use crate::crypto::{
    build_device_auth_message, build_pairing_proof_message, format_rfc3339_utc,
    generate_device_secret, generate_ecdsa_p256_keypair, generate_server_device_id,
    parse_rfc3339_utc, public_key_fingerprint, public_key_matches_private_key, sign_payload,
};
use crate::types::{
    is_valid_server_device_id, validate_server_device_id, AccessMode, RemoteAccessError,
    DEVICE_IDENTITY_VERSION, KEY_ALGORITHM,
};
use chrono::{DateTime, SubsecRound, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdentity {
    pub version: u32,
    pub device_id: String,
    pub device_secret: String,
    pub key_algorithm: String,
    pub public_key: String,
    pub private_key: String,
    pub created_at: String,
    pub updated_at: String,
}

impl DeviceIdentity {
    pub fn fingerprint(&self) -> Result<String, RemoteAccessError> {
        public_key_fingerprint(&self.public_key)
    }

    pub fn sign_pairing_proof(
        &self,
        server_device_id: &str,
        access_mode: AccessMode,
        issued_at: Option<&str>,
    ) -> Result<(String, String), RemoteAccessError> {
        let effective_issued_at = match issued_at {
            Some(ts) => ts.to_string(),
            None => format_rfc3339_utc(Utc::now()),
        };
        let message = build_pairing_proof_message(
            server_device_id,
            access_mode,
            &self.device_id,
            &effective_issued_at,
        );
        let sig = sign_payload(&self.private_key, message.as_bytes())?;
        Ok((sig, effective_issued_at))
    }

    pub fn sign_auth_challenge(
        &self,
        challenge_id: &str,
        nonce: &str,
        server_device_id: &str,
        access_mode: AccessMode,
    ) -> Result<String, RemoteAccessError> {
        let message = build_device_auth_message(
            challenge_id,
            nonce,
            server_device_id,
            access_mode,
            &self.device_id,
        );
        sign_payload(&self.private_key, message.as_bytes())
    }
}

/// Atomic, POSIX-0600 store for `~/.conflua/device.json` 100% compatible with Python format.
pub struct DeviceIdentityStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl DeviceIdentityStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        let p = path.as_ref();
        let resolved = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        Self {
            path: resolved,
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Option<DeviceIdentity> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read_file_unlocked()
    }

    pub fn get_or_create(
        &self,
        hostname: Option<&str>,
    ) -> Result<DeviceIdentity, RemoteAccessError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = self.read_file_unlocked() {
            return Ok(existing);
        }
        let now = Utc::now().trunc_subsecs(0);
        let now_str = format_rfc3339_utc(now);
        let (public_key, private_key) = generate_ecdsa_p256_keypair()?;
        let identity = DeviceIdentity {
            version: DEVICE_IDENTITY_VERSION,
            device_id: generate_server_device_id(hostname),
            device_secret: generate_device_secret(),
            key_algorithm: KEY_ALGORITHM.to_string(),
            public_key,
            private_key,
            created_at: now_str.clone(),
            updated_at: now_str,
        };
        self.write_file_unlocked(&identity)?;
        Ok(identity)
    }

    pub fn ensure_identity(
        &self,
        device_id: &str,
        device_secret: &str,
    ) -> Result<DeviceIdentity, RemoteAccessError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let existing = self.read_file_unlocked();

        let requested_id = device_id.trim();
        let next_id = if !requested_id.is_empty() {
            validate_server_device_id(requested_id)?
        } else if let Some(ref ex) = existing {
            ex.device_id.clone()
        } else {
            generate_server_device_id(None)
        };

        let requested_secret = device_secret.trim();
        let next_secret = if !requested_secret.is_empty() {
            requested_secret.to_string()
        } else if let Some(ref ex) = existing {
            if ex.device_id == next_id && !ex.device_secret.is_empty() {
                ex.device_secret.clone()
            } else {
                generate_device_secret()
            }
        } else {
            generate_device_secret()
        };

        if let Some(ex) = existing.as_ref() {
            if ex.device_id == next_id && ex.device_secret == next_secret {
                return Ok(ex.clone());
            }
        }

        let now_str = format_rfc3339_utc(Utc::now().trunc_subsecs(0));
        let (public_key, private_key, created_at) = match existing {
            Some(ex) => (ex.public_key, ex.private_key, ex.created_at),
            None => {
                let (pk, sk) = generate_ecdsa_p256_keypair()?;
                (pk, sk, now_str.clone())
            }
        };

        let identity = DeviceIdentity {
            version: DEVICE_IDENTITY_VERSION,
            device_id: next_id,
            device_secret: next_secret,
            key_algorithm: KEY_ALGORITHM.to_string(),
            public_key,
            private_key,
            created_at,
            updated_at: now_str,
        };
        self.write_file_unlocked(&identity)?;
        Ok(identity)
    }

    fn read_file_unlocked(&self) -> Option<DeviceIdentity> {
        let raw = fs::read_to_string(&self.path).ok()?;
        let Value::Object(map) = serde_json::from_str::<Value>(&raw).ok()? else {
            return None;
        };
        let device_id = map.get("deviceId")?.as_str()?.trim();
        let device_secret = map.get("deviceSecret")?.as_str()?.trim();
        if !is_valid_server_device_id(device_id) || device_secret.is_empty() {
            return None;
        }
        let now: DateTime<Utc> = Utc::now().trunc_subsecs(0);
        let created_at = map
            .get("createdAt")
            .and_then(Value::as_str)
            .and_then(|s| parse_rfc3339_utc(s).ok())
            .unwrap_or(now);
        let updated_at = map
            .get("updatedAt")
            .and_then(Value::as_str)
            .and_then(|s| parse_rfc3339_utc(s).ok())
            .unwrap_or(created_at);

        let key_algorithm = map.get("keyAlgorithm").and_then(Value::as_str);
        let public_key = map.get("publicKey").and_then(Value::as_str);
        let private_key = map.get("privateKey").and_then(Value::as_str);

        if key_algorithm == Some(KEY_ALGORITHM) {
            if let (Some(pk), Some(sk)) = (public_key, private_key) {
                if public_key_matches_private_key(pk, sk) {
                    let version = map
                        .get("version")
                        .and_then(Value::as_u64)
                        .filter(|&v| v > 0)
                        .unwrap_or(DEVICE_IDENTITY_VERSION as u64)
                        as u32;
                    return Some(DeviceIdentity {
                        version,
                        device_id: device_id.to_string(),
                        device_secret: device_secret.to_string(),
                        key_algorithm: KEY_ALGORITHM.to_string(),
                        public_key: pk.to_string(),
                        private_key: sk.to_string(),
                        created_at: format_rfc3339_utc(created_at),
                        updated_at: format_rfc3339_utc(updated_at),
                    });
                }
            }
        }

        // Repair missing or mismatched ECDSA P-256 keypair while keeping deviceId/deviceSecret.
        let (new_pk, new_sk) = generate_ecdsa_p256_keypair().ok()?;
        let repaired = DeviceIdentity {
            version: DEVICE_IDENTITY_VERSION,
            device_id: device_id.to_string(),
            device_secret: device_secret.to_string(),
            key_algorithm: KEY_ALGORITHM.to_string(),
            public_key: new_pk,
            private_key: new_sk,
            created_at: format_rfc3339_utc(created_at),
            updated_at: format_rfc3339_utc(now),
        };
        let _ = self.write_file_unlocked(&repaired);
        Some(repaired)
    }

    fn write_file_unlocked(&self, identity: &DeviceIdentity) -> Result<(), RemoteAccessError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| RemoteAccessError::Storage(e.to_string()))?;
        }
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        let mut nonce = [0u8; 8];
        let _ = getrandom::getrandom(&mut nonce);
        let temp_path = parent.join(format!(".device-{}.tmp", hex::encode(nonce)));

        let mut payload = serde_json::to_vec_pretty(identity)
            .map_err(|e| RemoteAccessError::Storage(e.to_string()))?;
        payload.push(b'\n');

        let res = (|| -> std::io::Result<()> {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut file = opts.open(&temp_path)?;
            file.write_all(&payload)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp_path, &self.path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o600));
            }
            Ok(())
        })();

        if res.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        res.map_err(|e| RemoteAccessError::Storage(e.to_string()))
    }
}
