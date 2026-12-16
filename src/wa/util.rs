// Small helpers shared by the executor and the pump.
use super::*;
use whatsapp_rust::{ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType};

// Channel metadata carries a server path ("/v/..."), not a whole address.
pub(super) fn picture_link(path: &str) -> String {
    if path.starts_with('/') {
        format!("https://pps.whatsapp.net{path}")
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod picture_tests {
    #[test]
    fn a_channel_picture_path_becomes_a_link() {
        assert_eq!(
            super::picture_link("/v/t61/pic.jpg?x=1"),
            "https://pps.whatsapp.net/v/t61/pic.jpg?x=1"
        );
        assert_eq!(super::picture_link("https://a.b/c"), "https://a.b/c");
    }
}

// Where a jid's full-size picture can be fetched from. Channels answer
// through their metadata, groups through the group picture query when
// the contact query has nothing, people through the contact query.
// Ok(None) means "no picture"; Err means "ask again later".
pub(super) async fn picture_url(
    client: &Arc<Client>,
    jid: &whatsapp_rust::Jid,
) -> Result<Option<String>, ()> {
    if jid.to_string().ends_with("@newsletter") {
        return match client.newsletter().get_metadata(jid).await {
            Ok(meta) => Ok(meta
                .picture_url
                .as_deref()
                .or(meta.preview_url.as_deref())
                .map(picture_link)),
            Err(_) => Err(()),
        };
    }
    let is_group = jid.to_string().ends_with("@g.us");
    let request =
        ProfilePictureRequest::new(ProfilePictureTarget::Contact(jid), ProfilePictureType::Full);
    match client
        .pictures()
        .lookup(request)
        .await
        .map(|found| found.into_found())
    {
        Ok(Some(pic)) => return Ok(Some(pic.url)),
        Ok(None) if !is_group => return Ok(None),
        Err(_) if !is_group => return Err(()),
        _ => {}
    }
    use whatsapp_rust::PictureType;
    match client
        .groups()
        .get_profile_pictures(vec![jid.clone()], PictureType::Image)
        .await
    {
        Ok(list) => Ok(list.into_iter().next().and_then(|p| p.url)),
        Err(_) => Err(()),
    }
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// Small jpeg preview embedded in outgoing image messages.
pub(super) fn make_jpeg_thumb(data: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(data).ok()?;
    let small = img
        .resize(72, 72, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut out = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut out);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 70)
        .encode_image(&small)
        .ok()?;
    Some(out)
}

// A view-once wrapper around any content message.
pub(super) fn wrap_view_once(inner: wa::Message) -> wa::Message {
    use whatsapp_rust::waproto::protobuf::MessageField;
    let wrapper = pb!(wa::message::FutureProofMessage {
        message: MessageField::some(inner),
    });
    pb!(wa::Message {
        view_once_message_v2: MessageField::some(wrapper),
    })
}

pub(super) fn format_pair_code(code: &str) -> String {
    if code.len() == 8 {
        format!("{}-{}", &code[..4], &code[4..])
    } else {
        code.to_string()
    }
}

// The newest message a synced "delete chat" / "clear chat" covers, in unix
// seconds. WhatsApp sends seconds; a millisecond value is scaled down.
pub(super) fn range_cutoff(last: Option<i64>, last_system: Option<i64>) -> Option<i64> {
    let newest = last
        .into_iter()
        .chain(last_system)
        .filter(|t| *t > 0)
        .max()?;
    Some(if newest > 100_000_000_000 {
        newest / 1000
    } else {
        newest
    })
}

// What a delete or clear from here covers, so a later replay of it on
// another device keeps the messages that came after.
pub(super) fn cleared_range(
    newest: i64,
) -> Option<whatsapp_rust::features::SyncActionMessageRange> {
    (newest > 0).then(|| {
        pb!(whatsapp_rust::features::SyncActionMessageRange {
            last_message_timestamp: Some(newest),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_cutoff_takes_the_newest_timestamp_in_seconds() {
        assert_eq!(range_cutoff(None, None), None);
        assert_eq!(range_cutoff(Some(0), None), None);
        assert_eq!(range_cutoff(Some(1_700_000_000), None), Some(1_700_000_000));
        assert_eq!(
            range_cutoff(Some(1_700_000_000), Some(1_700_000_500)),
            Some(1_700_000_500)
        );
        assert_eq!(
            range_cutoff(Some(1_700_000_000_123), None),
            Some(1_700_000_000)
        );
    }

    #[test]
    fn pairing_code_only_formats_eight_bytes() {
        assert_eq!(format_pair_code("12345678"), "1234-5678");
        assert_eq!(format_pair_code(""), "");
        assert_eq!(format_pair_code("1234567"), "1234567");
        assert_eq!(format_pair_code("123456789"), "123456789");
    }

    #[test]
    fn view_once_wrapper_preserves_inner_content() {
        let wrapped = wrap_view_once(pb!(wa::Message {
            conversation: Some("secret".into()),
        }));
        assert!(wrapped.conversation.is_none());
        let inner = wrapped
            .view_once_message_v2
            .as_option()
            .unwrap()
            .message
            .as_option()
            .unwrap();
        assert_eq!(inner.conversation.as_deref(), Some("secret"));
    }

    #[test]
    fn thumbnail_rejects_invalid_images() {
        assert!(make_jpeg_thumb(&[]).is_none());
        assert!(make_jpeg_thumb(b"not an image").is_none());
    }
}
