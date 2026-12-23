//! The measured Codex CLI 0.177.1 shell permission picker. The caller also checks OSC 7501.

pub const SHELL: &str = "Would you like to run the following command?";
const CANCEL_LABEL: &str = "No, and tell Codex what to do differently";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexDialog {
    pub command: String,
    pub options: Vec<String>,
    pub cursor: usize,
}

impl CodexDialog {
    pub fn same_prompt(&self, other: &Self) -> bool {
        self.command == other.command && self.options == other.options
    }
}

/// Require the complete visible picker. Scrollback and partially drawn menus
/// cannot supply either the heading or the footer.
pub fn parse(screen: &str) -> Result<CodexDialog, String> {
    parse_inner(screen).map_err(|err| err.to_string())
}

fn parse_inner(screen: &str) -> Result<CodexDialog, &'static str> {
    let mut lines: Vec<&str> = screen.trim_end().lines().collect();
    if lines
        .pop()
        .is_none_or(|line| line.trim() != "Press enter to confirm or esc to cancel")
    {
        return Err("Codex shell dialog footer is missing");
    }
    let mut headings = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim() == SHELL);
    let (heading, _) = headings
        .next()
        .ok_or("Codex shell dialog heading is missing")?;
    // A second heading makes the visible picker ambiguous.
    if headings.next().is_some() {
        return Err("Codex shell dialog has multiple headings");
    }
    let body = &lines[heading + 1..];
    // The menu is the final paragraph before the footer. Numbered subject
    // lines must not become options.
    let end = body
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .ok_or("Codex shell dialog options are missing")?
        + 1;
    let first_option = (0..end)
        .rev()
        .take_while(|&i| {
            option(body[i]).is_some()
                || (body[i].starts_with("     ") && !body[i].trim().is_empty())
        })
        .last()
        .ok_or("Codex shell dialog options are missing")?;
    if first_option == 0 || !body[first_option - 1].trim().is_empty() {
        return Err("Codex shell dialog option paragraph is incomplete");
    }
    let mut options: Vec<String> = Vec::new();
    let mut cursor = None;
    for line in &body[first_option..end] {
        if let Some((index, selected, label)) = option(line) {
            if index != options.len() + 1 || (selected && cursor.replace(index - 1).is_some()) {
                return Err("Codex shell dialog option order or cursor is ambiguous");
            }
            options.push(label.to_string());
        } else {
            let last = options
                .last_mut()
                .ok_or("Codex shell dialog option continuation is invalid")?;
            last.push(' ');
            last.push_str(line.trim());
        }
    }
    let cursor = cursor.ok_or("Codex shell dialog cursor is missing")?;
    if options.len() != 3
        || !matches!(options[0].as_str(), "Yes, proceed" | "Yes, proceed (y)")
        || !options[1].starts_with("Yes, and don't ask again")
        || !matches!(
            options[2].as_str(),
            CANCEL_LABEL | "No, and tell Codex what to do differently (esc)"
        )
    {
        return Err("Codex shell dialog options are unrecognized");
    }
    let subject: Vec<_> = body[..first_option]
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    let mut commands = subject
        .iter()
        .enumerate()
        .filter_map(|(i, line)| line.strip_prefix("$ ").map(|command| (i, command)));
    let (command_start, command) = commands
        .next()
        .ok_or("Codex shell dialog command is missing")?;
    if commands.next().is_some() {
        return Err("Codex shell dialog has multiple commands");
    }
    Ok(CodexDialog {
        command: std::iter::once(command)
            .chain(subject[command_start + 1..].iter().copied())
            .collect::<Vec<_>>()
            .join("\n"),
        options,
        cursor,
    })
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

    #[test]
    fn codex_shell_parser_tracks_cursor_and_command() {
        let first = parse(SHELL_SCREEN).unwrap();
        assert_eq!(first.command, "/usr/bin/touch /test/marker");
        let moved = SHELL_SCREEN.replace("› 1.", "  1.").replace("  2.", "› 2.");
        let moved = parse(&moved).unwrap();
        assert!(moved.same_prompt(&first));
        assert_eq!(moved.cursor, 1);
    }

    #[test]
    fn measured_shell_fixture_matches_the_parser() {
        let screen =
            include_str!("../tests/fixtures/codex-0.177.1/03-permission-dialog.screen.txt");
        let parsed = parse(screen).unwrap();
        assert_eq!(
            parsed.command,
            "touch /test/codex-fixture/canary_marker.txt"
        );
    }

    #[test]
    fn codex_refuses_unmeasured_edit_and_grant_pickers() {
        let edit = "  Would you like to make the following edits?\n\n› 1. Yes, proceed (y)\n  2. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel";
        let grant = "  Would you like to grant these permissions?\n\n› 1. Yes, grant these permissions for this turn\n  2. No, continue without permissions\n\n  Press enter to confirm or esc to cancel";
        assert!(parse(edit).is_err());
        assert!(parse(grant).is_err());
        assert!(parse(&edit.replace("\n\n› 1.", "\n  file: /test/a\n\n› 1.")).is_err());
        assert!(parse(&grant.replace("\n\n› 1.", "\n  network access\n\n› 1.")).is_err());
    }

    #[test]
    fn codex_rejects_an_incomplete_or_ambiguous_picker() {
        assert!(parse(&SHELL_SCREEN.replace("› 1.", "  1.")).is_err());
        assert!(parse(&SHELL_SCREEN.replace("  3.", "› 3.")).is_err());
        assert!(parse(&SHELL_SCREEN.replace("  3.", "  4.")).is_err());
        assert!(parse(&format!("{SHELL_SCREEN}\n› Ask Codex to do anything")).is_err());
        assert!(
            parse(&SHELL_SCREEN.replace("Press enter to confirm or esc to cancel", "")).is_err()
        );
    }

    #[test]
    fn codex_rejects_a_second_heading_inside_the_subject() {
        let ambiguous = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ /usr/bin/touch /test/marker\n  Would you like to run the following command?\n  $ /usr/bin/false",
        );
        assert!(parse(&ambiguous).is_err());
    }

    #[test]
    fn codex_rejects_multiple_shell_commands_and_unmeasured_allow_hints() {
        let multiple = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ /bin/true\n  $ /usr/bin/touch /test/marker",
        );
        assert!(parse(&multiple).is_err());
        let misleading = SHELL_SCREEN.replace("Yes, proceed (y)", "Yes, proceed (always)");
        assert!(parse(&misleading).is_err());
        let multiline = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ printf '%s'\n  '/test/marker'",
        );
        let parsed = parse(&multiline).unwrap();
        assert_eq!(parsed.command, "printf '%s'\n'/test/marker'");
        let changed = parse(&multiline.replace("'/test/marker'", "'/test/other'")).unwrap();
        assert!(!parsed.same_prompt(&changed));
    }

    #[test]
    fn numbered_subject_lines_are_not_options() {
        let numbered = SHELL_SCREEN.replace(
            "  $ /usr/bin/touch /test/marker",
            "  $ /usr/bin/touch /test/marker\n  1. numbered command output\n  2. more command output",
        );
        let dialog = parse(&numbered).unwrap();
        assert_eq!(
            dialog.command,
            "/usr/bin/touch /test/marker\n1. numbered command output\n2. more command output"
        );
        assert_eq!(dialog.options.len(), 3);
    }
}
