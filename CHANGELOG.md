# Changelog

All notable changes to this extension are documented here. Versions follow
[Semantic Versioning](https://semver.org/).

## [1.0.0] - 2026-12-08

First public release.

- **Account → Bulk Share** page: pick a person, see every server you own or share and whether they're on it.
- Add them to up to 25 servers at once with the permissions you choose, change their permissions on up to 25 where they're already shared, or remove them from up to 25 (with a confirmation).
- Click a **Shared** badge to see their permissions on that server. Ticking shared servers fills the picker with their current permissions when they match.
- Each server goes through the panel's own subuser checks and reports Done or why it didn't change. Changes appear in each server's activity log.
- One captcha and one rate-limit hit per batch, using the panel's own limit for adding subusers.
- Regular users only find people they already share a server with; admins with `users.read` can search everyone.
