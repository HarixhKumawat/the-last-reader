# Connected sources

The Sources page browses one folder, bucket or catalog at a time and copies chosen EPUBs into the
local library. Nothing is mirrored, watched or uploaded.

| Source | Access | Scope or permission |
| --- | --- | --- |
| Google Drive | OAuth, your Cloud project | `drive.readonly` |
| OneDrive | OAuth, your Entra app | `Files.Read` + `offline_access` |
| Dropbox | OAuth, your Dropbox app | `files.metadata.read`, `files.content.read` |
| Box | OAuth, your Box app | Read all files and folders |
| pCloud | OAuth, your pCloud app | Account read |
| Yandex Disk | OAuth, your Yandex app | `cloud_api:disk.read` |
| WebDAV / HTTP | URL + optional Basic | Read-only folder |
| OPDS | URL + optional Basic | OPDS 1.2 Atom feed |
| S3 storage | SigV4 access key | `s3:ListBucket`, `s3:GetObject` |
| Local folder | Filesystem path | Read-only folder on this computer |

Every source is read-only. The app lists folders and EPUBs, downloads one book at a time and
imports the bytes through the normal library store.

## Shared OAuth redirect

All six OAuth connectors use one loopback port:

```
http://127.0.0.1:8976/oauth2callback
```

Register that exact URI in each app registration. Change the port on **Sources → OAuth redirect**
if 8976 is busy, then update every registration. Sign-in opens the system browser and waits up to
three minutes for the redirect.

`library.json` keeps app credentials, server passwords and S3 keys with mode `0600`. Access and
refresh tokens live in `remote-tokens.json`, also `0600`. There is no OS keychain integration.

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

## Box

1. Open <https://app.box.com/developers/console> → **Create New App**.
2. Choose **Custom App → User Authentication (OAuth 2.0)**.
3. **Configuration → Application Scopes**: enable **Read all files and folders stored in Box**.
4. Add `http://127.0.0.1:8976/oauth2callback` under **OAuth 2.0 Redirect URI**.
5. Copy the **Client ID** and **Client Secret** to **Sources → Box**, then **Connect**.

The connector starts at folder `0`, the account root. Box access tokens last one hour and refresh
tokens rotate on every refresh; the app stores the newest one.

## pCloud

1. Open <https://docs.pcloud.com/my_apps/> and create an app. Add
   `http://127.0.0.1:8976/oauth2callback`. pCloud may review new apps manually.
2. Copy the **Client ID** and **Client Secret** to **Sources → pCloud**, then **Connect**.

pCloud has US and EU data centres. The OAuth redirect reports the account's API host
(`api.pcloud.com` or `eapi.pcloud.com`); the app stores it with the token and uses it for every
call. pCloud access tokens do not expire. Disconnecting forgets the local token.

## Yandex Disk

1. Create an OAuth app at <https://oauth.yandex.com/client/new>.
2. Add the scope `cloud_api:disk.read` and the redirect URI
   `http://127.0.0.1:8976/oauth2callback`.
3. Copy the **Client ID** and **Client Secret** to **Sources → Yandex Disk**, then **Connect**.

The connector starts at `disk:/`, the account root. Downloads use a short-lived signed href from
the Disk API; the access token never travels to the download host.

## WebDAV / HTTP server

Paste a folder URL, for example `https://files.example.com/books/`, and press **Browse server**.
The connector tries WebDAV first:

```
PROPFIND /books/ HTTP/1.1
Depth: 1
```

A `207 Multi-Status` reply is parsed for folders and EPUB links. If the server answers with any
other status, the connector falls back to `GET` and reads a plain directory index, such as Apache
`Options +Indexes` or nginx `autoindex on`.

Common WebDAV roots:

| Service | Folder URL |
| --- | --- |
| Nextcloud | `https://cloud.example.com/remote.php/dav/files/USER/` |
| ownCloud | `https://cloud.example.com/remote.php/dav/files/USER/` |
| Koofr | `https://app.koofr.net/dav/Koofr/` |

Use an app password, not the account password. Optional Basic user and password are sent on every
request to the configured origin. Use HTTPS. Put credentials in the fields, not in the URL. The
connector refuses to download a link on another origin, so a stray external link cannot leak the
credential.

Traversal is one folder at a time. There is no recursive crawl.

## OPDS catalog

Paste an OPDS 1.2 Atom feed URL, not the catalog's web page:

```
https://books.example.com/opds
```

Tested shapes:

- Calibre-Web: `/opds`
- Calibre content server: `/opds`
- Standard Ebooks: `https://standardebooks.org/opds/all`

Navigation entries become folders. Entries with an EPUB acquisition link become books. The
connector follows `rel="next"` until 1,000 rows. Basic credentials are sent only on the catalog's
origin; EPUB links on a CDN are fetched without credentials.

OPDS 2.0 JSON feeds, search forms and borrow or purchase links are not supported. Only
`application/epub+zip` acquisitions appear.

## S3 storage

Works with AWS S3, Cloudflare R2, Backblaze B2, Wasabi and MinIO. Fill in:

| Field | Example |
| --- | --- |
| Endpoint | `s3.us-west-2.amazonaws.com` |
| Region | `us-west-2` (R2 uses `auto`) |
| Bucket | `my-books` |
| Prefix | `books/` (optional) |
| Access key | an IAM access key |
| Secret key | the matching secret |
| Session token | optional, for temporary credentials |
| Addressing | **Auto**, **Virtual-hosted** or **Path-style** |

**Auto** uses virtual-hosted URLs for `amazonaws.com` and path-style for everything else. Choose
**Path-style** for an AWS bucket name that contains dots, or for a MinIO server without wildcard
DNS.

Minimum IAM policy:

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": ["s3:ListBucket"],
      "Resource": "arn:aws:s3:::my-books"
    },
    {
      "Effect": "Allow",
      "Action": ["s3:GetObject"],
      "Resource": "arn:aws:s3:::my-books/*"
    }
  ]
}
```

Listing uses `ListObjectsV2` with `/` as the delimiter, so each folder is one prefix. Downloads
are signed GET requests. Presigned links are never stored.

## Local folder

Paste an absolute path or press **Choose folder**. Tilde paths such as `~/Documents/Books` work.
The folder can be iCloud Drive, an external disk or a mounted NAS share.

On macOS, iCloud Drive is usually:

```
~/Library/Mobile Documents/com~apple~CloudDocs
```

Subfolders show first, then EPUBs, sorted by name. An unzipped EPUB folder (one containing
`META-INF/container.xml`) is listed as a book; importing it packs a normal `.epub` copy into the
library. The source folder is left untouched. Downloads are reads from disk; the app refuses a path
that resolves outside the configured folder.

## Behaviour and limits

- Folders show first, then EPUBs and unzipped EPUB folders, each sorted by name. Other files are
  hidden.
- A folder lists at most 1,000 entries. Large drives are browsed folder by folder.
- Downloaded books are local copies. Removing one from the library does not delete the remote file.
- Reading progress, covers and full-text data stay local to this app.
- Tokens refresh 60 seconds before expiry. Revoked access shows an error; disconnect and reconnect.
- pCloud tokens have no expiry; Yandex tokens last about a year and refresh automatically.
- DRM-locked and PDF files are never offered.
- There is no watcher, recursive crawl or two-way sync.
