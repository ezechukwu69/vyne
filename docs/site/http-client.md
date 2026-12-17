# HTTP client

Write requests in a `.http` or `.rest` file, send the one at the cursor, and read the
response in a panel. The format is that of VS Code's REST Client and JetBrains' HTTP client,
so the same files work in all three. Requests are sent by the program that reads the
file, never through a shell, and typing never waits for the network.

```http
@host = https://api.example.com
@page = 2

### list users
# @name users
GET {{host}}/users?page={{page}}
Accept: application/json
Authorization: Bearer {{token}}

###
POST {{host}}/users
Content-Type: application/json

{"id": "{{$uuid}}", "created": {{$timestamp}}}
```

## The file

- `###` ends a request. Text after it names the request that follows.
- A request is `METHOD URL [HTTP/1.1]` (a line with only a URL is a `GET`), then headers, a
  blank line and the body. Lines under the request line that begin with a space and `?` or
  `&` carry on the query.
- `#` and `//` begin a comment. `# @name users` names a request.
- `@name = value` defines a variable, used as `{{name}}` in the URL, the headers and the
  body. A variable may use others. Variables of the file win over those of the
  environment.
- `{{$timestamp}}` (Unix seconds), `{{$uuid}}` and `{{$randomInt}}` (0 to 1000, or
  `{{$randomInt 5 10}}`) are made fresh for each send.
