//! Visible Codex CLI 0.177.1 pickers. The caller also checks the OSC 7501 status.

use crate::dialog::Choice;
use serde_json::{json, Value};

pub(crate) const CANCEL_LABEL: &str = "No, and tell Codex what to do differently";

const SHELL: &str = "Would you like to run the following command?";
const GRANT: &str = "Would you like to grant these permissions?";
const EDIT: &str = "Would you like to make the following edits?";
const TRUST: &str = "Folder access";
const UPDATE: &str = "Update available · ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Permission,
    Trust,
    Update,
}

impl Kind {
    pub(crate) fn status_kind(self) -> &'static str {
        match self {
            Self::Permission | Self::Trust => "permission",
            Self::Update => "question",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dialog {
    pub kind: Kind,
    pub title: String,
    subject: String,
    trust_directory: Option<String>,
    pub options: Vec<String>,
    pub cursor: usize,
}

impl Dialog {
    pub(crate) fn target(&self, choice: Choice) -> Option<usize> {
        let labels: &[&str] = match (self.kind, self.title.as_str(), choice) {
            (Kind::Trust, _, _)
            | (Kind::Update, _, Choice::AllowOnce)
            | (Kind::Permission, EDIT | GRANT, Choice::AllowOnce) => return None,
            (Kind::Update, _, Choice::DenyOnce) => &["Skip"],
            (_, GRANT, Choice::DenyOnce) => &["No, continue without permissions"],
            (_, _, Choice::AllowOnce) => &["Yes, proceed"],
            (_, _, Choice::DenyOnce) => {
                // Prefer a plain denial when the app server offers one.
                &["No, continue without running it", CANCEL_LABEL]
            }
        };
        labels.iter().find_map(|label| {
            let mut matches = self.options.iter().enumerate().filter(|(_, row)| {
                *row == label
                    || match *label {
                        "Yes, proceed" => *row == "Yes, proceed (y)",
                        CANCEL_LABEL => *row == "No, and tell Codex what to do differently (esc)",
                        _ => false,
                    }
            });
            let (index, _) = matches.next()?;
            matches.next().is_none().then_some(index)
        })
    }

    pub(crate) fn trust_target(&self, selection: &str, directory: &str) -> Option<usize> {
        if self.kind != Kind::Trust || self.trust_directory.as_deref() != Some(directory) {
            return None;
        }
        self.options.iter().position(|option| option == selection)
    }

    pub(crate) fn same_prompt(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.title == other.title
            && self.subject == other.subject
            && self.trust_directory == other.trust_directory
            && self.options == other.options
    }

    pub(crate) fn to_json(&self) -> Value {
        let command = if self.title == SHELL {
            self.subject
                .split_once("\n$ ")
                .map(|(_, command)| command)
                .or_else(|| self.subject.strip_prefix("$ "))
                .expect("a parsed shell picker has exactly one command")
        } else {
            &self.subject
        };
        let kind = match self.kind {
            Kind::Permission => "permission",
            Kind::Trust => "trust",
            Kind::Update => "update",
        };
        let mut out = json!({
            "agent": "codex",
            "kind": kind,
            "title": self.title,
            "command": command,
            "options": self.options,
            "cursor": self.cursor,
            "default_option": 0,
            "requires_operator_confirmation": self.kind == Kind::Trust,
            "choices": {
                "allow_once": self.target(Choice::AllowOnce),
                "deny_once": self.target(Choice::DenyOnce),
            },
        });
        if self.kind == Kind::Trust {
            out["choice_source"] = json!("authenticated_operator");
            out["expected_directory"] = json!(self.trust_directory);
        }
        out
    }
}

/// Require the complete visible picker. Scrollback and partially drawn menus
/// cannot supply either the heading or the footer.
pub(crate) fn parse(screen: &str) -> Option<Dialog> {
    let mut lines: Vec<&str> = screen.trim_end().lines().collect();
    let footer = lines.pop()?.trim();
    let kind = match footer {
        "enter continue · esc back · ^c quit" => Kind::Trust,
        "enter continue · esc skip" => Kind::Update,
        "Press enter to confirm or esc to cancel" => Kind::Permission,
        _ => return None,
    };
    let mut headings = lines.iter().enumerate().filter(|(_, line)| match kind {
        Kind::Permission => matches!(line.trim(), SHELL | GRANT | EDIT),
        Kind::Trust => line.trim() == TRUST,
        Kind::Update => line.trim().starts_with(UPDATE),
    });
    let (heading, _) = headings.next()?;
    // A second heading could be text printed by the command. Never let it
    // replace the real picker heading or supply a forged subject and choices.
    if headings.next().is_some() {
        return None;
    }
    let title = lines[heading].trim();
    let body = &lines[heading + 1..];
    // The menu is the final paragraph before the footer. Numbered text in a
    // command or explanation is part of the subject, not a picker option.
    let end = body.iter().rposition(|line| !line.trim().is_empty())? + 1;
    let first_option = (0..end)
        .rev()
        .take_while(|&i| option(body[i]).is_some() || body[i].starts_with("     "))
        .last()?;
    if first_option == 0 || !body[first_option - 1].trim().is_empty() {
        return None;
    }
    let mut options: Vec<String> = Vec::new();
    let mut cursor = None;
    for line in &body[first_option..end] {
        if let Some((index, selected, label)) = option(line) {
            if index != options.len() + 1 || (selected && cursor.replace(index - 1).is_some()) {
                return None;
            }
            options.push(label.to_string());
        } else {
            // The picker wraps a long label on an indented continuation line.
            if !line.starts_with("     ") {
                return None;
            }
            let last = options.last_mut()?;
            last.push(' ');
            last.push_str(line.trim());
        }
    }
    let cursor = cursor?;
    let subject: Vec<_> = body[..first_option]
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    let mut trust_directory = None;
    let subject = match kind {
        Kind::Permission => {
            if options.len() < 2
                || (title == SHELL
                    && subject.iter().filter(|line| line.starts_with("$ ")).count() != 1)
                || ((title == EDIT || title == GRANT) && subject.is_empty())
            {
                return None;
            }
            subject.join("\n")
        }
        Kind::Trust => {
            if options.len() != 2
                || !matches!(
                    options[0].as_str(),
                    "Trust and continue" | "Open restricted"
                )
                || !matches!(
                    options[1].as_str(),
                    "Back to Agent Command Center" | "Quit" | "Keep current directory"
                )
            {
                return None;
            }
            let details = &body[..first_option];
            let folder = path_row(details, 0)?;
            // Codex can apply trust to a parent Git root. Require that exact
            // displayed path whenever the explanatory note is present.
            let scope = if let Some(note) = details
                .iter()
                .position(|line| line.trim_start().starts_with("Note:"))
            {
                let end = details[note..]
                    .iter()
                    .position(|line| line.trim_end().ends_with("repository root:"))?;
                path_row(details, note + end + 1)?
            } else {
                folder
            };
            trust_directory = Some(scope.to_string());
            folder.to_string()
        }
        Kind::Update => {
            if options.len() != 3
                || !options[0].starts_with("Update now (runs `")
                || options[1] != "Skip"
                || options[2] != "Skip until next version"
            {
                return None;
            }
            String::new()
        }
    };
    Some(Dialog {
        kind,
        title: title.to_string(),
        subject,
        trust_directory,
        options,
        cursor,
    })
}

fn path_row<'a>(rows: &[&'a str], index: usize) -> Option<&'a str> {
    let path = rows.get(index)?.trim();
    // A wrapped path could make the operator confirm a different directory.
    (path.starts_with('/') && rows.get(index + 1)?.trim().is_empty()).then_some(path)
}

