// Toolkit-neutral copy of the invented chat list that `demo/data.rs` shows
// (same ids, names, previews, flags and row order). Nothing here is real.
//
// NOTE: the Slint demo shows these rows in this fixed vector order, NOT through
// `Store::sorted_chats` (Design Crit is "Yesterday" yet sits above Theo at
// 09:38). `demo_chat_items` reproduces that order and the labels verbatim;
// `demo_chats` gives synthetic `ChatMeta` whose timestamps strictly decrease
// along the same order, so sorting them yields the same ids.
use super::chat_list::{ChatListItem, color_idx_of, initial_of};
use super::i18n::tr;
use crate::store::ChatMeta;

// Time column of a demo row: a clock reading stays literal, a day name is a
// catalog key so each locale renders its own word (no PT text in Rust).
#[derive(Clone, Copy)]
enum DemoTime {
    Clock(&'static str),
    Yesterday,
    Day(DayKey),
}

#[derive(Clone, Copy)]
enum DayKey {
    Monday,
    Friday,
    Saturday,
    Sunday,
}

struct Row {
    id: &'static str,
    name: (&'static str, &'static str),
    preview: (&'static str, &'static str),
    time: DemoTime,
    unread: u32,
    pinned: bool,
    muted: bool,
    mentioned: bool,
    ticks: &'static str,
    blue: bool,
    draft: bool,
    typing: bool,
    // Header subtitle from the Slint fixture; empty where it defines none.
    status: (&'static str, &'static str),
}

const fn row(
    id: &'static str,
    name: (&'static str, &'static str),
    preview: (&'static str, &'static str),
    time: DemoTime,
) -> Row {
    Row {
        id,
        name,
        preview,
        time,
        unread: 0,
        pinned: false,
        muted: false,
        mentioned: false,
        ticks: "",
        blue: false,
        draft: false,
        typing: false,
        status: ("", ""),
    }
}

const fn same(s: &'static str) -> (&'static str, &'static str) {
    (s, s)
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            pinned: true,
            ticks: "✓✓",
            blue: true,
            ..row(
                "demo-helena",
                same("Helena Park"),
                ("Sounds perfect, see you there!", "Combinado, te vejo lá!"),
                DemoTime::Clock("09:41"),
            )
        },
        Row {
            pinned: true,
            unread: 3,
            status: (
                "Helena, Theo, Nina, Ivy, You",
                "Helena, Theo, Nina, Ivy, Você",
            ),
            ..row(
                "demo-group-hikers",
                same("Sunday Hikers"),
                (
                    "Nina: Who is bringing the thermos?",
                    "Nina: Quem leva a garrafa térmica?",
                ),
                DemoTime::Clock("09:12"),
            )
        },
        Row {
            pinned: true,
            muted: true,
            ..row(
                "demo-group-family",
                ("Family 🏡", "Família 🏡"),
                ("Mom: Dinner is at 8", "Mãe: O jantar é às 20h"),
                DemoTime::Clock("08:30"),
            )
        },
        Row {
            unread: 2,
            mentioned: true,
            ..row(
                "demo-group-design",
                same("Design Crit"),
                (
                    "Theo: @you can you review the mocks?",
                    "Theo: @você pode revisar os layouts?",
                ),
                DemoTime::Yesterday,
            )
        },
        Row {
            typing: true,
            ..row(
                "demo-theo",
                same("Theo Marques"),
                ("", ""),
                DemoTime::Clock("09:38"),
            )
        },
        Row {
            ticks: "✓✓",
            ..row(
                "demo-nina",
                same("Nina Okafor"),
                ("🎙 Voice message (0:23)", "🎙 Mensagem de voz (0:23)"),
                DemoTime::Yesterday,
            )
        },
        Row {
            unread: 1,
            ..row(
                "demo-omar",
                same("Omar Haddad"),
                ("📷 Photo", "📷 Foto"),
                DemoTime::Yesterday,
            )
        },
        Row {
            draft: true,
            ..row(
                "demo-ivy",
                same("Ivy Lindqvist"),
                ("Let me check and get back", "Vou ver e te respondo"),
                DemoTime::Day(DayKey::Monday),
            )
        },
        Row {
            ticks: "✓",
            ..row(
                "demo-raul",
                same("Raul Tanaka"),
                ("The invoice is attached 📄", "Segue a fatura em anexo 📄"),
                DemoTime::Day(DayKey::Monday),
            )
        },
        Row {
            muted: true,
            ..row(
                "demo-group-book",
                same("Book Club 📚"),
                (
                    "Sofia: Chapter 7 was wild",
                    "Sofia: O capítulo 7 foi demais",
                ),
                DemoTime::Day(DayKey::Sunday),
            )
        },
        row(
            "demo-sofia",
            same("Sofia Bellini"),
            (
                "Thanks again for the recipe!",
                "Obrigada de novo pela receita!",
            ),
            DemoTime::Day(DayKey::Saturday),
        ),
        row(
            "demo-group-trip",
            same("Lisbon Trip ✈️"),
            ("Ivy: Booked the apartment", "Ivy: Reservei o apartamento"),
            DemoTime::Day(DayKey::Friday),
        ),
    ]
}

