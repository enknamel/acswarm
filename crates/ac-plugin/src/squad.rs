//! A squad: characters made to be escorted to level 50 by the character being played, each on an
//! account of its own (one session an account). Making one remembers the accounts in the login
//! store and gives each a fleet entry that creates its character from the [`Template`] and plays it
//! as [`Role::Squad`]; the escort's own entry becomes [`Role::Escort`]. The fleet's Start all
//! followers then logs them in, and fealty swears them into a chain under the escort
//! ([`chain`]). See docs/squad-design.md.

use serde::{Deserialize, Serialize};

use crate::panels::fleet::{entry_of, upsert_entry, Entry};
use crate::servers::Servers;
use crate::{CreateSpec, Role};

/// The settings key the squad's [`Template`] is kept under.
pub const TEMPLATE_KEY: &str = "squad.template";
/// Members a squad may have: with its escort, the 9 a fellowship holds (Fellowship.cs:26).
pub const MAX_MEMBERS: u32 = 8;

/// What each member of a squad is made as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    /// Members, at most [`MAX_MEMBERS`].
    pub count: u32,
    /// The creation template, heritage, sex (`m`/`f`) and town, by the names the Add form offers.
    pub template: String,
    pub heritage: String,
    pub sex: String,
    pub town: String,
}

impl Default for Template {
    fn default() -> Self {
        Template {
            count: MAX_MEMBERS,
            template: "All-School Mage".into(),
            heritage: "Aluvian".into(),
            sex: "m".into(),
            town: "Holtburg".into(),
        }
    }
}

impl Template {
    /// How member `name` is created.
    pub fn create(&self, name: &str) -> CreateSpec {
        let some = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        CreateSpec {
            name: name.to_string(),
            heritage: some(&self.heritage),
            sex: some(&self.sex),
            template: some(&self.template),
            town: some(&self.town),
            strong: false,
        }
    }
}

/// The `n`th member's account and character, from the escort's account and name: "squad" and a
/// count; a character name takes letters and spaces only (A, B, .. H).
pub fn names(escort_account: &str, escort_name: &str, n: u32) -> (String, String) {
    let account: String = escort_account
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase();
    let first: String = escort_name
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == ' ')
        .take(16)
        .collect();
    let first = first.split_whitespace().collect::<Vec<_>>().join(" ");
    (
        format!("{account}squad{n}"),
        format!("{first} Squad {}", crate::mules::letters(n)),
    )
}

/// Put the squad's loot profile ([`ac_client::profile::Profile::squad`]) on `shelf` when it is
/// missing: one the player has since edited stands.
pub fn shelve_profile(shelf: &ac_client::profile::Library) {
    if shelf.get(ac_client::profile::SQUAD).is_some() {
        return;
    }
    if let Err(e) = shelf.put(ac_client::profile::Profile::squad()) {
        tracing::warn!("squad: cannot write the squad's loot profile: {e}");
    }
}

/// The squad of `t` in the order its chain is sworn: A to the escort, B to A, and so on
/// (docs/squad-design.md section 5).
pub fn chain(t: &Template, escort_account: &str, escort_name: &str) -> Vec<crate::fealty::Link> {
    (1..=t.count.min(MAX_MEMBERS))
        .map(|n| {
            let (account, character) = names(escort_account, escort_name, n);
            crate::fealty::Link { account, character }
        })
        .collect()
}

/// Make the squad of `t` on `host` for the escort on `escort_account`, called `escort_name`: a
/// login for each member lacking one and a squad entry for each, the escort's entry an escort's.
/// Answers the accounts made now; one already remembered keeps its password.
pub(crate) fn make(
    t: &Template,
    host: &str,
    escort_account: &str,
    escort_name: &str,
    servers: &mut Servers,
    entries: &mut Vec<Entry>,
) -> Vec<String> {
    let mut made = Vec::new();
    for n in 1..=t.count.min(MAX_MEMBERS) {
        let (account, character) = names(escort_account, escort_name, n);
        let known = servers
            .accounts_for(host)
            .iter()
            .any(|l| l.account.eq_ignore_ascii_case(&account));
        if !known {
            servers.remember(host, &account, &crate::mules::password(), &character);
            made.push(account.clone());
        }
        upsert_entry(
            entries,
            Entry {
                host: host.to_string(),
                account,
                role: Role::Squad,
                create: Some(t.create(&character)),
            },
        );
    }
    let escort = entry_of(entries, host, escort_account)
        .cloned()
        .unwrap_or_else(|| Entry {
            host: host.to_string(),
            account: escort_account.to_string(),
            ..Default::default()
        });
    upsert_entry(
        entries,
        Entry {
            role: Role::Escort,
            ..escort
        },
    );
    made
}

#[cfg(test)]
mod tests;
