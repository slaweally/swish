# Security policy

Swish deletes files and edits the registry, so a safety bug is taken seriously.

## Reporting a problem

Please do not open a public issue for something that could delete the wrong data or be abused.
Use GitHub's private reporting: **Security > Report a vulnerability** on this repository.
Say what you did, what you expected and what happened. A reply usually comes within a few days.

## What counts

- Swish deleting or changing something outside the options you ticked.
- A cleaning rule that reaches into user documents, or a path check that can be bypassed.
- The updater accepting a file that does not match its published SHA-256.

## Supported versions

Only the latest release is supported.
