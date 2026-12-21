// wa::Message -> StoredMessage normalization: the getContentType half of
// store.ts normalize() on master, shared by the live path (InboundMessage)
// and the history-sync path (WebMessageInfo).
use crate::i18n::{t, ta, tp};
use crate::store::{
    MessageKind, Store, StoredMessage, clean_text, display_id, format_duration, is_displayable_jid,
    normalize_jid, quoted_summary,
};
use std::collections::HashMap;
use std::sync::Arc;
use whatsapp_rust::types::events::InboundMessage;
use whatsapp_rust::waproto::whatsapp as wa;

// Learns a LID<->PN pair when both identities of the same peer appear.
fn learn_pair(store: &mut Store, a: &str, b: &str) {
    let lid = if a.ends_with("@lid") {
        Some(a)
    } else if b.ends_with("@lid") {
        Some(b)
    } else {
        None
    };
    let pn = if a.ends_with("@s.whatsapp.net") {
        Some(a)
    } else if b.ends_with("@s.whatsapp.net") {
        Some(b)
    } else {
        None
    };
    if let (Some(lid), Some(pn)) = (lid, pn) {
        store.learn_alias(lid, pn);
    }
}

// The contextInfo of whichever content variant the message carries.
fn context_of(content: &wa::Message) -> Option<&wa::ContextInfo> {
    if let Some(ext) = content.extended_text_message.as_option() {
        return ext.context_info.as_option();
    }
    macro_rules! ctx {
        ($($field:ident),*) => {
            $(if let Some(inner) = content.$field.as_option()
                && let Some(ci) = inner.context_info.as_option() { return Some(ci); })*
        };
    }
    ctx!(
        image_message,
        video_message,
        audio_message,
        document_message,
        sticker_message,
        contact_message,
        contacts_array_message,
        location_message,
        live_location_message,
        poll_creation_message,
        poll_creation_message_v2,
        poll_creation_message_v3,
        poll_creation_message_v5,
        poll_creation_message_v6,
        buttons_message,
        list_message,
        template_message,
        interactive_message,
        buttons_response_message,
        list_response_message,
        template_button_reply_message,
        interactive_response_message
    );
    None
}

// A sticker with sound travels wrapped; the sticker is inside.
pub fn unwrap_sound_sticker(message: &wa::Message) -> &wa::Message {
    use whatsapp_rust::proto_helpers::MessageExt as _;
    let base = message.get_base_message();
    base.audio_sticker_message
        .as_option()
        .and_then(|wrapper| wrapper.message.as_option())
        .unwrap_or(base)
}

// The sound of a sticker as a message of its own, which the media cache
// downloads like any other audio.
pub fn sticker_sound(message: &wa::Message) -> Option<wa::Message> {
    let sticker = unwrap_sound_sticker(message).sticker_message.as_option()?;
    let Some(wa::message::sticker_message::Audio::AudioMessage(audio)) = &sticker.audio else {
        return None;
    };
    let mut sound = wa::Message::default();
    sound.audio_message = (**audio).clone().into();
    Some(sound)
}

fn display_content(message: &wa::Message) -> Option<&wa::Message> {
    let mut current = message;
    for _ in 0..32 {
        if current.view_once_message.is_set()
            || current.view_once_message_v2.is_set()
            || current.view_once_message_v2_extension.is_set()
            || current.image_message.as_option().and_then(|m| m.view_once) == Some(true)
            || current.video_message.as_option().and_then(|m| m.view_once) == Some(true)
            || current.ptv_message.as_option().and_then(|m| m.view_once) == Some(true)
            || current.audio_message.as_option().and_then(|m| m.view_once) == Some(true)
            || current
                .extended_text_message
                .as_option()
                .and_then(|m| m.view_once)
                == Some(true)
        {
            return None;
        }
        let next = current
            .device_sent_message
            .as_option()
            .and_then(|m| m.message.as_option())
            .or_else(|| {
                current
                    .ephemeral_message
                    .as_option()
                    .and_then(|m| m.message.as_option())
            })
            .or_else(|| {
                current
                    .document_with_caption_message
                    .as_option()
                    .and_then(|m| m.message.as_option())
            })
            .or_else(|| {
                current
                    .edited_message
                    .as_option()
                    .and_then(|m| m.message.as_option())
            })
            .or_else(|| {
                current
                    .poll_creation_message_v4
                    .as_option()
                    .and_then(|m| m.message.as_option())
            })
            // A sticker with sound: the sticker (and its audio) sit inside.
            .or_else(|| {
                current
                    .audio_sticker_message
                    .as_option()
                    .and_then(|m| m.message.as_option())
            });
        match next {
            Some(inner) => current = inner,
            None => return Some(current),
        }
    }
    None
}

fn card_text(value: &str) -> String {
    clean_text(value)
        .chars()
        .filter(|c| !c.is_control())
        .take(2048)
        .collect::<String>()
        .trim()
        .to_string()
}

fn contact_parts(contact: &wa::message::ContactMessage) -> (String, Vec<String>) {
    let mut name = card_text(contact.display_name.as_deref().unwrap_or(""));
    let mut phones = Vec::new();
    for line in contact.vcard.as_deref().unwrap_or("").lines().take(512) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let property = key
            .split(';')
            .next()
            .unwrap_or("")
            .rsplit('.')
            .next()
            .unwrap_or("");
        if property.eq_ignore_ascii_case("FN") && name.is_empty() {
            name = card_text(value);
        }
        if property.eq_ignore_ascii_case("TEL") {
            let value = value.trim();
            let value = value.strip_prefix("tel:").unwrap_or(value);
            if value.len() <= 64
                && value.chars().any(|c| c.is_ascii_digit())
                && value
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')' | '.'))
                && !phones.iter().any(|p| p == value)
            {
                phones.push(value.to_string());
            }
        }
    }
    (name, phones)
}

fn contact_card(contact: &wa::message::ContactMessage) -> String {
    let (name, phones) = contact_parts(contact);
    let mut lines = vec![t("compat.contact")];
    if !name.is_empty() {
        lines.push(name);
    }
    lines.extend(phones);
    lines.join("\n")
}

fn location_card(lat: Option<f64>, lon: Option<f64>, live: bool, details: &[&str]) -> String {
    let mut lines = vec![t(if live {
        "compat.live_location"
    } else {
        "compat.location"
    })];
    lines.extend(
        details
            .iter()
            .map(|s| card_text(s))
            .filter(|s| !s.is_empty()),
    );
    match (lat, lon) {
        (Some(lat), Some(lon))
            if lat.is_finite()
                && lon.is_finite()
                && (-90.0..=90.0).contains(&lat)
                && (-180.0..=180.0).contains(&lon) =>
        {
            lines.push(format!("{lat:.6}, {lon:.6}"));
        }
        _ => lines.push(t("compat.invalid_location")),
    }
    lines.join("\n")
}

#[derive(Default, Debug)]
pub struct SpecialCard<'a> {
    pub kind: &'static str,
    pub title: String,
    pub body: String,
    pub detail: String,
    pub options: Vec<String>,
    pub thumbnail: Option<&'a [u8]>,
}

