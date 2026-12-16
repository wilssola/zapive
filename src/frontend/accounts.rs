#![allow(dead_code)]

// Toolkit-neutral account switcher rows (no slint/gpui). Same naming rules as
// `bridge::accounts::refresh_accounts`: stored name, else the formatted phone
// number, else the "new account" label; `detail` repeats the number only when
// the name is something else.
use super::chat_list::{color_idx_of, initial_of};
use super::i18n::tr;
use crate::store::format_number;
use crate::vault::{Account, MAX_ACCOUNTS};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct AccountItem {
    pub id: String,
    pub name: String,
    // The phone number, when `name` is something else.
    pub detail: String,
    pub initial: String,
    pub color_idx: usize,
    pub active: bool,
}

impl std::fmt::Debug for AccountItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountItem")
            .field("id", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("detail", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("active", &self.active)
            .finish()
    }
}

pub fn account_item(account: &Account, active_id: &str) -> AccountItem {
    let number = if account.jid.is_empty() {
        String::new()
    } else {
        format_number(&account.jid)
    };
    let name = if !account.name.is_empty() {
        account.name.clone()
    } else if !number.is_empty() {
        number.clone()
    } else {
        tr("account.new")
    };
    AccountItem {
        id: account.id.clone(),
        initial: initial_of(&name),
        detail: if name == number {
            String::new()
        } else {
            number
        },
        name,
        color_idx: color_idx_of(&account.jid),
        active: account.id == active_id,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountsVm {
    pub rows: Vec<AccountItem>,
    pub can_add: bool,
}

impl AccountsVm {
    pub fn active(&self) -> Option<&AccountItem> {
        self.rows.iter().find(|row| row.active)
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }
}

pub fn accounts(list: &[Account], active_id: &str) -> AccountsVm {
    AccountsVm {
        rows: list
            .iter()
            .map(|account| account_item(account, active_id))
            .collect(),
        can_add: list.len() < MAX_ACCOUNTS,
    }
}

// The single account the demo shows (same as `demo::populate`).
pub fn demo_accounts(en: bool) -> AccountsVm {
    AccountsVm {
        rows: vec![AccountItem {
            id: "demo".into(),
            name: if en {
                "Demo Account".into()
            } else {
                "Conta de demonstração".into()
            },
            detail: String::new(),
            initial: "D".into(),
            color_idx: 1,
            active: true,
        }],
        can_add: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, jid: &str, name: &str) -> Account {
        Account {
            id: id.into(),
            jid: jid.into(),
            name: name.into(),
        }
    }

    #[test]
    fn named_account_keeps_number_as_detail() {
        let a = account("a1", "5538920006927@s.whatsapp.net", "Ana");
        let item = account_item(&a, "a1");
        assert_eq!(item.name, "Ana");
        assert_eq!(item.detail, "+55 38 92000-6927");
        assert_eq!(item.initial, "A");
        assert!(item.active);
        assert_eq!(item.color_idx, color_idx_of(&a.jid));
    }

    #[test]
    fn unnamed_account_uses_number_without_detail() {
        let a = account("a2", "5538920006927@s.whatsapp.net", "");
        let item = account_item(&a, "other");
        assert_eq!(item.name, "+55 38 92000-6927");
        assert_eq!(item.detail, "");
        assert_eq!(item.initial, "+");
        assert!(!item.active);
    }

    #[test]
    fn fresh_slot_is_labelled_new() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let item = account_item(&account("a3", "", ""), "a3");
        assert_eq!(item.name, tr("account.new"));
        assert_ne!(item.name, "account.new");
        assert_eq!(item.detail, "");
    }

    #[test]
    fn lid_account_has_no_number() {
        let a = account("a4", "1000000000001@lid", "Bia");
        let item = account_item(&a, "a4");
        assert_eq!(item.detail, "");
    }

    #[test]
    fn can_add_stops_at_the_limit() {
        let list: Vec<Account> = (0..MAX_ACCOUNTS)
            .map(|i| account(&format!("a{i}"), "", "x"))
            .collect();
        let vm = accounts(&list, "a1");
        assert!(!vm.can_add);
        assert_eq!(vm.count(), MAX_ACCOUNTS);
        assert_eq!(vm.active().unwrap().id, "a1");
        assert!(accounts(&list[..2], "none").can_add);
        assert!(accounts(&[], "").active().is_none());
    }

    #[test]
    fn demo_account_is_active_and_localized() {
        let en = demo_accounts(true);
        assert_eq!(en.active().unwrap().name, "Demo Account");
        assert_eq!(demo_accounts(false).rows[0].name, "Conta de demonstração");
    }
}
