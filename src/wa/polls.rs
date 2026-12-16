// Creating polls, decrypting and casting votes.
use super::*;
use whatsapp_rust::{MessageId, MessageRef, MessageSecret, PollRef, PollVoteCiphertext};

pub(super) async fn run(ctx: &Ctx, cmd: Cmd) {
    let epoch = ctx.epoch;
    match cmd {
        Cmd::CreatePoll {
            jid,
            question,
            options,
            selectable,
        } => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let Some(chat) = parse_jid(&jid) else {
                    action_failed(epoch, "Invalid destination JID");
                    return;
                };
                match client
                    .polls()
                    .create(chat, &question, &options, selectable)
                    .await
                {
                    Ok(created) => {
                        let (sent, _, secret) = created.into_parts();
                        let id = sent.message_id.to_string();
                        let message = (*sent.message).clone();
                        crate::bridge::wa_apply_at(epoch, move |b| {
                            b.on_poll_created(&jid, &id, message, secret.as_bytes())
                        });
                    }
                    Err(e) => action_failed(epoch, format!("[wa] poll failed: {e}")),
                }
            });
        }
        Cmd::DecryptVote {
            jid,
            poll_id,
            creator,
            voter,
            secret,
            payload,
            iv,
            timestamp_ms,
        } => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let (Some(chat), Some(creator_jid), Some(voter_jid)) =
                    (parse_jid(&jid), parse_jid(&creator), parse_jid(&voter))
                else {
                    return;
                };
                let ciphertext = PollVoteCiphertext {
                    enc_payload: &payload,
                    enc_iv: &iv,
                };
                let Ok(secret) = MessageSecret::try_from(secret.as_slice()) else {
                    eprintln!("[wa] poll vote could not be opened: bad poll secret");
                    return;
                };
                // Decryption keys on the creator and the id, not on who sent
                // the poll, so it is addressed as someone else's.
                let target = MessageId::new(&poll_id)
                    .and_then(|id| MessageRef::new(&chat, id, Some(&creator_jid), false))
                    .and_then(|message| PollRef::new(message, &creator_jid, &secret));
                let target = match target {
                    Ok(target) => target,
                    Err(e) => {
                        eprintln!("[wa] poll vote could not be opened: {e}");
                        return;
                    }
                };
                match client
                    .polls()
                    .decrypt_vote(ciphertext, &target, &voter_jid)
                    .await
                {
                    Ok(hashes) => {
                        let picked: Vec<String> = hashes
                            .iter()
                            .map(|hash| hash.iter().map(|byte| format!("{byte:02x}")).collect())
                            .collect();
                        crate::bridge::wa_apply_at(epoch, move |b| {
                            b.on_poll_vote(&jid, &poll_id, &voter, picked, timestamp_ms)
                        });
                    }
                    Err(e) => eprintln!("[wa] poll vote could not be opened: {e}"),
                }
            });
        }
        Cmd::PollVote {
            jid,
            id,
            creator,
            secret,
            options,
        } => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let (Some(chat), Some(creator_jid)) = (parse_jid(&jid), parse_jid(&creator)) else {
                    action_failed(epoch, "Invalid destination JID");
                    return;
                };
                let Ok(secret) = MessageSecret::try_from(secret.as_slice()) else {
                    action_failed(epoch, "[wa] poll vote failed: bad poll secret");
                    return;
                };
                let creator_user = creator_jid.to_non_ad_string();
                let from_me = [client.pn(), client.lid()]
                    .into_iter()
                    .flatten()
                    .any(|own| own.to_non_ad_string() == creator_user);
                let target = MessageId::new(&id)
                    .and_then(|id| MessageRef::new(&chat, id, Some(&creator_jid), from_me))
                    .and_then(|message| PollRef::new(message, &creator_jid, &secret));
                let target = match target {
                    Ok(target) => target,
                    Err(e) => {
                        action_failed(epoch, format!("[wa] poll vote failed: {e}"));
                        return;
                    }
                };
                match client.polls().vote(&target, &options).await {
                    Ok(_) => crate::bridge::wa_apply_at(epoch, move |b| {
                        b.on_poll_vote_sent(&jid, &id, &options)
                    }),
                    Err(e) => action_failed(epoch, format!("[wa] poll vote failed: {e}")),
                }
            });
        }
        _ => unreachable!("not a polls command"),
    }
}
