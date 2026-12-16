#![allow(dead_code)]

// Toolkit-neutral contact/group info view-models (no slint/gpui). Sources:
//   ui/components/info-panel.slint    (InfoLayer: header, identity, actions,
//                                      about/description, starred, media grid,
//                                      participants, common groups)
//   ui/components/info-action.slint   (the four square tiles under the name)
//   ui/components/starred-panel.slint (starred messages list)
//   ui/components/group-dialogs.slint (history share, new list, member picker,
//                                      forward)
//   ui/components/rows/member.slint   (one person row)
//   src/bridge/chat_info.rs, src/bridge/panels.rs (what feeds them)
// Icons are named by their Tabler file stem (`gpui_ui::icons::AppIcon::
// from_tabler_name`), so this module needs no toolkit. Pictures stay with the
// toolkit layer: rows only carry the jid to look the avatar up with.
// Copy comes from the shared catalog through `frontend::i18n`.
use std::collections::{HashMap, HashSet};

use super::chat_list::{ChatListItem, color_idx_of, initial_of};
use super::i18n::{tr, tr_args, tr_n};
use crate::store::{Member, display_id, format_number, is_group};

// Info panel width cap (`min(360px, parent.width - 16px)`).
pub const PANEL_MAX_WIDTH: f32 = 360.0;
// The media grid: 4 columns, the last 12 decoded pictures.
pub const MEDIA_COLUMNS: usize = 4;
pub const MEDIA_LIMIT: usize = 12;
// The forward list shows at most this many chats.
pub const FORWARD_LIMIT: usize = 200;

// Side of one media cell for a panel of `panel_width` (`(width - 56px) / 4`).
pub fn media_cell_size(panel_width: f32) -> f32 {
    (panel_width - 56.0) / MEDIA_COLUMNS as f32
}

// ---------------------------------------------------------------------------
// People rows
// ---------------------------------------------------------------------------

// One row of a people list (`MemberItem`): group roster, common groups,
// member picker. For a common group `jid` is the group and `number` is empty.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct InfoMemberVm {
    pub jid: String,
    pub name: String,
    pub number: String,
    pub initial: String,
    pub color_idx: usize,
    pub admin: bool,
    // Only meaningful in the member picker.
    pub checked: bool,
}

impl std::fmt::Debug for InfoMemberVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InfoMemberVm")
            .field("jid", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("number", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("admin", &self.admin)
            .field("checked", &self.checked)
            .finish()
    }
}

impl InfoMemberVm {
    pub fn new(jid: &str, name: &str, number: &str, admin: bool, checked: bool) -> InfoMemberVm {
        InfoMemberVm {
            jid: jid.to_string(),
            name: name.to_string(),
            number: number.to_string(),
            initial: initial_of(name),
            color_idx: color_idx_of(jid),
            admin,
            checked,
        }
    }

    // `MemberRow.accessible-label`: "Name, number" or just the name.
    pub fn accessible_label(&self) -> String {
        if self.number.is_empty() {
            self.name.clone()
        } else {
            format!("{}, {}", self.name, self.number)
        }
    }

    // Text of the admin badge.
    pub fn admin_label(&self) -> String {
        tr("group.member.admin")
    }
}

// Roster rows of `Bridge::fill_info_members`: admins first, then by name
// (case-insensitive). `resolve` maps a roster entry to its canonical jid and
// the name to show ("You" for the own account is the caller's decision).
pub fn roster_rows(
    members: &[Member],
    resolve: impl Fn(&Member) -> (String, String),
) -> Vec<InfoMemberVm> {
    let mut rows: Vec<InfoMemberVm> = members
        .iter()
        .map(|member| {
            let (canon, name) = resolve(member);
            let number = if member.phone.is_empty() {
                format_number(&canon)
            } else {
                format_number(&member.phone)
            };
            InfoMemberVm::new(&canon, &name, &number, member.admin, false)
        })
        .collect();
    rows.sort_by(|a, b| {
        b.admin
            .cmp(&a.admin)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows
}

// ---------------------------------------------------------------------------
// Info panel
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoKind {
    Contact,
    Group,
}

// `info-common-groups-state`: "" | "loading" | "ready" | "error".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommonGroupsState {
    // Groups never list common groups.
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
}

impl CommonGroupsState {
    pub fn parse(value: &str) -> CommonGroupsState {
        match value {
            "loading" => CommonGroupsState::Loading,
            "ready" => CommonGroupsState::Ready,
            "error" => CommonGroupsState::Error,
            _ => CommonGroupsState::Idle,
        }
    }
}

// What an info tile or menu row does. The host maps each to the Slint
// callback of the same meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoActionId {
    // `start-call(jid)`; disabled while the chat cannot be called.
    Call,
    // `start-video-call(jid)`.
    Video,
    // `close-info()` then `menu-search()`.
    Search,
    // Toggles the extra menu rows (`actions-expanded`).
    More,
    // `menu-mute(0)` when muted, else `menu-mute(-1)`.
    Mute,
    // `toggle-archive()`.
    Archive,
    // `clear-chat()`.
    ClearLocal,
}

// One tile (`InfoAction`) or menu row: accessible role button, label =
// `label`, disabled tiles are dimmed and not activatable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoAction {
    pub id: InfoActionId,
    // Tabler file stem, e.g. "phone".
    pub icon: &'static str,
    pub label: String,
    pub enabled: bool,
}

impl InfoAction {
    fn new(id: InfoActionId, icon: &'static str, label: String, enabled: bool) -> InfoAction {
        InfoAction { id, icon, label, enabled }
    }
}

// One picture of the shared-media grid. `id` is the message id; the toolkit
// looks the decoded picture up with it (a cell without one stays a plain
// `hover` tile).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MediaCell {
    pub id: String,
    pub ready: bool,
}

