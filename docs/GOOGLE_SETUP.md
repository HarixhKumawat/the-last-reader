# Google setup

Google has no public Play Books API. This app reads the **Google Books API** and its
`mylibrary` shelves with credentials you own. Budget 10 minutes.

## 1. Project

1. Open <https://console.cloud.google.com/>.
2. Create a project (for example `the-last-reader-desktop`).
3. **APIs & Services → Library → Books API → Enable**.

## 2. OAuth consent

1. **APIs & Services → OAuth consent screen**.
2. User type **External**. Fill app name and support email.
3. Add your own Google account under **Test users**.
4. Scopes: the app asks for `https://www.googleapis.com/auth/books` and `openid email`.
   Adding them on the consent screen is optional; the authorization request lists them.

While the app is in **Testing**, only test users can sign in. That is enough for personal use.

## 3. OAuth client

1. **Credentials → Create credentials → OAuth client ID**.
2. Application type: **Desktop app**.
3. If the console shows **Authorized redirect URIs**, add:

   ```
   http://127.0.0.1:8976/oauth2callback
   ```

   Desktop clients normally allow loopback redirects without this. If yours refuses the
   redirect, create a **Web application** client and register the same URI instead.
4. Copy the **client ID** and **client secret**.

## 4. API key

1. **Credentials → Create credentials → API key**.
2. Restrict the key to **Books API**.
3. Copy it.

Anonymous catalog calls share a depleted quota and usually return `429`. Your key uses your
project's quota.

## 5. App

1. Open **Settings → Google Play Books**.
2. Paste client ID, client secret, API key. Leave the port at `8976` unless it is taken.
3. **Save**, then **Sign in with Google**.
4. A browser opens. Choose your account, allow the `books` scope, and return to the app.
5. **Sync now**.

The redirect page says "Signed in". Tokens land in `tokens.json` with mode `0600`.

## Troubleshooting

| Symptom | Cause |
| --- | --- |
| `429` on search | Missing API key, or the key is restricted to another API |
| `redirect_uri_mismatch` | Client is not a Desktop client and the URI is not registered |
| `cannot listen on port` | Another process uses 8976; change the port here and in the client |
| `no shelves` | Missing `books` scope or Books API not enabled |
| `invalid_grant` on sync | Token revoked; sign out and sign in again |
| Purchased book has no Read button | Google DRM. Open it in Play Books. |

## What the scopes allow

- `books`: read the user's shelves and volumes, and edit shelves if the app chose to. This app
  only reads.
- `openid email`: identify the account in the consent screen. The app does not store an email.

No scope exposes Play Books purchases, reading position, highlights or notes. Google does not
publish those.

Drive is a separate connector with its own `drive.readonly` token. It can reuse the same Cloud
project and OAuth client; see [CONNECTORS.md](CONNECTORS.md).
