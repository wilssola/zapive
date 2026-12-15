use chrono::NaiveDate;

use crate::frontend::i18n::{Locale, current_locale, tr};
use crate::update::ReleaseNote;

fn tr_one(key: &str, arg: &str) -> String {
    tr(key).replacen("{}", arg, 1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Available,
    Downloading,
    Installed,
    Failed,
}

impl UpdatePhase {
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => Self::Available,
            2 => Self::Downloading,
            3 => Self::Installed,
            4 => Self::Failed,
            _ => Self::Idle,
        }
    }

    pub fn code(self) -> i32 {
        match self {
            Self::Idle => 0,
            Self::Available => 1,
            Self::Downloading => 2,
            Self::Installed => 3,
            Self::Failed => 4,
        }
    }

    pub fn is_visible(self) -> bool {
        self != Self::Idle
    }

    pub fn applies_update(self) -> bool {
        matches!(self, Self::Available | Self::Failed)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateVm {
    pub phase: UpdatePhase,
    pub version: String,
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerAction {
    Install,
    Retry,
    Restart,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateBannerVm {
    pub title: String,
    pub detail: String,
    pub failed: bool,
    pub action: Option<BannerAction>,
    pub action_label: String,
    pub news_label: String,
}

pub fn update_banner(update: &UpdateVm) -> Option<UpdateBannerVm> {
    let (title, detail, failed, action) = match update.phase {
        UpdatePhase::Idle => return None,
        UpdatePhase::Available => (
            tr("update.status.available"),
            tr_one("update.version.available", &update.version),
            false,
            Some(BannerAction::Install),
        ),
        UpdatePhase::Downloading => (
            tr("update.status.downloading"),
            tr_one("update.version.downloading", &update.version),
            false,
            None,
        ),
        UpdatePhase::Installed => (
            tr("update.status.installed"),
            tr_one("update.version.restart_required", &update.version),
            false,
            Some(BannerAction::Restart),
        ),
        UpdatePhase::Failed => (
            tr("update.status.failed"),
            update.error.clone(),
            true,
            Some(BannerAction::Retry),
        ),
    };
    let action_label = match action {
        Some(BannerAction::Install) => tr("update.action.install"),
        Some(BannerAction::Retry) => tr("update.action.retry"),
        Some(BannerAction::Restart) => tr("update.action.restart"),
        None => String::new(),
    };
    Some(UpdateBannerVm {
        title,
        detail,
        failed,
        action,
        action_label,
        news_label: tr("update.whats_new.title"),
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseVm {
    pub tag: String,
    pub date: String,
    pub notes: String,
    pub installed: bool,
    pub newer: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangelogVm {
    pub releases: Vec<ReleaseVm>,
    pub loading: bool,
    pub more: bool,
    pub error: String,
    pub has_new: bool,
    pub verified: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangelogStatus {
    pub loading: bool,
    pub more: bool,
    pub error: String,
    pub verified: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoticesVm {
    pub loading: bool,
    pub error: bool,
    pub up_to_date: bool,
    pub notes_unavailable: bool,
    pub load_older: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FooterVm {
    pub retry: bool,
    pub update: bool,
    pub downloading: bool,
    pub restart: bool,
}

pub fn release_vms(
    notes: &[ReleaseNote],
    current_version: &str,
    is_newer: impl Fn(&str) -> bool,
) -> Vec<ReleaseVm> {
    notes
        .iter()
        .map(|note| ReleaseVm {
            tag: note.tag.clone(),
            date: format_release_date(&note.date, current_locale()),
            notes: note.notes.clone(),
            installed: note.tag.trim_start_matches('v') == current_version,
            newer: is_newer(&note.tag),
        })
        .collect()
}

pub fn merge_release_page(
    existing: Vec<ReleaseNote>,
    page: Vec<ReleaseNote>,
    first_page: bool,
) -> Vec<ReleaseNote> {
    let mut releases = if first_page { Vec::new() } else { existing };
    for release in page {
        if !releases.iter().any(|known| known.tag == release.tag) {
            releases.push(release);
        }
    }
    releases
}

pub fn changelog_vm(releases: Vec<ReleaseVm>, status: ChangelogStatus) -> ChangelogVm {
    let has_new = releases.iter().any(|release| release.newer);
    ChangelogVm {
        releases,
        loading: status.loading,
        more: status.more,
        error: status.error,
        has_new,
        verified: status.verified,
    }
}

pub fn notices(changelog: &ChangelogVm, update: UpdatePhase) -> NoticesVm {
    NoticesVm {
        loading: changelog.loading,
        error: !changelog.error.is_empty(),
        up_to_date: changelog.verified && !changelog.has_new && update == UpdatePhase::Idle,
        notes_unavailable: !changelog.loading && !changelog.has_new && update.is_visible(),
        load_older: changelog.more && changelog.has_new,
    }
}

pub fn footer_actions(changelog: &ChangelogVm, update: UpdatePhase) -> FooterVm {
    FooterVm {
        retry: !changelog.error.is_empty(),
        update: update.applies_update(),
        downloading: update == UpdatePhase::Downloading,
        restart: update == UpdatePhase::Installed,
    }
}

pub fn installed_version_label(app_version: &str) -> String {
    tr_one("update.release.installed_version", app_version)
}

pub fn new_in_label(tag: &str) -> String {
    tr_one("update.release.new_in", tag)
}

pub fn notes_unavailable_label(update_version: &str) -> String {
    tr_one("update.release.notes_unavailable", update_version)
}

pub fn format_release_date(raw: &str, locale: Locale) -> String {
    match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        Ok(date) => match locale {
            Locale::Pt => date.format("%d/%m/%Y").to_string(),
            _ => date.format("%b %-d, %Y").to_string(),
        },
        Err(_) => raw.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(tag: &str, date: &str) -> ReleaseNote {
        ReleaseNote {
            tag: tag.into(),
            date: date.into(),
            notes: format!("notes {tag}"),
        }
    }

    fn tags(notes: &[ReleaseNote]) -> Vec<&str> {
        notes.iter().map(|note| note.tag.as_str()).collect()
    }

    fn release(newer: bool) -> ReleaseVm {
        ReleaseVm {
            tag: "v2.0.0".into(),
            newer,
            ..ReleaseVm::default()
        }
    }

    #[test]
    fn phase_codes_round_trip() {
        for phase in [
            UpdatePhase::Idle,
            UpdatePhase::Available,
            UpdatePhase::Downloading,
            UpdatePhase::Installed,
            UpdatePhase::Failed,
        ] {
            assert_eq!(UpdatePhase::from_code(phase.code()), phase);
        }
        assert_eq!(UpdatePhase::from_code(9), UpdatePhase::Idle);
        assert_eq!(UpdatePhase::from_code(-1), UpdatePhase::Idle);
    }

    #[test]
    fn applies_update_only_when_available_or_failed() {
        assert!(UpdatePhase::Available.applies_update());
        assert!(UpdatePhase::Failed.applies_update());
        assert!(!UpdatePhase::Downloading.applies_update());
        assert!(!UpdatePhase::Installed.applies_update());
        assert!(!UpdatePhase::Idle.applies_update());
    }

    #[test]
    fn idle_has_no_banner() {
        let update = UpdateVm::default();
        assert_eq!(update_banner(&update), None);
    }

    #[test]
    fn banner_actions_follow_phase() {
        let available = UpdateVm {
            phase: UpdatePhase::Available,
            version: "2.0.0".into(),
            error: String::new(),
        };
        assert_eq!(
            update_banner(&available).and_then(|banner| banner.action),
            Some(BannerAction::Install)
        );
        let downloading = UpdateVm {
            phase: UpdatePhase::Downloading,
            ..available.clone()
        };
        assert_eq!(
            update_banner(&downloading).and_then(|banner| banner.action),
            None
        );
        let installed = UpdateVm {
            phase: UpdatePhase::Installed,
            ..available.clone()
        };
        assert_eq!(
            update_banner(&installed).and_then(|banner| banner.action),
            Some(BannerAction::Restart)
        );
        let failed = UpdateVm {
            phase: UpdatePhase::Failed,
            version: "2.0.0".into(),
            error: "boom".into(),
        };
        let banner = update_banner(&failed).expect("failed banner");
        assert!(banner.failed);
        assert_eq!(banner.action, Some(BannerAction::Retry));
        assert_eq!(banner.detail, "boom");
    }

    #[test]
    fn release_vms_flag_installed_and_newer() {
        let notes = vec![note("v1.0.0", "2026-01-02"), note("v2.0.0", "2026-02-03")];
        let vms = release_vms(&notes, "1.0.0", |tag| tag == "v2.0.0");
        assert!(vms[0].installed);
        assert!(!vms[0].newer);
        assert!(!vms[1].installed);
        assert!(vms[1].newer);
    }

    #[test]
    fn merge_first_page_replaces_and_later_pages_append_unique() {
        let first = merge_release_page(
            vec![note("v9", "2026-01-01")],
            vec![note("v2", "2026-01-02"), note("v1", "2026-01-01")],
            true,
        );
        assert_eq!(tags(&first), ["v2", "v1"]);
        let next = merge_release_page(
            first,
            vec![note("v1", "2026-01-01"), note("v0", "2025-12-31")],
            false,
        );
        assert_eq!(tags(&next), ["v2", "v1", "v0"]);
    }

    #[test]
    fn changelog_has_new_from_releases() {
        let status = ChangelogStatus {
            verified: true,
            ..ChangelogStatus::default()
        };
        assert!(!changelog_vm(vec![release(false)], status.clone()).has_new);
        assert!(changelog_vm(vec![release(true)], status).has_new);
    }

    #[test]
    fn notices_up_to_date_only_when_verified_and_idle() {
        let verified = changelog_vm(
            Vec::new(),
            ChangelogStatus {
                verified: true,
                ..ChangelogStatus::default()
            },
        );
        assert!(notices(&verified, UpdatePhase::Idle).up_to_date);
        assert!(!notices(&verified, UpdatePhase::Available).up_to_date);
        assert!(notices(&verified, UpdatePhase::Available).notes_unavailable);
    }

    #[test]
    fn notices_load_older_needs_new_releases() {
        let more = changelog_vm(
            vec![release(false)],
            ChangelogStatus {
                more: true,
                ..ChangelogStatus::default()
            },
        );
        assert!(!notices(&more, UpdatePhase::Idle).load_older);
        let more_new = changelog_vm(
            vec![release(true)],
            ChangelogStatus {
                more: true,
                ..ChangelogStatus::default()
            },
        );
        assert!(notices(&more_new, UpdatePhase::Idle).load_older);
    }

    #[test]
    fn footer_retry_on_error_and_restart_once_installed() {
        let failed = changelog_vm(
            Vec::new(),
            ChangelogStatus {
                error: "offline".into(),
                ..ChangelogStatus::default()
            },
        );
        assert!(footer_actions(&failed, UpdatePhase::Idle).retry);
        let installed = changelog_vm(Vec::new(), ChangelogStatus::default());
        assert!(footer_actions(&installed, UpdatePhase::Installed).restart);
        assert!(footer_actions(&installed, UpdatePhase::Downloading).downloading);
    }

    #[test]
    fn invalid_dates_are_kept_verbatim() {
        assert_eq!(format_release_date("someday", Locale::En), "someday");
        assert_eq!(format_release_date("2026-02-03", Locale::Pt), "03/02/2026");
        assert_eq!(format_release_date("2026-02-03", Locale::En), "Feb 3, 2026");
    }
}
