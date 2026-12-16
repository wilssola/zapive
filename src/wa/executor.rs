// The command loop: runs every Cmd against the live session.
use super::*;

// What every command handler may need from the loop.
#[derive(Clone)]
pub(super) struct Ctx {
    pub(super) client: Arc<Client>,
    // The epoch the command was received under; see SESSION_EPOCH.
    pub(super) epoch: u64,
    pub(super) media_key: crate::vault::KeyHandle,
    pub(super) media_sem: Arc<tokio::sync::Semaphore>,
    pub(super) avatar_sem: Arc<tokio::sync::Semaphore>,
    pub(super) newsletters: Arc<tokio::sync::Mutex<chats::NewsletterHistory>>,
}

pub(super) async fn executor(
    mut session: Session,
    mut cmd_rx: mpsc::UnboundedReceiver<Cmd>,
    cmd_tx: mpsc::UnboundedSender<Cmd>,
) {
    let mut media_key = crate::vault::KeyHandle::default();
    let newsletters = Arc::new(tokio::sync::Mutex::new(chats::NewsletterHistory::default()));
    let media_sem = Arc::new(tokio::sync::Semaphore::new(3));
    let avatar_sem = Arc::new(tokio::sync::Semaphore::new(8));
    while let Some(cmd) = cmd_rx.recv().await {
        let epoch = SESSION_EPOCH.load(Ordering::SeqCst);
        // Built per command, not kept across them: a Ctx that outlives the
        // command would hold the client of a session that was just replaced
        // (logout, account switch) and keep its database open.
        let ctx = Ctx {
            client: session.client.clone(),
            epoch,
            media_key: media_key.clone(),
            media_sem: media_sem.clone(),
            avatar_sem: avatar_sem.clone(),
            newsletters: newsletters.clone(),
        };
        match cmd {
            cmd @ (Cmd::PrepareAttachment { .. }
            | Cmd::ResendMedia { .. }
            | Cmd::SendFile { .. }
            | Cmd::SendGifUrl { .. }) => attachments::run(&ctx, cmd).await,
            cmd @ (Cmd::Media { .. } | Cmd::LinkThumb { .. }) => media::run(&ctx, cmd).await,
            cmd @ (Cmd::React { .. }
            | Cmd::Revoke { .. }
            | Cmd::Edit { .. }
            | Cmd::PinMessage { .. }
            | Cmd::MarkUnread { .. }
            | Cmd::Star { .. }
            | Cmd::MarkRead { .. }
            | Cmd::MarkPlayed { .. }
            | Cmd::Forward { .. }
            | Cmd::DeleteForMe { .. }
            | Cmd::SendVoice { .. }
            | Cmd::SendQueued { .. }) => messaging::run(&ctx, cmd).await,
            cmd @ (Cmd::CreatePoll { .. } | Cmd::DecryptVote { .. } | Cmd::PollVote { .. }) => {
                polls::run(&ctx, cmd).await
            }
            cmd @ (Cmd::RejectCall { .. }
            | Cmd::AcceptCall { .. }
            | Cmd::StartCall { .. }
            | Cmd::HangupCall
            | Cmd::SetCallVideo { .. }
            | Cmd::SetCallMuted { .. }) => calls::run(&ctx, cmd).await,
            cmd @ (Cmd::FetchChannel { .. }
            | Cmd::FetchChatInfo { .. }
            | Cmd::FetchAvatar { .. }
            | Cmd::StatusPoster { .. }
            | Cmd::AvatarLarge { .. }
            | Cmd::SubscribePresence { .. }) => profile::run(&ctx, cmd).await,
            cmd @ (Cmd::SyncNewsletters
            | Cmd::Archive { .. }
            | Cmd::PinChat { .. }
            | Cmd::Mute { .. }
            | Cmd::Unmute { .. }
            | Cmd::SetEphemeral { .. }
            | Cmd::ClearChat { .. }
            | Cmd::DeleteChat { .. }
            | Cmd::LabelCreate { .. }
            | Cmd::LabelDelete { .. }
            | Cmd::LabelChat { .. }
            | Cmd::Favorites { .. }
            | Cmd::ShareHistory { .. }
            | Cmd::FetchHistory { .. }) => chats::run(&ctx, cmd).await,
            cmd @ (Cmd::FetchGroupMeta { .. }
            | Cmd::LeaveGroup { .. }
            | Cmd::AddMembers { .. }
            | Cmd::FetchCommonGroups { .. }
            | Cmd::FetchGroups) => groups::run(&ctx, cmd).await,
            Cmd::MediaKey(key) => {
                media_key = key;
            }
            Cmd::Start => {
                let client = session.client.clone();
                tokio::spawn(async move { client.run().await });
            }
            // After a conflict or HaltRetries the old client is finished for
            // good; only a new one over the same database connects again.
            Cmd::Resume => {
                if let Some(live) = take_live() {
                    live.handle.hangup_local().await;
                }
                let _ = session.client.shutdown().await;
                let account = session.account.clone();
                drop(ctx);
                drop(session);
                match build_session(cmd_tx.clone(), &account).await {
                    Ok(next) => session = next,
                    Err(e) => {
                        eprintln!("[wa] session rebuild failed: {e}");
                        let msg = t("status.connect_failed");
                        ui_apply(move |b| b.on_status(&msg));
                        return;
                    }
                }
            }
            Cmd::LearnLids(lids) => {
                let client = session.client.clone();
                tokio::spawn(async move {
                    let mut pairs = Vec::new();
                    for lid in lids {
                        let Some(jid) = parse_jid(&lid) else { continue };
                        if let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await {
                            pairs.push((lid, format!("{}@s.whatsapp.net", entry.phone_number)));
                        }
                    }
                    ui_apply(move |b| b.on_lids(&pairs));
                });
            }
            Cmd::ResyncContacts => {
                let client = session.client.clone();
                tokio::spawn(async move {
                    use whatsapp_rust::{AppStateResyncMode, WAPatchName};
                    let done = client
                        .resync_app_state(
                            [WAPatchName::CriticalUnblockLow],
                            AppStateResyncMode::Snapshot,
                        )
                        .await;
                    match done {
                        Ok(report) if report.all_synced() => {
                            ui_apply(|b| b.on_contacts_resynced());
                        }
                        // Asked again on the next connection.
                        Ok(_) => eprintln!("[wa] contact resync left collections unsynced"),
                        Err(e) => eprintln!("[wa] contact resync failed: {e}"),
                    }
                });
            }
            Cmd::PairWithCode(digits) => {
                let client = session.client.clone();
                tokio::spawn(async move {
                    let options = PairCodeOptions {
                        phone_number: digits,
                        ..Default::default()
                    };
                    match client.pair_with_code(options).await {
                        Ok(code) => {
                            let pretty = format_pair_code(&code);
                            ui_apply(move |b| b.on_pairing_code(&pretty));
                        }
                        Err(e) => {
                            log::warn!("[wa] pair code request failed: {e}");
                            // The event of the same failure already showed
                            // this reason; a generic one must not replace it.
                            let key = super::pump::pairing_code_error_key(e.rejection());
                            ui_apply(move |b| b.on_pairing_failed_with(key));
                        }
                    }
                });
            }
            Cmd::Logout => {
                // Dispatches Event::LoggedOut, which routes back here as
                // ResetSession.
                // Local cleanup follows from the event either way.
                let _ = session.client.logout().await;
            }
            Cmd::HaltRetries => {
                let _ = session.client.shutdown().await;
                ui_apply(|b| b.on_fatal("offline"));
            }
            Cmd::SwitchAccount(account) => {
                // A call cannot follow the user to another account.
                if let Some(live) = take_live() {
                    let _ = session
                        .client
                        .voip()
                        .terminate(&live.id, &live.peer, &live.creator)
                        .await;
                    live.handle.hangup_local().await;
                }
                let _ = session.client.shutdown().await;
                let previous = session.account.clone();
                drop(ctx);
                drop(session);
                SESSION_EPOCH.fetch_add(1, Ordering::SeqCst);
                let opened = match build_session(cmd_tx.clone(), &account).await {
                    Ok(next) => Ok(next),
                    Err(e) => {
                        eprintln!("[wa] cannot open the selected account: {e}");
                        build_session(cmd_tx.clone(), &previous).await
                    }
                };
                match opened {
                    Ok(next) => {
                        session = next;
                        let account = session.account.clone();
                        let registered = session.client.pn().is_some();
                        let epoch = SESSION_EPOCH.load(Ordering::SeqCst);
                        // Not through the epoch-stamped path on purpose:
                        // this is the message that opens the new epoch.
                        crate::bridge::ui_apply(move |b| {
                            b.on_account_ready(&account, registered, epoch)
                        });
                    }
                    Err(e) => {
                        eprintln!("[wa] session rebuild failed: {e}");
                        let msg = t("status.connect_failed");
                        crate::bridge::ui_apply(move |b| b.on_status(&msg));
                        return;
                    }
                }
            }
            Cmd::ResetSession => {
                let _ = session.client.shutdown().await;
                let account = session.account.clone();
                drop(ctx);
                drop(session);
                if !discard_session_store(&wa_session_path(&account), 40).await {
                    // The old credentials are still on disk, so the client
                    // built below logs in as the removed account, gets 401
                    // and asks for another reset instead of showing a QR.
                    eprintln!("[wa] could not remove the logged-out session");
                }
                match build_session(cmd_tx.clone(), &account).await {
                    Ok(next) => {
                        session = next;
                        ui_apply(|b| b.on_logged_out());
                        let client = session.client.clone();
                        tokio::spawn(async move { client.run().await });
                    }
                    Err(e) => {
                        eprintln!("[wa] session rebuild failed: {e}");
                        let msg = t("status.connect_failed");
                        ui_apply(move |b| b.on_status(&msg));
                        return;
                    }
                }
            }
            Cmd::Shutdown => {
                // Leaving a call ringing on the peer's phone after the app
                // is gone would be the worst kind of goodbye.
                if let Some(live) = take_live() {
                    let _ = session
                        .client
                        .voip()
                        .terminate(&live.id, &live.peer, &live.creator)
                        .await;
                    live.handle.hangup_local().await;
                }
                let _ = session.client.shutdown().await;
                return;
            }
        }
    }
}

