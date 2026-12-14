# Security Policy

## Supported Versions

Only the latest release of XE gets security fixes. Please upgrade to the newest version before reporting an issue.

| Version | Supported          |
| ------- | ------------------ |
| 0.3.x   | :white_check_mark: |
| < 0.3   | :x:                |

## Reporting a Vulnerability

Please do not report security issues in public issues, discussions or pull requests.

Report them privately instead: open the **Security** tab of this repository and click **Report a vulnerability**. Only the maintainer can see the report.

Useful details to include:

- The XE version (`xe --version`) and your operating system
- A small `.xe` program or the exact steps that show the problem
- What happens, and what you expected to happen

What to expect:

- You will get a reply within 7 days.
- If the report is confirmed, a fix is released as soon as possible and you are credited in the release notes, unless you would rather not be.
- If the report is declined, you will get an explanation of why.

## Verifying Releases

Every release from v0.3.2 onward is signed with minisign. The install script checks the signature before it installs anything. If you download a release by hand, check `sha256sums.txt` and its signature before running the binary.
