# Running with Docker, behind Keycloak

`docker-compose.yml` runs everything: the review page with its server and the `shape` program in one container, Keycloak for sign-in, and Keycloak's database.

```
copy .env.example .env        fill in the secrets and the first account
docker compose up -d --build
```

Then open `http://localhost:8777`. It sends you to Keycloak (`http://localhost:8080`) to sign in and brings you back.

| service | what | published on |
|---|---|---|
| `shape` | `node mockups/serve.mjs` and the `shape` program (`Dockerfile`) | 127.0.0.1:8777 |
| `keycloak` | Keycloak 26, realm `shape` imported from `docker/keycloak/shape-realm.json` | 127.0.0.1:8080 |
| `keycloak-db` | PostgreSQL, Keycloak's accounts and sessions | not published |

Two volumes hold the state: `shape-home` (the settings `shape.toml`, the mirrors `repos/`, and `viewer/data/`) and `keycloak-db`. `docker compose down` keeps them; `docker compose down -v` deletes them.

## .env

| variable | meaning |
|---|---|
| `SHAPE_CLIENT_SECRET` | the secret Shape Review and Keycloak share |
| `KEYCLOAK_DB_PASSWORD`, `KEYCLOAK_ADMIN_PASSWORD` | the database, and Keycloak's own console account (`KEYCLOAK_ADMIN`, default `admin`) |
| `SHAPE_USER`, `SHAPE_USER_PASSWORD` | the first Shape Review account, with the `shape-admin` role |
| `SHAPE_PUBLIC_URL`, `KEYCLOAK_URL` | the two addresses as the browser uses them (defaults `http://localhost:8777`, `http://localhost:8080`) |
| `BIND_ADDRESS`, `SHAPE_PORT`, `KEYCLOAK_PORT` | where the ports are published (default: this computer only) |
| `SOURCES_DIR` | a folder of local clones, mounted read-only at `/sources` |
| `SSH_DIR` | a folder with an SSH key for `git@...` sources (default `docker/ssh/`) |

The realm is made from `.env` only the first time Keycloak starts with an empty database. Afterwards the client secret, accounts and passwords are changed in Keycloak's console (`http://localhost:8080`, signed in with `KEYCLOAK_ADMIN`); a changed client secret must be copied to `.env`.

## Sign-in

`mockups/auth.mjs` does the OAuth2 authorization code flow with PKCE against any OpenID Connect provider:

1. A request without a session gets `302 /auth/login` for the page and `401` for everything else (data, review state, API).
2. `/auth/login` sends the browser to Keycloak with a fresh `state`, `nonce` and PKCE challenge.
3. `/auth/callback` accepts the answer only in the browser that started it, exchanges the code with the client secret, and checks the ID token: RS256 signature against Keycloak's keys, issuer, audience, expiry, nonce.
4. A session is opened: a random id in an `HttpOnly`, `SameSite=Lax` cookie (also `Secure` over https), kept in memory for 8 hours. Restarting the container signs everybody out; with a Keycloak session still open, signing in again is one redirect.
5. `/auth/logout` closes the session here and at Keycloak.

Who may do what:

- **Any account of the realm** reads the repositories, merge requests and graphs, and keeps its own review marks and notes (`review.<account id>.json` beside each `index.json`; an account without any yet starts from the shared `review.json`).
- **Accounts with the realm role `shape-admin`** also see the settings, change repositories and platforms, and start a sync. Roles are read from the tokens at sign-in (`realm_access.roles`, the client's `resource_access` roles, or a `roles` claim), so a role given in Keycloak applies from the next sign-in.

To add a person: Keycloak console, realm `shape`, Users, Add user, set a password under Credentials, and give `shape-admin` under Role mapping if they may change settings.

**Changing the provider from the page.** Settings, Sign-in shows the issuer, the client id, the admin role and how long a session lasts, and saves changes to `auth.json` in the home folder, which then wins over the environment. Saving first asks the new provider for its endpoints and refuses when it does not answer; the client and the role must already exist there. A change applies from the next sign-in and open sessions stay open. The client secret is never typed in the page: it only comes from `OIDC_CLIENT_SECRET`. To undo a change that locks everybody out of the settings (a role nobody has), delete `auth.json` from the `shape-home` volume and restart the container. The same file keeps the list of who has signed in (name, admin or not, last time), which the page shows.

The server's own settings are environment variables (set by the compose file):

| variable | meaning |
|---|---|
| `OIDC_ISSUER` | the realm as the browser reaches it, `http://localhost:8080/realms/shape` |
| `OIDC_INTERNAL_ISSUER` | the same realm as the container reaches it, `http://keycloak:8080/realms/shape` |
| `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`, `OIDC_ADMIN_ROLE` | the client, and the admin role (default `shape-admin`) |
| `SHAPE_BIND`, `SHAPE_PORT`, `SHAPE_PUBLIC_URL` | where it listens and the address browsers use |
| `SHAPE_HOME`, `SHAPE_BIN` | the home folder and the `shape` program |

Without `OIDC_ISSUER` the server runs as before, with no sign-in, and then refuses to listen anywhere but on 127.0.0.1.

## Repositories inside the container

Repositories are added in the page's settings, as outside Docker. What differs is how the container reaches them:

- **A clone URL over https**, public or with a token in the URL: works as it is.
- **A clone URL over SSH** (`git@github.com:owner/name.git`): put a private key without passphrase (a read-only deploy key is enough) in `docker/ssh/`. The host's key is trusted the first time it is seen; add a `known_hosts` file there to pin it.
- **A local clone**: set `SOURCES_DIR` to the folder that holds it; its source is then `/sources/<folder>`. The mount is read-only.
- **Platform tokens** (merge request titles): write `GITHUB_TOKEN=...` lines in `tokens.env` beside the compose file (kept out of git) and name the variable in the platform's settings. `gh` and `glab` are not in the image.

## Building and testing in a container

`docker-compose.dev.yml` (project `shape-dev`, apart from the stack above) is the development environment: Rust with `rustfmt` and `clippy`, Node, git, curl, Python and the PostgreSQL client, the project folder mounted at `/work`, and a throwaway PostgreSQL (`test-db`, address in `SHAPE_TEST_DATABASE_URL`). The build output and the cargo caches live on Docker volumes, not on the Windows disk.

```
scripts/dev.sh cargo test                       any command, from Git Bash or Linux
scripts/dev.sh cargo clippy --all-targets
scripts/dev.sh node --test mockups/test/*.test.mjs viewer/test/*.test.mjs
scripts/dev.sh                                  a shell in the container
```

The first run builds the image and compiles everything (minutes); later runs reuse the volumes. `docker compose -f docker-compose.dev.yml down -v` deletes them.

## Limits

- An antivirus or proxy that inspects HTTPS on the computer breaks the image build (certificate error on the first download) until its root certificate is in `docker/ca/` (see the README there). On the machine where this was written that is Avast's, exported from the Windows store.
- Everything is plain http on this computer. To reach it from another device, put a reverse proxy with TLS in front and set `SHAPE_PUBLIC_URL`, `KEYCLOAK_URL` and `BIND_ADDRESS`: Keycloak refuses sign-in over http from a public address.
- Sessions are in memory: one `shape` container, not several.
- The first account's password is in `.env` in clear. Change it in Keycloak if the file is shared.
- Nothing syncs on a schedule yet.