// Deletes a logged-out account's whatsapp-rust database so the next client
// starts unpaired and shows a QR code. The old client's tasks may still be
// winding down and Windows will not delete a database that is open, so the
// removal is retried (250 ms apart) before giving up.
async fn discard_session_store(path: &std::path::Path, attempts: u32) -> bool {
    for _ in 0..attempts {
        if crate::paths::remove_db_checked(path) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    crate::paths::remove_db_checked(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("zapive-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn logout_discards_the_session_database_and_its_sidecars() {
        let dir = scratch("discard");
        let db = dir.join("wa-test.db");
        for suffix in ["", "-wal", "-shm"] {
            std::fs::write(dir.join(format!("wa-test.db{suffix}")), b"x").unwrap();
        }
        assert!(discard_session_store(&db, 1).await);
        for suffix in ["", "-wal", "-shm"] {
            assert!(!dir.join(format!("wa-test.db{suffix}")).exists());
        }
        // Nothing left is not a failure either: a second reset is harmless.
        assert!(discard_session_store(&db, 1).await);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_session_that_cannot_be_removed_is_reported() {
        let dir = scratch("stuck");
        let db = dir.join("wa-stuck.db");
        // A directory cannot be unlinked like a file, which stands in for a
        // database another handle still holds open.
        std::fs::create_dir_all(&db).unwrap();
        assert!(!discard_session_store(&db, 1).await);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
