use url::Url;

use crate::{Organization, OrganizationId, ServerUrl};

/// What to do with a link that asks for a new window.
///
/// The app never opens another window. A page in one would look like a part of
/// the app, without an address bar to show that it isn't.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkAction {
    /// Go to it in the page of this organization.
    Show(OrganizationId),
    /// Open it with the app that the system uses for it.
    OpenExternally,
    /// Open it through a page in the browser.
    ///
    /// Opening a link with an unusual scheme can start any program on the
    /// computer. Browsers know which ones to warn about, so this leaves it to
    /// them. See CVE-2020-10857.
    OfferInBrowser,
    /// Save it with the organization's login, which the browser may not have.
    Download,
    Ignore,
}

impl LinkAction {
    /// Decides about a link in the page of `organization`. If several of
    /// `organizations` have its address, it opens in the first one.
    #[must_use]
    pub fn for_new_window<'list>(
        organizations: impl IntoIterator<Item = &'list Organization>,
        organization: &'list Organization,
        url: &Url,
    ) -> Self {
        if let Some(target_id) = organization_shown_at(organizations, organization, url) {
            return Self::Show(target_id);
        }
        match url.scheme() {
            "http" | "https" if is_uploaded_file(&organization.url, url) => Self::Download,
            "http" | "https" | "mailto" => Self::OpenExternally,
            // The first ones only have a meaning inside the page that made them.
            // WebView2 asks for the last one when the user presses Ctrl+U.
            "about" | "blob" | "data" | "javascript" | "view-source" => Self::Ignore,
            _ => Self::OfferInBrowser,
        }
    }
}

/// Finds the organization that shows an address. This is the one with the link
/// if possible, because the user can have several accounts on one server.
fn organization_shown_at<'list>(
    organizations: impl IntoIterator<Item = &'list Organization>,
    with_link: &'list Organization,
    url: &Url,
) -> Option<OrganizationId> {
    let target = organizations
        .into_iter()
        .find(|organization| is_in_web_app(&organization.url, url))?;
    // This is also so while only one of them has followed their server to a new
    // address.
    let shown = if target.has_same_server(with_link) {
        with_link
    } else {
        target
    };
    Some(shown.organization_id)
}

/// The address of a view, in the page of an organization that shows it. If the
/// server moves, the page can still have the old address.
#[must_use]
pub fn address_in(organization: &Organization, url: &Url) -> Url {
    let mut address = organization.url.as_url().clone();
    address.set_fragment(url.fragment());
    address
}

/// Whether the link is to a message or another view of the web app, and not to
/// another page on the server.
///
/// With a query or a password, a web view would load the web app again.
fn is_in_web_app(organization_url: &ServerUrl, url: &Url) -> bool {
    organization_url.contains(url)
        && url.path() == "/"
        && url.fragment().is_some_and(|fragment| !fragment.is_empty())
        && url.query().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

/// Whether an address is a file that someone sent in the organization.
#[must_use]
pub fn is_uploaded_file(organization_url: &ServerUrl, url: &Url) -> bool {
    organization_url.contains(url) && url.path().starts_with("/user_uploads/")
}

/// Whether a page or a frame in it may go to an address.
///
/// Leaving the organization's site is allowed, because some organizations log
/// in through another one. A page there can't use the app's commands, which
/// are only given to the organization's own origin.
///
/// On Linux, a download also comes here. The web app makes some files itself,
/// such as the settings of a bot, and those have a `data` address. Web views
/// don't let a page go to one in any other way, except in a frame without
/// access to anything.
#[must_use]
pub fn may_navigate(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data")
}

/// Whether an address belongs in the page of another organization than the one
/// that goes there.
#[must_use]
pub fn is_for_another_page<'list>(
    organizations: impl IntoIterator<Item = &'list Organization>,
    organization: &'list Organization,
    url: &Url,
) -> bool {
    organization_shown_at(organizations, organization, url)
        .is_some_and(|target_id| target_id != organization.organization_id)
}

