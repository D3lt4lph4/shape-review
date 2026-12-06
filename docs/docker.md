# Running with Docker, behind Keycloak

`docker-compose.yml` runs everything: `shape serve` (the review page and its API, in one container), Keycloak for sign-in, and one PostgreSQL server that holds Keycloak's database and shape's own. The API is described in `api.md`.

```
copy .env.example .env        fill in the secrets and the first account
docker compose up -d --build
```

Then open `http://localhost:8777`. It sends you to Keycloak (`http://localhost:8080`) to sign in and brings you back.

| service | what | published on |
|---|---|---|
| `shape` | `shape serve` (`Dockerfile`): the page, the API, the sync | 127.0.0.1:8777 |
| `shape-db-init` | a step, not a server: creates the role and the database `shape` on the PostgreSQL server (`docker/shape-db-init.sh`), sets the role's password, then stops. It runs at every `up` before `shape` starts | none |
| `keycloak` | Keycloak 26, realm `shape` imported from `docker/keycloak/shape-realm.json` | 127.0.0.1:8080 |
| `keycloak-db` | PostgreSQL: Keycloak's accounts and sessions, and shape's database `shape` | not published |

Two volumes hold the state:

- `keycloak-db`: the PostgreSQL data. Besides Keycloak's, it holds shape's database `shape`: the platforms and repositories, the last sync results, the review marks, the sign-in settings, the accounts that signed in, and the platform tokens (sealed, see below).
- `shape-home`: what shape computes and fetches, as files: the mirrors `repos/`, the graphs in `viewer/data/`, and the key file `secret.key` that seals the tokens.

`docker compose down` keeps them; `docker compose down -v` deletes them. Back up both: the database `shape` (`pg_dump`) and the `shape-home` volume, `secret.key` included. A database restored without its `secret.key` has tokens nobody can read.

## .env

| variable | meaning |
|---|---|
| `SHAPE_CLIENT_SECRET` | the secret Shape Review and Keycloak share |
| `SHAPE_DB_PASSWORD` | the password of the database user `shape`; `shape-db-init` sets it at every `up`, and it goes into a database URL, so make it hex (`openssl rand -hex 32`) |
| `KEYCLOAK_DB_PASSWORD`, `KEYCLOAK_ADMIN_PASSWORD` | the database, and Keycloak's own console account (`KEYCLOAK_ADMIN`, default `admin`) |
| `SHAPE_USER`, `SHAPE_USER_PASSWORD` | the first Shape Review account, with the `shape-admin` role |
| `SHAPE_PUBLIC_URL`, `KEYCLOAK_URL` | the two addresses as the browser uses them (defaults `http://localhost:8777`, `http://localhost:8080`) |
| `BIND_ADDRESS`, `SHAPE_PORT`, `KEYCLOAK_PORT` | where the ports are published (default: this computer only) |
| `SOURCES_DIR` | a folder of local clones, mounted read-only at `/sources` |
| `SSH_DIR` | a folder with an SSH key for `git@...` sources (default `docker/ssh/`) |

The realm is made from `.env` only the first time Keycloak starts with an empty database. Afterwards the client secret, accounts and passwords are changed in Keycloak's console (`http://localhost:8080`, signed in with `KEYCLOAK_ADMIN`); a changed client secret must be copied to `.env`.

## Sign-in

`shape serve` does the OAuth2 authorization code flow with PKCE against any OpenID Connect provider (`src/service/auth/`). It is on when `OIDC_ISSUER` is set:

1. A request without a session gets `302 /auth/login` for the page and `401` for everything else (the whole API).
2. `/auth/login` sends the browser to Keycloak with a fresh `state`, `nonce` and PKCE challenge.
3. `/auth/callback` accepts the answer only in the browser that started it, exchanges the code with the client secret, and checks the ID token: RS256 signature against Keycloak's keys, issuer, audience, expiry, nonce.
4. A session is opened: a random id in an `HttpOnly`, `SameSite=Lax` cookie (also `Secure` over https), kept in memory for the session length (8 hours unless changed in the settings). Restarting the container signs everybody out; with a Keycloak session still open, signing in again is one redirect.
5. `/auth/logout` closes the session here and at Keycloak.

