// Group metadata and membership.
use super::*;
use whatsapp_rust::{GroupError, GroupHierarchy, GroupLookupResult, GroupMetadata};

// Full metadata, participants included, of every group we are in: the list
// call only returns overviews.
async fn participating_metadata(client: &Client) -> Result<Vec<GroupMetadata>, GroupError> {
    let groups = client.groups();
    let ids: Vec<whatsapp_rust::Jid> = groups
        .list_participating()
        .await?
        .into_iter()
        .map(|group| group.id)
        .collect();
    Ok(groups
        .fetch_metadata_batch(&ids)
        .await?
        .into_iter()
        .filter_map(|result| match result {
            GroupLookupResult::Found(meta) => Some(*meta),
            _ => None,
        })
        .collect())
}

pub(super) async fn run(ctx: &Ctx, cmd: Cmd) {
    match cmd {
        Cmd::FetchGroupMeta(jid) => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let Some(target) = parse_jid(&jid) else {
                    return;
                };
                match client.groups().fetch_metadata(&target).await {
                    Ok(meta) => {
                        let members = meta
                            .participants
                            .iter()
                            .map(|p| crate::store::Member {
                                jid: p.jid.to_non_ad_string(),
                                phone: p
                                    .phone_number
                                    .as_ref()
                                    .map(|j| j.to_non_ad_string())
                                    .unwrap_or_default(),
                                name: p
                                    .details
                                    .as_ref()
                                    .and_then(|d| d.display_name.as_ref())
                                    .map(|n| n.to_string())
                                    .unwrap_or_default(),
                                admin: p.is_admin(),
                            })
                            .collect();
                        let snap = GroupSnapshot {
                            jid,
                            subject: meta.subject.clone().unwrap_or_default(),
                            desc: meta.description.clone().unwrap_or_default(),
                            announce: meta.is_announcement,
                            ephemeral: meta
                                .ephemeral
                                .as_ref()
                                .and_then(|e| e.expiration)
                                .unwrap_or(0),
                            members,
                        };
                        ui_apply(move |b| b.on_group_meta(snap));
                    }
                    Err(e) => eprintln!("[wa] group metadata failed for {jid}: {e}"),
                }
            });
        }
        Cmd::LeaveGroup(jid) => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let Some(target) = parse_jid(&jid) else {
                    return;
                };
                match client.groups().leave(target).await {
                    Ok(()) => ui_apply(move |b| b.on_group_left(&jid)),
                    Err(e) => eprintln!("[wa] leave group failed: {e}"),
                }
            });
        }
        Cmd::AddMembers { jid, members } => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let Some(target) = parse_jid(&jid) else {
                    return;
                };
                let who: Vec<whatsapp_rust::Jid> =
                    members.iter().filter_map(|m| parse_jid(m)).collect();
                match client.groups().add_participants(target, &who).await {
                    Ok(results) => {
                        let failed: Vec<String> = results
                            .iter()
                            .filter(|r| r.error.is_some())
                            .map(|r| r.jid.to_non_ad_string())
                            .collect();
                        ui_apply(move |b| b.on_members_added(&jid, &failed));
                    }
                    Err(e) => eprintln!("[wa] add members failed: {e}"),
                }
            });
        }
        Cmd::FetchCommonGroups { jid, identities } => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                let groups = match participating_metadata(&client).await {
                    Ok(groups) => Some(
                        groups
                            .into_iter()
                            .filter_map(|meta| {
                                let shared = meta.participants.iter().any(|participant| {
                                    std::iter::once(&participant.jid)
                                        .chain(participant.phone_number.iter())
                                        .chain(participant.lid.iter())
                                        .any(|identity| {
                                            identities.contains(&identity.to_non_ad_string())
                                        })
                                });
                                shared.then(|| {
                                    (
                                        meta.id.to_non_ad_string(),
                                        meta.subject.clone().unwrap_or_default(),
                                    )
                                })
                            })
                            .collect::<Vec<_>>(),
                    ),
                    Err(error) => {
                        log::warn!("fetch common groups failed: {error}");
                        None
                    }
                };
                ui_apply(move |b| b.on_common_groups(&jid, groups));
            });
        }
        Cmd::FetchGroups => {
            let client = ctx.client.clone();
            tokio::spawn(async move {
                match client.groups().list_participating().await {
                    Ok(groups) => {
                        let list: Vec<(String, String, bool, Option<String>)> = groups
                            .into_iter()
                            .map(|group| {
                                let (community, parent) = match group.hierarchy {
                                    GroupHierarchy::Community => (true, None),
                                    GroupHierarchy::Subgroup { parent, .. } => {
                                        (false, Some(parent.to_non_ad_string()))
                                    }
                                    _ => (false, None),
                                };
                                (
                                    group.id.to_non_ad_string(),
                                    group.subject.unwrap_or_default(),
                                    community,
                                    parent,
                                )
                            })
                            .collect();
                        ui_apply(move |b| b.on_groups(&list));
                    }
                    Err(e) => eprintln!("[wa] fetch groups failed: {e}"),
                }
            });
        }
        _ => unreachable!("not a groups command"),
    }
}