- `{{$processEnv TOKEN}}` (as VS Code writes it) and `{{$env.TOKEN}}` (as JetBrains does)
  are the variable `TOKEN` of Vyne's own environment: the terminal's it was started from,
  or the one your login shell sets when it was opened from the Finder (see
  [The programs Vyne finds](running.md#the-programs-vyne-finds)). They keep secrets out of
  the files beside the `.http` file. One that is not set is an error that names it.
  The `%name` form of VS Code, which names the variable through another, is not read.
- A variable with no value is an error that names it, and nothing is sent.

### Environments

Environments can live in `.env` files beside the `.http` file, which most projects already
leave out of Git (check that yours does: `.env` and `.env.*` in `.gitignore`):

```sh
# .env: in every environment
host=http://127.0.0.1:8080

# .env.dev: the environment dev
token=dev-token-123

# .env.prod: the environment prod
token=prod-token-456
host=https://api.example.com
```

A line is `NAME=value`, perhaps after `export`. `#` begins a comment, and a value in quotes
keeps what is inside them, ` #` included. `.env.example`, `.env.sample`, `.env.template`
and `.env.dist` are templates and are not environments.

A file `http-client.env.json` beside the `.http` file, as VS Code and JetBrains read it,
holds named environments too. The variables of `$shared` are in all of them:

```json
{
  "$shared": { "host": "http://127.0.0.1:8080" },
  "dev": { "token": "dev-token-123" },
  "prod": { "token": "prod-token-456", "host": "https://api.example.com" }
}
```

Both may be there. The environments to choose from are those of both, and the more
particular value wins: `$shared`, then `.env`, then the environment in the JSON, then
`.env.NAME`.

`M-x http-environment-file` (`C-c C-n`) opens the `http-client.env.json` beside the file,
writing this one first if there is none:

```json
{
  "$shared": {
    "apiVersion": "v1"
  },
  "dev": {
    "host": "http://127.0.0.1:8080"
  },
  "prod": {
    "host": "https://api.example.com"
  }
}
```

The JSON file is usually kept in Git, so it holds no secrets: put tokens in `.env.dev` and
the like.

### Making a value a variable

Select a value, such as a token in a header, and press `C-c C-v` (`http-add-variable`), or
click the row above the request that offers it. With nothing selected, the value of the
header or `@name = value` on the cursor's line is taken; after `Bearer` or `Basic`, only the
token. You name the variable (a header's value suggests a name, `token` for a token), then
choose where it goes:

- `.env`, in every environment, or `.env.NAME` for one of them;
- `$shared` or one environment of `http-client.env.json`.

A file that is not there is made. The value is added at the end of the environment, and the
rest of the file stays as it is written, its order and spacing too; `{{name}}` then takes
the value's place. A name that has a value there already is replaced only if you say yes.
Secrets belong in the `.env` files, which most projects leave out of Git.

The row above each request is the setting `http-code-lenses`; set it to `#f` for none.

`M-x http-environment` (`C-c C-e`) chooses one for the file; it is kept until Vyne stops.
The private variant of JetBrains (`http-client.private.env.json`) is not read.

## Bodies

A body is sent as it is written, but for three cases.

- A line `< ./file` is the bytes of that file, from beside the `.http` file (or from an
  absolute path). A body that is only that line sends the file:

  ```http
  POST {{host}}/import
  Content-Type: application/json

  < ./users.json
  ```

- With `Content-Type: application/x-www-form-urlencoded`, the lines are joined, so each
  field can have its own line beginning with `&`, and each key and value is encoded: a space
  is sent as `+`, a `/` as `%2F`. A `%` is kept, so a value written encoded is sent as it is.

  ```http
  POST {{host}}/login
  Content-Type: application/x-www-form-urlencoded

  user=ada
  &password={{password}}
  ```

- With `Content-Type: multipart/form-data`, the parts are written between the lines of the
  boundary, and each line is sent ending in CRLF, as the format wants. A part's content can
  be a file:

  ```http
  POST {{host}}/upload
  Content-Type: multipart/form-data; boundary=Part

  --Part
  Content-Disposition: form-data; name="title"

  Holidays
  --Part
  Content-Disposition: form-data; name="photo"; filename="beach.jpg"
  Content-Type: image/jpeg

  < ./beach.jpg
  --Part--
  ```

`C-c C-k` copies a form as it is written, so a `< ./file` line in it is not what `curl`
sends: change it to `curl`'s `-F` by hand.

## Sending

| Keys | Command | Does |
|---|---|---|
| `C-c C-c` | `http-send` | Send the request the cursor is in |
| `C-c C-a` | `http-send-all` | Send all of the file's requests, one after another |
| `C-c C-e` | `http-environment` | Choose the environment |
| `C-c C-v` | `http-add-variable` | Make the selected value, or the header's on the line, a variable |
| `C-c C-n` | `http-environment-file` | Open `http-client.env.json`, writing a sample first if there is none |
| `C-c C-k` | `http-copy-as-curl` | Copy the request as a `curl` command |
| `C-c C-r` | `http-response-panel` | Go to the response panel |
| `M-n`, `M-p` | `http-next-request`, `http-previous-request` | Move between requests |
| | `http-history` | List what was sent, to show a kept response again or compare two |

`n` and `p` alone would stop you typing those letters in a file you edit, so the mode's
keys are `M-n` and `M-p`.

The request waits no longer than the setting `http-timeout` (30 seconds, at most 120). A
response that comes while you are typing does not take the keyboard: `C-c C-r` goes to it.

Only `https` URLs are sent, and `http` to this machine (`localhost`, `127.0.0.1`, `[::1]`);
the methods are `GET`, `HEAD`, `POST`, `PUT`, `PATCH` and `DELETE`. These are the rules of
[`http-request`](tasks.md#asking-a-web-server), which sends the request. Redirects are
followed by its rules (at most five, never from `https` to `http`), no cookies are kept and
no proxy is used.

## The response panel

A panel at the right shows the status, the time and the size as chips, the request, the
headers (folded at first) and the body. A body of JSON is laid out two spaces to a level,
its keys in the order they came; a body that is not text is not shown, and `w` saves it.
At most 3,000 lines of a body are shown; `w` writes all of it.

| Key | Does |
|---|---|
| `TAB` | Fold the headers, or open them |
| `w` | Save the body to a file, exactly as it came; asks before replacing one |
| `r` | Send the request again |
| `c` | Copy it as `curl` |
| `v` | Show what is masked, or mask it again |
| `y` | Copy the line at the cursor, as it is shown |
| `o` | Open the response as text in a buffer, `*http-response-text*` |
| `j`, `k` | Move down and up a line |
| `q` | Leave the panel |

The cursor keys of a list (`C-n`, `C-p`, the arrows, `C-v`, `M-v`, `M-<`, `M->`) move in
the body too. The keys are shown at the top of the panel.

The panel shows a line to a row and keeps to 3,000 lines of the body. To search the
response, select part of a line or copy more than a line, press `o`: the buffer holds the
request, the status, every header (folded or not) and the whole body, and you move, search
and copy in it as in any buffer; `q` leaves it. Both `y` and `o` give what the panel shows,
so a masked value stays `••••` unless `v` has shown it.

With [Evil](evil.md) on, the panel's letters are its own, as the agenda's are: `v`, `y`,
`w`, `c`, `r` and `q` do what the table says, not what they do in normal state. The
history and the response buffer are in motion state, so `j`, `k`, `/` and the other
motions work there and `q` still leaves.

## What is masked and what is kept

- The panel shows the request as it is written in the file, `{{token}}`, not as it was
  sent. The values of `Authorization`, `Proxy-Authorization` and `Cookie` headers, those of
  response headers of the same names and `Set-Cookie`, and every value of the environment, of the `.env` files or of
  `$processEnv` and `$env.` of four characters or more, are shown as `••••` wherever they appear in the headers and the
  body of the panel. `v` shows them.
- `c` and `http-copy-as-curl` copy the request with its values, to the clipboard you
  asked for.
- `http-history` keeps (in `http-history.jsonl` of the state directory, the last 500) the
  method, the URL as written without its query, the status, the time, the name and the
  place in the file. Never a header, a body, or the value of a variable.
- Each response is kept, as the next section says, with what the panel masks written as
  `••••`. Masking hides only what Vyne knows is secret: the headers above and the values of
  variables. A body that holds other private data, such as people's names or addresses, is
  kept as it came. Set `http-keep-responses` to `#f` to keep none.

## Kept responses and the history

Each response, once it has come, is kept in a folder `.http-responses` beside the `.http`
file, a JSON file each, named by the time, the request's name (or method) and the status.
The folder gets a `.gitignore` of its own, so Git leaves it out without your `.gitignore`
naming it. The 200 newest are kept, and of each body its first 2 MB. The setting
`http-keep-responses` (on at first) turns this off.

`M-x http-history` lists what was sent from every `.http` file, newest first, with the
status and the time; `●` marks a request whose response was kept. In the list:

| Key | Does |
|---|---|
| `RET` | Show the kept response in the response panel, as it came |
| `d` | Compare it with the response kept before it of the same request, as a diff |
| `o` | Open the request in its file |
| `g` | List them again, with those sent since (`g r` with [Evil](evil.md) on) |
| `q` | Leave |

A kept response in the panel holds no secrets to show. `r` and `c` there say to send the
request from its file instead, and `w` says where the response is kept; `y` and `o` work as
with any response.

## OAuth 2.0

An environment of `http-client.env.json`, or `$shared`, can name an auth under
`Security.Auth`, as JetBrains' HTTP client does, and a request uses its token:

```json
{
  "$shared": {
    "Security": {
      "Auth": {
        "api": {
          "Type": "OAuth2",
          "Grant Type": "Client Credentials",
          "Client ID": "{{clientId}}",
          "Client Secret": "{{clientSecret}}",
          "Token URL": "https://auth.example.com/oauth/token",
          "Scope": "read"
        }
      }
    }
  }
}
```

```http
GET {{host}}/me
Authorization: Bearer {{$auth.token("api")}}
```

The first request that uses `{{$auth.token("api")}}` signs in, in the background, then is
sent; the next ones use the same token until it ends, and then its refresh token, if the
server gave one. `{{$auth.idToken("api")}}` gives the ID token, as does `$auth.token` with
`"Use ID Token": true`.

- `Grant Type` is one of these:
  - `Client Credentials`.
  - `Password`, with `Username` and `Password`.
  - `Authorization Code`, with `Auth URL` and `Redirect URL`. Vyne opens the sign-in page
    in your browser and listens at the Redirect URL for the browser to come back, for five
    minutes; it must be `http://127.0.0.1:PORT/...` or `http://localhost:PORT/...` (port 0
    takes a free one, when the server allows any). `"PKCE": true` adds a SHA-256 challenge;
    an object with `Code Challenge Method` (`Plain` or `SHA-256`) and `Code Verifier` sets
    them.
  - `Device Authorization`, with `Device Auth URL`: the echo area says the code to enter and
    where, and Vyne waits for you to sign in there.
- `Client Credentials` says how the client is named: `basic` (at first), `in body`, or
  `none` for a client with no secret.
- The settings take `{{variables}}`, so the secret can stay in a `.env` file.
- The setting `http-open-sign-in` (on at first) opens the sign-in page; turned off, the
  address is only shown, to open where you are, as when Vyne runs over ssh.
- Tokens are kept in memory only: they are never written, in the history or a kept
  response, and are masked in the panel like any secret. `M-x http-sign-out` forgets them, and stops waiting for a sign-in
  in the browser or on a device; while one waits, other requests that use an auth say so
  and are not sent. A listener at a fixed port is let go when its five minutes end.

## Not there

Response chaining (`{{users.response.body.$.id}}`), `# @prompt`,
`http-client.private.env.json`, cookies and `OPTIONS`/`TRACE` requests are not done. Of
OAuth, the Implicit grant, `Custom Request Parameters`, `Custom Request Headers`, `Open
Complete URI` and `Acquire Automatically` are not there.

## Colours

`http-mode` colours the method, the URL, the header names, the `@variables`, `{{variables}}`
and comments with [font lock](font-lock.md) and the faces `keyword`, `string`, `function`,
`type` and `comment`.