impl std::fmt::Debug for MediaCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaCell")
            .field("id", &format_args!("[redacted]"))
            .field("ready", &self.ready)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct InfoVm {
    pub jid: String,
    pub name: String,
    // `store::display_id`; shown for contacts only.
    pub id: String,
    pub about: String,
    pub desc: String,
    pub kind: InfoKind,
    // 0 until the roster or the metadata fetch says otherwise.
    pub member_count: usize,
    pub archived: bool,
    pub muted: bool,
    // The account left the group (hides "add participant").
    pub left: bool,
    // Voice/video calls are possible (never for groups).
    pub callable: bool,
    pub initial: String,
    pub color_idx: usize,
    pub media: Vec<MediaCell>,
    pub members: Vec<InfoMemberVm>,
    pub common_groups: Vec<InfoMemberVm>,
    pub common_state: CommonGroupsState,
    // Disclosure state, both start collapsed (`media-expanded`,
    // `actions-expanded`).
    pub media_expanded: bool,
    pub actions_expanded: bool,
}

impl std::fmt::Debug for InfoVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InfoVm")
            .field("jid", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("id", &format_args!("[redacted]"))
            .field("about", &format_args!("[redacted]"))
            .field("desc", &format_args!("[redacted]"))
            .field("kind", &self.kind)
            .field("member_count", &self.member_count)
            .field("archived", &self.archived)
            .field("muted", &self.muted)
            .field("left", &self.left)
            .field("callable", &self.callable)
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("media", &self.media)
            .field("members", &self.members)
            .field("common_groups", &self.common_groups)
            .field("common_state", &self.common_state)
            .field("media_expanded", &self.media_expanded)
            .field("actions_expanded", &self.actions_expanded)
            .finish()
    }
}

impl InfoVm {
    // `Bridge::open_contact_info`: identity first, the rest arrives later.
    pub fn open(jid: &str, name: &str, callable: bool, archived: bool, muted: bool) -> InfoVm {
        let group = is_group(jid);
        InfoVm {
            jid: jid.to_string(),
            name: name.to_string(),
            id: display_id(jid),
            about: String::new(),
            desc: String::new(),
            kind: if group { InfoKind::Group } else { InfoKind::Contact },
            member_count: 0,
            archived,
            muted,
            left: false,
            callable: callable && !group,
            initial: initial_of(name),
            color_idx: color_idx_of(jid),
            media: Vec::new(),
            members: Vec::new(),
            common_groups: Vec::new(),
            common_state: if group { CommonGroupsState::Idle } else { CommonGroupsState::Loading },
            media_expanded: false,
            actions_expanded: false,
        }
    }

    pub fn is_group(&self) -> bool {
        self.kind == InfoKind::Group
    }

    pub fn title(&self) -> String {
        if self.is_group() {
            tr("info.panel.group_title")
        } else {
            tr("info.panel.contact_title")
        }
    }

    pub fn close_label(&self) -> String {
        tr("common.action.close")
    }

    // The number line under a contact's name.
    pub fn shows_id(&self) -> bool {
        !self.is_group() && !self.id.is_empty()
    }

    // `on_chat_info`: the fetched about/description and participant count.
    pub fn set_details(&mut self, about: &str, desc: &str, members: usize) {
        self.about = about.to_string();
        self.desc = desc.to_string();
        if members > 0 {
            self.member_count = members;
        }
    }

    // `fill_info_members`: the roster also fixes the participant count.
    pub fn set_roster(&mut self, rows: Vec<InfoMemberVm>) {
        if !rows.is_empty() {
            self.member_count = rows.len();
        }
        self.members = rows;
    }

    // `paint_common_groups`: sorted by name, case-insensitive.
    pub fn set_common_groups(&mut self, groups: &[(String, String)]) {
        let mut rows: Vec<InfoMemberVm> = groups
            .iter()
            .map(|(jid, name)| InfoMemberVm::new(jid, name, "", false, false))
            .collect();
        rows.sort_by_key(|row| row.name.to_lowercase());
        self.common_groups = rows;
        self.common_state = CommonGroupsState::Ready;
    }

    pub fn set_common_groups_failed(&mut self) {
        self.common_state = CommonGroupsState::Error;
    }

    // "5 participants", or "" while unknown.
    pub fn members_label(&self) -> String {
        if self.member_count == 0 {
            String::new()
        } else {
            tr_args("info.members", &[&self.member_count.to_string()])
        }
    }

    // Header of the participants list: the count, else the plain heading.
    pub fn participants_heading(&self) -> String {
        let count = self.members_label();
        if count.is_empty() { tr("info.group.participants") } else { count }
    }

    pub fn add_member_label(&self) -> String {
        tr("info.group.add_member")
    }

    // Hidden after leaving the group. The host closes the panel, then opens
    // the member picker.
    pub fn can_add_member(&self) -> bool {
        self.is_group() && !self.left
    }

    // The group description, or a contact's about text.
    pub fn about_text(&self) -> &str {
        if self.is_group() { &self.desc } else { &self.about }
    }

    // Slint shows the block when either text is set.
    pub fn shows_about_block(&self) -> bool {
        !self.about.is_empty() || !self.desc.is_empty()
    }

    // The four tiles under the identity block.
    pub fn primary_actions(&self) -> Vec<InfoAction> {
        vec![
            InfoAction::new(InfoActionId::Call, "phone", tr("info.action.call"), self.callable),
            InfoAction::new(InfoActionId::Video, "video", tr("info.action.video"), self.callable),
            InfoAction::new(InfoActionId::Search, "search", tr("info.action.search"), true),
            InfoAction::new(InfoActionId::More, "dots-vertical", tr("info.action.more"), true),
        ]
    }

    // The rows revealed by "More"; empty while collapsed.
    pub fn more_actions(&self) -> Vec<InfoAction> {
        if !self.actions_expanded {
            return Vec::new();
        }
        let (mute_icon, mute_label) = if self.muted {
            ("bell", tr("info.action.unmute"))
        } else {
            ("bell-off", tr("info.action.mute"))
        };
        let archive_label = if self.archived {
            tr("info.action.unarchive")
        } else {
            tr("info.action.archive")
        };
        vec![
            InfoAction::new(InfoActionId::Mute, mute_icon, mute_label, true),
            InfoAction::new(InfoActionId::Archive, "archive", archive_label, true),
            InfoAction::new(InfoActionId::ClearLocal, "trash", tr("info.action.clear_local"), true),
        ]
    }

