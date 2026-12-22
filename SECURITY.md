# Security

ClaudeDo lets an AI model act on a PC, so a hole in it matters. Thank you for looking.

## Report a hole privately

Use GitHub's private reporting for this repository: open the **Security** tab and choose **Report a vulnerability**. Only the maintainer reads what you send there. Please do not open a public issue for something that can be misused.

Say what you found, in which version (Settings shows it) and how to see it happen. A proof of concept helps. Real passwords and other people's data do not belong in a report.

## What to expect

ClaudeDo is a small project. A report is read and answered, without the promise of a date. A fix comes as a new release of this repository.

## Which versions get fixes

Only the newest release.

## What counts most

- A way for Claude, or for text Claude reads on a screen, to get a login out of the vault or out of 1Password.
- A way around the Esc stop, or to keep a task running after it.
- A way around the gate that weighs every step (`src-tauri/src/policy.rs` and `engine.rs`).
- Anything personal that the program writes to its log, or sends anywhere by itself.

## Known limits

The README lists them under [Safety](README.md#safety): software that already runs under your Windows account can do what you can, a screenshot shows what is on the screen, and text on a screen can steer a model. A new way to use one of those is still worth a report.

## Releases

Only the releases of this repository come from its author. Each one lists the SHA-256 of its installer. The installer is not signed.
