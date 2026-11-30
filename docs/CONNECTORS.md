# Connected shelves

The Sources page browses a cloud folder or a server directory and copies chosen EPUBs into the
local library. Nothing is mirrored, watched or uploaded.

| Source | Access | Scope |
| --- | --- | --- |
| Google Drive | OAuth, your Cloud project | `drive.readonly` |
| OneDrive | OAuth, your Entra app | `Files.Read` + `offline_access` |
| Dropbox | OAuth, your Dropbox app | `files.metadata.read`, `files.content.read` |
| Server directory | WebDAV PROPFIND or HTTP autoindex | optional Basic auth |

Every connector is read-only. The app lists folders, downloads one EPUB at a time and imports the
bytes through the normal library store.

## Shared OAuth redirect

All three cloud connectors use one loopback port:

```
http://127.0.0.1:8976/oauth2callback
```

Register that exact URI in each app registration. Change the port on **Sources → OAuth redirect**
if 8976 is busy, then update all three registrations. Sign-in opens the system browser and waits up
to three minutes for the redirect.

`library.json` keeps the app credentials and server password with mode `0600`. Access and refresh
tokens live in `remote-tokens.json`, also `0600`. There is no OS keychain integration.

## Google Drive

1. Open <https://console.cloud.google.com/> and pick the project that already has the Books API,
   or create one.
2. **APIs & Services → Library → Google Drive API → Enable**.
3. **OAuth consent screen**: add the scope
   `https://www.googleapis.com/auth/drive.readonly`. While the app is in **Testing**, add your
   account as a test user.
4. **Credentials → Create credentials → OAuth client ID → Desktop app**.
5. Register `http://127.0.0.1:8976/oauth2callback` if the client asks for redirect URIs.
6. Copy the client ID and secret to **Sources → Google Drive**, then **Connect**.

The Drive connector starts at **My Drive**. Shared drives are not listed. A file appears when its
name ends in `.epub` or its media type is `application/epub+zip`.

## OneDrive

1. Open <https://entra.microsoft.com/> → **App registrations → New registration**.
2. Supported account types: personal Microsoft accounts, or your organisation, as needed.
3. **Authentication → Add a platform → Mobile and desktop applications**. Add
   `http://127.0.0.1:8976/oauth2callback` and enable **Allow public client flows**.
4. **API permissions → Add a permission → Microsoft Graph → Delegated → `Files.Read`**. Grant
   admin consent if your tenant requires it.
5. Copy the **Application (client) ID** to **Sources → OneDrive**, then **Connect**. No secret is
   needed for the public client.

If the portal refuses an `http` loopback URI in the UI, add the same URI through the app manifest's
`replyUrlsWithType` array. Microsoft supports loopback redirects; only the portal form is strict.

The connector starts at the signed-in user's OneDrive root.

## Dropbox

1. Open <https://www.dropbox.com/developers/apps> → **Create app**.
2. Choose **Scoped access**, then **Full Dropbox** or **App folder**.
3. **Permissions**: enable `files.metadata.read` and `files.content.read`.
4. **OAuth 2 → Redirect URIs**: add `http://127.0.0.1:8976/oauth2callback`. Dropbox accepts
   loopback redirects, but registering it keeps the dialog predictable.
5. Copy the **App key**, and the **App secret** if the app has one, to **Sources → Dropbox**, then
   **Connect**. PKCE works without a secret.

An App folder app sees only its own folder; Full Dropbox starts at the account root.

## Server directory

Paste a folder URL, for example `https://files.example.com/books/`, and press **Browse server**.
The connector tries WebDAV first:

```
PROPFIND /books/ HTTP/1.1
Depth: 1
```

A `207 Multi-Status` reply is parsed for folders and EPUB links. If the server answers with any
other status, the connector falls back to `GET` and reads a plain directory index, such as Apache
`Options +Indexes` or nginx `autoindex on`.

Optional Basic user and password are sent on every request to the configured origin. Use HTTPS.
Put credentials in the fields, not in the URL. The connector refuses to download a link on another
origin, so a stray external link cannot leak the credential.

Traversal is one folder at a time. There is no recursive crawl, OPDS catalog or Calibre library
metadata.

## Behaviour and limits

- Folders show first, then EPUBs, each sorted by name. Other files are hidden.
- A folder lists at most 1,000 entries. Large drives are browsed folder by folder.
- Downloaded books are local copies. Removing one from the library does not delete the remote file.
- Reading progress, covers and full-text data stay local to this app.
- Tokens refresh 60 seconds before expiry. Revoked access shows an error; disconnect and reconnect.
- DRM-locked and PDF files are never offered.