    // Argument of `menu-mute`: 0 unmutes, -1 mutes without an end.
    pub fn mute_request(&self) -> i32 {
        if self.muted { 0 } else { -1 }
    }

    pub fn toggle_actions(&mut self) {
        self.actions_expanded = !self.actions_expanded;
    }

    pub fn toggle_media(&mut self) {
        self.media_expanded = !self.media_expanded;
    }

    // "Starred in this chat" menu row (`open-starred-here`).
    pub fn starred_row_label(&self) -> String {
        tr("starred.title_chat")
    }

    pub fn media_row_label(&self) -> String {
        tr("info.media.title")
    }

    pub fn media_empty_label(&self) -> String {
        tr("info.media.empty")
    }

    // Cells in grid rows of `MEDIA_COLUMNS`.
    pub fn media_rows(&self) -> Vec<Vec<MediaCell>> {
        self.media
            .iter()
            .take(MEDIA_LIMIT)
            .cloned()
            .collect::<Vec<_>>()
            .chunks(MEDIA_COLUMNS)
            .map(<[MediaCell]>::to_vec)
            .collect()
    }

    // "Groups in common (3)" once loaded, the plain heading before.
    pub fn common_groups_title(&self) -> String {
        let title = tr("info.common_groups.title");
        if self.common_state == CommonGroupsState::Ready {
            format!("{title} ({})", self.common_groups.len())
        } else {
            title
        }
    }

    // The line shown instead of the list, if any.
    pub fn common_groups_hint(&self) -> Option<String> {
        match (self.common_state, self.common_groups.is_empty()) {
            (CommonGroupsState::Ready, false) => None,
            (CommonGroupsState::Loading, _) => Some(tr("info.common_groups.loading")),
            (CommonGroupsState::Error, _) => Some(tr("info.common_groups.error")),
            _ => Some(tr("info.common_groups.empty")),
        }
    }

    pub fn shows_common_groups(&self) -> bool {
        !self.is_group()
    }
}

// ---------------------------------------------------------------------------
// Starred messages
// ---------------------------------------------------------------------------

// One row of the starred list (`StarredItem`). `text` is already the
// single-line snippet.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct StarredItemVm {
    pub jid: String,
    pub msg_id: String,
    pub chat_name: String,
    pub sender: String,
    pub text: String,
    pub time: String,
    // The sender's avatar fallback (the picture is looked up by `face_jid`).
    pub face_jid: String,
    pub initial: String,
    pub color_idx: usize,
}

impl std::fmt::Debug for StarredItemVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StarredItemVm")
            .field("jid", &format_args!("[redacted]"))
            .field("msg_id", &format_args!("[redacted]"))
            .field("chat_name", &format_args!("[redacted]"))
            .field("sender", &format_args!("[redacted]"))
            .field("text", &format_args!("[redacted]"))
            .field("time", &self.time)
            .field("face_jid", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .finish()
    }
}

impl StarredItemVm {
    pub fn new(
        jid: &str,
        msg_id: &str,
        chat_name: &str,
        sender: &str,
        text: &str,
        time: &str,
        face_jid: &str,
    ) -> StarredItemVm {
        StarredItemVm {
            jid: jid.to_string(),
            msg_id: msg_id.to_string(),
            chat_name: chat_name.to_string(),
            sender: sender.to_string(),
            text: text.to_string(),
            time: time.to_string(),
            face_jid: face_jid.to_string(),
            initial: initial_of(sender),
            color_idx: color_idx_of(face_jid),
        }
    }

    // `accessible-label: chat-name + ": " + text` of the row button.
    pub fn accessible_label(&self) -> String {
        format!("{}: {}", self.chat_name, self.text)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StarredVm {
    pub items: Vec<StarredItemVm>,
    // Only the open chat's stars (opened from the info panel).
    pub current_only: bool,
}

impl StarredVm {
    pub fn title(&self) -> String {
        if self.current_only { tr("starred.title_chat") } else { tr("starred.title") }
    }

    pub fn close_label(&self) -> String {
        tr("starred.close")
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn empty_title(&self) -> String {
        tr("starred.empty.title")
    }

    pub fn empty_hint(&self) -> String {
        tr("starred.empty.hint")
    }
}

// ---------------------------------------------------------------------------
// Group dialogs
// ---------------------------------------------------------------------------

// "Send message history to {}?" (`ShareLayer`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ShareHistoryVm {
    pub group_jid: String,
    pub member_jid: String,
    // The number when the name is only that number, else the name.
    pub name: String,
    pub initial: String,
    pub color_idx: usize,
    pub sending: bool,
}

impl std::fmt::Debug for ShareHistoryVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareHistoryVm")
            .field("group_jid", &format_args!("[redacted]"))
            .field("member_jid", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("sending", &self.sending)
            .finish()
    }
}

impl ShareHistoryVm {
    // Same naming as `Bridge::open_share_dialog`: the number is shown unless
    // it is empty or equals the display name.
    pub fn new(group_jid: &str, member_jid: &str, member_name: &str) -> ShareHistoryVm {
        let number = format_number(member_jid);
        let shown = if number.is_empty() || member_name == number {
            member_name.to_string()
        } else {
            number
        };
        ShareHistoryVm {
            group_jid: group_jid.to_string(),
            member_jid: member_jid.to_string(),
            name: shown,
            initial: initial_of(member_name),
            color_idx: color_idx_of(member_jid),
            sending: false,
        }
    }

    // The catalog string uses a bare `{}` placeholder, which
    // `frontend::i18n` leaves untouched, so it is filled here.
    pub fn title(&self) -> String {
        tr("chat.history_share.title").replace("{}", &self.name)
    }

    // The body is three catalog pieces: plain, highlighted, plain; the
    // member name leads the first one.
    pub fn body_parts(&self) -> (String, String, String) {
        (
            format!("{} {}", self.name, tr("chat.history_share.prefix")),
            tr("chat.history_share.highlight"),
            tr("chat.history_share.suffix"),
        )
    }

