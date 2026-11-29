//! Report and job links on the household's sync server (Phase 12, D-180):
//! the signed requests a household device makes. The encryption is in
//! [`housewright_crypto::link`]; what the records mean is in
//! `housewright_core::landlord`.

use housewright_core::store::Store;
use housewright_crypto::wire::{CreateLink, Inbox, PostReply, UpdateLink};

use crate::client::{SyncClient, from_json};
use crate::state::State;
use crate::{Result, SyncError};

fn body<T: serde::Serialize>(v: &T) -> Vec<u8> {
    serde_json::to_vec(v).expect("protocol types serialise")
}

impl SyncClient {
    /// The server links live on (this household's sync server), or an
    /// error saying sync must be set up first.
    pub fn link_server(store: &Store) -> Result<String> {
        Ok(State::load(store)?.config.server)
    }

    fn link_call(
        &mut self,
        store: &Store,
        method: &str,
        path: String,
        b: Vec<u8>,
    ) -> Result<crate::HttpResponse> {
        let st = State::load(store)?;
        let path = path.replace("{space}", &st.config.space.to_string());
        let server = st.config.server.clone();
        self.call(store, &server, Some(&st.secret), method, &path, b)
    }

    pub fn link_create(&mut self, store: &Store, req: &CreateLink) -> Result<()> {
        check_id(&req.id)?;
        self.link_call(store, "POST", "/v1/s/{space}/links".into(), body(req))?;
        Ok(())
    }

    pub fn link_update(&mut self, store: &Store, id: &str, req: &UpdateLink) -> Result<()> {
        check_id(id)?;
        self.link_call(
            store,
            "PUT",
            format!("/v1/s/{{space}}/links/{id}"),
            body(req),
        )?;
        Ok(())
    }

    pub fn link_revoke(&mut self, store: &Store, id: &str) -> Result<()> {
        check_id(id)?;
        self.link_call(
            store,
            "DELETE",
            format!("/v1/s/{{space}}/links/{id}"),
            vec![],
        )?;
        Ok(())
    }

    /// What arrived through any of the household's links after `after`.
    pub fn link_inbox(&mut self, store: &Store, after: u64) -> Result<Inbox> {
        let r = self.link_call(
            store,
            "GET",
            format!("/v1/s/{{space}}/links/inbox?after={after}"),
            vec![],
        )?;
        from_json(&r)
    }

    /// Tell the server a report was imported (or refused) here, so it
    /// drops the ciphertext (D-189).
    pub fn link_ack(&mut self, store: &Store, link: &str, report: &str) -> Result<()> {
        check_id(link)?;
        check_id(report)?;
        self.link_call(
            store,
            "DELETE",
            format!("/v1/s/{{space}}/links/{link}/reports/{report}"),
            vec![],
        )?;
        Ok(())
    }

    pub fn link_reply(&mut self, store: &Store, link: &str, req: &PostReply) -> Result<()> {
        check_id(link)?;
        self.link_call(
            store,
            "POST",
            format!("/v1/s/{{space}}/links/{link}/replies"),
            body(req),
        )?;
        Ok(())
    }
}

/// A link id is 32 lowercase hex characters, the one spelling the server
/// and the household use (uppercase is refused, as everywhere else).
fn check_id(id: &str) -> Result<()> {
    if id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(SyncError::Invalid("bad link id".into()))
    }
}
