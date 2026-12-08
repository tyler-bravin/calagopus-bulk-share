# Bulk Share for Calagopus

[![Check](https://img.shields.io/github/actions/workflow/status/tyler-bravin/calagopus-bulk-share/check.yml?style=for-the-badge&label=Check)](https://github.com/tyler-bravin/calagopus-bulk-share/actions/workflows/check.yml)
[![Release](https://img.shields.io/github/v/release/tyler-bravin/calagopus-bulk-share?style=for-the-badge)](https://github.com/tyler-bravin/calagopus-bulk-share/releases/latest)
![Calagopus](https://img.shields.io/badge/Calagopus-1.2.10+-4C8DFF?style=for-the-badge)
![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![TypeScript](https://img.shields.io/badge/TypeScript-3178C6?style=for-the-badge&logo=typescript&logoColor=white)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg?style=for-the-badge)](LICENSE)

A [Calagopus Panel](https://calagopus.com) extension for sharing several servers with someone in one go. The panel adds subusers one server at a time, so giving a friend access to five servers means doing it five times, and taking it away again means five more. This adds a **Bulk Share** page to your account: pick the person, tick the servers, choose their permissions, done.

Package name: `dev.tylerbravin.bulkshare` · Requires panel `>=1.2.10` · Tested on 1.2.11

<br>

<img src="./docs/screenshots/bulk-share.png" alt="Bulk Share page with dave chosen: two shared servers ticked to update, one to add, and his permissions on Survival SMP shown">

---

### ✨ Key Features
* **Pick a Person, See Every Server**: Search by username or email, then see each server you own or share and whether they're already on it, with how many permissions. Click a **Shared** badge to see exactly which ones.
* **Add, Update or Remove in One Step**: Tick servers and press **Add to N** (with the permissions you choose), **Update N** (change their permissions where they're already shared) or **Remove from N** (after a confirmation). Up to 25 servers at a time.
* **Starts From What They Have**: Ticking servers they're already on fills the permission picker with their current permissions when those are the same everywhere, so you only change what you mean to.
* **Per-Server Results**: Every server reports **Done** or the reason it didn't change, e.g. "you don't have control.start here, so you can't give it".
* **The Panel's Own Rules**: Each server goes through the same checks as the panel's subuser routes: your access, `subusers.create` / `subusers.update` / `subusers.delete`, never giving more than you have, suspended servers, the subuser limit, and your hidden files. Changes appear in each server's activity log.
* **Private by Default**: Like [Subuser Picker](https://github.com/tyler-bravin/calagopus-subuser-picker), regular users only find people they already share a server with; admins with `users.read` can search everyone.

---

### 💻 Technologies Used
* **Frontend**: TypeScript, React, Mantine, TanStack Query, with the panel's own permission picker and captcha
* **Backend**: Rust, Axum, SQLx (PostgreSQL), using the panel's server, subuser and permission models
* **CI**: GitHub Actions. Builds inside a real panel checkout and packs releases with `panel-rs extensions export`

---

### 🧠 How It Works

All routes live under `/api/client/extensions/dev.tylerbravin.bulkshare`:

| Route | What |
| --- | --- |
| `GET /users?search=` | People you can share with (at most 10) |
| `GET /servers?user=` | Servers you own or share, what you can do on each, and whether the person is already there |
| `POST /add` | `{ user, servers, permissions, captcha }`: add them to each server |
| `POST /update` | `{ user, servers, permissions }`: set their permissions on each server |
| `POST /remove` | `{ user, servers }`: remove them from each server |

For every server in a batch the backend loads it the way the panel's own server routes do (`Server::by_user_identifier`, then `PermissionManager::for_server`), so you can only change servers you could change by hand, and a server you can't see is reported as "server not found". It then runs the panel's subuser checks and creates, updates or deletes the subuser through the panel's own model, which also tells Wings.

**Captcha and rate limit.** Adding someone through the panel normally takes a captcha (when one is set up) and counts against a limit of 10 adds an hour. Bulk Share asks for one captcha per batch and counts each batch once against the same limit, so a batch of up to 25 servers works. Updating and removing work like the panel's own, which have neither.

> Changes made through an **API key** are logged as normal changes by the user, without the key, because the extension can't see which key was used.

---

### 🛠️ Installation

1. Download `dev_tylerbravin_bulkshare.c7s.zip` from the [latest release](https://github.com/tyler-bravin/calagopus-bulk-share/releases/latest). Each release also has a `.sha256` file to check the download against.
2. In the panel, go to **Admin → Extensions → Install extension** and upload the zip. The panel needs to run the `:heavy` image, which rebuilds itself with the extension.
3. Open **Account → Bulk Share**.

To build the zip yourself, zip the **contents** of this repository (not the folder):
```powershell
tar.exe -a -c -f dev_tylerbravin_bulkshare.c7s.zip --exclude node_modules Metadata.toml backend frontend
```

---

### 📁 Project Layout
```
Metadata.toml                    package name, display name, minimum panel version
backend/Cargo.toml               Rust crate (dependencies come from the panel's workspace)
backend/src/lib.rs               registers the client API routes
backend/src/users.rs             searching for a person
backend/src/servers.rs           your servers and the person's access on each
backend/src/share.rs             adding, updating and removing, with the per-server checks
frontend/src/index.tsx           adds the account page
frontend/src/BulkSharePage.tsx   the page
```

---

### 🚀 Releasing
Every push runs the **Check** workflow, which builds the extension inside the latest panel release: frontend typecheck, lint, format and build, then `cargo fmt`, `clippy` and `test`.

1. Bump `version` in `backend/Cargo.toml`.
2. Add a `## [x.y.z] - date` section to [CHANGELOG.md](CHANGELOG.md).
3. Commit, then `git tag vX.Y.Z` and `git push --tags`.

The **Release** workflow packs the extension with the panel's own `panel-rs extensions export` and publishes a GitHub release with the zip, its `.sha256`, and that version's changelog as the notes.

---

### 📄 License
[MIT](LICENSE) © Tyler Bravin. See [CHANGELOG.md](CHANGELOG.md) for release history.