    pub fn cancel_label(&self) -> String {
        tr("chat.history_share.cancel")
    }

    pub fn send_label(&self) -> String {
        if self.sending {
            tr("chat.history_share.sending")
        } else {
            tr("chat.history_share.send")
        }
    }

    pub fn send_enabled(&self) -> bool {
        !self.sending
    }
}

// "New list" prompt (`NewListLayer`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NewListVm {
    pub name: String,
}

impl std::fmt::Debug for NewListVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewListVm")
            .field("name", &format_args!("[redacted]"))
            .finish()
    }
}

impl NewListVm {
    pub fn title(&self) -> String {
        tr("chat.list.new_title")
    }

    pub fn hint(&self) -> String {
        tr("chat.list.new_hint")
    }

    pub fn placeholder(&self) -> String {
        tr("chat.list.name_placeholder")
    }

    pub fn cancel_label(&self) -> String {
        tr("chat.list.new_cancel")
    }

    pub fn create_label(&self) -> String {
        tr("chat.list.create")
    }

    // `create_list` ignores a blank name, so the button can be armed only
    // then (Slint keeps it always enabled and drops the request).
    pub fn can_create(&self) -> bool {
        !self.name.trim().is_empty()
    }

    // The name to send, trimmed like `Bridge::create_list`.
    pub fn submitted(&self) -> Option<String> {
        self.can_create().then(|| self.name.trim().to_string())
    }
}

// "Add participant" picker (`MemberPickLayer`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MemberPickVm {
    // Rows already narrowed by the search box (`fill_member_rows`).
    pub rows: Vec<InfoMemberVm>,
    pub picked: HashSet<String>,
}

impl std::fmt::Debug for MemberPickVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberPickVm")
            .field("rows", &self.rows)
            .field("picked", &format_args!("[redacted; {}]", self.picked.len()))
            .finish()
    }
}

impl MemberPickVm {
    pub fn new(rows: Vec<InfoMemberVm>) -> MemberPickVm {
        MemberPickVm { rows, picked: HashSet::new() }
    }

    // New search result; ticks survive when the person is still listed.
    pub fn set_rows(&mut self, mut rows: Vec<InfoMemberVm>) {
        for row in &mut rows {
            row.checked = self.picked.contains(&row.jid);
        }
        self.rows = rows;
    }

    // `member-toggle(jid)`. Returns the new ticked state.
    pub fn toggle(&mut self, jid: &str) -> bool {
        let on = if self.picked.remove(jid) {
            false
        } else {
            self.picked.insert(jid.to_string());
            true
        };
        for row in &mut self.rows {
            if row.jid == jid {
                row.checked = on;
            }
        }
        on
    }

    pub fn count(&self) -> usize {
        self.picked.len()
    }

    // The picked jids in list order, then any picked jid filtered out of the
    // current search.
    pub fn picked_jids(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .rows
            .iter()
            .filter(|row| self.picked.contains(&row.jid))
            .map(|row| row.jid.clone())
            .collect();
        let mut rest: Vec<String> = self
            .picked
            .iter()
            .filter(|jid| !out.contains(jid))
            .cloned()
            .collect();
        rest.sort();
        out.extend(rest);
        out
    }

    pub fn title(&self) -> String {
        tr("group.add_member.title")
    }

    pub fn search_placeholder(&self) -> String {
        tr("group.add_member.search_placeholder")
    }

    pub fn close_label(&self) -> String {
        tr("common.action.close")
    }

    // "3 selected".
    pub fn selected_label(&self) -> String {
        tr_n("group.add_member.selected_count", self.count() as i64)
    }

    pub fn confirm_label(&self) -> String {
        tr("group.add_member.confirm")
    }

    pub fn confirm_enabled(&self) -> bool {
        self.count() > 0
    }
}

// One chat offered by the forward dialog (`ChatItem` as `ForwardLayer` uses
// it: avatar and name).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ForwardRow {
    pub jid: String,
    pub name: String,
    pub initial: String,
    pub color_idx: usize,
}

impl std::fmt::Debug for ForwardRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardRow")
            .field("jid", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .finish()
    }
}

impl ForwardRow {
    pub fn from_chat(chat: &ChatListItem) -> ForwardRow {
        ForwardRow {
            jid: chat.id.clone(),
            name: chat.title.clone(),
            initial: chat.avatar_initial.clone(),
            color_idx: chat.color_idx,
        }
    }
}

// Tabs of the "Forward to..." dialog (`group-dialogs.slint` forward-filter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ForwardFilter {
    #[default]
    Recent,
    All,
    Contacts,
    Groups,
}

impl ForwardFilter {
    pub fn parse(value: &str) -> ForwardFilter {
        match value {
            "all" => ForwardFilter::All,
            "contacts" => ForwardFilter::Contacts,
            "groups" => ForwardFilter::Groups,
            _ => ForwardFilter::Recent,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ForwardFilter::Recent => "recent",
            ForwardFilter::All => "all",
            ForwardFilter::Contacts => "contacts",
            ForwardFilter::Groups => "groups",
        }
    }
}

// Slint keeps only this many chats under the "recent" tab.
pub const FORWARD_RECENT_LIMIT: usize = 20;

// "Forward to..." dialog (`ForwardLayer`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ForwardVm {
    pub rows: Vec<ForwardRow>,
    // Snippet of what is being forwarded (bottom bar).
    pub preview_text: String,
    pub preview_has_image: bool,
    pub filter: ForwardFilter,
    // Multi-select, in the order the user picked them.
    pub selected: Vec<String>,
}

impl std::fmt::Debug for ForwardVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardVm")
            .field("rows", &self.rows)
            .field("preview_text", &format_args!("[redacted]"))
            .field("preview_has_image", &self.preview_has_image)
            .field("filter", &self.filter)
            .field("selected", &format_args!("[redacted; {}]", self.selected.len()))
            .finish()
    }
}

