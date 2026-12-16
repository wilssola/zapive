// Selection mode, confirm dialog, export and drag selection.
use super::*;

// Destructive actions wait for a second click.
pub(super) enum ConfirmAction {
    ExitGroup(String),
    ClearChat(String),
    DeleteSelected { for_everyone: bool },
    DeleteChat(String),
    // Primary button wipes the conversations too; the secondary keeps them.
    Logout,
    RemoveAccount(String),
    // From the login screen: drop what a past session left on disk.
    ForgetConversations,
}

impl Bridge {
    // ---- confirm dialog ----

    pub(super) fn ask_confirm(
        &mut self,
        title: String,
        body: String,
        action: String,
        what: ConfirmAction,
    ) {
        self.ui.set_chat_menu_open(false);
        self.confirm_action = Some(what);
        self.ui.set_confirm_title(title.into());
        self.ui.set_confirm_text(body.into());
        self.ui.set_confirm_action(action.into());
        self.ui.set_confirm_secondary("".into());
        self.ui.set_confirm_open(true);
    }

    pub(super) fn confirm_accepted(&mut self) {
        self.ui.set_confirm_open(false);
        let Some(action) = self.confirm_action.take() else {
            return;
        };
        match action {
            ConfirmAction::ExitGroup(jid) => {
                self.wa.send(Cmd::LeaveGroup(jid));
            }
            ConfirmAction::ClearChat(jid) => self.clear_chat(&jid, true),
            ConfirmAction::DeleteChat(jid) => {
                let newest = self.store.chats.get(&jid).map_or(0, |c| c.timestamp);
                self.store.delete_chat(&jid);
                self.wa.send(Cmd::DeleteChat(jid.clone(), newest));
                if Some(&jid) == self.current_jid.as_ref() {
                    self.close_chat();
                }
                self.schedule_refresh_chats();
            }
            ConfirmAction::DeleteSelected { for_everyone } => self.delete_selected(for_everyone),
            ConfirmAction::Logout => self.logout(true),
            ConfirmAction::RemoveAccount(id) => self.remove_account(&id),
            ConfirmAction::ForgetConversations => {
                self.wipe_conversations();
                self.forget_account_identity();
                self.refresh_accounts();
            }
        }
    }

    // The dialog's second button: "delete for me" when the primary one
    // is "delete for everyone".
    pub(super) fn confirm_secondary(&mut self) {
        self.ui.set_confirm_open(false);
        match self.confirm_action.take() {
            Some(ConfirmAction::DeleteSelected { .. }) => self.delete_selected(false),
            Some(ConfirmAction::Logout) => self.logout(false),
            _ => {}
        }
    }

    // ---- selection mode ----

    pub(super) fn select_start(&mut self, id: &str) {
        self.select_mode = true;
        self.selected.clear();
        self.ui.set_chat_menu_open(false);
        self.ui.set_react_bar_id("".into());
        self.ui.set_select_mode(true);
        if !id.is_empty() {
            self.toggle_select(id);
        } else {
            self.ui.set_select_count(0);
        }
    }

    pub(super) fn toggle_select(&mut self, id: &str) {
        if !self.select_mode {
            self.select_start(id);
            return;
        }
        let on = if let Some(at) = self.selected.iter().position(|s| s == id) {
            self.selected.remove(at);
            false
        } else {
            self.selected.push(id.to_string());
            true
        };
        self.patch_row(id, |row| row.selected = on);
        self.ui.set_select_count(self.selected.len() as i32);
    }

    pub(super) fn select_end(&mut self) {
        if !self.select_mode && self.selected.is_empty() {
            self.ui.set_select_mode(false);
            return;
        }
        self.select_mode = false;
        let ids = std::mem::take(&mut self.selected);
        for id in ids {
            self.patch_row(&id, |row| row.selected = false);
        }
        self.ui.set_select_mode(false);
        self.ui.set_select_count(0);
    }

    // Selected ids in conversation order, so a copy reads top to bottom.
    pub(super) fn selected_in_order(&self) -> Vec<String> {
        let Some(jid) = self.current_jid.as_ref() else {
            return Vec::new();
        };
        self.store
            .messages_for(jid)
            .iter()
            .filter(|m| self.selected.iter().any(|s| s == &m.id))
            .map(|m| m.id.clone())
            .collect()
    }