fn titled_card(kind: &'static str, title: &str, body: &str) -> SpecialCard<'static> {
    SpecialCard {
        kind,
        title: t(title),
        body: t(body),
        ..Default::default()
    }
}

// Only reply actions are admitted here: URL, call, payment and unknown flows
// never become clickable actions. IDs remain opaque and are never cleaned.
#[derive(Debug)]
struct ReplyOption {
    label: String,
    id: String,
    kind: &'static str,
    index: u32,
}

fn reply_option(
    options: &mut Vec<ReplyOption>,
    label: &str,
    id: &str,
    kind: &'static str,
    index: u32,
) {
    let label = card_text(label);
    if options.len() < 256 && !label.is_empty() && !id.is_empty() && id.len() <= 4096 {
        options.push(ReplyOption {
            label,
            id: id.into(),
            kind,
            index,
        });
    }
}

fn reply_card(content: &wa::Message) -> Option<(SpecialCard<'static>, Vec<ReplyOption>)> {
    let mut card = SpecialCard {
        kind: "reply-options",
        title: String::new(),
        ..Default::default()
    };
    let mut options = Vec::new();
    if let Some(m) = content.buttons_message.as_option() {
        if let Some(wa::message::buttons_message::Header::Text(title)) = &m.header {
            let title = card_text(title);
            if !title.is_empty() {
                card.title = title;
            }
        }
        card.body = card_text(m.content_text.as_deref().unwrap_or(""));
        card.detail = card_text(m.footer_text.as_deref().unwrap_or(""));
        for b in m.buttons.iter().take(256) {
            if b.r#type == Some(wa::message::buttons_message::button::Type::Response) {
                reply_option(
                    &mut options,
                    b.button_text
                        .as_option()
                        .and_then(|v| v.display_text.as_deref())
                        .unwrap_or(""),
                    b.button_id.as_deref().unwrap_or(""),
                    "buttons",
                    0,
                );
            }
        }
    } else if let Some(m) = content.list_message.as_option() {
        let title = card_text(m.title.as_deref().unwrap_or(""));
        if !title.is_empty() {
            card.title = title;
        }
        card.body = card_text(m.description.as_deref().unwrap_or(""));
        card.detail = card_text(m.footer_text.as_deref().unwrap_or(""));
        if m.list_type == Some(wa::message::list_message::ListType::SingleSelect) {
            for row in m
                .sections
                .iter()
                .take(256)
                .flat_map(|s| s.rows.iter().take(256))
                .take(256)
            {
                reply_option(
                    &mut options,
                    row.title.as_deref().unwrap_or(""),
                    row.row_id.as_deref().unwrap_or(""),
                    "list",
                    0,
                );
            }
        }
    } else if let Some(m) = content.template_message.as_option() {
        use wa::message::template_message::Format;
        let template = m.hydrated_template.as_option().or(match &m.format {
            Some(Format::HydratedFourRowTemplate(v)) => Some(v.as_ref()),
            _ => None,
        })?;
        if let Some(
            wa::message::template_message::hydrated_four_row_template::Title::HydratedTitleText(
                title,
            ),
        ) = &template.title
        {
            let title = card_text(title);
            if !title.is_empty() {
                card.title = title;
            }
        }
        card.body = card_text(template.hydrated_content_text.as_deref().unwrap_or(""));
        card.detail = card_text(template.hydrated_footer_text.as_deref().unwrap_or(""));
        for (i, b) in template.hydrated_buttons.iter().take(256).enumerate() {
            if let Some(wa::hydrated_template_button::HydratedButton::QuickReplyButton(v)) =
                &b.hydrated_button
            {
                reply_option(
                    &mut options,
                    v.display_text.as_deref().unwrap_or(""),
                    v.id.as_deref().unwrap_or(""),
                    "template",
                    b.index.unwrap_or(i as u32 + 1),
                );
            }
        }
    } else if let Some(m) = content.interactive_message.as_option() {
        use wa::message::interactive_message::InteractiveMessage;
        let title = card_text(
            m.header
                .as_option()
                .and_then(|v| v.title.as_deref())
                .unwrap_or(""),
        );
        if !title.is_empty() {
            card.title = title;
        }
        card.body = card_text(
            m.body
                .as_option()
                .and_then(|v| v.text.as_deref())
                .unwrap_or(""),
        );
        card.detail = card_text(
            m.footer
                .as_option()
                .and_then(|v| v.text.as_deref())
                .unwrap_or(""),
        );
        if let Some(InteractiveMessage::NativeFlowMessage(flow)) = &m.interactive_message {
            for b in flow.buttons.iter().take(256) {
                let raw = b.button_params_json.as_deref().unwrap_or("");
                if raw.len() > 65536 {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
                    continue;
                };
                let text = |key: &str| v.get(key).and_then(|s| s.as_str()).unwrap_or("");
                match b.name.as_deref() {
                    Some("quick_reply") => reply_option(
                        &mut options,
                        text("display_text"),
                        text("id"),
                        "quick_reply",
                        0,
                    ),
                    Some("single_select") => {
                        if let Some(sections) = v.get("sections").and_then(|s| s.as_array()) {
                            for row in sections
                                .iter()
                                .take(256)
                                .filter_map(|s| s.get("rows").and_then(|r| r.as_array()))
                                .flat_map(|r| r.iter().take(256))
                                .take(256)
                            {
                                reply_option(
                                    &mut options,
                                    row.get("title").and_then(|s| s.as_str()).unwrap_or(""),
                                    row.get("id").and_then(|s| s.as_str()).unwrap_or(""),
                                    "single_select",
                                    0,
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    } else {
        let text = if let Some(m) = content.buttons_response_message.as_option() {
            match &m.response {
                Some(wa::message::buttons_response_message::Response::SelectedDisplayText(v)) => {
                    v.as_str()
                }
                _ => m.selected_button_id.as_deref().unwrap_or(""),
            }
        } else if let Some(m) = content.list_response_message.as_option() {
            m.title
                .as_deref()
                .or_else(|| {
                    m.single_select_reply
                        .as_option()
                        .and_then(|r| r.selected_row_id.as_deref())
                })
                .unwrap_or("")
        } else if let Some(m) = content.template_button_reply_message.as_option() {
            m.selected_display_text
                .as_deref()
                .or(m.selected_id.as_deref())
                .unwrap_or("")
        } else {
            let m = content.interactive_response_message.as_option()?;
            m.body
                .as_option()
                .and_then(|b| b.text.as_deref())
                .unwrap_or("")
        };
        card.kind = "reply-response";
        card.title.clear();
        card.body = card_text(text);
    }
    if card.body.is_empty() && !card.title.is_empty() {
        card.body = card.title.clone();
    }
    card.options = options.iter().map(|o| o.label.clone()).collect();
    if card.kind == "reply-options" && options.is_empty() {
        card.detail = t("card.reply_unavailable");
    }
    Some((card, options))
}

pub fn reply_selection(original: &StoredMessage, response: &StoredMessage) -> Option<usize> {
    if original.deleted
        || original.revoked
        || original.from_me
        || !response.from_me
        || response.deleted
        || response.revoked
        || original.jid != response.jid
        || original.id != response.quote_id
        || (!response.quote_jid.is_empty() && response.quote_jid != original.jid)
    {
        return None;
    }
    let content = display_content(original.raw.as_deref()?)?;
    let (_, options) = reply_card(content)?;
    let raw = display_content(response.raw.as_deref()?)?;
    let context = context_of(raw)?;
    if context.stanza_id.as_deref() != Some(original.id.as_str()) {
        return None;
    }
    let (kind, id) = if let Some(value) = raw.buttons_response_message.as_option() {
        ("buttons", value.selected_button_id.as_deref()?.to_owned())
    } else if let Some(value) = raw.list_response_message.as_option() {
        (
            "list",
            value
                .single_select_reply
                .as_option()?
                .selected_row_id
                .clone()?,
        )
    } else if let Some(value) = raw.template_button_reply_message.as_option() {
        ("template", value.selected_id.clone()?)
    } else {
        use wa::message::interactive_response_message::InteractiveResponseMessage;
        let value = raw.interactive_response_message.as_option()?;
        let Some(InteractiveResponseMessage::NativeFlowResponseMessage(flow)) =
            &value.interactive_response_message
        else {
            return None;
        };
        let params = flow.params_json.as_deref()?;
        if params.len() > 65536 {
            return None;
        }
        let params: serde_json::Value = serde_json::from_str(params).ok()?;
        (
            flow.name.as_deref()?,
            params.get("id")?.as_str()?.to_owned(),
        )
    };
    options
        .iter()
        .position(|option| option.kind == kind && option.id == id)
}

pub fn reply_response(message: &StoredMessage, index: usize) -> Option<wa::Message> {
    if message.deleted || message.from_me || message.kind == MessageKind::System {
        return None;
    }
    let raw = message.raw.as_deref()?;
    let content = display_content(raw)?;
    let (_, options) = reply_card(content)?;
    let option = options.get(index)?;
    let context = pb!(wa::ContextInfo {
        stanza_id: Some(message.id.clone()),
        participant: Some(message.sender_jid.clone()),
        quoted_message: Some(content.clone()).into(),
    });
    let mut response = wa::Message::default();
    match option.kind {
        "buttons" => {
            response.buttons_response_message = Some(pb!(wa::message::ButtonsResponseMessage {
                selected_button_id: Some(option.id.clone()),
                response: Some(
                    wa::message::buttons_response_message::Response::SelectedDisplayText(
                        option.label.clone(),
                    ),
                ),
                r#type: Some(wa::message::buttons_response_message::Type::DisplayText),
                context_info: Some(context).into(),
            }))
            .into()
        }
        "list" => {
            response.list_response_message = Some(pb!(wa::message::ListResponseMessage {
                title: Some(option.label.clone()),
                list_type: Some(wa::message::list_response_message::ListType::SingleSelect),
                single_select_reply: Some(pb!(
                    wa::message::list_response_message::SingleSelectReply {
                        selected_row_id: Some(option.id.clone()),
                    }
                ))
                .into(),
                context_info: Some(context).into(),
            }))
            .into()
        }
        "template" => {
            response.template_button_reply_message =
                Some(pb!(wa::message::TemplateButtonReplyMessage {
                    selected_id: Some(option.id.clone()),
                    selected_display_text: Some(option.label.clone()),
                    selected_index: Some(option.index),
                    context_info: Some(context).into(),
                }))
                .into()
        }
        "quick_reply" | "single_select" => {
            use wa::message::interactive_response_message as ir;
            let params = if option.kind == "quick_reply" {
                serde_json::json!({"id": option.id, "display_text": option.label})
            } else {
                serde_json::json!({"id": option.id, "title": option.label})
            };
            response.interactive_response_message =
                Some(pb!(wa::message::InteractiveResponseMessage {
                    body: Some(pb!(ir::Body {
                        text: Some(option.label.clone()),
                    }))
                    .into(),
                    context_info: Some(context).into(),
                    interactive_response_message: Some(
                        ir::InteractiveResponseMessage::NativeFlowResponseMessage(Box::new(pb!(
                            ir::NativeFlowResponseMessage {
                                name: Some(option.kind.into()),
                                params_json: Some(params.to_string()),
                                version: Some(3),
                            }
                        ),)),
                    ),
                }))
                .into();
        }
        _ => return None,
    }
    Some(response)
}

pub fn special_card(message: &StoredMessage) -> SpecialCard<'_> {
    if message.deleted || message.kind == MessageKind::System {
        return SpecialCard::default();
    }
    let Some(raw) = message.raw.as_deref() else {
        if crate::i18n::is_translation("compat.view_once", &message.text) {
            return titled_card("view-once", "card.view_once", "card.view_once_body");
        }
        if crate::i18n::is_translation("compat.unsupported", &message.text) {
            return titled_card("unsupported", "card.unsupported", "card.unsupported_body");
        }
        return SpecialCard::default();
    };
    let Some(content) = display_content(raw) else {
        return titled_card("view-once", "card.view_once", "card.view_once_body");
    };
    if let Some((card, _)) = reply_card(content) {
        return card;
    }
    if let Some(contact) = content.contact_message.as_option() {
        let (name, phones) = contact_parts(contact);
        return SpecialCard {
            kind: "contact",
            title: if name.is_empty() {
                t("compat.contact")
            } else {
                name
            },
            body: phones.join("\n"),
            ..Default::default()
        };
    }
    if let Some(contacts) = content.contacts_array_message.as_option() {
        let body = contacts
            .contacts
            .iter()
            .take(256)
            .map(|contact| {
                let (name, phones) = contact_parts(contact);
                let mut lines = vec![if name.is_empty() {
                    t("compat.contact")
                } else {
                    name
                }];
                lines.extend(phones);
                lines.join("\n")
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        return SpecialCard {
            kind: "contact",
            title: t("card.contacts"),
            body,
            ..Default::default()
        };
    }
    if let Some(loc) = content.location_message.as_option() {
        let live = loc.is_live.unwrap_or(false);
        let name = card_text(loc.name.as_deref().unwrap_or(""));
        let body = [
            loc.address.as_deref().unwrap_or(""),
            loc.comment.as_deref().unwrap_or(""),
        ]
        .into_iter()
        .map(card_text)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
        return SpecialCard {
            kind: if live { "live-location" } else { "location" },
            title: if name.is_empty() {
                t(if live {
                    "card.live_location"
                } else {
                    "compat.location"
                })
            } else {
                name
            },
            body,
            detail: coordinate_detail(loc.degrees_latitude, loc.degrees_longitude, live),
            thumbnail: loc.jpeg_thumbnail.as_deref(),
            ..Default::default()
        };
    }
    if let Some(loc) = content.live_location_message.as_option() {
        return SpecialCard {
            kind: "live-location",
            title: t("card.live_location"),
            body: card_text(loc.caption.as_deref().unwrap_or("")),
            detail: coordinate_detail(loc.degrees_latitude, loc.degrees_longitude, true),
            thumbnail: loc.jpeg_thumbnail.as_deref(),
            ..Default::default()
        };
    }
    let poll = content
        .poll_creation_message
        .as_option()
        .or_else(|| content.poll_creation_message_v2.as_option())
        .or_else(|| content.poll_creation_message_v3.as_option())
        .or_else(|| content.poll_creation_message_v5.as_option())
        .or_else(|| content.poll_creation_message_v6.as_option());
    if let Some(poll) = poll {
        let question = card_text(poll.name.as_deref().unwrap_or(""));
        return SpecialCard {
            kind: "poll",
            title: if question.is_empty() {
                t("compat.poll")
            } else {
                question
            },
            detail: t("compat.poll_phone"),
            options: poll
                .options
                .iter()
                .take(256)
                .map(|option| card_text(option.option_name.as_deref().unwrap_or("")))
                .filter(|name| !name.is_empty())
                .collect(),
            ..Default::default()
        };
    }
    if has_unsupported_content(content)
        && content.conversation.is_none()
        && !content.extended_text_message.is_set()
        && !content.image_message.is_set()
        && !content.video_message.is_set()
        && !content.audio_message.is_set()
        && !content.document_message.is_set()
        && !content.sticker_message.is_set()
    {
        return titled_card("unsupported", "card.unsupported", "card.unsupported_body");
    }
    SpecialCard::default()
}

fn coordinate_detail(lat: Option<f64>, lon: Option<f64>, live: bool) -> String {
    let coordinates = match (lat, lon) {
        (Some(lat), Some(lon))
            if lat.is_finite()
                && lon.is_finite()
                && (-90.0..=90.0).contains(&lat)
                && (-180.0..=180.0).contains(&lon) =>
        {
            format!("{lat:.6}, {lon:.6}")
        }
        _ => t("compat.invalid_location"),
    };
    if live {
        format!("{coordinates}\n{}", t("card.live_location_detail"))
    } else {
        coordinates
    }
}

pub fn reply_summary(content: &wa::Message) -> Option<String> {
    let content = display_content(content)?;
    let (card, _) = reply_card(content)?;
    Some(card.body)
}

pub fn compatibility_card(content: &wa::Message) -> Option<String> {
    if let Some((card, _)) = reply_card(content) {
        return Some(
            [card.title, card.body, card.detail]
                .into_iter()
                .chain(card.options)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    if let Some(contact) = content.contact_message.as_option() {
        return Some(contact_card(contact));
    }
    if let Some(contacts) = content.contacts_array_message.as_option() {
        let cards: Vec<_> = contacts
            .contacts
            .iter()
            .take(256)
            .map(contact_card)
            .collect();
        return Some(if cards.is_empty() {
            t("compat.contact")
        } else {
            cards.join("\n\n")
        });
    }
    if let Some(loc) = content.location_message.as_option() {
        return Some(location_card(
            loc.degrees_latitude,
            loc.degrees_longitude,
            loc.is_live.unwrap_or(false),
            &[
                loc.name.as_deref().unwrap_or(""),
                loc.address.as_deref().unwrap_or(""),
                loc.comment.as_deref().unwrap_or(""),
            ],
        ));
    }
    if let Some(loc) = content.live_location_message.as_option() {
        return Some(location_card(
            loc.degrees_latitude,
            loc.degrees_longitude,
            true,
            &[loc.caption.as_deref().unwrap_or("")],
        ));
    }
    let poll = content
        .poll_creation_message
        .as_option()
        .or_else(|| content.poll_creation_message_v2.as_option())
        .or_else(|| content.poll_creation_message_v3.as_option())
        .or_else(|| content.poll_creation_message_v5.as_option())
        .or_else(|| content.poll_creation_message_v6.as_option());
    if let Some(poll) = poll {
        let mut lines = vec![t("compat.poll")];
        let question = card_text(poll.name.as_deref().unwrap_or(""));
        if !question.is_empty() {
            lines.push(question);
        }
        for (i, option) in poll.options.iter().take(256).enumerate() {
            let name = card_text(option.option_name.as_deref().unwrap_or(""));
            if !name.is_empty() {
                lines.push(format!("{}. {name}", i + 1));
            }
        }
        lines.push(t("compat.poll_phone"));
        return Some(lines.join("\n"));
    }
    None
}

// The base64 message secret a poll creation carries in its context info.
// Empty for anything that is not a poll, or a poll that came without one.
pub fn poll_secret_of(message: &wa::Message) -> String {
    use base64::Engine as _;
    let content = display_content(message).unwrap_or(message);
    if poll_of(content).is_none() {
        return String::new();
    }
    let secret = message
        .message_context_info
        .as_option()
        .and_then(|info| info.message_secret.as_deref())
        .or_else(|| {
            content
                .message_context_info
                .as_option()
                .and_then(|info| info.message_secret.as_deref())
        });
    match secret {
        Some(bytes) if bytes.len() == 32 => base64::engine::general_purpose::STANDARD.encode(bytes),
        _ => String::new(),
    }
}

fn poll_of(content: &wa::Message) -> Option<&wa::message::PollCreationMessage> {
    content
        .poll_creation_message
        .as_option()
        .or_else(|| content.poll_creation_message_v2.as_option())
        .or_else(|| content.poll_creation_message_v3.as_option())
        .or_else(|| content.poll_creation_message_v5.as_option())
        .or_else(|| content.poll_creation_message_v6.as_option())
}

// (question, option names, selectable count) of a poll message.
pub fn poll_definition(message: &wa::Message) -> Option<(String, Vec<String>, u32)> {
    let content = display_content(message).unwrap_or(message);
    let poll = poll_of(content)?;
    let options: Vec<String> = poll
        .options
        .iter()
        .take(12)
        .map(|option| card_text(option.option_name.as_deref().unwrap_or("")))
        .filter(|name| !name.is_empty())
        .collect();
    Some((
        card_text(poll.name.as_deref().unwrap_or("")),
        options,
        poll.selectable_options_count.unwrap_or(0),
    ))
}

fn has_unsupported_content(content: &wa::Message) -> bool {
    use whatsapp_rust::waproto::protobuf::Message as _;
    let mut remaining = content.clone();
    macro_rules! clear {
        ($($field:ident),* $(,)?) => { $(remaining.$field = Default::default();)* };
    }
    clear!(
        sender_key_distribution_message,
        fast_ratchet_key_sender_key_distribution_message,
        protocol_message,
        reaction_message,
        enc_reaction_message,
        poll_update_message,
        message_context_info,
        keep_in_chat_message,
        pin_in_chat_message,
        sticker_sync_rmr_message,
        call,
        chat,
        message_history_bundle,
        message_history_notice,
        status_notification_message,
        enc_event_response_message,
        enc_comment_message,
        poll_result_snapshot_message,
        poll_result_snapshot_message_v3,
        poll_add_option_message,
        group_root_key_share,
        root_secret_distribute_message,
        status_link_preview_metadata,
        ephemeral_message,
        device_sent_message,
        document_with_caption_message,
        edited_message
    );
    remaining.encoded_len() != 0
}

pub fn display_content_summary(message: &wa::Message) -> String {
    let Some(content) = display_content(message) else {
        return t("compat.view_once");
    };
    if let Some(card) = compatibility_card(content) {
        return card.chars().take(240).collect();
    }
    if has_unsupported_content(content)
        && content.conversation.is_none()
        && !content.extended_text_message.is_set()
        && !content.image_message.is_set()
        && !content.video_message.is_set()
        && !content.audio_message.is_set()
        && !content.document_message.is_set()
        && !content.sticker_message.is_set()
    {
        return t("compat.unsupported");
    }
    quoted_summary(content)
}

pub struct LiveMeta<'a> {
    pub chat: String,
    pub sender: String,
    pub sender_alt: Option<String>,
    pub recipient_alt: Option<String>,
    pub id: &'a str,
    pub from_me: bool,
    pub push_name: &'a str,
    // Business name the server verified for the sender, if any.
    pub verified_name: Option<&'a str>,
    pub timestamp: i64,
}

pub fn from_live(store: &mut Store, inbound: &InboundMessage) -> Option<StoredMessage> {
    let info = &inbound.info;
    let src = &info.source;
    let meta = LiveMeta {
        chat: src.chat.to_non_ad_string(),
        sender: src.sender.to_non_ad_string(),
        sender_alt: src.sender_alt.as_ref().map(|j| j.to_non_ad_string()),
        recipient_alt: src.recipient_alt.as_ref().map(|j| j.to_non_ad_string()),
        id: info.id.as_str(),
        from_me: src.is_from_me,
        push_name: &info.push_name,
        verified_name: info
            .verified_name
            .as_deref()
            .and_then(|vn| vn.name.as_deref()),
        timestamp: info.timestamp.as_secs(),
    };
    normalize(store, &meta, &inbound.message, &HashMap::new(), 0)
}

// The person a notice talks about: "You" for one of our own identities,
// otherwise the best name we have.
pub fn notice_name(store: &Store, jid: &str) -> String {
    let canon = store.canon_owned(&normalize_jid(jid));
    if store.self_jids.contains(&canon) || store.self_jids.contains(jid) {
        return t("reactions.you");
    }
    let name = store.chat_name(&canon);
    if name.is_empty() {
        display_id(&canon)
    } else {
        name
    }
}

fn join_names(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!(
            "{} {} {}",
            names[..n - 1].join(", "),
            t("notice.and"),
            names[n - 1]
        ),
    }
}

pub fn ephemeral_label(secs: u32) -> String {
    match secs {
        0 => t("ephemeral.off"),
        86_400 => t("ephemeral.day"),
        604_800 => t("ephemeral.week"),
        7_776_000 => t("ephemeral.quarter"),
        s if s % 86_400 == 0 => tp("ephemeral.days", (s / 86_400) as i64, &[]),
        s if s % 3600 == 0 => tp("ephemeral.hours", (s / 3600) as i64, &[]),
        s => tp("ephemeral.minutes", (s / 60) as i64, &[]),
    }
}

// The sentence a group event shows in the conversation, in WhatsApp's
// wording. `actor` is who did it; `who` are the people it names.
pub fn group_notice(
    store: &Store,
    kind: &str,
    actor: Option<&str>,
    who: &[String],
    text: &str,
    number: u32,
) -> String {
    let me = t("reactions.you");
    let actor_name = actor.map(|a| notice_name(store, a)).unwrap_or_default();
    let actor_is_me = actor_name == me;
    let names: Vec<String> = who.iter().map(|w| notice_name(store, w)).collect();
    let names_me = names.len() == 1 && names[0] == me;
    let people = join_names(&names);
    let actor_or_someone = if actor_name.is_empty() {
        t("notice.someone")
    } else {
        actor_name.clone()
    };
    // Roster churn that does not involve us collapses into one line that
    // opens the group info, the way WhatsApp keeps busy groups readable.
    let self_leave = kind == "leave"
        || (kind == "remove" && actor.is_some() && who.len() == 1 && actor_name == names[0]);
    // Someone coming in through the link gets their own line: it is
    // also the handle for sharing the group's recent history with them.
    if kind == "invite" && !names_me {
        return ta("notice.joined_link_share", &[&people]);
    }
    if matches!(kind, "add" | "invite" | "remove" | "promote" | "demote")
        && !self_leave
        && !names_me
        && !actor_is_me
    {
        return t("notice.members_changed");
    }
    match kind {
        "add" => {
            if names_me {
                ta("notice.added_you", &[&actor_or_someone])
            } else if actor.is_some() && who.len() == 1 && actor_name == names[0] {
                ta("notice.joined_link", &[&people])
            } else if actor_is_me {
                ta("notice.you_added", &[&people])
            } else {
                ta("notice.added", &[&actor_or_someone, &people])
            }
        }
        "invite" => ta("notice.joined_link", &[&people]),
        "remove" | "leave" => {
            if actor.is_some() && who.len() == 1 && actor_name == names[0] {
                if names_me {
                    t("notice.you_left")
                } else {
                    ta("notice.left", &[&people])
                }
            } else if names_me {
                ta("notice.removed_you", &[&actor_or_someone])
            } else if actor_is_me {
                ta("notice.you_removed", &[&people])
            } else {
                ta("notice.removed", &[&actor_or_someone, &people])
            }
        }
        "promote" => {
            if names_me {
                t("notice.you_admin")
            } else {
                ta("notice.promoted", &[&people])
            }
        }
        "demote" => {
            if names_me {
                t("notice.you_not_admin")
            } else {
                ta("notice.demoted", &[&people])
            }
        }
        "subject" => ta("notice.subject", &[&actor_or_someone, text]),
        "description" => ta("notice.description", &[&actor_or_someone]),
        "icon" => ta("notice.icon", &[&actor_or_someone]),
        "create" => ta("notice.created", &[&actor_or_someone, text]),
        "announce" => ta("notice.announce", &[&actor_or_someone]),
        "not_announce" => ta("notice.not_announce", &[&actor_or_someone]),
        "locked" => ta("notice.locked", &[&actor_or_someone]),
        "unlocked" => ta("notice.unlocked", &[&actor_or_someone]),
        "ephemeral" => {
            if number == 0 {
                ta("notice.ephemeral_off", &[&actor_or_someone])
            } else {
                ta(
                    "notice.ephemeral_on",
                    &[&actor_or_someone, &ephemeral_label(number)],
                )
            }
        }
        "delete" => t("notice.deleted"),
        "missedVoice" => t("notice.missed_voice"),
        "missedVideo" => t("notice.missed_video"),
        _ => String::new(),
    }
}

// A group event stored in the history payload as a stub (no content, a
// type and parameters), turned into a centered notice.
fn stub_system(store: &mut Store, web: &wa::WebMessageInfo) -> Option<StoredMessage> {
    use wa::web_message_info::StubType as S;
    let stub = web.message_stub_type?;
    let key = web.key.as_option()?;
    let chat = store.canon_owned(&normalize_jid(key.remote_jid.as_deref()?));
    if !is_displayable_jid(&chat) {
        return None;
    }
    let actor: Option<String> = if key.from_me.unwrap_or(false) {
        store.self_jids.iter().next().cloned()
    } else {
        key.participant
            .as_deref()
            .map(normalize_jid)
            .or_else(|| Some(chat.clone()))
    };
    let params = &web.message_stub_parameters;
    let jids: Vec<String> = params
        .iter()
        .filter(|p| p.contains('@'))
        .map(|p| normalize_jid(p))
        .collect();
    let first = params.first().map(String::as_str).unwrap_or("");
    let (kind, text, number) = match stub {
        S::GROUP_PARTICIPANT_ADD => ("add", "", 0),
        S::GROUP_PARTICIPANT_INVITE => ("invite", "", 0),
        S::GROUP_PARTICIPANT_REMOVE => ("remove", "", 0),
        S::GROUP_PARTICIPANT_LEAVE => ("leave", "", 0),
        S::GROUP_PARTICIPANT_PROMOTE => ("promote", "", 0),
        S::GROUP_PARTICIPANT_DEMOTE => ("demote", "", 0),
        S::GROUP_CHANGE_SUBJECT => ("subject", first, 0),
        S::GROUP_CHANGE_DESCRIPTION => ("description", "", 0),
        S::GROUP_CHANGE_ICON => ("icon", "", 0),
        S::GROUP_CREATE => ("create", first, 0),
        S::GROUP_CHANGE_ANNOUNCE => {
            if first == "on" {
                ("announce", "", 0)
            } else {
                ("not_announce", "", 0)
            }
        }
        S::GROUP_CHANGE_RESTRICT => {
            if first == "on" {
                ("locked", "", 0)
            } else {
                ("unlocked", "", 0)
            }
        }
        S::CHANGE_EPHEMERAL_SETTING => ("ephemeral", "", first.parse::<u32>().unwrap_or(0)),
        S::GROUP_DELETE => ("delete", "", 0),
        S::CALL_MISSED_VOICE | S::CALL_MISSED_GROUP_VOICE => ("missedVoice", "", 0),
        S::CALL_MISSED_VIDEO | S::CALL_MISSED_GROUP_VIDEO => ("missedVideo", "", 0),
        _ => return None,
    };
    // Leaving names oneself; the stub carries the actor as the leaver.
    let who: Vec<String> = if kind == "leave" && jids.is_empty() {
        actor.clone().into_iter().collect()
    } else {
        jids
    };
    let body = group_notice(store, kind, actor.as_deref(), &who, text, number);
    if body.is_empty() {
        return None;
    }
    Some(system_message(
        &chat,
        key.id.as_deref()?,
        web.message_timestamp.unwrap_or(0) as i64,
        body,
    ))
}

pub fn system_message(chat: &str, id: &str, timestamp: i64, text: String) -> StoredMessage {
    StoredMessage {
        id: id.to_string(),
        jid: chat.to_string(),
        kind: MessageKind::System,
        text,
        from_me: false,
        sender: String::new(),
        sender_jid: String::new(),
        forwarded: false,
        deleted: false,
        revoked: false,
        read_sent: false,
        listened: false,
        played_sent: false,
        gif: false,
        starred: false,
        pinned_until: 0,
        edited: false,
        edit_versions: Vec::new(),
        receipts: Default::default(),
        sticker: false,
        mentions: Vec::new(),
        mentions_me: false,
        quote_id: String::new(),
        quote_author: String::new(),
        quote_text: String::new(),
        reply_selection: None,
        quote_jid: String::new(),
        link_title: String::new(),
        link_desc: String::new(),
        link_url: String::new(),
        timestamp,
        mimetype: String::new(),
        media_w: 0,
        media_h: 0,
        duration_sec: 0,
        status: 0,
        reactions: HashMap::new(),
        raw: None,
        poll_secret: String::new(),
        poll_votes: HashMap::new(),
    }
}

pub fn from_history(store: &mut Store, web: &wa::WebMessageInfo) -> Option<StoredMessage> {
    if web
        .message_stub_type
        .is_some_and(|s| s != wa::web_message_info::StubType::UNKNOWN)
        && web.message.as_option().is_none()
    {
        return stub_system(store, web);
    }
    let key = web.key.as_option()?;
    let chat = normalize_jid(key.remote_jid.as_deref()?);
    let from_me = key.from_me.unwrap_or(false);
    let participant = key.participant.as_deref().map(normalize_jid);
    let sender = participant.clone().unwrap_or_else(|| chat.clone());
    // History-synced messages carry their accumulated reactions inline.
    let mut reactions: HashMap<String, String> = HashMap::new();
    for r in &web.reactions {
        let Some(text) = r.text.as_deref().filter(|t| !t.is_empty()) else {
            continue;
        };
        let reactor = r
            .key
            .as_option()
            .and_then(|k| k.participant.as_deref().or(k.remote_jid.as_deref()))
            .map(normalize_jid)
            .unwrap_or_else(|| "?".to_string());
        reactions.insert(reactor, text.to_string());
    }
    let status = web.status.map(|s| s as u32).unwrap_or(0);
    let meta = LiveMeta {
        chat,
        sender,
        sender_alt: None,
        recipient_alt: None,
        id: key.id.as_deref()?,
        from_me,
        push_name: web.push_name.as_deref().unwrap_or(""),
        verified_name: None,
        timestamp: web.message_timestamp.unwrap_or(0) as i64,
    };
    normalize(store, &meta, web.message.as_option()?, &reactions, status)
}

pub fn normalize(
    store: &mut Store,
    meta: &LiveMeta,
    message: &wa::Message,
    reactions: &HashMap<String, String>,
    status: u32,
) -> Option<StoredMessage> {
    // LID addressing: the alt identity of the same peer collapses the
    // lid/pn versions of a chat into one.
    if let Some(alt) = &meta.sender_alt {
        learn_pair(store, &meta.sender, alt);
    }
    if let Some(alt) = &meta.recipient_alt {
        learn_pair(store, &meta.chat, alt);
    }

    let jid = store.canon_owned(&meta.chat);
    if !is_displayable_jid(&jid) || meta.id.is_empty() {
        return None;
    }

    let displayable = display_content(message);
    let content = displayable.unwrap_or(message);

    let sender_jid = store.canon_owned(&meta.sender);
    if !meta.from_me && !meta.push_name.is_empty() {
        store
            .push_names
            .insert(sender_jid.clone(), meta.push_name.to_string());
    }
    if !meta.from_me
        && let Some(verified) = meta.verified_name
    {
        store.record_verified_name(&sender_jid, verified);
    }
    let sender = if meta.from_me {
        String::new()
    } else {
        clean_text(
            store
                .contacts
                .get(&sender_jid)
                .or_else(|| {
                    store
                        .chats
                        .get(&sender_jid)
                        .filter(|c| !c.name.is_empty())
                        .map(|c| &c.name)
                })
                .or_else(|| store.push_names.get(&sender_jid))
                .or_else(|| store.verified_names.get(&sender_jid))
                .cloned()
                .unwrap_or_else(|| display_id(&sender_jid))
                .as_str(),
        )
    };

    let ctx = displayable.and_then(context_of);
    let forwarded = ctx.and_then(|c| c.is_forwarded).unwrap_or(false);

    // "@number" mentions list us explicitly; "@all"/"@everyone" arrives as
    // a group mention that targets every participant.
    let mentions_me = !meta.from_me
        && ctx
            .map(|c| {
                !c.group_mentions.is_empty()
                    || c.mentioned_jid.iter().any(|j| {
                        let canon = store.canon_owned(&normalize_jid(j));
                        store.self_jids.contains(&canon)
                    })
            })
            .unwrap_or(false);

    // A reply carries a copy of what it answers; enough of it to draw the
    // quoted strip without looking the original up.
    let (quote_id, quote_author, quote_text) = match ctx.and_then(|c| c.quoted_message.as_option())
    {
        Some(quoted) => (
            ctx.and_then(|c| c.stanza_id.clone()).unwrap_or_default(),
            ctx.and_then(|c| c.participant.as_deref())
                .map(|p| store.canon_owned(&normalize_jid(p)))
                .unwrap_or_default(),
            display_content_summary(quoted),
        ),
        None => Default::default(),
    };

    let mut stored = StoredMessage {
        id: meta.id.to_string(),
        jid,
        kind: MessageKind::Text,
        text: String::new(),
        from_me: meta.from_me,
        sender,
        sender_jid,
        forwarded,
        deleted: false,
        revoked: false,
        read_sent: false,
        listened: false,
        played_sent: false,
        gif: false,
        starred: false,
        pinned_until: 0,
        edited: false,
        edit_versions: Vec::new(),
        receipts: Default::default(),
        sticker: false,
        mentions: Vec::new(),
        mentions_me,
        quote_id,
        quote_jid: ctx
            .and_then(|c| c.remote_jid.as_deref())
            .map(normalize_jid)
            .filter(|remote| is_displayable_jid(remote))
            .map(|remote| store.canon_owned(&remote))
            .unwrap_or_default(),
        quote_author,
        quote_text,
        reply_selection: None,
        link_title: String::new(),
        link_desc: String::new(),
        link_url: String::new(),
        timestamp: meta.timestamp,
        mimetype: String::new(),
        media_w: 0,
        media_h: 0,
        duration_sec: 0,
        status: if meta.from_me { status.max(2) } else { 0 },
        reactions: reactions.clone(),
        raw: displayable.map(|_| Arc::new(message.clone())),
        poll_secret: poll_secret_of(message),
        poll_votes: HashMap::new(),
    };

    if displayable.is_none() {
        stored.text = t("compat.view_once");
        return Some(stored);
    }
    if let Some(card) = compatibility_card(content) {
        stored.text = card;
        return Some(stored);
    }
    if let Some(text) = &content.conversation {
        stored.text = text.to_string();
        return Some(stored);
    }
    if let Some(ext) = content.extended_text_message.as_option() {
        stored.text = ext.text.as_deref().unwrap_or("").to_string();
        stored.mentions = ctx
            .map(|c| c.mentioned_jid.iter().map(|j| j.to_string()).collect())
            .unwrap_or_default();
        let detected_url = crate::link_preview::first_url(&stored.text);
        let url = ext
            .matched_text
            .as_deref()
            .filter(|url| !url.is_empty())
            .unwrap_or(&detected_url);
        let link_title = clean_text(ext.title.as_deref().unwrap_or(""));
        let link_desc = clean_text(ext.description.as_deref().unwrap_or(""));
        let has_thumb = ext.jpeg_thumbnail.as_ref().is_some_and(|t| !t.is_empty())
            || ext
                .thumbnail_direct_path
                .as_ref()
                .is_some_and(|path| !path.is_empty());
        let host = url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("");
        let informative = has_thumb
            || (!link_title.is_empty() && link_title != host && !url.contains(&link_title))
            || (!link_desc.is_empty() && link_desc != url && link_desc != host);
        if informative && !url.is_empty() {
            stored.link_title = link_title;
            stored.link_desc = link_desc;
            stored.link_url = url.to_string();
        }
        return Some(stored);
    }
    if let Some(sticker) = content.sticker_message.as_option() {
        stored.kind = MessageKind::Image;
        stored.sticker = true;
        stored.media_w = sticker.width.unwrap_or(180);
        stored.media_h = sticker.height.unwrap_or(180);
        stored.mimetype = sticker
            .mimetype
            .clone()
            .unwrap_or_else(|| "image/webp".into());
        return Some(stored);
    }
    if let Some(v) = content.video_message.as_option() {
        stored.kind = MessageKind::Video;
        stored.text = v.caption.as_deref().unwrap_or("").to_string();
        stored.media_w = v.width.unwrap_or(0);
        stored.media_h = v.height.unwrap_or(0);
        stored.mimetype = v.mimetype.clone().unwrap_or_else(|| "video/mp4".into());
        stored.duration_sec = v.seconds.unwrap_or(0);
        stored.gif = v.gif_playback.unwrap_or(false);
        return Some(stored);
    }
    if let Some(img) = content.image_message.as_option() {
        stored.kind = MessageKind::Image;
        stored.text = img.caption.as_deref().unwrap_or("").to_string();
        stored.media_w = img.width.unwrap_or(0);
        stored.media_h = img.height.unwrap_or(0);
        stored.mimetype = img.mimetype.clone().unwrap_or_else(|| "image/jpeg".into());
        return Some(stored);
    }
    if let Some(doc) = content.document_message.as_option() {
        stored.kind = MessageKind::Doc;
        stored.text = clean_text(doc.file_name.as_deref().unwrap_or(&t("doc.fallback_name")));
        stored.mimetype = doc
            .mimetype
            .clone()
            .unwrap_or_else(|| "application/octet-stream".into());
        return Some(stored);
    }
    if let Some(audio) = content.audio_message.as_option() {
        let seconds = audio.seconds.unwrap_or(0);
        stored.kind = MessageKind::Audio;
        stored.text = format_duration(seconds);
        stored.mimetype = audio.mimetype.clone().unwrap_or_else(|| "audio/ogg".into());
        stored.duration_sec = seconds;
        return Some(stored);
    }
    if has_unsupported_content(content) {
        stored.text = t("compat.unsupported");
        stored.raw = None;
        return Some(stored);
    }
    None
}

// A status update (status@broadcast) as a StoredMessage keyed by author.
pub fn status_entry(store: &mut Store, inbound: &InboundMessage) -> Option<StoredMessage> {
    let info = &inbound.info;
    let author = store.canon_owned(&info.source.sender.to_non_ad_string());
    if author.is_empty() {
        return None;
    }
    if !info.push_name.is_empty() {
        store
            .contacts
            .insert(author.clone(), info.push_name.to_string());
    }
    let displayable = display_content(&inbound.message);
    let content = displayable.unwrap_or(&inbound.message);
    let (kind, text) = if displayable.is_none() {
        (MessageKind::Text, t("compat.view_once"))
    } else if let Some(text) = &content.conversation {
        (MessageKind::Text, text.to_string())
    } else if let Some(ext) = content.extended_text_message.as_option() {
        (
            MessageKind::Text,
            ext.text.as_deref().unwrap_or("").to_string(),
        )
    } else if let Some(img) = content.image_message.as_option() {
        (
            MessageKind::Image,
            img.caption.as_deref().unwrap_or("").to_string(),
        )
    } else {
        let v = content.video_message.as_option()?;
        // Rendered from the embedded jpeg thumbnail.
        (
            MessageKind::Image,
            v.caption.as_deref().unwrap_or("").to_string(),
        )
    };
    Some(StoredMessage {
        id: info.id.to_string(),
        jid: author.clone(),
        kind,
        text,
        from_me: info.source.is_from_me,
        sender: store
            .contacts
            .get(&author)
            .cloned()
            .unwrap_or_else(|| display_id(&author)),
        sender_jid: author,
        forwarded: false,
        deleted: false,
        revoked: false,
        read_sent: false,
        listened: false,
        played_sent: false,
        gif: false,
        starred: false,
        pinned_until: 0,
        edited: false,
        edit_versions: Vec::new(),
        receipts: Default::default(),
        sticker: false,
        mentions: Vec::new(),
        mentions_me: false,
        quote_id: String::new(),
        quote_author: String::new(),
        quote_text: String::new(),
        reply_selection: None,
        quote_jid: String::new(),
        link_title: String::new(),
        link_desc: String::new(),
        link_url: String::new(),
        timestamp: info.timestamp.as_secs(),
        mimetype: String::new(),
        media_w: 0,
        media_h: 0,
        duration_sec: 0,
        status: 0,
        reactions: HashMap::new(),
        raw: displayable.map(|_| inbound.message.clone()),
        poll_secret: String::new(),
        poll_votes: HashMap::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{LOCALE_TEST_LOCK, Locale, set_locale};

    fn map(message: wa::Message) -> Option<StoredMessage> {
        normalize(
            &mut Store::default(),
            &LiveMeta {
                chat: "123@s.whatsapp.net".into(),
                sender: "123@s.whatsapp.net".into(),
                sender_alt: None,
                recipient_alt: None,
                id: "m1",
                from_me: false,
                push_name: "Alice",
                verified_name: None,
                timestamp: 1234,
            },
            &message,
            &HashMap::new(),
            5,
        )
    }

    // A `Message` written out by hand, so the test does not depend on the
    // encoder agreeing with itself: audioStickerMessage (134) wraps a
    // message whose stickerMessage (26) carries audioMessage (26) with a
    // duration (5) of 3 seconds.
    const STICKER_WITH_SOUND: &[u8] = &[
        0xb2, 0x08, 0x0a, // Message.audioStickerMessage
        0x0a, 0x08, // FutureProofMessage.message
        0xd2, 0x01, 0x05, // Message.stickerMessage
        0xd2, 0x01, 0x02, // StickerMessage.audioMessage
        0x28, 0x03, // AudioMessage.seconds
    ];

    #[test]
    fn a_sticker_with_sound_shows_its_sticker() {
        use whatsapp_rust::waproto::protobuf::Message as _;
        let message = wa::Message::decode_from_slice(STICKER_WITH_SOUND).unwrap();
        let sticker = display_content(&message)
            .and_then(|content| content.sticker_message.as_option())
            .expect("the sticker inside the wrapper");
        assert_eq!(
            match &sticker.audio {
                Some(wa::message::sticker_message::Audio::AudioMessage(audio)) => audio.seconds,
                _ => None,
            },
            Some(3)
        );
        let sound = sticker_sound(&message).expect("the sound inside the sticker");
        assert_eq!(sound.audio_message.as_option().unwrap().seconds, Some(3));
        assert!(unwrap_sound_sticker(&message).sticker_message.is_set());
        let stored = map(message).unwrap();
        assert!(stored.sticker);
    }

    #[test]
    fn audio_document_keeps_protocol_kind_filename_and_unlistened_state() {
        let message = map(pb!(wa::Message {
            document_message: pb!(wa::message::DocumentMessage {
                file_name: Some("original.opus".into()),
                mimetype: Some("audio/ogg".into()),
                file_length: Some(204 * 1024),
            })
            .into(),
        }))
        .unwrap();
        assert!(message.kind == MessageKind::Doc);
        assert_eq!(message.text, "original.opus");
        assert_eq!(message.audio_format(None), "OPUS");
        assert!(!message.listened);
        assert!(!message.is_voice_message());
    }

    fn invented_reply_messages() -> Vec<wa::Message> {
        use wa::message::*;
        vec![
            pb!(wa::Message {
                buttons_message: Some(pb!(ButtonsMessage {
                    content_text: Some("Choose a delivery window".into()),
                    buttons: vec![pb!(buttons_message::Button {
                        button_id: Some("opaque: morning ".into()),
                        button_text: Some(pb!(buttons_message::button::ButtonText {
                            display_text: Some("Morning".into()),
                        }))
                        .into(),
                        r#type: Some(buttons_message::button::Type::Response),
                    })],
                }))
                .into(),
            }),
            pb!(wa::Message {
                list_message: Some(pb!(ListMessage {
                    title: Some("Delivery".into()),
                    list_type: Some(list_message::ListType::SingleSelect),
                    sections: vec![pb!(list_message::Section {
                        rows: vec![pb!(list_message::Row {
                            title: Some("Morning".into()),
                            row_id: Some("opaque: morning ".into()),
                        })],
                    })],
                }))
                .into(),
            }),
            pb!(wa::Message {
                template_message: Some(pb!(TemplateMessage {
                    hydrated_template: Some(pb!(template_message::HydratedFourRowTemplate {
                        hydrated_content_text: Some("Delivery".into()),
                        hydrated_buttons: vec![pb!(wa::HydratedTemplateButton {
                            index: Some(7),
                            hydrated_button: Some(
                                wa::hydrated_template_button::HydratedButton::QuickReplyButton(
                                    Box::new(pb!(
                                        wa::hydrated_template_button::HydratedQuickReplyButton {
                                            display_text: Some("Morning".into()),
                                            id: Some("opaque: morning ".into()),
                                        }
                                    ),),
                                ),
                            ),
                        })],
                    }))
                    .into(),
                }))
                .into(),
            }),
            native_reply(
                "quick_reply",
                r#"{"display_text":"Morning","id":"opaque: morning "}"#,
            ),
            native_reply(
                "single_select",
                r#"{"sections":[{"rows":[{"title":"Morning","id":"opaque: morning "}]}]}"#,
            ),
        ]
    }

    fn native_reply(name: &str, params: &str) -> wa::Message {
        use wa::message::interactive_message as im;
        pb!(wa::Message {
            interactive_message: Some(pb!(wa::message::InteractiveMessage {
                interactive_message: Some(im::InteractiveMessage::NativeFlowMessage(Box::new(
                    pb!(im::NativeFlowMessage {
                        buttons: vec![pb!(im::native_flow_message::NativeFlowButton {
                            name: Some(name.into()),
                            button_params_json: Some(params.into()),
                        })],
                    }),
                ))),
            }))
            .into(),
        })
    }

    #[test]
    fn reply_summaries_only_include_the_original_message_and_response() {
        for raw in invented_reply_messages() {
            let stored = map(raw.clone()).unwrap();
            let card = special_card(&stored);
            assert_eq!(quoted_summary(&raw), card.body);
            assert!(!quoted_summary(&raw).contains("Morning"));
            let response = reply_response(&stored, 0).unwrap();
            assert_eq!(quoted_summary(&response), "Morning");
            assert!(special_card(&map(response).unwrap()).title.is_empty());
        }
    }

    #[test]
    fn reply_options_map_and_build_typed_responses() {
        use whatsapp_rust::waproto::protobuf::Message as _;
        for (i, raw) in invented_reply_messages().into_iter().enumerate() {
            let stored = map(raw).unwrap();
            assert_eq!(special_card(&stored).options, ["Morning"]);
            let response = reply_response(&stored, 0).unwrap();
            assert!(response.conversation.is_none());
            assert!(reply_response(&stored, 1).is_none());
            let ctx = context_of(&response).unwrap();
            assert_eq!(ctx.stanza_id.as_deref(), Some("m1"));
            assert_eq!(ctx.participant.as_deref(), Some("123@s.whatsapp.net"));
            assert!(ctx.quoted_message.is_set());
            match i {
                0 => assert_eq!(
                    response
                        .buttons_response_message
                        .selected_button_id
                        .as_deref(),
                    Some("opaque: morning ")
                ),
                1 => assert_eq!(
                    response
                        .list_response_message
                        .single_select_reply
                        .selected_row_id
                        .as_deref(),
                    Some("opaque: morning ")
                ),
                2 => {
                    assert_eq!(
                        response
                            .template_button_reply_message
                            .selected_id
                            .as_deref(),
                        Some("opaque: morning ")
                    );
                    assert_eq!(
                        response.template_button_reply_message.selected_index,
                        Some(7)
                    );
                }
                _ => {
                    use wa::message::interactive_response_message::InteractiveResponseMessage;
                    let Some(InteractiveResponseMessage::NativeFlowResponseMessage(flow)) =
                        &response
                            .interactive_response_message
                            .interactive_response_message
                    else {
                        panic!("wrong response type")
                    };
                    assert_eq!(
                        flow.name.as_deref(),
                        Some(if i == 3 {
                            "quick_reply"
                        } else {
                            "single_select"
                        })
                    );
                    let params: serde_json::Value =
                        serde_json::from_str(flow.params_json.as_deref().unwrap()).unwrap();
                    assert_eq!(params["id"], "opaque: morning ");
                }
            }
            let decoded = wa::Message::decode_from_slice(&response.encode_to_vec()).unwrap();
            let mut echoed = map(decoded).unwrap();
            assert!(reply_selection(&stored, &echoed).is_none());
            echoed.from_me = true;
            assert_eq!(reply_selection(&stored, &echoed), Some(0));
            let mut unrelated = stored.clone();
            unrelated.id = "different-question".into();
            assert!(reply_selection(&unrelated, &echoed).is_none());
            unrelated = stored.clone();
            unrelated.jid = "different-chat@g.us".into();
            assert!(reply_selection(&unrelated, &echoed).is_none());
            assert_eq!(special_card(&echoed).kind, "reply-response");
            assert_eq!(special_card(&echoed).body, "Morning");
            let mut own = stored.clone();
            own.from_me = true;
            assert!(reply_response(&own, 0).is_none());
            own.from_me = false;
            own.deleted = true;
            assert!(reply_response(&own, 0).is_none());
        }
    }

    #[test]
    fn hydrated_format_filters_external_actions_and_preserves_reply_index() {
        use wa::hydrated_template_button::{HydratedButton, HydratedCallButton};
        use wa::message::template_message::Format;
        let mut raw = invented_reply_messages().remove(2);
        let mut template = raw
            .template_message
            .hydrated_template
            .as_option()
            .unwrap()
            .clone();
        template.hydrated_buttons.insert(
            0,
            pb!(wa::HydratedTemplateButton {
                hydrated_button: Some(HydratedButton::CallButton(Box::new(pb!(
                    HydratedCallButton {
                        display_text: Some("Call the fictional shop".into()),
                    }
                )))),
            }),
        );
        raw.template_message = Some(pb!(wa::message::TemplateMessage {
            format: Some(Format::HydratedFourRowTemplate(Box::new(template))),
        }))
        .into();
        let stored = map(raw).unwrap();
        assert_eq!(special_card(&stored).options, ["Morning"]);
        assert_eq!(
            reply_response(&stored, 0)
                .unwrap()
                .template_button_reply_message
                .selected_index,
            Some(7)
        );
        assert!(reply_response(&stored, 1).is_none());
    }

    #[test]
    fn reply_options_reject_unsafe_malformed_and_private_content() {
        for (name, params) in [
            ("cta_url", r#"{"display_text":"Open","id":"unsafe"}"#),
            ("cta_call", "{}"),
            ("quick_reply", "not json"),
            ("quick_reply", r#"{"display_text":"Missing ID"}"#),
            ("single_select", r#"{"sections":false}"#),
        ] {
            let stored = map(native_reply(name, params)).unwrap();
            assert!(special_card(&stored).options.is_empty());
            assert!(reply_response(&stored, 0).is_none());
        }
        for raw in invented_reply_messages() {
            for version in 0..3 {
                let wrapped = Some(pb!(wa::message::FutureProofMessage {
                    message: Some(raw.clone()).into(),
                }))
                .into();
                let mut private = wa::Message::default();
                match version {
                    0 => private.view_once_message = wrapped,
                    1 => private.view_once_message_v2 = wrapped,
                    _ => private.view_once_message_v2_extension = wrapped,
                }
                let stored = map(private).unwrap();
                assert_eq!(special_card(&stored).kind, "view-once");
                assert!(reply_response(&stored, 0).is_none());
            }
        }
        let oversized = native_reply("quick_reply", &" ".repeat(65537));
        assert!(reply_response(&map(oversized).unwrap(), 0).is_none());
    }

    #[test]
    fn live_verified_name_is_recorded_and_never_replaces_a_contact() {
        let message = pb!(wa::Message {
            conversation: Some("oi".into()),
        });
        let live = |verified: Option<&'static str>| LiveMeta {
            chat: "5511900000000@s.whatsapp.net".into(),
            sender: "5511900000000@s.whatsapp.net".into(),
            sender_alt: None,
            recipient_alt: None,
            id: "m2",
            from_me: false,
            push_name: "",
            verified_name: verified,
            timestamp: 1234,
        };

        let mut store = Store::default();
        let m = normalize(
            &mut store,
            &live(Some("Mercado Livre")),
            &message,
            &HashMap::new(),
            0,
        )
        .unwrap();
        assert_eq!(m.sender, "Mercado Livre");
        assert_eq!(
            store.verified_names["5511900000000@s.whatsapp.net"],
            "Mercado Livre"
        );

        let mut saved = Store::default();
        saved.upsert_contact("5511900000000@s.whatsapp.net", Some("Mãe"), None);
        let m = normalize(
            &mut saved,
            &live(Some("Mercado Livre")),
            &message,
            &HashMap::new(),
            0,
        )
        .unwrap();
        assert_eq!(m.sender, "Mãe");
    }

    #[test]
    fn text_metadata_and_empty_messages() {
        assert!(map(wa::Message::default()).is_none());
        let m = map(pb!(wa::Message {
            conversation: Some("hello".into()),
        }))
        .unwrap();
        assert_eq!(m.text, "hello");
        assert_eq!(m.jid, "123@s.whatsapp.net");
        assert_eq!(m.id, "m1");
        assert_eq!(m.timestamp, 1234);
        assert_eq!(m.status, 0);
        assert!(matches!(m.kind, MessageKind::Text));
        assert!(m.raw.is_some());
    }

    #[test]
    fn live_mapping_preserves_unicode_text_and_captions() {
        let sequences = ["❤", "❤︎", "❤️", "1️⃣", "🇧🇷", "👍🏽", "👩🏽‍🤝‍👨🏻"];
        for sequence in sequences {
            let conversation = map(pb!(wa::Message {
                conversation: Some(sequence.into())
            }))
            .unwrap();
            assert_eq!(conversation.text, sequence);
            let extended = map(pb!(wa::Message {
                extended_text_message: Some(pb!(wa::message::ExtendedTextMessage {
                    text: Some(sequence.into())
                }))
                .into(),
            }))
            .unwrap();
            assert_eq!(extended.text, sequence);
            let image = map(pb!(wa::Message {
                image_message: Some(pb!(wa::message::ImageMessage {
                    caption: Some(sequence.into())
                }))
                .into(),
            }))
            .unwrap();
            assert_eq!(image.text, sequence);
            let video = map(pb!(wa::Message {
                video_message: Some(pb!(wa::message::VideoMessage {
                    caption: Some(sequence.into())
                }))
                .into(),
            }))
            .unwrap();
            assert_eq!(video.text, sequence);
        }
    }

    #[test]
    fn media_fields_and_defaults() {
        let image = map(pb!(wa::Message {
            image_message: Some(pb!(wa::message::ImageMessage {
                caption: Some("caption".into()),
                width: Some(640),
                height: Some(480),
                mimetype: Some("image/png".into()),
            }))
            .into(),
        }))
        .unwrap();
        assert!(matches!(image.kind, MessageKind::Image));
        assert_eq!((image.media_w, image.media_h), (640, 480));
        assert_eq!(image.text, "caption");
        assert_eq!(image.mimetype, "image/png");
        let audio = map(pb!(wa::Message {
            audio_message: Some(pb!(wa::message::AudioMessage { seconds: Some(65) })).into(),
        }))
        .unwrap();
        assert!(matches!(audio.kind, MessageKind::Audio));
        assert_eq!(audio.duration_sec, 65);
        let video = map(pb!(wa::Message {
            video_message: Some(pb!(wa::message::VideoMessage {
                gif_playback: Some(true),
                seconds: Some(9),
            }))
            .into(),
        }))
        .unwrap();
        assert!(matches!(video.kind, MessageKind::Video));
        assert!(video.gif);
        assert_eq!(video.duration_sec, 9);
        let sticker = map(pb!(wa::Message {
            sticker_message: Some(wa::message::StickerMessage::default()).into(),
        }))
        .unwrap();
        assert!(sticker.sticker);
        assert!(matches!(sticker.kind, MessageKind::Image));
        let doc = map(pb!(wa::Message {
            document_message: Some(pb!(wa::message::DocumentMessage {
                file_name: Some("report.pdf".into()),
                title: Some("ignored".into()),
            }))
            .into(),
        }))
        .unwrap();
        assert!(matches!(doc.kind, MessageKind::Doc));
        assert_eq!(doc.text, "report.pdf");
    }

    #[test]
    fn extended_text_context_and_link_preview() {
        let m = map(pb!(wa::Message {
            extended_text_message: Some(pb!(wa::message::ExtendedTextMessage {
                text: Some("link".into()),
                title: Some("title".into()),
                description: Some("description".into()),
                matched_text: Some("https://example.com".into()),
                context_info: Some(pb!(wa::ContextInfo {
                    is_forwarded: Some(true),
                    stanza_id: Some("quoted".into()),
                    mentioned_jid: vec!["456@s.whatsapp.net".into()],
                }))
                .into(),
            }))
            .into(),
        }))
        .unwrap();
        assert!(m.forwarded);
        assert_eq!(m.quote_id, "");
        assert_eq!(m.mentions, vec!["456@s.whatsapp.net"]);
        assert_eq!(m.link_title, "title");
        assert_eq!(m.link_desc, "description");
        assert_eq!(m.link_url, "https://example.com");
    }

    #[test]
    fn protocol_reaction_and_unknown_payloads_are_not_bubbles() {
        assert!(
            map(pb!(wa::Message {
                reaction_message: Some(wa::message::ReactionMessage::default()).into(),
            }))
            .is_none()
        );
        assert!(
            map(pb!(wa::Message {
                protocol_message: Some(wa::message::ProtocolMessage::default()).into(),
            }))
            .is_none()
        );
    }

    #[test]
    fn history_requires_key_id_and_message() {
        let mut store = Store::default();
        assert!(from_history(&mut store, &wa::WebMessageInfo::default()).is_none());
        let mut web = pb!(wa::WebMessageInfo {
            key: Some(pb!(wa::MessageKey {
                id: Some("history".into()),
                remote_jid: Some("123@s.whatsapp.net".into()),
                from_me: Some(true),
            }))
            .into(),
            message: Some(pb!(wa::Message {
                conversation: Some("old".into()),
            }))
            .into(),
            message_timestamp: Some(99),
            starred: Some(true),
        });
        let m = from_history(&mut store, &web).unwrap();
        assert_eq!(m.timestamp, 99);
        assert_eq!(m.status, 2);
        assert!(m.from_me);
        assert!(!m.starred);
        web.key = Some(wa::MessageKey::default()).into();
        assert!(from_history(&mut store, &web).is_none());
    }

    #[test]
    fn history_preserves_unicode_body_and_reactions() {
        let sequence = "👩🏽‍🤝‍👨🏻";
        let web = pb!(wa::WebMessageInfo {
            key: Some(
                pb!(wa::MessageKey {
                    id: Some("unicode".into()),
                    remote_jid: Some("123@s.whatsapp.net".into())
                })
                .into()
            ),
            message: Some(
                pb!(wa::Message {
                    conversation: Some(sequence.into())
                })
                .into()
            ),
            message_timestamp: Some(1),
            reactions: vec![pb!(wa::Reaction {
                key: Some(
                    pb!(wa::MessageKey {
                        id: Some("reaction".into()),
                        remote_jid: Some("456@s.whatsapp.net".into())
                    })
                    .into()
                ),
                text: Some(sequence.into()),
            })],
            ..Default::default()
        });
        let message = from_history(&mut Store::default(), &web).unwrap();
        assert_eq!(message.text, sequence);
        assert_eq!(message.reactions["456@s.whatsapp.net"], sequence);
    }

    #[test]
    fn history_normalizes_device_jids_and_defaults_timestamp() {
        let web = pb!(wa::WebMessageInfo {
            key: Some(pb!(wa::MessageKey {
                remote_jid: Some("123:7@s.whatsapp.net".into()),
                id: Some("device".into()),
            }))
            .into(),
            message: Some(pb!(wa::Message {
                conversation: Some("body".into()),
            }))
            .into(),
        });
        let m = from_history(&mut Store::default(), &web).unwrap();
        assert_eq!(m.jid, "123@s.whatsapp.net");
        assert_eq!(m.timestamp, 0);
        assert_eq!(m.status, 0);
        let mut invalid = web.clone();
        invalid.key = Some(pb!(wa::MessageKey {
            remote_jid: Some("123@s.whatsapp.net".into()),
            id: Some(String::new()),
        }))
        .into();
        assert!(from_history(&mut Store::default(), &invalid).is_none());
    }

    #[test]
    fn system_defaults_and_duration_units() {
        let _lock = LOCALE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous = crate::i18n::current_locale();
        struct Restore(Locale);
        impl Drop for Restore {
            fn drop(&mut self) {
                set_locale(self.0);
            }
        }
        let _restore = Restore(previous);
        set_locale(Locale::En);
        let m = system_message("chat", "notice", -1, "notice text".into());
        assert!(matches!(m.kind, MessageKind::System));
        assert_eq!(m.timestamp, -1);
        assert!(m.raw.is_none());
        assert!(!m.from_me);
        assert!(!m.deleted);
        assert_eq!(ephemeral_label(120), "2 minutes");
        assert_eq!(ephemeral_label(7200), "2 hours");
        assert_eq!(ephemeral_label(172800), "2 days");
        assert_eq!(ephemeral_label(61), "1 minute");
        assert_eq!(join_names(&[]), "");
        assert_eq!(join_names(&["A".into()]), "A");
        assert_eq!(join_names(&["A".into(), "B".into()]), "A and B");
    }
}