impl ForwardVm {
    // `fill_forward_rows`: match the name (case-insensitive) or the digits of
    // the query inside the jid; first `FORWARD_LIMIT`. The caller removes
    // channels and keeps `Store::sorted_chats` order.
    pub fn filtered(chats: &[ChatListItem], query: &str) -> Vec<ForwardRow> {
        let q = query.trim().to_lowercase();
        let digits: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
        chats
            .iter()
            .filter(|chat| {
                q.is_empty()
                    || chat.title.to_lowercase().contains(&q)
                    || (!digits.is_empty() && chat.id.contains(&digits))
            })
            .take(FORWARD_LIMIT)
            .map(ForwardRow::from_chat)
            .collect()
    }

    // `forward_candidates`: channels never appear; "recent" keeps only
    // one-to-one chats the user sent to, newest first (`outgoing`), capped
    // at FORWARD_RECENT_LIMIT; contacts and groups filter by jid kind.
    // `chats` must already be in `Store::sorted_chats` order.
    pub fn candidates(
        chats: &[ChatListItem],
        query: &str,
        filter: ForwardFilter,
        outgoing: &HashMap<String, i64>,
    ) -> Vec<ForwardRow> {
        let mut ordered: Vec<&ChatListItem> = chats
            .iter()
            .filter(|chat| !chat.id.ends_with("@newsletter"))
            .filter(|chat| match filter {
                ForwardFilter::Contacts => !is_group(&chat.id),
                ForwardFilter::Groups => is_group(&chat.id),
                ForwardFilter::Recent => {
                    (chat.id.ends_with("@s.whatsapp.net") || chat.id.ends_with("@lid"))
                        && outgoing.contains_key(&chat.id)
                }
                ForwardFilter::All => true,
            })
            .collect();
        if filter == ForwardFilter::Recent {
            ordered.sort_by(|a, b| {
                outgoing[&b.id]
                    .cmp(&outgoing[&a.id])
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        let q = query.trim().to_lowercase();
        let digits: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
        let limit = if filter == ForwardFilter::Recent {
            FORWARD_RECENT_LIMIT
        } else {
            FORWARD_LIMIT
        };
        ordered
            .into_iter()
            .filter(|chat| {
                q.is_empty()
                    || chat.title.to_lowercase().contains(&q)
                    || (!digits.is_empty() && chat.id.contains(&digits))
            })
            .take(limit)
            .map(ForwardRow::from_chat)
            .collect()
    }

    pub fn toggle_selected(&mut self, jid: &str) -> bool {
        if let Some(pos) = self.selected.iter().position(|id| id == jid) {
            self.selected.remove(pos);
            false
        } else {
            self.selected.push(jid.to_string());
            true
        }
    }

    pub fn title(&self) -> String {
        tr("message.forward.title")
    }

    pub fn search_placeholder(&self) -> String {
        tr("message.forward.search_placeholder")
    }

    pub fn close_label(&self) -> String {
        tr("common.action.close")
    }

    // `accessible-item-index` / `accessible-item-count` of a row.
    pub fn item_position(&self, index: usize) -> (usize, usize) {
        (index, self.rows.len())
    }
}

// ---------------------------------------------------------------------------
// Demo fixtures (same invented people and texts as `demo/data.rs`)
// ---------------------------------------------------------------------------

const NINA: (&str, &str) = ("demo-nina", "Nina Okafor");
const THEO: (&str, &str) = ("demo-theo", "Theo Marques");
const IVY: (&str, &str) = ("demo-ivy", "Ivy Lindqvist");
const HELENA: (&str, &str) = ("demo-helena", "Helena Park");
const OMAR: (&str, &str) = ("demo-omar", "Omar Haddad");
const RAUL: (&str, &str) = ("demo-raul", "Raul Tanaka");

const HIKERS: &str = "demo-group-hikers";

// The open chat of the demo: the group info of "Sunday Hikers".
pub fn demo_group_info(en: bool) -> InfoVm {
    let l = |a: &str, b: &str| if en { a.to_string() } else { b.to_string() };
    let person = |who: (&str, &str), admin: bool| InfoMemberVm::new(who.0, who.1, "", admin, false);
    let mut vm = InfoVm::open(HIKERS, "Sunday Hikers", false, false, false);
    vm.desc = l(
        "Every Sunday, rain or shine. Bring water, good boots and a story to tell.",
        "Todo domingo, faça chuva ou sol. Leve água, bota boa e uma história pra contar.",
    );
    vm.set_roster(vec![
        person(NINA, true),
        person(THEO, true),
        person(IVY, false),
        person(HELENA, false),
        InfoMemberVm::new(OMAR.0, &tr("reactions.you"), "", false, false),
    ]);
    vm.media = (0..8)
        .map(|n| MediaCell { id: format!("demo-media-{}-{}", n / 4, n % 4), ready: true })
        .collect();
    vm
}

// The one-to-one chat of the demo: Helena's contact info.
pub fn demo_contact_info(en: bool) -> InfoVm {
    let l = |a: &str, b: &str| if en { a.to_string() } else { b.to_string() };
    let mut vm = InfoVm::open(HELENA.0, HELENA.1, true, false, false);
    vm.id = "+00 000 000 000".to_string();
    vm.about = l("Out on a trail somewhere 🌲", "Em alguma trilha por aí 🌲");
    vm.media = (0..8)
        .map(|n| MediaCell { id: format!("demo-media-{}-{}", n / 4, n % 4), ready: true })
        .collect();
    vm.set_common_groups(&[
        (HIKERS.to_string(), "Sunday Hikers".to_string()),
        ("demo-group-trip".to_string(), "Lisbon Trip ✈️".to_string()),
    ]);
    vm
}

pub fn demo_starred(en: bool) -> StarredVm {
    let l = |a: &str, b: &str| if en { a.to_string() } else { b.to_string() };
    let item = |jid: &str, id: &str, chat: &str, who: (&str, &str), text: String, time: &str| {
        StarredItemVm::new(jid, id, chat, who.1, &text, time, who.0)
    };
    StarredVm {
        current_only: false,
        items: vec![
            item(
                HELENA.0,
                "m10",
                HELENA.1,
                HELENA,
                l("Sounds perfect, see you there!", "Combinado, te vejo lá!"),
                "09:41",
            ),
            item(
                HIKERS,
                "g1",
                "Sunday Hikers",
                NINA,
                l(
                    "Meeting point is the old bridge, 7:30 sharp.",
                    "Ponto de encontro na ponte velha, 7h30 em ponto.",
                ),
                "08:50",
            ),
            item(
                HIKERS,
                "g5",
                "Sunday Hikers",
                IVY,
                l(
                    "Last month's summit view, for motivation",
                    "A vista do cume do mês passado, pra motivar",
                ),
                "09:05",
            ),
            item(
                "demo-group-design",
                "d1",
                "Design Crit",
                THEO,
                l(
                    "Final palette: teal 600, slate 900, warm sand.",
                    "Paleta final: verde-azulado 600, ardósia 900, areia quente.",
                ),
                "Yesterday",
            ),
            item(
                RAUL.0,
                "r1",
                RAUL.1,
                RAUL,
                l(
                    "Invoice #2043 is attached, due on the 15th.",
                    "Fatura nº 2043 em anexo, vence no dia 15.",
                ),
                "Mon",
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en<R>(f: impl FnOnce() -> R) -> R {
        let _guard = crate::i18n::LOCALE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        crate::i18n::set_locale(crate::i18n::Locale::En);
        f()
    }

    fn member(jid: &str, phone: &str, name: &str, admin: bool) -> Member {
        Member {
            jid: jid.to_string(),
            phone: phone.to_string(),
            name: name.to_string(),
            admin,
        }
    }

    #[test]
    fn media_cell_is_a_quarter_of_the_free_width() {
        assert_eq!(media_cell_size(360.0), 76.0);
    }

    #[test]
    fn member_label_includes_the_number_when_known() {
        let with = InfoMemberVm::new("a@s.whatsapp.net", "Ana", "+55 38 92000-6927", false, false);
        assert_eq!(with.accessible_label(), "Ana, +55 38 92000-6927");
        let without = InfoMemberVm::new("a@s.whatsapp.net", "Ana", "", false, false);
        assert_eq!(without.accessible_label(), "Ana");
        assert_eq!(without.initial, "A");
    }

    #[test]
    fn roster_puts_admins_first_then_names_ignoring_case() {
        let members = vec![
            member("1@s.whatsapp.net", "", "zed", false),
            member("2@s.whatsapp.net", "", "Bia", false),
            member("3@s.whatsapp.net", "", "yara", true),
            member("4@s.whatsapp.net", "5538920006927", "Ana", true),
        ];
        let rows = roster_rows(&members, |m| (m.jid.clone(), m.name.clone()));
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["Ana", "yara", "Bia", "zed"]);
        assert_eq!(rows[0].number, "+55 38 92000-6927");
        assert!(rows[0].admin && !rows[2].admin);
    }

    #[test]
    fn opening_a_contact_waits_for_common_groups() {
        let vm = InfoVm::open("5538920006927@s.whatsapp.net", "Ana", true, false, false);
        assert_eq!(vm.kind, InfoKind::Contact);
        assert_eq!(vm.common_state, CommonGroupsState::Loading);
        assert!(vm.shows_id());
        assert!(vm.callable);
        assert!(!vm.media_expanded && !vm.actions_expanded);
        assert!(vm.shows_common_groups());
    }

    #[test]
    fn groups_are_never_callable_and_hide_the_number() {
        let vm = InfoVm::open("123@g.us", "Hikers", true, false, false);
        assert_eq!(vm.kind, InfoKind::Group);
        assert!(!vm.callable);
        assert!(!vm.shows_id());
        assert_eq!(vm.common_state, CommonGroupsState::Idle);
        assert!(!vm.shows_common_groups());
        assert!(vm.can_add_member());
    }

    #[test]
    fn leaving_hides_add_member() {
        let mut vm = InfoVm::open("123@g.us", "Hikers", false, false, false);
        vm.left = true;
        assert!(!vm.can_add_member());
    }

    #[test]
    fn titles_and_member_labels_follow_the_catalog() {
        en(|| {
            let mut group = InfoVm::open("123@g.us", "Hikers", false, false, false);
            assert_eq!(group.title(), "Group info");
            assert_eq!(group.members_label(), "");
            assert_eq!(group.participants_heading(), "Participants");
            group.set_details("", "About the group", 5);
            assert_eq!(group.members_label(), "5 participants");
            assert_eq!(group.participants_heading(), "5 participants");
            let contact = InfoVm::open("a@s.whatsapp.net", "Ana", true, false, false);
            assert_eq!(contact.title(), "Contact info");
        });
    }

    #[test]
    fn roster_fixes_the_participant_count() {
        let mut vm = InfoVm::open("123@g.us", "Hikers", false, false, false);
        vm.set_details("", "", 9);
        vm.set_roster(vec![InfoMemberVm::new("a@s.whatsapp.net", "Ana", "", false, false)]);
        assert_eq!(vm.member_count, 1);
        vm.set_roster(Vec::new());
        assert_eq!(vm.member_count, 1);
    }

    #[test]
    fn details_keep_the_count_when_the_server_sends_none() {
        let mut vm = InfoVm::open("123@g.us", "Hikers", false, false, false);
        vm.set_details("a", "d", 4);
        vm.set_details("a2", "d2", 0);
        assert_eq!(vm.member_count, 4);
        assert_eq!(vm.about_text(), "d2");
        assert!(vm.shows_about_block());
    }

    #[test]
    fn about_text_depends_on_the_kind() {
        let mut contact = InfoVm::open("a@s.whatsapp.net", "Ana", true, false, false);
        contact.set_details("busy", "ignored", 0);
        assert_eq!(contact.about_text(), "busy");
        assert!(!InfoVm::open("a@s.whatsapp.net", "Ana", true, false, false).shows_about_block());
    }

    #[test]
    fn primary_tiles_disable_calls_when_not_callable() {
        en(|| {
            let tiles = InfoVm::open("123@g.us", "Hikers", true, false, false).primary_actions();
            let ids: Vec<InfoActionId> = tiles.iter().map(|t| t.id).collect();
            assert_eq!(
                ids,
                vec![
                    InfoActionId::Call,
                    InfoActionId::Video,
                    InfoActionId::Search,
                    InfoActionId::More
                ]
            );
            assert!(!tiles[0].enabled && !tiles[1].enabled);
            assert!(tiles[2].enabled && tiles[3].enabled);
            assert_eq!(tiles[0].label, "Call");
            assert_eq!(tiles[0].icon, "phone");
        });
    }

    #[test]
    fn more_rows_appear_only_when_expanded_and_follow_state() {
        en(|| {
            let mut vm = InfoVm::open("a@s.whatsapp.net", "Ana", true, false, false);
            assert!(vm.more_actions().is_empty());
            vm.toggle_actions();
            let rows = vm.more_actions();
            assert_eq!(rows[0].id, InfoActionId::Mute);
            assert_eq!(rows[0].icon, "bell-off");
            assert_eq!(rows[0].label, "Mute notifications");
            assert_eq!(rows[1].label, "Archive chat");
            assert_eq!(vm.mute_request(), -1);
            vm.muted = true;
            vm.archived = true;
            let rows = vm.more_actions();
            assert_eq!(rows[0].icon, "bell");
            assert_eq!(rows[0].label, "Unmute notifications");
            assert_eq!(rows[1].label, "Unarchive chat");
            assert_eq!(vm.mute_request(), 0);
            vm.toggle_actions();
            assert!(vm.more_actions().is_empty());
        });
    }

    #[test]
    fn media_is_laid_out_four_per_row_up_to_twelve() {
        let mut vm = InfoVm::open("a@s.whatsapp.net", "Ana", true, false, false);
        vm.media = (0..14)
            .map(|n| MediaCell { id: n.to_string(), ready: true })
            .collect();
        let rows = vm.media_rows();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.len() == 4));
        vm.media.truncate(5);
        let rows = vm.media_rows();
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), vec![4, 1]);
        vm.media.clear();
        assert!(vm.media_rows().is_empty());
    }

    #[test]
    fn common_groups_state_machine() {
        en(|| {
            let mut vm = InfoVm::open("a@s.whatsapp.net", "Ana", true, false, false);
            assert_eq!(vm.common_groups_hint().as_deref(), Some("Loading groups…"));
            assert_eq!(vm.common_groups_title(), "Groups in common");
            vm.set_common_groups_failed();
            assert_eq!(
                vm.common_groups_hint().as_deref(),
                Some("Could not load groups in common")
            );
            vm.set_common_groups(&[]);
            assert_eq!(vm.common_groups_hint().as_deref(), Some("No groups in common"));
            assert_eq!(vm.common_groups_title(), "Groups in common (0)");
            vm.set_common_groups(&[
                ("2@g.us".to_string(), "beta".to_string()),
                ("1@g.us".to_string(), "Alpha".to_string()),
            ]);
            assert_eq!(vm.common_groups[0].name, "Alpha");
            assert_eq!(vm.common_groups_hint(), None);
            assert_eq!(vm.common_groups_title(), "Groups in common (2)");
        });
    }

    #[test]
    fn common_state_parses_bridge_strings() {
        assert_eq!(CommonGroupsState::parse("loading"), CommonGroupsState::Loading);
        assert_eq!(CommonGroupsState::parse("ready"), CommonGroupsState::Ready);
        assert_eq!(CommonGroupsState::parse("error"), CommonGroupsState::Error);
        assert_eq!(CommonGroupsState::parse(""), CommonGroupsState::Idle);
    }

    #[test]
    fn starred_rows_and_titles() {
        en(|| {
            let vm = demo_starred(true);
            assert!(!vm.is_empty());
            assert_eq!(vm.title(), "Starred messages");
            assert_eq!(vm.close_label(), "Close");
            assert_eq!(vm.empty_title(), "No starred messages");
            let chat_only = StarredVm { items: Vec::new(), current_only: true };
            assert_eq!(chat_only.title(), "Starred in this chat");
            assert!(chat_only.is_empty());
            assert_eq!(
                vm.items[0].accessible_label(),
                "Helena Park: Sounds perfect, see you there!"
            );
            assert_eq!(vm.items[0].initial, "H");
        });
    }

    #[test]
    fn share_dialog_names_the_number_when_it_adds_information() {
        en(|| {
            let named = ShareHistoryVm::new("1@g.us", "5538920006927@s.whatsapp.net", "Ana");
            assert_eq!(named.name, "+55 38 92000-6927");
            assert_eq!(named.initial, "A");
            assert_eq!(named.title(), "Send message history to +55 38 92000-6927?");
            let lid = ShareHistoryVm::new("1@g.us", "999@lid", "Bia");
            assert_eq!(lid.name, "Bia");
            let same =
                ShareHistoryVm::new("1@g.us", "5538920006927@s.whatsapp.net", "+55 38 92000-6927");
            assert_eq!(same.name, "+55 38 92000-6927");
        });
    }

    #[test]
    fn share_dialog_send_button_follows_sending() {
        en(|| {
            let mut vm = ShareHistoryVm::new("1@g.us", "999@lid", "Bia");
            assert_eq!(vm.send_label(), "Send");
            assert!(vm.send_enabled());
            vm.sending = true;
            assert_eq!(vm.send_label(), "Sending…");
            assert!(!vm.send_enabled());
            let (prefix, highlight, suffix) = vm.body_parts();
            assert!(prefix.starts_with("Bia "));
            assert_eq!(highlight, "recent messages");
            assert_eq!(suffix, "from this group.");
        });
    }

    #[test]
    fn new_list_trims_and_rejects_blank_names() {
        let mut vm = NewListVm::default();
        assert!(!vm.can_create());
        assert_eq!(vm.submitted(), None);
        vm.name = "  Family  ".to_string();
        assert!(vm.can_create());
        assert_eq!(vm.submitted().as_deref(), Some("Family"));
        vm.name = "   ".to_string();
        assert_eq!(vm.submitted(), None);
    }

    #[test]
    fn member_picker_toggles_and_counts() {
        en(|| {
            let mut vm = MemberPickVm::new(vec![
                InfoMemberVm::new("a@s.whatsapp.net", "Ana", "", false, false),
                InfoMemberVm::new("b@s.whatsapp.net", "Bia", "", false, false),
            ]);
            assert!(!vm.confirm_enabled());
            assert!(vm.toggle("b@s.whatsapp.net"));
            assert!(vm.rows[1].checked && !vm.rows[0].checked);
            assert_eq!(vm.count(), 1);
            assert_eq!(vm.selected_label(), "1 selected");
            assert!(vm.confirm_enabled());
            assert!(vm.toggle("a@s.whatsapp.net"));
            assert_eq!(vm.picked_jids(), vec!["a@s.whatsapp.net", "b@s.whatsapp.net"]);
            assert!(!vm.toggle("a@s.whatsapp.net"));
            assert_eq!(vm.count(), 1);
        });
    }

    #[test]
    fn member_picker_keeps_ticks_across_searches() {
        let mut vm = MemberPickVm::new(vec![
            InfoMemberVm::new("a@s.whatsapp.net", "Ana", "", false, false),
            InfoMemberVm::new("b@s.whatsapp.net", "Bia", "", false, false),
        ]);
        vm.toggle("a@s.whatsapp.net");
        vm.set_rows(vec![InfoMemberVm::new("b@s.whatsapp.net", "Bia", "", false, false)]);
        assert!(!vm.rows[0].checked);
        assert_eq!(vm.count(), 1);
        assert_eq!(vm.picked_jids(), vec!["a@s.whatsapp.net"]);
        vm.set_rows(vec![InfoMemberVm::new("a@s.whatsapp.net", "Ana", "", false, false)]);
        assert!(vm.rows[0].checked);
    }

    fn chat(id: &str, title: &str) -> ChatListItem {
        ChatListItem {
            id: id.to_string(),
            title: title.to_string(),
            avatar_initial: initial_of(title),
            color_idx: color_idx_of(id),
            ..ChatListItem::default()
        }
    }

    #[test]
    fn forward_recent_keeps_sent_contacts_newest_first_and_skips_channels() {
        let chats = [
            chat("1@s.whatsapp.net", "Ana"),
            chat("2@s.whatsapp.net", "Bruno"),
            chat("3@g.us", "Grupo"),
            chat("4@newsletter", "Canal"),
        ];
        let outgoing = HashMap::from([
            ("1@s.whatsapp.net".to_string(), 10),
            ("2@s.whatsapp.net".to_string(), 20),
            ("3@g.us".to_string(), 30),
            ("4@newsletter".to_string(), 40),
        ]);
        let recent = ForwardVm::candidates(&chats, "", ForwardFilter::Recent, &outgoing);
        let ids: Vec<&str> = recent.iter().map(|r| r.jid.as_str()).collect();
        assert_eq!(ids, ["2@s.whatsapp.net", "1@s.whatsapp.net"]);
        let groups = ForwardVm::candidates(&chats, "", ForwardFilter::Groups, &outgoing);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].jid, "3@g.us");
    }

    #[test]
    fn forward_selection_toggles_and_keeps_pick_order() {
        let mut vm = ForwardVm::default();
        assert!(vm.toggle_selected("a@g.us"));
        assert!(vm.toggle_selected("b@g.us"));
        assert!(!vm.toggle_selected("a@g.us"));
        assert_eq!(vm.selected, ["b@g.us"]);
    }

    #[test]
    fn forward_filter_matches_name_or_digits() {
        let chats = vec![
            chat("5538920006927@s.whatsapp.net", "Ana"),
            chat("5511999990000@s.whatsapp.net", "Bruno"),
            chat("123@g.us", "Hikers"),
        ];
        assert_eq!(ForwardVm::filtered(&chats, "").len(), 3);
        let by_name = ForwardVm::filtered(&chats, " BRU ");
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].name, "Bruno");
        let by_digits = ForwardVm::filtered(&chats, "5538");
        assert_eq!(by_digits.len(), 1);
        assert_eq!(by_digits[0].jid, "5538920006927@s.whatsapp.net");
        assert_eq!(by_digits[0].initial, "A");
    }

    #[test]
    fn forward_filter_is_capped() {
        let chats: Vec<ChatListItem> = (0..250).map(|n| chat(&format!("{n}@g.us"), "Group")).collect();
        assert_eq!(ForwardVm::filtered(&chats, "").len(), FORWARD_LIMIT);
    }

    #[test]
    fn forward_rows_expose_their_position() {
        let vm = ForwardVm {
            rows: ForwardVm::filtered(&[chat("1@g.us", "A"), chat("2@g.us", "B")], ""),
            ..ForwardVm::default()
        };
        assert_eq!(vm.item_position(1), (1, 2));
    }

    #[test]
    fn demo_group_matches_the_slint_demo() {
        en(|| {
            let vm = demo_group_info(true);
            assert!(vm.is_group());
            assert_eq!(vm.members.len(), 5);
            assert_eq!(vm.members_label(), "5 participants");
            assert_eq!(vm.members[4].name, "You");
            assert!(vm.members[0].admin && vm.members[1].admin && !vm.members[2].admin);
            assert_eq!(vm.media_rows().len(), 2);
            assert!(vm.shows_about_block());
        });
    }

    #[test]
    fn demo_contact_is_callable_with_common_groups() {
        let vm = demo_contact_info(true);
        assert!(!vm.is_group());
        assert!(vm.callable);
        assert_eq!(vm.id, "+00 000 000 000");
        assert_eq!(vm.common_state, CommonGroupsState::Ready);
        assert_eq!(vm.common_groups.len(), 2);
        assert_eq!(vm.common_groups[0].name, "Lisbon Trip ✈️");
    }
}
