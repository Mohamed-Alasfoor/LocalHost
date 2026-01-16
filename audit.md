# Localhost Server Audit

## Single Server & Port
✅ **Verified**

```bash
listen = 127.0.0.1:8080
```

```bash
cargo run
# Output:
# Server running on http://127.0.0.1:8080
```

> The server listens on a single IP:port pair and serves the default route (`/ → www/index.html`).

---

## Multiple Servers on Different Ports


```bash
listen = 127.0.0.1:8080,127.0.0.1:8081,127.0.0.1:8082
```

```bash
cargo run
# Output:
# Server running on http://127.0.0.1:8080,127.0.0.1:8081,127.0.0.1:8082
```

> Each port responds individually to requests.

---

## Multiple Hostnames (Virtual Hosts)


```bash
vhost test.com {
  route / { methods = GET; root = www_test; autoindex = off }
}

vhost demo.com {
  route / { methods = GET; root = www_demo; autoindex = off }
}
```

**Test:**
```bash
curl -i --resolve test.com:8080:127.0.0.1 http://test.com:8080/
curl -i --resolve demo.com:8080:127.0.0.1 http://demo.com:8080/
```

> Each hostname correctly maps to its own `www_test/` and `www_demo/` directory.

---

## Custom Error Pages

```ini
error_dir = errors
```

**Examples:**
```bash
curl -i http://127.0.0.1:8080/doesnotexist      # → 404.html
curl -i -X GET http://127.0.0.1:8080/upload     # → 405.html
curl -i --http1.0 http://127.0.0.1:8080/        # → 400.html
```

> Returns custom HTML from `/errors/<code>.html`.

---

## Limit Client Body


```ini
client_max_body_size = 10485760
```

**Tests:**
```bash
echo "small" > small.txt
curl -i -X POST --data-binary @small.txt -H "X-Filename: small.txt" http://127.0.0.1:8080/upload   # → 200 OK

dd if=/dev/zero of=big.bin bs=1M count=12
curl -i -X POST --data-binary @big.bin -H "X-Filename: big.bin" http://127.0.0.1:8080/upload       # → 413 Payload Too Large
```

---

##  Routes Setup

```bash
curl -i http://127.0.0.1:8080/            # → serves www/index.html
curl -i http://127.0.0.1:8080/public/     # → autoindex of www/public/
curl -i http://127.0.0.1:8080/docs        # → 302 redirect to /
```

> All configured routes work and map correctly to their root folders.

---
## Default File for Directories


```ini
route / { methods = GET; root = www; default_file = index.html; autoindex = off }
```

**Test:**
```bash
curl -i http://127.0.0.1:8080/
```

**Output:**
```
HTTP/1.1 200 OK
<h1>Welcome to Home Page</h1>
```

> Default `index.html` is served automatically when the path is a directory.

---

## Accepted Methods per Route

```ini
route /upload {
  methods = POST,DELETE
  root = uploads
  autoindex = off
}
```

**Commands:**
```bash
echo "hi" > hi.txt
curl -i -X POST --data-binary @hi.txt -H "X-Filename: hi.txt" http://127.0.0.1:8080/upload   # → 200 OK
curl -i -X GET http://127.0.0.1:8080/upload                                                  # → 405 Method Not Allowed
curl -i -X DELETE http://127.0.0.1:8080/upload/hi.txt                                        # → 200 OK ("Deleted")
```

> Only allowed methods (POST/DELETE) succeed; others return 405 with custom page.

---
# Methods and Cookies

##  GET Requests
**Command:**
```bash
curl -i http://127.0.0.1:8080/
```
**Expected Output:**
- `HTTP/1.1 200 OK`
- Page content or `index.html` is returned.
- Confirms **GET** requests work correctly.

---

## POST Requests
**Command (upload example):**
```bash
curl -i -X POST --data-binary @/tmp/blob.bin -H "X-Filename: blob.bin" http://127.0.0.1:8080/upload
```
**Expected Output:**
- `HTTP/1.1 200 OK`
- File successfully uploaded to `/uploads/` directory.

---

## DELETE Requests
**Command (delete uploaded file):**
```bash
curl -i -X DELETE http://127.0.0.1:8080/upload/hi.txt
```
**Expected Output:**
```
HTTP/1.1 200 OK
Deleted
```
- Confirms that **DELETE** method works only for routes allowing DELETE (here: `/upload`).

---

##  Wrong Request Method
**Command:**
```bash
curl -i -X PATCH http://127.0.0.1:8080/
```
**Expected Output:**
```
HTTP/1.1 405 Method Not Allowed
```
- The server rejects unsupported methods safely.