fn pick(pair: (&'static str, &'static str), en: bool) -> &'static str {
    if en { pair.0 } else { pair.1 }
}

// Resolves a row's time column through the active locale catalog.
fn time_label(time: DemoTime) -> String {
    match time {
        DemoTime::Clock(clock) => clock.to_string(),
        DemoTime::Yesterday => tr("day.yesterday"),
        DemoTime::Day(day) => tr(match day {
            DayKey::Monday => "day.monday",
            DayKey::Friday => "day.friday",
            DayKey::Saturday => "day.saturday",
            DayKey::Sunday => "day.sunday",
        }),
    }
}

// The rows exactly as the Slint demo shows them, in display order.
pub fn demo_chat_items(en: bool) -> Vec<ChatListItem> {
    rows()
        .into_iter()
        .map(|r| {
            let title = pick(r.name, en).to_string();
            let is_group = r.id.starts_with("demo-group-");
            let status = if r.id == "demo-helena" {
                tr("presence.online")
            } else {
                pick(r.status, en).to_string()
            };
            let preview = if r.typing {
                tr("presence.typing")
            } else if r.draft {
                format!("{} {}", tr("preview.draft"), pick(r.preview, en))
            } else {
                pick(r.preview, en).replace('\n', " ")
            };
            ChatListItem {
                id: r.id.to_string(),
                avatar_initial: initial_of(&title),
                color_idx: color_idx_of(r.id),
                title,
                preview,
                time_label: time_label(r.time),
                unread: r.unread,
                mentioned: r.mentioned,
                pinned: r.pinned,
                muted: r.muted,
                typing: r.typing,
                draft: r.draft,
                ticks: r.ticks.to_string(),
                ticks_blue: r.blue,
                is_group,
                callable: !is_group,
                status,
                // The Slint demo defines no archived or favorite row: all false.
                archived: false,
                favorite: false,
            }
        })
        .collect()
}

// Display-order ids of the demo list; what both toolkits must agree on.
pub fn demo_chat_ids() -> Vec<String> {
    rows().into_iter().map(|r| r.id.to_string()).collect()
}

// Synthetic metas: pins descend (3, 2, 1) and timestamps strictly descend along
// the display order, so `sort_chats` reproduces `demo_chat_ids`.
pub fn demo_chats(en: bool) -> Vec<ChatMeta> {
    demo_chats_at(crate::store::now_secs(), en)
}

