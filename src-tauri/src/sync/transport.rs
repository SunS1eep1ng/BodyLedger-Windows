//! The relay is an untrusted, append-only mailbox. Only authenticated envelopes
//! cross the network. Keys live in the OS vault, never in SQLite or a URL.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use reqwest::{blocking::Client, redirect::Policy, StatusCode};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use std::{io::Read, net::IpAddr, time::Duration};

const MAX: usize = 48 * 1024 * 1024;
const BAD: &str = "同步数据未通过身份验证，未采用该批次，请检查配对和中转服务";
const OFFLINE: &str = "无法连接同步服务，本机记录已保留，联网后重试";
pub(super) const EXPIRED: &str = "配对码不存在、已用过或已过期，请重新创建配对";
pub(super) fn random_key() -> Res<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "无法生成同步密钥")?;
    Ok(B64.encode(bytes))
}
pub(super) fn mailbox(secret: &str) -> String {
    storage::hash(format!("BodyLedger-v1/{secret}").as_bytes())
}
fn cipher(secret: &str) -> Res<aead::LessSafeKey> {
    let raw = B64.decode(secret).map_err(|_| BAD)?;
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &raw).map_err(|_| BAD)?,
    ))
}
pub(super) fn seal(secret: &str, path: &str, mut body: Vec<u8>) -> Res<Vec<u8>> {
    let mut nonce = [0; 12];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| "无法生成随机数")?;
    cipher(secret)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(path.as_bytes()),
            &mut body,
        )
        .map_err(|_| BAD)?;
    let mut out = Vec::with_capacity(nonce.len() + body.len());
    out.extend_from_slice(&nonce);
    out.append(&mut body);
    if out.len() > MAX {
        return Err("单次同步超过 48 MiB，请分批处理".into());
    }
    Ok(out)
}
pub(super) fn open<T: serde::de::DeserializeOwned>(
    secret: &str,
    path: &str,
    mut blob: Vec<u8>,
) -> Res<T> {
    if blob.len() < 28 {
        return Err(BAD.into());
    }
    let (nonce, body) = blob.split_at_mut(12);
    let clear = cipher(secret)?
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| BAD)?,
            aead::Aad::from(path.as_bytes()),
            body,
        )
        .map_err(|_| BAD)?;
    Ok(serde_json::from_slice(clear).map_err(|_| BAD)?)
}

pub(super) struct Relay {
    pub server: String,
    client: Client,
}
impl Relay {
    pub fn new(server: &str) -> Res<Self> {
        let url = tauri::Url::parse(server.trim()).map_err(|_| "请输入完整中转地址")?;
        let local = match url.host_str().unwrap_or("").parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
            _ => matches!(url.host_str(), Some("localhost" | "[::1]")),
        };
        if !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
            || !(url.scheme() == "https" || (url.scheme() == "http" && local))
        {
            return Err("请使用独立 HTTPS 中转地址，局域网测试可用 HTTP 和私网 IP".into());
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| OFFLINE)?;
        Ok(Self {
            server: url.origin().ascii_serialization(),
            client,
        })
    }
    fn read(&self, path: &str, claim: bool) -> Res<Option<Vec<u8>>> {
        let u = format!("{}/v1/{path}", self.server);
        let mut response = if claim {
            self.client.post(u)
        } else {
            self.client.get(u)
        }
        .send()
        .map_err(|_| OFFLINE)?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if response.status() != StatusCode::OK {
            return Err(OFFLINE.into());
        }
        let mut blob = Vec::new();
        response
            .by_ref()
            .take(MAX as u64 + 1)
            .read_to_end(&mut blob)
            .map_err(|_| OFFLINE)?;
        if blob.len() > MAX {
            return Err(BAD.into());
        }
        Ok(Some(blob))
    }
    pub fn get(&self, state: &State, key: &str, seq: i64) -> Res<Option<Delta>> {
        let path = format!("{}/{}/{seq}", state.room, 1 - state.slot);
        self.read(&path, false)?
            .map(|data| open(key, &path, data))
            .transpose()
    }
    pub fn claim(&self, code: &str) -> Res<Invite> {
        cipher(code).map_err(|_| "请核对完整的配对码")?;
        let path = format!("invite/{}", mailbox(code));
        open(code, &path, self.read(&path, true)?.ok_or(EXPIRED)?)
    }
    pub fn revoke(&self, locator: &str) -> Res<()> {
        // Atomic consumption also invalidates an unused invitation. Discard
        // the encrypted envelope without obtaining the underlying secret.
        self.read(&format!("invite/{locator}"), true)?;
        Ok(())
    }
    fn put(&self, path: &str, secret: &str, body: Vec<u8>) -> Res<StatusCode> {
        let result = self
            .client
            .put(format!("{}/v1/{path}", self.server))
            .header("Content-Type", "application/octet-stream")
            .body(seal(secret, path, body)?)
            .send()
            .map_err(|_| OFFLINE)?;
        Ok(result.status())
    }
    pub fn invite(&self, code: &str, invite: &Invite) -> Res<()> {
        if self.put(
            &format!("invite/{}", mailbox(code)),
            code,
            serde_json::to_vec(invite)?,
        )? != StatusCode::CREATED
        {
            return Err(OFFLINE.into());
        }
        Ok(())
    }
    pub fn post(&self, state: &State, key: &str, delta: &Delta) -> Res<()> {
        let path = format!("{}/{}/{}", state.room, state.slot, delta.seq);
        match self.put(&path, key, serde_json::to_vec(delta)?)? {
            StatusCode::CREATED => Ok(()),
            StatusCode::CONFLICT => {
                // Lost 201, or a second device trying to claim this slot.
                let prev: Delta = open(key, &path, self.read(&path, false)?.ok_or(BAD)?)?;
                if &prev != delta {
                    return Err("设备位置已被占用，未覆盖原数据，请核对配对".into());
                }
                Ok(())
            }
            _ => Err(OFFLINE.into()),
        }
    }
}
