# Security Policy

## Supported versions

Security fixes are made for the latest release only. Please check that the
problem still exists there before reporting it.

| Version | Supported |
|---|---|
| Latest release | Yes |
| Older releases | No |

## Reporting a vulnerability

**Do not report vulnerabilities in public issues, pull requests or commits.**

Report privately through GitHub:
[open a private vulnerability report](https://github.com/umbertocicciaa/rrstdown/security/advisories/new)
(repository → Security → Report a vulnerability). Only the maintainers can see
it. If that page is not available to you, open an issue that asks for a private
contact and contains no details.

Please include:

- the affected version and the output of `rustc --version`;
- a minimal Markdown input, or code that generates it, that shows the problem;
- the impact: what an attacker could achieve;
- a suggested fix, if you have one.

## Scope

The library is meant to parse untrusted Markdown safely. These are
vulnerabilities:

- a panic, stack overflow or endless loop on any input;
- running time or memory use that grows faster than linearly on crafted input;
- text or attribute values that are not escaped where CommonMark requires it,
  so that Markdown without raw HTML can inject markup.

These are not:

- **Raw HTML and URLs such as `javascript:` in the output.** CommonMark requires
  both to pass through. The library does not sanitize: run the output through an
  HTML sanitizer before showing untrusted content in a browser.
- Rendering that differs from the CommonMark spec without a security impact.
  Please [open an issue](https://github.com/umbertocicciaa/rrstdown/issues).

Vulnerabilities in the command-line tool belong to
[rrstdown-cli](https://github.com/umbertocicciaa/rrstdown-cli/security/policy).

## What to expect

These are targets for a volunteer-maintained project, not guarantees:

1. **Within 7 days:** your report is acknowledged.
2. **Within 14 days:** you are told whether it is accepted, with an assessment
   of its severity, or why it is not.
3. **Within 90 days:** a fix is released. You are kept informed of progress, and
   told if more time is needed.

## Disclosure

The project follows coordinated disclosure. Please keep the details private
until a fix is released, or until 90 days after your report if there is no fix
by then, unless we agree on another date.

When the fix is released, a
[GitHub security advisory](https://github.com/umbertocicciaa/rrstdown/security/advisories)
is published, with a CVE identifier where appropriate, and the fix is listed in
[CHANGELOG.md](CHANGELOG.md) under "Security". You are credited in the advisory
unless you prefer not to be.