---

##  File Upload & Integrity Test
**Commands:**
```bash
# Create random file
dd if=/dev/urandom of=/tmp/blob.bin bs=1M count=2

# Upload it to the /upload endpoint (saves in uploads/)
curl -i -X POST --data-binary @/tmp/blob.bin -H "X-Filename: blob.bin" http://127.0.0.1:8080/upload/files

# Download it back from the /files route (serves from uploads/)
curl -o /tmp/blob.down.bin http://127.0.0.1:8080/files/blob.bin

# Compare both files
sha256sum /tmp/blob.bin /tmp/blob.down.bin

```
**Expected Output:**
```
 Files match – identical SHA256 hashes.
```
- Confirms upload/download system is binary-safe and not corrupted.

---

## Session and Cookies
**Command:**
```bash
curl -i http://127.0.0.1:8080/ | grep -i Set-Cookie
```
**Expected Output:**
```
Set-Cookie: SID=<unique_id>; Path=/; HttpOnly
```
- Proves session and cookie system is working.
- The same `SID` is reused across requests, confirming session persistence.

---

# Interaction with the Browser

---

## Browser Connection Test
**Goal:** Confirm the browser can connect to the server without SSL/HTTP issues.
 **Test:** Open `http://127.0.0.1:8080/` in Firefox or Chromium.  
**Result:** The page loads successfully, showing the home (default index.html).

---

##  Headers Validation
**Goal:** Ensure correct request and response headers.

 **Method:** Inspect with Developer Tools → Network tab.  
Verify headers like:
```
Request:
  GET / HTTP/1.1
  Host: 127.0.0.1:8080
  Connection: keep-alive
  Accept: text/html

Response:
  HTTP/1.1 200 OK
  Content-Type: text/html; charset=utf-8
  Set-Cookie: SID=<random>; Path=/; HttpOnly
```
**Result:** All headers are valid and properly formatted.

---

## Wrong URL Handling
**Goal:** Ensure 404 is returned for invalid routes.

**Command:**
```bash
curl -i http://127.0.0.1:8080/invalidpage
```
 **Expected Output:**
```
HTTP/1.1 404 Not Found
Content-Type: text/html; charset=utf-8
<h1>404 Not Found</h1>
```
**Browser Check:** Visiting a wrong URL also displays the custom 404 error page.

---

## Directory Listing Test
**Goal:** Verify `autoindex=on` correctly lists directory contents.

**Command:**
```bash
curl -i http://127.0.0.1:8080/public/
```
 **Result:**
```
HTTP/1.1 200 OK
Content-Type: text/html
<!doctype html><h1>Index of directory</h1><ul><li><a href="a.txt">a.txt</a></li></ul>
```
**Browser:** Opening `/public/` shows the same directory listing.

---

## Redirect Handling
**Goal:** Check redirect route works.

 **Command:**
```bash
curl -i http://127.0.0.1:8080/docs
```
**Result:**
```
HTTP/1.1 302 Found
Location: /
```
**Browser:** Visiting `/docs` redirects automatically to home page.

---

## CGI — Chunked and Unchunked POST Tests

### 🧩 Unchunked (Form Submit)
 **HTML form test:** Using `/py/echo.py` as target.
- Open `unchunked.html`
- Fill and submit the form.
- The response prints `CGI OK` with body data.

**Browser Result:**  
The POST request includes:
```
Content-Length:
Content-Type: text/plain; charset=utf-8
```
This is **unchunked** (fixed length).

---

### Forced Chunked Upload (via curl)

 **Command:**
```bash
printf 'hello from chunks\n' |   curl -v --http1.1 -X POST        -H "Content-Type: text/plain"        -H "Transfer-Encoding: chunked"        -H "Expect:"        --data-binary @-        http://127.0.0.1:8080/py/echo.py
```
 **Result (Request Headers):**
```
> POST /py/echo.py HTTP/1.1
> Host: 127.0.0.1:8080
> Transfer-Encoding: chunked
> Content-Type: text/plain
```
 **Response:**
```
HTTP/1.1 200 OK
CGI OK
BYTES: 
BODY: hello from chunks
```

**Explanation:**  
This confirms that the server correctly supports both **chunked streaming uploads** and **unchunked fixed-size uploads**.

---
 **Final Verdict:**  
All browser interaction and CGI-related audit checks **PASSED**.

# Port Issues & Configuration Handling

This section validates how the server handles **ports**, **duplicates**, and **multiple website configurations** (vhosts) under different conditions.

---

##  Configure Multiple Ports and Websites