    // One message copies as its text; several copy the way WhatsApp
    // does, each on a line with its stamp and author.
    pub(super) fn copy_messages(&mut self, ids: &[String]) {
        let Some(jid) = self.current_jid.clone() else {
            return;
        };
        let lines: Vec<String> = ids
            .iter()
            .filter_map(|id| self.store.messages_for(&jid).iter().find(|m| &m.id == id))
            .map(|m| {
                if ids.len() == 1 {
                    return self.store.named_mentions(&m.text);
                }
                let body = self.store.named_mentions(&copy_body(m));
                {
                    let who = if m.from_me {
                        self.store.chat_name(&self.self_jid)
                    } else if m.sender.is_empty() {
                        self.store.chat_name(&m.jid)
                    } else {
                        m.sender.clone()
                    };
                    format!("[{}] {who}: {body}", format_stamp(m.timestamp))
                }
            })
            .collect();
        if lines.is_empty() {
            return;
        }
        let text = lines.join("\n");
        if let Err(e) = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
            eprintln!("[clipboard] copy failed: {e}");
        }
    }

    pub(super) fn request_forward_selected(&mut self) {
        let Some(jid) = self.current_jid.clone() else {
            return;
        };
        let ids = self.selected_in_order();
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        self.reset_forward_picker();
        self.pending_forward = ids.iter().map(|id| (jid.clone(), id.clone())).collect();
        let preview = if count == 1 {
            self.find_message(&ids[0])
                .map(preview_body)
                .unwrap_or_default()
        } else {
            ta("forward.count", &[&count.to_string()])
        };
        let image = if count == 1 {
            self.decoded.get(&ids[0]).map(|(img, _, _)| img.clone())
        } else {
            None
        };
        self.ui.set_forward_preview_text(preview.into());
        self.ui.set_forward_preview_has_image(image.is_some());
        self.ui
            .set_forward_preview_image(image.unwrap_or_else(empty_image));
        self.ui.set_forward_open(true);
        self.select_end();
    }

    pub(super) fn star_selected(&mut self) {
        let ids = self.selected_in_order();
        // Starring the lot when any is unstarred; unstarring otherwise.
        let any_unstarred = ids
            .iter()
            .any(|id| self.find_message(id).is_some_and(|m| !m.starred));
        for id in ids {
            let starred = self.find_message(&id).map(|m| m.starred).unwrap_or(false);
            if starred != any_unstarred {
                self.toggle_star(&id);
            }
        }
        self.select_end();
    }

    pub(super) fn confirm_delete_selected(&mut self) {
        let ids = self.selected_in_order();
        if ids.is_empty() {
            return;
        }
        let all_mine = ids
            .iter()
            .all(|id| self.find_message(id).is_some_and(|m| m.from_me));
        let count = ids.len().to_string();
        self.confirm_action = Some(ConfirmAction::DeleteSelected {
            for_everyone: all_mine,
        });
        self.ui
            .set_confirm_title(ta("confirm.delete_title", &[&count]).into());
        self.ui.set_confirm_text(t("confirm.delete_body").into());
        self.ui.set_confirm_action(
            t(if all_mine {
                "confirm.delete_everyone"
            } else {
                "confirm.delete_me"
            })
            .into(),
        );
        self.ui.set_confirm_secondary(
            if all_mine {
                t("confirm.delete_me")
            } else {
                String::new()
            }
            .into(),
        );
        self.ui.set_confirm_open(true);
    }

    pub(super) fn delete_selected(&mut self, for_everyone: bool) {
        let Some(jid) = self.current_jid.clone() else {
            return;
        };
        let ids = self.selected_in_order();
        if for_everyone {
            for id in &ids {
                self.delete_message(id);
            }
        } else {
            for id in &ids {
                if let Some(m) = self.find_message(id).cloned() {
                    self.wa.send(Cmd::DeleteForMe {
                        jid: jid.clone(),
                        id: id.clone(),
                        from_me: m.from_me,
                        participant: self.key_participant(&m),
                        ts: m.timestamp,
                    });
                }
            }
            if self.store.remove_messages(&jid, &ids) {
                self.rebuild_conversation(&jid);
                self.schedule_refresh_chats();
            }
        }
        self.select_end();
    }

    // ---- export ----

    // Writes the conversation as WhatsApp's "export chat" text file.
    pub(super) fn export_chat(&mut self) {
        let Some(jid) = self.current_jid.clone() else {
            return;
        };
        self.ui.set_chat_menu_open(false);
        self.warm_chat(&jid);
        let name = self.store.chat_name(&jid);
        let me = self.store.chat_name(&self.self_jid);
        let lines: Vec<String> = self
            .store
            .messages_for(&jid)
            .iter()
            .map(|m| {
                let stamp = format_stamp(m.timestamp).replace(' ', ", ");
                if m.kind == MessageKind::System {
                    return format!("{stamp} - {}", m.text);
                }
                let who = if m.from_me {
                    me.clone()
                } else if m.sender.is_empty() {
                    name.clone()
                } else {
                    m.sender.clone()
                };
                format!(
                    "{stamp} - {who}: {}",
                    self.store.named_mentions(&copy_body(m))
                )
            })
            .collect();
        let text = lines.join("\n");
        let file_name = format!(
            "WhatsApp Chat - {}.txt",
            name.chars()
                .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
                .collect::<String>()
        );
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_file_name(&file_name)
                .add_filter("Text", &["txt"])
                .save_file();
            if let Some(path) = picked
                && let Err(e) = std::fs::write(&path, text)
            {
                eprintln!("[export] write failed: {e}");
            }
        });
    }

    // ---- drag selection ----

    // The pointer moved while pressed on a row's background: every row
    // between the anchor and the pointer joins the selection.
    pub(super) fn drag_move(&mut self, y: f32) {
        let Some((anchor_id, anchor_y)) = self.drag_anchor.clone() else {
            return;
        };
        if (y - anchor_y).abs() < 8.0 && !self.select_mode {
            return;
        }
        if let Some(target) = row_at(&self.row_geom, self.geom_epoch, y) {
            self.select_between(&anchor_id, &target);
        }
    }

    // A drag that began on a bubble's text. It stays a text selection until
    // the pointer reaches another message, then picks whole messages.
    pub(super) fn text_drag(&mut self, from_y: f32, to_y: f32) {
        if self.drag_anchor.is_none() {
            let Some(anchor) = row_at(&self.row_geom, self.geom_epoch, from_y) else {
                return;
            };
            self.drag_anchor = Some((anchor, from_y));
        }
        let Some((anchor_id, _)) = self.drag_anchor.clone() else {
            return;
        };
        let Some(target) = row_at(&self.row_geom, self.geom_epoch, to_y) else {
            return;
        };
        if !self.select_mode {
            if target == anchor_id {
                return;
            }
            // Ctrl+C has to reach the window, not the bubble being left.
            self.ui.invoke_focus_messages();
        }
        self.select_between(&anchor_id, &target);
    }

    // By position in the conversation rather than on screen, so rows that
    // scrolled out of view during the drag stay selected.
    fn select_between(&mut self, anchor: &str, target: &str) {
        let Some(jid) = self.current_jid.clone() else {
            return;
        };
        let ordered: Vec<(&str, bool)> = self
            .store
            .messages_for(&jid)
            .iter()
            .map(|m| (m.id.as_str(), m.kind != MessageKind::System))
            .collect();
        let ids = ids_between(&ordered, anchor, target);
        if !ids.is_empty() && ids != self.selected {
            self.set_selection(ids);
            self.ui.set_select_count(self.selected.len() as i32);
        }
    }

    pub(super) fn set_selection(&mut self, ids: Vec<String>) {
        if !self.select_mode {
            self.select_mode = true;
            self.ui.set_select_mode(true);
            self.ui.set_chat_menu_open(false);
            self.ui.set_react_bar_id("".into());
        }
        let previous = std::mem::replace(&mut self.selected, ids);
        for id in &previous {
            if !self.selected.contains(id) {
                self.patch_row(id, |row| row.selected = false);
            }
        }
        let now = self.selected.clone();
        for id in &now {
            if !previous.contains(id) {
                self.patch_row(id, |row| row.selected = true);
            }
        }
        self.ui.set_select_count(self.selected.len() as i32);
    }
}