/// A page that goes to a link with an unusual scheme.
///
/// The browser asks the user first, or shows an error. The link on the page is
/// for one that does neither.
///
/// A browser opens a `file` without a question, because this page is one too. So
/// the user has to click on such a link.
#[must_use]
pub fn link_page(url: &Url) -> String {
    let is_file = url.scheme() == "file";
    let url = escape_html(url.as_str());
    let refresh = if is_file {
        String::new()
    } else {
        format!("<meta http-equiv=\"refresh\" content=\"0; url={url}\">\n")
    };
    format!(
        "<!doctype html>\n\
         <meta charset=\"utf-8\">\n\
         {refresh}\
         <title>Zulip</title>\n\
         <p><a href=\"{url}\">{url}</a></p>\n"
    )
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OrganizationList, ServerInfo};

    fn organizations() -> OrganizationList {
        let mut organizations = OrganizationList::default();
        for url in ["https://chat.example.com", "https://zulip.example.com"] {
            organizations.add(ServerInfo {
                url: url.parse().unwrap(),
                name: "Example".to_owned(),
                icon_url: None,
                zulip_version: None,
                zulip_feature_level: 0,
            });
        }
        organizations
    }

    /// What happens to a link in the page of the last organization.
    fn action_in(organizations: &OrganizationList, url: &str) -> LinkAction {
        let organization = organizations.iter().last().unwrap();
        LinkAction::for_new_window(organizations, organization, &url.parse().unwrap())
    }

    fn action(url: &str) -> LinkAction {
        action_in(&organizations(), url)
    }

    #[test]
    fn links_to_messages_stay_in_the_app() {
        let organizations = organizations();

        assert_eq!(
            action_in(
                &organizations,
                "https://zulip.example.com/#narrow/channel/1"
            ),
            LinkAction::Show(organizations.id_at(1).unwrap())
        );
        assert_eq!(
            action_in(&organizations, "https://chat.example.com/#narrow/channel/1"),
            LinkAction::Show(organizations.id_at(0).unwrap())
        );
    }

    #[test]
    fn web_and_mail_links_open_externally() {
        for url in [
            "https://example.org/a",
            "http://example.org/a",
            "mailto:iago@zulip.com",
            "https://zulip.example.com/help/",
            "https://zulip.example.com/",
            "https://unknown.example.com/#narrow/channel/1-general",
            "https://chat.example.com/#",
            "https://chat.example.com/?#inbox",
            "https://chat.example.com/?a=b#narrow/channel/1-general",
            "https://iago@chat.example.com/#narrow/channel/1-general",
            "https://:secret@chat.example.com/#narrow/channel/1-general",
        ] {
            assert_eq!(action(url), LinkAction::OpenExternally, "{url}");
        }
    }

    #[test]
    fn only_the_organizations_own_uploads_are_downloaded() {
        assert_eq!(
            action("https://zulip.example.com/user_uploads/2/ab/report.pdf"),
            LinkAction::Download
        );
        for url in [
            "https://other.example.com/user_uploads/2/ab/report.pdf",
            "http://zulip.example.com/user_uploads/2/ab/report.pdf",
            "https://zulip.example.com/help/#/user_uploads/2/ab/report.pdf",
        ] {
            assert_eq!(action(url), LinkAction::OpenExternally, "{url}");
        }
    }

    #[test]
    fn other_programs_are_never_started_directly() {
        for url in [
            "file:///Applications/Calculator.app",
            "smb://server/share",
            "zoommtg://join",
        ] {
            assert_eq!(action(url), LinkAction::OfferInBrowser, "{url}");
        }
    }

    #[test]
    fn links_that_belong_to_a_page_are_ignored() {
        for url in [
            "about:blank",
            "javascript:alert(1)",
            "data:text/html,hello",
            "blob:https://zulip.example.com/5c0d",
        ] {
            assert_eq!(action(url), LinkAction::Ignore, "{url}");
        }
    }

    #[test]
    fn a_key_for_the_source_of_a_page_does_not_open_the_browser() {
        assert_eq!(
            action("view-source:https://zulip.example.com/"),
            LinkAction::Ignore
        );
    }

    #[test]
    fn a_page_cannot_go_to_the_app_or_the_computer() {
        for url in [
            "https://zulip.example.com/",
            "https://login.example.org/",
            "about:srcdoc",
            "data:application/octet-stream;charset=utf-8,%5Bapi%5D",
        ] {
            assert!(may_navigate(&url.parse().unwrap()), "{url}");
        }
        for url in [
            "file:///etc/passwd",
            "tauri://localhost",
            "smb://server/share",
        ] {
            assert!(!may_navigate(&url.parse().unwrap()), "{url}");
        }
    }

    #[test]
    fn a_page_does_not_turn_into_another_organization() {
        let organizations = organizations();
        let here = organizations.iter().last().unwrap();
        let is_elsewhere =
            |url: &str| is_for_another_page(&organizations, here, &url.parse().unwrap());

        assert!(is_elsewhere("https://chat.example.com/#narrow/channel/1"));
        for url in [
            "https://zulip.example.com/#narrow/channel/1",
            "https://zulip.example.com/",
            // A server can log in through another one.
            "https://chat.example.com/login/",
            "https://login.example.org/#a",
        ] {
            assert!(!is_elsewhere(url), "{url}");
        }
    }

    #[test]
    fn a_link_to_its_own_server_stays_in_an_account() {
        let mut organizations = organizations();
        let info = ServerInfo::not_yet_known("https://chat.example.com".parse().unwrap());
        let second_account = organizations.add(info);
        let link = "https://chat.example.com/#narrow/channel/1";

        assert_eq!(
            action_in(&organizations, link),
            LinkAction::Show(second_account)
        );
        for organization in &organizations {
            assert_eq!(
                is_for_another_page(&organizations, organization, &link.parse().unwrap()),
                organization.url.to_string() == "https://zulip.example.com"
            );
        }
    }

    #[test]
    fn a_link_stays_in_its_account_while_the_server_moves() {
        const OLD: &str = "https://zulip.example.com/#narrow/channel/1";
        const NEW: &str = "https://moved.example.com/#narrow/channel/1";
        let mut organizations = organizations();
        let [other, moved] = [0, 1].map(|position| organizations.id_at(position).unwrap());
        let info = ServerInfo::not_yet_known("https://zulip.example.com".parse().unwrap());
        let not_moved = organizations.add(info);
        organizations.relocate(moved, "https://moved.example.com".parse().unwrap());

        for (with_link, link, target, address) in [
            (moved, NEW, moved, NEW),
            (moved, OLD, moved, NEW),
            (not_moved, NEW, not_moved, OLD),
            (not_moved, OLD, not_moved, OLD),
            (other, NEW, moved, NEW),
            (other, OLD, not_moved, OLD),
        ] {
            let url = link.parse().unwrap();
            let organization = organizations.get(with_link).unwrap();
            assert_eq!(
                LinkAction::for_new_window(&organizations, organization, &url),
                LinkAction::Show(target)
            );
            assert_eq!(
                is_for_another_page(&organizations, organization, &url),
                target != with_link
            );
            let shown = address_in(organizations.get(target).unwrap(), &url);
            assert_eq!(shown.as_str(), address);
        }
    }

    #[test]
    fn a_link_cannot_add_html_to_the_page() {
        let page = link_page(&r#"zoommtg:"><script>alert('a&b')</script>"#.parse().unwrap());

        assert!(!page.contains("<script>"));
        assert!(page.contains("&quot;&gt;&lt;script&gt;alert(&#39;a&amp;b&#39;)"));
    }

    #[test]
    fn only_the_user_opens_a_file() {
        let refreshes = |url: &str| {
            let page = link_page(&url.parse().unwrap());
            assert!(page.contains(&format!("<a href=\"{url}\">")), "{url}");
            page.contains("http-equiv=\"refresh\"")
        };

        assert!(refreshes("zoommtg://join"));
        assert!(!refreshes("file:///home/iago/notes.txt"));
        assert!(!refreshes("file://server/share/notes.txt"));
    }
}