**Goal:** Ensure the server can listen on multiple ports and serve multiple websites (vhosts).

**Configuration (`localhost.conf`):**
```conf
listen = 127.0.0.1:8080,127.0.0.1:8081

vhost demo.com {
  route / {
    methods = GET
    root = www_demo
    autoindex = off
  }
}

vhost test.com {
  route / {
    methods = GET
    root = www_test
    autoindex = off
  }
}
```

**Expected startup output:**
```
[listen] bound 127.0.0.1:8080
[listen] bound 127.0.0.1:8081
Server running on http://127.0.0.1:8080,127.0.0.1:8081
```

**Verification commands:**
```bash
curl --resolve demo.com:8080:127.0.0.1 http://demo.com:8080/
curl --resolve demo.com:8081:127.0.0.1 http://demo.com:8081/
curl --resolve test.com:8080:127.0.0.1 http://test.com:8080/
curl --resolve test.com:8081:127.0.0.1 http://test.com:8081/
```
Each vhost correctly returns its own homepage on all ports.

---

## Configure the Same Port Multiple Times

**Goal:** Ensure the server detects and handles duplicate port entries properly.

**Configuration (`localhost.conf`):**
```conf
listen = 127.0.0.1:8080,127.0.0.1:8080,127.0.0.1:8081
```

**Expected output:**
```
[config] duplicate listen address ignored: 127.0.0.1:8080
[listen] bound 127.0.0.1:8080
[listen] bound 127.0.0.1:8081
[listen] some addresses failed; server will run on the successful ones only
Server running on http://127.0.0.1:8080,127.0.0.1:8081
```
The server identifies and skips the duplicate entry while continuing to run normally.

**Verification:**
```bash
curl -i http://127.0.0.1:8080/
curl -i http://127.0.0.1:8081/
```
 Both ports return valid responses, confirming stability despite duplicate configuration.

---

## Multiple Servers with Shared Port (Error Isolation)

**Goal:** Confirm that one broken website configuration does not crash the whole server.

**Configuration (`localhost.conf`):**
```conf
listen = 127.0.0.1:8080

vhost demo.com {
  route / {
    methods = GET
    root = www_demo
    autoindex = off
  }
}

vhost broken.com {
  route / {
    methods = GET
    root = www_broken
    autoindex = off
  }
}
```
- `www_demo/` exists and has an index file.
- `www_broken/` does **not** exist (to simulate a bad config).

**Run the server:**
```bash
cargo run
```
 Server starts successfully — no panic or crash.

**Test both sites:**
```bash
curl -i --resolve demo.com:8080:127.0.0.1 http://demo.com:8080/
curl -i --resolve broken.com:8080:127.0.0.1 http://broken.com:8080/
```

**Expected results:**
```
demo.com → HTTP/1.1 200 OK
<h1>Demo.com OK</h1>

broken.com → HTTP/1.1 404 Not Found
<h1>404 Not Found</h1>
```

# Audit Part — Siege & Stress Test

##  Load Test with Siege
**Command:**
```bash
siege -b http://127.0.0.1:8080/
```

**Result:**
```
{
  "transactions": 3502,
  "availability": 100.00,
  "elapsed_time": 8.78,
  "data_transferred": 0.11,
  "response_time": 0.06,
  "transaction_rate": 398.86,
  "throughput": 0.01,
  "concurrency": 24.91,
  "successful_transactions": 3502,
  "failed_transactions": 0,
  "longest_transaction": 0.08,
  "shortest_transaction": 0.01
}
```

`  **Availability:** 100% (≥ 99.5%) — **Pass**  
**No failed transactions** — Server stable under load  
**Response time:** 0.06 s — Efficient performance  

---

##  Memory Leak Check
**Command:**
```bash
watch -n1 "ps -o pid,etime,rss,cmd -p $(pidof localhost)"
```

**Observation:**
```
PID   ELAPSED   RSS   CMD
936   23:34     3184  target/debug/localhost
```

- **RSS memory usage** remained stable (2944 → 3184 KB) during all tests.  
No abnormal or increasing trend → **No memory leak detected**

---

## Hanging Connection Check
**Command:**
```bash
ss -tan | awk '{c[$1]++} END{for (k in c) printf "%-12s %d\n", k, c[k]}' | sort
```

**Result:**
```
ESTAB        50
LISTEN       6
TIME-WAIT    10973
State        1
```

- **No CLOSE-WAIT or LAST-ACK** →  No stuck/hanging sockets  
- **TIME-WAIT** count expected due to high load and cleans up automatically  

 **No hanging connections** detected  

---