pub fn demo_chats_at(now: i64, en: bool) -> Vec<ChatMeta> {
    let all = rows();
    let total = all.len() as i64;
    all.into_iter()
        .enumerate()
        .map(|(i, r)| {
            let i = i as i64;
            ChatMeta {
                jid: r.id.to_string(),
                name: pick(r.name, en).to_string(),
                preview: pick(r.preview, en).to_string(),
                timestamp: now - i * 60,
                unread: r.unread,
                mentioned: r.mentioned,
                pinned: if r.pinned { total - i } else { 0 },
                muted: if r.muted { -1 } else { 0 },
                ..Default::default()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::chat_list::{chat_ids, chat_list, sort_chats};

    #[test]
    fn ids_are_unique_and_complete() {
        let ids = demo_chat_ids();
        assert_eq!(ids.len(), 12);
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
        assert_eq!(ids[0], "demo-helena");
        assert_eq!(ids[11], "demo-group-trip");
    }

    #[test]
    fn sorting_metas_reproduces_display_order() {
        let metas = demo_chats_at(1_800_000_000, true);
        let refs: Vec<&ChatMeta> = metas.iter().rev().collect();
        let sorted: Vec<String> = sort_chats(&refs).iter().map(|m| m.jid.clone()).collect();
        assert_eq!(sorted, demo_chat_ids());
        let items = chat_list(&refs, 1_800_000_000, true);
        assert_eq!(chat_ids(&items), demo_chat_ids());
    }

    #[test]
    fn items_follow_the_same_order_and_flags() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let items = demo_chat_items(true);

        assert_eq!(chat_ids(&items), demo_chat_ids());
        let by = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert!(by("demo-helena").pinned && by("demo-helena").ticks_blue);
        assert_eq!(by("demo-group-hikers").unread, 3);
        assert!(by("demo-group-design").mentioned);
        assert_eq!(by("demo-theo").preview, "typing...");
        assert_eq!(by("demo-ivy").preview, "Draft: Let me check and get back");
        assert_eq!(by("demo-group-family").avatar_initial, "F");
        assert!(items.iter().all(|i| i.color_idx < 8));
    }

    #[test]
    fn portuguese_fixture_uses_catalog_labels() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::Pt);
        let items = demo_chat_items(false);
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let by = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(by("demo-theo").preview, "digitando...");
        assert_eq!(by("demo-group-family").title, "Família 🏡");
        assert_eq!(by("demo-group-family").avatar_initial, "F");
    }
}

// Demo state that the user can change: the selected chat and the chats
// already read. Starts on the same chat the Slint demo opens.
#[derive(Clone)]
struct DemoState {
    selected: String,
    read: Vec<String>,
}

impl Default for DemoState {
    fn default() -> Self {
        Self {
            selected: "demo-helena".into(),
            read: Vec::new(),
        }
    }
}

pub fn demo_snapshot(en: bool) -> super::live::Snapshot {
    demo_snapshot_with(en, &DemoState::default())
}

fn demo_snapshot_with(en: bool, state: &DemoState) -> super::live::Snapshot {
    use super::live::{ActiveConversation, ContactVm, PrivacyVm, SettingsVm, Snapshot};
    let mut chats = demo_chat_items(en);
    for chat in chats.iter_mut() {
        if state.read.contains(&chat.id) {
            chat.unread = 0;
            chat.mentioned = false;
        }
    }
    let active = Some(ActiveConversation {
        jid: state.selected.clone(),
        messages: super::conversation::demo_messages(&state.selected),
    });
    let contacts = chats
        .iter()
        .map(|item| ContactVm {
            jid: item.id.clone(),
            name: item.title.clone(),
            initial: item.avatar_initial.clone(),
            color_idx: item.color_idx,
        })
        .collect();
    Snapshot {
        chats,
        accounts: vec!["demo".into()],
        active,
        contacts,
        qr: None,
        update: super::updates::UpdateVm::default(),
        settings: SettingsVm::default(),
        call: None,
        status: Some(super::status::demo_status(en)),
        privacy: PrivacyVm::default(),
        audio: None,
        recording: None,
    }
}

pub struct DemoSource {
    en: bool,
    hub: super::live::EventHub,
    state: std::sync::Mutex<DemoState>,
}

impl DemoSource {
    pub fn new(en: bool) -> Self {
        Self {
            en,
            hub: super::live::EventHub::new(),
            state: std::sync::Mutex::new(DemoState::default()),
        }
    }
}

impl super::live::LiveSource for DemoSource {
    fn snapshot(&self) -> super::live::Snapshot {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        demo_snapshot_with(self.en, &state)
    }

    fn subscribe(&self) -> std::sync::mpsc::Receiver<super::live::Event> {
        self.hub.subscribe()
    }

    fn dispatch(&self, command: super::live::Command) {
        use super::live::{Command, Event};
        match command {
            Command::OpenChat { jid } => {
                if let Ok(mut state) = self.state.lock() {
                    state.selected = jid.clone();
                }
                self.hub.emit(Event::MessagesChanged(jid));
            }
            Command::MarkRead { jid } => {
                if let Ok(mut state) = self.state.lock()
                    && !state.read.contains(&jid)
                {
                    state.read.push(jid);
                }
                self.hub.emit(Event::ChatsChanged);
            }
            _ => {}
        }
    }
}