// The row under `y`, or the closest one when `y` falls between two or
// beyond the loaded ones. Only rows placed since the last scroll count.
fn row_at(geom: &HashMap<String, (f32, f32, u32)>, epoch: u32, y: f32) -> Option<String> {
    geom.iter()
        .filter(|(_, (_, _, placed))| *placed == epoch)
        .map(|(id, (top, height, _))| {
            let distance = (top - y).max(y - (top + height)).max(0.0);
            (distance, id)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)))
        .map(|(_, id)| id.clone())
}

// Selectable ids from `anchor` to `target`, whichever comes first, in
// conversation order. `ordered` pairs each id with whether it can be picked.
fn ids_between(ordered: &[(&str, bool)], anchor: &str, target: &str) -> Vec<String> {
    let find = |id: &str| ordered.iter().position(|(known, _)| *known == id);
    let (Some(a), Some(b)) = (find(anchor), find(target)) else {
        return Vec::new();
    };
    ordered[a.min(b)..=a.max(b)]
        .iter()
        .filter(|(_, selectable)| *selectable)
        .map(|(id, _)| id.to_string())
        .collect()
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    fn rows() -> HashMap<String, (f32, f32, u32)> {
        HashMap::from([
            ("a".to_string(), (0.0, 40.0, 7)),
            ("b".to_string(), (50.0, 40.0, 7)),
            ("stale".to_string(), (0.0, 500.0, 6)),
        ])
    }

    #[test]
    fn the_pointer_picks_the_row_under_or_nearest_to_it() {
        assert_eq!(row_at(&rows(), 7, 10.0).as_deref(), Some("a"));
        assert_eq!(row_at(&rows(), 7, 48.0).as_deref(), Some("b"));
        assert_eq!(row_at(&rows(), 7, 900.0).as_deref(), Some("b"));
        assert_eq!(row_at(&rows(), 7, -30.0).as_deref(), Some("a"));
        assert_eq!(row_at(&rows(), 9, 10.0), None);
    }

    #[test]
    fn a_range_runs_in_conversation_order_in_both_directions() {
        let ordered = [("1", true), ("sys", false), ("2", true), ("3", true)];
        assert_eq!(ids_between(&ordered, "1", "2"), ["1", "2"]);
        assert_eq!(ids_between(&ordered, "3", "1"), ["1", "2", "3"]);
        assert!(ids_between(&ordered, "1", "gone").is_empty());
    }
}