Who may do what:

- **Any account of the realm** reads the repositories, merge requests and graphs, compares branches, and keeps its own review marks and notes (an account without any yet starts from the shared ones).
- **Accounts with the realm role `shape-admin`** also see the settings, change repositories, platforms and tokens, and start a sync. Roles are read from the tokens at sign-in (`realm_access.roles`, the client's `resource_access` roles, or a `roles` claim), so a role given in Keycloak applies from the next sign-in.

`api.md` lists which route needs which.

To add a person: Keycloak console, realm `shape`, Users, Add user, set a password under Credentials, and give `shape-admin` under Role mapping if they may change settings.

To check sign-in end to end on the running stack: `node docker/check-sign-in.mjs` signs in as the first account of `.env` the way a browser would, checks that nothing was served before and that the account is an admin, and calls any API routes named after it (`repos`, `POST:sync={}`).

**Changing the provider from the page.** Settings, Sign-in shows the issuer, the client id, the admin role and how long a session lasts, and saves changes to the database, where they win over the environment. Saving first asks the new provider for its endpoints and refuses when it does not answer; the client and the role must already exist there. A change applies from the next sign-in and open sessions stay open. The client secret is never typed in the page: it only comes from `OIDC_CLIENT_SECRET`. To undo a change that locks everybody out of the settings (a role nobody has), delete the saved settings from the database and restart the container: `docker compose exec keycloak-db psql -U keycloak -d shape -c "DELETE FROM auth_settings"`. The database also keeps the list of who has signed in (name, admin or not, last time), which the page shows.

The service's own settings are environment variables (set by the compose file):

| variable | meaning |
|---|---|
| `OIDC_ISSUER` | the realm as the browser reaches it, `http://localhost:8080/realms/shape` |
| `OIDC_INTERNAL_ISSUER` | the same realm as the container reaches it, `http://keycloak:8080/realms/shape` |
| `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`, `OIDC_ADMIN_ROLE` | the client, and the admin role (default `shape-admin`) |
| `SHAPE_DATABASE_URL` | the database, `postgres://shape:<password>@keycloak-db:5432/shape`; the service does not start without it (outside Docker `--database-url` does the same, but a variable is not seen by the other users of the computer) |
| `SHAPE_BIND`, `SHAPE_PORT`, `SHAPE_PUBLIC_URL` | where it listens and the address browsers use |
| `SHAPE_HOME` | the home folder (the image sets `/home/shape`) |

The database password and `OIDC_CLIENT_SECRET` only ever come from the environment.

Without `OIDC_ISSUER` the service runs with no sign-in, and then refuses to listen anywhere but on 127.0.0.1.

## Repositories inside the container

Repositories are added in the page's settings, as outside Docker. What differs is how the container reaches them:

- **A clone URL over https**, public or with a token in the URL: works as it is.
- **A clone URL over SSH** (`git@github.com:owner/name.git`): put a private key without passphrase (a read-only deploy key is enough) in `docker/ssh/`. The host's key is trusted the first time it is seen; add a `known_hosts` file there to pin it.
- **A local clone**: set `SOURCES_DIR` to the folder that holds it; its source is then `/sources/<folder>`. The mount is read-only.
- **Platform tokens** (merge request titles): type the token once, in Settings, on the platform. It is sealed with the key `secret.key` of the `shape-home` volume and stored in the database; it is never shown again (the platform only says that a token is set). Without a screen: `docker compose exec -T shape shape platform token <name>` reads it from standard input. `gh` and `glab` are not in the image.

Tokens are protected as follows, and no further:

- A token is stored encrypted (XChaCha20-Poly1305, a new random nonce each time, bound to the platform's name). No answer, error or log shows it.
- Whoever can read both the `shape-home` volume (the key) and the database (the sealed tokens) can read the tokens.
- There is no key rotation. If `secret.key` is lost, `shape serve` makes a new one at the next start and warns by name of every platform whose token it cannot open; those tokens are typed again (the page shows them as unreadable). If the file is put back, they open again.

## Building and testing in a container

`docker-compose.dev.yml` (project `shape-dev`, apart from the stack above) is the development environment, and all the tests run in it, since they need a PostgreSQL: Rust with `rustfmt` and `clippy`, git, curl, Python and the PostgreSQL client, Node (only to build the review page and run the page's own tests; the program and the image do not use it), the project folder mounted at `/work`, and a throwaway PostgreSQL (`test-db`, address in `SHAPE_TEST_DATABASE_URL`, data in memory). The build output and the cargo caches live on Docker volumes, not on the Windows disk.

```
bash scripts/dev.sh cargo test                  any command, from Git Bash or Linux
bash scripts/dev.sh cargo clippy --all-targets
bash scripts/dev.sh node --test mockups/test/*.test.mjs
bash scripts/dev.sh                             a shell in the container
```

The first run builds the image and compiles everything (minutes); later runs reuse the volumes. `docker compose -f docker-compose.dev.yml down -v` deletes them.

## Moving from the old stack

Before, the `shape` container ran a Node server (`mockups/serve.mjs`) and kept its state in files of the `shape-home` volume. To move to `shape serve`:

1. Add `SHAPE_DB_PASSWORD` to `.env` (see `.env.example`).
2. `docker compose build shape`, then `docker compose up -d`. `shape-db-init` makes the role and the database `shape` on the existing PostgreSQL server, then `shape` starts.
3. At its first start with an empty database, `shape serve` imports the old files once, in one transaction: `shape.toml` (platforms and repositories), `viewer/data/repos.json` (the last sync results), `auth.json` (the sign-in settings chosen on the page and the accounts that signed in), and the review files of each repository (`review.json` and `review.<account id>.json`). Each file read is renamed with `.imported` at the end (`shape.toml.imported`), so that it is not read again, and one line in the container's log says what was imported. A file that cannot be read is left out, not renamed, and named in that line; an invalid `shape.toml` or `repos.json` stops the start and changes nothing.
4. The key file `secret.key` is made in the volume at that first start. Old tokens were never stored: they were read from environment variables (`token_env`, `tokens.env`), which are no longer read. The import line names each platform that had one; type its token again in Settings.
5. The mirrors and graphs in the volume are used as they are. The map layouts the old sync wrote (`<id>.layout.json`) are never served, and the next sync of each repository deletes them; the page lays out its maps in the browser.

From then on, back up the database `shape` and the `shape-home` volume together (see the top). The `*.imported` files can be deleted once the page shows everything.

## Limits

- An antivirus or proxy that inspects HTTPS on the computer breaks the image build (certificate error on the first download) until its root certificate is in `docker/ca/` (see the README there). On the machine where this was written that is Avast's, exported from the Windows store.
- Everything is plain http on this computer. To reach it from another device, put a reverse proxy with TLS in front and set `SHAPE_PUBLIC_URL`, `KEYCLOAK_URL` and `BIND_ADDRESS`: Keycloak refuses sign-in over http from a public address.
- Sessions are in memory: one `shape` container, not several.
- Tokens: see "Repositories inside the container" for what protects them and what does not. The key has no rotation.
- The service has no overall time limit on a sync and only partly bounds slow clients: before exposing it to the internet, put a reverse proxy with timeouts in front (`api.md`, "Limits").
- The first account's password is in `.env` in clear. Change it in Keycloak if the file is shared.
- Nothing syncs on a schedule yet.
