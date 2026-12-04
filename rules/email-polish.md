---
# An AI-view rule. Ctrl+Enter sends your text to the herdr agent `email` (dotfiles `mdgen polish`;
# its rules: ~/.dotfiles/markdown_generator/email_agent/CLAUDE.md). Keys:
#   name         pill title (default: the file name)
#   output       diff = compare with your text · plain = just the result
#   selection    true = a reply / chat snippet: no subject, greeting or sign-off added
#   placeholder  hint shown in the empty input pane
# The body below the second --- is an optional note for the agent ("shorter", "more formal").
name: Email Polish
output: diff
placeholder: Paste an email draft (Markdown) — Ctrl+Enter: grammar, tone and layout for Outlook
---