fn option(line: &str) -> Option<(usize, bool, &str)> {
    let selected = line.starts_with("› ");
    let row = line
        .strip_prefix("› ")
        .or_else(|| line.strip_prefix("  "))?;
    let (index, label) = row.split_once(". ")?;
    Some((index.parse().ok()?, selected, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Codex CLI 0.177.1 captures, with isolated paths shortened.
    const SHELL_SCREEN: &str = "  Would you like to run the following command?

  Environment: local
  Reason: May I create the isolated verification marker?
  $ /usr/bin/touch /test/marker

› 1. Yes, proceed (y)
  2. Yes, and don't ask again for commands that start with
     `/usr/bin/touch /test/marker` (p)
  3. No, and tell Codex what to do differently (esc)

  Press enter to confirm or esc to cancel";

    const TRUST_SCREEN: &str = "  Folder access
  /test/empty

  Trust this folder? Codex can read, edit, and run files here, subject to your permission settings. Folder settings
  can run code automatically, even without a model request. Continue only if you trust these files. Your trust
  decision will be saved.

› 1. Trust and continue
  2. Back to Agent Command Center

  enter continue · esc back · ^c quit";

    const UPDATE_SCREEN: &str = "  Update available · 0.177.1 → 0.999.0
  Release notes: https://github.com/openai/codex/releases/latest

› 1. Update now (runs `npm install -g @openai/codex`)
  2. Skip
  3. Skip until next version

  enter continue · esc skip";

    #[test]
    fn codex_shell_targets_are_independent_of_the_cursor() {
        let first = parse(SHELL_SCREEN).unwrap();
        assert_eq!(first.kind, Kind::Permission);
        assert_eq!(first.target(Choice::AllowOnce), Some(0));
        assert_eq!(first.target(Choice::DenyOnce), Some(2));
        assert_eq!(first.to_json()["command"], "/usr/bin/touch /test/marker");
        let moved = SHELL_SCREEN.replace("› 1.", "  1.").replace("  2.", "› 2.");
        let moved = parse(&moved).unwrap();
        assert!(moved.same_prompt(&first));
        assert_eq!(moved.cursor, 1);
        assert_eq!(moved.to_json()["default_option"], 0);
    }

    #[test]
    fn codex_recorded_shell_fixture_matches_the_parser() {
        let screen = include_str!("../tests/fixtures/replay/codex/03-permission-dialog.screen.txt");
        let parsed = parse(screen).unwrap();
        assert_eq!(parsed.to_json()["command"], "touch /test/canary_marker.txt");
        assert_eq!(parsed.target(Choice::AllowOnce), Some(0));
        assert_eq!(parsed.target(Choice::DenyOnce), Some(2));
    }

    #[test]
    fn codex_trust_requires_human_input_and_update_only_allows_skip() {
        let trust = parse(TRUST_SCREEN).unwrap();
        assert_eq!(trust.to_json()["choice_source"], "authenticated_operator");
        assert_eq!(
            trust.trust_target("Trust and continue", "/test/empty"),
            Some(0)
        );
        assert_eq!(trust.trust_target("Trust and continue", "/test"), None);
        let parent = TRUST_SCREEN.replace("/test/empty", "/test/empty\n\n  Note: You’re in a subdirectory of a Git project. Trusting will apply to the repository root:\n  /test");
        let parent = parse(&parent).unwrap();
        assert_eq!(parent.trust_target("Trust and continue", "/test"), Some(0));
        assert_eq!(
            parent.trust_target("Trust and continue", "/test/empty"),
            None
        );
        assert_eq!(trust.to_json()["requires_operator_confirmation"], true);
        assert_eq!(trust.target(Choice::AllowOnce), None);
        assert_eq!(trust.target(Choice::DenyOnce), None);
        let update = parse(UPDATE_SCREEN).unwrap();
        assert_eq!(update.target(Choice::AllowOnce), None);
        assert_eq!(update.target(Choice::DenyOnce), Some(1));
    }

    #[test]
    fn codex_refuses_empty_edit_and_grant_subjects() {
        let edit = "  Would you like to make the following edits?\n\n› 1. Yes, proceed (y)\n  2. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel";
        let grant = "  Would you like to grant these permissions?\n\n› 1. Yes, grant these permissions for this turn\n  2. No, continue without permissions\n\n  Press enter to confirm or esc to cancel";
        assert!(parse(edit).is_none());
        assert!(parse(grant).is_none());
        let partial_edit = parse(&edit.replace("\n\n› 1.", "\n  file: /test/a\n\n› 1.")).unwrap();
        let partial_grant =
            parse(&grant.replace("\n\n› 1.", "\n  network access\n\n› 1.")).unwrap();
        assert_eq!(partial_edit.target(Choice::AllowOnce), None);
        assert_eq!(partial_grant.target(Choice::AllowOnce), None);
    }

    #[test]
    fn codex_rejects_an_incomplete_or_ambiguous_picker() {
        assert!(parse(&SHELL_SCREEN.replace("› 1.", "  1.")).is_none());
        assert!(parse(&SHELL_SCREEN.replace("  3.", "› 3.")).is_none());
        assert!(parse(&SHELL_SCREEN.replace("  3.", "  4.")).is_none());
        assert!(parse(&format!("{SHELL_SCREEN}\n› Ask Codex to do anything")).is_none());
        assert!(
            parse(&SHELL_SCREEN.replace("Press enter to confirm or esc to cancel", "")).is_none()
        );
    }

    #[test]
    fn codex_rejects_a_heading_spoofed_inside_the_subject() {
        let spoofed = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ /usr/bin/touch /test/marker\n  Would you like to run the following command?\n  $ /usr/bin/false",
        );
        assert!(parse(&spoofed).is_none());
        assert!(parse(&format!("  Folder access\n{SHELL_SCREEN}")).is_some());
    }

    #[test]
    fn codex_rejects_multiple_shell_commands_and_unmeasured_allow_hints() {
        let multiple = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ /bin/true\n  $ /usr/bin/touch /test/marker",
        );
        assert!(parse(&multiple).is_none());
        let misleading = SHELL_SCREEN.replace("Yes, proceed (y)", "Yes, proceed (always)");
        assert_eq!(parse(&misleading).unwrap().target(Choice::AllowOnce), None);
        let multiline = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ printf '%s'\n  '/test/marker'",
        );
        assert_eq!(
            parse(&multiline).unwrap().to_json()["command"],
            "printf '%s'\n'/test/marker'"
        );
    }

    #[test]
    fn numbered_subject_lines_are_not_options() {
        let numbered = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ /usr/bin/touch /test/marker\n  1. numbered command output\n  2. more command output",
        );
        let dialog = parse(&numbered).unwrap();
        assert!(dialog.subject.contains("1. numbered command output"));
        assert_eq!(dialog.options.len(), 3);
        assert_eq!(dialog.target(Choice::AllowOnce), Some(0));
        assert_eq!(dialog.target(Choice::DenyOnce), Some(2));
    }
}
